use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use nsh_motion_3d::{EnvMap, Material, Object, Result, Scene, ToneMapping, primitive, render};

const SUN: Vec3 = Vec3::new(-0.499, 0.399, 0.769);

fn sun_map() -> EnvMap {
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
            texels.push(Vec3::splat(0.05 + 0.15 * direction.y.max(0.0) + sun));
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
    scene.env_map = Some(Arc::new(sun_map()));
    scene.env_rotation = rotation;
    scene.antialias = 1;
    scene.tone_mapping = ToneMapping::Linear;
    scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
    scene.camera.fov_y_degrees = 40.0;
    scene.objects = vec![sphere(1.0, Vec3::ZERO, metal(0.04))?];
    Ok(scene)
}

fn brightest(image: &nsh_motion_3d::Image) -> (u32, u32, u8) {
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

fn at(image: &nsh_motion_3d::Image, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    [image.rgba[offset], image.rgba[offset + 1], image.rgba[offset + 2], image.rgba[offset + 3]]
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
        scene.env_map = Some(Arc::new(sun_map()));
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
        scene.env_map = Some(Arc::new(sun_map()));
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

    #[test]
    fn the_gpu_renderer_matches_the_cpu_on_metal_lit_by_an_hdri_map_with_rotation_and_a_sky_backdrop() -> Result<()> {
        let Some((device, queue)) = device() else {
            return Ok(());
        };
        for sky in [false, true] {
            let scene = hdri_scene(sky)?;
            let cpu = render(&scene, 240, 180, 4)?;
            let gpu = nsh_motion_3d::gpu::render_gpu(&device, &queue, &scene, 240, 180)?
                .read(&device, &queue)
                .expect("a readback");
            let db = psnr(&cpu.rgba, &gpu.rgba);
            eprintln!("hdri sky backdrop {sky}: {db:.2} dB");
            assert!(db >= 40.0, "sky backdrop {sky}: {db:.2} dB");
        }
        let renderer = Arc::new(nsh_motion_3d::gpu::GpuRenderer::new(&device, &queue)?);
        let scene = Arc::new(hdri_scene(true)?);
        let paint = |renderer: &nsh_motion_3d::gpu::GpuRenderer| {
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
