use std::sync::Arc;

use base64::Engine as _;
use glam::{Mat4, Vec2, Vec3, Vec4};
use serde_json::{Map, Value};

use crate::cache::MeshKey;
use crate::error::{Error, Result};
use crate::extrude;
use crate::geometry;
use crate::gltf_model;
use crate::scene::{
    Bloom, Camera, Environment, Fog, Light, LightKind, Material, Mesh, Object, Scene, Texture, ToneMapping,
    check_transform, srgb_color,
};
use crate::text3d::{self, FontBook, Text3DOptions, TextAlign};

pub struct ModelPart {
    pub mesh: Arc<Mesh>,
    pub material: Material,
    pub matrix: Mat4,
}

pub trait Assets {
    fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>>;
    fn texture(&mut self, src: &str) -> Result<Arc<Texture>>;
    fn font(&mut self, src: &str) -> Result<Vec<u8>> {
        std::fs::read(src).map_err(|error| Error::new(format!("reading font {src}: {error}")))
    }
    fn outline(&mut self, id: &str) -> Result<Arc<[Vec<Vec2>]>> {
        Err(Error::new(format!("the outline {id} was not stored")))
    }
    fn mesh(&mut self, _key: MeshKey, build: &mut dyn FnMut() -> Result<Mesh>) -> Result<Arc<Mesh>> {
        build().map(Arc::new)
    }
}

pub fn parse_scene(json: &str, assets: &mut dyn Assets) -> Result<Scene> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| Error::new(format!("a scene is not JSON: {error}")))?;
    let root = object(&root, "scene").map_err(scene_error)?;
    let mut scene = Scene {
        camera: field(root, "camera", "scene").and_then(camera).map_err(scene_error)?,
        background: background(root.get("background")).map_err(scene_error)?,
        environment: environment(root.get("environment")).map_err(scene_error)?,
        shadows: flag(root.get("shadows"), "shadows", false).map_err(scene_error)?,
        antialias: antialias(root.get("antialias")).map_err(scene_error)?,
        tone_mapping: tone_mapping(root.get("toneMapping")).map_err(scene_error)?,
        exposure: match root.get("exposure") {
            None | Some(Value::Null) => 1.0,
            value => positive(value, "exposure").map_err(scene_error)?,
        },
        fog: fog(root.get("fog")).map_err(scene_error)?,
        bloom: bloom(root.get("bloom")).map_err(scene_error)?,
        ..Scene::default()
    };
    if let Some(lights) = root.get("lights").and_then(Value::as_array) {
        scene.lights = lights
            .iter()
            .map(|value| light(value).map_err(|error| Error::new(format!("Light: {}", error.message()))))
            .collect::<Result<_>>()?;
    }
    if let Some(objects) = root.get("objects").and_then(Value::as_array) {
        scene.objects.reserve(objects.len());
        for (index, value) in objects.iter().enumerate() {
            drawables(value, index, assets, &mut scene.objects)?;
        }
    }
    Ok(scene)
}

fn scene_error(error: Error) -> Error {
    Error::new(format!("Scene3D: {}", error.message()))
}

fn drawables(value: &Value, index: usize, assets: &mut dyn Assets, out: &mut Vec<Object>) -> Result<()> {
    let fields = object(value, "object")?;
    let component = text(fields.get("component"), "object component")?;
    let fail = |error: Error| Error::new(format!("{component}: {}", error.message()));
    let cast = flag(fields.get("castShadow"), "castShadow", true).map_err(fail)?;
    let receive = flag(fields.get("receiveShadow"), "receiveShadow", true).map_err(fail)?;
    let start = out.len();
    shapes(fields, component, index, assets, out)?;
    for object in &mut out[start..] {
        if let Object::Mesh { material, .. } = object {
            material.cast_shadow &= cast;
            material.receive_shadow &= receive;
        }
    }
    Ok(())
}

fn shapes(
    fields: &Map<String, Value>,
    component: &str,
    index: usize,
    assets: &mut dyn Assets,
    out: &mut Vec<Object>,
) -> Result<()> {
    let fail = |error: Error| Error::new(format!("{component}: {}", error.message()));
    let matrix = matrix(fields.get("matrix")).map_err(fail)?;
    check_transform(&matrix).map_err(fail)?;
    match text(fields.get("kind"), "object kind").map_err(fail)? {
        "mesh" => {
            let geometry_name = text(fields.get("geometry"), "geometry").map_err(fail)?;
            let mut stack_args = [0.0f32; 8];
            let heap_args: Vec<f32>;
            let args: &[f32] = match fields.get("args") {
                None | Some(Value::Null) => &[],
                Some(value) => {
                    let array = value
                        .as_array()
                        .ok_or_else(|| fail(Error::new("geometry args must be an array of numbers")))?;
                    if array.len() <= stack_args.len() {
                        for (dst, item) in stack_args.iter_mut().zip(array) {
                            *dst = number(Some(item), "geometry args").map_err(fail)?;
                        }
                        &stack_args[..array.len()]
                    } else {
                        heap_args = numbers(Some(value), "geometry args").map_err(fail)?;
                        &heap_args
                    }
                }
            };
            let key = MeshKey::primitive(geometry_name, args);
            let mesh = assets.mesh(key, &mut || geometry::primitive(geometry_name, args)).map_err(fail)?;
            out.push(Object::Mesh { mesh, matrix, material: material(fields.get("material"), assets).map_err(fail)? });
            Ok(())
        }
        "model" => {
            let src = text(fields.get("src"), "model src").map_err(fail)?;
            let parts = assets.model(src).map_err(fail)?;
            let override_material = match fields.get("material") {
                None | Some(Value::Null) => None,
                Some(_) => Some(material(fields.get("material"), assets).map_err(fail)?),
            };
            out.reserve(parts.len());
            for part in parts.iter() {
                out.push(Object::Mesh {
                    mesh: part.mesh.clone(),
                    matrix: matrix * part.matrix,
                    material: override_material.clone().unwrap_or_else(|| part.material.clone()),
                });
            }
            Ok(())
        }
        "extrude" => {
            let depth = positive(fields.get("depth"), "extrude depth").map_err(fail)?;
            let contours: Arc<[Vec<Vec2>]> = match fields.get("outline").filter(|value| !value.is_null()) {
                Some(id) => assets.outline(text(Some(id), "extrude outline").map_err(fail)?).map_err(fail)?,
                None => outlines(fields.get("contours"), "extrude contours").map_err(fail)?.into(),
            };
            let mesh = extruded(&contours, depth, assets).map_err(fail)?;
            let material = material(fields.get("material"), assets).map_err(fail)?;
            out.push(Object::Mesh { mesh, matrix, material });
            Ok(())
        }
        "surface" => {
            let columns = count(fields.get("columns"), "surface columns").map_err(fail)?;
            let rows = count(fields.get("rows"), "surface rows").map_err(fail)?;
            let points = points(fields.get("points"), "surface points").map_err(fail)?;
            let colors = match text(fields.get("colorBy"), "colorBy").map_err(fail)? {
                "none" => None,
                "height" => Some(height_colors(&points)),
                other => {
                    return Err(fail(Error::new(format!("colorBy must be \"none\" or \"height\", not \"{other}\""))));
                }
            };
            let mut material = material(fields.get("material"), assets).map_err(fail)?;
            material.double_sided = true;
            let mesh = geometry::surface(columns, rows, &points, colors).map_err(fail)?;
            out.push(Object::Mesh { mesh: Arc::new(mesh), matrix, material });
            Ok(())
        }
        "line" => {
            let points = points(fields.get("points"), "line points").map_err(fail)?;
            if points.len() < 2 {
                return Err(fail(Error::new("line points need at least two points")));
            }
            let width = positive(fields.get("width"), "line width").map_err(fail)?;
            let color = color4(fields.get("color"), "line color").map_err(fail)?;
            out.push(Object::Line { points, width, color, matrix });
            Ok(())
        }
        "text" => {
            let content = text(fields.get("text"), "text").map_err(fail)?;
            let options = text_options(fields, assets).map_err(fail)?;
            let contours = text3d::text_contours(content, &options.0, &options.1).map_err(fail)?;
            if contours.is_empty() {
                return Ok(());
            }
            let mesh = extruded(&contours, options.0.depth, assets).map_err(fail)?;
            let material = material(fields.get("material"), assets).map_err(fail)?;
            out.push(Object::Mesh { mesh, matrix, material });
            Ok(())
        }
        other => Err(fail(Error::new(format!("unknown object kind \"{other}\" at object {index}")))),
    }
}

fn extruded(contours: &[Vec<Vec2>], depth: f32, assets: &mut dyn Assets) -> Result<Arc<Mesh>> {
    assets.mesh(MeshKey::extrusion(contours, depth), &mut || extrude::extrusion(contours, depth))
}

fn height_colors(points: &[Vec3]) -> Vec<Vec4> {
    let (low, high) =
        points.iter().fold((f32::MAX, f32::MIN), |(low, high), point| (low.min(point.y), high.max(point.y)));
    let span = (high - low).max(1e-6);
    let stops = [srgb_color(0.10, 0.16, 0.42), srgb_color(0.20, 0.66, 0.92), srgb_color(1.0, 0.88, 0.55)];
    points
        .iter()
        .map(|point| {
            let scaled = ((point.y - low) / span).clamp(0.0, 1.0) * 2.0;
            let (from, to, local) =
                if scaled < 1.0 { (stops[0], stops[1], scaled) } else { (stops[1], stops[2], scaled - 1.0) };
            from.lerp(to, local).extend(1.0)
        })
        .collect()
}

fn camera(value: &Value) -> Result<Camera> {
    let fields = object(value, "camera")?;
    let camera = Camera {
        position: vec3(fields.get("position"), "camera position")?,
        target: vec3(fields.get("target"), "camera target")?,
        up: vec3(fields.get("up"), "camera up")?,
        fov_y_degrees: number(fields.get("fov"), "camera fov")?,
        near: positive(fields.get("near"), "camera near")?,
        far: positive(fields.get("far"), "camera far")?,
    };
    if !(camera.fov_y_degrees > 0.0 && camera.fov_y_degrees < 180.0) {
        return Err(Error::new(format!("camera fov must be between 0 and 180 degrees, not {}", camera.fov_y_degrees)));
    }
    if camera.far <= camera.near {
        return Err(Error::new(format!("camera far {} must be past its near {}", camera.far, camera.near)));
    }
    if camera.up.length_squared() <= 0.0 || (camera.target - camera.position).length_squared() <= 0.0 {
        return Err(Error::new("camera position, target and up must not coincide"));
    }
    Ok(camera)
}

fn light(value: &Value) -> Result<Light> {
    let fields = object(value, "light")?;
    let kind = match text(fields.get("type"), "light type")? {
        "directional" => LightKind::Directional,
        "point" => LightKind::Point,
        "spot" => LightKind::Spot { cone_degrees: number(fields.get("cone"), "light cone")?.clamp(1.0, 89.0) },
        "ambient" => LightKind::Ambient,
        other => return Err(Error::new(format!("unknown light type \"{other}\""))),
    };
    let color = color3(fields.get("color"), "light color")?;
    let intensity = positive_or_zero(fields.get("intensity"), "light intensity")?;
    Ok(Light {
        kind,
        color,
        intensity,
        position: vec3(fields.get("position"), "light position")?,
        target: vec3(fields.get("target"), "light target")?,
    })
}

fn material(value: Option<&Value>, assets: &mut dyn Assets) -> Result<Material> {
    let mut material = Material::default();
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(material);
    };
    let fields = object(value, "material")?;
    let base = match fields.get("color") {
        None | Some(Value::Null) => Vec4::ONE,
        Some(_) => color4(fields.get("color"), "material color")?,
    };
    let opacity = match fields.get("opacity") {
        None | Some(Value::Null) => 1.0,
        Some(_) => unit(fields.get("opacity"), "material opacity")?,
    };
    material.color = Vec4::new(base.x, base.y, base.z, base.w * opacity);
    material.metalness = unit_or(fields.get("metalness"), "material metalness", 0.0)?;
    material.roughness = unit_or(fields.get("roughness"), "material roughness", 0.5)?.max(0.04);
    material.emissive = match fields.get("emissive") {
        None | Some(Value::Null) => Vec3::ZERO,
        Some(_) => color3(fields.get("emissive"), "material emissive")?,
    };
    if let Some(value) = fields.get("emissiveIntensity").filter(|value| !value.is_null()) {
        material.emissive *= positive_or_zero(Some(value), "material emissiveIntensity")?;
    }
    if let Some(value) = fields.get("shadowCatcher").filter(|value| !value.is_null()) {
        material.shadow_catcher = Some(unit(Some(value), "material shadowCatcher")?);
    }
    if let Some(value) = fields.get("clearcoat").filter(|value| !value.is_null()) {
        material.clearcoat = unit(Some(value), "material clearcoat")?;
    }
    if let Some(value) = fields.get("clearcoatRoughness").filter(|value| !value.is_null()) {
        material.clearcoat_roughness = unit(Some(value), "material clearcoatRoughness")?;
    }
    material.wireframe = flag(fields.get("wireframe"), "material wireframe", false)?;
    material.flat_shading = flag(fields.get("flatShading"), "material flatShading", false)?;
    material.double_sided = flag(fields.get("doubleSided"), "material doubleSided", false)?;
    if let Some(src) = fields.get("map").and_then(Value::as_str) {
        let texture = if src.starts_with("data:") {
            let bytes = gltf_model::decode_data_uri(src)?;
            Arc::new(Texture::from_encoded(&bytes)?)
        } else {
            assets.texture(src)?
        };
        material.texture = Some(texture);
    }
    Ok(material)
}

fn text_options(fields: &Map<String, Value>, assets: &mut dyn Assets) -> Result<(Text3DOptions, FontBook)> {
    let mut book = FontBook::new();
    let mut registered_family = None;
    if let Some(value) = fields.get("fontPath").or_else(|| fields.get("fontSrc")).filter(|v| !v.is_null()) {
        let src = text(Some(value), "text fontPath")?;
        let bytes = assets.font(src)?;
        registered_family = Some(book.register_bytes(bytes)?);
    }
    if let Some(value) = fields.get("fontData").filter(|v| !v.is_null()) {
        let encoded = text(Some(value), "text fontData")?;
        let bytes = if encoded.starts_with("data:") {
            gltf_model::decode_data_uri(encoded)?
        } else {
            let compact: String = encoded.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(compact.as_bytes())
                .map_err(|error| Error::new(format!("text fontData has invalid base64: {error}")))?
        };
        registered_family = Some(book.register_bytes(bytes)?);
    }

    let defaults = Text3DOptions::default();
    let size = match fields.get("size") {
        None | Some(Value::Null) => defaults.size,
        Some(value) => positive(Some(value), "text size")?,
    };
    let depth = match fields.get("depth") {
        None | Some(Value::Null) => defaults.depth,
        Some(value) => positive(Some(value), "text depth")?,
    };
    let line_height = match fields.get("lineHeight") {
        None | Some(Value::Null) => defaults.line_height,
        Some(value) => positive(Some(value), "text lineHeight")?,
    };
    let align = match fields.get("align") {
        None | Some(Value::Null) => defaults.align,
        Some(value) => match text(Some(value), "text align")? {
            "left" => TextAlign::Left,
            "center" => TextAlign::Center,
            "right" => TextAlign::Right,
            other => return Err(Error::new(format!("text align must be left, center or right, not \"{other}\""))),
        },
    };
    let font_weight = match fields.get("fontWeight") {
        None | Some(Value::Null) => defaults.font_weight,
        Some(value) => match value.as_u64().and_then(|w| u16::try_from(w).ok()) {
            Some(weight @ 1..=1000) => weight,
            _ => return Err(Error::new(format!("text fontWeight must be from 1 to 1000, not {value}"))),
        },
    };
    let font_family = match fields.get("fontFamily").or_else(|| fields.get("font")) {
        None | Some(Value::Null) => registered_family.unwrap_or(defaults.font_family),
        Some(value) => text(Some(value), "text fontFamily")?.to_owned(),
    };

    let options = Text3DOptions { size, depth, line_height, align, font_family, font_weight };
    Ok((options, book))
}

fn background(value: Option<&Value>) -> Result<Option<Vec4>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(_) => color4(value, "background").map(Some),
    }
}

fn environment(value: Option<&Value>) -> Result<Environment> {
    match value.and_then(Value::as_str).unwrap_or("studio") {
        "studio" => Ok(Environment::Studio),
        "sunset" => Ok(Environment::Sunset),
        "night" => Ok(Environment::Night),
        "none" => Ok(Environment::None),
        other => Err(Error::new(format!("environment must be studio, sunset, night or none, not \"{other}\""))),
    }
}

fn tone_mapping(value: Option<&Value>) -> Result<ToneMapping> {
    match value.and_then(Value::as_str).unwrap_or("aces") {
        "aces" => Ok(ToneMapping::Aces),
        "neutral" => Ok(ToneMapping::Neutral),
        "linear" => Ok(ToneMapping::Linear),
        other => Err(Error::new(format!("toneMapping must be aces, neutral or linear, not \"{other}\""))),
    }
}

fn fog(value: Option<&Value>) -> Result<Option<Fog>> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let fields = object(value, "fog")?;
    let color = match fields.get("color") {
        None | Some(Value::Null) => Vec3::ONE,
        Some(_) => color3(fields.get("color"), "fog color")?,
    };
    match text(fields.get("type"), "fog type")? {
        "linear" => {
            let near = positive_or_zero(fields.get("near"), "fog near")?;
            let far = positive(fields.get("far"), "fog far")?;
            if far <= near {
                return Err(Error::new(format!("fog far {far} must be past its near {near}")));
            }
            Ok(Some(Fog::Linear { near, far, color }))
        }
        "exp2" => Ok(Some(Fog::Exp2 { density: positive(fields.get("density"), "fog density")?, color })),
        other => Err(Error::new(format!("fog type must be linear or exp2, not \"{other}\""))),
    }
}

fn bloom(value: Option<&Value>) -> Result<Option<Bloom>> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let fields = object(value, "bloom")?;
    let mut bloom = Bloom::default();
    if let Some(value) = fields.get("threshold").filter(|value| !value.is_null()) {
        bloom.threshold = positive_or_zero(Some(value), "bloom threshold")?;
    }
    if let Some(value) = fields.get("intensity").filter(|value| !value.is_null()) {
        bloom.intensity = positive_or_zero(Some(value), "bloom intensity")?;
    }
    if let Some(value) = fields.get("radius").filter(|value| !value.is_null()) {
        bloom.radius = unit(Some(value), "bloom radius")?;
    }
    Ok(Some(bloom))
}

fn antialias(value: Option<&Value>) -> Result<u32> {
    match value.and_then(Value::as_u64).unwrap_or(2) {
        samples @ (1 | 2 | 4) => Ok(samples as u32),
        other => Err(Error::new(format!("antialias must be 1, 2 or 4, not {other}"))),
    }
}

fn matrix(value: Option<&Value>) -> Result<Mat4> {
    let array = value.and_then(Value::as_array).ok_or_else(|| Error::new("matrix must be an array of numbers"))?;
    if array.len() != 16 {
        for item in array {
            number(Some(item), "matrix")?;
        }
        return Err(Error::new(format!("a matrix needs 16 numbers, not {}", array.len())));
    }
    let mut columns = [0.0f32; 16];
    for (dst, item) in columns.iter_mut().zip(array) {
        *dst = number(Some(item), "matrix")?;
    }
    Ok(Mat4::from_cols_array(&columns))
}

fn outlines(value: Option<&Value>, what: &str) -> Result<Vec<Vec<Vec2>>> {
    let contours =
        value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array of contours")))?;
    contours
        .iter()
        .map(|contour| {
            let values = numbers(Some(contour), what)?;
            if !values.len().is_multiple_of(2) {
                return Err(Error::new(format!("{what} need two numbers per point, not {}", values.len())));
            }
            Ok(values.as_chunks::<2>().0.iter().map(|pair| Vec2::new(pair[0], pair[1])).collect())
        })
        .collect()
}

fn points(value: Option<&Value>, what: &str) -> Result<Vec<Vec3>> {
    let values = numbers(value, what)?;
    if !values.len().is_multiple_of(3) {
        return Err(Error::new(format!("{what} need three numbers per point, not {}", values.len())));
    }
    Ok(values.as_chunks::<3>().0.iter().map(|chunk| Vec3::new(chunk[0], chunk[1], chunk[2])).collect())
}

fn numbers(value: Option<&Value>, what: &str) -> Result<Vec<f32>> {
    let array =
        value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array of numbers")))?;
    array.iter().map(|item| number(Some(item), what)).collect()
}

fn vec3(value: Option<&Value>, what: &str) -> Result<Vec3> {
    let array =
        value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array of numbers")))?;
    if array.len() != 3 {
        for item in array {
            number(Some(item), what)?;
        }
        return Err(Error::new(format!("{what} needs three numbers, not {}", array.len())));
    }
    Ok(Vec3::new(number(Some(&array[0]), what)?, number(Some(&array[1]), what)?, number(Some(&array[2]), what)?))
}

fn color3(value: Option<&Value>, what: &str) -> Result<Vec3> {
    let array =
        value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array of numbers")))?;
    if array.len() != 3 {
        for item in array {
            number(Some(item), what)?;
        }
        return Err(Error::new(format!("{what} needs three sRGB numbers, not {}", array.len())));
    }
    Ok(srgb_color(number(Some(&array[0]), what)?, number(Some(&array[1]), what)?, number(Some(&array[2]), what)?))
}

fn color4(value: Option<&Value>, what: &str) -> Result<Vec4> {
    let array =
        value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array of numbers")))?;
    match array.as_slice() {
        [r, g, b] => Ok(srgb_color(number(Some(r), what)?, number(Some(g), what)?, number(Some(b), what)?).extend(1.0)),
        [r, g, b, a] => Ok(srgb_color(number(Some(r), what)?, number(Some(g), what)?, number(Some(b), what)?)
            .extend(number(Some(a), what)?)),
        _ => {
            for item in array {
                number(Some(item), what)?;
            }
            Err(Error::new(format!("{what} needs three or four sRGB numbers, not {}", array.len())))
        }
    }
}

fn number(value: Option<&Value>, what: &str) -> Result<f32> {
    match value.and_then(Value::as_f64) {
        Some(number) if number.is_finite() => Ok(number as f32),
        _ => Err(Error::new(format!(
            "{what} must be a finite number, not {}",
            value.map_or("nothing".to_owned(), Value::to_string)
        ))),
    }
}

fn positive(value: Option<&Value>, what: &str) -> Result<f32> {
    let number = number(value, what)?;
    if number > 0.0 { Ok(number) } else { Err(Error::new(format!("{what} must be above 0, not {number}"))) }
}

fn positive_or_zero(value: Option<&Value>, what: &str) -> Result<f32> {
    let number = number(value, what)?;
    if number >= 0.0 { Ok(number) } else { Err(Error::new(format!("{what} must be 0 or more, not {number}"))) }
}

fn unit(value: Option<&Value>, what: &str) -> Result<f32> {
    let number = number(value, what)?;
    if (0.0..=1.0).contains(&number) {
        Ok(number)
    } else {
        Err(Error::new(format!("{what} must be from 0 to 1, not {number}")))
    }
}

fn unit_or(value: Option<&Value>, what: &str, default: f32) -> Result<f32> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(_) => unit(value, what),
    }
}

fn count(value: Option<&Value>, what: &str) -> Result<u32> {
    match value.and_then(Value::as_u64) {
        Some(count @ 2..=4096) => Ok(count as u32),
        _ => Err(Error::new(format!("{what} must be a whole number from 2 to 4096"))),
    }
}

fn flag(value: Option<&Value>, what: &str, default: bool) -> Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(other) => Err(Error::new(format!("{what} must be true or false, not {other}"))),
    }
}

fn text<'a>(value: Option<&'a Value>, what: &str) -> Result<&'a str> {
    value.and_then(Value::as_str).ok_or_else(|| Error::new(format!("{what} must be a string")))
}

fn object<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>> {
    value.as_object().ok_or_else(|| Error::new(format!("{what} must be an object")))
}

fn field<'a>(fields: &'a Map<String, Value>, key: &str, what: &str) -> Result<&'a Value> {
    fields.get(key).ok_or_else(|| Error::new(format!("{what} needs {key}")))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::render;

    struct StubAssets;

    impl Assets for StubAssets {
        fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
            Err(Error::new(format!("no model {src}")))
        }

        fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
            Err(Error::new(format!("no texture {src}")))
        }
    }

    const CUSTOM_FONT: &[u8] = include_bytes!("../../nsh-motion/tests/fixtures/fonts/Custom.ttf");
    const IDENTITY_M: &str = "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]";
    const SCENE_HEAD: &str = r#""camera":{"position":[0,0,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100},"environment":"none","lights":[{"type":"ambient","color":[1,1,1],"intensity":1,"position":[0,0,0],"target":[0,0,0]}],"antialias":1"#;

    #[test]
    fn material_map_decodes_jpeg_and_webp_data_uris() -> Result<()> {
        let mut jpeg_bytes = Vec::new();
        let rgb = image::RgbImage::from_raw(1, 1, vec![0, 255, 0]).expect("rgb");
        image::DynamicImage::ImageRgb8(rgb)
            .write_to(&mut Cursor::new(&mut jpeg_bytes), image::ImageFormat::Jpeg)
            .expect("jpeg");
        let jpeg_uri =
            format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes));

        let mut webp_bytes = Vec::new();
        image_webp::WebPEncoder::new(&mut webp_bytes)
            .encode(&[0, 0, 255, 255], 1, 1, image_webp::ColorType::Rgba8)
            .expect("webp");
        let webp_uri =
            format!("data:image/webp;base64,{}", base64::engine::general_purpose::STANDARD.encode(&webp_bytes));

        for (uri, channel) in [(jpeg_uri, 1usize), (webp_uri, 2usize)] {
            let json = format!(
                r#"{{{SCENE_HEAD},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"box","args":[1,1,1],"matrix":{IDENTITY_M},"material":{{"map":"{uri}"}}}}]}}"#
            );
            let scene = parse_scene(&json, &mut StubAssets)?;
            let img = render::render(&scene, 32, 32, 1)?;
            let center_off = (16 * 32 + 16) * 4;
            let px = &img.rgba[center_off..center_off + 4];
            assert!(px[channel] > 180 && px[3] == 255, "dominant channel {channel}: {px:?}");
        }
        Ok(())
    }

    #[test]
    fn json_text_object_renders_multiline_with_font_data() -> Result<()> {
        let font_b64 = base64::engine::general_purpose::STANDARD.encode(CUSTOM_FONT);
        let json = format!(
            r#"{{{SCENE_HEAD},"objects":[{{"kind":"text","component":"Text3D","text":"Hello\nmotion","size":0.8,"depth":0.2,"lineHeight":1.3,"align":"center","fontData":"{font_b64}","matrix":{IDENTITY_M},"material":{{"color":[1,0.1,0.1]}}}}]}}"#
        );
        let scene = parse_scene(&json, &mut StubAssets)?;
        let img = render::render(&scene, 96, 96, 1)?;
        let top_row_hit = (0..46u32).any(|y| (0..96u32).any(|x| img.rgba[((y * 96 + x) * 4 + 3) as usize] > 0));
        let bot_row_hit = (48..96u32).any(|y| (0..96u32).any(|x| img.rgba[((y * 96 + x) * 4 + 3) as usize] > 0));
        assert!(top_row_hit && bot_row_hit, "multiline JSON Text3D renders upper and lower rows");
        Ok(())
    }
}
