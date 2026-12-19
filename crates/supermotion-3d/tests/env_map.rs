use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{EnvMap, Material, Object, Result, Scene, ToneMapping, primitive, render};

const SUN: Vec3 = Vec3::new(-0.499, 0.399, 0.769);

fn sun_map(azimuth: f32) -> EnvMap {
    let (width, height) = (256u32, 128u32);
    let mut texels = Vec::with_capacity((width * height) as usize);
    for row in 0..height {
        let v = (row as f32 + 0.5) / height as f32;
        for column in 0..width {
            let u = (column as f32 + 0.5) / width as f32;
            let theta = v * std::f32::consts::PI;
            let phi = (u - 0.5) * std::f32::consts::TAU;
            let direction = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
            let sun = ((direction.dot(SUN) - 0.99) / 0.005).clamp(0.0, 1.0) * 40.0;
            texels.push(Vec3::splat(0.05 + 0.15 * direction.y.max(0.0) + sun + azimuth * u));
        }
    }
    EnvMap::from_texels(width, height, texels).expect("a sun map")
}

fn striped_map() -> EnvMap {
    let (width, height) = (64u32, 32u32);
    let texels: Vec<Vec3> = (0..height)
        .flat_map(|_| (0..width).map(move |column| Vec3::splat(if column % 2 == 0 { 2.0 } else { 0.0 })))
        .collect();
    EnvMap::from_texels(width, height, texels).expect("a striped map")
}

fn banded_map() -> EnvMap {
    let (width, height) = (64u32, 32u32);
    let texels: Vec<Vec3> = (0..height)
        .flat_map(|_| (0..width).map(move |column| Vec3::splat(if column % 16 < 8 { 1.0 } else { 0.0 })))
        .collect();
    EnvMap::from_texels(width, height, texels).expect("a banded map")
}

fn sphere(radius: f32, position: Vec3, material: Material) -> Result<Object> {
    Ok(Object::Mesh {
        mesh: Arc::new(primitive("sphere", &[radius])?),
        matrix: Mat4::from_translation(position),
        material,
    })
}

fn metal(roughness: f32) -> Material {
    let mut material = Material::default();
    material.metalness = 1.0;
    material.roughness = roughness;
    material
}

fn grey_metal(roughness: f32) -> Material {
    let mut material = metal(roughness);
    material.color = Vec4::new(0.5, 0.5, 0.5, 1.0);
    material
}

fn diffuse() -> Material {
    let mut material = Material::default();
    material.roughness = 0.9;
    material
}

fn mirror_scene(rotation: f32) -> Result<Scene> {
    let mut scene = Scene::default();
    scene.env_map = Some(Arc::new(sun_map(0.0)));
    scene.env_rotation = rotation;
    scene.antialias = 1;
    scene.tone_mapping = ToneMapping::Linear;
    scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
    scene.camera.fov_y_degrees = 40.0;
    scene.objects = vec![sphere(1.0, Vec3::ZERO, metal(0.04))?];
    Ok(scene)
}

fn brightest(image: &supermotion_3d::Image) -> (u32, u32, u8) {
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(index, pixel)| (index as u32 % image.width, index as u32 / image.width, pixel[0]))
        .max_by_key(|(_, _, red)| *red)
        .expect("pixels")
}

fn at(image: &supermotion_3d::Image, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    [image.rgba[offset], image.rgba[offset + 1], image.rgba[offset + 2], image.rgba[offset + 3]]
}

fn edge_energy(image: &supermotion_3d::Image) -> f64 {
    image
        .rgba
        .as_chunks::<4>()
        .0
        .chunks(image.width as usize)
        .map(|row| row.windows(2).map(|pair| (f64::from(pair[1][0]) - f64::from(pair[0][0])).powi(2)).sum::<f64>())
        .sum()
}

fn backdrop_scene(env_rotation: f32, background_rotation: Option<f32>, blurriness: f32) -> Result<Scene> {
    let mut scene = mirror_scene(env_rotation)?;
    scene.env_map = Some(Arc::new(sun_map(0.3)));
    scene.background_environment = true;
    scene.background_rotation = background_rotation;
    scene.background_blurriness = blurriness;
    Ok(scene)
}

fn banded_backdrop(blurriness: f32, ortho: bool) -> Result<Scene> {
    let mut scene = mirror_scene(0.0)?;
    scene.env_map = Some(Arc::new(banded_map()));
    scene.background_environment = true;
    scene.background_blurriness = blurriness;
    scene.objects = Vec::new();
    if ortho {
        scene.camera.ortho_height = Some(3.0);
    }
    Ok(scene)
}

fn region(image: &supermotion_3d::Image, centre: u32, keep: impl Fn(u32) -> bool) -> Vec<[u8; 4]> {
    (0..image.height)
        .flat_map(|y| (0..image.width).map(move |x| (x, y)))
        .filter(|(x, y)| keep(((*x as i64 - centre as i64).pow(2) + (*y as i64 - centre as i64).pow(2)) as u32))
        .map(|(x, y)| at(image, x, y))
        .collect()
}

#[test]
fn background_rotation_turns_the_backdrop_alone_and_omitting_it_follows_env_rotation() -> Result<()> {
    let following = render(&backdrop_scene(0.9, None, 0.0)?, 96, 96, 2)?;
    let explicit = render(&backdrop_scene(0.9, Some(0.9), 0.0)?, 96, 96, 2)?;
    assert_eq!(following.rgba, explicit.rgba, "an omitted backgroundRotation is envRotation, to the byte");
    let base = render(&backdrop_scene(0.0, None, 0.0)?, 96, 96, 2)?;
    let turned = render(&backdrop_scene(0.0, Some(std::f32::consts::FRAC_PI_2), 0.0)?, 96, 96, 2)?;
    let env_turned = render(&backdrop_scene(std::f32::consts::FRAC_PI_2, None, 0.0)?, 96, 96, 2)?;
    let sphere = |image: &supermotion_3d::Image| region(image, 48, |d| d < 30 * 30);
    let sky = |image: &supermotion_3d::Image| region(image, 48, |d| d > 40 * 40);
    assert_eq!(sphere(&base), sphere(&turned), "backgroundRotation leaves the mirror's reflection alone");
    assert_ne!(sphere(&base), sphere(&env_turned), "while envRotation, the control, moves it");
    assert_ne!(sky(&base), sky(&turned), "backgroundRotation turns the sky");
    assert_eq!(sky(&turned), sky(&env_turned), "by the same quarter turn envRotation would");
    assert_eq!(at(&turned, 2, 2)[3], 255, "the backdrop stays opaque");
    Ok(())
}

#[test]
fn background_blurriness_lowers_the_banded_backdrop_edge_energy_monotonically_through_the_mip_chain() -> Result<()> {
    let energy = |blurriness: f32| Ok(edge_energy(&render(&banded_backdrop(blurriness, false)?, 240, 240, 2)?));
    let (sharp, mid, flat) = (energy(0.0)?, energy(0.5)?, energy(1.0)?);
    assert!(sharp > mid * 4.0, "level 0 keeps the 8-texel bands' steps: {sharp} vs {mid}");
    assert!(mid > 0.0, "half the chain still shows the 1-texel bands as ramps: {mid}");
    assert_eq!(flat, 0.0, "the top of the chain is the map's mean, flat to the last bit");
    let sweep = [energy(0.0)?, energy(0.25)?, energy(0.5)?, energy(0.75)?, energy(1.0)?];
    assert!(sweep.windows(2).all(|pair| pair[0] >= pair[1]), "edge energy never rises: {sweep:?}");
    assert!(sweep[0] > sweep[1] && sweep[1] > sweep[2], "and falls through the first half: {sweep:?}");
    Ok(())
}

#[test]
fn an_orthographic_backdrop_samples_the_forward_direction_at_the_same_level_and_rotation() -> Result<()> {
    let sky = |rotation: Option<f32>, blurriness: f32, ortho: bool| -> Result<Scene> {
        let mut scene = banded_backdrop(blurriness, ortho)?;
        scene.background_rotation = rotation;
        Ok(scene)
    };
    let centre = |ortho: bool, rotation: Option<f32>, blurriness: f32| -> Result<[u8; 4]> {
        Ok(at(&render(&sky(rotation, blurriness, ortho)?, 95, 95, 1)?, 47, 47))
    };
    for (rotation, blurriness) in [(None, 0.0), (Some(0.6), 0.4), (Some(-0.6), 1.0)] {
        let image = render(&sky(rotation, blurriness, true)?, 95, 95, 1)?;
        assert!(image.rgba.as_chunks::<4>().0.iter().all(|pixel| *pixel == at(&image, 0, 0)), "one direction");
        assert_eq!(at(&image, 0, 0), centre(false, rotation, blurriness)?, "the perspective centre");
    }
    let mean = (supermotion_3d::linear_to_srgb(0.5) * 255.0).round() as u8;
    assert_eq!(centre(true, Some(0.6), 0.0)?, [255, 255, 255, 255], "inside a band");
    assert_eq!(
        centre(true, Some(-0.6), 0.0)?,
        [0, 0, 0, 255],
        "backgroundRotation moves the forward ray into the dark band"
    );
    let half = centre(true, Some(0.6), 0.4)?[0];
    assert!((mean + 1..255).contains(&half), "backgroundBlurriness 0.4 blends the band toward the mean: {half}");
    assert_eq!(centre(true, Some(0.6), 1.0)?, [mean, mean, mean, 255], "backgroundBlurriness 1 is the map's mean");
    Ok(())
}

#[test]
fn an_invalid_background_rotation_or_blurriness_fails_naming_scene3d() -> Result<()> {
    let mut scene = banded_backdrop(0.0, false)?;
    scene.background_rotation = Some(f32::NAN);
    let message = render(&scene, 16, 16, 1).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.contains("Scene3D: backgroundRotation must be a finite number, not NaN"), "{message}");
    scene.background_rotation = None;
    scene.background_blurriness = 1.5;
    let message = render(&scene, 16, 16, 1).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.contains("Scene3D: backgroundBlurriness must be from 0 to 1, not 1.5"), "{message}");
    scene.background_blurriness = f32::NEG_INFINITY;
    let message = render(&scene, 16, 16, 1).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.contains("Scene3D: backgroundBlurriness must be from 0 to 1"), "{message}");
    scene.background_blurriness = 0.0;
    assert!(render(&scene, 16, 16, 1).is_ok(), "the defaults render");
    Ok(())
}

#[test]
fn a_mirror_sphere_shows_the_map_sun_where_its_reflection_meets_it_and_env_rotation_moves_it() -> Result<()> {
    let upright = render(&mirror_scene(0.0)?, 96, 96, 2)?;
    let (x, y, red) = brightest(&upright);
    assert!(x < 44 && y < 48 && red > 240, "the sun sits left of and above the centre: ({x}, {y}) red {red}");
    let turned = render(&mirror_scene(std::f32::consts::FRAC_PI_2)?, 96, 96, 2)?;
    let (x, y, red) = brightest(&turned);
    assert!(x > 52 && y < 48 && red > 240, "a quarter turn moves the sun to the right: ({x}, {y}) red {red}");
    assert_ne!(upright.rgba, turned.rgba);
    let top = at(&upright, 30, 30)[0];
    let bottom = at(&upright, 30, 66)[0];
    assert!(top > bottom + 2, "the upper half mirrors the brighter sky: {top} vs {bottom}");
    assert_eq!(at(&upright, 2, 2)[3], 0, "no background is drawn behind the sphere");
    let one = render(&mirror_scene(0.3)?, 96, 96, 1)?;
    let four = render(&mirror_scene(0.3)?, 96, 96, 4)?;
    assert_eq!(one.rgba, four.rgba, "an environment map renders the same bytes at 1T and 4T");
    Ok(())
}

#[test]
fn rough_metal_blurs_a_striped_map_through_the_mip_chain_while_a_polished_one_keeps_the_stripes() -> Result<()> {
    let mut scene = Scene::default();
    scene.env_map = Some(Arc::new(striped_map()));
    scene.antialias = 1;
    scene.tone_mapping = ToneMapping::Linear;
    scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
    scene.objects = vec![
        sphere(1.0, Vec3::new(-1.6, 0.0, 0.0), grey_metal(0.05))?,
        sphere(1.0, Vec3::new(1.6, 0.0, 0.0), grey_metal(0.6))?,
    ];
    let image = render(&scene, 256, 128, 2)?;
    let stripes = |centre: u32| {
        let row: Vec<i32> = (centre - 20..=centre + 20).map(|x| i32::from(at(&image, x, 64)[0])).collect();
        row.windows(2).map(|pair| (pair[1] - pair[0]).abs()).max().unwrap_or_default()
    };
    let (sharp, blurred) = (stripes(64), stripes(192));
    assert!(sharp > 40, "the polished sphere keeps the one-texel stripes: {sharp}");
    assert!(blurred <= 6, "the rough sphere smooths them through the mip chain: {blurred}");
    let mid = at(&image, 192, 64)[0];
    assert!((150..=190).contains(&mid), "the blurred sphere settles near the map's mean radiance: {mid}");
    Ok(())
}

#[test]
fn env_intensity_scales_the_map_and_background_environment_fills_the_frame_behind_the_objects() -> Result<()> {
    let make = |intensity: f32, sky: bool| -> Result<Scene> {
        let mut scene = Scene::default();
        scene.env_map = Some(Arc::new(sun_map(0.0)));
        scene.env_intensity = intensity;
        scene.background_environment = sky;
        scene.env_rotation = 0.4;
        scene.antialias = 1;
        scene.tone_mapping = ToneMapping::Linear;
        scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
        scene.camera.fov_y_degrees = 60.0;
        scene.objects = vec![sphere(0.8, Vec3::ZERO, diffuse())?];
        Ok(scene)
    };
    let clear = render(&make(1.0, false)?, 64, 64, 2)?;
    assert_eq!(at(&clear, 2, 2)[3], 0, "without background environment the frame stays transparent");
    let sky = render(&make(1.0, true)?, 64, 64, 2)?;
    assert_eq!(at(&sky, 2, 2)[3], 255, "the backdrop is opaque");
    let top = at(&sky, 32, 2)[0];
    let bottom = at(&sky, 32, 61)[0];
    assert!(top > bottom, "the backdrop shows the brighter sky above: {top} vs {bottom}");
    assert!(
        (60..=66).contains(&at(&sky, 2, 32)[0]),
        "the horizon's 0.05 radiance under linear tone mapping: {}",
        at(&sky, 2, 32)[0]
    );
    let dim = render(&make(0.0, true)?, 64, 64, 2)?;
    assert_eq!(at(&dim, 32, 32)[0], 0, "envIntensity 0 turns the map and its backdrop off");
    let bright = render(&make(2.0, false)?, 64, 64, 2)?;
    let lit = at(&clear, 32, 32)[0];
    assert!(lit > 200, "the map's SH irradiance lights the diffuse sphere: {lit}");
    assert!(at(&bright, 32, 32)[0] > lit, "envIntensity 2 lights the diffuse sphere more than 1");
    Ok(())
}

#[cfg(feature = "gpu")]
mod gpu {
    use super::*;
    use supermotion_3d::gpu::render_gpu;

    fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok();
        let Some(adapter) = adapter else {
            if cfg!(target_os = "macos") {
                panic!("a Mac has a Metal adapter");
            }
            return None;
        };
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let descriptor = wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() };
        Some(pollster::block_on(adapter.request_device(&descriptor)).expect("the adapter opens a device"))
    }

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
        let mse = squared / a.len() as f64;
        if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
    }

    fn hdri_scene(sky: bool) -> Result<Scene> {
        let mut scene = Scene::default();
        scene.env_map = Some(Arc::new(sun_map(0.0)));
        scene.env_rotation = 0.8;
        scene.background_environment = sky;
        scene.antialias = 1;
        scene.camera.position = Vec3::new(0.0, 0.6, 4.4);
        scene.camera.target = Vec3::new(0.0, -0.1, 0.0);
        scene.objects = vec![
            sphere(0.9, Vec3::new(-1.8, 0.0, 0.0), metal(0.08))?,
            sphere(0.9, Vec3::new(0.0, 0.0, 0.0), metal(0.45))?,
            sphere(0.9, Vec3::new(1.8, 0.0, 0.0), diffuse())?,
        ];
        Ok(scene)
    }

    fn turned_blurred_sky(blurriness: f32) -> Result<Scene> {
        let mut scene = backdrop_scene(0.8, Some(-0.7), blurriness)?;
        scene.env_map = Some(Arc::new(sun_map(0.0)));
        scene.camera.position = Vec3::new(0.0, 0.6, 4.4);
        scene.camera.target = Vec3::new(0.0, -0.1, 0.0);
        scene.objects = vec![
            sphere(0.9, Vec3::new(-1.8, 0.0, 0.0), metal(0.08))?,
            sphere(0.9, Vec3::new(0.0, 0.0, 0.0), metal(0.45))?,
            sphere(0.9, Vec3::new(1.8, 0.0, 0.0), diffuse())?,
        ];
        Ok(scene)
    }

    #[test]
    fn the_gpu_backdrop_matches_the_cpu_for_background_rotation_and_blurriness_and_stays_deterministic() -> Result<()> {
        let Some((device, queue)) = device() else {
            return Ok(());
        };
        let gpu_image = |scene: &Scene, width: u32, height: u32| {
            render_gpu(&device, &queue, scene, width, height)
                .and_then(|image| image.read(&device, &queue))
                .map(|image| image.rgba)
        };
        for blurriness in [0.0, 0.3, 1.0] {
            let scene = turned_blurred_sky(blurriness)?;
            let cpu = render(&scene, 240, 180, 4)?.rgba;
            let db = psnr(&cpu, &gpu_image(&scene, 240, 180)?);
            eprintln!("turned sky backdrop, blurriness {blurriness}: {db:.2} dB");
            assert!(db >= 40.0, "blurriness {blurriness}: {db:.2} dB");
        }
        for blurriness in [0.0, 0.3, 0.5, 1.0] {
            let scene = banded_backdrop(blurriness, false)?;
            let cpu = render(&scene, 240, 240, 4)?.rgba;
            let db = psnr(&cpu, &gpu_image(&scene, 240, 240)?);
            eprintln!("banded backdrop, blurriness {blurriness}: {db:.2} dB");
            assert!(db >= 40.0, "banded blurriness {blurriness}: {db:.2} dB");
        }
        let scene = banded_backdrop(0.3, true)?;
        let cpu = render(&scene, 95, 95, 4)?.rgba;
        let db = psnr(&cpu, &gpu_image(&scene, 95, 95)?);
        eprintln!("orthographic backdrop: {db:.2} dB");
        assert!(db >= 40.0, "orthographic backdrop: {db:.2} dB");
        let invalid = gpu_image(&backdrop_scene(0.0, Some(f32::NAN), 0.0)?, 16, 16).unwrap_err();
        assert!(invalid.message().contains("Scene3D: backgroundRotation must be a finite number"), "{invalid}");
        let invalid = gpu_image(&backdrop_scene(0.0, None, 2.0)?, 16, 16).unwrap_err();
        assert!(invalid.message().contains("Scene3D: backgroundBlurriness must be from 0 to 1"), "{invalid}");

        let renderer = Arc::new(supermotion_3d::gpu::GpuRenderer::new(&device, &queue)?);
        for scene in [turned_blurred_sky(0.3)?, banded_backdrop(0.5, false)?, banded_backdrop(1.0, true)?] {
            let scene = Arc::new(scene);
            let paint = |renderer: &supermotion_3d::gpu::GpuRenderer| {
                blake3::hash(
                    &renderer
                        .encode_and_submit(&scene, 160, 120)
                        .expect("encodes")
                        .read(&device, &queue)
                        .expect("a readback")
                        .rgba,
                )
            };
            let one = paint(&renderer);
            let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
                (0..4)
                    .map(|_| {
                        let renderer = renderer.clone();
                        let paint = &paint;
                        scope.spawn(move || paint(&renderer))
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|handle| handle.join().expect("a thread"))
                    .collect()
            });
            assert!(
                hashes.iter().all(|hash| *hash == one),
                "a turned, blurred backdrop paints the same bytes from 1 and 4 threads"
            );
        }
        Ok(())
    }

    #[test]
    fn the_gpu_renderer_matches_the_cpu_on_metal_lit_by_an_hdri_map_with_rotation_and_a_sky_backdrop() -> Result<()> {
        let Some((device, queue)) = device() else {
            return Ok(());
        };
        for sky in [false, true] {
            let scene = hdri_scene(sky)?;
            let cpu = render(&scene, 240, 180, 4)?;
            let gpu = supermotion_3d::gpu::render_gpu(&device, &queue, &scene, 240, 180)?
                .read(&device, &queue)
                .expect("a readback");
            let db = psnr(&cpu.rgba, &gpu.rgba);
            eprintln!("hdri sky backdrop {sky}: {db:.2} dB");
            assert!(db >= 40.0, "sky backdrop {sky}: {db:.2} dB");
        }
        let renderer = Arc::new(supermotion_3d::gpu::GpuRenderer::new(&device, &queue)?);
        let scene = Arc::new(hdri_scene(true)?);
        let paint = |renderer: &supermotion_3d::gpu::GpuRenderer| {
            blake3::hash(
                &renderer
                    .encode_and_submit(&scene, 160, 120)
                    .expect("encodes")
                    .read(&device, &queue)
                    .expect("a readback")
                    .rgba,
            )
        };
        let one = paint(&renderer);
        let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
            (0..4)
                .map(|_| {
                    let renderer = renderer.clone();
                    let paint = &paint;
                    scope.spawn(move || paint(&renderer))
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|handle| handle.join().expect("a thread"))
                .collect()
        });
        assert!(hashes.iter().all(|hash| *hash == one), "an HDRI scene paints the same bytes from 1 and 4 threads");
        Ok(())
    }
}
