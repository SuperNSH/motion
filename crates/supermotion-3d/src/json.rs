use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::sync::Arc;

use base64::Engine as _;
use glam::{Mat4, Vec2, Vec3, Vec4};
use serde_json::{Map, Value};

use crate::cache::MeshKey;
use crate::env_map::EnvMap;
use crate::error::{Error, Result};
use crate::extrude;
use crate::geometry;
use crate::gltf_model::{self, ClipSelector};
use crate::lut::Lut3D;
use crate::scene::{
    Blending, Bloom, Camera, Dof, Environment, Fog, Instance, Light, LightKind, MAX_IOR, MAX_SHADER_UNIFORMS, MIN_IOR,
    Material, Mesh, MotionBlur, Object, PostFx, Scene, ShaderMaterial, ShaderUniformKind, Ssao, Texture, ToneMapping,
    check_clip_plane, check_points, check_reflector, check_sprite, check_transform, rect_area_basis, srgb_color,
};
use crate::text3d::{self, FontBook, Text3DOptions, TextAlign};

#[derive(Clone)]
pub struct ModelPart {
    pub mesh: Arc<Mesh>,
    pub material: Material,
    pub matrix: Mat4,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SvgEmbed {
    Scene { scene_json: String, width: u32, height: u32 },
    Image(String),
}

pub trait Assets {
    fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>>;
    fn animated_model(
        &mut self,
        src: &str,
        _clip: Option<ClipSelector<'_>>,
        _time: f32,
        _looping: bool,
    ) -> Result<Vec<ModelPart>> {
        Ok((*self.model(src)?).clone())
    }
    fn texture(&mut self, src: &str) -> Result<Arc<Texture>>;
    fn env_map(&mut self, src: &str) -> Result<Arc<EnvMap>> {
        let bytes =
            std::fs::read(src).map_err(|error| Error::new(format!("reading environment map {src}: {error}")))?;
        EnvMap::load(&bytes).map(Arc::new)
    }
    fn lut(&mut self, src: &str) -> Result<Arc<Lut3D>> {
        let bytes = std::fs::read(src).map_err(|error| Error::new(format!("post lut: reading {src}: {error}")))?;
        Lut3D::from_bytes(&bytes).map(Arc::new)
    }
    fn font(&mut self, src: &str) -> Result<Vec<u8>> {
        std::fs::read(src).map_err(|error| Error::new(format!("reading font {src}: {error}")))
    }
    fn outline(&mut self, id: &str) -> Result<Arc<[Vec<Vec2>]>> {
        Err(Error::new(format!("the outline {id} was not stored")))
    }
    fn mesh(&mut self, _key: MeshKey, build: &mut dyn FnMut() -> Result<Mesh>) -> Result<Arc<Mesh>> {
        build().map(Arc::new)
    }
    fn svg_texture(
        &mut self,
        _svg: &str,
        _width: u32,
        _height: u32,
        _embeds: &[(String, SvgEmbed)],
    ) -> Result<Arc<Texture>> {
        Err(Error::new("SVG textures require a rasterizer"))
    }
    fn scene_texture(&mut self, _scene_json: &str, _width: u32, _height: u32) -> Result<Arc<Texture>> {
        Err(Error::new("nested 3D scene textures require a scene renderer"))
    }
}

pub fn parse_scene(json: &str, assets: &mut dyn Assets) -> Result<Scene> {
    let root: Value =
        serde_json::from_str(json).map_err(|error| Error::new(format!("a scene is not JSON: {error}")))?;
    let root = object(&root, "scene").map_err(scene_error)?;
    let camera = field(root, "camera", "scene").and_then(camera).map_err(scene_error)?;
    let background = background(root.get("background")).map_err(scene_error)?;
    let (environment, env_map) = environment(root.get("environment"), assets).map_err(scene_error)?;
    if background.environment && env_map.is_none() {
        return Err(scene_error(Error::new("background \"environment\" needs environment: { src }")));
    }
    let mut scene = Scene {
        camera,
        background: background.color,
        environment,
        env_map,
        background_environment: background.environment,
        env_intensity: match root.get("envIntensity") {
            None | Some(Value::Null) => 1.0,
            value => positive_or_zero(value, "envIntensity").map_err(scene_error)?,
        },
        env_rotation: match root.get("envRotation") {
            None | Some(Value::Null) => 0.0,
            value => number(value, "envRotation").map_err(scene_error)?,
        },
        background_rotation: match root.get("backgroundRotation") {
            None | Some(Value::Null) => None,
            value => Some(number(value, "backgroundRotation").map_err(scene_error)?),
        },
        background_blurriness: unit_or(root.get("backgroundBlurriness"), "backgroundBlurriness", 0.0)
            .map_err(scene_error)?,
        shadows: flag(root.get("shadows"), "shadows", false).map_err(scene_error)?,
        antialias: antialias(root.get("antialias")).map_err(scene_error)?,
        tone_mapping: tone_mapping(root.get("toneMapping")).map_err(scene_error)?,
        exposure: match root.get("exposure") {
            None | Some(Value::Null) => 1.0,
            value => positive(value, "exposure").map_err(scene_error)?,
        },
        fog: fog(root.get("fog")).map_err(scene_error)?,
        bloom: bloom(root.get("bloom")).map_err(scene_error)?,
        ssao: ssao(root.get("ssao")).map_err(scene_error)?,
        dof: dof(root.get("dof")).map_err(scene_error)?,
        post: post(root.get("post"), assets).map_err(scene_error)?,
        motion_blur: motion_blur(root.get("motionBlur")).map_err(scene_error)?,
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

const MAX_EDGE_SEGMENTS: usize = 16_384;

fn drawables(value: &Value, index: usize, assets: &mut dyn Assets, out: &mut Vec<Object>) -> Result<()> {
    let fields = object(value, "object")?;
    let kind_name = fields.get("kind").and_then(Value::as_str);
    let component = fields.get("component").and_then(Value::as_str).unwrap_or(match kind_name {
        Some("points") => "Points3D",
        Some("sprite") => "Sprite3D",
        Some("reflector") => "Reflector3D",
        Some("edges") => "Edges3D",
        _ => "Mesh",
    });
    let fail = |error: Error| Error::new(format!("{component}: {}", error.message()));
    let cast = flag(fields.get("castShadow"), "castShadow", true).map_err(fail)?;
    let receive = flag(fields.get("receiveShadow"), "receiveShadow", true).map_err(fail)?;
    let start = out.len();
    shapes(fields, component, index, assets, out)?;
    for object in &mut out[start..] {
        match object {
            Object::Mesh { material, .. } | Object::InstancedMesh { material, .. } => {
                material.cast_shadow &= cast;
                material.receive_shadow &= receive;
            }
            Object::Line { .. } | Object::Points { .. } | Object::Sprite { .. } | Object::Reflector { .. } => {}
        }
    }
    Ok(())
}

fn push_mesh_object(
    mesh: Arc<Mesh>,
    matrix: Mat4,
    material: Material,
    fields: &Map<String, Value>,
    out: &mut Vec<Object>,
) -> Result<()> {
    match fields.get("instances").filter(|v| !v.is_null()) {
        None => {
            out.push(Object::Mesh { mesh, matrix, material });
        }
        Some(value) => {
            let instances = parse_instances(value)?;
            if !instances.is_empty() {
                out.push(Object::InstancedMesh { mesh, matrix, material, instances });
            }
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
    let matrix = match fields.get("matrix").filter(|v| !v.is_null()) {
        Some(v) => matrix(Some(v)).map_err(fail)?,
        None => Mat4::IDENTITY,
    };
    check_transform(&matrix).map_err(fail)?;
    match text(fields.get("kind"), "object kind").map_err(fail)? {
        "mesh" => {
            let geometry_name = text(fields.get("geometry"), "geometry").map_err(fail)?;
            let mut mesh = with_primitive_args(fields, &fail, |args| {
                let key = MeshKey::primitive(geometry_name, args);
                assets.mesh(key, &mut || geometry::primitive(geometry_name, args)).map_err(&fail)
            })?;
            if let Some(colors_val) = fields.get("colors").filter(|v| !v.is_null()) {
                let colors = rgba_list(colors_val, "mesh colors").map_err(fail)?;
                let mut cloned = (*mesh).clone();
                cloned.colors = colors;
                cloned.check().map_err(fail)?;
                mesh = Arc::new(cloned);
            }
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(mesh, matrix, mat, fields, out).map_err(fail)
        }
        "custom" => {
            let mesh = parse_custom_mesh(fields).map_err(fail)?;
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(Arc::new(mesh), matrix, mat, fields, out).map_err(fail)
        }
        "lathe" => {
            let pts = points2(fields.get("points"), "lathe points").map_err(fail)?;
            let segments = match fields.get("segments").filter(|v| !v.is_null()) {
                Some(v) => u32_range(Some(v), "lathe segments", 3, 512).map_err(fail)?,
                None => 32,
            };
            let phi_start = match fields.get("phiStart").filter(|v| !v.is_null()) {
                Some(v) => number(Some(v), "lathe phiStart").map_err(fail)?,
                None => 0.0,
            };
            let phi_length = match fields.get("phiLength").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "lathe phiLength").map_err(fail)?,
                None => TAU,
            };
            let colors = match fields.get("colors").filter(|v| !v.is_null()) {
                Some(v) => Some(rgba_list(v, "lathe colors").map_err(fail)?),
                None => None,
            };
            let mut hasher = blake3::Hasher::new();
            hasher.update(&(pts.len() as u64).to_le_bytes());
            for p in &pts {
                hasher.update(&p.x.to_bits().to_le_bytes());
                hasher.update(&p.y.to_bits().to_le_bytes());
            }
            hasher.update(&segments.to_le_bytes());
            hasher.update(&phi_start.to_bits().to_le_bytes());
            hasher.update(&phi_length.to_bits().to_le_bytes());
            if let Some(c) = &colors {
                hasher.update(&(c.len() as u64).to_le_bytes());
                for v in c {
                    for f in v.to_array() {
                        hasher.update(&f.to_bits().to_le_bytes());
                    }
                }
            }
            let key = MeshKey::hashed("lathe", *hasher.finalize().as_bytes());
            let mesh = assets
                .mesh(key, &mut || geometry::lathe_mesh(&pts, segments, phi_start, phi_length, colors.as_deref()))
                .map_err(fail)?;
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(mesh, matrix, mat, fields, out).map_err(fail)
        }
        "ring" => {
            let inner = match fields.get("innerRadius").filter(|v| !v.is_null()) {
                Some(v) => positive_or_zero(Some(v), "ring innerRadius").map_err(fail)?,
                None => 0.5,
            };
            let outer = match fields.get("outerRadius").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "ring outerRadius").map_err(fail)?,
                None => 1.0,
            };
            let segments = match fields.get("segments").filter(|v| !v.is_null()) {
                Some(v) => u32_range(Some(v), "ring segments", 3, 512).map_err(fail)?,
                None => 32,
            };
            let args = [inner, outer, segments as f32];
            let key = MeshKey::primitive("ring", &args);
            let mesh = assets.mesh(key, &mut || geometry::ring(inner, outer, segments)).map_err(fail)?;
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(mesh, matrix, mat, fields, out).map_err(fail)
        }
        "polygon" => {
            let pts = points2(fields.get("points"), "polygon points").map_err(fail)?;
            let mut hasher = blake3::Hasher::new();
            hasher.update(&(pts.len() as u64).to_le_bytes());
            for p in &pts {
                hasher.update(&p.x.to_bits().to_le_bytes());
                hasher.update(&p.y.to_bits().to_le_bytes());
            }
            let key = MeshKey::hashed("polygon", *hasher.finalize().as_bytes());
            let mesh = assets.mesh(key, &mut || geometry::polygon(&pts)).map_err(fail)?;
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(mesh, matrix, mat, fields, out).map_err(fail)
        }
        "tube" => {
            let path = points3_any(fields.get("path"), "tube path").map_err(fail)?;
            let radius = positive(fields.get("radius"), "tube radius").map_err(fail)?;
            let tubular = match fields.get("tubularSegments").filter(|v| !v.is_null()) {
                Some(v) => Some(u32_range(Some(v), "tube tubularSegments", 1, 2048).map_err(fail)?),
                None => None,
            };
            let radial = match fields.get("radialSegments").filter(|v| !v.is_null()) {
                Some(v) => u32_range(Some(v), "tube radialSegments", 3, 256).map_err(fail)?,
                None => 16,
            };
            let closed = flag(fields.get("closed"), "tube closed", false).map_err(fail)?;
            let mut hasher = blake3::Hasher::new();
            hasher.update(&(path.len() as u64).to_le_bytes());
            for p in &path {
                for f in p.to_array() {
                    hasher.update(&f.to_bits().to_le_bytes());
                }
            }
            hasher.update(&radius.to_bits().to_le_bytes());
            hasher.update(&tubular.unwrap_or(0).to_le_bytes());
            hasher.update(&radial.to_le_bytes());
            hasher.update(&[u8::from(closed)]);
            let key = MeshKey::hashed("tube", *hasher.finalize().as_bytes());
            let mesh =
                assets.mesh(key, &mut || geometry::tube(&path, radius, tubular, radial, closed)).map_err(fail)?;
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(mesh, matrix, mat, fields, out).map_err(fail)
        }
        "model" => {
            let src = text(fields.get("src"), "model src").map_err(fail)?;
            let animation = match fields.get("animation").filter(|v| !v.is_null()) {
                None => None,
                Some(Value::String(name)) => Some(ClipSelector::Name(name)),
                Some(value) => match value.as_u64().and_then(|index| usize::try_from(index).ok()) {
                    Some(index) => Some(ClipSelector::Index(index)),
                    None => {
                        return Err(fail(Error::new(format!(
                            "model animation must be a clip name or index, not {value}"
                        ))));
                    }
                },
            };
            let animated = match fields.get("animationTime").filter(|v| !v.is_null()) {
                None => {
                    if animation.is_some() {
                        return Err(fail(Error::new("model animation needs animationTime")));
                    }
                    None
                }
                Some(value) => {
                    let time = number(Some(value), "model animationTime").map_err(fail)?;
                    let looping = flag(fields.get("animationLoop"), "model animationLoop", true).map_err(fail)?;
                    Some(assets.animated_model(src, animation, time, looping).map_err(fail)?)
                }
            };
            let override_material = match fields.get("material") {
                None | Some(Value::Null) => None,
                Some(_) => Some(material(fields.get("material"), assets).map_err(fail)?),
            };
            let mut add = |parts: &[ModelPart]| {
                out.reserve(parts.len());
                for part in parts {
                    out.push(Object::Mesh {
                        mesh: part.mesh.clone(),
                        matrix: matrix * part.matrix,
                        material: override_material.clone().unwrap_or_else(|| part.material.clone()),
                    });
                }
            };
            match &animated {
                Some(parts) => add(parts),
                None => add(&assets.model(src).map_err(fail)?),
            }
            Ok(())
        }
        "extrude" => {
            let depth = positive(fields.get("depth"), "extrude depth").map_err(fail)?;
            let bevel_size = match fields.get("bevelSize").filter(|v| !v.is_null()) {
                Some(v) => positive_or_zero(Some(v), "extrude bevelSize").map_err(fail)?,
                None => 0.0,
            };
            let bevel_segments = match fields.get("bevelSegments").filter(|v| !v.is_null()) {
                Some(v) => u32_range(Some(v), "extrude bevelSegments", 0, 32).map_err(fail)?,
                None => {
                    if bevel_size > 0.0 {
                        3
                    } else {
                        0
                    }
                }
            };
            let contours: Arc<[Vec<Vec2>]> = match fields.get("outline").filter(|value| !value.is_null()) {
                Some(id) => assets.outline(text(Some(id), "extrude outline").map_err(fail)?).map_err(fail)?,
                None => outlines(fields.get("contours"), "extrude contours").map_err(fail)?.into(),
            };
            let mesh = extruded(&contours, depth, bevel_size, bevel_segments, assets).map_err(fail)?;
            let mat = material(fields.get("material"), assets).map_err(fail)?;
            push_mesh_object(mesh, matrix, mat, fields, out).map_err(fail)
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
        "points" => {
            let positions = points3_any(fields.get("positions"), "positions").map_err(fail)?;
            let colors = match fields.get("colors").filter(|v| !v.is_null()) {
                Some(v) => rgba_list(v, "colors").map_err(fail)?,
                None => Vec::new(),
            };
            let sizes = match fields.get("sizes").filter(|v| !v.is_null()) {
                Some(v) => numbers(Some(v), "sizes").map_err(fail)?,
                None => Vec::new(),
            };
            let size = match fields.get("size").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "size").map_err(fail)?,
                None => 0.1,
            };
            let (color, size_attenuation, blending, texture) = billboard_appearance(fields, assets).map_err(fail)?;
            check_points(&positions, &colors, &sizes, size, color, texture.as_deref(), &matrix)?;
            out.push(Object::Points {
                positions,
                colors,
                sizes,
                size,
                color,
                size_attenuation,
                blending,
                texture,
                matrix,
            });
            Ok(())
        }
        "sprite" => {
            let position = match fields.get("position").filter(|v| !v.is_null()) {
                Some(v) => vec3(Some(v), "position").map_err(fail)?,
                None => Vec3::ZERO,
            };
            let size = match fields.get("size").filter(|v| !v.is_null()) {
                Some(Value::Number(_)) => Vec2::splat(positive(fields.get("size"), "size").map_err(fail)?),
                Some(v) => {
                    let pair = vec2_pair(Some(v), "size").map_err(fail)?;
                    if !(pair.x > 0.0 && pair.y > 0.0) {
                        return Err(fail(Error::new(format!(
                            "size must be finite numbers above 0, not ({}, {})",
                            pair.x, pair.y
                        ))));
                    }
                    pair
                }
                None => Vec2::ONE,
            };
            let center = match fields.get("center").filter(|v| !v.is_null()) {
                Some(v) => vec2_pair(Some(v), "center").map_err(fail)?,
                None => Vec2::splat(0.5),
            };
            let rotation = match fields.get("rotation").filter(|v| !v.is_null()) {
                Some(v) => number(Some(v), "rotation").map_err(fail)?,
                None => 0.0,
            };
            let depth_test = flag(fields.get("depthTest"), "depthTest", true).map_err(fail)?;
            let (color, size_attenuation, blending, texture) = billboard_appearance(fields, assets).map_err(fail)?;
            check_sprite(position, size, center, rotation, color, texture.as_deref(), &matrix)?;
            out.push(Object::Sprite {
                position,
                size,
                center,
                rotation,
                color,
                size_attenuation,
                blending,
                depth_test,
                texture,
                matrix,
            });
            Ok(())
        }
        "reflector" => {
            let width = match fields.get("width").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "width").map_err(fail)?,
                None => 10.0,
            };
            let depth = match fields.get("depth").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "depth").map_err(fail)?,
                None => 10.0,
            };
            let color = match fields.get("color").filter(|v| !v.is_null()) {
                Some(v) => color3(Some(v), "color").map_err(fail)?,
                None => Vec3::ONE,
            };
            let reflectivity = unit_or(fields.get("reflectivity"), "reflectivity", 0.6).map_err(fail)?;
            let fresnel = unit_or(fields.get("fresnel"), "fresnel", 0.5).map_err(fail)?;
            let roughness = unit_or(fields.get("roughness"), "roughness", 0.0).map_err(fail)?;
            check_reflector(width, depth, color, reflectivity, fresnel, roughness, &matrix)?;
            out.push(Object::Reflector { width, depth, matrix, color, reflectivity, fresnel, roughness });
            Ok(())
        }
        "edges" => {
            let geometry_name = match fields.get("geometry").filter(|v| !v.is_null()) {
                Some(v) => Some(text(Some(v), "edges geometry").map_err(fail)?),
                None => None,
            };
            let src = match fields.get("src").filter(|v| !v.is_null()) {
                Some(v) => Some(text(Some(v), "edges src").map_err(fail)?),
                None => None,
            };
            if geometry_name.is_some() == src.is_some() {
                return Err(fail(Error::new("give exactly one of geometry or src")));
            }
            let threshold = match fields.get("threshold").filter(|v| !v.is_null()) {
                Some(v) => number(Some(v), "edges threshold").map_err(fail)?,
                None => 15.0,
            };
            if !(threshold.is_finite() && (0.0..=180.0).contains(&threshold)) {
                return Err(fail(Error::new(format!("threshold must be from 0 to 180, not {threshold}"))));
            }
            let width = match fields.get("width").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "edges width").map_err(fail)?,
                None => 0.02,
            };
            let base_color = match fields.get("color").filter(|v| !v.is_null()) {
                Some(v) => color4(Some(v), "edges color").map_err(fail)?,
                None => Vec4::ONE,
            };
            let opacity = match fields.get("opacity").filter(|v| !v.is_null()) {
                Some(v) => unit(Some(v), "edges opacity").map_err(fail)?,
                None => 1.0,
            };
            let color = Vec4::new(base_color.x, base_color.y, base_color.z, base_color.w * opacity);
            let wrap_edges_err = |err: Error| {
                if err.message().starts_with(&format!("{component}:")) { err } else { fail(err) }
            };
            let mut segments: Vec<[Vec3; 2]> = Vec::new();
            if let Some(name) = geometry_name {
                let mesh = with_primitive_args(fields, &fail, |args| {
                    let key = MeshKey::primitive(name, args);
                    assets.mesh(key, &mut || geometry::primitive(name, args)).map_err(&fail)
                })?;
                segments = geometry::edges(&mesh, threshold).map_err(wrap_edges_err)?;
                if segments.len() > MAX_EDGE_SEGMENTS {
                    return Err(fail(Error::new(format!(
                        "edge count {} exceeds limit {MAX_EDGE_SEGMENTS}",
                        segments.len()
                    ))));
                }
            } else if let Some(src) = src {
                let parts = assets.model(src).map_err(fail)?;
                for part in parts.iter() {
                    if !part.matrix.is_finite() {
                        return Err(fail(Error::new("a model part has a non-finite transform")));
                    }
                    let part_edges = geometry::edges(&part.mesh, threshold).map_err(wrap_edges_err)?;
                    if segments.len() + part_edges.len() > MAX_EDGE_SEGMENTS {
                        return Err(fail(Error::new(format!("edge count exceeds limit {MAX_EDGE_SEGMENTS}"))));
                    }
                    for [a, b] in part_edges {
                        segments.push([part.matrix.transform_point3(a), part.matrix.transform_point3(b)]);
                    }
                }
            }
            out.reserve(segments.len());
            for [a, b] in segments {
                out.push(Object::Line { points: vec![a, b], width, color, matrix });
            }
            Ok(())
        }
        "text" => {
            let content = text(fields.get("text"), "text").map_err(fail)?;
            let options = text_options(fields, assets).map_err(fail)?;
            let contours = text3d::text_contours(content, &options.0, &options.1).map_err(fail)?;
            if contours.is_empty() {
                return Ok(());
            }
            let bevel_size = match fields.get("bevelSize").filter(|v| !v.is_null()) {
                Some(v) => positive_or_zero(Some(v), "text bevelSize").map_err(fail)?,
                None => 0.0,
            };
            let bevel_segments = match fields.get("bevelSegments").filter(|v| !v.is_null()) {
                Some(v) => u32_range(Some(v), "text bevelSegments", 0, 32).map_err(fail)?,
                None => {
                    if bevel_size > 0.0 {
                        3
                    } else {
                        0
                    }
                }
            };
            let mesh = extruded(&contours, options.0.depth, bevel_size, bevel_segments, assets).map_err(fail)?;
            let material = material(fields.get("material"), assets).map_err(fail)?;
            out.push(Object::Mesh { mesh, matrix, material });
            Ok(())
        }
        other => Err(fail(Error::new(format!("unknown object kind \"{other}\" at object {index}")))),
    }
}

fn billboard_appearance(
    fields: &Map<String, Value>,
    assets: &mut dyn Assets,
) -> Result<(Vec4, bool, Blending, Option<Arc<Texture>>)> {
    let base_color = match fields.get("color").filter(|v| !v.is_null()) {
        Some(v) => color4(Some(v), "color")?,
        None => Vec4::ONE,
    };
    let opacity = match fields.get("opacity").filter(|v| !v.is_null()) {
        Some(v) => unit(Some(v), "opacity")?,
        None => 1.0,
    };
    let color = Vec4::new(base_color.x, base_color.y, base_color.z, base_color.w * opacity);
    let size_attenuation = flag(fields.get("sizeAttenuation"), "sizeAttenuation", true)?;
    let blending = match fields.get("blending").filter(|v| !v.is_null()) {
        None => Blending::Normal,
        Some(v) => match text(Some(v), "blending")? {
            "normal" => Blending::Normal,
            "additive" => Blending::Additive,
            other => return Err(Error::new(format!("blending must be normal or additive, not \"{other}\""))),
        },
    };
    let texture = texture_field(fields.get("map"), "map", false, assets)?;
    Ok((color, size_attenuation, blending, texture))
}

fn with_primitive_args<T>(
    fields: &Map<String, Value>,
    fail: &dyn Fn(Error) -> Error,
    build: impl FnOnce(&[f32]) -> Result<T>,
) -> Result<T> {
    let mut stack_args = [0.0f32; 8];
    let heap_args: Vec<f32>;
    let args: &[f32] = match fields.get("args") {
        None | Some(Value::Null) => &[],
        Some(value) => {
            let array =
                value.as_array().ok_or_else(|| fail(Error::new("geometry args must be an array of numbers")))?;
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
    build(args)
}

fn extruded(
    contours: &[Vec<Vec2>],
    depth: f32,
    bevel_size: f32,
    bevel_segments: u32,
    assets: &mut dyn Assets,
) -> Result<Arc<Mesh>> {
    assets.mesh(MeshKey::extrusion_beveled(contours, depth, bevel_size, bevel_segments), &mut || {
        extrude::extrusion_beveled(contours, depth, bevel_size, bevel_segments)
    })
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
    let ortho_height = match fields.get("orthoHeight").filter(|v| !v.is_null()) {
        Some(v) => Some(positive(Some(v), "camera orthoHeight")?),
        None => None,
    };
    let fov_y_degrees = match fields.get("fov").filter(|v| !v.is_null()) {
        Some(v) => number(Some(v), "camera fov")?,
        None if ortho_height.is_some() => 45.0,
        None => return Err(Error::new("camera fov is required")),
    };
    let camera = Camera {
        position: vec3(fields.get("position"), "camera position")?,
        target: vec3(fields.get("target"), "camera target")?,
        up: vec3(fields.get("up"), "camera up")?,
        fov_y_degrees,
        ortho_height,
        near: positive(fields.get("near"), "camera near")?,
        far: positive(fields.get("far"), "camera far")?,
    };
    if ortho_height.is_none() && !(camera.fov_y_degrees > 0.0 && camera.fov_y_degrees < 180.0) {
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
    let kind_str = text(fields.get("type").or_else(|| fields.get("kind")), "light type")?;
    let kind = match kind_str {
        "directional" => LightKind::Directional,
        "point" => LightKind::Point,
        "spot" => LightKind::Spot {
            cone_degrees: match fields.get("cone").filter(|v| !v.is_null()) {
                Some(v) => number(Some(v), "light cone")?.clamp(1.0, 89.0),
                None => 30.0,
            },
        },
        "ambient" => LightKind::Ambient,
        "hemisphere" => {
            let ground_color = match fields.get("groundColor").filter(|v| !v.is_null()) {
                Some(v) => color3(Some(v), "light groundColor")?,
                None => srgb_color(0.2, 0.2, 0.2),
            };
            LightKind::Hemisphere { ground_color }
        }
        "rectArea" => LightKind::RectArea {
            width: match fields.get("width").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "width")?,
                None => 1.0,
            },
            height: match fields.get("height").filter(|v| !v.is_null()) {
                Some(v) => positive(Some(v), "height")?,
                None => 1.0,
            },
        },
        other => return Err(Error::new(format!("unknown light type \"{other}\""))),
    };
    let color = match fields.get("color").filter(|v| !v.is_null()) {
        Some(v) => color3(Some(v), "light color")?,
        None => Vec3::ONE,
    };
    let intensity = match fields.get("intensity").filter(|v| !v.is_null()) {
        Some(v) => positive_or_zero(Some(v), "light intensity")?,
        None => 1.0,
    };
    let default_pos = match kind {
        LightKind::Hemisphere { .. } => Vec3::Y,
        _ => Vec3::new(0.0, 5.0, 0.0),
    };
    let position = match fields.get("position").filter(|v| !v.is_null()) {
        Some(v) => vec3(Some(v), "light position")?,
        None => default_pos,
    };
    let target = match fields.get("target").filter(|v| !v.is_null()) {
        Some(v) => vec3(Some(v), "light target")?,
        None => Vec3::ZERO,
    };
    let shadow_map_size = match fields.get("shadowMapSize").filter(|v| !v.is_null()) {
        Some(v) => Some(u32_range(Some(v), "light shadowMapSize", 64, 4096)?),
        None => None,
    };
    let shadow_softness = match fields.get("shadowSoftness").filter(|v| !v.is_null()) {
        Some(v) => positive_or_zero(Some(v), "light shadowSoftness")?,
        None => 1.0,
    };
    let shadow_strength = match fields.get("shadowStrength").filter(|v| !v.is_null()) {
        Some(v) => unit(Some(v), "light shadowStrength")?,
        None => 1.0,
    };
    let shadow_radius = match fields.get("shadowRadius").filter(|v| !v.is_null()) {
        Some(v) => positive_or_zero(Some(v), "light shadowRadius")?,
        None => 0.0,
    };
    let shadow_bounds = match fields.get("shadowBounds").filter(|v| !v.is_null()) {
        Some(v) => Some(positive(Some(v), "light shadowBounds")?),
        None => None,
    };
    let cast_shadow = flag(fields.get("castShadow"), "castShadow", true)?;
    let parsed = Light {
        kind,
        color,
        intensity,
        position,
        target,
        shadow_map_size,
        shadow_softness,
        shadow_strength,
        shadow_radius,
        shadow_bounds,
        cast_shadow,
    };
    if matches!(parsed.kind, LightKind::RectArea { .. }) {
        rect_area_basis(&parsed).map_err(|error| {
            Error::new(error.message().strip_prefix("Light: ").unwrap_or(error.message()).to_owned())
        })?;
    }
    Ok(parsed)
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
    let has_explicit_emissive = fields.get("emissive").is_some_and(|v| !v.is_null());
    material.emissive =
        if has_explicit_emissive { color3(fields.get("emissive"), "material emissive")? } else { Vec3::ZERO };
    if let Some(value) = fields.get("shadowCatcher").filter(|value| !value.is_null()) {
        material.shadow_catcher = Some(unit(Some(value), "material shadowCatcher")?);
    }
    material.clip_plane = clip_plane(fields.get("clipPlane"))?;
    if let Some(value) = fields.get("clearcoat").filter(|value| !value.is_null()) {
        material.clearcoat = unit(Some(value), "material clearcoat")?;
    }
    if let Some(value) = fields.get("clearcoatRoughness").filter(|value| !value.is_null()) {
        material.clearcoat_roughness = unit(Some(value), "material clearcoatRoughness")?;
    }
    if let Some(value) = fields.get("sheen").filter(|value| !value.is_null()) {
        material.sheen = unit(Some(value), "material sheen")?;
    }
    if let Some(value) = fields.get("sheenColor").filter(|value| !value.is_null()) {
        material.sheen_color = color3(Some(value), "material sheenColor")?;
    }
    if let Some(value) = fields.get("sheenRoughness").filter(|value| !value.is_null()) {
        material.sheen_roughness = unit(Some(value), "material sheenRoughness")?;
    }
    if let Some(value) = fields.get("toonSteps").filter(|value| !value.is_null()) {
        let Some(steps) = value.as_u64() else {
            return Err(Error::new(format!(
                "material toonSteps must be 0 or a whole number from 2 to 16, not {value}"
            )));
        };
        if steps == 1 || steps > 16 {
            return Err(Error::new(format!("material toonSteps must be 0 or from 2 to 16, not {steps}")));
        }
        material.toon_steps = steps as u32;
    }
    material.transmission = unit_or(fields.get("transmission"), "material transmission", 0.0)?;
    if let Some(value) = fields.get("ior").filter(|value| !value.is_null()) {
        material.ior = ior(Some(value))?;
    }
    if let Some(value) = fields.get("thickness").filter(|value| !value.is_null()) {
        material.thickness = positive_or_zero(Some(value), "material thickness")?;
    }
    if let Some(value) = fields.get("attenuationColor").filter(|value| !value.is_null()) {
        material.attenuation_color = color3(Some(value), "material attenuationColor")?;
    }
    if let Some(value) = fields.get("attenuationDistance").filter(|value| !value.is_null()) {
        material.attenuation_distance = attenuation_distance(Some(value))?;
    }
    if let Some(value) = fields.get("anisotropy").filter(|value| !value.is_null()) {
        material.anisotropy = unit(Some(value), "material anisotropy")?;
    }
    if let Some(value) = fields.get("anisotropyRotation").filter(|value| !value.is_null()) {
        material.anisotropy_rotation = number(Some(value), "material anisotropyRotation")?;
    }
    if let Some(value) = fields.get("iridescence").filter(|value| !value.is_null()) {
        material.iridescence = unit(Some(value), "material iridescence")?;
    }
    if let Some(value) = fields.get("iridescenceIor").filter(|value| !value.is_null()) {
        material.iridescence_ior = ranged(Some(value), "material iridescenceIor", 1.0, 2.5)?;
    }
    if let Some(value) = fields.get("iridescenceThickness").filter(|value| !value.is_null()) {
        material.iridescence_thickness = ranged(Some(value), "material iridescenceThickness", 0.0, 1200.0)?;
    }
    material.wireframe = flag(fields.get("wireframe"), "material wireframe", false)?;
    material.flat_shading = flag(fields.get("flatShading"), "material flatShading", false)?;
    material.double_sided = flag(fields.get("doubleSided"), "material doubleSided", false)?;
    material.unlit = flag(fields.get("unlit"), "material unlit", false)?;
    material.blending = match fields.get("blending").and_then(Value::as_str).unwrap_or("normal") {
        "normal" => Blending::Normal,
        "additive" => Blending::Additive,
        other => return Err(Error::new(format!("material blending must be normal or additive, not \"{other}\""))),
    };
    material.texture = texture_field(fields.get("map"), "material map", false, assets)?;
    material.emissive_map = texture_field(fields.get("emissiveMap"), "material emissiveMap", false, assets)?;
    if material.emissive_map.is_some() && !has_explicit_emissive {
        material.emissive = Vec3::ONE;
    }
    if let Some(value) = fields.get("emissiveIntensity").filter(|value| !value.is_null()) {
        material.emissive *= positive_or_zero(Some(value), "material emissiveIntensity")?;
    }
    material.normal_map = texture_field(fields.get("normalMap"), "material normalMap", true, assets)?;
    if let Some(mr) = texture_field(fields.get("metalRoughMap"), "material metalRoughMap", true, assets)? {
        material.roughness_map = Some(mr);
        material.metalness_from_roughness = true;
    } else {
        material.roughness_map = texture_field(fields.get("roughnessMap"), "material roughnessMap", true, assets)?;
    }
    material.ao_map = texture_field(fields.get("aoMap"), "material aoMap", true, assets)?;
    material.shader = shader_field(fields.get("shader"))?;
    Ok(material)
}

fn shader_field(value: Option<&Value>) -> Result<Option<ShaderMaterial>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let fields = object(value, "material shader")?;
    let wgsl = text(fields.get("wgsl"), "material shader wgsl")?;
    let mut shader = ShaderMaterial::new(wgsl);
    shader.time = match fields.get("time").filter(|v| !v.is_null()) {
        Some(v) => number(Some(v), "material shader time")?,
        None => 0.0,
    };
    shader.transparent = flag(fields.get("transparent"), "material shader transparent", false)?;
    match fields.get("uniforms").filter(|v| !v.is_null()) {
        None => {}
        Some(Value::Array(items)) => {
            if items.len() > MAX_SHADER_UNIFORMS {
                return Err(Error::new(format!(
                    "material shader accepts at most {MAX_SHADER_UNIFORMS} uniforms, not {}",
                    items.len()
                )));
            }
            for (index, item) in items.iter().enumerate() {
                let (vec, _) = shader_uniform_value(item, &format!("material shader uniform[{index}]"))?;
                shader.uniforms[index] = vec;
            }
        }
        Some(Value::Object(map)) => {
            if map.len() > MAX_SHADER_UNIFORMS {
                return Err(Error::new(format!(
                    "material shader accepts at most {MAX_SHADER_UNIFORMS} uniforms, not {}",
                    map.len()
                )));
            }
            let sorted: BTreeMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            for (index, (name, item)) in sorted.into_iter().enumerate() {
                let (vec, kind) = shader_uniform_value(item, &format!("material shader uniform \"{name}\""))?;
                shader.uniforms[index] = vec;
                shader.uniform_layout.push((name.to_owned(), kind));
            }
        }
        Some(_) => return Err(Error::new("material shader uniforms must be an object or array")),
    }
    shader.check()?;
    Ok(Some(shader))
}

fn shader_uniform_value(value: &Value, what: &str) -> Result<(Vec4, ShaderUniformKind)> {
    match value {
        Value::Number(_) => Ok((Vec4::new(number(Some(value), what)?, 0.0, 0.0, 0.0), ShaderUniformKind::Float)),
        Value::Object(map) if map.len() == 1 && map.contains_key("color") => {
            Ok((color4(map.get("color"), what)?, ShaderUniformKind::Vec4))
        }
        Value::Array(items) => match items.as_slice() {
            [x, y] => {
                Ok((Vec4::new(number(Some(x), what)?, number(Some(y), what)?, 0.0, 0.0), ShaderUniformKind::Vec2))
            }
            [x, y, z] => Ok((
                Vec4::new(number(Some(x), what)?, number(Some(y), what)?, number(Some(z), what)?, 0.0),
                ShaderUniformKind::Vec3,
            )),
            [x, y, z, w] => Ok((
                Vec4::new(
                    number(Some(x), what)?,
                    number(Some(y), what)?,
                    number(Some(z), what)?,
                    number(Some(w), what)?,
                ),
                ShaderUniformKind::Vec4,
            )),
            _ => Err(Error::new(format!("{what} array must have 2, 3 or 4 numbers, not {}", items.len()))),
        },
        _ => Err(Error::new(format!("{what} must be a finite number, color, or 2-4 element array"))),
    }
}

fn texture_field(
    value: Option<&Value>,
    what: &str,
    linear: bool,
    assets: &mut dyn Assets,
) -> Result<Option<Arc<Texture>>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let (base, repeat, offset, rotation) = match value {
        Value::String(src) => (load_texture_src(src, linear, assets)?, Vec2::ONE, Vec2::ZERO, 0.0),
        Value::Object(fields) => {
            let repeat = match fields.get("repeat").filter(|v| !v.is_null()) {
                Some(v) => vec2_pair(Some(v), &format!("{what} repeat"))?,
                None => Vec2::ONE,
            };
            let offset = match fields.get("offset").filter(|v| !v.is_null()) {
                Some(v) => vec2_pair(Some(v), &format!("{what} offset"))?,
                None => Vec2::ZERO,
            };
            let rotation = match fields.get("rotation").filter(|v| !v.is_null()) {
                Some(v) => number(Some(v), &format!("{what} rotation"))?,
                None => 0.0,
            };
            let tex = if let Some(src) = fields.get("src").and_then(Value::as_str) {
                load_texture_src(src, linear, assets)?
            } else if let Some(svg) = fields.get("svg").and_then(Value::as_str) {
                let width = u32_range(fields.get("width"), &format!("{what} width"), 1, 8192)?;
                let height = u32_range(fields.get("height"), &format!("{what} height"), 1, 8192)?;
                let embeds = parse_svg_embeds(fields.get("embeds"), what)?;
                assets.svg_texture(svg, width, height, &embeds)?
            } else if let Some(scene_val) = fields.get("scene").filter(|v| !v.is_null()) {
                let width = u32_range(fields.get("width"), &format!("{what} width"), 1, 8192)?;
                let height = u32_range(fields.get("height"), &format!("{what} height"), 1, 8192)?;
                let scene_json = match scene_val {
                    Value::String(s) => s.clone(),
                    Value::Object(_) => serde_json::to_string(scene_val)
                        .map_err(|e| Error::new(format!("{what} scene is not serializable: {e}")))?,
                    _ => return Err(Error::new(format!("{what} scene must be an object or JSON string"))),
                };
                assets.scene_texture(&scene_json, width, height)?
            } else {
                return Err(Error::new(format!("{what} object must have src, svg, or scene")));
            };
            (tex, repeat, offset, rotation)
        }
        _ => return Err(Error::new(format!("{what} must be a string or texture spec object"))),
    };
    let needs_linear = linear && !base.linear;
    let needs_repeat = repeat != base.repeat;
    let needs_offset = offset != base.offset;
    let needs_rotation = rotation != base.rotation;
    let final_tex = if needs_linear || needs_repeat || needs_offset || needs_rotation {
        let mut t = if needs_linear { base.as_linear_data() } else { (*base).clone() };
        if needs_repeat {
            t = t.with_repeat(repeat);
        }
        if needs_offset {
            t = t.with_offset(offset);
        }
        if needs_rotation {
            t = t.with_rotation(rotation);
        }
        Arc::new(t)
    } else {
        base
    };
    Ok(Some(final_tex))
}

fn load_texture_src(src: &str, linear: bool, assets: &mut dyn Assets) -> Result<Arc<Texture>> {
    if src.starts_with("data:") {
        let bytes = gltf_model::decode_data_uri(src)?;
        let tex = if linear { Texture::from_encoded_linear(&bytes)? } else { Texture::from_encoded(&bytes)? };
        Ok(Arc::new(tex))
    } else {
        assets.texture(src)
    }
}

fn parse_svg_embeds(value: Option<&Value>, what: &str) -> Result<Vec<(String, SvgEmbed)>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let map = object(value, &format!("{what} embeds"))?;
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        let entry = &map[key];
        let embed = match entry {
            Value::String(src) => SvgEmbed::Image(src.clone()),
            Value::Object(obj) => {
                let scene_val = field(obj, "scene", &format!("{what} embeds.{key}"))?;
                let scene_json = match scene_val {
                    Value::String(s) => s.clone(),
                    Value::Object(_) => serde_json::to_string(scene_val)
                        .map_err(|e| Error::new(format!("{what} embeds.{key} scene: {e}")))?,
                    _ => return Err(Error::new(format!("{what} embeds.{key} scene must be an object or string"))),
                };
                let width = u32_range(obj.get("width"), &format!("{what} embeds.{key} width"), 1, 8192)?;
                let height = u32_range(obj.get("height"), &format!("{what} embeds.{key} height"), 1, 8192)?;
                SvgEmbed::Scene { scene_json, width, height }
            }
            _ => return Err(Error::new(format!("{what} embeds.{key} must be a string or {{ scene, width, height }}"))),
        };
        out.push((key.clone(), embed));
    }
    Ok(out)
}

fn parse_instances(value: &Value) -> Result<Vec<Instance>> {
    let fields = object(value, "instances")?;
    let mats_arr = fields
        .get("matrices")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::new("instances.matrices must be an array of 16-number matrices"))?;
    let colors: Option<Vec<Vec4>> = match fields.get("colors").filter(|v| !v.is_null()) {
        Some(v) => Some(rgba_list(v, "instances.colors")?),
        None => None,
    };
    if let Some(c) = &colors
        && c.len() != mats_arr.len()
    {
        return Err(Error::new(format!(
            "instances.colors length {} must match instances.matrices length {}",
            c.len(),
            mats_arr.len()
        )));
    }
    let mut out = Vec::with_capacity(mats_arr.len());
    for (i, m_val) in mats_arr.iter().enumerate() {
        let m = matrix(Some(m_val))?;
        check_transform(&m)?;
        let color = colors.as_ref().map_or(Vec4::ONE, |c| c[i]);
        out.push(Instance { matrix: m, color });
    }
    Ok(out)
}

fn parse_custom_mesh(fields: &Map<String, Value>) -> Result<Mesh> {
    let positions = points3_any(fields.get("positions"), "custom positions")?;
    if positions.is_empty() {
        return Err(Error::new("custom mesh needs at least 3 positions"));
    }
    let indices: Vec<u32> = match fields.get("indices").filter(|v| !v.is_null()) {
        Some(v) => {
            let arr = v.as_array().ok_or_else(|| Error::new("custom indices must be an array of integers"))?;
            arr.iter()
                .map(|item| {
                    item.as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| Error::new(format!("custom index must be a non-negative integer, not {item}")))
                })
                .collect::<Result<_>>()?
        }
        None => (0..positions.len() as u32).collect(),
    };
    let normals: Vec<Vec3> = match fields.get("normals").filter(|v| !v.is_null()) {
        Some(v) => points3_any(Some(v), "custom normals")?,
        None => compute_vertex_normals(&positions, &indices),
    };
    let uvs: Vec<Vec2> = match fields.get("uvs").filter(|v| !v.is_null()) {
        Some(v) => points2(Some(v), "custom uvs")?,
        None => Vec::new(),
    };
    let colors: Vec<Vec4> = match fields.get("colors").filter(|v| !v.is_null()) {
        Some(v) => rgba_list(v, "custom colors")?,
        None => Vec::new(),
    };
    let mesh = Mesh { positions, normals, uvs, colors, indices };
    mesh.check()?;
    Ok(mesh)
}

fn compute_vertex_normals(positions: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < positions.len() && b < positions.len() && c < positions.len() {
            let face = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
            normals[a] += face;
            normals[b] += face;
            normals[c] += face;
        }
    }
    for n in &mut normals {
        *n = n.try_normalize().unwrap_or(Vec3::Y);
    }
    normals
}

fn vec2_pair(value: Option<&Value>, what: &str) -> Result<Vec2> {
    let arr = value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be [x, y]")))?;
    if arr.len() != 2 {
        return Err(Error::new(format!("{what} needs 2 numbers, not {}", arr.len())));
    }
    Ok(Vec2::new(number(Some(&arr[0]), what)?, number(Some(&arr[1]), what)?))
}

fn points2(value: Option<&Value>, what: &str) -> Result<Vec<Vec2>> {
    let arr = value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array")))?;
    if arr.is_empty() {
        return Ok(Vec::new());
    }
    if arr[0].is_array() {
        arr.iter().map(|item| vec2_pair(Some(item), what)).collect()
    } else {
        let vals = numbers(value, what)?;
        if !vals.len().is_multiple_of(2) {
            return Err(Error::new(format!("{what} need two numbers per point, not {}", vals.len())));
        }
        Ok(vals.as_chunks::<2>().0.iter().map(|p| Vec2::new(p[0], p[1])).collect())
    }
}

fn points3_any(value: Option<&Value>, what: &str) -> Result<Vec<Vec3>> {
    let arr = value.and_then(Value::as_array).ok_or_else(|| Error::new(format!("{what} must be an array")))?;
    if arr.is_empty() {
        return Ok(Vec::new());
    }
    if arr[0].is_array() { arr.iter().map(|item| vec3(Some(item), what)).collect() } else { points(value, what) }
}

fn rgba_list(value: &Value, what: &str) -> Result<Vec<Vec4>> {
    let arr = value.as_array().ok_or_else(|| Error::new(format!("{what} must be an array")))?;
    if arr.is_empty() {
        return Ok(Vec::new());
    }
    if arr[0].is_array() {
        arr.iter().map(|item| color4(Some(item), what)).collect()
    } else {
        let vals = numbers(Some(value), what)?;
        if !vals.len().is_multiple_of(4) {
            return Err(Error::new(format!("{what} need four numbers per color, not {}", vals.len())));
        }
        Ok(vals.as_chunks::<4>().0.iter().map(|c| srgb_color(c[0], c[1], c[2]).extend(c[3])).collect())
    }
}

fn u32_range(value: Option<&Value>, what: &str, min: u32, max: u32) -> Result<u32> {
    match value.and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()) {
        Some(v) if (min..=max).contains(&v) => Ok(v),
        _ => Err(Error::new(format!("{what} must be a whole number from {min} to {max}"))),
    }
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

struct Background {
    color: Option<Vec4>,
    environment: bool,
}

fn background(value: Option<&Value>) -> Result<Background> {
    match value {
        None | Some(Value::Null) => Ok(Background { color: None, environment: false }),
        Some(Value::String(text)) if text == "environment" => Ok(Background { color: None, environment: true }),
        Some(_) => Ok(Background { color: Some(color4(value, "background")?), environment: false }),
    }
}

fn environment(value: Option<&Value>, assets: &mut dyn Assets) -> Result<(Environment, Option<Arc<EnvMap>>)> {
    match value.filter(|value| !value.is_null()) {
        None => Ok((Environment::Studio, None)),
        Some(Value::String(name)) => match name.as_str() {
            "studio" => Ok((Environment::Studio, None)),
            "sunset" => Ok((Environment::Sunset, None)),
            "night" => Ok((Environment::Night, None)),
            "none" => Ok((Environment::None, None)),
            other => Err(Error::new(format!(
                "environment must be studio, sunset, night, none or {{ src }}, not \"{other}\""
            ))),
        },
        Some(Value::Object(fields)) => {
            let src = text(fields.get("src"), "environment src")?;
            let map = if src.starts_with("data:") {
                Arc::new(EnvMap::load(&gltf_model::decode_data_uri(src)?)?)
            } else {
                assets.env_map(src)?
            };
            Ok((Environment::Studio, Some(map)))
        }
        Some(_) => Err(Error::new("environment must be a preset name or { src }")),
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
        "height" => {
            let density = positive_or_zero(fields.get("density"), "fog density")?;
            let base_y = match fields.get("baseY") {
                None | Some(Value::Null) => 0.0,
                value => number(value, "fog baseY")?,
            };
            let falloff = match fields.get("falloff") {
                None | Some(Value::Null) => 1.0,
                value => positive(value, "fog falloff")?,
            };
            Ok(Some(Fog::Height { density, base_y, falloff, color }))
        }
        other => Err(Error::new(format!("fog type must be linear, exp2 or height, not \"{other}\""))),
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

fn ssao(value: Option<&Value>) -> Result<Option<Ssao>> {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(None),
        Some(Value::Bool(true)) => Ok(Some(Ssao::default())),
        Some(Value::Object(fields)) => {
            let mut ssao = Ssao::default();
            if let Some(value) = fields.get("radius").filter(|value| !value.is_null()) {
                ssao.radius = positive(Some(value), "ssao radius")?;
            }
            if let Some(value) = fields.get("intensity").filter(|value| !value.is_null()) {
                ssao.intensity = positive_or_zero(Some(value), "ssao intensity")?;
            }
            if let Some(value) = fields.get("bias").filter(|value| !value.is_null()) {
                ssao.bias = positive_or_zero(Some(value), "ssao bias")?;
            }
            Ok(Some(ssao))
        }
        Some(_) => Err(Error::new("ssao must be a boolean or an object")),
    }
}

fn dof(value: Option<&Value>) -> Result<Option<Dof>> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let fields = object(value, "dof")?;
    let mut dof = Dof::default();
    if let Some(value) = fields.get("focusDistance").filter(|value| !value.is_null()) {
        dof.focus_distance = positive(Some(value), "dof focusDistance")?;
    }
    if let Some(value) = fields.get("aperture").filter(|value| !value.is_null()) {
        dof.aperture = positive_or_zero(Some(value), "dof aperture")?;
    }
    if let Some(value) = fields.get("maxBlur").filter(|value| !value.is_null()) {
        dof.max_blur = ranged(Some(value), "dof maxBlur", 0.0, 0.1)?;
    }
    Ok(Some(dof))
}

fn post(value: Option<&Value>, assets: &mut dyn Assets) -> Result<Option<PostFx>> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let fields = object(value, "post")?;
    let mut post = PostFx::default();
    if let Some(value) = fields.get("vignette").filter(|value| !value.is_null()) {
        post.vignette = unit(Some(value), "post vignette")?;
    }
    if let Some(value) = fields.get("chromaticAberration").filter(|value| !value.is_null()) {
        post.chromatic_aberration = ranged(Some(value), "post chromaticAberration", 0.0, 0.05)?;
    }
    if let Some(value) = fields.get("saturation").filter(|value| !value.is_null()) {
        post.saturation = ranged(Some(value), "post saturation", 0.0, 3.0)?;
    }
    if let Some(value) = fields.get("contrast").filter(|value| !value.is_null()) {
        post.contrast = ranged(Some(value), "post contrast", 0.0, 3.0)?;
    }
    if let Some(value) = fields.get("grain").filter(|value| !value.is_null()) {
        post.grain = ranged(Some(value), "post grain", 0.0, 0.5)?;
    }
    if let Some(value) = fields.get("grainSeed").filter(|value| !value.is_null()) {
        post.grain_seed = value.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| {
            Error::new(format!("post grainSeed must be a whole number from 0 to {}, not {value}", u32::MAX))
        })?;
    }
    if let Some(value) = fields.get("lut").filter(|value| !value.is_null()) {
        let src = text(Some(value), "post lut")?;
        if src.is_empty() {
            return Err(Error::new("post lut must not be empty"));
        }
        let lut = if src.starts_with("data:") {
            let bytes = gltf_model::decode_data_uri(src)
                .map_err(|error| Error::new(format!("post lut: {}", error.message())))?;
            Arc::new(Lut3D::from_bytes(&bytes)?)
        } else {
            assets.lut(src)?
        };
        post.lut = Some(lut);
    }
    if let Some(value) = fields.get("lutIntensity").filter(|value| !value.is_null()) {
        post.lut_intensity = unit(Some(value), "post lutIntensity")?;
    }
    Ok(Some(post))
}

fn motion_blur(value: Option<&Value>) -> Result<Option<MotionBlur>> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let fields = object(value, "motionBlur")?;
    let mut blur = MotionBlur::default();
    if let Some(value) = fields.get("samples").filter(|value| !value.is_null()) {
        blur.samples = u32_range(Some(value), "motionBlur samples", 1, MotionBlur::MAX_SAMPLES)?;
    }
    if let Some(value) = fields.get("shutterAngle").filter(|value| !value.is_null()) {
        blur.shutter_angle = ranged(Some(value), "motionBlur shutterAngle", 0.0, 360.0)?;
    }
    Ok(Some(blur))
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

fn clip_plane(value: Option<&Value>) -> Result<Option<Vec4>> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let array = value.as_array().ok_or_else(|| Error::new("material clipPlane must be an array of four numbers"))?;
    if array.len() != 4 {
        for item in array {
            number(Some(item), "material clipPlane")?;
        }
        return Err(Error::new(format!("material clipPlane needs four numbers, not {}", array.len())));
    }
    let raw = Vec4::new(
        number(Some(&array[0]), "material clipPlane")?,
        number(Some(&array[1]), "material clipPlane")?,
        number(Some(&array[2]), "material clipPlane")?,
        number(Some(&array[3]), "material clipPlane")?,
    );
    check_clip_plane(raw).map(Some)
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
        Some(number) if number.is_finite() && (number as f32).is_finite() => Ok(number as f32),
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

fn ranged(value: Option<&Value>, what: &str, min: f32, max: f32) -> Result<f32> {
    let number = number(value, what)?;
    if (min..=max).contains(&number) {
        Ok(number)
    } else {
        Err(Error::new(format!("{what} must be from {min} to {max}, not {number}")))
    }
}

fn unit(value: Option<&Value>, what: &str) -> Result<f32> {
    ranged(value, what, 0.0, 1.0)
}

fn unit_or(value: Option<&Value>, what: &str, default: f32) -> Result<f32> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(_) => unit(value, what),
    }
}

fn ior(value: Option<&Value>) -> Result<f32> {
    let number = number(value, "material ior")?;
    if (MIN_IOR..=MAX_IOR).contains(&number) {
        Ok(number)
    } else {
        Err(Error::new(format!("material ior must be from 1 to 2.5, not {number}")))
    }
}

fn attenuation_distance(value: Option<&Value>) -> Result<f32> {
    if let Some(Value::String(word)) = value
        && word.eq_ignore_ascii_case("infinity")
    {
        return Ok(f32::INFINITY);
    }
    let number = number(value, "material attenuationDistance")?;
    if number > 0.0 {
        Ok(number)
    } else {
        Err(Error::new(format!("material attenuationDistance must be above 0 or \"infinity\", not {number}")))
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

    const CUSTOM_FONT: &[u8] = include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf");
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

    #[test]
    fn json_parses_structured_textures_instances_hemisphere_shadow_tuning_and_vcolors() -> Result<()> {
        struct SvgCall {
            width: u32,
            height: u32,
            embeds: Vec<(String, SvgEmbed)>,
        }

        struct RecordingAssets {
            svg_calls: Vec<SvgCall>,
            scene_calls: Vec<(String, u32, u32)>,
        }

        impl Assets for RecordingAssets {
            fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
                Err(Error::new(format!("no model {src}")))
            }

            fn texture(&mut self, _src: &str) -> Result<Arc<Texture>> {
                Ok(Arc::new(Texture::from_srgb_rgba8(1, 1, &[200, 100, 50, 255])?))
            }

            fn svg_texture(
                &mut self,
                _svg: &str,
                width: u32,
                height: u32,
                embeds: &[(String, SvgEmbed)],
            ) -> Result<Arc<Texture>> {
                self.svg_calls.push(SvgCall { width, height, embeds: embeds.to_vec() });
                Ok(Arc::new(Texture::from_srgb_rgba8(1, 1, &[10, 200, 30, 255])?))
            }

            fn scene_texture(&mut self, scene_json: &str, width: u32, height: u32) -> Result<Arc<Texture>> {
                self.scene_calls.push((scene_json.to_owned(), width, height));
                Ok(Arc::new(Texture::from_srgb_rgba8(1, 1, &[30, 40, 220, 255])?))
            }
        }

        let json = format!(
            r#"{{
                "camera":{{"position":[0,0,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}},
                "environment":"studio",
                "envIntensity":0.4,
                "shadows":true,
                "lights":[
                    {{"type":"hemisphere","color":[0.4,0.6,1],"groundColor":[0.2,0.1,0.05],"intensity":0.8,"position":[0,1,0],"target":[0,0,0]}},
                    {{"type":"directional","color":[1,1,1],"intensity":2,"position":[2,4,2],"target":[0,0,0],"shadowMapSize":512,"shadowSoftness":1.5,"shadowStrength":0.7,"shadowBounds":6}},
                    {{"type":"point","color":[1,1,1],"intensity":3,"position":[-2,2,1],"target":[0,0,0],"castShadow":false}}
                ],
                "objects":[
                    {{
                        "kind":"mesh","component":"Mesh","geometry":"plane","args":[1,1],"matrix":{IDENTITY_M},
                        "colors":[[1,0,0,1],[0,1,0,1],[0,0,1,1],[1,1,0,1]],
                        "instances":{{"matrices":[{IDENTITY_M},{IDENTITY_M}],"colors":[[1,1,1,1],[0.5,0.5,1,0.8]]}},
                        "material":{{
                            "unlit":true,
                            "blending":"additive",
                            "map":{{"svg":"<svg/>","width":64,"height":32,"repeat":[2,3],"embeds":{{"b":"pic.png","a":{{"scene":{{"camera":{{}}}},"width":16,"height":16}}}}}},
                            "emissiveMap":{{"scene":{{"camera":{{}}}},"width":32,"height":32}},
                            "normalMap":{{"src":"n.png","repeat":[4,4]}},
                            "metalRoughMap":"mr.png",
                            "aoMap":"ao.png"
                        }}
                    }},
                    {{
                        "kind":"custom","component":"CustomMesh",
                        "positions":[[0,0,0],[1,0,0],[0,1,0]],
                        "colors":[[1,0,0,1],[0,1,0,1],[0,0,1,1]]
                    }},
                    {{
                        "kind":"lathe","component":"Lathe",
                        "points":[[0.2,0],[0.4,1]],
                        "segments":8,
                        "colors":[[1,0,0,1],[0,0,1,1]]
                    }},
                    {{"kind":"ring","component":"Ring","innerRadius":0.3,"outerRadius":0.8,"segments":12}},
                    {{"kind":"polygon","component":"Polygon","points":[[0,0],[1,0],[0.5,1]]}},
                    {{"kind":"tube","component":"Tube","path":[[0,0,0],[0,1,0],[1,1,0]],"radius":0.1,"radialSegments":8}}
                ]
            }}"#
        );
        let mut assets = RecordingAssets { svg_calls: Vec::new(), scene_calls: Vec::new() };
        let scene = parse_scene(&json, &mut assets)?;
        assert!((scene.env_intensity - 0.4).abs() < 1e-6);
        assert_eq!(scene.lights.len(), 3);
        assert!(matches!(scene.lights[0].kind, LightKind::Hemisphere { .. }));
        assert_eq!(scene.lights[1].shadow_map_size, Some(512));
        assert!((scene.lights[1].shadow_softness - 1.5).abs() < 1e-6);
        assert!((scene.lights[1].shadow_strength - 0.7).abs() < 1e-6);
        assert_eq!(scene.lights[1].shadow_bounds, Some(6.0));
        assert!(scene.lights[1].cast_shadow, "castShadow defaults to true");
        assert!(!scene.lights[2].cast_shadow);
        let bad = json.replace("\"castShadow\":false", "\"castShadow\":\"no\"");
        let message = parse_scene(&bad, &mut RecordingAssets { svg_calls: Vec::new(), scene_calls: Vec::new() })
            .err()
            .map(|error| error.message().to_owned())
            .unwrap_or_default();
        assert!(message.starts_with("Light: castShadow must be true or false"), "{message}");

        assert_eq!(assets.svg_calls.len(), 1);
        assert_eq!(assets.svg_calls[0].width, 64);
        assert_eq!(assets.svg_calls[0].height, 32);
        assert_eq!(assets.svg_calls[0].embeds.len(), 2);
        assert_eq!(assets.svg_calls[0].embeds[0].0, "a");
        assert_eq!(assets.svg_calls[0].embeds[1], ("b".to_owned(), SvgEmbed::Image("pic.png".to_owned())));
        assert_eq!(assets.scene_calls.len(), 1);
        assert_eq!((assets.scene_calls[0].1, assets.scene_calls[0].2), (32, 32));

        let Object::InstancedMesh { mesh, material, instances, .. } = &scene.objects[0] else {
            panic!("first object is instanced mesh");
        };
        assert_eq!(mesh.colors.len(), 4);
        assert_eq!(instances.len(), 2);
        assert!(material.unlit);
        assert_eq!(material.blending, Blending::Additive);
        assert_eq!(material.texture.as_ref().unwrap().repeat, Vec2::new(2.0, 3.0));
        assert!(material.normal_map.as_ref().unwrap().linear);
        assert_eq!(material.normal_map.as_ref().unwrap().repeat, Vec2::new(4.0, 4.0));
        assert!(material.roughness_map.as_ref().unwrap().linear);
        assert!(material.metalness_from_roughness);
        assert!(material.ao_map.as_ref().unwrap().linear);
        assert_eq!(scene.objects.len(), 6);
        Ok(())
    }

    struct MapAssets {
        srcs: Vec<String>,
    }

    impl Assets for MapAssets {
        fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
            Err(Error::new(format!("no model {src}")))
        }

        fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
            Err(Error::new(format!("no texture {src}")))
        }

        fn env_map(&mut self, src: &str) -> Result<Arc<EnvMap>> {
            self.srcs.push(src.to_owned());
            let mut texels = vec![Vec3::splat(0.02); 8 * 4];
            texels[2] = Vec3::splat(40.0);
            Ok(Arc::new(EnvMap::from_texels(8, 4, texels)?))
        }
    }

    fn hdri_json(environment: &str, background: &str) -> String {
        format!(
            r#"{{"camera":{{"position":[0,0,4],"target":[0,0,0],"up":[0,1,0],"fov":40,"near":0.1,"far":100}},"environment":{environment},"background":{background},"toneMapping":"linear","antialias":1,"objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","matrix":{IDENTITY_M},"material":{{"metalness":1,"roughness":0.1}}}}]}}"#
        )
    }

    #[test]
    fn environment_src_loads_a_map_and_background_environment_needs_one() -> Result<()> {
        let mut assets = MapAssets { srcs: Vec::new() };
        let scene = parse_scene(&hdri_json(r#"{"src":"assets/studio.hdr"}"#, r#""environment""#), &mut assets)?;
        assert_eq!(assets.srcs, ["assets/studio.hdr"]);
        assert_eq!((scene.env_map.as_ref().expect("a map").width, scene.background_environment), (8, true));
        assert_eq!(scene.background, None, "the backdrop is the map, not a colour");
        let with_sky = render::render(&scene, 32, 32, 1)?;
        assert_eq!(with_sky.rgba[3], 255, "the map fills the frame behind the sphere");
        let mut mut_scene = scene.clone();
        mut_scene.background_environment = false;
        assert_eq!(render::render(&mut_scene, 32, 32, 1)?.rgba[3], 0, "without the backdrop flag the frame is clear");

        let mut assets = MapAssets { srcs: Vec::new() };
        let header = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n\xff\x80\x40\x81";
        let uri =
            format!("data:image/vnd.radiance;base64,{}", base64::engine::general_purpose::STANDARD.encode(header));
        let scene = parse_scene(&hdri_json(&format!(r#"{{"src":"{uri}"}}"#), "null"), &mut assets)?;
        assert!(assets.srcs.is_empty(), "a data URI decodes without the asset loader");
        assert_eq!(scene.env_map.as_ref().expect("a map").texels, [Vec3::new(255.0, 128.0, 64.0) / 128.0]);

        let preset = parse_scene(&hdri_json(r#""sunset""#, r#""environment""#), &mut assets);
        let message = preset.err().map(|error| error.message().to_owned()).unwrap_or_default();
        assert!(message.contains("needs environment: { src }"), "{message}");
        for (environment, cause) in [
            (r#""hdris""#, "studio, sunset, night, none or { src }"),
            (r#"{"src":7}"#, "environment src must be a string"),
            (r#"{"path":"a.hdr"}"#, "environment src must be a string"),
            ("7", "environment must be a preset name or { src }"),
        ] {
            let message = parse_scene(&hdri_json(environment, "null"), &mut assets)
                .err()
                .map(|error| error.message().to_owned())
                .unwrap_or_default();
            assert!(message.contains(cause) && message.starts_with("Scene3D:"), "{cause:?} in {message:?}");
        }
        Ok(())
    }

    #[test]
    fn parses_orthographic_camera_and_env_rotation() -> Result<()> {
        let json = r#"{
            "camera":{"position":[4,4,4],"target":[0,0,0],"up":[0,1,0],"orthoHeight":6.5,"near":0.1,"far":50},
            "environment":"studio",
            "envRotation":1.25,
            "objects":[]
        }"#;
        let mut assets = StubAssets;
        let scene = parse_scene(json, &mut assets)?;
        assert_eq!(scene.camera.ortho_height, Some(6.5));
        assert!((scene.env_rotation - 1.25).abs() < 1e-6);
        let proj = scene.camera.projection(16.0 / 9.0);
        assert!(proj.is_finite());
        assert!((proj.w_axis.w - 1.0).abs() < 1e-6, "orthographic projection has w=1");
        Ok(())
    }

    #[test]
    fn background_rotation_and_blurriness_parse_with_their_ranges() -> Result<()> {
        let json = |extra: &str| {
            format!(
                r#"{{"camera":{{"position":[0,0,4],"target":[0,0,0],"up":[0,1,0],"fov":40,"near":0.1,"far":100}},"environment":{{"src":"assets/studio.hdr"}},"background":"environment","envRotation":0.5{extra}}}"#
            )
        };
        let mut assets = MapAssets { srcs: Vec::new() };
        let scene = parse_scene(&json(r#","backgroundRotation":-1.5,"backgroundBlurriness":0.25"#), &mut assets)?;
        assert_eq!(scene.background_rotation, Some(-1.5));
        assert!((scene.background_blurriness - 0.25).abs() < 1e-6);
        assert!((scene.env_rotation - 0.5).abs() < 1e-6, "envRotation stays its own control");
        for omitted in ["", r#","backgroundRotation":null,"backgroundBlurriness":null"#] {
            let scene = parse_scene(&json(omitted), &mut assets)?;
            assert_eq!((scene.background_rotation, scene.background_blurriness), (None, 0.0), "{omitted}");
        }
        for (extra, cause) in [
            (r#","backgroundRotation":"soon""#, "Scene3D: backgroundRotation must be a finite number, not \"soon\""),
            (r#","backgroundRotation":[1]"#, "Scene3D: backgroundRotation must be a finite number"),
            (r#","backgroundBlurriness":1.5"#, "Scene3D: backgroundBlurriness must be from 0 to 1, not 1.5"),
            (r#","backgroundBlurriness":-0.1"#, "Scene3D: backgroundBlurriness must be from 0 to 1, not -0.1"),
            (
                r#","backgroundBlurriness":"sharp""#,
                "Scene3D: backgroundBlurriness must be a finite number, not \"sharp\"",
            ),
        ] {
            let message = parse_scene(&json(extra), &mut assets)
                .err()
                .map(|error| error.message().to_owned())
                .unwrap_or_default();
            assert!(message.contains(cause), "{cause:?} in {message:?}");
        }
        Ok(())
    }

    #[derive(Default)]
    struct PosedAssets {
        calls: Vec<(Option<String>, f32, bool)>,
        static_models: usize,
    }

    impl Assets for PosedAssets {
        fn model(&mut self, _src: &str) -> Result<Arc<Vec<ModelPart>>> {
            self.static_models += 1;
            Ok(Arc::new(vec![ModelPart {
                mesh: Arc::new(Mesh::default()),
                material: Material::default(),
                matrix: Mat4::IDENTITY,
            }]))
        }

        fn animated_model(
            &mut self,
            _src: &str,
            clip: Option<ClipSelector<'_>>,
            time: f32,
            looping: bool,
        ) -> Result<Vec<ModelPart>> {
            let clip = match clip {
                Some(ClipSelector::Name(name)) => Some(name.to_owned()),
                Some(ClipSelector::Index(index)) => Some(index.to_string()),
                None => None,
            };
            self.calls.push((clip, time, looping));
            Ok(vec![ModelPart {
                mesh: Arc::new(Mesh::default()),
                material: Material::default(),
                matrix: Mat4::from_translation(Vec3::new(time, 0.0, 0.0)),
            }])
        }

        fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
            Err(Error::new(format!("no texture {src}")))
        }
    }

    fn model_object(matrix: &str, fields: &str, assets: &mut PosedAssets) -> Result<Scene> {
        let fields = if fields.is_empty() { String::new() } else { format!(",{fields}") };
        let json = format!(
            r#"{{{SCENE_HEAD},"objects":[{{"kind":"model","component":"Mesh","src":"clip.glb","matrix":{matrix}{fields}}}]}}"#
        );
        parse_scene(&json, assets)
    }

    #[test]
    fn a_model_with_animation_time_is_posed_through_animated_model() -> Result<()> {
        let mut assets = PosedAssets::default();
        let scene = model_object(IDENTITY_M, r#""animation":"Slide","animationTime":0.5"#, &mut assets)?;
        assert_eq!(assets.calls, [(Some("Slide".to_owned()), 0.5, true)], "named clip, looping by default");
        assert_eq!(assets.static_models, 0, "the still model is not loaded for an animated one");
        let Object::Mesh { matrix, .. } = &scene.objects[0] else {
            panic!("a mesh");
        };
        assert_eq!(*matrix, Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)), "the posed part replaces the still one");

        let mut assets = PosedAssets::default();
        model_object(IDENTITY_M, r#""animation":1,"animationTime":2,"animationLoop":false"#, &mut assets)?;
        assert_eq!(assets.calls, [(Some("1".to_owned()), 2.0, false)], "index clip, clamped on request");

        let mut assets = PosedAssets::default();
        model_object(IDENTITY_M, r#""animationTime":0.25"#, &mut assets)?;
        assert_eq!(assets.calls, [(None, 0.25, true)], "no clip named is the loader's default clip");

        let mut assets = PosedAssets::default();
        let moved = "[1,0,0,0,0,1,0,0,0,0,1,0,1,0,0,1]";
        let scene = model_object(moved, r#""animationTime":0.5"#, &mut assets)?;
        let Object::Mesh { matrix, .. } = &scene.objects[0] else {
            panic!("a mesh");
        };
        assert_eq!(
            *matrix,
            Mat4::from_translation(Vec3::new(1.5, 0.0, 0.0)),
            "the Mesh's own transform applies to the pose"
        );

        let mut assets = PosedAssets::default();
        let scene = model_object(IDENTITY_M, "", &mut assets)?;
        assert!(assets.calls.is_empty() && assets.static_models == 1, "a still model never goes through the pose path");
        assert_eq!(scene.objects.len(), 1);
        Ok(())
    }

    #[test]
    fn a_model_animation_needs_a_time_and_a_name_or_index() {
        let error = |fields: &str| {
            let message = model_object(IDENTITY_M, fields, &mut PosedAssets::default())
                .expect_err("an error")
                .message()
                .to_owned();
            assert!(message.contains("Mesh: "), "{message}");
            message
        };
        assert!(error(r#""animation":"Slide""#).contains("model animation needs animationTime"));
        assert!(
            error(r#""animation":1.5,"animationTime":0"#)
                .contains("model animation must be a clip name or index, not 1.5")
        );
        assert!(error(r#""animationTime":"soon""#).contains("model animationTime must be a finite number"));
        assert!(
            error(r#""animationTime":0,"animationLoop":"yes""#).contains("model animationLoop must be true or false")
        );
    }

    #[test]
    fn texture_uv_offset_and_rotation_parse_and_reject_invalid_values() -> Result<()> {
        let json = format!(
            r#"{{
                "camera":{{"position":[0,0,4],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}},
                "objects":[{{
                    "kind":"mesh","component":"Mesh","geometry":"plane","args":[1,1],"matrix":{IDENTITY_M},
                    "material":{{
                        "map":{{"svg":"<svg/>","width":16,"height":16,"repeat":[2,3],"offset":[0.25,-0.5],"rotation":1.5}},
                        "emissiveMap":{{"scene":{{"camera":{{}}}},"width":16,"height":16,"offset":[0.1,0.2],"rotation":0.5}},
                        "normalMap":{{"src":"n.png","offset":[0.5,0.25],"rotation":-0.75}}
                    }}
                }}]
            }}"#
        );
        struct TexAssets;

        impl Assets for TexAssets {
            fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
                Err(Error::new(format!("no model {src}")))
            }

            fn texture(&mut self, _src: &str) -> Result<Arc<Texture>> {
                Ok(Arc::new(Texture::from_srgb_rgba8(1, 1, &[200, 100, 50, 255])?))
            }

            fn svg_texture(
                &mut self,
                _svg: &str,
                _width: u32,
                _height: u32,
                _embeds: &[(String, SvgEmbed)],
            ) -> Result<Arc<Texture>> {
                Ok(Arc::new(Texture::from_srgb_rgba8(1, 1, &[10, 200, 30, 255])?))
            }

            fn scene_texture(&mut self, _scene_json: &str, _width: u32, _height: u32) -> Result<Arc<Texture>> {
                Ok(Arc::new(Texture::from_srgb_rgba8(1, 1, &[30, 40, 220, 255])?))
            }
        }

        let mut assets = TexAssets;
        let scene = parse_scene(&json, &mut assets)?;
        let Object::Mesh { material, .. } = &scene.objects[0] else {
            panic!("mesh");
        };
        let map = material.texture.as_ref().unwrap();
        assert_eq!(map.repeat, Vec2::new(2.0, 3.0));
        assert_eq!(map.offset, Vec2::new(0.25, -0.5));
        assert!((map.rotation - 1.5).abs() < 1e-6);

        let emissive = material.emissive_map.as_ref().unwrap();
        assert_eq!(emissive.offset, Vec2::new(0.1, 0.2));
        assert!((emissive.rotation - 0.5).abs() < 1e-6);

        let normal = material.normal_map.as_ref().unwrap();
        assert_eq!(normal.offset, Vec2::new(0.5, 0.25));
        assert!((normal.rotation + 0.75).abs() < 1e-6);

        for (bad_map, expected) in [
            (r#"{"src":"n.png","offset":["bad",0]}"#, "material map offset must be a finite number"),
            (r#"{"src":"n.png","offset":[1e40,0]}"#, "material map offset must be a finite number"),
            (r#"{"src":"n.png","rotation":"bad"}"#, "material map rotation must be a finite number"),
            (r#"{"src":"n.png","rotation":1e40}"#, "material map rotation must be a finite number"),
        ] {
            let bad_json = format!(
                r#"{{"camera":{{"position":[0,0,4],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}},"objects":[{{"kind":"mesh","component":"Mesh","geometry":"plane","args":[1,1],"matrix":{IDENTITY_M},"material":{{"map":{bad_map}}}}}]}}"#
            );
            let err = parse_scene(&bad_json, &mut assets).expect_err("invalid uv transform").to_string();
            assert!(err.contains(expected), "{err}");
        }
        Ok(())
    }

    #[test]
    fn points_json_parses_defaults_and_rejects_invalid_fields() -> Result<()> {
        let json = format!(
            r#"{{{SCENE_HEAD},"objects":[{{"kind":"points","component":"Points3D","positions":[0,0,0,1,0,0],"matrix":{IDENTITY_M}}}]}}"#
        );
        let scene = parse_scene(&json, &mut StubAssets)?;
        assert_eq!(scene.objects.len(), 1);
        for (bad_obj, label) in [
            (r#"{"kind":"points","positions":[0,0,0,1,0,0],"colors":[[1,0,0]]}"#, "colors length"),
            (r#"{"kind":"points","positions":[0,0,0,1,0,0],"sizes":[0.1]}"#, "sizes length"),
            (r#"{"kind":"points","positions":[0,0,0],"size":-0.2}"#, "size"),
            (r#"{"kind":"points","positions":[[0,0,0]],"matrix":[0,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}"#, "singular"),
        ] {
            let bad = format!(r#"{{{SCENE_HEAD},"objects":[{bad_obj}]}}"#);
            let err = parse_scene(&bad, &mut StubAssets).expect_err(label).to_string();
            assert!(err.contains("Points3D"), "error for {label} should name Points3D: {err}");
        }
        Ok(())
    }

    #[test]
    fn rect_area_light_parses_defaults_and_rejects_invalid_values() -> Result<()> {
        let json = format!(
            r#"{{{SCENE_HEAD},"lights":[{{"type":"rectArea","position":[0,2,4],"target":[0,0,0]}},{{"type":"rectArea","width":4,"height":0.4,"position":[1,2,3],"target":[0,0,0]}}]}}"#
        );
        let scene = parse_scene(&json, &mut StubAssets)?;
        assert_eq!(scene.lights.len(), 2);
        assert!(matches!(scene.lights[0].kind, LightKind::RectArea { width, height } if width == 1.0 && height == 1.0));
        assert!(
            matches!(scene.lights[1].kind, LightKind::RectArea { width, height } if (width - 4.0).abs() < 1e-6 && (height - 0.4).abs() < 1e-6)
        );

        for bad_light in [
            r#"{"type":"rectArea","width":0,"height":1,"position":[0,0,3],"target":[0,0,0]}"#,
            r#"{"type":"rectArea","width":1,"height":-2,"position":[0,0,3],"target":[0,0,0]}"#,
            r#"{"type":"rectArea","width":"bad","height":1,"position":[0,0,3],"target":[0,0,0]}"#,
            r#"{"type":"rectArea","width":2,"height":2,"position":[1,2,3],"target":[1,2,3]}"#,
        ] {
            let bad = format!(r#"{{{SCENE_HEAD},"lights":[{bad_light}]}}"#);
            let err = parse_scene(&bad, &mut StubAssets).expect_err("invalid rectArea light").to_string();
            assert!(err.contains("Light"), "expected Light in error, got: {err}");
        }
        Ok(())
    }

    #[test]
    fn sprite_json_parses_defaults_and_rejects_invalid_fields() -> Result<()> {
        let json = format!(
            r#"{{{SCENE_HEAD},"objects":[{{"kind":"sprite"}},{{"kind":"sprite","position":[1,2,3],"size":[2,0.5],"center":[0,0],"rotation":1.5,"color":[1,0,0],"opacity":0.5,"sizeAttenuation":false,"blending":"additive","depthTest":false}}]}}"#
        );
        let scene = parse_scene(&json, &mut StubAssets)?;
        assert_eq!(scene.objects.len(), 2);
        let Object::Sprite { position, size, center, rotation, color, size_attenuation, blending, depth_test, .. } =
            &scene.objects[0]
        else {
            panic!("expected Sprite");
        };
        assert_eq!(*position, Vec3::ZERO);
        assert_eq!(*size, Vec2::ONE);
        assert_eq!(*center, Vec2::splat(0.5));
        assert_eq!(*rotation, 0.0);
        assert_eq!(*color, Vec4::ONE);
        assert!(*size_attenuation);
        assert_eq!(*blending, Blending::Normal);
        assert!(*depth_test);

        let Object::Sprite { position, size, center, rotation, color, size_attenuation, blending, depth_test, .. } =
            &scene.objects[1]
        else {
            panic!("expected Sprite");
        };
        assert_eq!(*position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(*size, Vec2::new(2.0, 0.5));
        assert_eq!(*center, Vec2::ZERO);
        assert!((rotation - 1.5).abs() < 1e-6);
        assert!((color.w - 0.5).abs() < 1e-6);
        assert!(!*size_attenuation);
        assert_eq!(*blending, Blending::Additive);
        assert!(!*depth_test);

        for (bad_obj, label) in [
            (r#"{"kind":"sprite","size":0}"#, "zero size"),
            (r#"{"kind":"sprite","size":[-1,1]}"#, "negative size"),
            (r#"{"kind":"sprite","size":"bad"}"#, "bad size"),
            (r#"{"kind":"sprite","center":[0]}"#, "center len"),
            (r#"{"kind":"sprite","position":[0,1]}"#, "pos len"),
            (r#"{"kind":"sprite","rotation":"bad"}"#, "rotation"),
            (r#"{"kind":"sprite","opacity":2}"#, "opacity"),
            (r#"{"kind":"sprite","depthTest":"yes"}"#, "depthTest"),
            (r#"{"kind":"sprite","matrix":[0,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}"#, "singular"),
        ] {
            let bad = format!(r#"{{{SCENE_HEAD},"objects":[{bad_obj}]}}"#);
            let err = parse_scene(&bad, &mut StubAssets).expect_err(label).to_string();
            assert!(err.contains("Sprite3D"), "error for {label} should name Sprite3D: {err}");
        }
        Ok(())
    }

    #[test]
    fn edges_json_parses_primitive_model_and_rejects_invalid_fields() -> Result<()> {
        struct ModelAssets;
        impl Assets for ModelAssets {
            fn model(&mut self, src: &str) -> Result<Arc<Vec<ModelPart>>> {
                if src == "cube.glb" {
                    let mesh = Arc::new(geometry::primitive("box", &[1.0, 1.0, 1.0])?);
                    return Ok(Arc::new(vec![ModelPart {
                        mesh,
                        material: Material::default(),
                        matrix: Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)),
                    }]));
                }
                if src == "dense.glb" {
                    let mut mesh = Mesh::default();
                    let count = 17_000u32;
                    for i in 0..count {
                        let base = i * 3;
                        let x = i as f32 * 0.01;
                        mesh.positions.extend([
                            Vec3::new(x, 0.0, 0.0),
                            Vec3::new(x + 0.005, 0.0, 0.0),
                            Vec3::new(x, 0.005, 0.0),
                        ]);
                        mesh.normals.extend([Vec3::Z; 3]);
                        mesh.indices.extend([base, base + 1, base + 2]);
                    }
                    return Ok(Arc::new(vec![ModelPart {
                        mesh: Arc::new(mesh),
                        material: Material::default(),
                        matrix: Mat4::IDENTITY,
                    }]));
                }
                Err(Error::new(format!("no model {src}")))
            }

            fn texture(&mut self, src: &str) -> Result<Arc<Texture>> {
                Err(Error::new(format!("no texture {src}")))
            }
        }

        let mut assets = ModelAssets;
        let prim_json = format!(
            r#"{{{SCENE_HEAD},"objects":[{{"kind":"edges","geometry":"box","args":[1,1,1],"threshold":15,"color":[1,0,0],"width":0.03,"opacity":0.5,"matrix":{IDENTITY_M}}}]}}"#
        );
        let prim_scene = parse_scene(&prim_json, &mut assets)?;
        assert_eq!(prim_scene.objects.len(), 12);
        for obj in &prim_scene.objects {
            let Object::Line { points, width, color, .. } = obj else {
                panic!("edges emits Object::Line");
            };
            assert_eq!(points.len(), 2);
            assert!((*width - 0.03).abs() < 1e-6);
            assert!((color.w - 0.5).abs() < 1e-6);
        }

        let model_json =
            format!(r#"{{{SCENE_HEAD},"objects":[{{"kind":"edges","src":"cube.glb","matrix":{IDENTITY_M}}}]}}"#);
        let model_scene = parse_scene(&model_json, &mut assets)?;
        assert_eq!(model_scene.objects.len(), 12);
        let Object::Line { points, .. } = &model_scene.objects[0] else {
            panic!("model edges emit Object::Line");
        };
        assert!(points[0].x >= 1.4 && points[1].x >= 1.4, "part.matrix translates model edges: {points:?}");

        for (bad_obj, label) in [
            (r#"{"kind":"edges"}"#, "missing both"),
            (r#"{"kind":"edges","geometry":"box","src":"cube.glb"}"#, "both set"),
            (r#"{"kind":"edges","geometry":"box","threshold":-5}"#, "negative threshold"),
            (r#"{"kind":"edges","geometry":"box","threshold":181}"#, "threshold > 180"),
            (r#"{"kind":"edges","geometry":"box","width":0}"#, "zero width"),
            (r#"{"kind":"edges","geometry":"box","opacity":1.5}"#, "opacity > 1"),
            (r#"{"kind":"edges","geometry":"box","matrix":[0,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]}"#, "singular"),
            (r#"{"kind":"edges","src":"dense.glb"}"#, "segment cap"),
        ] {
            let bad = format!(r#"{{{SCENE_HEAD},"objects":[{bad_obj}]}}"#);
            let err = parse_scene(&bad, &mut assets).expect_err(label).to_string();
            assert!(err.contains("Edges3D"), "error for {label} should name Edges3D: {err}");
        }
        Ok(())
    }

    #[test]
    fn json_parses_shadow_radius_and_post_lut_with_strict_validation() -> Result<()> {
        struct LutAssets {
            calls: Vec<String>,
        }
        impl Assets for LutAssets {
            fn model(&mut self, _src: &str) -> Result<Arc<Vec<ModelPart>>> {
                unreachable!()
            }
            fn texture(&mut self, _src: &str) -> Result<Arc<Texture>> {
                unreachable!()
            }
            fn lut(&mut self, src: &str) -> Result<Arc<Lut3D>> {
                self.calls.push(src.to_owned());
                Lut3D::parse("LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").map(Arc::new)
            }
        }
        let mut assets = LutAssets { calls: Vec::new() };
        let cube = "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n";
        let data_uri = format!("data:text/plain;base64,{}", base64::engine::general_purpose::STANDARD.encode(cube));
        let json = format!(
            r#"{{{SCENE_HEAD},"post":{{"lut":"{data_uri}","lutIntensity":0.5}},"lights":[{{"type":"directional","shadowRadius":0.15}}],"objects":[]}}"#
        );
        let scene = parse_scene(&json, &mut assets)?;
        assert!((scene.lights[0].shadow_radius - 0.15).abs() < 1e-6);
        let post = scene.post.expect("post");
        assert!(post.lut.is_some());
        assert!((post.lut_intensity - 0.5).abs() < 1e-6);
        assert!(assets.calls.is_empty());

        let asset_json = format!(r#"{{{SCENE_HEAD},"post":{{"lut":"grade.cube"}},"objects":[]}}"#);
        let scene = parse_scene(&asset_json, &mut assets)?;
        assert_eq!(assets.calls, vec!["grade.cube"]);
        assert!((scene.post.expect("post").lut_intensity - 1.0).abs() < 1e-6);

        let bad_radius = format!(r#"{{{SCENE_HEAD},"lights":[{{"type":"spot","shadowRadius":-0.1}}],"objects":[]}}"#);
        let err = parse_scene(&bad_radius, &mut assets).expect_err("negative shadowRadius").to_string();
        assert!(err.contains("Light") && err.contains("shadowRadius"), "{err}");

        for bad_post in [
            r#"{"lut":""}"#,
            r#"{"lut":42}"#,
            r#"{"lut":"data:text/plain,not-a-cube"}"#,
            r#"{"lutIntensity":-0.1}"#,
            r#"{"lutIntensity":1.2}"#,
        ] {
            let bad = format!(r#"{{{SCENE_HEAD},"post":{bad_post},"objects":[]}}"#);
            let err = parse_scene(&bad, &mut assets).expect_err(bad_post).to_string();
            assert!(err.contains("post") && err.contains("lut"), "{bad_post}: {err}");
        }
        Ok(())
    }
}
