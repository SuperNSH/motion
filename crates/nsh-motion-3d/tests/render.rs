use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use nsh_motion_3d::{
    AlphaMode, Assets, Blending, Environment, FontBook, Image, Light, LightKind, Material, ModelPart, Object, Result,
    Scene, Text3DOptions, TextAlign, Texture, TextureFilter, TextureWrap, ToneMapping, load_gltf, parse_scene,
    primitive, render, text_mesh,
};

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    [image.rgba[offset], image.rgba[offset + 1], image.rgba[offset + 2], image.rgba[offset + 3]]
}

fn ambient_light(intensity: f32) -> Light {
    let mut light = Light::default();
    light.kind = LightKind::Ambient;
    light.intensity = intensity;
    light
}

fn lit_scene(objects: Vec<Object>) -> Scene {
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.tone_mapping = ToneMapping::Linear;
    scene.lights = vec![ambient_light(1.0)];
    scene.antialias = 1;
    scene.objects = objects;
    scene
}

fn solid(geometry: &str, args: &[f32], matrix: Mat4, color: Vec4) -> Result<Object> {
    let mut material = Material::default();
    material.color = color;
    Ok(Object::Mesh { mesh: Arc::new(primitive(geometry, args)?), matrix, material })
}

fn cube_at(z: f32, size: f32, color: Vec4) -> Result<Object> {
    solid("box", &[size, size, size], Mat4::from_translation(Vec3::new(0.0, 0.0, z)), color)
}

const RED: Vec4 = Vec4::new(1.0, 0.0, 0.0, 1.0);
const GREEN: Vec4 = Vec4::new(0.0, 1.0, 0.0, 1.0);

#[test]
fn a_cube_face_is_visible_where_the_camera_looks() -> Result<()> {
    let scene = lit_scene(vec![cube_at(0.0, 1.0, RED)?]);
    let image = render(&scene, 64, 64, 1)?;
    let center = pixel(&image, 32, 32);
    assert_eq!(center[3], 255, "the front face covers the centre");
    assert!(center[0] > 200 && center[1] < 20 && center[2] < 20, "a red albedo under white light is red: {center:?}");
    assert_eq!(pixel(&image, 0, 0)[3], 0, "the background is transparent");
    Ok(())
}

#[test]
fn a_nearer_object_wins_whatever_the_object_order() -> Result<()> {
    let far = || cube_at(0.0, 2.0, RED);
    let near = || cube_at(1.0, 1.0, GREEN);
    for objects in [vec![far()?, near()?], vec![near()?, far()?]] {
        let image = render(&lit_scene(objects), 64, 64, 1)?;
        let center = pixel(&image, 32, 32);
        assert!(center[1] > 200 && center[0] < 20, "the green cube is nearer the camera: {center:?}");
    }
    Ok(())
}

#[test]
fn a_surface_across_the_near_plane_is_clipped_not_dropped() -> Result<()> {
    let floor = Mat4::from_translation(Vec3::new(0.0, -1.0, 0.0)) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let scene = lit_scene(vec![solid("plane", &[200.0, 200.0], floor, GREEN)?]);
    let image = render(&scene, 64, 64, 1)?;
    assert_eq!(pixel(&image, 32, 63)[3], 255, "the floor below the camera covers the bottom row");
    assert_eq!(pixel(&image, 32, 0)[3], 0, "the sky above the horizon stays empty");
    Ok(())
}

fn mixed_scene() -> Result<Scene> {
    let mut scene = Scene::default();
    scene.environment = Environment::Studio;
    scene.shadows = true;
    scene.antialias = 2;
    let mut sun = Light::default();
    sun.position = Vec3::new(2.0, 4.0, 3.0);
    scene.lights = vec![sun];
    scene.objects = vec![
        solid("sphere", &[0.8], Mat4::from_translation(Vec3::new(-0.6, 0.0, 0.0)), RED)?,
        solid("torus", &[0.9, 0.3], Mat4::from_translation(Vec3::new(0.9, 0.0, -0.3)), GREEN)?,
        solid("box", &[4.0, 0.1, 4.0], Mat4::from_translation(Vec3::new(0.0, -0.9, 0.0)), Vec4::ONE)?,
    ];
    Ok(scene)
}

#[test]
fn one_thread_and_eight_threads_give_identical_pixels() -> Result<()> {
    let scene = mixed_scene()?;
    let one = render(&scene, 96, 80, 1)?;
    let eight = render(&scene, 96, 80, 8)?;
    assert_eq!(one.rgba, eight.rgba);
    assert!(one.rgba.as_chunks::<4>().0.iter().any(|texel| texel[3] == 255), "the scene paints something");
    Ok(())
}

struct NoTextures;

impl Assets for NoTextures {
    fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
        Err(nsh_motion_3d::Error::new(format!("no model {src} in this test")))
    }

    fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
        Err(nsh_motion_3d::Error::new(format!("no texture {src} in this test")))
    }
}

const CAMERA: &str = r#""camera":{"position":[0,0,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}"#;

#[test]
fn an_unknown_geometry_fails_naming_its_component() {
    let json = format!(
        r#"{{{CAMERA},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"blob","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}}]}}"#
    );
    let error = parse_scene(&json, &mut NoTextures).err().map(|error| error.message().to_owned());
    let message = error.unwrap_or_default();
    assert!(message.contains("Mesh") && message.contains("blob"), "the error names Mesh and blob: {message}");
}

#[test]
fn a_nan_pose_fails_the_render() -> Result<()> {
    let mut matrix = Mat4::IDENTITY;
    matrix.w_axis.x = f32::NAN;
    let scene = lit_scene(vec![solid("box", &[1.0, 1.0, 1.0], matrix, RED)?]);
    assert!(render(&scene, 16, 16, 1).is_err(), "a non-finite transform is an error, not a blank frame");
    Ok(())
}

const CUBE: &[u8] = include_bytes!("fixtures/cube.gltf");

#[test]
fn a_hand_written_gltf_cube_loads_with_its_material() -> Result<()> {
    let parts = load_gltf(CUBE)?;
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].mesh.triangle_count(), 12);
    assert!((parts[0].material.color.x - 0.9).abs() < 1e-6, "the base colour factor is kept");
    Ok(())
}

struct CubeAsset;

impl Assets for CubeAsset {
    fn model(&mut self, _src: &str) -> Result<Arc<Vec<ModelPart>>> {
        Ok(Arc::new(load_gltf(CUBE)?))
    }

    fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
        Err(nsh_motion_3d::Error::new(format!("no texture {src} in this test")))
    }
}

#[test]
fn a_model_object_renders_its_mesh() -> Result<()> {
    let json = format!(
        r#"{{{CAMERA},"environment":"none","lights":[{{"type":"ambient","color":[1,1,1],"intensity":1,"position":[0,0,0],"target":[0,0,0]}}],"antialias":1,"objects":[{{"kind":"model","component":"Mesh","src":"cube.gltf","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}}]}}"#
    );
    let scene = parse_scene(&json, &mut CubeAsset)?;
    let image = render(&scene, 64, 64, 1)?;
    let center = pixel(&image, 32, 32);
    assert!(
        u32::from(center[0]) > u32::from(center[1]) + 40 && center[3] == 255,
        "the model's red face is at the centre: {center:?}"
    );
    Ok(())
}

#[test]
fn a_top_down_camera_renders_instead_of_failing() -> Result<()> {
    let mut scene = lit_scene(vec![cube_at(0.0, 1.0, RED)?]);
    scene.camera.position = glam::Vec3::new(0.0, 4.0, 0.0);
    scene.camera.target = Vec3::ZERO;
    let image = render(&scene, 64, 64, 1)?;
    assert_eq!(pixel(&image, 32, 32)[3], 255, "the cube under a camera straight above it covers the centre");
    Ok(())
}

#[test]
fn a_scale_of_one_ten_thousandth_is_a_real_transform() -> Result<()> {
    let json = format!(
        r#"{{{CAMERA},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"box","matrix":[0.0001,0,0,0,0,0.0001,0,0,0,0,0.0001,0,0,0,0,1]}}]}}"#
    );
    parse_scene(&json, &mut NoTextures).map(|_| ())
}

#[test]
fn a_zero_scale_on_one_axis_fails_naming_its_component() {
    let json = format!(
        r#"{{{CAMERA},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"box","matrix":[0,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}}]}}"#
    );
    let message = parse_scene(&json, &mut NoTextures).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.contains("Mesh") && message.contains("singular"), "the error names Mesh: {message}");
}

#[test]
fn a_negative_light_intensity_fails_naming_light() {
    let json = format!(
        r#"{{{CAMERA},"environment":"none","lights":[{{"type":"point","color":[1,1,1],"intensity":-1,"position":[0,0,0],"target":[0,0,0]}}],"objects":[]}}"#
    );
    let message = parse_scene(&json, &mut NoTextures).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.starts_with("Light:"), "the error names Light: {message}");
}

#[test]
fn a_zero_field_of_view_fails_naming_scene3d() {
    let json =
        r#"{"camera":{"position":[0,0,5],"target":[0,0,0],"up":[0,1,0],"fov":0,"near":0.1,"far":100},"objects":[]}"#;
    let message = parse_scene(json, &mut NoTextures).err().map(|error| error.message().to_owned()).unwrap_or_default();
    assert!(message.starts_with("Scene3D:"), "the error names Scene3D: {message}");
}

#[test]
fn height_fog_json_parses_defaults_and_rejects_invalid_parameters_naming_fog() -> Result<()> {
    let defaults_json =
        format!(r#"{{{CAMERA},"environment":"none","fog":{{"type":"height","density":0.3}},"objects":[]}}"#);
    let parsed = parse_scene(&defaults_json, &mut NoTextures)?;
    assert_eq!(
        parsed.fog,
        Some(nsh_motion_3d::Fog::Height { density: 0.3, base_y: 0.0, falloff: 1.0, color: Vec3::ONE })
    );

    for (fog, expected_field) in [
        (r#"{"type":"height","density":-0.1}"#, "density"),
        (r#"{"type":"height","density":0.5,"falloff":0}"#, "falloff"),
        (r#"{"type":"height","density":0.5,"falloff":-1}"#, "falloff"),
        (r#"{"type":"height","density":0.5,"baseY":"bad"}"#, "baseY"),
        (r#"{"type":"height","density":"bad"}"#, "density"),
        (r#"{"type":"height","density":0.5,"falloff":"bad"}"#, "falloff"),
    ] {
        let json = format!(r#"{{{CAMERA},"environment":"none","fog":{fog},"objects":[]}}"#);
        let message =
            parse_scene(&json, &mut NoTextures).err().map(|error| error.message().to_owned()).unwrap_or_default();
        assert!(
            message.contains("Scene3D:") && message.contains("fog") && message.contains(expected_field),
            "invalid height fog {fog} should fail naming Scene3D, fog and {expected_field}: {message}"
        );
    }
    Ok(())
}

#[test]
fn a_textured_sphere_shows_its_texture_rows_top_to_bottom() -> Result<()> {
    let texture = Texture::from_srgb_rgba8(1, 2, &[255, 0, 0, 255, 0, 0, 255, 255])?;
    let mut material = Material::default();
    material.texture = Some(Arc::new(texture));
    let mut scene = lit_scene(vec![Object::Mesh {
        mesh: Arc::new(primitive("sphere", &[1.0])?),
        matrix: Mat4::IDENTITY,
        material,
    }]);
    scene.lights = vec![ambient_light(1.0)];
    let image = render(&scene, 64, 64, 1)?;
    let top = pixel(&image, 32, 22);
    let bottom = pixel(&image, 32, 42);
    assert!(top[0] > top[2] + 40, "the top of the sphere shows the red row: {top:?}");
    assert!(bottom[2] > bottom[0] + 40, "the bottom of the sphere shows the blue row: {bottom:?}");
    Ok(())
}

#[test]
fn a_sharp_joint_of_a_ribbon_has_no_notch() -> Result<()> {
    let points = vec![Vec3::new(-1.0, -0.5, 0.0), Vec3::ZERO, Vec3::new(1.0, -0.5, 0.0)];
    let line = Object::Line { points, width: 0.6, color: Vec4::ONE, matrix: Mat4::IDENTITY };
    let image = render(&lit_scene(vec![line]), 128, 128, 1)?;
    for y in 56..=59 {
        assert_eq!(pixel(&image, 64, y)[3], 255, "the mitred apex covers the joint at row {y}");
    }
    Ok(())
}

#[test]
fn alpha_mask_discards_transparent_texels_and_keeps_cutout() -> Result<()> {
    let texture = Texture::from_srgb_rgba8(2, 1, &[255, 0, 0, 255, 0, 255, 0, 50])?.with_sampler(
        TextureWrap::ClampToEdge,
        TextureWrap::ClampToEdge,
        TextureFilter::Nearest,
    );
    let mut material = Material::default();
    material.alpha_mode = AlphaMode::Mask { cutoff: 0.5 };
    material.double_sided = true;
    material.texture = Some(Arc::new(texture));
    let mesh = Arc::new(primitive("plane", &[2.0, 2.0])?);
    let image = render(&lit_scene(vec![Object::Mesh { mesh, matrix: Mat4::IDENTITY, material }]), 64, 64, 1)?;
    let left = pixel(&image, 24, 32);
    let right = pixel(&image, 40, 32);
    assert!(left[0] > 200 && left[3] == 255, "opaque left half renders: {left:?}");
    assert_eq!(right[3], 0, "masked right half discarded below cutoff: {right:?}");
    Ok(())
}

#[test]
fn multiline_text3d_mesh_renders_and_supports_custom_registered_fonts() -> Result<()> {
    let custom_bytes = include_bytes!("../../nsh-motion/tests/fixtures/fonts/Custom.ttf");
    let mut fonts = FontBook::new();
    let family = fonts.register_bytes(custom_bytes.as_slice())?;
    let mut options = Text3DOptions::default();
    options.size = 0.85;
    options.depth = 0.2;
    options.line_height = 1.3;
    options.align = TextAlign::Center;
    options.font_family = family;
    let mesh = text_mesh("Hello\nmotion", &options, &fonts)?;
    let mut material = Material::default();
    material.color = RED;
    let mut scene = lit_scene(vec![Object::Mesh { mesh: Arc::new(mesh), matrix: Mat4::IDENTITY, material }]);
    scene.camera.position = Vec3::new(0.0, -0.3, 4.5);
    scene.camera.target = Vec3::new(0.0, -0.3, 0.0);
    let image = render(&scene, 128, 96, 1)?;
    let upper = (0..44u32).any(|y| (0..128u32).any(|x| pixel(&image, x, y)[3] > 0));
    let lower = (48..96u32).any(|y| (0..128u32).any(|x| pixel(&image, x, y)[3] > 0));
    assert!(upper && lower, "both lines of custom font Text3D render");
    Ok(())
}

#[test]
fn clip_plane_cuts_half_sphere_and_reveals_double_sided_interior() -> Result<()> {
    let mut mat = Material::default();
    mat.color = RED;
    mat.double_sided = true;
    mat.clip_plane = Some(Vec4::new(0.0, -1.0, 0.0, 0.0));
    let mut scene = lit_scene(vec![Object::Mesh {
        mesh: Arc::new(primitive("sphere", &[1.0])?),
        matrix: Mat4::IDENTITY,
        material: mat,
    }]);
    scene.camera.position = Vec3::new(0.0, 1.4, 3.6);
    scene.camera.target = Vec3::ZERO;
    scene.background = Some(Vec4::new(0.0, 0.0, 1.0, 1.0));
    let image = render(&scene, 64, 64, 1)?;
    let upper = pixel(&image, 32, 22);
    let interior = pixel(&image, 32, 33);
    let lower = pixel(&image, 32, 42);
    assert!(upper[2] > 200 && upper[0] < 20, "upper half y > 0 is clipped to blue background: {upper:?}");
    assert!(interior[0] > 200 && interior[2] < 20, "double-sided cutaway reveals red interior: {interior:?}");
    assert!(lower[0] > 200 && lower[2] < 20, "lower half y <= 0 stays red: {lower:?}");
    Ok(())
}

#[test]
fn clip_plane_removes_shadow_of_clipped_half() -> Result<()> {
    let mut catcher = Material::default();
    catcher.shadow_catcher = Some(0.9);
    catcher.cast_shadow = false;
    let mut caster = Material::default();
    caster.color = RED;
    caster.clip_plane = Some(Vec4::new(0.0, -1.0, 0.0, 0.4));
    let mut sun = Light::default();
    sun.kind = LightKind::Directional;
    sun.position = Vec3::new(0.0, 5.0, 5.0);
    sun.target = Vec3::ZERO;
    sun.intensity = 2.0;

    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.tone_mapping = ToneMapping::Linear;
    scene.shadows = true;
    scene.antialias = 1;
    scene.camera.position = Vec3::new(0.0, 5.0, 0.01);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![sun, ambient_light(0.2)];
    scene.objects = vec![
        Object::Mesh {
            mesh: Arc::new(primitive("box", &[0.8, 2.0, 0.8])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 1.5, 0.0)),
            material: caster,
        },
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[10.0, 10.0])?),
            matrix: Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            material: catcher,
        },
    ];
    let clipped_image = render(&scene, 64, 64, 1)?;
    let shadow_hits = clipped_image.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 50 && p[0] < 20).count();
    assert_eq!(shadow_hits, 0, "clipped box above y=0.5 casts no ghost shadow");
    Ok(())
}

#[test]
fn clip_plane_none_and_null_match_baseline_bit_identically() -> Result<()> {
    let base_json = format!(
        r#"{{{CAMERA},"environment":"studio","shadows":true,"lights":[{{"type":"directional","color":[1,1,1],"intensity":2,"position":[2,4,3],"target":[0,0,0]}}],"antialias":2,"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","args":[0.8],"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"material":{{"color":[0.9,0.2,0.15],"roughness":0.4}}}}]}}"#
    );
    let null_json = format!(
        r#"{{{CAMERA},"environment":"studio","shadows":true,"lights":[{{"type":"directional","color":[1,1,1],"intensity":2,"position":[2,4,3],"target":[0,0,0]}}],"antialias":2,"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","args":[0.8],"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"material":{{"color":[0.9,0.2,0.15],"roughness":0.4,"clipPlane":null}}}}]}}"#
    );
    let base_scene = parse_scene(&base_json, &mut NoTextures)?;
    let null_scene = parse_scene(&null_json, &mut NoTextures)?;
    assert_eq!(base_scene.objects.len(), 1);
    let base_img = render(&base_scene, 64, 64, 2)?;
    let null_img = render(&null_scene, 64, 64, 2)?;
    assert_eq!(base_img.rgba, null_img.rgba);
    Ok(())
}

#[test]
fn invalid_clip_plane_fails_naming_clip_plane() {
    for bad in ["[0,0,0,1]", "[1,0,0]", "\"nope\""] {
        let json = format!(
            r#"{{{CAMERA},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"box","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"material":{{"clipPlane":{bad}}}}}]}}"#
        );
        let msg = parse_scene(&json, &mut NoTextures).err().map(|e| e.message().to_owned()).unwrap_or_default();
        assert!(msg.contains("clipPlane"), "expected clipPlane in error for {bad}, got: {msg}");
    }
    let mut mat = Material::default();
    mat.clip_plane = Some(Vec4::new(f32::NAN, 0.0, 0.0, 0.0));
    let scene = lit_scene(vec![Object::Mesh {
        mesh: Arc::new(primitive("box", &[1.0, 1.0, 1.0]).expect("box")),
        matrix: Mat4::IDENTITY,
        material: mat,
    }]);
    let err = render(&scene, 16, 16, 1).expect_err("NaN clip_plane should fail");
    assert!(err.message().contains("clipPlane"), "expected clipPlane in error: {}", err.message());
}

#[test]
fn points_render_soft_circular_billboards_with_perspective_attenuation_and_uniform_mode() -> Result<()> {
    let mut scene = lit_scene(vec![Object::Points {
        positions: vec![Vec3::new(-0.8, 0.0, 2.0), Vec3::new(0.8, 0.0, -2.0)],
        colors: Vec::new(),
        sizes: Vec::new(),
        size: 0.6,
        color: Vec4::new(1.0, 0.4, 0.1, 1.0),
        size_attenuation: true,
        blending: Blending::Normal,
        texture: None,
        matrix: Mat4::IDENTITY,
    }]);
    scene.antialias = 2;
    let img = render(&scene, 160, 120, 1)?;
    let left_lit = (0..80).filter(|&x| pixel(&img, x, 60)[3] > 200).count();
    let right_lit = (80..160).filter(|&x| pixel(&img, x, 60)[3] > 200).count();
    assert!(
        left_lit > right_lit * 2 && right_lit >= 4,
        "closer point at z=2 ({left_lit} px) should be >2x wider than identical point at z=-2 ({right_lit} px)"
    );
    let soft_row = (0..120).filter(|&y| pixel(&img, 48, y)[3] > 0 && pixel(&img, 48, y)[3] < 250).count();
    assert!(soft_row > 0, "soft circular falloff produces intermediate alpha along edge");

    let mut no_atten = lit_scene(vec![Object::Points {
        positions: vec![Vec3::new(-0.8, 0.0, 2.0), Vec3::new(0.8, 0.0, -2.0)],
        colors: Vec::new(),
        sizes: Vec::new(),
        size: 20.0,
        color: Vec4::ONE,
        size_attenuation: false,
        blending: Blending::Normal,
        texture: None,
        matrix: Mat4::IDENTITY,
    }]);
    no_atten.antialias = 1;
    let fixed_img = render(&no_atten, 160, 120, 1)?;
    let fixed_left = (0..80).filter(|&x| pixel(&fixed_img, x, 60)[3] > 200).count();
    let fixed_right = (80..160).filter(|&x| pixel(&fixed_img, x, 60)[3] > 200).count();
    assert!(
        (fixed_left as isize - fixed_right as isize).abs() <= 1 && fixed_left >= 10,
        "size_attenuation=false renders uniform screen size ({fixed_left} vs {fixed_right})"
    );
    Ok(())
}

#[test]
fn points_support_per_point_colors_sizes_additive_blending_occlusion_and_textures() -> Result<()> {
    let normal_scene = lit_scene(vec![Object::Points {
        positions: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)],
        colors: vec![Vec4::new(0.0, 0.0, 1.0, 1.0), Vec4::new(0.4, 0.1, 0.0, 0.5)],
        sizes: vec![0.4, 0.9],
        size: 0.2,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Normal,
        texture: None,
        matrix: Mat4::IDENTITY,
    }]);
    let normal_img = render(&normal_scene, 64, 64, 1)?;
    let center = pixel(&normal_img, 32, 32);
    assert!(center[0] > 80 && center[2] > 80, "front semi-transparent red blends over back blue: {center:?}");

    let additive_scene = lit_scene(vec![Object::Points {
        positions: vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)],
        colors: vec![Vec4::new(0.5, 0.1, 0.0, 1.0), Vec4::new(0.5, 0.1, 0.0, 1.0)],
        sizes: vec![0.8, 0.8],
        size: 0.2,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Additive,
        texture: None,
        matrix: Mat4::IDENTITY,
    }]);
    let add_img = render(&additive_scene, 64, 64, 1)?;
    let single_scene = lit_scene(vec![Object::Points {
        positions: vec![Vec3::new(0.0, 0.0, 0.0)],
        colors: vec![Vec4::new(0.5, 0.1, 0.0, 1.0)],
        sizes: vec![0.8],
        size: 0.2,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Additive,
        texture: None,
        matrix: Mat4::IDENTITY,
    }]);
    let single_img = render(&single_scene, 64, 64, 1)?;
    assert!(
        pixel(&add_img, 32, 32)[0] > pixel(&single_img, 32, 32)[0] + 40,
        "additive blending sums overlapping points brighter: {:?} vs {:?}",
        pixel(&add_img, 32, 32),
        pixel(&single_img, 32, 32)
    );

    let occluded_scene = lit_scene(vec![
        cube_at(0.0, 1.5, Vec4::new(0.0, 0.0, 1.0, 1.0))?,
        Object::Points {
            positions: vec![Vec3::new(-0.35, 0.0, -1.5), Vec3::new(0.35, 0.0, 1.5)],
            colors: vec![Vec4::new(1.0, 0.0, 0.0, 1.0), Vec4::new(0.0, 1.0, 0.0, 1.0)],
            sizes: Vec::new(),
            size: 0.5,
            color: Vec4::ONE,
            size_attenuation: true,
            blending: Blending::Normal,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
    ]);
    let occ_img = render(&occluded_scene, 80, 80, 1)?;
    let left_occ = pixel(&occ_img, 34, 40);
    let right_front = pixel(&occ_img, 48, 40);
    assert!(left_occ[2] > 200 && left_occ[0] < 20, "point behind cube is occluded: {left_occ:?}");
    assert!(right_front[1] > 200 && right_front[2] < 20, "point in front draws over cube: {right_front:?}");

    let tex = Arc::new(Texture::from_srgb_rgba8(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255])?.with_sampler(
        TextureWrap::ClampToEdge,
        TextureWrap::ClampToEdge,
        TextureFilter::Nearest,
    ));
    let tex_scene = lit_scene(vec![Object::Points {
        positions: vec![Vec3::ZERO],
        colors: Vec::new(),
        sizes: Vec::new(),
        size: 1.5,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Normal,
        texture: Some(tex),
        matrix: Mat4::IDENTITY,
    }]);
    let tex_img = render(&tex_scene, 64, 64, 1)?;
    assert!(pixel(&tex_img, 24, 32)[0] > 200 && pixel(&tex_img, 24, 32)[1] < 20);
    assert!(pixel(&tex_img, 40, 32)[1] > 200 && pixel(&tex_img, 40, 32)[0] < 20);
    Ok(())
}

#[test]
fn points_validation_errors_name_points3d_and_cpu_determinism_holds() -> Result<()> {
    let invalid = [
        Object::Points {
            positions: vec![Vec3::ZERO, Vec3::X],
            colors: vec![Vec4::ONE],
            sizes: Vec::new(),
            size: 0.1,
            color: Vec4::ONE,
            size_attenuation: true,
            blending: Blending::Normal,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
        Object::Points {
            positions: vec![Vec3::ZERO, Vec3::X],
            colors: Vec::new(),
            sizes: vec![0.1],
            size: 0.1,
            color: Vec4::ONE,
            size_attenuation: true,
            blending: Blending::Normal,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
        Object::Points {
            positions: vec![Vec3::ZERO],
            colors: Vec::new(),
            sizes: Vec::new(),
            size: -0.1,
            color: Vec4::ONE,
            size_attenuation: true,
            blending: Blending::Normal,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
        Object::Points {
            positions: vec![Vec3::new(f32::NAN, 0.0, 0.0)],
            colors: Vec::new(),
            sizes: Vec::new(),
            size: 0.1,
            color: Vec4::ONE,
            size_attenuation: true,
            blending: Blending::Normal,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
    ];
    for obj in invalid {
        let err = render(&lit_scene(vec![obj]), 32, 32, 1).expect_err("invalid points should fail");
        assert!(err.message().contains("Points3D"), "error must name Points3D: {}", err.message());
    }

    let mut det_scene = lit_scene(vec![Object::Points {
        positions: (0..24)
            .map(|i| Vec3::new((i % 6) as f32 * 0.3 - 0.75, (i / 6) as f32 * 0.3 - 0.45, (i % 5) as f32 * 0.2))
            .collect(),
        colors: (0..24).map(|i| Vec4::new((i as f32) / 24.0, 0.4, 1.0 - (i as f32) / 24.0, 0.75)).collect(),
        sizes: (0..24).map(|i| 0.25 + (i % 3) as f32 * 0.1).collect(),
        size: 0.3,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Normal,
        texture: None,
        matrix: Mat4::from_rotation_y(0.35),
    }]);
    det_scene.antialias = 2;
    assert_eq!(render(&det_scene, 96, 72, 1)?.rgba, render(&det_scene, 96, 72, 4)?.rgba);
    Ok(())
}

#[test]
fn sprite_faces_camera_anchors_center_and_rolls_in_plane() -> Result<()> {
    let quad_tex = Arc::new(
        Texture::from_srgb_rgba8(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255])?
            .with_sampler(TextureWrap::ClampToEdge, TextureWrap::ClampToEdge, TextureFilter::Nearest),
    );
    let mut angled = lit_scene(vec![Object::Sprite {
        position: Vec3::ZERO,
        size: glam::Vec2::new(2.0, 2.0),
        center: glam::Vec2::splat(0.5),
        rotation: 0.0,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Normal,
        depth_test: true,
        texture: Some(quad_tex.clone()),
        matrix: Mat4::IDENTITY,
    }]);
    angled.camera.position = Vec3::new(3.0, 2.0, 4.0);
    angled.camera.target = Vec3::ZERO;
    let angled_img = render(&angled, 96, 96, 1)?;
    let tl = pixel(&angled_img, 42, 42);
    let tr = pixel(&angled_img, 54, 42);
    let bl = pixel(&angled_img, 42, 54);
    let br = pixel(&angled_img, 54, 54);
    assert!(tl[0] > 200 && tl[1] < 20 && tl[2] < 20, "angled billboard top-left is red: {tl:?}");
    assert!(tr[1] > 200 && tr[0] < 20 && tr[2] < 20, "angled billboard top-right is green: {tr:?}");
    assert!(bl[2] > 200 && bl[0] < 20 && bl[1] < 20, "angled billboard bottom-left is blue: {bl:?}");
    assert!(br[0] > 200 && br[1] > 200 && br[2] < 20, "angled billboard bottom-right is yellow: {br:?}");

    let corner_scene = lit_scene(vec![Object::Sprite {
        position: Vec3::ZERO,
        size: glam::Vec2::new(1.2, 1.2),
        center: glam::Vec2::ZERO,
        rotation: 0.0,
        color: RED,
        size_attenuation: true,
        blending: Blending::Normal,
        depth_test: true,
        texture: None,
        matrix: Mat4::IDENTITY,
    }]);
    let corner_img = render(&corner_scene, 64, 64, 1)?;
    assert_eq!(pixel(&corner_img, 24, 40)[3], 0, "bottom-left outside center=[0,0] stays empty");
    assert_eq!(pixel(&corner_img, 42, 22)[3], 255, "top-right from origin is painted");
    assert!(pixel(&corner_img, 42, 22)[0] > 200, "corner-anchored sprite paints red");

    let wide = |rotation: f32| {
        lit_scene(vec![Object::Sprite {
            position: Vec3::ZERO,
            size: glam::Vec2::new(2.0, 0.5),
            center: glam::Vec2::splat(0.5),
            rotation,
            color: GREEN,
            size_attenuation: true,
            blending: Blending::Normal,
            depth_test: true,
            texture: None,
            matrix: Mat4::IDENTITY,
        }])
    };
    let span = |img: &Image| {
        let mut min_x = u32::MAX;
        let mut max_x = 0;
        let mut min_y = u32::MAX;
        let mut max_y = 0;
        for y in 0..img.height {
            for x in 0..img.width {
                if pixel(img, x, y)[3] > 200 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        (max_x - min_x + 1, max_y - min_y + 1)
    };
    let unrolled = span(&render(&wide(0.0), 80, 80, 1)?);
    let rolled = span(&render(&wide(std::f32::consts::FRAC_PI_2), 80, 80, 1)?);
    assert!(unrolled.0 > unrolled.1 * 3, "unrolled wide sprite spans horizontally: {unrolled:?}");
    assert!(rolled.1 > rolled.0 * 3, "90deg rolled sprite swaps width/height in-plane: {rolled:?}");

    let mut rolled_tex = angled.clone();
    if let Object::Sprite { rotation, .. } = &mut rolled_tex.objects[0] {
        *rotation = std::f32::consts::FRAC_PI_2;
    }
    let rolled_tex_img = render(&rolled_tex, 96, 96, 1)?;
    let r_tl = pixel(&rolled_tex_img, 42, 42);
    let r_bl = pixel(&rolled_tex_img, 42, 54);
    assert!(r_tl[1] > 200 && r_tl[0] < 20, "90deg CCW roll moves green to top-left: {r_tl:?}");
    assert!(r_bl[0] > 200 && r_bl[1] < 20, "90deg CCW roll moves red to bottom-left: {r_bl:?}");
    Ok(())
}

#[test]
fn sprite_supports_map_depth_test_blending_and_size_attenuation() -> Result<()> {
    let tex = Arc::new(Texture::from_srgb_rgba8(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255])?.with_sampler(
        TextureWrap::ClampToEdge,
        TextureWrap::ClampToEdge,
        TextureFilter::Nearest,
    ));
    let occ_scene = lit_scene(vec![
        cube_at(0.0, 1.4, Vec4::new(0.0, 0.0, 1.0, 1.0))?,
        Object::Sprite {
            position: Vec3::new(-0.35, 0.0, -1.5),
            size: glam::Vec2::new(0.5, 0.5),
            center: glam::Vec2::splat(0.5),
            rotation: 0.0,
            color: RED,
            size_attenuation: true,
            blending: Blending::Normal,
            depth_test: true,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
        Object::Sprite {
            position: Vec3::new(0.35, 0.0, -1.5),
            size: glam::Vec2::new(0.5, 0.5),
            center: glam::Vec2::splat(0.5),
            rotation: 0.0,
            color: Vec4::ONE,
            size_attenuation: true,
            blending: Blending::Normal,
            depth_test: false,
            texture: Some(tex),
            matrix: Mat4::IDENTITY,
        },
    ]);
    let occ_img = render(&occ_scene, 96, 96, 1)?;
    let left = pixel(&occ_img, 42, 48);
    let right_red = pixel(&occ_img, 51, 48);
    let right_green = pixel(&occ_img, 55, 48);
    assert!(left[2] > 200 && left[0] < 20, "depthTest=true sprite behind cube is occluded: {left:?}");
    assert!(
        right_red[0] > 200 && right_red[2] < 20,
        "depthTest=false textured left half draws over cube: {right_red:?}"
    );
    assert!(
        right_green[1] > 200 && right_green[2] < 20,
        "depthTest=false textured right half draws over cube: {right_green:?}"
    );

    let no_atten = lit_scene(vec![
        Object::Sprite {
            position: Vec3::new(-0.9, 0.0, 2.0),
            size: glam::Vec2::new(24.0, 12.0),
            center: glam::Vec2::splat(0.5),
            rotation: 0.0,
            color: Vec4::ONE,
            size_attenuation: false,
            blending: Blending::Normal,
            depth_test: true,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
        Object::Sprite {
            position: Vec3::new(0.9, 0.0, -2.0),
            size: glam::Vec2::new(24.0, 12.0),
            center: glam::Vec2::splat(0.5),
            rotation: 0.0,
            color: Vec4::ONE,
            size_attenuation: false,
            blending: Blending::Normal,
            depth_test: true,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
    ]);
    let fixed = render(&no_atten, 160, 120, 1)?;
    let left_w = (0..80).filter(|&x| pixel(&fixed, x, 60)[3] > 200).count();
    let right_w = (80..160).filter(|&x| pixel(&fixed, x, 60)[3] > 200).count();
    let left_h = (0..120).filter(|&y| pixel(&fixed, 43, y)[3] > 200).count();
    assert!(
        (left_w as isize - right_w as isize).abs() <= 1 && (left_w as isize - 24).abs() <= 1,
        "sizeAttenuation=false keeps constant 24px width across distances ({left_w} vs {right_w})"
    );
    assert!((left_h as isize - 12).abs() <= 1, "sizeAttenuation=false keeps 12px height ({left_h})");

    let mut ortho_no_atten = no_atten;
    ortho_no_atten.camera.ortho_height = Some(3.0);
    let ortho_fixed = render(&ortho_no_atten, 160, 120, 1)?;
    let ortho_left_w = (0..80).filter(|&x| pixel(&ortho_fixed, x, 60)[3] > 200).count();
    assert!((ortho_left_w as isize - 24).abs() <= 1, "ortho sizeAttenuation=false keeps 24px width ({ortho_left_w})");

    let add_pair = lit_scene(vec![
        Object::Sprite {
            position: Vec3::ZERO,
            size: glam::Vec2::ONE,
            center: glam::Vec2::splat(0.5),
            rotation: 0.0,
            color: Vec4::new(0.4, 0.1, 0.0, 1.0),
            size_attenuation: true,
            blending: Blending::Additive,
            depth_test: true,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
        Object::Sprite {
            position: Vec3::new(0.0, 0.0, 0.5),
            size: glam::Vec2::ONE,
            center: glam::Vec2::splat(0.5),
            rotation: 0.0,
            color: Vec4::new(0.4, 0.1, 0.0, 1.0),
            size_attenuation: true,
            blending: Blending::Additive,
            depth_test: true,
            texture: None,
            matrix: Mat4::IDENTITY,
        },
    ]);
    let add_single = lit_scene(vec![add_pair.objects[0].clone()]);
    assert!(pixel(&render(&add_pair, 48, 48, 1)?, 24, 24)[0] > pixel(&render(&add_single, 48, 48, 1)?, 24, 24)[0] + 40);
    Ok(())
}

#[test]
fn sprite_validation_errors_name_sprite3d_and_cpu_determinism_holds() -> Result<()> {
    let bad_tex =
        Arc::new(Texture::from_srgb_rgba8(1, 1, &[255, 0, 0, 255])?.with_offset(glam::Vec2::new(f32::NAN, 0.0)));
    let base = || Object::Sprite {
        position: Vec3::ZERO,
        size: glam::Vec2::ONE,
        center: glam::Vec2::splat(0.5),
        rotation: 0.0,
        color: Vec4::ONE,
        size_attenuation: true,
        blending: Blending::Normal,
        depth_test: true,
        texture: None,
        matrix: Mat4::IDENTITY,
    };
    let mut bad_size = base();
    if let Object::Sprite { size, .. } = &mut bad_size {
        *size = glam::Vec2::new(0.0, 1.0);
    }
    let mut bad_pos = base();
    if let Object::Sprite { position, .. } = &mut bad_pos {
        *position = Vec3::new(f32::NAN, 0.0, 0.0);
    }
    let mut bad_center = base();
    if let Object::Sprite { center, .. } = &mut bad_center {
        *center = glam::Vec2::new(0.5, f32::INFINITY);
    }
    let mut bad_rot = base();
    if let Object::Sprite { rotation, .. } = &mut bad_rot {
        *rotation = f32::NAN;
    }
    let mut bad_col = base();
    if let Object::Sprite { color, .. } = &mut bad_col {
        *color = Vec4::new(1.0, 1.0, 1.0, f32::NAN);
    }
    let mut bad_mat = base();
    if let Object::Sprite { matrix, .. } = &mut bad_mat {
        *matrix = Mat4::ZERO;
    }
    let mut bad_map = base();
    if let Object::Sprite { texture, .. } = &mut bad_map {
        *texture = Some(bad_tex);
    }
    for obj in [bad_size, bad_pos, bad_center, bad_rot, bad_col, bad_mat, bad_map] {
        let err = render(&lit_scene(vec![obj]), 32, 32, 1).expect_err("invalid sprite should fail");
        assert!(err.message().contains("Sprite3D"), "error must name Sprite3D: {}", err.message());
    }

    let mut det_scene = lit_scene(vec![
        cube_at(0.0, 0.8, Vec4::new(0.2, 0.3, 0.8, 1.0))?,
        Object::Sprite {
            position: Vec3::new(-0.3, 0.1, -1.0),
            size: glam::Vec2::new(0.9, 0.5),
            center: glam::Vec2::new(0.2, 0.8),
            rotation: 0.4,
            color: Vec4::new(1.0, 0.5, 0.2, 0.85),
            size_attenuation: true,
            blending: Blending::Normal,
            depth_test: false,
            texture: None,
            matrix: Mat4::from_rotation_y(0.2),
        },
    ]);
    det_scene.antialias = 2;
    assert_eq!(render(&det_scene, 96, 72, 1)?.rgba, render(&det_scene, 96, 72, 4)?.rgba);
    Ok(())
}

#[test]
fn render_scenes_validates_accumulates_hdr_and_is_deterministic() -> Result<()> {
    use nsh_motion_3d::{MotionBlur, render_scenes};

    let err = render_scenes(&[], 32, 32, 1).expect_err("empty scenes must fail");
    assert!(err.message().contains("Scene3D"), "empty scenes error names Scene3D: {}", err.message());

    for bad in [
        r#"{"samples":0}"#,
        r#"{"samples":17}"#,
        r#"{"samples":2.5}"#,
        r#"{"samples":"bad"}"#,
        r#"{"samples":4,"shutterAngle":-1}"#,
        r#"{"samples":4,"shutterAngle":361}"#,
        r#"{"samples":4,"shutterAngle":"bad"}"#,
    ] {
        let json = format!(r#"{{{CAMERA},"environment":"none","motionBlur":{bad},"objects":[]}}"#);
        let err = parse_scene(&json, &mut NoTextures).expect_err("invalid motionBlur JSON must fail");
        assert!(
            err.message().contains("Scene3D") && err.message().contains("motionBlur"),
            "invalid {bad} error: {}",
            err.message()
        );
    }

    assert!(MotionBlur::new(0, 180.0).is_err());
    assert!(MotionBlur::new(17, 180.0).is_err());
    assert!(MotionBlur::new(4, -0.1).is_err());
    assert!(MotionBlur::new(4, 360.1).is_err());
    assert!(MotionBlur::new(4, f32::NAN).is_err());
    assert!(!MotionBlur::new(1, 180.0)?.is_active());
    assert!(!MotionBlur::new(4, 0.0)?.is_active());
    assert!(MotionBlur::new(4, 180.0)?.is_active());

    let parsed = parse_scene(
        &format!(r#"{{{CAMERA},"environment":"none","motionBlur":{{}},"objects":[]}}"#),
        &mut NoTextures,
    )?;
    assert_eq!(parsed.motion_blur, Some(MotionBlur::default()));

    let dot_mesh = Arc::new(primitive("box", &[0.25, 0.25, 0.25])?);
    let wall_mesh = Arc::new(primitive("plane", &[20.0, 20.0])?);
    let subframe = |x: f32| {
        let mut wall_mat = Material::default();
        wall_mat.color = Vec4::new(0.0, 0.0, 0.0, 1.0);
        wall_mat.unlit = true;
        let mut dot_mat = Material::default();
        dot_mat.color = Vec4::new(0.0, 0.0, 0.0, 1.0);
        dot_mat.emissive = Vec3::splat(20.0);
        let mut scene = Scene::default();
        scene.environment = Environment::None;
        scene.tone_mapping = ToneMapping::Aces;
        scene.antialias = 1;
        scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
        scene.camera.fov_y_degrees = 40.0;
        scene.objects = vec![
            Object::Mesh {
                mesh: wall_mesh.clone(),
                matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, -0.5)),
                material: wall_mat,
            },
            Object::Mesh {
                mesh: dot_mesh.clone(),
                matrix: Mat4::from_translation(Vec3::new(x, 0.0, 0.0)),
                material: dot_mat,
            },
        ];
        scene
    };

    let s0 = subframe(-0.75);
    let s1 = subframe(-0.25);
    let s2 = subframe(0.25);
    let s3 = subframe(0.75);
    assert_eq!(render_scenes(&[&s1], 128, 96, 1)?.rgba, render(&s1, 128, 96, 1)?.rgba);

    let hdr_blur_1 = render_scenes(&[&s0, &s1, &s2, &s3], 128, 96, 1)?;
    let hdr_blur_4 = render_scenes(&[&s0, &s1, &s2, &s3], 128, 96, 4)?;
    assert_eq!(hdr_blur_1.rgba, hdr_blur_4.rgba, "CPU render_scenes 1T == 4T");

    let singles = [&s0, &s1, &s2, &s3].map(|s| render(s, 128, 96, 1).expect("single"));
    let mut best_hdr = 0u8;
    let mut naive_at_best = 0u8;
    for y in 0..96 {
        for x in 0..128 {
            let offset = ((y * 128 + x) * 4) as usize;
            let val = hdr_blur_1.rgba[offset];
            if val > best_hdr {
                best_hdr = val;
                naive_at_best = (singles.iter().map(|img| u32::from(img.rgba[offset])).sum::<u32>() / 4) as u8;
            }
        }
    }
    assert!(
        best_hdr > 220 && naive_at_best < 90,
        "linear HDR ({best_hdr}) stays luminous vs naive sRGB average ({naive_at_best})"
    );
    Ok(())
}
