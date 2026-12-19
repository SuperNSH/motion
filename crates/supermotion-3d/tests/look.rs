use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{
    Assets, Bloom, Dof, Environment, Fog, Image, Light, LightKind, Material, ModelPart, Object, PostFx, Result, Scene,
    Ssao, Texture, ToneMapping, linear_to_srgb, parse_scene, primitive, render, srgb_color, srgb_to_linear,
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

fn height_fog_wall_scene(fog: Option<Fog>, eye_y: f32, wall_y: f32) -> Result<Scene> {
    let mut scene = dark_scene(vec![glowing(
        "box",
        &[2.2, 9.0, 0.5],
        Mat4::from_translation(Vec3::new(0.0, wall_y, 0.0)),
        Vec3::new(0.0, 0.0, 1.0),
    )?]);
    scene.camera.position = Vec3::new(0.0, eye_y, 10.0);
    scene.camera.target = Vec3::new(0.0, eye_y, 0.0);
    scene.tone_mapping = ToneMapping::Linear;
    scene.fog = fog;
    Ok(scene)
}

#[test]
fn height_fog_fogs_bottom_of_tall_wall_and_spares_top() -> Result<()> {
    let fog = Fog::Height { density: 1.2, base_y: 0.0, falloff: 1.5, color: srgb_color(1.0, 0.0, 0.0) };
    let scene = height_fog_wall_scene(Some(fog), 2.2, 3.5)?;
    let image = render(&scene, 96, 96, 1)?;
    let bottom = pixel(&image, 48, 76);
    let top = pixel(&image, 48, 12);
    assert!(bottom[0] > 220 && bottom[2] < 80, "bottom near baseY=0 is strongly fogged: {bottom:?}");
    assert!(top[2] > 210 && top[0] < 90, "top high above baseY=0 stays clear: {top:?}");
    assert!(
        bottom[0] > top[0] + 120 && top[2] > bottom[2] + 120,
        "strong vertical fog gradient: {bottom:?} vs {top:?}"
    );
    Ok(())
}

#[test]
fn height_fog_spares_high_camera_and_surface_and_zero_density_is_bit_identical() -> Result<()> {
    let fog = Fog::Height { density: 0.8, base_y: 0.0, falloff: 1.2, color: srgb_color(1.0, 0.0, 0.0) };
    let high_scene = height_fog_wall_scene(Some(fog), 20.0, 20.0)?;
    let high_image = render(&high_scene, 96, 96, 1)?;
    let center = pixel(&high_image, 48, 48);
    assert!(center[2] == 255 && center[0] == 0, "camera and surface far above baseY stay clear: {center:?}");

    let baseline = height_fog_wall_scene(None, 3.0, 3.5)?;
    let zero_fog = Fog::Height { density: 0.0, base_y: 0.0, falloff: 1.2, color: srgb_color(1.0, 0.0, 0.0) };
    let zero_scene = height_fog_wall_scene(Some(zero_fog), 3.0, 3.5)?;
    assert_eq!(render(&zero_scene, 96, 96, 1)?.rgba, render(&baseline, 96, 96, 1)?.rgba);
    Ok(())
}

#[test]
fn height_fog_matches_analytic_exponential_on_horizontal_ray_at_base_y() -> Result<()> {
    let density = 0.25f32;
    let d = 5.0f32;
    let fog = Fog::Height { density, base_y: 0.0, falloff: 1.5, color: srgb_color(1.0, 0.0, 0.0) };
    let expected = 1.0 - (-density * d).exp();
    let got = fog.amount_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO);
    assert!((got - expected).abs() < 1e-6, "got {got}, expected {expected}");

    let mut scene = dark_scene(vec![glowing("plane", &[4.0, 4.0], Mat4::IDENTITY, Vec3::ZERO)?]);
    scene.camera.position = Vec3::new(0.0, 0.0, d);
    scene.camera.target = Vec3::ZERO;
    scene.tone_mapping = ToneMapping::Linear;
    scene.fog = Some(fog);
    let image = render(&scene, 64, 64, 1)?;
    let p = pixel(&image, 32, 32);
    let expected_u8 = (expected.powf(1.0 / 2.2) * 255.0).round() as i32;
    let actual_r = i32::from(p[0]);
    assert!((actual_r - expected_u8).abs() <= 4, "horizontal pixel red {actual_r} vs expected {expected_u8}: {p:?}");

    let clamped = fog.amount_at(Vec3::new(0.0, -500.0, 10.0), Vec3::new(0.0, -500.0, 0.0));
    assert!(clamped.is_finite() && (0.0..=1.0).contains(&clamped));
    let high_clamped = fog.amount_at(Vec3::new(0.0, 500.0, 10.0), Vec3::new(0.0, 500.0, 0.0));
    assert!(high_clamped.is_finite() && high_clamped < 1e-10);
    Ok(())
}

#[test]
fn height_fog_rejects_invalid_parameters() -> Result<()> {
    for fog in [
        Fog::Height { density: -0.1, base_y: 0.0, falloff: 1.0, color: Vec3::ONE },
        Fog::Height { density: 0.2, base_y: 0.0, falloff: 0.0, color: Vec3::ONE },
        Fog::Height { density: 0.2, base_y: 0.0, falloff: -1.0, color: Vec3::ONE },
        Fog::Height { density: f32::NAN, base_y: 0.0, falloff: 1.0, color: Vec3::ONE },
        Fog::Height { density: 0.2, base_y: f32::INFINITY, falloff: 1.0, color: Vec3::ONE },
        Fog::Height { density: 0.2, base_y: 0.0, falloff: f32::NAN, color: Vec3::ONE },
    ] {
        let scene = height_fog_wall_scene(Some(fog), 3.0, 3.5)?;
        let err = render(&scene, 16, 16, 1).expect_err("invalid height fog must fail");
        assert!(err.message().contains("Scene3D") && err.message().contains("fog"), "{}", err.message());
    }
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
        Err(supermotion_3d::Error::new(format!("no model {src}")))
    }

    fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
        Err(supermotion_3d::Error::new(format!("no texture {src}")))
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

fn make_dof(focus_distance: f32, aperture: f32, max_blur: f32) -> Dof {
    let mut d = Dof::default();
    d.focus_distance = focus_distance;
    d.aperture = aperture;
    d.max_blur = max_blur;
    d
}

fn unlit_color(color: Vec4) -> Material {
    let mut m = Material::default();
    m.color = color;
    m.unlit = true;
    m
}

fn dof_test_scene(ortho_height: Option<f32>, dof: Option<Dof>) -> Result<Scene> {
    let mut scene = dark_scene(vec![
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[0.9, 0.9, 0.2])?),
            matrix: Mat4::from_translation(Vec3::new(-0.8, 0.0, 3.0)),
            material: unlit_color(Vec4::new(1.0, 0.25, 0.2, 1.0)),
        },
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[3.6, 3.6, 0.2])?),
            matrix: Mat4::from_translation(Vec3::new(3.2, 0.0, -6.0)),
            material: unlit_color(Vec4::new(0.2, 0.7, 1.0, 1.0)),
        },
    ]);
    scene.camera.position = Vec3::new(0.0, 0.0, 6.0);
    scene.camera.target = Vec3::ZERO;
    scene.camera.near = 0.5;
    scene.camera.far = 30.0;
    scene.camera.ortho_height = ortho_height;
    scene.background = Some(Vec4::new(0.04, 0.05, 0.08, 1.0));
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.dof = dof;
    Ok(scene)
}

fn edge_energy(image: &Image, x0: u32, x1: u32, y0: u32, y1: u32) -> f64 {
    let luma = |x: u32, y: u32| {
        let p = pixel(image, x, y);
        0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2])
    };
    let mut sum = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = luma(x + 1, y) - luma(x, y);
            let dy = luma(x, y + 1) - luma(x, y);
            sum += dx * dx + dy * dy;
        }
    }
    sum / f64::from((x1 - x0) * (y1 - y0))
}

#[test]
fn dof_keeps_focal_plane_crisp_and_blurs_out_of_focus_plane_and_racks_focus() -> Result<()> {
    let near_dof = make_dof(2.9, 0.9, 0.05);
    let far_dof = make_dof(11.9, 0.9, 0.05);
    let near_img = render(&dof_test_scene(None, Some(near_dof))?, 240, 180, 1)?;
    let far_img = render(&dof_test_scene(None, Some(far_dof))?, 240, 180, 1)?;

    let near_crisp = edge_energy(&near_img, 15, 115, 45, 135);
    let far_blurred = edge_energy(&near_img, 125, 225, 45, 135);
    assert!(
        near_crisp > far_blurred * 2.0,
        "focus on near keeps near crisp ({near_crisp:.1}) while far blurs ({far_blurred:.1})"
    );

    let near_blurred = edge_energy(&far_img, 15, 115, 45, 135);
    let far_crisp = edge_energy(&far_img, 125, 225, 45, 135);
    assert!(
        far_crisp > near_blurred * 2.0,
        "racking focus to far keeps far crisp ({far_crisp:.1}) while near blurs ({near_blurred:.1})"
    );
    Ok(())
}

#[test]
fn dof_sharp_foreground_silhouette_does_not_bleed_into_blurred_background() -> Result<()> {
    let mut scene = dark_scene(vec![
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[0.8, 0.8, 0.2])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, 3.0)),
            material: unlit_color(Vec4::new(1.0, 0.0, 0.0, 1.0)),
        },
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[18.0, 14.0])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, -6.0)),
            material: unlit_color(Vec4::new(0.0, 0.35, 1.0, 1.0)),
        },
    ]);
    scene.camera.position = Vec3::new(0.0, 0.0, 6.0);
    scene.camera.target = Vec3::ZERO;
    scene.camera.near = 0.5;
    scene.camera.far = 30.0;
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.dof = Some(make_dof(2.9, 1.2, 0.08));

    let img = render(&scene, 200, 150, 1)?;
    let center_fg = pixel(&img, 100, 75);
    assert!(center_fg[0] > 240 && center_fg[2] < 10, "in-focus foreground stays pure red: {center_fg:?}");

    let fg_right_edge = (100..200).find(|&x| pixel(&img, x, 75)[2] > 100).expect("far blue wall visible");
    let outside = pixel(&img, fg_right_edge + 3, 75);
    assert!(
        outside[0] < 15 && outside[2] > 150,
        "sharp foreground at x<{} does not bleed red into blurred background at x={}: {outside:?}",
        fg_right_edge,
        fg_right_edge + 3
    );
    Ok(())
}

#[test]
fn dof_none_and_zero_aperture_or_max_blur_match_baseline_bit_identically() -> Result<()> {
    let base = render(&dof_test_scene(None, None)?, 160, 120, 1)?;
    let zero_aperture = render(&dof_test_scene(None, Some(make_dof(2.9, 0.0, 0.05)))?, 160, 120, 1)?;
    let zero_blur = render(&dof_test_scene(None, Some(make_dof(2.9, 0.9, 0.0)))?, 160, 120, 1)?;
    assert_eq!(base.rgba, zero_aperture.rgba, "aperture 0 matches baseline bit-identically");
    assert_eq!(base.rgba, zero_blur.rgba, "max_blur 0 matches baseline bit-identically");
    Ok(())
}

#[test]
fn dof_supports_orthographic_camera_and_is_deterministic_across_threads() -> Result<()> {
    let mut ortho_near = dof_test_scene(Some(4.0), Some(make_dof(2.9, 0.9, 0.05)))?;
    ortho_near.objects = vec![
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[1.0, 1.0, 0.2])?),
            matrix: Mat4::from_translation(Vec3::new(-1.2, 0.0, 3.0)),
            material: unlit_color(Vec4::new(1.0, 0.25, 0.2, 1.0)),
        },
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[1.0, 1.0, 0.2])?),
            matrix: Mat4::from_translation(Vec3::new(1.2, 0.0, -6.0)),
            material: unlit_color(Vec4::new(0.2, 0.7, 1.0, 1.0)),
        },
    ];
    let img_1 = render(&ortho_near, 240, 180, 1)?;
    let img_4 = render(&ortho_near, 240, 180, 4)?;
    assert_eq!(img_1.rgba, img_4.rgba, "CPU DoF 1T == 4T");

    let near_e = edge_energy(&img_1, 15, 115, 45, 135);
    let far_e = edge_energy(&img_1, 125, 225, 45, 135);
    assert!(near_e > far_e * 2.0, "ortho focus on near keeps near crisp ({near_e:.1}) vs far ({far_e:.1})");

    let mut ortho_far = ortho_near;
    ortho_far.dof = Some(make_dof(11.9, 0.9, 0.05));
    let img_far = render(&ortho_far, 240, 180, 2)?;
    let near_blur_e = edge_energy(&img_far, 15, 115, 45, 135);
    let far_crisp_e = edge_energy(&img_far, 125, 225, 45, 135);
    assert!(
        far_crisp_e > near_blur_e * 2.0,
        "ortho rack focus to far keeps far crisp ({far_crisp_e:.1}) vs near ({near_blur_e:.1})"
    );
    Ok(())
}

#[test]
fn dof_rejects_invalid_values_and_parses_json() -> Result<()> {
    let json = format!(r#"{{{CAMERA},"dof":{{"focusDistance":4.2,"aperture":0.12,"maxBlur":0.04}},"objects":[]}}"#);
    let scene = parse_scene(&json, &mut NoAssets)?;
    let dof = scene.dof.expect("parsed dof");
    assert!((dof.focus_distance - 4.2).abs() < 1e-6);
    assert!((dof.aperture - 0.12).abs() < 1e-6);
    assert!((dof.max_blur - 0.04).abs() < 1e-6);

    for bad_json in [
        r#""dof":{"focusDistance":0}"#,
        r#""dof":{"focusDistance":-2}"#,
        r#""dof":{"aperture":-0.01}"#,
        r#""dof":{"maxBlur":0.11}"#,
        r#""dof":{"maxBlur":-0.01}"#,
        r#""dof":{"focusDistance":"nan"}"#,
    ] {
        let bad = format!(r#"{{{CAMERA},{bad_json},"objects":[]}}"#);
        let msg = parse_scene(&bad, &mut NoAssets).expect_err("invalid dof JSON must fail").to_string();
        assert!(msg.contains("Scene3D") && msg.contains("dof"), "{msg}");
    }

    for bad in [
        make_dof(0.0, 0.05, 0.02),
        make_dof(f32::NAN, 0.05, 0.02),
        make_dof(5.0, -0.1, 0.02),
        make_dof(5.0, 0.05, 0.15),
        make_dof(5.0, 0.05, f32::INFINITY),
    ] {
        let scene = dof_test_scene(None, Some(bad))?;
        let msg = render(&scene, 32, 32, 1).expect_err("invalid Dof struct must fail").to_string();
        assert!(msg.contains("Scene3D") && msg.contains("dof"), "{msg}");
    }
    Ok(())
}

fn make_post(
    vignette: f32,
    chromatic_aberration: f32,
    saturation: f32,
    contrast: f32,
    grain: f32,
    grain_seed: u32,
) -> PostFx {
    let mut p = PostFx::default();
    p.vignette = vignette;
    p.chromatic_aberration = chromatic_aberration;
    p.saturation = saturation;
    p.contrast = contrast;
    p.grain = grain;
    p.grain_seed = grain_seed;
    p
}

fn post_flat_scene(color: Vec4, post: Option<PostFx>) -> Result<Scene> {
    let mut scene = dark_scene(vec![Object::Mesh {
        mesh: Arc::new(primitive("plane", &[12.0, 12.0])?),
        matrix: Mat4::IDENTITY,
        material: unlit_color(color),
    }]);
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.post = post;
    Ok(scene)
}

#[test]
fn post_vignette_darkens_corners_while_keeping_center_bright() -> Result<()> {
    let base = render(&post_flat_scene(Vec4::new(0.8, 0.8, 0.8, 1.0), None)?, 128, 128, 1)?;
    let vig = render(
        &post_flat_scene(Vec4::new(0.8, 0.8, 0.8, 1.0), Some(make_post(0.8, 0.0, 1.0, 1.0, 0.0, 0)))?,
        128,
        128,
        1,
    )?;
    assert_eq!(pixel(&vig, 64, 64), pixel(&base, 64, 64), "center pixel stays unchanged");
    let center = pixel(&vig, 64, 64)[0];
    let corner = pixel(&vig, 2, 2)[0];
    assert!(i32::from(center) > i32::from(corner) + 120, "corner ({corner}) darkens strongly vs center ({center})");
    Ok(())
}

#[test]
fn post_saturation_zero_yields_monochrome() -> Result<()> {
    let img = render(
        &post_flat_scene(Vec4::new(0.9, 0.25, 0.1, 1.0), Some(make_post(0.0, 0.0, 0.0, 1.0, 0.0, 0)))?,
        64,
        64,
        1,
    )?;
    let p = pixel(&img, 32, 32);
    assert!(p[0] == p[1] && p[1] == p[2], "saturation=0 makes R==G==B: {p:?}");
    assert!(p[0] > 40 && p[0] < 240, "luma preserved in mid range: {p:?}");
    Ok(())
}

#[test]
fn post_contrast_expands_midtone_spread() -> Result<()> {
    let mut scene = dark_scene(vec![
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[2.5, 4.0])?),
            matrix: Mat4::from_translation(Vec3::new(-1.8, 0.0, 0.0)),
            material: unlit_color(Vec4::new(0.35, 0.35, 0.35, 1.0)),
        },
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[2.5, 4.0])?),
            matrix: Mat4::from_translation(Vec3::new(1.8, 0.0, 0.0)),
            material: unlit_color(Vec4::new(0.15, 0.15, 0.15, 1.0)),
        },
    ]);
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    let base = render(&scene, 128, 64, 1)?;
    scene.post = Some(make_post(0.0, 0.0, 1.0, 2.0, 0.0, 0));
    let high_c = render(&scene, 128, 64, 1)?;
    let base_spread = i32::from(pixel(&base, 32, 32)[0]) - i32::from(pixel(&base, 96, 32)[0]);
    let high_spread = i32::from(pixel(&high_c, 32, 32)[0]) - i32::from(pixel(&high_c, 96, 32)[0]);
    assert!(high_spread > base_spread + 30, "contrast=2 expands spread: base={base_spread}, high={high_spread}");
    Ok(())
}

#[test]
fn post_chromatic_aberration_shifts_rb_radially_on_white_bar() -> Result<()> {
    let mut scene = dark_scene(vec![Object::Mesh {
        mesh: Arc::new(primitive("plane", &[0.5, 4.0])?),
        matrix: Mat4::from_translation(Vec3::new(-1.4, 0.0, 0.0)),
        material: unlit_color(Vec4::ONE),
    }]);
    scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.post = Some(make_post(0.0, 0.04, 1.0, 1.0, 0.0, 0));
    let img = render(&scene, 160, 120, 1)?;
    let mut red_fringe = false;
    let mut blue_fringe = false;
    for x in 0..80 {
        let p = pixel(&img, x, 60);
        if i32::from(p[0]) - i32::from(p[2]) > 80 {
            red_fringe = true;
        }
        if i32::from(p[2]) - i32::from(p[0]) > 80 {
            blue_fringe = true;
        }
    }
    assert!(red_fringe && blue_fringe, "CA produces both red and blue radial fringes on off-center white bar");
    Ok(())
}

#[test]
fn post_grain_is_deterministic_across_threads_and_varies_with_seed() -> Result<()> {
    let scene_a = post_flat_scene(Vec4::new(0.3, 0.3, 0.3, 1.0), Some(make_post(0.0, 0.0, 1.0, 1.0, 0.15, 7)))?;
    let scene_b = post_flat_scene(Vec4::new(0.3, 0.3, 0.3, 1.0), Some(make_post(0.0, 0.0, 1.0, 1.0, 0.15, 8)))?;
    let a1 = render(&scene_a, 96, 96, 1)?;
    let a4 = render(&scene_a, 96, 96, 4)?;
    let b1 = render(&scene_b, 96, 96, 1)?;
    assert_eq!(a1.rgba, a4.rgba, "CPU grain 1T == 4T");
    assert_ne!(a1.rgba, b1.rgba, "different grainSeed produces different noise");
    assert!(a1.rgba.as_chunks::<4>().0.windows(2).any(|w| w[0] != w[1]), "grain varies across pixels");
    Ok(())
}

#[test]
fn post_none_and_defaults_match_baseline_bit_identically() -> Result<()> {
    let base = render(&post_flat_scene(Vec4::new(0.4, 0.6, 0.8, 1.0), None)?, 96, 96, 1)?;
    let defaults = render(&post_flat_scene(Vec4::new(0.4, 0.6, 0.8, 1.0), Some(PostFx::default()))?, 96, 96, 1)?;
    let seeded_zero = render(
        &post_flat_scene(Vec4::new(0.4, 0.6, 0.8, 1.0), Some(make_post(0.0, 0.0, 1.0, 1.0, 0.0, 99)))?,
        96,
        96,
        1,
    )?;
    assert_eq!(base.rgba, defaults.rgba, "PostFx::default() matches None bit-identically");
    assert_eq!(base.rgba, seeded_zero.rgba, "inactive PostFx with non-zero seed matches None bit-identically");
    Ok(())
}

#[test]
fn post_rejects_invalid_values_and_parses_json() -> Result<()> {
    let json = format!(
        r#"{{{CAMERA},"post":{{"vignette":0.4,"chromaticAberration":0.015,"saturation":1.2,"contrast":1.3,"grain":0.08,"grainSeed":42}},"objects":[]}}"#
    );
    let scene = parse_scene(&json, &mut NoAssets)?;
    let post = scene.post.expect("parsed post");
    assert!((post.vignette - 0.4).abs() < 1e-6);
    assert!((post.chromatic_aberration - 0.015).abs() < 1e-6);
    assert!((post.saturation - 1.2).abs() < 1e-6);
    assert!((post.contrast - 1.3).abs() < 1e-6);
    assert!((post.grain - 0.08).abs() < 1e-6);
    assert_eq!(post.grain_seed, 42);

    for bad_json in [
        r#""post":{"vignette":-0.1}"#,
        r#""post":{"vignette":1.2}"#,
        r#""post":{"chromaticAberration":-0.01}"#,
        r#""post":{"chromaticAberration":0.06}"#,
        r#""post":{"saturation":-0.1}"#,
        r#""post":{"saturation":3.5}"#,
        r#""post":{"contrast":-0.1}"#,
        r#""post":{"contrast":3.5}"#,
        r#""post":{"grain":-0.01}"#,
        r#""post":{"grain":0.6}"#,
        r#""post":{"grainSeed":-1}"#,
        r#""post":{"grainSeed":1.5}"#,
    ] {
        let bad = format!(r#"{{{CAMERA},{bad_json},"objects":[]}}"#);
        let msg = parse_scene(&bad, &mut NoAssets).expect_err("invalid post JSON must fail").to_string();
        assert!(msg.contains("Scene3D") && msg.contains("post"), "{msg}");
    }

    for bad in [
        make_post(-0.1, 0.0, 1.0, 1.0, 0.0, 0),
        make_post(1.1, 0.0, 1.0, 1.0, 0.0, 0),
        make_post(f32::NAN, 0.0, 1.0, 1.0, 0.0, 0),
        make_post(0.0, 0.06, 1.0, 1.0, 0.0, 0),
        make_post(0.0, 0.0, 3.5, 1.0, 0.0, 0),
        make_post(0.0, 0.0, 1.0, -0.2, 0.0, 0),
        make_post(0.0, 0.0, 1.0, 1.0, 0.6, 0),
        make_post(0.0, 0.0, 1.0, 1.0, f32::INFINITY, 0),
    ] {
        let scene = post_flat_scene(Vec4::ONE, Some(bad))?;
        let msg = render(&scene, 32, 32, 1).expect_err("invalid PostFx struct must fail").to_string();
        assert!(msg.contains("Scene3D") && msg.contains("post"), "{msg}");
    }
    Ok(())
}

#[test]
fn lut_transforms_pixels_blends_halfway_and_zero_matches_baseline() -> Result<()> {
    let swap_cube = "\
LUT_3D_SIZE 2
0 0 0
0 0 1
1 0 0
1 0 1
0 1 0
0 1 1
1 1 0
1 1 1
";
    let lut = Arc::new(supermotion_3d::Lut3D::parse(swap_cube)?);
    let color = Vec4::new(0.2, 0.5, 0.8, 1.0);
    let base = render(&post_flat_scene(color, None)?, 32, 32, 1)?;
    let mut zero = PostFx::default();
    zero.lut = Some(lut.clone());
    zero.lut_intensity = 0.0;
    let zero_img = render(&post_flat_scene(color, Some(zero))?, 32, 32, 1)?;
    assert_eq!(base.rgba, zero_img.rgba, "lutIntensity 0 matches baseline bit-identically");

    let mut full = PostFx::default();
    full.lut = Some(lut.clone());
    full.lut_intensity = 1.0;
    let full_img = render(&post_flat_scene(color, Some(full))?, 32, 32, 1)?;
    let (br, bg, bb) = (base.rgba[0], base.rgba[1], base.rgba[2]);
    let (fr, fg, fb) = (full_img.rgba[0], full_img.rgba[1], full_img.rgba[2]);
    assert!(
        fr.abs_diff(bg) <= 1 && fg.abs_diff(bb) <= 1 && fb.abs_diff(br) <= 1,
        "swap LUT maps ({br},{bg},{bb}) -> ({bg},{bb},{br}), got ({fr},{fg},{fb})"
    );

    let mut half = PostFx::default();
    half.lut = Some(lut);
    half.lut_intensity = 0.5;
    let half_img = render(&post_flat_scene(color, Some(half))?, 32, 32, 1)?;
    let expect = |a: u8, b: u8| ((f32::from(a) + f32::from(b)) * 0.5).round() as u8;
    assert!(
        half_img.rgba[0].abs_diff(expect(br, fr)) <= 1
            && half_img.rgba[1].abs_diff(expect(bg, fg)) <= 1
            && half_img.rgba[2].abs_diff(expect(bb, fb)) <= 1,
        "lutIntensity 0.5 blends halfway: base=({br},{bg},{bb}) full=({fr},{fg},{fb}) half={:?}",
        &half_img.rgba[..4]
    );
    Ok(())
}

#[test]
fn invalid_shadow_radius_fails_naming_light() -> Result<()> {
    let mut scene = Scene::default();
    let mut light = Light::default();
    light.shadow_radius = -0.2;
    scene.lights = vec![light];
    let msg = render(&scene, 32, 32, 1).expect_err("negative shadowRadius").to_string();
    assert!(msg.contains("Light") && msg.contains("shadowRadius"), "{msg}");
    let mut light = Light::default();
    light.shadow_radius = f32::NAN;
    scene.lights = vec![light];
    let msg = render(&scene, 32, 32, 1).expect_err("NaN shadowRadius").to_string();
    assert!(msg.contains("Light") && msg.contains("shadowRadius"), "{msg}");
    let bad_json = format!(r#"{{{CAMERA},"lights":[{{"type":"directional","shadowRadius":-0.5}}],"objects":[]}}"#);
    let msg = parse_scene(&bad_json, &mut NoAssets).expect_err("negative JSON shadowRadius").to_string();
    assert!(msg.contains("Light") && msg.contains("shadowRadius"), "{msg}");
    Ok(())
}

#[test]
fn sheen_adds_magenta_grazing_rim_and_zero_matches_baseline() -> Result<()> {
    let make_scene = |sheen: f32, sheen_color: Vec3, sheen_roughness: f32| -> Result<Scene> {
        let mut mat = Material::default();
        mat.color = srgb_color(0.18, 0.20, 0.26).extend(1.0);
        mat.roughness = 0.75;
        mat.sheen = sheen;
        mat.sheen_color = sheen_color;
        mat.sheen_roughness = sheen_roughness;
        let mut key = Light::default();
        key.kind = LightKind::Directional;
        key.position = Vec3::new(0.0, 0.2, 4.0);
        key.intensity = 2.0;
        let mut amb = Light::default();
        amb.kind = LightKind::Ambient;
        amb.intensity = 0.35;
        let mut scene = dark_scene(vec![Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[1.0])?),
            matrix: Mat4::IDENTITY,
            material: mat,
        }]);
        scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
        scene.camera.target = Vec3::ZERO;
        scene.lights = vec![key, amb];
        scene.environment = Environment::Studio;
        scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
        Ok(scene)
    };

    let base_scene = make_scene(0.0, Vec3::ONE, 0.5)?;
    let base_img = render(&base_scene, 160, 160, 1)?;
    let explicit_zero = make_scene(0.0, srgb_color(1.0, 0.4, 0.8), 0.4)?;
    let zero_img = render(&explicit_zero, 160, 160, 1)?;
    assert_eq!(base_img.rgba, zero_img.rgba, "sheen 0 matches baseline bit-identically");

    let velvet_scene = make_scene(1.0, srgb_color(1.0, 0.4, 0.8), 0.4)?;
    let velvet_img = render(&velvet_scene, 160, 160, 1)?;
    let velvet_4t = render(&velvet_scene, 160, 160, 4)?;
    assert_eq!(velvet_img.rgba, velvet_4t.rgba, "CPU sheen 1T == 4T");

    let luma = |p: [u8; 4]| 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]);
    let rim_base = pixel(&base_img, 125, 80);
    let rim_velvet = pixel(&velvet_img, 125, 80);
    assert!(
        luma(rim_velvet) > luma(rim_base) + 20.0,
        "velvet rim must be brighter: base={rim_base:?}, velvet={rim_velvet:?}"
    );
    assert!(
        rim_velvet[0] > rim_velvet[1] + 20 && rim_velvet[2] > rim_velvet[1] + 10,
        "velvet rim must be magenta-tinted: {rim_velvet:?}"
    );
    Ok(())
}

#[test]
fn toon_steps_quantizes_bands_and_works_with_clearcoat_shadows_and_emissive() -> Result<()> {
    let make_toon = |toon_steps: u32, roughness: f32| -> Result<Scene> {
        let mut mat = Material::default();
        mat.color = srgb_color(0.85, 0.85, 0.83).extend(1.0);
        mat.roughness = roughness;
        mat.toon_steps = toon_steps;
        let mut key = Light::default();
        key.kind = LightKind::Directional;
        key.position = Vec3::new(1.8, 1.0, 3.0);
        key.intensity = 2.2;
        let mut scene = dark_scene(vec![Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[1.0])?),
            matrix: Mat4::IDENTITY,
            material: mat,
        }]);
        scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
        scene.camera.target = Vec3::ZERO;
        scene.lights = vec![key];
        scene.tone_mapping = ToneMapping::Linear;
        scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
        Ok(scene)
    };

    let smooth = render(&make_toon(0, 0.85)?, 160, 160, 1)?;
    let cel = render(&make_toon(3, 0.85)?, 160, 160, 1)?;
    let cel_4t = render(&make_toon(3, 0.85)?, 160, 160, 4)?;
    assert_eq!(cel.rgba, cel_4t.rgba, "CPU toon 1T == 4T");

    let unique_in_row = |img: &Image| -> std::collections::BTreeSet<[u8; 3]> {
        (38..122)
            .map(|x| {
                let p = pixel(img, x, 80);
                [p[0], p[1], p[2]]
            })
            .collect()
    };
    let smooth_levels = unique_in_row(&smooth);
    let cel_levels = unique_in_row(&cel);
    assert!(smooth_levels.len() > 25, "PBR gradient has many levels: {}", smooth_levels.len());
    assert!(
        (2..=4).contains(&cel_levels.len()),
        "toonSteps 3 produces 2..=4 flat quantized bands, got {}: {cel_levels:?}",
        cel_levels.len()
    );

    let mut glossy = Material::default();
    glossy.color = srgb_color(0.2, 0.5, 0.9).extend(1.0);
    glossy.roughness = 0.2;
    glossy.clearcoat = 0.8;
    glossy.clearcoat_roughness = 0.08;
    glossy.emissive = Vec3::new(0.05, 0.02, 0.0);
    glossy.toon_steps = 3;
    glossy.double_sided = true;
    glossy.clip_plane = Some(Vec4::new(0.0, 1.0, 0.0, 0.3));
    let mut floor_mat = Material::default();
    floor_mat.color = srgb_color(0.7, 0.7, 0.7).extend(1.0);
    floor_mat.roughness = 0.9;
    floor_mat.toon_steps = 3;
    let mut combo = make_toon(3, 0.85)?;
    combo.shadows = true;
    combo.camera.position = Vec3::new(0.0, 1.2, 4.2);
    combo.objects = vec![
        Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.7])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 0.6, 0.0)),
            material: glossy,
        },
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[6.0, 6.0])?),
            matrix: Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            material: floor_mat,
        },
    ];
    let combo_1 = render(&combo, 128, 128, 1)?;
    let combo_4 = render(&combo, 128, 128, 4)?;
    assert_eq!(combo_1.rgba, combo_4.rgba, "combo toon+clearcoat+shadows+clip+emissive 1T == 4T");
    Ok(())
}

#[test]
fn sheen_and_toon_reject_invalid_values_and_parse_json() -> Result<()> {
    let json = format!(
        r#"{{{CAMERA},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY},"material":{{"sheen":0.85,"sheenColor":[1,0.4,0.8],"sheenRoughness":0.4,"toonSteps":4}}}}]}}"#
    );
    let scene = parse_scene(&json, &mut NoAssets)?;
    let Object::Mesh { material, .. } = &scene.objects[0] else { panic!("mesh") };
    assert!((material.sheen - 0.85).abs() < 1e-6);
    assert!((material.sheen_roughness - 0.4).abs() < 1e-6);
    assert_eq!(material.toon_steps, 4);
    assert!((material.sheen_color - srgb_color(1.0, 0.4, 0.8)).length() < 1e-4);

    for (mat_json, expected_key) in [
        (r#""sheen":2"#, "sheen"),
        (r#""sheen":-0.1"#, "sheen"),
        (r#""sheenRoughness":-0.1"#, "sheenRoughness"),
        (r#""sheenRoughness":1.5"#, "sheenRoughness"),
        (r#""toonSteps":1"#, "toonSteps"),
        (r#""toonSteps":99"#, "toonSteps"),
        (r#""toonSteps":2.5"#, "toonSteps"),
    ] {
        let bad = format!(
            r#"{{{CAMERA},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY},"material":{{{mat_json}}}}}]}}"#
        );
        let msg = parse_scene(&bad, &mut NoAssets).expect_err("invalid material JSON").to_string();
        assert!(msg.contains(expected_key), "expected {expected_key} in {msg}");
    }

    let check_bad = |mutate: fn(&mut Material), needle: &str| {
        let mut mat = Material::default();
        mutate(&mut mat);
        let mut s = dark_scene(vec![Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.5]).expect("sphere")),
            matrix: Mat4::IDENTITY,
            material: mat,
        }]);
        s.camera.position = Vec3::new(0.0, 0.0, 3.0);
        let msg = render(&s, 32, 32, 1).expect_err("invalid Material struct must fail").to_string();
        assert!(msg.contains(needle), "expected {needle} in {msg}");
    };
    check_bad(|m| m.sheen = 2.0, "sheen");
    check_bad(|m| m.sheen = f32::NAN, "sheen");
    check_bad(|m| m.sheen_roughness = -0.1, "sheenRoughness");
    check_bad(|m| m.sheen_roughness = f32::INFINITY, "sheenRoughness");
    check_bad(|m| m.toon_steps = 1, "toonSteps");
    check_bad(|m| m.toon_steps = 99, "toonSteps");
    Ok(())
}

fn wing_luma_mean(image: &Image, horizontal: bool) -> f64 {
    let cx = image.width / 2;
    let cy = image.height / 2;
    let mut sum = 0.0;
    let mut count = 0usize;
    for d in 18u32..=34 {
        for sign in [-1i32, 1i32] {
            let (x, y) = if horizontal {
                ((cx as i32 + sign * d as i32) as u32, cy)
            } else {
                (cx, (cy as i32 + sign * d as i32) as u32)
            };
            let p = pixel(image, x, y);
            sum += 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
            count += 1;
        }
    }
    sum / count as f64
}

#[test]
fn anisotropy_stretches_specular_and_rotates_90_degrees_from_json() -> Result<()> {
    let make_json = |extra: &str| {
        format!(
            r#"{{{CAMERA},"environment":"none","toneMapping":"linear","background":[0,0,0,1],"lights":[{{"type":"directional","color":[1,1,1],"intensity":2.5,"position":[0,0,4],"target":[0,0,0]}}],"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","args":[1.0],"matrix":{IDENTITY},"material":{{"color":[0.85,0.86,0.88],"metalness":1.0,"roughness":0.25{extra}}}}}]}}"#
        )
    };
    let iso = render(&parse_scene(&make_json(""), &mut NoAssets)?, 160, 160, 1)?;
    let rot0_scene = parse_scene(&make_json(r#","anisotropy":0.85,"anisotropyRotation":0.0"#), &mut NoAssets)?;
    let rot90_scene = parse_scene(&make_json(r#","anisotropy":0.85,"anisotropyRotation":1.5707963"#), &mut NoAssets)?;
    let rot0 = render(&rot0_scene, 160, 160, 1)?;
    let rot0_4t = render(&rot0_scene, 160, 160, 4)?;
    assert_eq!(rot0.rgba, rot0_4t.rgba, "CPU anisotropy 1T == 4T");
    let rot90 = render(&rot90_scene, 160, 160, 1)?;

    let iso_h = wing_luma_mean(&iso, true);
    let iso_v = wing_luma_mean(&iso, false);
    assert!((iso_h - iso_v).abs() < 3.0, "isotropic highlight is symmetric: h={iso_h:.2} v={iso_v:.2}");

    let r0_h = wing_luma_mean(&rot0, true);
    let r0_v = wing_luma_mean(&rot0, false);
    assert!(r0_h > r0_v + 40.0, "anisotropy rot=0 stretches horizontally: h={r0_h:.2} v={r0_v:.2}");

    let r90_h = wing_luma_mean(&rot90, true);
    let r90_v = wing_luma_mean(&rot90, false);
    assert!(r90_v > r90_h + 40.0, "anisotropy rot=pi/2 stretches vertically: h={r90_h:.2} v={r90_v:.2}");
    assert!((r0_h - r90_v).abs() < 4.0 && (r0_v - r90_h).abs() < 4.0, "rotation swaps axes symmetrically");

    let zero =
        render(&parse_scene(&make_json(r#","anisotropy":0.0,"anisotropyRotation":1.2"#), &mut NoAssets)?, 160, 160, 1)?;
    assert_eq!(iso.rgba, zero.rgba, "anisotropy=0 matches baseline bit-identically");

    for (mat_json, expected_key) in [
        (r#""anisotropy":1.5"#, "anisotropy"),
        (r#""anisotropy":-0.1"#, "anisotropy"),
        (r#""anisotropy":"bad""#, "anisotropy"),
        (r#""anisotropyRotation":"bad""#, "anisotropyRotation"),
    ] {
        let bad = format!(
            r#"{{{CAMERA},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY},"material":{{{mat_json}}}}}]}}"#
        );
        let msg = parse_scene(&bad, &mut NoAssets).expect_err("invalid anisotropy JSON").to_string();
        assert!(msg.contains(expected_key), "expected {expected_key} in {msg}");
    }

    let check_bad = |mutate: fn(&mut Material), needle: &str| {
        let mut mat = Material::default();
        mutate(&mut mat);
        let mut s = dark_scene(vec![Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.5]).expect("sphere")),
            matrix: Mat4::IDENTITY,
            material: mat,
        }]);
        s.camera.position = Vec3::new(0.0, 0.0, 3.0);
        let msg = render(&s, 32, 32, 1).expect_err("invalid Material struct must fail").to_string();
        assert!(msg.contains(needle), "expected {needle} in {msg}");
    };
    check_bad(|m| m.anisotropy = 1.5, "anisotropy");
    check_bad(|m| m.anisotropy = -0.1, "anisotropy");
    check_bad(|m| m.anisotropy = f32::NAN, "anisotropy");
    check_bad(|m| m.anisotropy_rotation = f32::INFINITY, "anisotropyRotation");
    check_bad(|m| m.anisotropy_rotation = f32::NAN, "anisotropyRotation");
    Ok(())
}

#[test]
fn iridescence_shifts_hue_with_angle_and_thickness_and_zero_matches_baseline() -> Result<()> {
    let make_scene = |iridescence: f32, ior: f32, thickness: f32| -> Result<Scene> {
        let mut mat = Material::default();
        mat.color = srgb_color(0.82, 0.82, 0.82).extend(1.0);
        mat.metalness = 1.0;
        mat.roughness = 0.16;
        mat.iridescence = iridescence;
        mat.iridescence_ior = ior;
        mat.iridescence_thickness = thickness;
        let mut key = Light::default();
        key.kind = LightKind::Directional;
        key.position = Vec3::new(0.2, 0.4, 4.0);
        key.intensity = 1.8;
        let mut scene = dark_scene(vec![Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[1.0])?),
            matrix: Mat4::IDENTITY,
            material: mat,
        }]);
        scene.camera.position = Vec3::new(0.0, 0.0, 4.0);
        scene.camera.target = Vec3::ZERO;
        scene.lights = vec![key];
        scene.environment = Environment::Studio;
        scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
        Ok(scene)
    };

    let base_img = render(&make_scene(0.0, 1.3, 380.0)?, 160, 160, 1)?;
    let explicit_zero = render(&make_scene(0.0, 1.8, 520.0)?, 160, 160, 1)?;
    assert_eq!(base_img.rgba, explicit_zero.rgba, "iridescence 0 matches baseline bit-identically");

    let irid_400_scene = make_scene(1.0, 1.3, 400.0)?;
    let irid_400 = render(&irid_400_scene, 160, 160, 1)?;
    let irid_400_4t = render(&irid_400_scene, 160, 160, 4)?;
    assert_eq!(irid_400.rgba, irid_400_4t.rgba, "CPU iridescence 1T == 4T");

    let irid_200 = render(&make_scene(1.0, 1.3, 200.0)?, 160, 160, 1)?;
    let irid_500 = render(&make_scene(1.0, 1.3, 500.0)?, 160, 160, 1)?;
    assert_ne!(base_img.rgba, irid_400.rgba, "iridescence changes rendered sphere");
    assert_ne!(irid_200.rgba, irid_500.rgba, "iridescenceThickness shifts interference tint");

    let chroma = |p: [u8; 4]| {
        let sum = (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])).max(1.0);
        [f32::from(p[0]) / sum, f32::from(p[1]) / sum, f32::from(p[2]) / sum]
    };
    let chroma_dist = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();

    let base_center = chroma(pixel(&base_img, 80, 80));
    let base_rim = chroma(pixel(&base_img, 124, 80));
    let irid_center = chroma(pixel(&irid_400, 80, 80));
    let irid_rim = chroma(pixel(&irid_400, 124, 80));
    let base_shift = chroma_dist(base_center, base_rim);
    let irid_shift = chroma_dist(irid_center, irid_rim);
    assert!(
        irid_shift > base_shift + 0.08,
        "iridescence increases center-to-rim hue shift: base={base_shift:.3} ({base_center:?}->{base_rim:?}), irid={irid_shift:.3} ({irid_center:?}->{irid_rim:?})"
    );

    let tint_200 = chroma(pixel(&irid_200, 122, 80));
    let tint_500 = chroma(pixel(&irid_500, 122, 80));
    let thickness_shift = chroma_dist(tint_200, tint_500);
    assert!(
        thickness_shift > 0.06,
        "200nm vs 500nm shifts rim chromaticity: 200={tint_200:?}, 500={tint_500:?}, dist={thickness_shift:.3}"
    );
    Ok(())
}

#[test]
fn iridescence_rejects_invalid_values_and_parses_json() -> Result<()> {
    let json = format!(
        r#"{{{CAMERA},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY},"material":{{"iridescence":0.75,"iridescenceIor":1.5,"iridescenceThickness":420}}}}]}}"#
    );
    let scene = parse_scene(&json, &mut NoAssets)?;
    let Object::Mesh { material, .. } = &scene.objects[0] else { panic!("mesh") };
    assert!((material.iridescence - 0.75).abs() < 1e-6);
    assert!((material.iridescence_ior - 1.5).abs() < 1e-6);
    assert!((material.iridescence_thickness - 420.0).abs() < 1e-6);

    for (mat_json, expected_key) in [
        (r#""iridescence":2"#, "iridescence"),
        (r#""iridescence":-0.1"#, "iridescence"),
        (r#""iridescenceIor":0.5"#, "iridescenceIor"),
        (r#""iridescenceIor":3.0"#, "iridescenceIor"),
        (r#""iridescenceThickness":-10"#, "iridescenceThickness"),
        (r#""iridescenceThickness":1500"#, "iridescenceThickness"),
    ] {
        let bad = format!(
            r#"{{{CAMERA},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY},"material":{{{mat_json}}}}}]}}"#
        );
        let msg = parse_scene(&bad, &mut NoAssets).expect_err("invalid iridescence JSON").to_string();
        assert!(msg.contains(expected_key), "expected {expected_key} in {msg}");
    }

    let check_bad = |mutate: fn(&mut Material), needle: &str| {
        let mut mat = Material::default();
        mutate(&mut mat);
        let mut s = dark_scene(vec![Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.5]).expect("sphere")),
            matrix: Mat4::IDENTITY,
            material: mat,
        }]);
        s.camera.position = Vec3::new(0.0, 0.0, 3.0);
        let msg = render(&s, 32, 32, 1).expect_err("invalid Material struct must fail").to_string();
        assert!(msg.contains(needle), "expected {needle} in {msg}");
    };
    check_bad(|m| m.iridescence = 2.0, "iridescence");
    check_bad(|m| m.iridescence = f32::NAN, "iridescence");
    check_bad(|m| m.iridescence_ior = 0.5, "iridescenceIor");
    check_bad(|m| m.iridescence_ior = f32::INFINITY, "iridescenceIor");
    check_bad(|m| m.iridescence_thickness = -10.0, "iridescenceThickness");
    check_bad(|m| m.iridescence_thickness = f32::NAN, "iridescenceThickness");
    Ok(())
}
