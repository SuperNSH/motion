use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{
    Bloom, Environment, Fog, Light, LightKind, Material, Object, Result, Scene, ToneMapping, primitive, srgb_color,
};

pub fn glowing(geometry: &str, args: &[f32], matrix: Mat4, emissive: Vec3) -> Result<Object> {
    let mut material = Material::default();
    material.color = Vec4::new(0.0, 0.0, 0.0, 1.0);
    material.roughness = 1.0;
    material.emissive = emissive;
    Ok(Object::Mesh { mesh: Arc::new(primitive(geometry, args)?), matrix, material })
}

pub fn dark_scene(objects: Vec<Object>) -> Scene {
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.antialias = 1;
    scene.objects = objects;
    scene
}

pub fn brand_square(colour: [f32; 3]) -> Result<Scene> {
    let emissive = srgb_color(colour[0], colour[1], colour[2]);
    Ok(dark_scene(vec![glowing("plane", &[3.0, 3.0], Mat4::IDENTITY, emissive)?]))
}

pub fn sun() -> Light {
    let mut light = Light::default();
    light.kind = LightKind::Directional;
    light.position = Vec3::new(3.0, 5.0, 0.0);
    light.intensity = 2.0;
    light
}

pub fn catcher_scene(opacity: f32) -> Result<Scene> {
    let mut catcher = Material::default();
    catcher.shadow_catcher = Some(opacity);
    let mut scene = dark_scene(vec![
        Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.5])?),
            matrix: Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
            material: Material::default(),
        },
        Object::Mesh {
            mesh: Arc::new(primitive("plane", &[6.0, 6.0])?),
            matrix: Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            material: catcher,
        },
    ]);
    scene.camera.position = Vec3::new(0.0, 4.0, 0.01);
    scene.camera.target = Vec3::ZERO;
    scene.lights = vec![sun()];
    scene.shadows = true;
    Ok(scene)
}

pub fn look_scene() -> Result<Scene> {
    let mut scene = catcher_scene(0.7)?;
    scene.camera.position = Vec3::new(1.0, 3.0, 3.5);
    scene.environment = Environment::Studio;
    scene.tone_mapping = ToneMapping::Neutral;
    scene.exposure = 1.3;
    scene.fog = Some(Fog::Exp2 { density: 0.08, color: srgb_color(0.5, 0.6, 0.8) });
    let mut settings = Bloom::default();
    settings.radius = 0.05;
    scene.bloom = Some(settings);
    scene.objects.push(glowing(
        "box",
        &[0.3, 0.3, 0.3],
        Mat4::from_translation(Vec3::new(1.0, 0.4, 0.5)),
        Vec3::splat(3.0),
    )?);
    scene.antialias = 2;
    scene.background = Some(Vec4::new(0.02, 0.03, 0.05, 1.0));
    Ok(scene)
}
