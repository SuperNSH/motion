#![cfg(feature = "gpu")]

use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use nsh_motion_3d::gpu::{GpuRenderer, render_gpu};
use nsh_motion_3d::{
    AlphaMode, Environment, FontBook, Image, Light, LightKind, Material, Object, Result, Scene, Text3DOptions,
    primitive, render, text_mesh,
};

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
        eprintln!("skipped: no GPU adapter on this machine");
        return None;
    };
    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let descriptor = wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() };
    Some(pollster::block_on(adapter.request_device(&descriptor)).expect("the adapter opens a device"))
}

fn mesh(geometry: &str, args: &[f32], matrix: Mat4, material: Material) -> Result<Object> {
    Ok(Object::Mesh { mesh: Arc::new(primitive(geometry, args)?), matrix, material })
}

fn material(color: Vec4, metalness: f32, roughness: f32) -> Material {
    let mut material = Material::default();
    material.color = color;
    material.metalness = metalness;
    material.roughness = roughness;
    material
}

fn light(kind: LightKind, position: Vec3, intensity: f32, color: Vec3) -> Light {
    let mut light = Light::default();
    light.kind = kind;
    light.position = position;
    light.intensity = intensity;
    light.color = color;
    light
}

fn pbr_scene(antialias: u32) -> Result<Scene> {
    let mut scene = Scene::default();
    scene.environment = Environment::Studio;
    scene.shadows = true;
    scene.antialias = antialias;
    scene.background = Some(Vec4::new(0.02, 0.03, 0.05, 1.0));
    scene.camera.position = Vec3::new(0.4, 1.2, 4.6);
    scene.camera.target = Vec3::new(0.0, -0.1, 0.0);
    scene.lights = vec![
        light(LightKind::Directional, Vec3::new(2.0, 4.0, 3.0), 2.2, Vec3::ONE),
        light(LightKind::Point, Vec3::new(-1.6, 1.2, 1.4), 3.0, Vec3::new(1.0, 0.6, 0.3)),
        light(LightKind::Spot { cone_degrees: 28.0 }, Vec3::new(0.0, 3.0, 1.0), 6.0, Vec3::new(0.4, 0.7, 1.0)),
        light(LightKind::Ambient, Vec3::ZERO, 0.08, Vec3::ONE),
    ];
    let mut glass = material(Vec4::new(0.3, 0.8, 1.0, 0.45), 0.0, 0.1);
    glass.alpha_mode = AlphaMode::Blend;
    let mut wire = material(Vec4::new(1.0, 0.9, 0.2, 1.0), 0.0, 0.5);
    wire.wireframe = true;
    let mut faceted = material(Vec4::new(0.9, 0.3, 0.6, 1.0), 0.2, 0.6);
    faceted.flat_shading = true;
    let mut fonts = FontBook::new();
    fonts.register_bytes(include_bytes!("../../nsh-render/fonts/Inter-Bold.ttf").as_slice())?;
    let mut options = Text3DOptions::default();
    options.size = 0.6;
    options.depth = 0.15;
    let text = text_mesh("GPU", &options, &fonts)?;
    scene.objects = vec![
        mesh(
            "sphere",
            &[0.6],
            Mat4::from_translation(Vec3::new(-0.9, 0.0, 0.0)),
            material(Vec4::new(0.95, 0.2, 0.15, 1.0), 0.0, 0.35),
        )?,
        mesh(
            "torus",
            &[0.5, 0.18],
            Mat4::from_translation(Vec3::new(0.9, 0.05, -0.2)),
            material(Vec4::new(0.95, 0.8, 0.4, 1.0), 1.0, 0.25),
        )?,
        mesh(
            "box",
            &[0.5, 0.5, 0.5],
            Mat4::from_translation(Vec3::new(0.2, -0.3, 0.9)) * Mat4::from_rotation_y(0.6),
            faceted,
        )?,
        mesh(
            "box",
            &[5.0, 0.1, 5.0],
            Mat4::from_translation(Vec3::new(0.0, -0.65, 0.0)),
            material(Vec4::new(0.8, 0.8, 0.82, 1.0), 0.0, 0.8),
        )?,
        mesh("sphere", &[0.35], Mat4::from_translation(Vec3::new(0.15, 0.25, 1.4)), glass)?,
        mesh("box", &[0.6, 0.6, 0.6], Mat4::from_translation(Vec3::new(1.4, -0.3, 1.0)), wire)?,
        Object::Mesh {
            mesh: Arc::new(text),
            matrix: Mat4::from_translation(Vec3::new(-0.6, 0.75, -0.6)),
            material: material(Vec4::new(0.2, 0.9, 0.5, 1.0), 0.0, 0.4),
        },
        Object::Line {
            points: vec![Vec3::new(-1.8, -0.5, 1.2), Vec3::new(-1.0, -0.2, 1.6), Vec3::new(-0.4, -0.5, 2.0)],
            width: 0.05,
            color: Vec4::new(1.0, 0.4, 0.9, 1.0),
            matrix: Mat4::IDENTITY,
        },
    ];
    Ok(scene)
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
    let mse = squared / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
}

fn ssim(a: &[u8], b: &[u8], width: usize, height: usize) -> f64 {
    let luma = |p: &[u8]| 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut total, mut windows) = (0.0, 0.0);
    for wy in (0..height.saturating_sub(7)).step_by(8) {
        for wx in (0..width.saturating_sub(7)).step_by(8) {
            let at = |i: usize| ((wy + i / 8) * width + wx + i % 8) * 4;
            let xs: Vec<f64> = (0..64).map(|i| luma(&a[at(i)..at(i) + 3])).collect();
            let ys: Vec<f64> = (0..64).map(|i| luma(&b[at(i)..at(i) + 3])).collect();
            let (mx, my) = (xs.iter().sum::<f64>() / 64.0, ys.iter().sum::<f64>() / 64.0);
            let vx = xs.iter().map(|x| (x - mx).powi(2)).sum::<f64>() / 63.0;
            let vy = ys.iter().map(|y| (y - my).powi(2)).sum::<f64>() / 63.0;
            let cov = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / 63.0;
            total += ((2.0 * mx * my + c1) * (2.0 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2));
            windows += 1.0;
        }
    }
    total / windows
}

fn gpu_image(device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene, width: u32, height: u32) -> Image {
    render_gpu(device, queue, scene, width, height).expect("a GPU render").read(device, queue).expect("a readback")
}

#[test]
fn the_gpu_renderer_matches_the_cpu_renderer_on_a_pbr_scene_with_shadows_and_text() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    for antialias in [1, 2, 4] {
        let scene = pbr_scene(antialias)?;
        let cpu = render(&scene, 320, 240, 4)?;
        let gpu = gpu_image(&device, &queue, &scene, 320, 240);
        assert_eq!((gpu.width, gpu.height), (320, 240));
        let (db, similar) = (psnr(&cpu.rgba, &gpu.rgba), ssim(&cpu.rgba, &gpu.rgba, 320, 240));
        eprintln!("antialias {antialias}: {db:.2} dB, SSIM {similar:.5}");
        let (least_db, least_ssim) = if antialias == 1 { (50.0, 0.999) } else { (37.0, 0.99) };
        assert!(db >= least_db && similar >= least_ssim, "antialias {antialias}: {db:.2} dB, SSIM {similar:.5}");
    }
    Ok(())
}

#[test]
fn the_gpu_renderer_paints_the_same_bytes_from_any_number_of_threads() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let scene = Arc::new(pbr_scene(2)?);
    let renderer = Arc::new(GpuRenderer::new(&device, &queue)?);
    let paint = |renderer: &GpuRenderer, scene: &Scene| {
        let image = renderer.encode_and_submit(scene, 200, 150).expect("encodes");
        blake3::hash(&image.read(&device, &queue).expect("a readback").rgba)
    };
    let one = paint(&renderer, &scene);
    let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (renderer, scene) = (renderer.clone(), scene.clone());
                let paint = &paint;
                scope.spawn(move || paint(&renderer, &scene))
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().expect("a thread")).collect()
    });
    assert!(hashes.iter().all(|hash| *hash == one), "four threads paint the bytes one does");
    Ok(())
}

#[test]
fn a_shadow_darkens_the_floor_under_the_sphere_on_the_gpu() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.antialias = 1;
    scene.camera.position = Vec3::new(0.0, 4.0, 0.01);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![light(LightKind::Directional, Vec3::new(3.0, 5.0, 0.0), 2.0, Vec3::ONE)];
    scene.objects = vec![
        mesh("sphere", &[0.5], Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)), material(Vec4::ONE, 0.0, 0.9))?,
        mesh("box", &[6.0, 0.1, 6.0], Mat4::IDENTITY, material(Vec4::ONE, 0.0, 0.9))?,
    ];
    scene.shadows = false;
    let lit = gpu_image(&device, &queue, &scene, 96, 96);
    scene.shadows = true;
    let shadowed = gpu_image(&device, &queue, &scene, 96, 96);
    let darkest = lit.rgba.iter().zip(&shadowed.rgba).map(|(a, b)| i32::from(*a) - i32::from(*b)).max().unwrap_or(0);
    assert!(darkest >= 60, "the sphere's shadow darkens the floor by {darkest}");
    let cpu = render(&scene, 96, 96, 2)?;
    assert!(psnr(&cpu.rgba, &shadowed.rgba) >= 34.0, "the GPU shadow matches the CPU's");
    Ok(())
}

#[path = "support/look_scene.rs"]
#[allow(dead_code)]
mod look;

#[test]
fn the_gpu_renderer_matches_the_cpu_on_fog_bloom_tone_mapping_and_a_shadow_catcher() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let scene = look::look_scene()?;
    let cpu = render(&scene, 240, 180, 4)?;
    let gpu = gpu_image(&device, &queue, &scene, 240, 180);
    let (db, similar) = (psnr(&cpu.rgba, &gpu.rgba), ssim(&cpu.rgba, &gpu.rgba, 240, 180));
    eprintln!("look: {db:.2} dB, SSIM {similar:.5}");
    assert!(db >= 37.0 && similar >= 0.99, "look: {db:.2} dB, SSIM {similar:.5}");
    let renderer = Arc::new(GpuRenderer::new(&device, &queue)?);
    let paint = |renderer: &GpuRenderer| {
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
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let renderer = renderer.clone();
                let paint = &paint;
                scope.spawn(move || paint(&renderer))
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().expect("a thread")).collect()
    });
    assert!(hashes.iter().all(|hash| *hash == one), "four threads paint the bytes one does");
    Ok(())
}

#[test]
fn the_gpu_shadow_catcher_is_dark_in_shadow_and_clear_where_lit() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let mut scene = look::look_scene()?;
    scene.camera.position = Vec3::new(0.0, 4.0, 0.01);
    scene.fog = None;
    scene.bloom = None;
    scene.environment = Environment::None;
    scene.background = None;
    scene.objects.truncate(2);
    let image = gpu_image(&device, &queue, &scene, 96, 96);
    let at = |x: u32, y: u32| image.rgba[((y * 96 + x) * 4) as usize..][..4].to_vec();
    assert!(at(20, 48)[3] > 150 && at(20, 48)[0] < 10, "the shadow is dark: {:?}", at(20, 48));
    assert_eq!(at(90, 48)[3], 0, "the lit catcher is clear");
    Ok(())
}

#[test]
fn extreme_hdr_emissive_bloom_stays_bright_without_f16_nan_corruption() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    for tone in [nsh_motion_3d::ToneMapping::Aces, nsh_motion_3d::ToneMapping::Neutral] {
        for emissive_val in [10_000.0, 100_000.0] {
            let mut scene = Scene::default();
            scene.environment = Environment::None;
            scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
            scene.tone_mapping = tone;
            scene.exposure = 10.0;
            let mut bloom = nsh_motion_3d::Bloom::default();
            bloom.threshold = 1.0;
            bloom.intensity = 0.8;
            bloom.radius = 0.08;
            scene.bloom = Some(bloom);
            scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
            scene.camera.target = Vec3::ZERO;
            let mut emissive = Material::default();
            emissive.color = Vec4::new(0.0, 0.0, 0.0, 1.0);
            emissive.emissive = Vec3::splat(emissive_val);
            scene.objects = vec![mesh("sphere", &[0.5], Mat4::IDENTITY, emissive)?];
            let image = gpu_image(&device, &queue, &scene, 96, 96);
            let at = |x: u32, y: u32| &image.rgba[((y * 96 + x) * 4) as usize..][..4];
            let center = at(48, 48);
            let halo = at(64, 48);
            assert!(
                center[0] >= 250 && center[1] >= 250 && center[2] >= 250,
                "center should clamp white for {tone:?} emissive={emissive_val}: {center:?}"
            );
            assert!(
                halo[0] >= 200 && halo[1] >= 200 && halo[2] >= 200,
                "bloom halo should stay bright for {tone:?} emissive={emissive_val}: {halo:?}"
            );
        }
    }
    Ok(())
}
