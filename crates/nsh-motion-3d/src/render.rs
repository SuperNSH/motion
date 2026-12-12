use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};

use crate::error::{Error, Result};
use crate::raster::{self, Drawing, TILE, Tile, WTri, WVertex};
use crate::scene::{Camera, Light, LightKind, Material, Object, Scene, check_transform, linear_to_srgb};
use crate::shade::Lighting;
use crate::shadow::ShadowMap;

pub(crate) const MAX_SIDE: u32 = 8192;

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn render(scene: &Scene, width: u32, height: u32, threads: usize) -> Result<Image> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::new(format!(
            "Scene3D: the image is {width}x{height}: each side must be from 1 to {MAX_SIDE}"
        )));
    }
    if !matches!(scene.antialias, 1 | 2 | 4) {
        return Err(Error::new(format!("Scene3D: antialias must be 1, 2 or 4, not {}", scene.antialias)));
    }
    let threads =
        if threads == 0 { std::thread::available_parallelism().map_or(1, |count| count.get()) } else { threads };
    let camera = scene.camera;
    let view = Mat4::look_at_rh(camera.position, camera.target, camera_up(&camera));
    let aspect = width as f32 / height as f32;
    let projection = Mat4::perspective_rh(camera.fov_y_degrees.to_radians(), aspect, camera.near, camera.far);
    let view_projection = projection * view;
    if !view_projection.is_finite() {
        return Err(Error::new("Scene3D: the camera has a non-finite projection"));
    }
    let mut materials = Vec::new();
    let mut triangles = Vec::new();
    for object in &scene.objects {
        ingest(object, camera.position, &mut materials, &mut triangles)?;
    }
    let shadow = if scene.shadows { shadow_map(&scene.lights, &triangles, threads) } else { None };
    let lighting = Lighting::new(&scene.lights, scene.environment, shadow);
    let mut screen = raster::project(&triangles, &materials, view_projection, camera.position, (width, height));
    raster::order(&mut screen);
    let tiles_x = width.div_ceil(TILE);
    let tiles_y = height.div_ceil(TILE);
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); (tiles_x * tiles_y) as usize];
    for (index, tri) in screen.iter().enumerate() {
        let [min_x, min_y, max_x, max_y] = tri.bounds;
        for ty in min_y / TILE..=(max_y - 1) / TILE {
            for tx in min_x / TILE..=(max_x - 1) / TILE {
                bins[(ty * tiles_x + tx) as usize].push(index as u32);
            }
        }
    }
    let drawing = Drawing {
        triangles: &screen,
        materials: &materials,
        lighting: &lighting,
        eye: camera.position,
        samples: scene.antialias,
    };
    let tiles = paint(&drawing, &bins, (width, height), tiles_x, threads, scene.background);
    Ok(compose(&tiles, (width, height)))
}

pub(crate) fn camera_up(camera: &Camera) -> Vec3 {
    let forward = (camera.target - camera.position).normalize_or_zero();
    let up = camera.up.normalize_or_zero();
    if forward.cross(up).length_squared() > 1e-12 {
        up
    } else if forward.z.abs() < 0.9 {
        Vec3::Z
    } else {
        Vec3::X
    }
}

fn ingest(object: &Object, eye: Vec3, materials: &mut Vec<Material>, triangles: &mut Vec<WTri>) -> Result<()> {
    match object {
        Object::Mesh { mesh, matrix, material } => {
            check_transform(matrix)?;
            let determinant = matrix.determinant();
            let normal_matrix = Mat3::from_mat4(*matrix).inverse().transpose();
            let material_index = materials.len() as u32;
            materials.push(material.clone());
            let mirrored = determinant < 0.0;
            let world: Vec<WVertex> = (0..mesh.positions.len())
                .map(|index| WVertex {
                    world: matrix.transform_point3(mesh.positions[index]),
                    normal: (normal_matrix * mesh.normals[index]).normalize_or(Vec3::Y),
                    uv: mesh.uvs.get(index).copied().unwrap_or(Vec2::ZERO),
                    color: mesh.colors.get(index).copied().unwrap_or(Vec4::ONE),
                })
                .collect();
            for face in mesh.indices.as_chunks::<3>().0 {
                let order = if mirrored { [face[0], face[2], face[1]] } else { [face[0], face[1], face[2]] };
                let mut vertices = order.map(|index| world[index as usize]);
                if material.flat_shading {
                    let normal = face_normal(vertices[0].world, vertices[1].world, vertices[2].world);
                    vertices.iter_mut().for_each(|vertex| vertex.normal = normal);
                }
                let casts_shadow = !material.is_transparent() && !material.wireframe;
                triangles.push(WTri { vertices, material: material_index, casts_shadow });
            }
        }
        Object::Line { points, width, color, matrix } => {
            if !matrix.is_finite() || points.iter().any(|point| !point.is_finite()) {
                return Err(Error::new("a line has a non-finite point or transform"));
            }
            let material_index = materials.len() as u32;
            materials.push(Material {
                color: Vec4::new(0.0, 0.0, 0.0, color.w),
                roughness: 1.0,
                emissive: color.truncate(),
                double_sided: true,
                ..Material::default()
            });
            let world: Vec<Vec3> = points.iter().map(|point| matrix.transform_point3(*point)).collect();
            let sides = polyline_sides(&world, eye, width * 0.5);
            for (index, pair) in world.windows(2).enumerate() {
                let (start, end) = (pair[0], pair[1]);
                let (start_side, end_side) = (sides[index], sides[index + 1]);
                let corners = [
                    line_vertex(start - start_side, eye, Vec2::new(0.0, 0.0)),
                    line_vertex(start + start_side, eye, Vec2::new(0.0, 1.0)),
                    line_vertex(end + end_side, eye, Vec2::new(1.0, 1.0)),
                    line_vertex(end - end_side, eye, Vec2::new(1.0, 0.0)),
                ];
                triangles.push(WTri {
                    vertices: [corners[0], corners[1], corners[2]],
                    material: material_index,
                    casts_shadow: false,
                });
                triangles.push(WTri {
                    vertices: [corners[0], corners[2], corners[3]],
                    material: material_index,
                    casts_shadow: false,
                });
            }
        }
    }
    Ok(())
}

const MITRE_MIN_COS: f32 = 0.2;

pub(crate) fn line_vertex(position: Vec3, eye: Vec3, uv: Vec2) -> WVertex {
    WVertex { world: position, normal: (eye - position).normalize_or(Vec3::Z), uv, color: Vec4::ONE }
}

pub(crate) fn polyline_sides(points: &[Vec3], eye: Vec3, half_width: f32) -> Vec<Vec3> {
    let last = points.len() - 1;
    let direction = |from: Vec3, to: Vec3| Some((to - from).normalize_or_zero()).filter(|step| *step != Vec3::ZERO);
    (0..points.len())
        .map(|index| {
            let incoming = if index > 0 { direction(points[index - 1], points[index]) } else { None };
            let outgoing = if index < last { direction(points[index], points[index + 1]) } else { None };
            let (tangent, stretch) = match (incoming, outgoing) {
                (Some(before), Some(after)) => {
                    let bisector = (before + after).normalize_or(before);
                    (bisector, 1.0 / bisector.dot(before).max(MITRE_MIN_COS))
                }
                (Some(only), None) | (None, Some(only)) => (only, 1.0),
                (None, None) => (Vec3::X, 1.0),
            };
            let toward_eye = (eye - points[index]).normalize_or(Vec3::Z);
            tangent.cross(toward_eye).normalize_or_zero() * (half_width * stretch)
        })
        .collect()
}

pub(crate) fn face_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    (b - a).cross(c - a).normalize_or(Vec3::Y)
}

fn shadow_map(lights: &[Light], triangles: &[WTri], threads: usize) -> Option<ShadowMap> {
    let light = lights.iter().find(|light| light.kind == LightKind::Directional)?;
    let casters: Vec<[Vec3; 3]> =
        triangles.iter().filter(|tri| tri.casts_shadow).map(|tri| tri.vertices.map(|vertex| vertex.world)).collect();
    if casters.is_empty() {
        return None;
    }
    let (low, high) = casters
        .iter()
        .flatten()
        .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(low, high), point| (low.min(*point), high.max(*point)));
    let center = (low + high) / 2.0;
    let radius = casters.iter().flatten().map(|point| point.distance(center)).fold(0.0f32, f32::max).max(1e-3);
    let to_light = (light.position - light.target).normalize_or(Vec3::Y);
    Some(ShadowMap::build(&casters, to_light, center, radius, threads))
}

fn paint(
    drawing: &Drawing,
    bins: &[Vec<u32>],
    size: (u32, u32),
    tiles_x: u32,
    threads: usize,
    background: Option<Vec4>,
) -> Vec<Vec<[u8; 4]>> {
    let tile_count = bins.len();
    let workers = threads.clamp(1, tile_count);
    let next = AtomicUsize::new(0);
    let samples = drawing.samples as usize;
    let mut tiles: Vec<Vec<[u8; 4]>> = vec![Vec::new(); tile_count];
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let cells = (TILE as usize * samples).pow(2);
                    let mut depth = vec![f32::INFINITY; cells];
                    let mut color = vec![[0.0f32; 4]; cells];
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= tile_count {
                            break;
                        }
                        let tile = tile_rect(index, tiles_x, size);
                        raster::draw_tile(drawing, tile, &bins[index], &mut depth, &mut color);
                        done.push((index, encode_tile(tile, &color, samples, background)));
                    }
                    done
                })
            })
            .collect();
        for handle in handles {
            let done = handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            for (index, pixels) in done {
                tiles[index] = pixels;
            }
        }
    });
    tiles
}

fn tile_rect(index: usize, tiles_x: u32, size: (u32, u32)) -> Tile {
    let tx = index as u32 % tiles_x;
    let ty = index as u32 / tiles_x;
    let x = tx * TILE;
    let y = ty * TILE;
    Tile { x, y, width: TILE.min(size.0 - x), height: TILE.min(size.1 - y) }
}

fn encode_tile(tile: Tile, color: &[[f32; 4]], samples: usize, background: Option<Vec4>) -> Vec<[u8; 4]> {
    let stride = tile.width as usize * samples;
    let weight = 1.0 / (samples * samples) as f32;
    let mut pixels = Vec::with_capacity((tile.width * tile.height) as usize);
    let empty = encode_pixel(Vec3::ZERO, 0.0, background);
    for py in 0..tile.height as usize {
        for px in 0..tile.width as usize {
            let mut sum = [0.0f32; 4];
            for sy in 0..samples {
                for sx in 0..samples {
                    let value = color[(py * samples + sy) * stride + px * samples + sx];
                    for channel in 0..4 {
                        sum[channel] += value[channel];
                    }
                }
            }
            if sum[3] <= 0.0 {
                pixels.push(empty);
                continue;
            }
            let [red, green, blue, alpha] = sum.map(|channel| channel * weight);
            pixels.push(encode_pixel(Vec3::new(red, green, blue), alpha, background));
        }
    }
    pixels
}

const SRGB_STEPS: usize = 1 << 15;

fn srgb_curve() -> &'static [u8] {
    static CURVE: OnceLock<Vec<u8>> = OnceLock::new();
    CURVE.get_or_init(|| {
        (0..=SRGB_STEPS).map(|step| (linear_to_srgb(step as f32 / SRGB_STEPS as f32) * 255.0).round() as u8).collect()
    })
}

fn encode_pixel(premultiplied: Vec3, alpha: f32, background: Option<Vec4>) -> [u8; 4] {
    let scene = if alpha > 0.0 { tone_map(premultiplied / alpha) * alpha } else { Vec3::ZERO };
    let (rgb, alpha) = match background {
        Some(backdrop) => {
            let behind = 1.0 - alpha;
            (scene + backdrop.truncate() * backdrop.w * behind, alpha + backdrop.w * behind)
        }
        None => (scene, alpha),
    };
    let straight = if alpha > 0.0 { rgb / alpha } else { Vec3::ZERO };
    let curve = srgb_curve();
    let encode = |channel: f32| curve[(channel.clamp(0.0, 1.0) * SRGB_STEPS as f32 + 0.5) as usize];
    [encode(straight.x), encode(straight.y), encode(straight.z), (alpha.clamp(0.0, 1.0) * 255.0).round() as u8]
}

fn compose(tiles: &[Vec<[u8; 4]>], size: (u32, u32)) -> Image {
    let tiles_x = size.0.div_ceil(TILE);
    let mut rgba = vec![0u8; size.0 as usize * size.1 as usize * 4];
    for (index, pixels) in tiles.iter().enumerate() {
        let tile = tile_rect(index, tiles_x, size);
        for py in 0..tile.height {
            for px in 0..tile.width {
                let offset = ((tile.y + py) as usize * size.0 as usize + (tile.x + px) as usize) * 4;
                rgba[offset..offset + 4].copy_from_slice(&pixels[(py * tile.width + px) as usize]);
            }
        }
    }
    Image { width: size.0, height: size.1, rgba }
}

fn tone_map(color: Vec3) -> Vec3 {
    let curve = |x: f32| ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
    color.map(|channel| curve(channel.max(0.0)))
}
