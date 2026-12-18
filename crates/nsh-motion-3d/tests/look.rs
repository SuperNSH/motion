use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use nsh_motion_3d::{
    Assets, Bloom, Environment, Fog, Image, Light, LightKind, Material, ModelPart, Object, Result, Scene, Ssao,
    Texture, ToneMapping, linear_to_srgb, parse_scene, primitive, render, srgb_color, srgb_to_linear,
};

#[path = "support/look_scene.rs"]
mod scenes;

use scenes::{brand_square, catcher_scene, dark_scene, glowing, look_scene, sun};

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    [image.rgba[offset], image.rgba[offset + 1], image.rgba[offset + 2], image.rgba[offset + 3]]
}

fn near(actual: [u8; 4], expected: [u8; 4], tolerance: i32) -> bool {
    actual.iter().zip(expected).all(|(a, e)| (i32::from(*a) - i32::from(e)).abs() <= tolerance)
}

#[test]
fn linear_tone_mapping_draws_a_brand_colour_unchanged() -> Result<()> {
    let mut scene = brand_square([1.0, 0.4, 0.2])?;
    let aces = pixel(&render(&scene, 64, 64, 1)?, 32, 32);
    scene.tone_mapping = ToneMapping::Linear;
    let linear = pixel(&render(&scene, 64, 64, 1)?, 32, 32);
    assert!(near(linear, [255, 102, 51, 255], 1), "#ff6633 stays #ff6633: {linear:?}");
    assert!(!near(aces, linear, 8), "ACES shifts the brand colour: {aces:?}");
    Ok(())
}

#[test]
fn exposure_scales_the_light_before_tone_mapping() -> Result<()> {
    let mut scene = brand_square([0.6, 0.6, 0.6])?;
    scene.tone_mapping = ToneMapping::Linear;
    scene.exposure = 0.5;
    let half = pixel(&render(&scene, 64, 64, 1)?, 32, 32);
    let expected = (linear_to_srgb(srgb_to_linear(0.6) * 0.5) * 255.0).round() as u8;
    assert!(near(half, [expected, expected, expected, 255], 1), "half the light: {half:?}, expected {expected}");
    Ok(())
}

#[test]
fn neutral_tone_mapping_keeps_the_hue_of_a_mid_colour() -> Result<()> {
    let mut scene = brand_square([0.416, 0.549, 0.686])?;
    scene.tone_mapping = ToneMapping::Neutral;
    let neutral = pixel(&render(&scene, 64, 64, 1)?, 32, 32);
    let hue = |r: f32, g: f32, b: f32| (3f32.sqrt() * (g - b)).atan2(2.0 * r - g - b).to_degrees();
    let source = hue(0.416, 0.549, 0.686);
    let drawn = hue(f32::from(neutral[0]) / 255.0, f32::from(neutral[1]) / 255.0, f32::from(neutral[2]) / 255.0);
    assert!((source - drawn).abs() < 3.0, "hue {source} becomes {drawn}: {neutral:?}");
    assert!(neutral[0] < neutral[1] && neutral[1] < neutral[2], "the channel order holds: {neutral:?}");
    Ok(())
}

fn fog_scene(fog: Fog) -> Result<Scene> {
    let mut scene = dark_scene(vec![
        glowing("plane", &[1.0, 1.0], Mat4::from_translation(Vec3::new(1.5, 0.0, 0.0)), Vec3::ONE)?,
        glowing("plane", &[4.0, 4.0], Mat4::from_translation(Vec3::new(-4.0, 0.0, -15.0)), Vec3::ONE)?,
    ]);
    scene.tone_mapping = ToneMapping::Linear;
    scene.fog = Some(fog);
    Ok(scene)
}

#[test]
fn linear_fog_hides_a_far_surface_and_spares_a_near_one() -> Result<()> {
    let scene = fog_scene(Fog::Linear { near: 6.0, far: 10.0, color: srgb_color(1.0, 0.0, 0.0) })?;
    let image = render(&scene, 96, 96, 1)?;
    assert!(
        near(pixel(&image, 82, 48), [255, 255, 255, 255], 1),
        "the near square is before the fog: {:?}",
        pixel(&image, 82, 48)
    );
    assert!(
        near(pixel(&image, 25, 48), [255, 0, 0, 255], 1),
        "the far square is lost in red fog: {:?}",
        pixel(&image, 25, 48)
    );
    Ok(())
}

#[test]
fn exponential_fog_thickens_with_distance() -> Result<()> {
    let scene = fog_scene(Fog::Exp2 { density: 0.15, color: srgb_color(1.0, 0.0, 0.0) })?;
    let image = render(&scene, 96, 96, 1)?;
    let close = pixel(&image, 82, 48);
    assert!(close[0] == 255 && close[1] > 60 && close[1] < 240, "the near square is tinted: {close:?}");
    assert!(near(pixel(&image, 25, 48), [255, 0, 0, 255], 2), "the far square is fogged: {:?}", pixel(&image, 25, 48));
    Ok(())
}

#[test]
fn a_shadow_catcher_is_dark_in_shadow_and_clear_where_lit() -> Result<()> {
    let mut scene = catcher_scene(0.8)?;
    let image = render(&scene, 96, 96, 2)?;
    let shadow = pixel(&image, 20, 48);
    assert!(shadow[3] > 150 && shadow[0] < 10, "the sphere's shadow is dark and opaque: {shadow:?}");
    assert_eq!(pixel(&image, 90, 48)[3], 0, "a lit part of the catcher is clear");
    assert_eq!(pixel(&image, 3, 3)[3], 0, "the catcher's far corner is clear");
    scene.shadows = false;
    assert_eq!(pixel(&render(&scene, 96, 96, 2)?, 20, 48)[3], 0, "without shadows the catcher is invisible");
    Ok(())
}

fn floor_scene(cast: bool, receive: bool) -> Result<Scene> {
    let mut ball = Material::default();
    ball.cast_shadow = cast;
    let mut floor = Material::default();
    floor.receive_shadow = receive;
    let mut scene = dark_scene(vec![
        Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.5])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            material: ball,
        },
        Object::Mesh { mesh: Arc::new(primitive("box", &[6.0, 0.1, 6.0])?), matrix: Mat4::IDENTITY, material: floor },
    ]);
    scene.camera.position = Vec3::new(0.0, 4.0, 0.01);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![sun()];
    scene.shadows = true;
    Ok(scene)
}

#[test]
fn cast_shadow_and_receive_shadow_switch_a_shadow_off() -> Result<()> {
    let floor_at = |scene: &Scene| render(scene, 96, 96, 2).map(|image| pixel(&image, 20, 48));
    let shadowed = floor_at(&floor_scene(true, true)?)?;
    let mut unshadowed = floor_scene(true, true)?;
    unshadowed.shadows = false;
    let lit = floor_at(&unshadowed)?;
    assert!(i32::from(lit[0]) - i32::from(shadowed[0]) > 60, "the shadow darkens the floor: {lit:?} vs {shadowed:?}");
    assert_eq!(floor_at(&floor_scene(false, true)?)?, lit, "a sphere that casts no shadow leaves the floor lit");
    assert_eq!(floor_at(&floor_scene(true, false)?)?, lit, "a floor that receives no shadow stays lit");
    Ok(())
}

fn bloom_scene(bloom: Option<Bloom>) -> Result<Scene> {
    let mut scene = dark_scene(vec![glowing("plane", &[0.6, 0.6], Mat4::IDENTITY, Vec3::splat(4.0))?]);
    scene.bloom = bloom;
    Ok(scene)
}

#[test]
fn bloom_spreads_bright_light_past_the_edge_of_a_surface() -> Result<()> {
    let plain = render(&bloom_scene(None)?, 96, 96, 1)?;
    let mut settings = Bloom::default();
    settings.threshold = 1.0;
    settings.intensity = 1.0;
    settings.radius = 0.08;
    let glowing = render(&bloom_scene(Some(settings))?, 96, 96, 1)?;
    assert_eq!(pixel(&plain, 37, 48)[3], 0, "without bloom the edge is sharp");
    let halo = pixel(&glowing, 37, 48);
    assert!(halo[3] > 40 && halo[0] > 100, "the glow lights the transparent pixels beside the square: {halo:?}");
    assert_eq!(pixel(&glowing, 2, 2)[3], 0, "the glow fades out before the corner");
    Ok(())
}

#[test]
fn fog_bloom_tone_and_a_shadow_catcher_paint_the_same_bytes_from_any_thread_count() -> Result<()> {
    let scene = look_scene()?;
    let one = render(&scene, 120, 90, 1)?;
    let four = render(&scene, 120, 90, 4)?;
    assert_eq!(one.rgba, four.rgba);
    Ok(())
}

struct NoAssets;

impl Assets for NoAssets {
    fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
        Err(nsh_motion_3d::Error::new(format!("no model {src}")))
    }

    fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
        Err(nsh_motion_3d::Error::new(format!("no texture {src}")))
    }
}

const CAMERA: &str = r#""camera":{"position":[0,0,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}"#;
const IDENTITY: &str = "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]";

#[test]
fn a_scene_description_carries_the_look_settings() -> Result<()> {
    let json = format!(
        r#"{{{CAMERA},"environment":"none","toneMapping":"linear","exposure":2,"fog":{{"type":"linear","near":1,"far":5,"color":[1,0,0]}},"bloom":{{"threshold":0.9,"intensity":0.5,"radius":0.03}},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"box","matrix":{IDENTITY},"castShadow":false,"receiveShadow":false,"material":{{"shadowCatcher":0.4,"emissive":[1,1,1],"emissiveIntensity":3}}}}]}}"#
    );
    let scene = parse_scene(&json, &mut NoAssets)?;
    assert_eq!(scene.tone_mapping, ToneMapping::Linear);
    assert_eq!(scene.exposure, 2.0);
    assert_eq!(scene.fog, Some(Fog::Linear { near: 1.0, far: 5.0, color: Vec3::new(1.0, 0.0, 0.0) }));
    let bloom = scene.bloom.expect("a bloom");
    assert_eq!((bloom.threshold, bloom.intensity, bloom.radius), (0.9, 0.5, 0.03));
    let Object::Mesh { material, .. } = &scene.objects[0] else { panic!("a mesh") };
    assert_eq!(material.shadow_catcher, Some(0.4));
    assert!(!material.cast_shadow && !material.receive_shadow);
    assert_eq!(material.emissive, Vec3::splat(3.0));
    let bad = format!(r#"{{{CAMERA},"toneMapping":"filmic","objects":[]}}"#);
    let message = parse_scene(&bad, &mut NoAssets).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.contains("toneMapping") && message.contains("filmic"), "{message}");
    Ok(())
}

#[test]
fn studio_environment_gives_chrome_a_high_contrast_softbox_reflection() -> Result<()> {
    let mut scene = Scene::default();
    scene.environment = Environment::Studio;
    scene.camera.position = Vec3::new(0.0, 0.2, 3.2);
    scene.camera.target = Vec3::ZERO;
    let mut chrome = Material::default();
    chrome.color = Vec4::new(0.85, 0.87, 0.90, 1.0);
    chrome.metalness = 1.0;
    chrome.roughness = 0.08;
    scene.objects.push(Object::Mesh {
        mesh: Arc::new(primitive("sphere", &[1.0])?),
        matrix: Mat4::IDENTITY,
        material: chrome,
    });
    let image = render(&scene, 128, 128, 2)?;
    let mut lumas: Vec<u8> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] >= 250)
        .map(|px| ((u16::from(px[0]) * 77 + u16::from(px[1]) * 150 + u16::from(px[2]) * 29) >> 8) as u8)
        .collect();
    lumas.sort_unstable();
    let p25 = lumas[lumas.len() / 4];
    let median = lumas[lumas.len() / 2];
    let max_luma = *lumas.last().expect("opaque sphere pixels");
    assert!(
        p25 < 75 && max_luma > 225 && max_luma.saturating_sub(median) > 115,
        "studio softboxes need deep negative fill and sharp bright strips: p25={p25} median={median} max={max_luma}"
    );
    Ok(())
}

#[test]
fn clearcoat_adds_a_crisp_specular_sheen_over_a_matte_material() -> Result<()> {
    let make = |clearcoat: f32| -> Result<Image> {
        let mut scene = Scene::default();
        scene.environment = Environment::Studio;
        scene.camera.position = Vec3::new(0.0, 0.2, 3.2);
        scene.camera.target = Vec3::ZERO;
        scene.lights.push(sun());
        let mut mat = Material::default();
        mat.color = Vec4::new(0.05, 0.06, 0.08, 1.0);
        mat.metalness = 0.0;
        mat.roughness = 0.85;
        mat.clearcoat = clearcoat;
        mat.clearcoat_roughness = 0.06;
        scene.objects.push(Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[1.0])?),
            matrix: Mat4::IDENTITY,
            material: mat,
        });
        render(&scene, 96, 96, 2)
    };
    let matte = make(0.0)?;
    let coated = make(1.0)?;
    let peak = |img: &Image| {
        img.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] >= 250)
            .map(|px| px[0].max(px[1]).max(px[2]))
            .max()
            .unwrap_or(0)
    };
    let matte_peak = peak(&matte);
    let coated_peak = peak(&coated);
    assert!(
        coated_peak > matte_peak + 45,
        "clearcoat should add a bright glossy reflection over matte obsidian: matte={matte_peak} coated={coated_peak}"
    );
    let json = format!(
        r#"{{{CAMERA},"environment":"studio","objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY},"material":{{"clearcoat":0.8,"clearcoatRoughness":0.12}}}}]}}"#
    );
    let parsed = parse_scene(&json, &mut NoAssets)?;
    let Object::Mesh { material, .. } = &parsed.objects[0] else { panic!("a mesh") };
    assert!((material.clearcoat - 0.8).abs() < 1e-6 && (material.clearcoat_roughness - 0.12).abs() < 1e-6);
    Ok(())
}

fn ssao_corner_scene(ssao: Option<Ssao>, ortho: bool) -> Result<Scene> {
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.shadows = false;
    scene.antialias = 1;
    scene.tone_mapping = ToneMapping::Linear;
    scene.background = Some(Vec4::new(0.05, 0.05, 0.08, 1.0));
    scene.camera.position = Vec3::new(0.0, 1.8, 3.8);
    scene.camera.target = Vec3::new(0.0, 0.3, 0.0);
    if ortho {
        scene.camera.ortho_height = Some(4.0);
    }
    let mut ambient = Light::default();
    ambient.kind = LightKind::Ambient;
    ambient.color = Vec3::ONE;
    ambient.intensity = 0.75;
    let mut dir = Light::default();
    dir.kind = LightKind::Directional;
    dir.color = Vec3::ONE;
    dir.intensity = 0.5;
    dir.position = Vec3::new(2.0, 5.0, 4.0);
    scene.lights = vec![ambient, dir];
    let mut mat = Material::default();
    mat.color = Vec4::new(0.85, 0.85, 0.85, 1.0);
    mat.roughness = 0.9;
    scene.objects = vec![
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[6.0, 0.1, 6.0])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, -0.05, 0.0)),
            material: mat.clone(),
        },
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[1.2, 1.2, 1.2])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 0.6, 0.0)),
            material: mat,
        },
    ];
    scene.ssao = ssao;
    Ok(scene)
}

fn ssao_cfg(radius: f32, intensity: f32, bias: f32) -> Ssao {
    let mut ssao = Ssao::default();
    ssao.radius = radius;
    ssao.intensity = intensity;
    ssao.bias = bias;
    ssao
}

#[test]
fn ssao_darkens_concave_corner_and_spares_flat_surface() -> Result<()> {
    let base = render(&ssao_corner_scene(None, false)?, 160, 160, 1)?;
    let zero = render(&ssao_corner_scene(Some(ssao_cfg(0.5, 0.0, 0.025)), false)?, 160, 160, 1)?;
    assert_eq!(base.rgba, zero.rgba, "intensity 0 matches baseline bit-identically");

    let with_ssao = render(&ssao_corner_scene(Some(ssao_cfg(0.6, 1.4, 0.025)), false)?, 160, 160, 1)?;
    let base_px = |x, y| pixel(&base, x, y)[0];
    let ssao_px = |x, y| pixel(&with_ssao, x, y)[0];

    let max_darken = (88..112).map(|y| i32::from(base_px(80, y)) - i32::from(ssao_px(80, y))).max().unwrap_or(0);
    assert!(max_darken >= 25, "crease in front of box should darken noticeably, got delta {max_darken}");

    let open_floor_base = base_px(25, 130);
    let open_floor_ssao = ssao_px(25, 130);
    assert!(
        (i32::from(open_floor_base) - i32::from(open_floor_ssao)).abs() <= 2,
        "open flat floor stays bright: base={open_floor_base} ssao={open_floor_ssao}"
    );

    let one = render(&ssao_corner_scene(Some(Ssao::default()), false)?, 128, 128, 1)?;
    let four = render(&ssao_corner_scene(Some(Ssao::default()), false)?, 128, 128, 4)?;
    assert_eq!(one.rgba, four.rgba, "perspective SSAO 1T == 4T");

    let ortho_base = render(&ssao_corner_scene(None, true)?, 128, 128, 1)?;
    let ortho_one = render(&ssao_corner_scene(Some(ssao_cfg(0.6, 1.4, 0.025)), true)?, 128, 128, 1)?;
    let ortho_four = render(&ssao_corner_scene(Some(ssao_cfg(0.6, 1.4, 0.025)), true)?, 128, 128, 4)?;
    assert_eq!(ortho_one.rgba, ortho_four.rgba, "orthographic SSAO 1T == 4T");
    let ortho_darken = (0..128)
        .map(|y| i32::from(pixel(&ortho_base, 64, y)[0]) - i32::from(pixel(&ortho_one, 64, y)[0]))
        .max()
        .unwrap_or(0);
    assert!(ortho_darken >= 20, "orthographic SSAO darkens crease, got delta {ortho_darken}");
    Ok(())
}

#[test]
fn ssao_rejects_invalid_radius_intensity_and_bias_naming_ssao() -> Result<()> {
    for (field, val) in [("radius", "0"), ("radius", "-0.5"), ("intensity", "-1"), ("bias", "-0.01")] {
        let json = format!(r#"{{{CAMERA},"ssao":{{{field:?}:{val}}},"objects":[]}}"#);
        let msg = parse_scene(&json, &mut NoAssets).expect_err("invalid ssao json").to_string();
        assert!(msg.contains("Scene3D") && msg.contains("ssao"), "expected Scene3D + ssao in {msg}");
    }

    for invalid in [
        ssao_cfg(0.0, 1.0, 0.025),
        ssao_cfg(-0.2, 1.0, 0.025),
        ssao_cfg(f32::NAN, 1.0, 0.025),
        ssao_cfg(0.5, -0.1, 0.025),
        ssao_cfg(0.5, f32::INFINITY, 0.025),
        ssao_cfg(0.5, 1.0, -0.01),
        ssao_cfg(0.5, 1.0, f32::NAN),
    ] {
        let mut scene = ssao_corner_scene(Some(invalid), false)?;
        scene.objects.clear();
        let msg = render(&scene, 32, 32, 1).expect_err("invalid ssao render").to_string();
        assert!(msg.contains("Scene3D") && msg.contains("ssao"), "expected Scene3D + ssao in {msg}");
    }

    let ok_bool = parse_scene(&format!(r#"{{{CAMERA},"ssao":true,"objects":[]}}"#), &mut NoAssets)?;
    assert_eq!(ok_bool.ssao, Some(Ssao::default()));
    let off_bool = parse_scene(&format!(r#"{{{CAMERA},"ssao":false,"objects":[]}}"#), &mut NoAssets)?;
    assert_eq!(off_bool.ssao, None);
    Ok(())
}
