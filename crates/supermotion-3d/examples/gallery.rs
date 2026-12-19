use std::io::BufWriter;
use std::time::Instant;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{Camera, Environment, Light, LightKind, Material, Object, Scene, primitive, render, srgb_color};

fn surface(srgb: [f32; 3], metalness: f32, roughness: f32) -> Material {
    let mut material = Material::default();
    let linear = srgb_color(srgb[0], srgb[1], srgb[2]);
    material.color = linear.extend(1.0);
    material.metalness = metalness;
    material.roughness = roughness;
    material
}

fn place(geometry: &str, args: &[f32], matrix: Mat4, material: Material) -> Result<Object, supermotion_3d::Error> {
    Ok(Object::Mesh { mesh: std::sync::Arc::new(primitive(geometry, args)?), matrix, material })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).unwrap_or_else(|| "product.png".to_owned());
    let (width, height) = (1920, 1080);
    let mut scene = Scene::default();
    let mut camera = Camera::default();
    camera.position = Vec3::new(0.0, 0.9, 4.6);
    camera.target = Vec3::new(0.0, -0.15, 0.0);
    camera.fov_y_degrees = 34.0;
    scene.camera = camera;
    scene.environment = Environment::Studio;
    scene.shadows = true;
    scene.antialias = 2;
    scene.background = Some(Vec4::new(0.012, 0.013, 0.016, 1.0));
    let mut sun = Light::default();
    sun.kind = LightKind::Directional;
    sun.color = Vec3::new(1.0, 0.97, 0.92);
    sun.intensity = 2.2;
    sun.position = Vec3::new(3.0, 5.0, 3.5);
    let mut ambient = Light::default();
    ambient.kind = LightKind::Ambient;
    ambient.intensity = 0.06;
    scene.lights = vec![sun, ambient];
    let floor = Mat4::from_translation(Vec3::new(0.0, -0.9, 0.0)) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    scene.objects = vec![
        place("plane", &[30.0, 30.0], floor, surface([0.93, 0.93, 0.92], 0.0, 0.85))?,
        place(
            "roundedBox",
            &[1.3, 1.3, 1.3, 0.22],
            Mat4::from_rotation_y(0.5),
            surface([0.86, 0.88, 0.92], 1.0, 0.22),
        )?,
        place(
            "sphere",
            &[0.5],
            Mat4::from_translation(Vec3::new(-1.35, -0.4, 0.7)),
            surface([0.85, 0.12, 0.10], 0.0, 0.3),
        )?,
        place(
            "torus",
            &[0.42, 0.14],
            Mat4::from_translation(Vec3::new(1.3, -0.34, 0.6)) * Mat4::from_rotation_x(1.2),
            surface([1.0, 0.77, 0.34], 1.0, 0.2),
        )?,
        place(
            "icosahedron",
            &[0.32, 0.0],
            Mat4::from_translation(Vec3::new(0.25, -0.5, 1.2)),
            surface([0.2, 0.45, 0.9], 0.0, 0.45),
        )?,
    ];
    let start = Instant::now();
    let image = render(&scene, width, height, 0)?;
    println!("rendered {width}x{height} with {} objects in {:?}", scene.objects.len(), start.elapsed());
    let file = std::fs::File::create(&out)?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&image.rgba)?;
    println!("wrote {out}");
    Ok(())
}
