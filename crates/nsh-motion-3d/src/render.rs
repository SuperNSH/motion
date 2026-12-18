use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};

use crate::env_map::EnvMap;
use crate::error::{Error, Result};
use crate::raster::{self, Drawing, TILE, Tile, WTri, WVertex};
use crate::scene::{
    AlphaMode, Blending, Bloom, Camera, Light, LightKind, Material, Object, Scene, Texture, ToneMapping,
    check_clip_plane, check_points, check_transform, linear_to_srgb,
};
use crate::shade::Lighting;
use crate::shadow::{DEFAULT_SIZE as DEFAULT_SHADOW_SIZE, ShadowMap};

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
    let projection = camera.projection(aspect);
    let view_projection = projection * view;
    if !view_projection.is_finite() {
        return Err(Error::new("Scene3D: the camera has a non-finite projection"));
    }
    let mut materials = Vec::new();
    let mut triangles = Vec::new();
    for object in &scene.objects {
        ingest(object, &camera, height as f32, &mut materials, &mut triangles)?;
    }
    if !(scene.exposure.is_finite() && scene.exposure > 0.0) {
        return Err(Error::new(format!("Scene3D: exposure must be above 0, not {}", scene.exposure)));
    }
    let shadow = if scene.shadows { shadow_map(&scene.lights, &triangles, &materials, threads) } else { None };
    let lighting = Lighting::new(
        &scene.lights,
        scene.environment,
        scene.env_map.clone(),
        scene.env_intensity,
        scene.env_rotation,
        shadow,
    );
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
        fog: scene.fog,
    };
    let tiles = paint(&drawing, &bins, (width, height), tiles_x, threads);
    let radiance = compose(&tiles, (width, height));
    let look = Look {
        tone: scene.tone_mapping,
        exposure: scene.exposure,
        background: scene.background,
        sky: scene
            .background_environment
            .then(|| {
                scene
                    .env_map
                    .clone()
                    .map(|map| SkyBackdrop::new(map, &camera, (width, height), scene.env_rotation, scene.env_intensity))
            })
            .flatten(),
    };
    Ok(finish(&radiance, (width, height), look, scene.bloom, threads))
}

struct SkyBackdrop {
    map: Arc<EnvMap>,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    spread: Vec2,
    ortho: bool,
    env_cos: f32,
    env_sin: f32,
    intensity: f32,
}

pub(crate) fn camera_basis(camera: &Camera) -> (Vec3, Vec3, Vec3) {
    let forward = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
    let right = forward.cross(camera_up(camera)).normalize_or(Vec3::X);
    (forward, right, right.cross(forward))
}

impl SkyBackdrop {
    fn new(map: Arc<EnvMap>, camera: &Camera, size: (u32, u32), rotation: f32, intensity: f32) -> Self {
        let (forward, right, up) = camera_basis(camera);
        let half_tangent = (camera.fov_y_degrees.to_radians() * 0.5).tan();
        Self {
            map,
            forward,
            right,
            up,
            spread: Vec2::new(half_tangent * size.0 as f32 / size.1 as f32, half_tangent),
            ortho: camera.ortho_height.is_some(),
            env_cos: rotation.cos(),
            env_sin: rotation.sin(),
            intensity: intensity.max(0.0),
        }
    }

    fn radiance(&self, x: u32, y: u32, size: (u32, u32)) -> Vec3 {
        let ndc = Vec2::new((x as f32 + 0.5) / size.0 as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / size.1 as f32 * 2.0);
        let direction = if self.ortho {
            self.forward
        } else {
            (self.forward + self.right * (ndc.x * self.spread.x) + self.up * (ndc.y * self.spread.y))
                .normalize_or(self.forward)
        };
        let rotated = Vec3::new(
            direction.x * self.env_cos - direction.z * self.env_sin,
            direction.y,
            direction.x * self.env_sin + direction.z * self.env_cos,
        );
        self.map.sample(rotated, 0.0) * self.intensity
    }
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

fn ingest_mesh(
    mesh: &crate::scene::Mesh,
    matrix: &Mat4,
    material: &Material,
    material_index: u32,
    tint: Vec4,
    triangles: &mut Vec<WTri>,
) -> Result<()> {
    check_transform(matrix)?;
    let determinant = matrix.determinant();
    let normal_matrix = Mat3::from_mat4(*matrix).inverse().transpose();
    let mirrored = determinant < 0.0;
    let world: Vec<WVertex> = (0..mesh.positions.len())
        .map(|index| WVertex {
            world: matrix.transform_point3(mesh.positions[index]),
            normal: (normal_matrix * mesh.normals[index]).normalize_or(Vec3::Y),
            uv: mesh.uvs.get(index).copied().unwrap_or(Vec2::ZERO),
            color: mesh.colors.get(index).copied().unwrap_or(Vec4::ONE) * tint,
        })
        .collect();
    let has_alpha =
        material.alpha_mode == crate::scene::AlphaMode::Auto && (tint.w < 1.0 || mesh.colors.iter().any(|c| c.w < 1.0));
    let casts_shadow = !material.is_transparent() && !has_alpha && !material.wireframe && material.cast_shadow;
    for face in mesh.indices.as_chunks::<3>().0 {
        let order = if mirrored { [face[0], face[2], face[1]] } else { [face[0], face[1], face[2]] };
        let mut vertices = order.map(|index| world[index as usize]);
        if material.flat_shading {
            let normal = face_normal(vertices[0].world, vertices[1].world, vertices[2].world);
            vertices.iter_mut().for_each(|vertex| vertex.normal = normal);
        }
        triangles.push(WTri { vertices, material: material_index, casts_shadow, sort_key: None });
    }
    Ok(())
}

fn ingest(
    object: &Object,
    camera: &Camera,
    viewport_height: f32,
    materials: &mut Vec<Material>,
    triangles: &mut Vec<WTri>,
) -> Result<()> {
    let eye = camera.position;
    match object {
        Object::Mesh { mesh, matrix, material } => {
            material.check()?;
            let mut mat = material.clone();
            if let Some(plane) = mat.clip_plane {
                mat.clip_plane = Some(check_clip_plane(plane)?);
            }
            let material_index = materials.len() as u32;
            materials.push(mat.clone());
            ingest_mesh(mesh, matrix, &mat, material_index, Vec4::ONE, triangles)?;
        }
        Object::InstancedMesh { mesh, matrix, material, instances } => {
            check_transform(matrix)?;
            material.check()?;
            if instances.is_empty() {
                return Ok(());
            }
            let mut mat = material.clone();
            if let Some(plane) = mat.clip_plane {
                mat.clip_plane = Some(check_clip_plane(plane)?);
            }
            let material_index = materials.len() as u32;
            materials.push(mat.clone());
            for inst in instances {
                let combined = *matrix * inst.matrix;
                ingest_mesh(mesh, &combined, &mat, material_index, inst.color, triangles)?;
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
                    sort_key: None,
                });
                triangles.push(WTri {
                    vertices: [corners[0], corners[2], corners[3]],
                    material: material_index,
                    casts_shadow: false,
                    sort_key: None,
                });
            }
        }
        Object::Points { positions, colors, sizes, size, color, size_attenuation, blending, texture, matrix } => {
            check_points(positions, colors, sizes, *size, *color, texture.as_deref(), matrix)?;
            if positions.is_empty() {
                return Ok(());
            }
            let material_index = materials.len() as u32;
            materials.push(points_material(*color, *blending, texture));
            point_quads(
                camera,
                viewport_height,
                positions,
                colors,
                sizes,
                *size,
                *size_attenuation,
                matrix,
                |vertices, sort_key| {
                    triangles.push(WTri {
                        vertices,
                        material: material_index,
                        casts_shadow: false,
                        sort_key: Some(sort_key),
                    });
                },
            );
        }
    }
    Ok(())
}

pub(crate) fn points_material(color: Vec4, blending: Blending, texture: &Option<Arc<Texture>>) -> Material {
    Material {
        color,
        roughness: 1.0,
        double_sided: true,
        unlit: true,
        blending,
        alpha_mode: AlphaMode::Blend,
        texture: texture.clone(),
        point_disc: texture.is_none(),
        ..Material::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn point_quads(
    camera: &Camera,
    viewport_height: f32,
    positions: &[Vec3],
    colors: &[Vec4],
    sizes: &[f32],
    size: f32,
    size_attenuation: bool,
    matrix: &Mat4,
    mut push_tri: impl FnMut([WVertex; 3], f32),
) {
    let (forward, right, up) = camera_basis(camera);
    let half_tan = (camera.fov_y_degrees.to_radians() * 0.5).tan();
    let ortho_scale = camera.ortho_height.map(|h| h / viewport_height);
    let normal = -forward;
    for (index, &local_pos) in positions.iter().enumerate() {
        let point_size = sizes.get(index).copied().unwrap_or(size);
        if point_size <= 0.0 {
            continue;
        }
        let world_center = matrix.transform_point3(local_pos);
        let cam_depth = (world_center - camera.position).dot(forward);
        let half = if size_attenuation {
            point_size * 0.5
        } else if let Some(scale) = ortho_scale {
            0.5 * point_size * scale
        } else {
            if cam_depth <= 0.0 {
                continue;
            }
            point_size * cam_depth * half_tan / viewport_height
        };
        let rx = right * half;
        let uy = up * half;
        let vertex_color = colors.get(index).copied().unwrap_or(Vec4::ONE);
        let make = |offset: Vec3, uv: Vec2| WVertex { world: world_center + offset, normal, uv, color: vertex_color };
        let bl = make(-rx - uy, Vec2::new(0.0, 1.0));
        let br = make(rx - uy, Vec2::new(1.0, 1.0));
        let tr = make(rx + uy, Vec2::new(1.0, 0.0));
        let tl = make(-rx + uy, Vec2::new(0.0, 0.0));
        let sort_key = cam_depth.abs() * cam_depth;
        push_tri([bl, br, tr], sort_key);
        push_tri([bl, tr, tl], sort_key);
    }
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

fn shadow_map(lights: &[Light], triangles: &[WTri], materials: &[Material], threads: usize) -> Option<ShadowMap> {
    let light = lights.iter().find(|light| light.kind == LightKind::Directional)?;
    let casters: Vec<([Vec3; 3], Option<Vec4>)> = triangles
        .iter()
        .filter(|tri| tri.casts_shadow)
        .map(|tri| (tri.vertices.map(|vertex| vertex.world), materials[tri.material as usize].clip_plane))
        .collect();
    if casters.is_empty() {
        return None;
    }
    let (center, radius) = if let Some(explicit) = light.shadow_bounds {
        (light.target, explicit.max(1e-3))
    } else {
        let catchers = triangles
            .iter()
            .filter(|tri| materials[tri.material as usize].shadow_catcher.is_some())
            .flat_map(|tri| tri.vertices.map(|vertex| vertex.world));
        let bounds: Vec<Vec3> = casters.iter().flat_map(|(verts, _)| verts.iter().copied()).chain(catchers).collect();
        let (low, high) = bounds.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(low, high), point| {
            (low.min(*point), high.max(*point))
        });
        let center = (low + high) / 2.0;
        let radius = bounds.iter().map(|point| point.distance(center)).fold(0.0f32, f32::max).max(1e-3);
        (center, radius)
    };
    let to_light = (light.position - light.target).normalize_or(Vec3::Y);
    let size = light.shadow_map_size.map_or(DEFAULT_SHADOW_SIZE, |s| s as usize);
    Some(ShadowMap::build(
        &casters,
        to_light,
        center,
        radius,
        size,
        light.shadow_softness,
        light.shadow_strength,
        threads,
    ))
}

fn paint(drawing: &Drawing, bins: &[Vec<u32>], size: (u32, u32), tiles_x: u32, threads: usize) -> Vec<Vec<[f32; 4]>> {
    let tile_count = bins.len();
    let workers = threads.clamp(1, tile_count);
    let next = AtomicUsize::new(0);
    let samples = drawing.samples as usize;
    let mut tiles: Vec<Vec<[f32; 4]>> = vec![Vec::new(); tile_count];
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
                        done.push((index, resolve_tile(tile, &color, samples)));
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

fn resolve_tile(tile: Tile, color: &[[f32; 4]], samples: usize) -> Vec<[f32; 4]> {
    let stride = tile.width as usize * samples;
    let weight = 1.0 / (samples * samples) as f32;
    let mut pixels = Vec::with_capacity((tile.width * tile.height) as usize);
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
            pixels.push(if sum[3] <= 0.0 { [0.0; 4] } else { sum.map(|channel| channel * weight) });
        }
    }
    pixels
}

struct Look {
    tone: ToneMapping,
    exposure: f32,
    background: Option<Vec4>,
    sky: Option<SkyBackdrop>,
}

pub(crate) const BLOOM_TAPS: i32 = 16;

pub(crate) fn bloom_weights() -> [f32; (2 * BLOOM_TAPS + 1) as usize] {
    let mut weights = [0.0f32; (2 * BLOOM_TAPS + 1) as usize];
    let mut total = 0.0;
    for (slot, tap) in weights.iter_mut().zip(-BLOOM_TAPS..=BLOOM_TAPS) {
        let x = tap as f32 / BLOOM_TAPS as f32;
        *slot = (-4.5 * x * x).exp();
        total += *slot;
    }
    weights.map(|weight| weight / total)
}

fn bright(pixel: [f32; 4], exposure: f32, threshold: f32) -> Vec3 {
    if pixel[3] <= 0.0 {
        return Vec3::ZERO;
    }
    let straight = Vec3::new(pixel[0], pixel[1], pixel[2]) * exposure / pixel[3];
    let brightness = straight.max_element();
    let knee = (threshold * 0.25).max(1e-4);
    let soft_raw = (brightness - threshold + knee).clamp(0.0, 2.0 * knee);
    let soft = soft_raw * soft_raw / (4.0 * knee);
    let contribution = soft.max(brightness - threshold) / brightness.max(1e-4);
    straight * contribution.max(0.0) * pixel[3]
}

fn blur_pass(source: &[Vec3], size: (u32, u32), step: f32, horizontal: bool, threads: usize) -> Vec<Vec3> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let weights = bloom_weights();
    let mut out = vec![Vec3::ZERO; source.len()];
    let rows = height.div_ceil(threads.clamp(1, height));
    std::thread::scope(|scope| {
        for (band, chunk) in out.chunks_mut(rows * width).enumerate() {
            scope.spawn(move || {
                for (offset, cell) in chunk.iter_mut().enumerate() {
                    let (x, y) = ((band * rows * width + offset) % width, (band * rows * width + offset) / width);
                    let (along, limit) = if horizontal { (x, width) } else { (y, height) };
                    let fetch = |at: i64| {
                        if at < 0 || at >= limit as i64 {
                            return Vec3::ZERO;
                        }
                        let at = at as usize;
                        if horizontal { source[y * width + at] } else { source[at * width + x] }
                    };
                    let mut sum = Vec3::ZERO;
                    for (weight, tap) in weights.iter().zip(-BLOOM_TAPS..=BLOOM_TAPS) {
                        let position = along as f32 + tap as f32 * step;
                        let base = position.floor();
                        let fraction = position - base;
                        let base = base as i64;
                        sum += fetch(base).lerp(fetch(base + 1), fraction) * *weight;
                    }
                    *cell = sum;
                }
            });
        }
    });
    out
}

fn glow(radiance: &[[f32; 4]], size: (u32, u32), exposure: f32, bloom: Bloom, threads: usize) -> Vec<Vec3> {
    let bright: Vec<Vec3> = radiance.iter().map(|pixel| bright(*pixel, exposure, bloom.threshold)).collect();
    let step = bloom.radius * size.1 as f32 / BLOOM_TAPS as f32;
    let across = blur_pass(&bright, size, step, true, threads);
    blur_pass(&across, size, step, false, threads)
}

fn finish(radiance: &[[f32; 4]], size: (u32, u32), look: Look, bloom: Option<Bloom>, threads: usize) -> Image {
    let glow = bloom.map(|bloom| (glow(radiance, size, look.exposure, bloom, threads), bloom.intensity));
    let mut rgba = vec![0u8; radiance.len() * 4];
    for (index, (pixel, out)) in radiance.iter().zip(rgba.as_chunks_mut::<4>().0).enumerate() {
        let mut rgb = Vec3::new(pixel[0], pixel[1], pixel[2]) * look.exposure;
        let mut alpha = pixel[3];
        if let Some((glow, intensity)) = &glow {
            let light = glow[index] * *intensity;
            rgb += light;
            alpha = (alpha + light.max_element() * (1.0 - alpha)).clamp(0.0, 1.0);
        }
        let sky = look.sky.as_ref().map(|sky| sky.radiance(index as u32 % size.0, index as u32 / size.0, size));
        out.copy_from_slice(&encode_pixel(rgb, alpha, &look, sky));
    }
    Image { width: size.0, height: size.1, rgba }
}

const SRGB_STEPS: usize = 1 << 15;

fn srgb_curve() -> &'static [u8] {
    static CURVE: OnceLock<Vec<u8>> = OnceLock::new();
    CURVE.get_or_init(|| {
        (0..=SRGB_STEPS).map(|step| (linear_to_srgb(step as f32 / SRGB_STEPS as f32) * 255.0).round() as u8).collect()
    })
}

fn encode_pixel(premultiplied: Vec3, alpha: f32, look: &Look, sky: Option<Vec3>) -> [u8; 4] {
    let scene = if alpha > 0.0 { tone_map(look.tone, premultiplied / alpha) * alpha } else { Vec3::ZERO };
    let (rgb, alpha) = match sky {
        Some(radiance) => (scene + tone_map(look.tone, radiance * look.exposure) * (1.0 - alpha), 1.0),
        None => match look.background {
            Some(backdrop) => {
                let behind = 1.0 - alpha;
                (scene + backdrop.truncate() * backdrop.w * behind, alpha + backdrop.w * behind)
            }
            None => (scene, alpha),
        },
    };
    let straight = if alpha > 0.0 { rgb / alpha } else { Vec3::ZERO };
    let curve = srgb_curve();
    let encode = |channel: f32| curve[(channel.clamp(0.0, 1.0) * SRGB_STEPS as f32 + 0.5) as usize];
    [encode(straight.x), encode(straight.y), encode(straight.z), (alpha.clamp(0.0, 1.0) * 255.0).round() as u8]
}

fn compose(tiles: &[Vec<[f32; 4]>], size: (u32, u32)) -> Vec<[f32; 4]> {
    let tiles_x = size.0.div_ceil(TILE);
    let mut radiance = vec![[0.0f32; 4]; size.0 as usize * size.1 as usize];
    for (index, pixels) in tiles.iter().enumerate() {
        let tile = tile_rect(index, tiles_x, size);
        for py in 0..tile.height {
            for px in 0..tile.width {
                let offset = (tile.y + py) as usize * size.0 as usize + (tile.x + px) as usize;
                radiance[offset] = pixels[(py * tile.width + px) as usize];
            }
        }
    }
    radiance
}

fn aces(color: Vec3) -> Vec3 {
    let input = Mat3::from_cols(
        Vec3::new(0.59719, 0.07600, 0.02840),
        Vec3::new(0.35458, 0.90834, 0.13383),
        Vec3::new(0.04823, 0.01566, 0.83777),
    );
    let output = Mat3::from_cols(
        Vec3::new(1.60475, -0.10208, -0.00327),
        Vec3::new(-0.53108, 1.10813, -0.07276),
        Vec3::new(-0.07367, -0.00605, 1.07602),
    );
    let v = input * color.max(Vec3::ZERO);
    let a = v * (v + Vec3::splat(0.0245786)) - Vec3::splat(0.000090537);
    let b = v * (0.983729 * v + Vec3::splat(0.432951)) + Vec3::splat(0.238081);
    (output * (a / b)).clamp(Vec3::ZERO, Vec3::ONE)
}

fn tone_map(tone: ToneMapping, color: Vec3) -> Vec3 {
    match tone {
        ToneMapping::Aces => aces(color),
        ToneMapping::Linear => color.clamp(Vec3::ZERO, Vec3::ONE),
        ToneMapping::Neutral => neutral(color.max(Vec3::ZERO)),
    }
}

// why: Khronos PBR Neutral keeps hue and saturation below 0.76 so brand colours survive; constants are its spec's.
fn neutral(color: Vec3) -> Vec3 {
    const START: f32 = 0.8 - 0.04;
    const DESATURATION: f32 = 0.15;
    let low = color.min_element();
    let offset = if low < 0.08 { low - 6.25 * low * low } else { 0.04 };
    let color = color - Vec3::splat(offset);
    let peak = color.max_element();
    if peak < START {
        return color.clamp(Vec3::ZERO, Vec3::ONE);
    }
    let room = 1.0 - START;
    let new_peak = 1.0 - room * room / (peak + room - START);
    let color = color * (new_peak / peak);
    let fade = 1.0 - 1.0 / (DESATURATION * (peak - new_peak) + 1.0);
    color.lerp(Vec3::splat(new_peak), fade).clamp(Vec3::ZERO, Vec3::ONE)
}
