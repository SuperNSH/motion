use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{
    Assets, Camera, Environment, Image, Material, Object, Result, Scene, ToneMapping, parse_scene, primitive, render,
};

fn unlit(color: Vec3) -> Material {
    let mut m = Material::default();
    m.unlit = true;
    m.color = color.extend(1.0);
    m
}

fn cube(size: [f32; 3], pos: Vec3, color: Vec3) -> Result<Object> {
    Ok(Object::Mesh {
        mesh: Arc::new(primitive("box", &size)?),
        matrix: Mat4::from_translation(pos),
        material: unlit(color),
    })
}

fn reflector(width: f32, depth: f32, reflectivity: f32, fresnel: f32, roughness: f32) -> Object {
    Object::Reflector { width, depth, matrix: Mat4::IDENTITY, color: Vec3::ONE, reflectivity, fresnel, roughness }
}

fn base_scene(camera: Camera, objects: Vec<Object>) -> Scene {
    let mut scene = Scene::default();
    scene.camera = camera;
    scene.environment = Environment::None;
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
    scene.objects = objects;
    scene
}

fn orientation_camera() -> Camera {
    let mut cam = Camera::default();
    cam.position = Vec3::new(0.0, 1.6, 5.5);
    cam.target = Vec3::new(0.0, 0.0, 0.0);
    cam.fov_y_degrees = 45.0;
    cam
}

fn pixel(img: &Image, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]]
}

fn project_px(cam: &Camera, size: (u32, u32), p: Vec3) -> (u32, u32) {
    let view = Mat4::look_at_rh(cam.position, cam.target, cam.up);
    let proj = cam.projection(size.0 as f32 / size.1 as f32);
    let clip = proj * view * p.extend(1.0);
    let u = clip.x / clip.w * 0.5 + 0.5;
    let v = 0.5 - clip.y / clip.w * 0.5;
    ((u * size.0 as f32) as u32, (v * size.1 as f32) as u32)
}

fn orientation_objects(reflectivity: f32, fresnel: f32, roughness: f32) -> Result<Vec<Object>> {
    Ok(vec![
        cube([0.8, 0.6, 0.8], Vec3::new(-0.9, 1.4, 0.0), Vec3::new(1.0, 0.0, 0.0))?,
        cube([0.8, 0.6, 0.8], Vec3::new(-0.9, 0.4, 0.0), Vec3::new(0.0, 0.0, 1.0))?,
        cube([0.8, 1.2, 0.8], Vec3::new(0.9, 0.7, 0.0), Vec3::new(0.0, 1.0, 0.0))?,
        cube([0.8, 0.6, 0.8], Vec3::new(0.0, -0.8, 0.0), Vec3::new(1.0, 1.0, 0.0))?,
        reflector(8.0, 8.0, reflectivity, fresnel, roughness),
    ])
}

#[test]
fn reflection_flips_vertically_aligns_horizontally_and_clips_below_plane() -> Result<()> {
    let size = (160, 120);
    let cam = orientation_camera();
    let img = render(&base_scene(cam, orientation_objects(1.0, 0.0, 0.0)?), size.0, size.1, 1)?;

    let (rx, ry) = project_px(&cam, size, Vec3::new(-0.9, -1.4, 0.0));
    let (bx, by) = project_px(&cam, size, Vec3::new(-0.9, -0.4, 0.0));
    let (gx, gy) = project_px(&cam, size, Vec3::new(0.9, -0.7, 0.0));
    let (yx, yy) = project_px(&cam, size, Vec3::new(0.0, -0.8, 0.0));

    let red = pixel(&img, rx, ry);
    let blue = pixel(&img, bx, by);
    let green = pixel(&img, gx, gy);
    let under = pixel(&img, yx, yy);

    assert!(red[0] > 200 && red[1] < 30 && red[2] < 30, "reflected red top expected at ({rx},{ry}): {red:?}");
    assert!(blue[2] > 200 && blue[0] < 30 && blue[1] < 30, "reflected blue bottom expected at ({bx},{by}): {blue:?}");
    assert!(
        green[1] > 200 && green[0] < 30 && green[2] < 30,
        "reflected green right expected at ({gx},{gy}): {green:?}"
    );
    assert!(
        under[0] < 20 && under[1] < 20 && under[2] < 20,
        "yellow box below plane must be clipped at ({yx},{yy}): {under:?}"
    );
    Ok(())
}

#[test]
fn roughness_blurs_reflection_and_zero_reflectivity_hides_it() -> Result<()> {
    let size = (160, 120);
    let cam = orientation_camera();
    let sharp = render(&base_scene(cam, orientation_objects(1.0, 0.0, 0.0)?), size.0, size.1, 1)?;
    let rough = render(&base_scene(cam, orientation_objects(1.0, 0.0, 0.5)?), size.0, size.1, 1)?;
    let none = render(&base_scene(cam, orientation_objects(0.0, 0.5, 0.0)?), size.0, size.1, 1)?;
    let baseline = render(&base_scene(cam, orientation_objects(0.8, 0.0, 0.0)?[..4].to_vec()), size.0, size.1, 1)?;

    assert_eq!(none.rgba, baseline.rgba, "reflectivity=0 matches scene without reflector bit-identically");

    let max_grad = |img: &Image| -> u32 {
        let mut m = 0u32;
        for y in (size.1 * 6 / 10)..size.1 - 1 {
            for x in 10..size.0 - 10 {
                let a = pixel(img, x, y);
                let b = pixel(img, x + 1, y);
                m = m.max(u32::from(a[0].abs_diff(b[0])));
            }
        }
        m
    };
    let sharp_grad = max_grad(&sharp);
    let rough_grad = max_grad(&rough);
    assert!(
        rough_grad < sharp_grad / 2,
        "roughness 0.5 must soften sharp reflection edges: sharp={sharp_grad}, rough={rough_grad}"
    );
    Ok(())
}

#[test]
fn fresnel_boosts_reflection_at_grazing_angle() -> Result<()> {
    let size = (160, 120);
    let mut cam = Camera::default();
    cam.position = Vec3::new(0.0, 0.35, 5.0);
    cam.target = Vec3::new(0.0, 0.0, 0.0);
    let objs = |fresnel: f32| -> Result<Vec<Object>> {
        Ok(vec![
            cube([2.0, 2.0, 0.5], Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 1.0))?,
            reflector(12.0, 12.0, 0.5, fresnel, 0.0),
        ])
    };
    let flat = render(&base_scene(cam, objs(0.0)?), size.0, size.1, 1)?;
    let boost = render(&base_scene(cam, objs(1.0)?), size.0, size.1, 1)?;
    let (px, py) = project_px(&cam, size, Vec3::new(0.0, -0.5, 0.0));
    let flat_l = pixel(&flat, px, py)[0];
    let boost_l = pixel(&boost, px, py)[0];
    assert!(
        boost_l > flat_l + 20,
        "fresnel=1 must brighten grazing reflection at ({px},{py}): flat={flat_l}, boost={boost_l}"
    );
    Ok(())
}

#[test]
fn reflector_validation_errors_name_reflector3d() {
    let cam = orientation_camera();
    let bad = [
        Object::Reflector {
            width: 0.0,
            depth: 4.0,
            matrix: Mat4::IDENTITY,
            color: Vec3::ONE,
            reflectivity: 0.6,
            fresnel: 0.5,
            roughness: 0.0,
        },
        Object::Reflector {
            width: 4.0,
            depth: -1.0,
            matrix: Mat4::IDENTITY,
            color: Vec3::ONE,
            reflectivity: 0.6,
            fresnel: 0.5,
            roughness: 0.0,
        },
        Object::Reflector {
            width: 4.0,
            depth: 4.0,
            matrix: Mat4::IDENTITY,
            color: Vec3::new(-0.1, 1.0, 1.0),
            reflectivity: 0.6,
            fresnel: 0.5,
            roughness: 0.0,
        },
        Object::Reflector {
            width: 4.0,
            depth: 4.0,
            matrix: Mat4::IDENTITY,
            color: Vec3::ONE,
            reflectivity: 1.5,
            fresnel: 0.5,
            roughness: 0.0,
        },
        Object::Reflector {
            width: 4.0,
            depth: 4.0,
            matrix: Mat4::IDENTITY,
            color: Vec3::ONE,
            reflectivity: 0.6,
            fresnel: -0.1,
            roughness: 0.0,
        },
        Object::Reflector {
            width: 4.0,
            depth: 4.0,
            matrix: Mat4::IDENTITY,
            color: Vec3::ONE,
            reflectivity: 0.6,
            fresnel: 0.5,
            roughness: 2.0,
        },
        Object::Reflector {
            width: 4.0,
            depth: 4.0,
            matrix: Mat4::from_scale(Vec3::new(0.0, 1.0, 1.0)),
            color: Vec3::ONE,
            reflectivity: 0.6,
            fresnel: 0.5,
            roughness: 0.0,
        },
    ];
    for obj in bad {
        let err = render(&base_scene(cam, vec![obj]), 32, 32, 1).expect_err("bad reflector must fail");
        assert!(err.to_string().contains("Reflector3D"), "error must name Reflector3D: {err}");
    }

    struct NoAssets;
    impl Assets for NoAssets {
        fn texture(&mut self, _: &str) -> Result<Arc<supermotion_3d::Texture>> {
            Err(supermotion_3d::Error::new("none"))
        }
        fn model(&mut self, _: &str) -> Result<Arc<Vec<supermotion_3d::ModelPart>>> {
            Err(supermotion_3d::Error::new("none"))
        }
    }
    let json = r#"{
        "camera":{"position":[0,1,4],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100},
        "objects":[{"kind":"reflector","width":6,"depth":4,"color":[1,0.5,0.25],"reflectivity":0.7,"fresnel":0.3,"roughness":0.2}]
    }"#;
    let parsed = parse_scene(json, &mut NoAssets).expect("valid reflector json");
    let Object::Reflector { width, depth, reflectivity, fresnel, roughness, .. } = &parsed.objects[0] else {
        panic!("expected Object::Reflector");
    };
    assert_eq!((*width, *depth, *reflectivity, *fresnel, *roughness), (6.0, 4.0, 0.7, 0.3, 0.2));
}

#[test]
fn cpu_reflector_is_deterministic_across_worker_counts() -> Result<()> {
    let cam = orientation_camera();
    let scene = base_scene(cam, orientation_objects(0.7, 0.5, 0.3)?);
    let one = render(&scene, 160, 120, 1)?;
    let four = render(&scene, 160, 120, 4)?;
    assert_eq!(one.rgba, four.rgba, "CPU 1T == 4T");
    Ok(())
}
