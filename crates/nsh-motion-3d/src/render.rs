use std::f32::consts::TAU;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};

use crate::env_map::EnvMap;
use crate::error::{Error, Result};
use crate::raster::{self, Drawing, ReflectorTarget, TILE, Tile, TileSamples, WTri, WVertex};
use crate::refraction::{Mip, Refraction};
use crate::scene::{
    AlphaMode, Blending, Bloom, Camera, Dof, Fog, Light, Material, Object, PostFx, Scene, Ssao, Texture, ToneMapping,
    check_clip_plane, check_lights, check_points, check_reflector, check_sprite, check_transform, linear_to_srgb,
};
use crate::shade::Lighting;
use crate::shadow::{self, LightShadow};

pub(crate) const MAX_SIDE: u32 = 8192;

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn check_image_size(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(Error::new(format!(
            "Scene3D: the image is {width}x{height}: each side must be from 1 to {MAX_SIDE}"
        )));
    }
    Ok(())
}

pub fn render(scene: &Scene, width: u32, height: u32, threads: usize) -> Result<Image> {
    let (radiance, look, active_post) = render_radiance(scene, width, height, threads)?;
    let image = finish(&radiance, (width, height), look, scene.bloom, threads);
    Ok(match active_post {
        Some(post) => apply_post(&image, &post, threads),
        None => image,
    })
}

pub fn render_scenes(scenes: &[&Scene], width: u32, height: u32, threads: usize) -> Result<Image> {
    let Some((&first, rest)) = scenes.split_first() else {
        return Err(Error::new("Scene3D: motionBlur needs at least 1 scene"));
    };
    if rest.is_empty() {
        return render(first, width, height, threads);
    }
    check_image_size(width, height)?;
    let weight = 1.0 / scenes.len() as f32;
    let mut accum = vec![[0.0f32; 4]; width as usize * height as usize];
    for &scene in scenes {
        let (radiance, look, _) = render_radiance(scene, width, height, threads)?;
        if look.sky.is_some() {
            let folded = snapshot(&radiance, &look, (width, height));
            for (dst, src) in accum.iter_mut().zip(&folded) {
                dst[0] += src.x * weight;
                dst[1] += src.y * weight;
                dst[2] += src.z * weight;
                dst[3] += src.w * weight;
            }
        } else {
            for (dst, src) in accum.iter_mut().zip(&radiance) {
                dst[0] += src[0] * weight;
                dst[1] += src[1] * weight;
                dst[2] += src[2] * weight;
                dst[3] += src[3] * weight;
            }
        }
    }
    let center = scenes[scenes.len() / 2];
    let final_look = Look {
        tone: center.tone_mapping,
        exposure: center.exposure,
        background: center.background,
        sky: None,
    };
    let active_post = center.post.as_ref().filter(|post| post.is_active());
    let image = finish(&accum, (width, height), final_look, center.bloom, threads);
    Ok(match active_post {
        Some(post) => apply_post(&image, post, threads),
        None => image,
    })
}

fn render_radiance(scene: &Scene, width: u32, height: u32, threads: usize) -> Result<(Vec<[f32; 4]>, Look, Option<PostFx>)> {
    check_image_size(width, height)?;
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
    let mut reflector_specs = Vec::new();
    for object in &scene.objects {
        check_material(object)?;
        if matches!(object, Object::Mesh { material, .. } | Object::InstancedMesh { material, .. } if material.shader.is_some())
        {
            return Err(Error::new("Material: custom WGSL shader material requires the GPU renderer (--renderer gpu)"));
        }
        if let Object::Reflector { width, depth, matrix, color, reflectivity, fresnel, roughness } = *object {
            if reflectivity > 0.0 {
                reflector_specs.push((width, depth, matrix, color, reflectivity, fresnel, roughness));
            }
            continue;
        }
        ingest(object, &camera, height as f32, &mut materials, &mut triangles)?;
    }
    if !(scene.exposure.is_finite() && scene.exposure > 0.0) {
        return Err(Error::new(format!("Scene3D: exposure must be above 0, not {}", scene.exposure)));
    }
    scene.check_sky()?;
    if let Some(ssao) = scene.ssao {
        ssao.check()?;
    }
    if let Some(dof) = scene.dof {
        dof.check()?;
    }
    if let Some(post) = &scene.post {
        post.check()?;
    }
    if let Some(fog) = scene.fog {
        fog.check()?;
    }
    if let Some(blur) = scene.motion_blur {
        blur.check()?;
    }
    let active_ssao = scene.ssao.filter(|ssao| ssao.intensity > 0.0);
    let active_dof = scene.dof.filter(Dof::is_active);
    let active_post = scene.post.as_ref().filter(|post| post.is_active());
    check_lights(&scene.lights)?;
    let shadows = if scene.shadows { shadows(&scene.lights, &triangles, &materials, threads)? } else { Vec::new() };
    let lighting = Lighting::new(
        &scene.lights,
        scene.environment,
        scene.env_map.clone(),
        scene.env_intensity,
        scene.env_rotation,
        shadows,
    )?;
    let tiles_x = width.div_ceil(TILE);
    let tiles_y = height.div_ceil(TILE);

    let look = Look {
        tone: scene.tone_mapping,
        exposure: scene.exposure,
        background: scene.background,
        sky: scene
            .background_environment
            .then(|| {
                scene.env_map.clone().map(|map| {
                    SkyBackdrop::new(
                        map,
                        &camera,
                        (width, height),
                        scene.sky_rotation(),
                        scene.env_intensity,
                        scene.sky_level(),
                    )
                })
            })
            .flatten(),
    };
    let mut reflectors: Vec<ReflectorTarget> = Vec::new();
    if !reflector_specs.is_empty() {
        let reflect_tris: Vec<WTri> = triangles
            .iter()
            .copied()
            .filter(|tri| {
                let mat = &materials[tri.material as usize];
                mat.transmission <= 0.0 && mat.shadow_catcher.is_none()
            })
            .collect();
        let active_fog = scene.fog.filter(Fog::is_active);
        for (rw, rd, matrix, color, reflectivity, fresnel, roughness) in reflector_specs {
            let (origin, normal, clip_plane) = reflector_plane(&matrix);
            if normal.dot(camera.position - origin) <= 0.0 {
                continue;
            }
            let reflect = reflection_matrix(normal, origin);
            let reflect_vp = view_projection * reflect;
            let reflect_eye = reflect.transform_point3(camera.position);
            let mut reflect_screen =
                raster::project_with_winding(&reflect_tris, &materials, reflect_vp, reflect_eye, (width, height), true);
            raster::order(&mut reflect_screen);
            let reflect_drawing = Drawing {
                triangles: &reflect_screen,
                materials: &materials,
                lighting: &lighting,
                eye: reflect_eye,
                samples: scene.antialias,
                fog: active_fog,
                refraction: None,
                reflect_clip: Some(clip_plane),
                reflectors: &[],
            };
            let painted = paint(
                &reflect_drawing,
                &bins(&reflect_screen, tiles_x, tiles_y),
                (width, height),
                tiles_x,
                threads,
                None,
                false,
                false,
            );
            let reflect_look = Look {
                tone: look.tone,
                exposure: look.exposure,
                background: look.background,
                sky: look.sky.as_ref().map(|sky| sky.reflected(reflect)),
            };
            let mip = Mip {
                width,
                height,
                texels: snapshot(&compose_tiles(&painted.pixels, (width, height)), &reflect_look, (width, height)),
            };
            let index = reflectors.len();
            reflectors.push(ReflectorTarget {
                color,
                reflectivity,
                fresnel,
                roughness,
                snapshot: Refraction::with_reflector_mips(mip, view_projection, roughness > 0.0, threads),
            });
            let material_index = materials.len() as u32;
            materials.push(Material { color: color.extend(1.0), unlit: true, ..Material::default() });
            for vertices in reflector_quad(rw, rd, &matrix, normal) {
                triangles.push(WTri {
                    vertices,
                    material: material_index,
                    casts_shadow: false,
                    sort_key: None,
                    reflector: Some(index),
                });
            }
        }
    }
    let mut screen = raster::project(&triangles, &materials, view_projection, camera.position, (width, height));
    raster::order(&mut screen);
    let mut drawing = Drawing {
        triangles: &screen,
        materials: &materials,
        lighting: &lighting,
        eye: camera.position,
        samples: scene.antialias,
        fog: scene.fog.filter(Fog::is_active),
        refraction: None,
        reflect_clip: None,
        reflectors: &reflectors,
    };
    let capture_depth = active_ssao.is_some() || active_dof.is_some();
    let (mut radiance, depth) = match screen.iter().position(|tri| tri.transparent) {
        Some(split) if screen[split..].iter().any(|tri| tri.refractive) => {
            let (opaque, transparent) = screen.split_at(split);
            drawing.triangles = opaque;
            let painted =
                paint(&drawing, &bins(opaque, tiles_x, tiles_y), (width, height), tiles_x, threads, None, true, false);
            let refraction = Refraction::new(
                Mip {
                    width,
                    height,
                    texels: snapshot(&compose_tiles(&painted.pixels, (width, height)), &look, (width, height)),
                },
                view_projection,
                threads,
            );
            drawing.triangles = transparent;
            drawing.refraction = Some(&refraction);
            let overlaid = paint(
                &drawing,
                &bins(transparent, tiles_x, tiles_y),
                (width, height),
                tiles_x,
                threads,
                Some(&painted.samples),
                false,
                capture_depth,
            );
            let depth = if capture_depth { Some(compose_tiles(&overlaid.depths, (width, height))) } else { None };
            (compose_tiles(&overlaid.pixels, (width, height)), depth)
        }
        _ => {
            let painted = paint(
                &drawing,
                &bins(&screen, tiles_x, tiles_y),
                (width, height),
                tiles_x,
                threads,
                None,
                false,
                capture_depth,
            );
            let depth = if capture_depth { Some(compose_tiles(&painted.depths, (width, height))) } else { None };
            (compose_tiles(&painted.pixels, (width, height)), depth)
        }
    };
    if let (Some(ssao), Some(depth)) = (active_ssao, depth.as_deref()) {
        apply_ssao(&mut radiance, depth, (width, height), projection, ssao, camera.ortho_height.is_some(), threads);
    }
    if let (Some(dof), Some(depth)) = (active_dof, depth.as_deref()) {
        radiance = apply_dof(&radiance, depth, (width, height), &camera, dof, threads);
    }
    Ok((radiance, look, active_post.cloned()))
}

fn bins(triangles: &[raster::ScreenTri], tiles_x: u32, tiles_y: u32) -> Vec<Vec<u32>> {
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); (tiles_x * tiles_y) as usize];
    for (index, tri) in triangles.iter().enumerate() {
        let [min_x, min_y, max_x, max_y] = tri.bounds;
        for ty in min_y / TILE..=(max_y - 1) / TILE {
            for tx in min_x / TILE..=(max_x - 1) / TILE {
                bins[(ty * tiles_x + tx) as usize].push(index as u32);
            }
        }
    }
    bins
}

fn snapshot(radiance: &[[f32; 4]], look: &Look, size: (u32, u32)) -> Vec<Vec4> {
    radiance
        .iter()
        .enumerate()
        .map(|(index, pixel)| {
            let behind = 1.0 - pixel[3];
            let (x, y) = (index as u32 % size.0, index as u32 / size.0);
            let (rgb, alpha) = match (&look.sky, look.background) {
                (Some(sky), _) => (sky.radiance(x, y, size), 1.0),
                (None, Some(backdrop)) => (backdrop.truncate() * backdrop.w, pixel[3] + backdrop.w * behind),
                (None, None) => (Vec3::ZERO, pixel[3]),
            };
            Vec4::new(pixel[0], pixel[1], pixel[2], alpha) + rgb.extend(0.0) * behind
        })
        .collect()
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
    level: f32,
}

pub(crate) fn camera_basis(camera: &Camera) -> (Vec3, Vec3, Vec3) {
    let forward = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
    let right = forward.cross(camera_up(camera)).normalize_or(Vec3::X);
    (forward, right, right.cross(forward))
}

impl SkyBackdrop {
    fn new(map: Arc<EnvMap>, camera: &Camera, size: (u32, u32), rotation: f32, intensity: f32, level: f32) -> Self {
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
            level,
        }
    }

    fn reflected(&self, matrix: Mat4) -> Self {
        Self {
            map: self.map.clone(),
            forward: matrix.transform_vector3(self.forward),
            right: matrix.transform_vector3(self.right),
            up: matrix.transform_vector3(self.up),
            spread: self.spread,
            ortho: self.ortho,
            env_cos: self.env_cos,
            env_sin: self.env_sin,
            intensity: self.intensity,
            level: self.level,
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
        self.map.sample(rotated, self.level) * self.intensity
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
        triangles.push(WTri { vertices, material: material_index, casts_shadow, sort_key: None, reflector: None });
    }
    Ok(())
}

pub(crate) fn check_material(object: &Object) -> Result<()> {
    match object {
        Object::Mesh { material, .. } | Object::InstancedMesh { material, .. } => material.check(),
        Object::Reflector { width, depth, matrix, color, reflectivity, fresnel, roughness } => {
            check_reflector(*width, *depth, *color, *reflectivity, *fresnel, *roughness, matrix)
        }
        Object::Line { .. } | Object::Points { .. } | Object::Sprite { .. } => Ok(()),
    }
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
                    reflector: None,
                });
                triangles.push(WTri {
                    vertices: [corners[0], corners[2], corners[3]],
                    material: material_index,
                    casts_shadow: false,
                    sort_key: None,
                    reflector: None,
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
                        reflector: None,
                    });
                },
            );
        }
        Object::Sprite {
            position,
            size,
            center,
            rotation,
            color,
            size_attenuation,
            blending,
            depth_test,
            texture,
            matrix,
        } => {
            check_sprite(*position, *size, *center, *rotation, *color, texture.as_deref(), matrix)?;
            let material_index = materials.len() as u32;
            materials.push(sprite_material(*color, *blending, *depth_test, texture));
            sprite_quad(
                camera,
                viewport_height,
                *position,
                *size,
                *center,
                *rotation,
                *size_attenuation,
                matrix,
                |vertices, sort_key| {
                    triangles.push(WTri {
                        vertices,
                        material: material_index,
                        casts_shadow: false,
                        sort_key: Some(sort_key),
                        reflector: None,
                    });
                },
            );
        }
        Object::Reflector { .. } => {}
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

pub(crate) fn sprite_material(
    color: Vec4,
    blending: Blending,
    depth_test: bool,
    texture: &Option<Arc<Texture>>,
) -> Material {
    Material {
        color,
        roughness: 1.0,
        double_sided: true,
        unlit: true,
        blending,
        alpha_mode: AlphaMode::Blend,
        texture: texture.clone(),
        depth_test,
        ..Material::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sprite_quad(
    camera: &Camera,
    viewport_height: f32,
    position: Vec3,
    size: Vec2,
    center: Vec2,
    rotation: f32,
    size_attenuation: bool,
    matrix: &Mat4,
    mut push_tri: impl FnMut([WVertex; 3], f32),
) {
    let (forward, right, up) = camera_basis(camera);
    let half_tan = (camera.fov_y_degrees.to_radians() * 0.5).tan();
    let world_center = matrix.transform_point3(position);
    let cam_depth = (world_center - camera.position).dot(forward);
    let scale_xy = Vec2::new(matrix.x_axis.truncate().length(), matrix.y_axis.truncate().length());
    let effective_size = size * scale_xy;
    let world_size = if size_attenuation {
        effective_size
    } else if let Some(ortho_height) = camera.ortho_height {
        effective_size * (ortho_height / viewport_height)
    } else {
        if cam_depth <= 0.0 {
            return;
        }
        effective_size * (2.0 * cam_depth * half_tan / viewport_height)
    };
    let (sin_r, cos_r) = rotation.sin_cos();
    let axis_x = right * cos_r + up * sin_r;
    let axis_y = -right * sin_r + up * cos_r;
    let normal = -forward;
    let x0 = -center.x * world_size.x;
    let x1 = (1.0 - center.x) * world_size.x;
    let y0 = -center.y * world_size.y;
    let y1 = (1.0 - center.y) * world_size.y;
    let make = |lx: f32, ly: f32, uv: Vec2| WVertex {
        world: world_center + axis_x * lx + axis_y * ly,
        normal,
        uv,
        color: Vec4::ONE,
    };
    let bl = make(x0, y0, Vec2::new(0.0, 1.0));
    let br = make(x1, y0, Vec2::new(1.0, 1.0));
    let tr = make(x1, y1, Vec2::new(1.0, 0.0));
    let tl = make(x0, y1, Vec2::new(0.0, 0.0));
    let sort_key = cam_depth.abs() * cam_depth;
    push_tri([bl, br, tr], sort_key);
    push_tri([bl, tr, tl], sort_key);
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

pub(crate) fn reflector_plane(matrix: &Mat4) -> (Vec3, Vec3, Vec4) {
    let origin = matrix.transform_point3(Vec3::ZERO);
    let normal_matrix = Mat3::from_mat4(*matrix).inverse().transpose();
    let normal = (normal_matrix * Vec3::Y).normalize_or(Vec3::Y);
    (origin, normal, normal.extend(-normal.dot(origin)))
}

pub(crate) fn reflection_matrix(normal: Vec3, origin: Vec3) -> Mat4 {
    let d = -normal.dot(origin);
    Mat4::from_cols(
        Vec4::new(1.0 - 2.0 * normal.x * normal.x, -2.0 * normal.y * normal.x, -2.0 * normal.z * normal.x, 0.0),
        Vec4::new(-2.0 * normal.x * normal.y, 1.0 - 2.0 * normal.y * normal.y, -2.0 * normal.z * normal.y, 0.0),
        Vec4::new(-2.0 * normal.x * normal.z, -2.0 * normal.y * normal.z, 1.0 - 2.0 * normal.z * normal.z, 0.0),
        Vec4::new(-2.0 * d * normal.x, -2.0 * d * normal.y, -2.0 * d * normal.z, 1.0),
    )
}

pub(crate) fn reflector_quad(width: f32, depth: f32, matrix: &Mat4, normal: Vec3) -> [[WVertex; 3]; 2] {
    let (hw, hd) = (width * 0.5, depth * 0.5);
    let make = |x: f32, z: f32, uv: Vec2| WVertex {
        world: matrix.transform_point3(Vec3::new(x, 0.0, z)),
        normal,
        uv,
        color: Vec4::ONE,
    };
    let bl = make(-hw, hd, Vec2::new(0.0, 1.0));
    let br = make(hw, hd, Vec2::new(1.0, 1.0));
    let tr = make(hw, -hd, Vec2::new(1.0, 0.0));
    let tl = make(-hw, -hd, Vec2::new(0.0, 0.0));
    if matrix.determinant() < 0.0 { [[bl, tr, br], [bl, tl, tr]] } else { [[bl, br, tr], [bl, tr, tl]] }
}

pub(crate) fn reflector_strength(reflectivity: f32, fresnel: f32, nv: f32) -> f32 {
    (reflectivity * (1.0 + fresnel * (1.0 - nv).powi(5))).clamp(0.0, 1.0)
}

pub(crate) fn face_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    (b - a).cross(c - a).normalize_or(Vec3::Y)
}

fn shadows(lights: &[Light], triangles: &[WTri], materials: &[Material], threads: usize) -> Result<Vec<LightShadow>> {
    let casters: Vec<([Vec3; 3], Option<Vec4>)> = triangles
        .iter()
        .filter(|tri| tri.casts_shadow)
        .map(|tri| (tri.vertices.map(|vertex| vertex.world), materials[tri.material as usize].clip_plane))
        .collect();
    if casters.is_empty() || !lights.iter().any(shadow::casts) {
        return Ok(Vec::new());
    }
    let catchers = triangles
        .iter()
        .filter(|tri| materials[tri.material as usize].shadow_catcher.is_some())
        .flat_map(|tri| tri.vertices.map(|vertex| vertex.world));
    let (center, radius) = shadow::scene_bounds(casters.iter().flat_map(|(verts, _)| verts.iter().copied()).chain(catchers));
    Ok(shadow::plan(lights, center, radius)?
        .into_iter()
        .map(|plan| LightShadow::rasterize(plan, &casters, threads))
        .collect())
}

struct Painted {
    pixels: Vec<Vec<[f32; 4]>>,
    samples: Vec<TileSamples>,
    depths: Vec<Vec<f32>>,
}
fn paint(
    drawing: &Drawing,
    bins: &[Vec<u32>],
    size: (u32, u32),
    tiles_x: u32,
    threads: usize,
    prior: Option<&[TileSamples]>,
    retain: bool,
    capture_depth: bool,
) -> Painted {
    let tile_count = bins.len();
    let workers = threads.clamp(1, tile_count);
    let next = AtomicUsize::new(0);
    let samples = drawing.samples as usize;
    let mut tiles: Vec<Vec<[f32; 4]>> = vec![Vec::new(); tile_count];
    let mut kept: Vec<TileSamples> = Vec::new();
    let mut depth_tiles: Vec<Vec<f32>> = if capture_depth { vec![Vec::new(); tile_count] } else { Vec::new() };
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let cells = (TILE as usize * samples).pow(2);
                    let mut depth = vec![f32::INFINITY; cells];
                    let mut color = vec![[0.0f32; 4]; cells];
                    let mut done = Vec::new();
                    let mut retained = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= tile_count {
                            break;
                        }
                        let tile = tile_rect(index, tiles_x, size);
                        raster::draw_tile(
                            drawing,
                            tile,
                            &bins[index],
                            &mut depth,
                            &mut color,
                            prior.map(|prior| &prior[index]),
                        );
                        let tile_depth =
                            if capture_depth { resolve_tile_depth(tile, &depth, samples) } else { Vec::new() };
                        done.push((index, resolve_tile(tile, &color, samples), tile_depth));
                        if retain {
                            let count = (tile.width as usize * samples) * (tile.height as usize * samples);
                            retained.push((
                                index,
                                TileSamples { depth: depth[..count].to_vec(), color: color[..count].to_vec() },
                            ));
                        }
                    }
                    (done, retained)
                })
            })
            .collect();
        for handle in handles {
            let (done, retained) = handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            for (index, pixels, tile_depth) in done {
                tiles[index] = pixels;
                if capture_depth {
                    depth_tiles[index] = tile_depth;
                }
            }
            for (index, samples) in retained {
                kept.resize(kept.len().max(index + 1), TileSamples::default());
                kept[index] = samples;
            }
        }
    });
    Painted { pixels: tiles, samples: kept, depths: depth_tiles }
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

fn resolve_tile_depth(tile: Tile, depth: &[f32], samples: usize) -> Vec<f32> {
    let stride = tile.width as usize * samples;
    let mut pixels = Vec::with_capacity((tile.width * tile.height) as usize);
    for py in 0..tile.height as usize {
        for px in 0..tile.width as usize {
            let mut closest = 1.0f32;
            for sy in 0..samples {
                for sx in 0..samples {
                    let d = depth[(py * samples + sy) * stride + px * samples + sx];
                    if d < closest {
                        closest = d;
                    }
                }
            }
            pixels.push(closest.clamp(0.0, 1.0));
        }
    }
    pixels
}

const DOF_TAPS: usize = 32;
const DOF_GOLDEN_ANGLE: f32 = 2.399_963_2;

fn dof_kernel() -> &'static [(f32, f32, f32); DOF_TAPS] {
    static KERNEL: OnceLock<[(f32, f32, f32); DOF_TAPS]> = OnceLock::new();
    KERNEL.get_or_init(|| {
        std::array::from_fn(|i| {
            let r = ((i as f32 + 0.5) / DOF_TAPS as f32).sqrt();
            let (s, c) = (i as f32 * DOF_GOLDEN_ANGLE).sin_cos();
            (r * c, r * s, r)
        })
    })
}

fn linearize_depth(d: f32, near: f32, far: f32, ortho: bool) -> f32 {
    let d = d.clamp(0.0, 1.0);
    if ortho { near + d * (far - near) } else { (near * far) / (far - d * (far - near)).max(1e-6) }
}

fn compute_coc(linear_depth: f32, dof: Dof, max_blur_px: f32) -> f32 {
    ((linear_depth - dof.focus_distance).abs() * dof.aperture / linear_depth.max(1e-4)).clamp(0.0, 1.0) * max_blur_px
}

fn sample_dof_tap(radiance: &[[f32; 4]], depth: &[f32], width: usize, height: usize, px: f32, py: f32) -> (Vec4, f32) {
    let x = px - 0.5;
    let y = py - 0.5;
    let x0f = x.floor();
    let y0f = y.floor();
    let fx = x - x0f;
    let fy = y - y0f;
    let max_x = width as i64 - 1;
    let max_y = height as i64 - 1;
    let x0 = (x0f as i64).clamp(0, max_x) as usize;
    let x1 = (x0f as i64 + 1).clamp(0, max_x) as usize;
    let y0 = (y0f as i64).clamp(0, max_y) as usize;
    let y1 = (y0f as i64 + 1).clamp(0, max_y) as usize;
    let load = |ix: usize, iy: usize| Vec4::from_array(radiance[iy * width + ix]);
    let top = load(x0, y0).lerp(load(x1, y0), fx);
    let bottom = load(x0, y1).lerp(load(x1, y1), fx);
    let min_depth =
        depth[y0 * width + x0].min(depth[y0 * width + x1]).min(depth[y1 * width + x0]).min(depth[y1 * width + x1]);
    (top.lerp(bottom, fy), min_depth)
}

fn apply_dof(
    radiance: &[[f32; 4]],
    depth: &[f32],
    size: (u32, u32),
    camera: &Camera,
    dof: Dof,
    threads: usize,
) -> Vec<[f32; 4]> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let ortho = camera.ortho_height.is_some();
    let max_blur_px = dof.max_blur * height as f32;
    let kernel = dof_kernel();
    let mut out = vec![[0.0f32; 4]; radiance.len()];
    let rows = height.div_ceil(threads.clamp(1, height));
    std::thread::scope(|scope| {
        for (band, chunk) in out.chunks_mut(rows * width).enumerate() {
            scope.spawn(move || {
                for (offset, cell) in chunk.iter_mut().enumerate() {
                    let index = band * rows * width + offset;
                    let (x, y) = (index % width, index / width);
                    let center_col = Vec4::from_array(radiance[index]);
                    let center_z = linearize_depth(depth[index], camera.near, camera.far, ortho);
                    let center_coc = compute_coc(center_z, dof, max_blur_px);
                    if center_coc <= 1e-4 {
                        *cell = center_col.to_array();
                        continue;
                    }
                    let cx = x as f32 + 0.5;
                    let cy = y as f32 + 0.5;
                    let mut acc = center_col.max(Vec4::ZERO);
                    let mut total_w = 1.0f32;
                    for &(ox, oy, r) in kernel {
                        let sx = cx + ox * center_coc;
                        let sy = cy + oy * center_coc;
                        let (sample_col, sample_d) = sample_dof_tap(radiance, depth, width, height, sx, sy);
                        let sample_col = sample_col.max(Vec4::ZERO);
                        let sample_z = linearize_depth(sample_d, camera.near, camera.far, ortho);
                        let sample_coc = compute_coc(sample_z, dof, max_blur_px);
                        let w = if sample_z < center_z {
                            let depth_blend = smoothstep(0.0, 0.05 * center_z.max(1e-4), center_z - sample_z);
                            let dist = r * center_coc;
                            let fg_w = smoothstep(0.0, 1.0, sample_coc / dist.max(1.0));
                            1.0 + (fg_w - 1.0) * depth_blend
                        } else {
                            1.0
                        };
                        acc += sample_col * w;
                        total_w += w;
                    }
                    *cell = (acc / total_w).to_array();
                }
            });
        }
    });
    out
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

fn grain_hash(px: u32, py: u32, seed: u32) -> f32 {
    let mut h = px.wrapping_mul(0x9E37_79B1) ^ py.wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h >> 8) as f32 * (2.0 / 16_777_215.0) - 1.0
}

fn sample_post_channel(rgba: &[u8], width: usize, height: usize, uv: Vec2, channel: usize) -> f32 {
    let fx = uv.x * width as f32 - 0.5;
    let fy = uv.y * height as f32 - 0.5;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let max_x = width as i32 - 1;
    let max_y = height as i32 - 1;
    let fetch = |x: i32, y: i32| {
        let cx = x.clamp(0, max_x) as usize;
        let cy = y.clamp(0, max_y) as usize;
        f32::from(rgba[(cy * width + cx) * 4 + channel]) / 255.0
    };
    let c00 = fetch(x0, y0);
    let c10 = fetch(x0 + 1, y0);
    let c01 = fetch(x0, y0 + 1);
    let c11 = fetch(x0 + 1, y0 + 1);
    let top = c00 + (c10 - c00) * tx;
    let bottom = c01 + (c11 - c01) * tx;
    top + (bottom - top) * ty
}

fn apply_post(image: &Image, post: &PostFx, threads: usize) -> Image {
    let (width, height) = (image.width as usize, image.height as usize);
    let src = &image.rgba;
    let mut out = vec![0u8; src.len()];
    let rows = height.div_ceil(threads.clamp(1, height));
    let inv_size = Vec2::new(1.0 / width as f32, 1.0 / height as f32);
    let sqrt2 = std::f32::consts::SQRT_2;
    let lut = post.lut.as_deref().filter(|_| post.lut_intensity > 0.0);
    std::thread::scope(|scope| {
        for (band, chunk) in out.chunks_mut(rows * width * 4).enumerate() {
            scope.spawn(move || {
                let start_y = band * rows;
                for (row_offset, dst_row) in chunk.chunks_exact_mut(width * 4).enumerate() {
                    let py = start_y + row_offset;
                    for (px, dst) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let idx = (py * width + px) * 4;
                        let center_r = f32::from(src[idx]) / 255.0;
                        let center_g = f32::from(src[idx + 1]) / 255.0;
                        let center_b = f32::from(src[idx + 2]) / 255.0;
                        let uv = Vec2::new(px as f32 + 0.5, py as f32 + 0.5) * inv_size;
                        let mut rgb = if post.chromatic_aberration > 0.0 {
                            let dir = uv - Vec2::splat(0.5);
                            let uv_r = (uv + dir * post.chromatic_aberration).clamp(Vec2::ZERO, Vec2::ONE);
                            let uv_b = (uv - dir * post.chromatic_aberration).clamp(Vec2::ZERO, Vec2::ONE);
                            Vec3::new(
                                sample_post_channel(src, width, height, uv_r, 0),
                                center_g,
                                sample_post_channel(src, width, height, uv_b, 2),
                            )
                        } else {
                            Vec3::new(center_r, center_g, center_b)
                        };
                        if post.contrast != 1.0 {
                            rgb = ((rgb - Vec3::splat(0.5)) * post.contrast + Vec3::splat(0.5))
                                .clamp(Vec3::ZERO, Vec3::ONE);
                        }
                        if post.saturation != 1.0 {
                            let luma = rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722));
                            rgb = (Vec3::splat(luma) + (rgb - Vec3::splat(luma)) * post.saturation)
                                .clamp(Vec3::ZERO, Vec3::ONE);
                        }
                        if let Some(lut) = lut {
                            let graded = lut.sample(rgb).clamp(Vec3::ZERO, Vec3::ONE);
                            rgb = rgb.lerp(graded, post.lut_intensity);
                        }
                        if post.vignette > 0.0 {
                            let radius = (uv * 2.0 - Vec2::ONE).length() / sqrt2;
                            let factor = 1.0 - post.vignette * smoothstep(0.35, 1.0, radius);
                            rgb *= factor;
                        }
                        if post.grain > 0.0 {
                            let noise = grain_hash(px as u32, py as u32, post.grain_seed) * post.grain;
                            rgb = (rgb + Vec3::splat(noise)).clamp(Vec3::ZERO, Vec3::ONE);
                        }
                        dst[0] = (rgb.x * 255.0).round() as u8;
                        dst[1] = (rgb.y * 255.0).round() as u8;
                        dst[2] = (rgb.z * 255.0).round() as u8;
                        dst[3] = src[idx + 3];
                    }
                }
            });
        }
    });
    Image { width: image.width, height: image.height, rgba: out }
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

fn compose_tiles<T: Copy + Default>(tiles: &[Vec<T>], size: (u32, u32)) -> Vec<T> {
    let tiles_x = size.0.div_ceil(TILE);
    let mut out = vec![T::default(); size.0 as usize * size.1 as usize];
    for (index, pixels) in tiles.iter().enumerate() {
        let tile = tile_rect(index, tiles_x, size);
        for py in 0..tile.height {
            for px in 0..tile.width {
                let offset = (tile.y + py) as usize * size.0 as usize + (tile.x + px) as usize;
                out[offset] = pixels[(py * tile.width + px) as usize];
            }
        }
    }
    out
}

const SSAO_KERNEL: [Vec3; 16] = [
    Vec3::new(0.0230965, 0.0000000, 0.0981993),
    Vec3::new(-0.0311263, 0.0285143, 0.0993111),
    Vec3::new(0.0053103, -0.0605076, 0.1057732),
    Vec3::new(0.0505550, 0.0659401, 0.116465),
    Vec3::new(-0.1093754, -0.0193470, 0.130266),
    Vec3::new(0.1229892, -0.0782357, 0.1460555),
    Vec3::new(-0.0487712, 0.1814266, 0.1627129),
    Vec3::new(-0.1096283, -0.2110827, 0.1791176),
    Vec3::new(0.2780533, 0.1015446, 0.194149),
    Vec3::new(-0.3350769, 0.1383149, 0.2066866),
    Vec3::new(0.1853637, -0.3961114, 0.2156096),
    Vec3::new(0.1557564, 0.4965761, 0.2197975),
    Vec3::new(-0.5291467, -0.3066513, 0.2181297),
    Vec3::new(0.6939113, -0.1525545, 0.2094856),
    Vec3::new(-0.4697224, 0.6681318, 0.1927446),
    Vec3::new(-0.1194877, -0.9220786, 0.166786),
];

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn apply_ssao(
    radiance: &mut [[f32; 4]],
    depth: &[f32],
    size: (u32, u32),
    projection: Mat4,
    ssao: Ssao,
    ortho: bool,
    threads: usize,
) {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let p00 = projection.col(0).x;
    let p11 = projection.col(1).y;
    let p22 = projection.col(2).z;
    let p32 = projection.col(3).z;
    let inv_p00 = 1.0 / p00;
    let inv_p11 = 1.0 / p11;

    let view_z = |d: f32| if ortho { (d - p32) / p22 } else { -p32 / (d + p22) };
    let view_pos = |px: usize, py: usize, d: f32| {
        let u = (px as f32 + 0.5) / width as f32;
        let v = (py as f32 + 0.5) / height as f32;
        let ndc_x = u * 2.0 - 1.0;
        let ndc_y = 1.0 - v * 2.0;
        let vz = view_z(d);
        if ortho {
            Vec3::new(ndc_x * inv_p00, ndc_y * inv_p11, vz)
        } else {
            Vec3::new(ndc_x * inv_p00 * (-vz), ndc_y * inv_p11 * (-vz), vz)
        }
    };
    let project_uv = |p: Vec3| {
        let (ndc_x, ndc_y) = if ortho { (p.x * p00, p.y * p11) } else { (p.x * p00 / (-p.z), p.y * p11 / (-p.z)) };
        Vec2::new(ndc_x * 0.5 + 0.5, 0.5 - ndc_y * 0.5)
    };
    let load = |px: usize, py: usize| depth[py * width + px];

    let rows = height.div_ceil(threads.clamp(1, height));
    let mut occ = vec![0.0f32; radiance.len()];
    std::thread::scope(|scope| {
        for (band, chunk) in occ.chunks_mut(rows * width).enumerate() {
            scope.spawn(move || {
                for (offset, cell) in chunk.iter_mut().enumerate() {
                    let index = band * rows * width + offset;
                    let (px, py) = (index % width, index / width);
                    let dc = load(px, py);
                    if dc >= 1.0 {
                        continue;
                    }
                    let p = view_pos(px, py, dc);

                    let ok_l = px > 0 && load(px - 1, py) < 1.0;
                    let ok_r = px + 1 < width && load(px + 1, py) < 1.0;
                    let dp_dx = match (ok_l, ok_r) {
                        (true, true) => {
                            let dl = load(px - 1, py);
                            let dr = load(px + 1, py);
                            if (dr - dc).abs() < (dc - dl).abs() {
                                view_pos(px + 1, py, dr) - p
                            } else {
                                p - view_pos(px - 1, py, dl)
                            }
                        }
                        (false, true) => view_pos(px + 1, py, load(px + 1, py)) - p,
                        (true, false) => p - view_pos(px - 1, py, load(px - 1, py)),
                        (false, false) => Vec3::new(1e-4, 0.0, 0.0),
                    };

                    let ok_u = py > 0 && load(px, py - 1) < 1.0;
                    let ok_d = py + 1 < height && load(px, py + 1) < 1.0;
                    let dp_dy = match (ok_u, ok_d) {
                        (true, true) => {
                            let du = load(px, py - 1);
                            let dd = load(px, py + 1);
                            if (du - dc).abs() < (dc - dd).abs() {
                                view_pos(px, py - 1, du) - p
                            } else {
                                p - view_pos(px, py + 1, dd)
                            }
                        }
                        (false, true) => p - view_pos(px, py + 1, load(px, py + 1)),
                        (true, false) => view_pos(px, py - 1, load(px, py - 1)) - p,
                        (false, false) => Vec3::new(0.0, 1e-4, 0.0),
                    };

                    let normal = dp_dx.cross(dp_dy).normalize_or(Vec3::Z);
                    let noise = (52.982918 * (0.06711056 * px as f32 + 0.00583715 * py as f32).fract()).fract();
                    let (sin_a, cos_a) = (noise * TAU).sin_cos();
                    let rvec = Vec3::new(cos_a, sin_a, 0.0);
                    let mut tangent = rvec - normal * normal.dot(rvec);
                    if tangent.length_squared() < 1e-8 {
                        let fallback = if normal.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
                        tangent = fallback - normal * normal.dot(fallback);
                    }
                    let tangent = tangent.normalize_or(Vec3::X);
                    let bitangent = normal.cross(tangent);

                    let mut occlusion = 0.0f32;
                    for k in SSAO_KERNEL {
                        let sample_pos = p + (tangent * k.x + bitangent * k.y + normal * k.z) * ssao.radius;
                        if !ortho && sample_pos.z >= -1e-4 {
                            continue;
                        }
                        let suv = project_uv(sample_pos);
                        if suv.x < 0.0 || suv.x >= 1.0 || suv.y < 0.0 || suv.y >= 1.0 {
                            continue;
                        }
                        let sx = (suv.x * width as f32).floor().clamp(0.0, (width - 1) as f32) as usize;
                        let sy = (suv.y * height as f32).floor().clamp(0.0, (height - 1) as f32) as usize;
                        let sd = load(sx, sy);
                        if sd >= 1.0 {
                            continue;
                        }
                        let sz = view_z(sd);
                        if sz >= sample_pos.z + ssao.bias {
                            let range_check = smoothstep(0.0, 1.0, ssao.radius / (p.z - sz).abs().max(1e-4));
                            occlusion += range_check;
                        }
                    }
                    *cell = (occlusion / 16.0).clamp(0.0, 1.0);
                }
            });
        }
    });

    let inv_scale = 1.0 / (ssao.radius * 0.5).max(1e-4);
    let occ_ref = &occ;
    std::thread::scope(|scope| {
        for (band, chunk) in radiance.chunks_mut(rows * width).enumerate() {
            scope.spawn(move || {
                for (offset, pixel) in chunk.iter_mut().enumerate() {
                    let index = band * rows * width + offset;
                    let (px, py) = (index % width, index / width);
                    let dc = load(px, py);
                    if dc >= 1.0 {
                        continue;
                    }
                    let vzc = view_z(dc);
                    let mut sum = 0.0f32;
                    let mut wsum = 0.0f32;
                    for dy in -1..=1isize {
                        let ny = (py as isize + dy).clamp(0, height as isize - 1) as usize;
                        for dx in -1..=1isize {
                            let nx = (px as isize + dx).clamp(0, width as isize - 1) as usize;
                            let dn = load(nx, ny);
                            if dn < 1.0 {
                                let vzn = view_z(dn);
                                let diff = (vzc - vzn).abs() * inv_scale;
                                let weight = (-2.0 * diff * diff).exp();
                                sum += occ_ref[ny * width + nx] * weight;
                                wsum += weight;
                            }
                        }
                    }
                    let blurred = sum / wsum.max(1e-4);
                    let ao = (1.0 - blurred * ssao.intensity).clamp(0.0, 1.0);
                    pixel[0] *= ao;
                    pixel[1] *= ao;
                    pixel[2] *= ao;
                }
            });
        }
    });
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
