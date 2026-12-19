use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{
    Assets, Blending, Environment, Instance, Light, LightKind, Material, ModelPart, Object, Result, Scene, Texture,
    TextureFilter, TextureWrap, ToneMapping, parse_scene, primitive, render,
};

fn mat(setup: impl FnOnce(&mut Material)) -> Material {
    let mut material = Material::default();
    setup(&mut material);
    material
}

fn glass(setup: impl FnOnce(&mut Material)) -> Material {
    mat(|material| {
        material.transmission = 1.0;
        material.ior = 1.5;
        material.thickness = 0.4;
        material.roughness = 0.0;
        setup(material);
    })
}

fn unlit(color: Vec4) -> Material {
    mat(|material| {
        material.unlit = true;
        material.color = color;
    })
}

fn mesh(geometry: &str, args: &[f32], matrix: Mat4, material: Material) -> Result<Object> {
    Ok(Object::Mesh { mesh: Arc::new(primitive(geometry, args)?), matrix, material })
}

fn plane(size: [f32; 2], position: Vec3, material: Material) -> Result<Object> {
    mesh("plane", &size, Mat4::from_translation(position), material)
}

fn stripes() -> Result<Object> {
    let mut texels = Vec::new();
    for _ in 0..8 {
        for x in 0..64 {
            let value = if (x / 2) % 2 == 0 { 255 } else { 0 };
            texels.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let texture = Texture::from_srgb_rgba8(64, 8, &texels)?.with_sampler(
        TextureWrap::ClampToEdge,
        TextureWrap::ClampToEdge,
        TextureFilter::Nearest,
    );
    let material = mat(|material| {
        material.unlit = true;
        material.texture = Some(Arc::new(texture));
    });
    plane([8.0, 6.0], Vec3::new(0.0, 0.0, -2.0), material)
}

fn backdrop(color: Vec4) -> Result<Object> {
    plane([8.0, 6.0], Vec3::new(0.0, 0.0, -2.0), unlit(color))
}

fn sphere(material: Material) -> Result<Object> {
    mesh("sphere", &[0.9], Mat4::IDENTITY, material)
}

fn scene(objects: Vec<Object>) -> Scene {
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
    scene.camera.target = Vec3::ZERO;
    scene.objects = objects;
    scene
}

fn pixel(image: &supermotion_3d::Image, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    image.rgba[offset..offset + 4].try_into().expect("pixel")
}

fn luminance(pixel: [u8; 4]) -> u32 {
    u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2])
}

const SIZE: (u32, u32) = (96, 64);
const GLASS_BOUNDS: (u32, u32, u32, u32) = (34, 18, 62, 46);

fn glass_pixels(image: &supermotion_3d::Image) -> Vec<[u8; 4]> {
    let (x0, y0, x1, y1) = GLASS_BOUNDS;
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| pixel(image, x, y))).collect()
}

fn contrast(pixels: &[[u8; 4]]) -> u64 {
    let width = (GLASS_BOUNDS.2 - GLASS_BOUNDS.0) as usize;
    pixels
        .chunks(width)
        .map(|row| row.windows(2).map(|pair| luminance(pair[0]).abs_diff(luminance(pair[1]))).sum::<u32>())
        .sum::<u32>() as u64
}

#[test]
fn clear_glass_shifts_the_stripes_behind_it_and_ior_one_leaves_them_untouched() -> Result<()> {
    let plain = render(&scene(vec![stripes()?]), SIZE.0, SIZE.1, 1)?;
    let flat_ior = glass(|material| material.ior = 1.0);
    let flat = render(&scene(vec![stripes()?, sphere(flat_ior)?]), SIZE.0, SIZE.1, 1)?;
    assert_eq!(flat.rgba, plain.rgba, "ior 1 glass over an opaque backdrop is invisible, to the byte");
    let refracted = render(&scene(vec![stripes()?, sphere(glass(|_| {}))?]), SIZE.0, SIZE.1, 1)?;
    let moved = glass_pixels(&refracted);
    assert!(moved.iter().all(|p| p[3] == 255), "clear glass over stripes stays fully visible");
    let differing = moved.iter().zip(glass_pixels(&flat)).filter(|(a, b)| a[..3] != b[..3]).count();
    assert!(differing > moved.len() / 4, "ior 1.5 displaces the stripes seen through the sphere: {differing}");
    Ok(())
}

#[test]
fn frosted_glass_blurs_the_refracted_stripes_relative_to_clear_glass() -> Result<()> {
    let clear = render(&scene(vec![stripes()?, sphere(glass(|_| {}))?]), SIZE.0, SIZE.1, 1)?;
    let frosted = glass(|material| material.roughness = 0.5);
    let frosted = render(&scene(vec![stripes()?, sphere(frosted)?]), SIZE.0, SIZE.1, 1)?;
    let (clear_contrast, frosted_contrast) = (contrast(&glass_pixels(&clear)), contrast(&glass_pixels(&frosted)));
    assert!(
        frosted_contrast * 2 < clear_contrast,
        "roughness 0.5 blurs the stripes: {frosted_contrast} vs {clear_contrast}"
    );
    let greys = glass_pixels(&frosted).iter().filter(|p| p[0] != 0 && p[0] != 255).count();
    assert!(greys > glass_pixels(&frosted).len() / 2, "frosted stripes mix into greys: {greys}");
    Ok(())
}

#[test]
fn volume_attenuation_tints_the_backdrop_by_beer_lambert() -> Result<()> {
    let white = Vec4::new(1.0, 1.0, 1.0, 1.0);
    let srgb = |value: f32| (supermotion_3d::linear_to_srgb(value) * 255.0).round() as i32;
    for (thickness, expected_blue) in [(1.0, srgb(0.25)), (0.5, srgb(0.5)), (0.0, 255)] {
        let tinted = glass(|material| {
            material.attenuation_color = Vec3::new(0.0, 1.0, 0.5);
            material.attenuation_distance = 0.5;
            material.thickness = thickness;
        });
        let image = render(&scene(vec![backdrop(white)?, sphere(tinted)?]), SIZE.0, SIZE.1, 1)?;
        let centre = pixel(&image, 48, 32);
        assert_eq!(centre[3], 255, "thickness {thickness}: the backdrop shows through at full alpha");
        assert_eq!(centre[1], 255, "thickness {thickness}: green passes: {centre:?}");
        assert!(
            (i32::from(centre[2]) - expected_blue).abs() <= 2,
            "thickness {thickness}: blue = 0.5^(thickness / 0.5) = {expected_blue}, got {centre:?}"
        );
        assert_eq!(
            centre[0],
            if thickness > 0.0 { 0 } else { 255 },
            "thickness {thickness}: red = 0^(thickness / 0.5)"
        );
    }
    let infinite = glass(|material| {
        material.attenuation_color = Vec3::new(0.0, 1.0, 0.5);
        material.thickness = 1.0;
    });
    let image = render(&scene(vec![backdrop(white)?, sphere(infinite)?]), SIZE.0, SIZE.1, 1)?;
    assert_eq!(pixel(&image, 48, 32), [255, 255, 255, 255], "an infinite attenuation distance tints nothing");
    Ok(())
}

#[test]
fn glass_over_a_transparent_backdrop_keeps_its_reflections_and_tint() -> Result<()> {
    let green = glass(|material| material.color = Vec4::new(0.2, 0.9, 0.4, 1.0));
    let mut scene = scene(vec![sphere(green)?]);
    scene.environment = Environment::Studio;
    let clear = render(&scene, SIZE.0, SIZE.1, 1)?;
    let visible = glass_pixels(&clear).iter().filter(|p| p[3] > 0 && luminance(**p) > 0).count();
    assert!(
        visible > glass_pixels(&clear).len() / 2,
        "over a null background the sphere's reflections show: {visible}"
    );
    assert!(clear.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0), "the void around it stays transparent");
    scene.background = Some(Vec4::new(0.1, 0.2, 0.9, 1.0));
    let over_blue = render(&scene, SIZE.0, SIZE.1, 1)?;
    assert!(
        glass_pixels(&over_blue).iter().all(|p| p[3] == 255),
        "over a coloured backdrop the glass alpha does not vanish at transmission 1"
    );
    let centre = pixel(&over_blue, 48, 32);
    assert!(
        centre[1] > 90 && centre[2] > 90 && centre[0] < 60,
        "the green base colour tints the blue backdrop: {centre:?}"
    );
    scene.background = None;
    scene.camera.ortho_height = Some(3.0);
    let ortho = render(&scene, SIZE.0, SIZE.1, 1)?;
    assert!(glass_pixels(&ortho).iter().any(|p| p[3] > 0), "an orthographic camera refracts too");
    Ok(())
}

#[test]
fn standard_transparency_draws_over_glass_and_the_glass_never_writes_depth() -> Result<()> {
    let red = unlit(Vec4::new(1.0, 0.0, 0.0, 0.5));
    let additive = mat(|material| {
        material.unlit = true;
        material.blending = Blending::Additive;
        material.color = Vec4::new(0.0, 0.0, 1.0, 1.0);
    });
    let catcher = mat(|material| material.shadow_catcher = Some(0.7));
    let mut scene = scene(vec![
        backdrop(Vec4::ONE)?,
        sphere(glass(|_| {}))?,
        plane([0.4, 0.4], Vec3::new(0.0, 0.0, 1.2), red)?,
        plane([0.4, 0.4], Vec3::new(1.5, 0.0, -1.0), additive)?,
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[6.0, 6.0])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, -1.2, 0.0))
                * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            material: catcher,
        },
    ]);
    let mut sun = Light::default();
    sun.kind = LightKind::Directional;
    sun.position = Vec3::new(2.0, 6.0, 1.0);
    sun.intensity = 2.0;
    scene.lights = vec![sun];
    scene.shadows = true;
    let image = render(&scene, SIZE.0, SIZE.1, 2)?;
    let centre = pixel(&image, 48, 32);
    assert!(centre[0] > 150 && centre[2] > 50, "the half-transparent red plane blends over the glass: {centre:?}");
    let glow = pixel(&image, 76, 32);
    assert!(glow[2] > 250 && glow[0] > 100, "the additive plane adds over the backdrop: {glow:?}");
    assert!(
        image.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255 && p[..3] != [255, 255, 255]),
        "the frame is painted"
    );
    Ok(())
}

#[test]
fn a_refractive_frame_is_the_same_at_one_and_four_threads() -> Result<()> {
    let mut scene = scene(vec![stripes()?, sphere(glass(|_| {}))?]);
    scene.antialias = 4;
    scene.background = Some(Vec4::new(0.3, 0.5, 0.7, 1.0));
    let one = render(&scene, SIZE.0, SIZE.1, 1)?;
    assert_eq!(one.rgba, render(&scene, SIZE.0, SIZE.1, 4)?.rgba, "1T == 4T with refraction");
    scene.antialias = 2;
    assert_eq!(render(&scene, SIZE.0, SIZE.1, 3)?.rgba, render(&scene, SIZE.0, SIZE.1, 1)?.rgba);
    Ok(())
}

#[test]
fn an_invalid_transmission_material_fails_the_render_naming_the_field() -> Result<()> {
    for (field, value, message) in [
        ("ior", 0.5, "ior must be from 1 to 2.5, not 0.5"),
        ("ior", 3.0, "ior must be from 1 to 2.5, not 3"),
        ("thickness", -1.0, "thickness must be 0 or more, not -1"),
        ("attenuation_distance", 0.0, "attenuationDistance must be above 0 or infinity, not 0"),
        ("attenuation_distance", f32::NAN, "attenuationDistance must be above 0 or infinity, not NaN"),
    ] {
        let material = glass(|material| match field {
            "ior" => material.ior = value,
            "thickness" => material.thickness = value,
            _ => material.attenuation_distance = value,
        });
        let error = render(&scene(vec![sphere(material)?]), 16, 16, 1).expect_err("an error");
        assert!(error.message().contains(message), "{message}: {}", error.message());
    }
    let too_much = glass(|material| material.transmission = 2.0);
    let error = render(&scene(vec![sphere(too_much)?]), 16, 16, 1).expect_err("an error");
    assert!(error.message().contains("transmission must be from 0 to 1"));
    let unused = mat(|material| {
        material.ior = 0.5;
        material.thickness = -1.0;
        material.attenuation_distance = -1.0;
    });
    render(&scene(vec![sphere(unused)?]), 16, 16, 1).expect("without transmission the volume fields are unused");
    Ok(())
}

struct StubAssets;

impl Assets for StubAssets {
    fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
        Err(supermotion_3d::Error::new(format!("no model {src}")))
    }

    fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
        Err(supermotion_3d::Error::new(format!("no texture {src}")))
    }
}

fn parsed(material: &str) -> Result<Material> {
    let json = format!(
        r#"{{"camera":{{"position":[0,0,4],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"material":{material}}}]}}"#
    );
    let scene = parse_scene(&json, &mut StubAssets)?;
    let Object::Mesh { material, .. } = &scene.objects[0] else { panic!("a mesh") };
    Ok(material.clone())
}

#[test]
fn json_material_takes_transmission_fields_and_rejects_bad_ones_naming_the_field() -> Result<()> {
    let material = parsed(
        r#"{"transmission":0.8,"ior":1.33,"thickness":0.25,"attenuationColor":[0,0.5,1],"attenuationDistance":0.5}"#,
    )?;
    assert_eq!((material.transmission, material.ior, material.thickness), (0.8, 1.33, 0.25));
    assert_eq!(material.attenuation_color, supermotion_3d::srgb_color(0.0, 0.5, 1.0), "an sRGB colour goes linear");
    assert_eq!(material.attenuation_distance, 0.5);
    assert!(material.is_transparent());
    assert!(parsed(r#"{"transmission":1,"attenuationDistance":"infinity"}"#)?.attenuation_distance.is_infinite());
    assert_eq!(parsed(r#"{"color":[1,0,0]}"#)?.transmission, 0.0, "transmission defaults to 0");
    for (material, message) in [
        (r#"{"transmission":1.5}"#, "material transmission must be from 0 to 1, not 1.5"),
        (r#"{"transmission":-0.1}"#, "material transmission must be from 0 to 1, not -0.1"),
        (r#"{"transmission":"glass"}"#, "material transmission must be a finite number"),
        (r#"{"ior":0.9}"#, "material ior must be from 1 to 2.5, not 0.9"),
        (r#"{"ior":3}"#, "material ior must be from 1 to 2.5, not 3"),
        (r#"{"thickness":-1}"#, "material thickness must be 0 or more, not -1"),
        (r#"{"attenuationDistance":0}"#, "material attenuationDistance must be above 0 or \"infinity\", not 0"),
        (r#"{"attenuationDistance":-2}"#, "material attenuationDistance must be above 0 or \"infinity\", not -2"),
        (r#"{"attenuationDistance":"far"}"#, "material attenuationDistance must be a finite number, not \"far\""),
        (r#"{"attenuationColor":"nope"}"#, "material attenuationColor must be an array of numbers"),
    ] {
        let error = parsed(material).expect_err("an error").message().to_owned();
        assert!(error.contains("Mesh: ") && error.contains(message), "{message}: {error}");
    }
    Ok(())
}

#[test]
fn instanced_glass_refracts_each_instance_in_depth_order() -> Result<()> {
    let far = Mat4::from_translation(Vec3::new(0.6, 0.0, -0.5)) * Mat4::from_scale(Vec3::splat(0.5));
    let near = Mat4::from_translation(Vec3::new(-0.6, 0.0, 1.0)) * Mat4::from_scale(Vec3::splat(0.5));
    let instances = [far, near].map(|matrix| Instance { matrix, ..Instance::default() });
    let scene = scene(vec![
        stripes()?,
        Object::InstancedMesh {
            mesh: Arc::new(primitive("sphere", &[0.9])?),
            matrix: Mat4::IDENTITY,
            material: glass(|_| {}),
            instances: instances.to_vec(),
        },
    ]);
    let image = render(&scene, SIZE.0, SIZE.1, 1)?;
    let (left, right) = (pixel(&image, 40, 32), pixel(&image, 72, 32));
    assert_ne!(left[..3], right[..3], "both instances show their own refracted stripes: {left:?} {right:?}");
    assert_eq!((left[3], right[3]), (255, 255));
    Ok(())
}
