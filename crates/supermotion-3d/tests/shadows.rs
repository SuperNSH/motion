use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};
use supermotion_3d::{
    Environment, Image, Light, LightKind, Material, Object, Result, Scene, ToneMapping, primitive, render,
};

const SIDE: u32 = 192;
const RED: Vec4 = Vec4::new(1.0, 0.0, 0.0, 1.0);
const BLUE: Vec4 = Vec4::new(0.0, 0.0, 1.0, 1.0);

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * image.width + x) * 4) as usize;
    [image.rgba[offset], image.rgba[offset + 1], image.rgba[offset + 2], image.rgba[offset + 3]]
}

fn floor_pixel(image: &Image, x: f32, z: f32) -> [u8; 4] {
    let view = Mat4::look_at_rh(Vec3::new(0.0, 7.0, 0.01), Vec3::ZERO, Vec3::Y);
    let clip = Mat4::perspective_rh(45.0_f32.to_radians(), 1.0, 0.1, 100.0) * view * Vec4::new(x, 0.0, z, 1.0);
    let ndc = clip.truncate() / clip.w;
    pixel(image, ((ndc.x * 0.5 + 0.5) * SIDE as f32) as u32, ((0.5 - ndc.y * 0.5) * SIDE as f32) as u32)
}

fn mesh(geometry: &str, args: &[f32], matrix: Mat4, color: Vec4) -> Result<Object> {
    let mut material = Material::default();
    material.color = color;
    Ok(Object::Mesh { mesh: Arc::new(primitive(geometry, args)?), matrix, material })
}

fn floor() -> Result<Object> {
    mesh("box", &[12.0, 0.1, 12.0], Mat4::from_translation(Vec3::new(0.0, -0.05, 0.0)), Vec4::ONE)
}

fn pillar() -> Result<Object> {
    mesh("box", &[0.3, 2.0, 0.3], Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)), RED)
}

fn stage(lights: Vec<Light>, objects: Vec<Object>) -> Scene {
    let mut scene = Scene::default();
    scene.environment = Environment::None;
    scene.tone_mapping = ToneMapping::Linear;
    scene.antialias = 1;
    scene.shadows = true;
    scene.camera.position = Vec3::new(0.0, 7.0, 0.01);
    scene.camera.target = Vec3::ZERO;
    scene.lights = lights;
    scene.objects = objects;
    scene
}

fn light(kind: LightKind, position: Vec3, intensity: f32) -> Light {
    let mut light = Light::default();
    light.kind = kind;
    light.position = position;
    light.intensity = intensity;
    light
}

fn sun(position: Vec3) -> Light {
    light(LightKind::Directional, position, 1.2)
}

fn ambient() -> Light {
    light(LightKind::Ambient, Vec3::ZERO, 0.3)
}

fn opted_out(mut light: Light) -> Light {
    light.cast_shadow = false;
    light
}

fn catcher_material(opacity: f32) -> Material {
    let mut material = Material::default();
    material.shadow_catcher = Some(opacity);
    material.cast_shadow = false;
    material
}

fn paint(scene: &Scene) -> Result<Image> {
    render(scene, SIDE, SIDE, 2)
}

fn shadow_mask(lit: &Image, shadowed: &Image) -> Vec<(u32, u32)> {
    let mut mask = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (lit, dark) = (pixel(lit, x, y), pixel(shadowed, x, y));
            let is_floor = |p: [u8; 4]| p[0] > 100 && p[1] > 100 && p[0].abs_diff(p[1]) < 30;
            if is_floor(lit) && i32::from(lit[0]) - i32::from(dark[0]) > 20 {
                mask.push((x, y));
            }
        }
    }
    mask
}

fn overlap(a: &[(u32, u32)], b: &[(u32, u32)]) -> usize {
    a.iter().filter(|p| b.contains(p)).count()
}

#[test]
fn two_directional_lights_cast_two_shadows_at_different_angles() -> Result<()> {
    let (a, b) = (sun(Vec3::new(3.0, 5.0, 0.0)), sun(Vec3::new(0.0, 5.0, 3.0)));
    let objects = vec![floor()?, pillar()?];
    let shadows_of = |lights: Vec<Light>| -> Result<Vec<(u32, u32)>> {
        let mut unshadowed = stage(lights.clone(), objects.clone());
        unshadowed.shadows = false;
        Ok(shadow_mask(&paint(&unshadowed)?, &paint(&stage(lights, objects.clone()))?))
    };
    let only_a = shadows_of(vec![a])?;
    let only_b = shadows_of(vec![b])?;
    let both = shadows_of(vec![a, b])?;
    let opt_out = vec![a, b];
    let opt_out: Vec<Light> = opt_out.into_iter().map(opted_out).collect();
    let none = shadows_of(opt_out)?;
    assert!(only_a.len() > 40 && only_b.len() > 40, "each sun casts a shadow: {} {}", only_a.len(), only_b.len());
    assert!(
        overlap(&only_a, &only_b) * 5 < only_a.len(),
        "the two shadows fall at different angles: {} shared pixels",
        overlap(&only_a, &only_b)
    );
    let missing = only_a.iter().chain(&only_b).filter(|p| !both.contains(p)).count();
    assert!(missing * 50 < both.len(), "with both suns every shadow is present: {missing} missing of {}", both.len());
    assert!(none.is_empty(), "castShadow false on every light casts nothing");
    Ok(())
}

#[test]
fn a_spot_light_casts_a_shadow_clipped_to_its_cone() -> Result<()> {
    let spot = light(LightKind::Spot { cone_degrees: 20.0 }, Vec3::new(0.0, 4.0, 0.0), 40.0);
    let beside_cone = mesh("box", &[0.6, 0.6, 0.6], Mat4::from_translation(Vec3::new(2.4, 0.3, 0.0)), BLUE)?;
    let objects = vec![floor()?, pillar()?, beside_cone];
    let shadowed = stage(vec![spot, ambient()], objects.clone());
    let mut lit = shadowed.clone();
    lit.shadows = false;
    let mut base = lit.clone();
    base.lights.retain(|light| light.kind == LightKind::Ambient);
    let (shadowed, lit, base) = (paint(&shadowed)?, paint(&lit)?, paint(&base)?);
    let at = |x: f32, z: f32| {
        let (s, l, b) = (floor_pixel(&shadowed, x, z), floor_pixel(&lit, x, z), floor_pixel(&base, x, z));
        [i32::from(s[0]), i32::from(l[0]), i32::from(b[0])]
    };
    let inside = at(0.9, 0.0);
    let shadow = at(0.22, 0.0);
    let outside = at(0.0, 2.6);
    assert!(inside[1] - inside[2] > 60, "the cone lights the floor beside the pillar: {inside:?}");
    assert_eq!(inside[1], inside[0], "nothing blocks the lit floor");
    assert!(
        shadow[1] - shadow[0] > (shadow[1] - shadow[2]) / 2,
        "the pillar's shadow darkens the floor inside the cone: {shadow:?}"
    );
    assert!(outside[1] - outside[2] < 8, "outside the cone the floor gets no spot light: {outside:?}");
    assert_eq!(outside[0], outside[1], "and so no shadow");
    Ok(())
}

#[test]
fn a_point_light_shadows_occluders_on_opposite_sides() -> Result<()> {
    let point = light(LightKind::Point, Vec3::new(0.0, 1.5, 0.0), 12.0);
    let block =
        |x: f32, color: Vec4| mesh("box", &[0.6, 0.6, 0.6], Mat4::from_translation(Vec3::new(x, 0.3, 0.0)), color);
    let objects = vec![floor()?, block(1.5, RED)?, block(-1.5, BLUE)?];
    let shadowed = stage(vec![point, ambient()], objects);
    let mut lit = shadowed.clone();
    lit.shadows = false;
    let mut base = lit.clone();
    base.lights.retain(|light| light.kind == LightKind::Ambient);
    let (shadowed, lit, base) = (paint(&shadowed)?, paint(&lit)?, paint(&base)?);
    let blocked = |x: f32, z: f32| {
        let (s, l, b) = (floor_pixel(&shadowed, x, z), floor_pixel(&lit, x, z), floor_pixel(&base, x, z));
        (i32::from(l[0]) - i32::from(s[0]), i32::from(l[0]) - i32::from(b[0]))
    };
    for x in [2.4, -2.4] {
        let (dark, light) = blocked(x, 0.0);
        assert!(light > 40 && dark * 2 > light, "the box at {x} shadows the floor beyond it: dark {dark} of {light}");
    }
    for z in [2.4, -2.4] {
        let (dark, light) = blocked(0.0, z);
        assert!(light > 40 && dark < 8, "the floor beside the boxes stays lit: dark {dark} of {light}");
    }
    Ok(())
}

#[test]
fn cast_shadow_false_switches_one_lights_shadow_off() -> Result<()> {
    let (a, b) = (sun(Vec3::new(3.0, 5.0, 0.0)), sun(Vec3::new(0.0, 5.0, 3.0)));
    let objects = vec![floor()?, pillar()?];
    let masks = |lights: Vec<Light>| -> Result<(Vec<(u32, u32)>, Image)> {
        let mut unshadowed = stage(lights.clone(), objects.clone());
        unshadowed.shadows = false;
        let lit = paint(&unshadowed)?;
        Ok((shadow_mask(&lit, &paint(&stage(lights, objects.clone()))?), lit))
    };
    let (only_a, _) = masks(vec![a])?;
    let (both, _) = masks(vec![a, b])?;
    let (a_with_opt_out, _) = masks(vec![a, opted_out(b)])?;
    assert!(overlap(&only_a, &both) < both.len() * 4 / 5, "two suns cast more than one: {}", both.len());
    assert!(
        overlap(&only_a, &a_with_opt_out) * 100 >= a_with_opt_out.len() * 95,
        "opting the second sun out leaves only the first shadow"
    );
    let mut opt_out = stage(vec![opted_out(a), opted_out(b)], objects.clone());
    let shadows_off = paint(&opt_out)?;
    opt_out.shadows = false;
    assert_eq!(shadows_off.rgba, paint(&opt_out)?.rgba, "no casting light is the same as shadows off");
    Ok(())
}

#[test]
fn the_shadow_catcher_captures_shadows_from_every_light() -> Result<()> {
    let (a, b) = (sun(Vec3::new(3.0, 5.0, 0.0)), sun(Vec3::new(0.0, 5.0, 3.0)));
    let catcher = Object::Mesh {
        mesh: Arc::new(primitive("plane", &[12.0, 12.0])?),
        matrix: Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        material: catcher_material(0.8),
    };
    let mut scene = stage(vec![a, b], vec![catcher, pillar()?]);
    let both = paint(&scene)?;
    let at = |image: &Image, x: f32, z: f32| floor_pixel(image, x, z)[3];
    assert!(at(&both, -1.2, 0.0) > 150, "the first sun's shadow is on the catcher");
    assert!(at(&both, 0.0, -1.2) > 150, "the second sun's shadow is on the catcher");
    assert_eq!(at(&both, 1.2, 0.0), 0, "the lit catcher is clear");
    scene.lights = vec![a];
    let only_a = paint(&scene)?;
    assert!(at(&only_a, -1.2, 0.0) > 150 && at(&only_a, 0.0, -1.2) == 0, "one sun leaves one shadow");
    Ok(())
}

#[test]
fn shadows_from_many_lights_paint_the_same_bytes_from_any_thread_count() -> Result<()> {
    let mut spot = light(LightKind::Spot { cone_degrees: 25.0 }, Vec3::new(0.0, 4.0, 0.0), 30.0);
    spot.shadow_map_size = Some(256);
    let mut point = light(LightKind::Point, Vec3::new(0.0, 1.5, 0.0), 12.0);
    point.shadow_softness = 2.0;
    let mut second = sun(Vec3::new(0.0, 5.0, 3.0));
    second.shadow_map_size = Some(512);
    let scene = stage(
        vec![sun(Vec3::new(3.0, 5.0, 0.0)), second, spot, point, ambient()],
        vec![
            floor()?,
            pillar()?,
            mesh("box", &[0.6, 0.6, 0.6], Mat4::from_translation(Vec3::new(1.5, 0.3, 0.0)), RED)?,
            mesh("box", &[0.6, 0.6, 0.6], Mat4::from_translation(Vec3::new(-1.5, 0.3, 0.0)), BLUE)?,
        ],
    );
    let one = render(&scene, SIDE, SIDE, 1)?;
    assert_eq!(one.rgba, render(&scene, SIDE, SIDE, 4)?.rgba);
    assert_eq!(one.rgba, render(&scene, SIDE, SIDE, 8)?.rgba);
    assert!(one.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count() > SIDE as usize * SIDE as usize / 2);
    Ok(())
}

#[test]
fn a_shadow_light_without_a_direction_or_beyond_the_layer_cap_fails_naming_it() {
    let mut blind = sun(Vec3::ZERO);
    blind.target = Vec3::ZERO;
    let error = paint(&stage(vec![blind], vec![floor().expect("floor"), pillar().expect("pillar")]))
        .err()
        .map(|error| error.message().to_owned())
        .unwrap_or_default();
    assert!(
        error.starts_with("Scene3D: light 0 (directional) casts a shadow but its position and target coincide"),
        "{error}"
    );
    blind.cast_shadow = false;
    assert!(paint(&stage(vec![blind], vec![floor().expect("floor")])).is_ok(), "an opted-out light needs no direction");
    let points: Vec<Light> =
        (0..5).map(|index| light(LightKind::Point, Vec3::new(index as f32, 1.5, 0.0), 1.0)).collect();
    let error = paint(&stage(points, vec![floor().expect("floor"), pillar().expect("pillar")]))
        .err()
        .map(|error| error.message().to_owned())
        .unwrap_or_default();
    assert!(error.contains("more than 24 shadow maps") && error.contains("light 4 (point)"), "{error}");
}

#[test]
fn lights_of_different_map_sizes_all_cast_shadows() -> Result<()> {
    let mut small = sun(Vec3::new(0.0, 5.0, 3.0));
    small.shadow_map_size = Some(256);
    small.shadow_softness = 2.0;
    let objects = vec![floor()?, pillar()?];
    let mut unshadowed = stage(vec![sun(Vec3::new(3.0, 5.0, 0.0)), small], objects.clone());
    unshadowed.shadows = false;
    let mask = shadow_mask(&paint(&unshadowed)?, &paint(&stage(unshadowed.lights.clone(), objects))?);
    let toward_minus_z = mask.iter().filter(|(_, y)| y + 24 < SIDE / 2).count();
    assert!(toward_minus_z > 20, "the 256px sun casts its shadow toward -z: {toward_minus_z} pixels");
    let toward_minus_x = mask.iter().filter(|(x, _)| x + 24 < SIDE / 2).count();
    assert!(toward_minus_x > 40, "the 2048px sun casts its shadow toward -x: {toward_minus_x} pixels");
    Ok(())
}
