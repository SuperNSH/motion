#![cfg(feature = "gpu")]

use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use nsh_motion_3d::gpu::{GpuRenderer, render_gpu};
use nsh_motion_3d::{
    AlphaMode, Blending, Environment, FontBook, Image, Instance, Light, LightKind, Material, Mesh, Object, Result,
    Scene, Text3DOptions, Texture, TextureFilter, TextureWrap, ToneMapping, lathe_mesh, primitive, render, srgb_color,
    text_mesh,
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

#[test]
fn unlit_multi_maps_uv_repeat_and_vertex_colors_match_cpu_on_gpu() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let mut scene = Scene::default();
    scene.environment = Environment::Studio;
    scene.env_intensity = 0.6;
    scene.antialias = 2;
    scene.tone_mapping = ToneMapping::Linear;
    scene.background = Some(Vec4::new(0.04, 0.05, 0.08, 1.0));
    scene.camera.position = Vec3::new(0.0, 0.6, 4.2);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![
        light(LightKind::Directional, Vec3::new(2.0, 3.0, 2.5), 2.2, Vec3::ONE),
        light(
            LightKind::Hemisphere { ground_color: srgb_color(0.25, 0.12, 0.08) },
            Vec3::Y,
            0.7,
            srgb_color(0.5, 0.75, 1.0),
        ),
    ];

    let checker =
        Texture::from_srgb_rgba8(2, 2, &[240, 60, 60, 255, 60, 240, 120, 255, 60, 120, 240, 255, 240, 220, 60, 255])?
            .with_repeat(glam::Vec2::new(2.0, 3.0));
    let emissive = Texture::from_srgb_rgba8(2, 2, &[0, 0, 0, 255, 180, 90, 20, 255, 20, 140, 220, 255, 0, 0, 0, 255])?
        .with_repeat(glam::Vec2::new(2.0, 2.0));
    let normal = Texture::from_linear_rgba8(
        2,
        2,
        &[180, 128, 220, 255, 80, 128, 220, 255, 128, 180, 220, 255, 128, 80, 220, 255],
    )?;
    let metal_rough =
        Texture::from_linear_rgba8(2, 2, &[0, 60, 230, 255, 0, 220, 20, 255, 0, 140, 180, 255, 0, 90, 80, 255])?;
    let ao = Texture::from_linear_rgba8(
        2,
        2,
        &[255, 255, 255, 255, 90, 90, 90, 255, 140, 140, 140, 255, 220, 220, 220, 255],
    )?;

    let mut pbr_maps = Material::default();
    pbr_maps.metalness = 1.0;
    pbr_maps.roughness = 1.0;
    pbr_maps.emissive = Vec3::splat(0.5);
    pbr_maps.texture = Some(Arc::new(checker));
    pbr_maps.emissive_map = Some(Arc::new(emissive));
    pbr_maps.normal_map = Some(Arc::new(normal));
    pbr_maps.roughness_map = Some(Arc::new(metal_rough));
    pbr_maps.metalness_from_roughness = true;
    pbr_maps.ao_map = Some(Arc::new(ao));

    let mut unlit = Material::default();
    unlit.color = srgb_color(0.2, 0.8, 0.4).extend(1.0);
    unlit.unlit = true;

    let lathe_profile = [glam::Vec2::new(0.2, -0.5), glam::Vec2::new(0.5, 0.0), glam::Vec2::new(0.25, 0.5)];
    let lathe_colors = [
        srgb_color(1.0, 0.2, 0.2).extend(1.0),
        srgb_color(0.2, 1.0, 0.3).extend(1.0),
        srgb_color(0.2, 0.4, 1.0).extend(1.0),
    ];
    let lathe = lathe_mesh(&lathe_profile, 24, 0.0, std::f32::consts::TAU, Some(&lathe_colors))?;

    let mut custom = Mesh::default();
    custom.positions = vec![Vec3::new(-0.4, -0.35, 0.0), Vec3::new(0.4, -0.35, 0.0), Vec3::new(0.0, 0.45, 0.0)];
    custom.normals = vec![Vec3::Z; 3];
    custom.uvs = vec![glam::Vec2::ZERO, glam::Vec2::X, glam::Vec2::new(0.5, 1.0)];
    custom.colors = vec![
        srgb_color(1.0, 0.1, 0.1).extend(1.0),
        srgb_color(0.1, 1.0, 0.1).extend(1.0),
        srgb_color(0.1, 0.2, 1.0).extend(1.0),
    ];
    custom.indices = vec![0, 1, 2];

    scene.objects = vec![
        mesh("plane", &[1.3, 1.3], Mat4::from_translation(Vec3::new(-1.15, 0.0, 0.0)), pbr_maps)?,
        mesh("box", &[0.7, 0.7, 0.7], Mat4::from_translation(Vec3::new(0.0, 0.55, 0.0)), unlit)?,
        Object::Mesh {
            mesh: Arc::new(lathe),
            matrix: Mat4::from_translation(Vec3::new(1.15, 0.0, 0.0)),
            material: material(Vec4::ONE, 0.1, 0.45),
        },
        Object::Mesh {
            mesh: Arc::new(custom),
            matrix: Mat4::from_translation(Vec3::new(0.0, -0.55, 0.2)),
            material: material(Vec4::ONE, 0.0, 0.6),
        },
    ];

    let cpu = render(&scene, 240, 180, 4)?;
    let cpu1 = render(&scene, 240, 180, 1)?;
    assert_eq!(cpu.rgba, cpu1.rgba, "CPU 1T == 4T");
    let gpu = gpu_image(&device, &queue, &scene, 240, 180);
    let (db, similar) = (psnr(&cpu.rgba, &gpu.rgba), ssim(&cpu.rgba, &gpu.rgba, 240, 180));
    eprintln!("cinema maps/unlit/hemi/vcolor: {db:.2} dB, SSIM {similar:.5}");
    assert!(db >= 36.0 && similar >= 0.99, "cinema parity: {db:.2} dB, SSIM {similar:.5}");

    let unlit_px = &gpu.rgba[((50 * 240 + 120) * 4) as usize..][..4];
    assert!(
        (i32::from(unlit_px[0]) - 51).abs() <= 2
            && (i32::from(unlit_px[1]) - 204).abs() <= 2
            && (i32::from(unlit_px[2]) - 102).abs() <= 2,
        "unlit box renders exact linear sRGB color unaffected by lights: {unlit_px:?}"
    );
    Ok(())
}

#[test]
fn instanced_additive_and_shadow_tuning_match_cpu_and_stay_deterministic() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let mut scene = Scene::default();
    scene.environment = Environment::Studio;
    scene.env_intensity = 0.0;
    scene.shadows = true;
    scene.antialias = 2;
    scene.tone_mapping = ToneMapping::Linear;
    scene.background = Some(Vec4::new(0.05, 0.05, 0.07, 1.0));
    scene.camera.position = Vec3::new(0.0, 2.4, 4.4);
    scene.camera.target = Vec3::new(0.0, 0.1, 0.0);
    let mut sun = light(LightKind::Directional, Vec3::new(2.2, 4.0, 1.8), 1.8, Vec3::ONE);
    sun.shadow_map_size = Some(512);
    sun.shadow_softness = 2.0;
    sun.shadow_strength = 0.65;
    sun.shadow_bounds = Some(4.0);
    scene.lights = vec![sun, light(LightKind::Ambient, Vec3::ZERO, 0.15, Vec3::ONE)];

    let cube = Arc::new(primitive("box", &[0.45, 0.45, 0.45])?);
    let instances = vec![
        Instance {
            matrix: Mat4::from_translation(Vec3::new(-0.9, 0.45, 0.0)),
            color: srgb_color(0.95, 0.25, 0.2).extend(1.0),
        },
        Instance {
            matrix: Mat4::from_translation(Vec3::new(0.0, 0.45, 0.0)) * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)),
            color: srgb_color(0.2, 0.9, 0.35).extend(1.0),
        },
        Instance {
            matrix: Mat4::from_translation(Vec3::new(0.9, 0.45, 0.0)),
            color: srgb_color(0.25, 0.45, 0.98).extend(1.0),
        },
    ];

    let mut glow_mat = Material::default();
    glow_mat.color = srgb_color(0.4, 0.3, 0.1).extend(0.6);
    glow_mat.unlit = true;
    glow_mat.blending = Blending::Additive;
    glow_mat.cast_shadow = false;
    glow_mat.receive_shadow = false;

    let glow_instances = vec![
        Instance { matrix: Mat4::from_translation(Vec3::new(-0.2, 0.5, 0.55)), color: Vec4::ONE },
        Instance { matrix: Mat4::from_translation(Vec3::new(0.2, 0.5, 0.55)), color: Vec4::ONE },
    ];

    scene.objects = vec![
        mesh(
            "box",
            &[6.0, 0.1, 6.0],
            Mat4::from_translation(Vec3::new(0.0, -0.05, 0.0)),
            material(Vec4::splat(0.75), 0.0, 0.85),
        )?,
        Object::InstancedMesh {
            mesh: cube,
            matrix: Mat4::IDENTITY,
            material: material(Vec4::ONE, 0.1, 0.5),
            instances,
        },
        Object::InstancedMesh {
            mesh: Arc::new(primitive("sphere", &[0.32])?),
            matrix: Mat4::IDENTITY,
            material: glow_mat.clone(),
            instances: glow_instances,
        },
        mesh("plane", &[0.8, 0.8], Mat4::from_translation(Vec3::new(0.0, 0.5, 0.7)), glow_mat)?,
    ];

    let cpu1 = render(&scene, 200, 150, 1)?;
    let cpu4 = render(&scene, 200, 150, 4)?;
    assert_eq!(cpu1.rgba, cpu4.rgba, "instanced + additive + shadow tuning CPU 1T == 4T");
    let gpu = gpu_image(&device, &queue, &scene, 200, 150);
    let (db, similar) = (psnr(&cpu4.rgba, &gpu.rgba), ssim(&cpu4.rgba, &gpu.rgba, 200, 150));
    eprintln!("instanced/additive/shadow-tuning: {db:.2} dB, SSIM {similar:.5}");
    assert!(db >= 35.0 && similar >= 0.99, "instanced parity: {db:.2} dB, SSIM {similar:.5}");

    let renderer = Arc::new(GpuRenderer::new(&device, &queue)?);
    let scene = Arc::new(scene);
    let one = blake3::hash(&renderer.encode_and_submit(&scene, 160, 120)?.read(&device, &queue)?.rgba);
    let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
        (0..4)
            .map(|_| {
                let (r, s) = (renderer.clone(), scene.clone());
                let (d, q) = (&device, &queue);
                scope.spawn(move || blake3::hash(&r.encode_and_submit(&s, 160, 120).unwrap().read(d, q).unwrap().rgba))
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect()
    });
    assert!(hashes.iter().all(|h| *h == one), "GPU 1T == 4T deterministic");
    Ok(())
}

#[test]
fn env_intensity_scales_environment_ibl_on_cpu_and_gpu() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let make = |intensity: f32| -> Result<Scene> {
        let mut scene = Scene::default();
        scene.environment = Environment::Studio;
        scene.env_intensity = intensity;
        scene.antialias = 1;
        scene.tone_mapping = ToneMapping::Linear;
        scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
        scene.camera.position = Vec3::new(0.0, 0.0, 3.0);
        scene.camera.target = Vec3::ZERO;
        scene.objects = vec![mesh("sphere", &[0.8], Mat4::IDENTITY, material(Vec4::splat(0.6), 0.2, 0.5))?];
        Ok(scene)
    };
    let zero_cpu = render(&make(0.0)?, 64, 64, 1)?;
    let zero_gpu = gpu_image(&device, &queue, &make(0.0)?, 64, 64);
    let one_gpu = gpu_image(&device, &queue, &make(1.0)?, 64, 64);
    let two_gpu = gpu_image(&device, &queue, &make(2.0)?, 64, 64);
    let center = |img: &Image| img.rgba[((32 * 64 + 32) * 4) as usize];
    assert_eq!(center(&zero_cpu), 0, "envIntensity 0 produces dark sphere on CPU");
    assert_eq!(center(&zero_gpu), 0, "envIntensity 0 produces dark sphere on GPU");
    assert!(center(&one_gpu) > 40, "envIntensity 1 illuminates sphere: {}", center(&one_gpu));
    assert!(center(&two_gpu) > center(&one_gpu) + 20, "envIntensity 2 is brighter than 1");
    Ok(())
}

#[test]
fn instanced_auto_per_instance_alpha_and_additive_over_translucent_match_cpu() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.antialias = 1;
    scene.tone_mapping = ToneMapping::Linear;
    scene.background = Some(Vec4::new(0.1, 0.2, 0.8, 1.0));
    scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![light(LightKind::Ambient, Vec3::ZERO, 1.0, Vec3::ONE)];

    let mut auto_mat = Material::default();
    auto_mat.color = Vec4::ONE;
    auto_mat.unlit = true;
    auto_mat.alpha_mode = AlphaMode::Auto;

    let mut glass_mat = Material::default();
    glass_mat.color = srgb_color(0.1, 0.85, 0.2).extend(0.5);
    glass_mat.unlit = true;
    glass_mat.alpha_mode = AlphaMode::Blend;

    let mut add_mat = Material::default();
    add_mat.color = srgb_color(0.8, 0.2, 0.1).extend(0.6);
    add_mat.unlit = true;
    add_mat.blending = Blending::Additive;

    scene.objects = vec![
        mesh("plane", &[1.6, 1.6], Mat4::from_translation(Vec3::new(0.7, 0.0, 0.0)), glass_mat)?,
        Object::InstancedMesh {
            mesh: Arc::new(primitive("plane", &[1.2, 1.2])?),
            matrix: Mat4::IDENTITY,
            material: auto_mat,
            instances: vec![Instance {
                matrix: Mat4::from_translation(Vec3::new(-0.8, 0.0, 0.3)),
                color: srgb_color(1.0, 0.1, 0.1).extend(0.4),
            }],
        },
        Object::InstancedMesh {
            mesh: Arc::new(primitive("plane", &[0.9, 0.9])?),
            matrix: Mat4::IDENTITY,
            material: add_mat,
            instances: vec![
                Instance { matrix: Mat4::from_translation(Vec3::new(0.5, 0.0, -0.4)), color: Vec4::ONE },
                Instance { matrix: Mat4::from_translation(Vec3::new(0.9, 0.0, 0.4)), color: Vec4::ONE },
            ],
        },
    ];

    let cpu = render(&scene, 160, 120, 2)?;
    let gpu = gpu_image(&device, &queue, &scene, 160, 120);
    let (db, similar) = (psnr(&cpu.rgba, &gpu.rgba), ssim(&cpu.rgba, &gpu.rgba, 160, 120));
    eprintln!("instanced alpha + additive order: {db:.2} dB, SSIM {similar:.5}");
    assert!(db >= 40.0 && similar >= 0.995, "instanced alpha/additive parity: {db:.2} dB, SSIM {similar:.5}");

    let left_px = &gpu.rgba[((60 * 160 + 48) * 4) as usize..][..4];
    assert!(
        left_px[2] > 100 && left_px[0] > 100,
        "per-instance alpha=0.4 blends red over blue background instead of overwriting: {left_px:?}"
    );
    Ok(())
}

#[test]
fn instanced_shadow_catcher_expands_shadow_bounds_on_gpu() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.shadows = true;
    scene.antialias = 1;
    scene.tone_mapping = ToneMapping::Linear;
    scene.background = None;
    scene.camera.position = Vec3::new(0.0, 7.0, 0.01);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![light(LightKind::Directional, Vec3::new(6.0, 1.5, 0.0), 2.0, Vec3::ONE)];
    let mut catcher = Material::default();
    catcher.shadow_catcher = Some(0.8);
    catcher.cast_shadow = false;
    scene.objects = vec![
        mesh("sphere", &[0.4], Mat4::from_translation(Vec3::new(1.5, 0.8, 0.0)), material(Vec4::ONE, 0.0, 0.9))?,
        Object::InstancedMesh {
            mesh: Arc::new(primitive("plane", &[10.0, 10.0])?),
            matrix: Mat4::IDENTITY,
            material: catcher,
            instances: vec![Instance { matrix: Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2), color: Vec4::ONE }],
        },
    ];
    let cpu = render(&scene, 96, 96, 2)?;
    let gpu = gpu_image(&device, &queue, &scene, 96, 96);
    let db = psnr(&cpu.rgba, &gpu.rgba);
    assert!(db >= 35.0, "instanced shadow catcher matches CPU: {db:.2} dB");
    let shadow_hits = gpu.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 120 && p[0] < 10).count();
    assert!(shadow_hits > 10, "instanced catcher draws cast shadow at shallow angle: {shadow_hits}");
    Ok(())
}

fn pixel_at(image: &Image, x: usize, y: usize) -> [u8; 4] {
    let offset = (y * image.width as usize + x) * 4;
    image.rgba[offset..offset + 4].try_into().expect("pixel")
}

fn stripes() -> Result<Texture> {
    let mut texels = Vec::new();
    for _ in 0..8 {
        for x in 0..64 {
            let value = if (x / 8) % 2 == 0 { 255 } else { 0 };
            texels.extend_from_slice(&[value, value, value, 255]);
        }
    }
    Ok(Texture::from_srgb_rgba8(64, 8, &texels)?.with_sampler(
        TextureWrap::ClampToEdge,
        TextureWrap::ClampToEdge,
        TextureFilter::Linear,
    ))
}

fn glass_scene(antialias: u32, roughness: f32, backdrop: Option<Vec4>, sky: bool) -> Result<Scene> {
    let mut scene = Scene::default();
    scene.environment = Environment::Studio;
    scene.antialias = antialias;
    scene.background = backdrop;
    scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
    let mut striped = material(Vec4::ONE, 0.0, 0.5);
    striped.unlit = true;
    striped.texture = Some(Arc::new(stripes()?));
    let mut glass = material(Vec4::new(0.6, 1.0, 0.8, 1.0), 0.0, roughness);
    glass.transmission = 1.0;
    glass.ior = 1.5;
    glass.thickness = 0.4;
    glass.attenuation_color = Vec3::new(0.3, 1.0, 0.6);
    glass.attenuation_distance = 0.8;
    glass.clearcoat = 0.5;
    let mut red = material(Vec4::new(1.0, 0.0, 0.0, 0.5), 0.0, 0.5);
    red.unlit = true;
    scene.objects = vec![
        mesh("plane", &[8.0, 6.0], Mat4::from_translation(Vec3::new(0.0, 0.0, -2.0)), striped)?,
        mesh("sphere", &[0.9], Mat4::IDENTITY, glass)?,
        mesh("plane", &[0.3, 0.3], Mat4::from_translation(Vec3::new(0.0, 0.0, 1.3)), red)?,
    ];
    if sky {
        let mut texels = vec![Vec3::splat(0.05); 8 * 4];
        texels[2] = Vec3::new(30.0, 20.0, 10.0);
        texels[9] = Vec3::new(2.0, 6.0, 1.0);
        scene.env_map = Some(Arc::new(nsh_motion_3d::EnvMap::from_texels(8, 4, texels)?));
        scene.background_environment = true;
        scene.background = None;
    }
    Ok(scene)
}

#[test]
fn refractive_glass_matches_the_cpu_and_repeats_bit_identically_at_every_antialias() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let renderer = GpuRenderer::new(&device, &queue)?;
    for antialias in [1, 2, 4] {
        for (roughness, backdrop, sky) in [
            (0.0, None, false),
            (0.0, Some(Vec4::new(0.1, 0.2, 0.9, 1.0)), false),
            (0.5, None, false),
            (0.2, None, true),
        ] {
            let scene = glass_scene(antialias, roughness, backdrop, sky)?;
            let cpu = render(&scene, 320, 240, 4)?;
            let first = renderer.encode_and_submit(&scene, 320, 240).expect("encodes").read(&device, &queue)?;
            let again = renderer.encode_and_submit(&scene, 320, 240).expect("encodes").read(&device, &queue)?;
            assert_eq!(first.rgba, again.rgba, "antialias {antialias}: a repeated GPU frame is bit-identical");
            let (db, similar) = (psnr(&cpu.rgba, &first.rgba), ssim(&cpu.rgba, &first.rgba, 320, 240));
            eprintln!("glass antialias {antialias} roughness {roughness}: {db:.2} dB, SSIM {similar:.5}");
            let (least_db, least_ssim) = if antialias == 1 { (45.0, 0.995) } else { (34.0, 0.99) };
            assert!(
                db >= least_db && similar >= least_ssim,
                "antialias {antialias} roughness {roughness} backdrop {backdrop:?} sky {sky}: {db:.2} dB, SSIM {similar:.5}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_refractive_gpu_frame_refracts_blurs_and_tints_like_the_cpu() -> Result<()> {
    let Some((device, queue)) = device() else {
        return Ok(());
    };
    let renderer = GpuRenderer::new(&device, &queue)?;
    let frame = |scene: &Scene| {
        renderer.encode_and_submit(scene, 160, 120).expect("encodes").read(&device, &queue).expect("read")
    };
    let clear = frame(&glass_scene(1, 0.0, None, false)?);
    let mut flat = glass_scene(1, 0.0, None, false)?;
    if let Object::Mesh { material, .. } = &mut flat.objects[1] {
        material.ior = 1.0;
    }
    let unseen = frame(&flat);
    let (mut moved, mut visible, mut greys) = (0, 0, 0);
    let frosted = frame(&glass_scene(1, 0.5, None, false)?);
    for y in 40..80 {
        for x in 50..110 {
            let (a, b) = (pixel_at(&clear, x, y), pixel_at(&unseen, x, y));
            moved += usize::from(a[..3] != b[..3]);
            visible += usize::from(a[3] == 255);
            let p = pixel_at(&frosted, x, y);
            greys += usize::from(p[0] != 0 && p[0] != 255);
        }
    }
    assert!(moved > 2400 / 8, "ior 1.5 displaces the stripes on the GPU: {moved}");
    assert_eq!(visible, 2400, "clear glass over an opaque backdrop stays fully visible");
    assert!(greys > 2400 / 2, "roughness 0.5 frosts the refracted stripes: {greys}");
    let mut white = glass_scene(1, 0.0, Some(Vec4::ONE), false)?;
    white.tone_mapping = ToneMapping::Linear;
    white.objects.remove(0);
    white.objects.pop();
    let tinted = frame(&white);
    let c = pixel_at(&tinted, 80, 60);
    assert!(c[1] > c[2] && c[2] > c[0] && c[3] == 255, "the volume tints the white backdrop: {c:?}");
    Ok(())
}
