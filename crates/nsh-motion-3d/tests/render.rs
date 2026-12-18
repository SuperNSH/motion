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
