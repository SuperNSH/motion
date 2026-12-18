use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use base64::Engine as _;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

use crate::error::{Error, Result};
use crate::json::ModelPart;
use crate::scene::{AlphaMode, DEFAULT_IOR, Material, Mesh, Texture, TextureFilter, TextureWrap};

pub fn load(bytes: &[u8]) -> Result<Vec<ModelPart>> {
    load_with_base(bytes, None)
}

pub fn load_from_path(path: &Path) -> Result<Vec<ModelPart>> {
    let bytes =
        std::fs::read(path).map_err(|error| Error::new(format!("reading model {}: {error}", path.display())))?;
    load_with_base(&bytes, path.parent())
}

pub fn load_with_base(bytes: &[u8], base: Option<&Path>) -> Result<Vec<ModelPart>> {
    let (gltf, buffers) = open(bytes, base)?;
    let mut cache = TextureCache { buffers: &buffers, base, decoded: HashMap::new(), sampled: HashMap::new() };
    let mut parts = Vec::new();
    for node in scene_roots(&gltf.document) {
        visit(&node, Mat4::IDENTITY, &buffers, &mut cache, &mut parts)?;
    }
    if parts.is_empty() {
        return Err(Error::new("a model has no triangle meshes"));
    }
    Ok(parts)
}

/// Parses a glTF model with its node hierarchy, skins and clips; `load` is the path for still models.
pub fn load_asset(bytes: &[u8]) -> Result<ModelAsset> {
    let (gltf, buffers) = open(bytes, None)?;
    let mut cache = TextureCache { buffers: &buffers, base: None, decoded: HashMap::new(), sampled: HashMap::new() };
    let nodes: Vec<gltf::Node> = gltf.document.nodes().collect();
    let mut parent: Vec<Option<usize>> = vec![None; nodes.len()];
    for node in &nodes {
        for child in node.children() {
            // why: glTF lets a node be listed under several parents; the last one owns it, as in three.js
            parent[child.index()] = Some(node.index());
        }
    }
    let order = hierarchy_order(&parent)?;
    let nodes: Vec<AssetNode> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| AssetNode { parent: parent[index], rest: rest_trs(node) })
        .collect();
    let mut parts = Vec::new();
    for node in scene_roots(&gltf.document) {
        collect_parts(&node, &buffers, &mut cache, &mut parts)?;
    }
    if parts.is_empty() {
        return Err(Error::new("a model has no triangle meshes"));
    }
    let skins: Vec<Skeleton> = gltf.document.skins().map(|skin| skeleton(skin, &buffers)).collect::<Result<_>>()?;
    for part in &parts {
        if let Some(skin) = &part.skin {
            let count = skins[skin.skeleton].joints.len();
            if let Some(joint) = skin.joints.iter().flatten().find(|&&joint| joint as usize >= count) {
                return Err(Error::new(format!("a model skin has {count} joints, but a vertex names joint {joint}")));
            }
        }
    }
    let clips = gltf.document.animations().map(|animation| parse_clip(animation, &buffers)).collect::<Result<_>>()?;
    Ok(ModelAsset { nodes, order, parts, skins, clips })
}

fn open(bytes: &[u8], base: Option<&Path>) -> Result<(gltf::Gltf, Vec<gltf::buffer::Data>)> {
    let mut gltf = gltf::Gltf::from_slice(bytes)
        .map_err(|error| Error::new(format!("a model is not a readable glTF file: {error}")))?;
    let buffers = gltf::import_buffers(&gltf.document, base, gltf.blob.take())
        .map_err(|error| Error::new(format!("a model buffer could not be read: {error}")))?;
    Ok((gltf, buffers))
}

fn scene_roots(document: &gltf::Document) -> Vec<gltf::Node<'_>> {
    match document.default_scene().or_else(|| document.scenes().next()) {
        Some(scene) => scene.nodes().collect(),
        None => document.nodes().collect(),
    }
}

/// A parsed glTF model that can be posed at any time of any of its clips.
pub struct ModelAsset {
    nodes: Vec<AssetNode>,
    order: Vec<usize>,
    parts: Vec<AssetPart>,
    skins: Vec<Skeleton>,
    clips: Vec<AnimationClip>,
}

/// Names a clip of a [`ModelAsset`] by its glTF `name` or by its index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSelector<'a> {
    Name(&'a str),
    Index(usize),
}

struct AnimationClip {
    name: Option<String>,
    duration: f32,
    channels: Vec<Channel>,
}

struct AssetNode {
    parent: Option<usize>,
    rest: Trs,
}

#[derive(Clone, Copy)]
struct Trs {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

impl Trs {
    fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

struct AssetPart {
    mesh: Arc<Mesh>,
    material: Material,
    node: usize,
    skin: Option<SkinWeights>,
}

struct SkinWeights {
    skeleton: usize,
    joints: Vec<[u16; 4]>,
    weights: Vec<Vec4>,
}

struct Skeleton {
    joints: Vec<usize>,
    inverse_bind: Vec<Mat4>,
}

enum Property {
    Translation,
    Rotation,
    Scale,
}

struct Channel {
    node: usize,
    times: Vec<f32>,
    keys: Keys,
}

enum Keys {
    Translation {
        step: bool,
        values: Vec<Vec3>,
    },
    Rotation {
        step: bool,
        values: Vec<Quat>,
    },
    Scale {
        step: bool,
        values: Vec<Vec3>,
    },
    /// Per key: the in-tangent, the value and the out-tangent.
    Spline {
        property: Property,
        values: Vec<Vec3>,
    },
}

impl ModelAsset {
    /// The parts at `time_seconds` of `clip` (`None` is the rest pose). A looping clip wraps its time into
    /// `[0, duration)`; a clamped one holds its first and last keyframes.
    pub fn evaluate(
        &self,
        selector: Option<ClipSelector<'_>>,
        time_seconds: f32,
        looping: bool,
    ) -> Result<Vec<ModelPart>> {
        if !time_seconds.is_finite() {
            return Err(Error::new(format!("a model animation time must be finite, not {time_seconds}")));
        }
        let mut pose: Vec<Trs> = self.nodes.iter().map(|node| node.rest).collect();
        if let Some(selector) = selector {
            let clip = self.clip(selector)?;
            let time = if looping && clip.duration > 0.0 {
                time_seconds.rem_euclid(clip.duration)
            } else {
                time_seconds.clamp(0.0, clip.duration)
            };
            for channel in &clip.channels {
                channel.sample(time, &mut pose[channel.node]);
            }
        }
        let mut world = vec![Mat4::ZERO; self.nodes.len()];
        for &node in &self.order {
            world[node] = self.nodes[node].parent.map_or(Mat4::IDENTITY, |parent| world[parent]) * pose[node].matrix();
        }
        let mut parts = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            let matrix = world[part.node];
            let mesh = match &part.skin {
                None => part.mesh.clone(),
                // why: glTF ignores a skinned mesh node's transform, so the joints are brought back into its space
                // here and the renderer applies that transform again on top
                Some(skin) => Arc::new(skin_mesh(&part.mesh, skin, &self.skins[skin.skeleton], &world, matrix)),
            };
            parts.push(ModelPart { mesh, material: part.material.clone(), matrix });
        }
        Ok(parts)
    }

    fn clip(&self, selector: ClipSelector<'_>) -> Result<&AnimationClip> {
        match selector {
            ClipSelector::Name(name) => {
                self.clips.iter().find(|clip| clip.name.as_deref() == Some(name)).ok_or_else(|| {
                    let mut message = format!("a model has no animation named \"{name}\"");
                    if !self.clips.is_empty() {
                        let names: Vec<String> = self
                            .clips
                            .iter()
                            .enumerate()
                            .map(|(index, clip)| clip.name.clone().unwrap_or_else(|| format!("#{index}")))
                            .collect();
                        message.push_str(&format!("; its animations are {}", names.join(", ")));
                    }
                    Error::new(message)
                })
            }
            ClipSelector::Index(index) => self.clips.get(index).ok_or_else(|| {
                Error::new(format!("a model has {} animations, not one at index {index}", self.clips.len()))
            }),
        }
    }
}

impl Channel {
    fn sample(&self, time: f32, trs: &mut Trs) {
        let next = self.times.partition_point(|&key| key <= time);
        let (left, right, t) = match next {
            0 => (0, 0, 0.0),
            index if index >= self.times.len() => (self.times.len() - 1, self.times.len() - 1, 0.0),
            index => {
                let (left, right) = (index - 1, index);
                (left, right, (time - self.times[left]) / (self.times[right] - self.times[left]))
            }
        };
        match &self.keys {
            Keys::Translation { step, values } => {
                trs.translation = blend(*step, values[left], values[right], t);
            }
            Keys::Rotation { step, values } => {
                trs.rotation = if *step { values[left] } else { values[left].slerp(values[right], t) };
            }
            Keys::Scale { step, values } => {
                trs.scale = blend(*step, values[left], values[right], t);
            }
            Keys::Spline { property, values } => {
                let value = hermite(values, left, right, t, self.times[right] - self.times[left]);
                match property {
                    Property::Translation => trs.translation = value,
                    Property::Rotation => {
                        // why: cubic spline rotations store x, y and z only; w is the positive remainder
                        trs.rotation =
                            Quat::from_xyzw(value.x, value.y, value.z, (1.0 - value.dot(value)).max(0.0).sqrt());
                    }
                    Property::Scale => trs.scale = value,
                }
            }
        }
    }
}

fn blend(step: bool, from: Vec3, to: Vec3, t: f32) -> Vec3 {
    if step { from } else { from.lerp(to, t) }
}

fn hermite(values: &[Vec3], left: usize, right: usize, t: f32, span: f32) -> Vec3 {
    let (start, out_tangent) = (values[3 * left + 1], values[3 * left + 2]);
    let (in_tangent, end) = (values[3 * right], values[3 * right + 1]);
    let t2 = t * t;
    let t3 = t2 * t;
    (2.0 * t3 - 3.0 * t2 + 1.0) * start
        + (t3 - 2.0 * t2 + t) * (span * out_tangent)
        + (-2.0 * t3 + 3.0 * t2) * end
        + (t3 - t2) * (span * in_tangent)
}

fn skin_mesh(source: &Mesh, skin: &SkinWeights, skeleton: &Skeleton, world: &[Mat4], mesh_world: Mat4) -> Mesh {
    let inverse_mesh = mesh_world.inverse();
    let joints: Vec<Mat4> = skeleton
        .joints
        .iter()
        .zip(&skeleton.inverse_bind)
        .map(|(&joint, bind)| inverse_mesh * world[joint] * bind)
        .collect();
    let mut skinned = Mesh {
        positions: Vec::with_capacity(source.positions.len()),
        normals: Vec::with_capacity(source.normals.len()),
        uvs: source.uvs.clone(),
        colors: source.colors.clone(),
        indices: source.indices.clone(),
    };
    for (vertex, (&position, &normal)) in source.positions.iter().zip(&source.normals).enumerate() {
        let [a, b, c, d] = skin.joints[vertex].map(|joint| joints[joint as usize]);
        let weights = skin.weights[vertex];
        let matrix = a * weights.x + b * weights.y + c * weights.z + d * weights.w;
        skinned.positions.push(matrix.transform_point3(position));
        skinned.normals.push((Mat3::from_mat4(matrix) * normal).normalize_or(Vec3::Y));
    }
    skinned
}

fn rest_trs(node: &gltf::Node) -> Trs {
    let (translation, rotation, scale) = node.transform().decomposed();
    Trs {
        translation: Vec3::from_array(translation),
        rotation: Quat::from_array(rotation),
        scale: Vec3::from_array(scale),
    }
}

fn hierarchy_order(parent: &[Option<usize>]) -> Result<Vec<usize>> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); parent.len()];
    for (node, parent) in parent.iter().enumerate() {
        if let Some(parent) = parent {
            children[*parent].push(node);
        }
    }
    let mut order = Vec::with_capacity(parent.len());
    let mut stack: Vec<usize> = (0..parent.len()).rev().filter(|&node| parent[node].is_none()).collect();
    while let Some(node) = stack.pop() {
        order.push(node);
        stack.extend(children[node].iter().rev());
    }
    if order.len() != parent.len() {
        return Err(Error::new("a model's node hierarchy has a cycle"));
    }
    Ok(order)
}

fn skeleton(skin: gltf::Skin, buffers: &[gltf::buffer::Data]) -> Result<Skeleton> {
    let joints: Vec<usize> = skin.joints().map(|joint| joint.index()).collect();
    let get_buffer_data = |buffer: gltf::Buffer| buffers.get(buffer.index()).map(|data| &data.0[..]);
    let inverse_bind: Vec<Mat4> = match skin.reader(get_buffer_data).read_inverse_bind_matrices() {
        Some(matrices) => matrices.map(|matrix| Mat4::from_cols_array_2d(&matrix)).collect(),
        None => vec![Mat4::IDENTITY; joints.len()],
    };
    if inverse_bind.len() != joints.len() {
        return Err(Error::new(format!(
            "a model skin has {} joints and {} inverse bind matrices",
            joints.len(),
            inverse_bind.len()
        )));
    }
    Ok(Skeleton { joints, inverse_bind })
}

fn parse_clip(animation: gltf::Animation, buffers: &[gltf::buffer::Data]) -> Result<AnimationClip> {
    let name = animation.name().map(str::to_owned);
    let label = || name.clone().unwrap_or_else(|| format!("#{}", animation.index()));
    let get_buffer_data = |buffer: gltf::Buffer| buffers.get(buffer.index()).map(|data| &data.0[..]);
    let mut channels = Vec::new();
    let mut duration: f32 = 0.0;
    for channel in animation.channels() {
        let property = match channel.target().property() {
            gltf::animation::Property::Translation => Property::Translation,
            gltf::animation::Property::Rotation => Property::Rotation,
            gltf::animation::Property::Scale => Property::Scale,
            gltf::animation::Property::MorphTargetWeights => continue,
        };
        let sampler = channel.sampler();
        let Some(times) = gltf::accessor::Iter::<f32>::new(sampler.input(), get_buffer_data) else {
            continue;
        };
        let times: Vec<f32> = times.collect();
        if times.is_empty() {
            continue;
        }
        if times.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(Error::new(format!("a model animation {} has keyframe times out of order", label())));
        }
        duration = duration.max(times[times.len() - 1]);
        let keys = match sampler.interpolation() {
            gltf::animation::Interpolation::CubicSpline => Keys::Spline {
                property,
                values: values::<[f32; 3], _>(sampler.output(), get_buffer_data, 3 * times.len(), &label())?
                    .into_iter()
                    .map(Vec3::from_array)
                    .collect(),
            },
            interpolation => {
                let step = interpolation == gltf::animation::Interpolation::Step;
                let vec3s = || {
                    values::<[f32; 3], _>(sampler.output(), get_buffer_data, times.len(), &label())
                        .map(|found| found.into_iter().map(Vec3::from_array).collect())
                };
                match property {
                    Property::Rotation => Keys::Rotation {
                        step,
                        values: values::<[f32; 4], _>(sampler.output(), get_buffer_data, times.len(), &label())?
                            .into_iter()
                            .map(Quat::from_array)
                            .map(Quat::normalize)
                            .collect(),
                    },
                    Property::Translation => Keys::Translation { step, values: vec3s()? },
                    Property::Scale => Keys::Scale { step, values: vec3s()? },
                }
            }
        };
        channels.push(Channel { node: channel.target().node().index(), times, keys });
    }
    Ok(AnimationClip { name, duration, channels })
}

fn values<'a, 's, T: gltf::accessor::Item, F>(
    accessor: gltf::Accessor<'a>,
    get_buffer_data: F,
    expected: usize,
    label: &str,
) -> Result<Vec<T>>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    let Some(items) = gltf::accessor::Iter::<T>::new(accessor, get_buffer_data) else {
        return Err(Error::new(format!("a model animation {label} has a sampler without values")));
    };
    let items: Vec<T> = items.collect();
    if items.len() != expected {
        return Err(Error::new(format!(
            "a model animation {label} has {} values where {expected} are needed",
            items.len()
        )));
    }
    Ok(items)
}

type SamplerKey = (usize, bool, u8, u8, u8);

struct TextureCache<'a> {
    buffers: &'a [gltf::buffer::Data],
    base: Option<&'a Path>,
    decoded: HashMap<(usize, bool), Texture>,
    sampled: HashMap<SamplerKey, Arc<Texture>>,
}

impl TextureCache<'_> {
    fn load_texture(&mut self, texture: gltf::Texture<'_>, linear: bool) -> Result<Arc<Texture>> {
        let image = texture.source();
        let sampler = texture.sampler();
        let wrap_u = map_wrap(sampler.wrap_s());
        let wrap_v = map_wrap(sampler.wrap_t());
        let filter = match sampler.mag_filter() {
            Some(gltf::texture::MagFilter::Nearest) => TextureFilter::Nearest,
            _ => TextureFilter::Linear,
        };
        let key: SamplerKey = (image.index(), linear, wrap_u as u8, wrap_v as u8, filter as u8);
        if let Some(hit) = self.sampled.get(&key) {
            return Ok(hit.clone());
        }
        let decode_key = (image.index(), linear);
        let base_texture = if let Some(decoded) = self.decoded.get(&decode_key) {
            decoded.clone()
        } else {
            let bytes = read_image_bytes(&image, self.buffers, self.base)?;
            let decoded = if linear { Texture::from_encoded_linear(&bytes)? } else { Texture::from_encoded(&bytes)? };
            self.decoded.insert(decode_key, decoded.clone());
            decoded
        };
        let entry = Arc::new(base_texture.with_sampler(wrap_u, wrap_v, filter));
        self.sampled.insert(key, entry.clone());
        Ok(entry)
    }
}

fn map_wrap(mode: gltf::texture::WrappingMode) -> TextureWrap {
    match mode {
        gltf::texture::WrappingMode::ClampToEdge => TextureWrap::ClampToEdge,
        gltf::texture::WrappingMode::MirroredRepeat => TextureWrap::MirroredRepeat,
        gltf::texture::WrappingMode::Repeat => TextureWrap::Repeat,
    }
}

fn read_image_bytes(image: &gltf::Image<'_>, buffers: &[gltf::buffer::Data], base: Option<&Path>) -> Result<Vec<u8>> {
    match image.source() {
        gltf::image::Source::View { view, .. } => {
            let buffer = buffers
                .get(view.buffer().index())
                .ok_or_else(|| Error::new(format!("a model image buffer {} is missing", view.buffer().index())))?;
            let start = view.offset();
            let end =
                start.checked_add(view.length()).ok_or_else(|| Error::new("a model image buffer view overflows"))?;
            buffer
                .0
                .get(start..end)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| Error::new("a model image buffer view extends past its buffer"))
        }
        gltf::image::Source::Uri { uri, .. } => {
            if uri.starts_with("data:") {
                return decode_data_uri(uri);
            }
            let dir = base.ok_or_else(|| {
                Error::new(format!("a model references external texture \"{uri}\" without a base directory"))
            })?;
            let resolved = resolve_uri_path(dir, uri)?;
            std::fs::read(&resolved)
                .map_err(|error| Error::new(format!("reading model texture {}: {error}", resolved.display())))
        }
    }
}

fn resolve_uri_path(base: &Path, uri: &str) -> Result<std::path::PathBuf> {
    if let Some(rest) = uri.strip_prefix("file://") {
        let decoded = percent_decode(rest.as_bytes())?;
        let text = String::from_utf8(decoded)
            .map_err(|_| Error::new(format!("a model texture URI \"{uri}\" is not valid UTF-8")))?;
        return Ok(std::path::PathBuf::from(text));
    }
    if uri.contains(':') {
        return Err(Error::new(format!("a model texture URI \"{uri}\" uses an unsupported scheme")));
    }
    let decoded = percent_decode(uri.as_bytes())?;
    let relative = String::from_utf8(decoded)
        .map_err(|_| Error::new(format!("a model texture URI \"{uri}\" is not valid UTF-8")))?;
    Ok(base.join(relative))
}

pub(crate) fn decode_data_uri(uri: &str) -> Result<Vec<u8>> {
    let rest = uri.strip_prefix("data:").ok_or_else(|| Error::new("expected a data: URI"))?;
    let (meta, payload) = rest.split_once(',').ok_or_else(|| Error::new("a data: URI has no comma"))?;
    if meta.split(';').any(|part| part.eq_ignore_ascii_case("base64")) {
        let compact: String = payload.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(compact.as_bytes())
            .map_err(|error| Error::new(format!("a data: URI has invalid base64: {error}")))
    } else {
        percent_decode(payload.as_bytes())
    }
}

fn percent_decode(input: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            let hi = input.get(index + 1).and_then(|&b| hex_nibble(b));
            let lo = input.get(index + 2).and_then(|&b| hex_nibble(b));
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(Error::new("a URI has an incomplete percent escape"));
            };
            out.push((hi << 4) | lo);
            index += 3;
        } else {
            out.push(input[index]);
            index += 1;
        }
    }
    Ok(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn visit(
    node: &gltf::Node,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    cache: &mut TextureCache<'_>,
    parts: &mut Vec<ModelPart>,
) -> Result<()> {
    let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            let (mesh, material) = load_primitive(&primitive, buffers, cache)?;
            parts.push(ModelPart { mesh, material, matrix });
        }
    }
    for child in node.children() {
        visit(&child, matrix, buffers, cache, parts)?;
    }
    Ok(())
}

fn collect_parts(
    node: &gltf::Node,
    buffers: &[gltf::buffer::Data],
    cache: &mut TextureCache<'_>,
    parts: &mut Vec<AssetPart>,
) -> Result<()> {
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            let (mesh, material) = load_primitive(&primitive, buffers, cache)?;
            let skin = match node.skin() {
                Some(skin) => skin_weights(&primitive, skin.index(), buffers)?,
                None => None,
            };
            parts.push(AssetPart { mesh, material, node: node.index(), skin });
        }
    }
    for child in node.children() {
        collect_parts(&child, buffers, cache, parts)?;
    }
    Ok(())
}

fn load_primitive(
    primitive: &gltf::Primitive,
    buffers: &[gltf::buffer::Data],
    cache: &mut TextureCache<'_>,
) -> Result<(Arc<Mesh>, Material)> {
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        return Err(Error::new("a model uses a primitive that is not a triangle list"));
    }
    let (material, tex_coord) = primitive_material(primitive, cache)?;
    Ok((Arc::new(primitive_mesh(primitive, buffers, tex_coord)?), material))
}

fn primitive_mesh(primitive: &gltf::Primitive, buffers: &[gltf::buffer::Data], tex_coord: u32) -> Result<Mesh> {
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| &data.0[..]));
    let positions: Vec<Vec3> = reader
        .read_positions()
        .ok_or_else(|| Error::new("a model primitive has no positions"))?
        .map(Vec3::from_array)
        .collect();
    let indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..positions.len() as u32).collect(),
    };
    let uvs: Vec<Vec2> = reader
        .read_tex_coords(tex_coord)
        .or_else(|| if tex_coord != 0 { reader.read_tex_coords(0) } else { None })
        .map(|coords| coords.into_f32().map(Vec2::from_array).collect())
        .unwrap_or_default();
    let colors =
        reader.read_colors(0).map(|colors| colors.into_rgba_f32().map(Vec4::from_array).collect()).unwrap_or_default();
    let mesh = match reader.read_normals() {
        Some(normals) => Mesh { normals: normals.map(Vec3::from_array).collect(), positions, uvs, colors, indices },
        None => flat_shaded(&Mesh { positions, uvs, colors, indices, ..Mesh::default() })?,
    };
    mesh.check()?;
    Ok(mesh)
}

fn skin_weights(
    primitive: &gltf::Primitive,
    skeleton: usize,
    buffers: &[gltf::buffer::Data],
) -> Result<Option<SkinWeights>> {
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| &data.0[..]));
    let (Some(joints), Some(weights)) = (reader.read_joints(0), reader.read_weights(0)) else {
        return Ok(None);
    };
    let joints: Vec<[u16; 4]> = joints.into_u16().collect();
    let weights: Vec<Vec4> = weights.into_f32().map(Vec4::from_array).map(normalized_weights).collect();
    if joints.len() != weights.len() {
        return Err(Error::new(format!(
            "a model primitive has {} joint sets and {} weight sets",
            joints.len(),
            weights.len()
        )));
    }
    Ok(Some(SkinWeights { skeleton, joints, weights }))
}

fn normalized_weights(weights: Vec4) -> Vec4 {
    let sum = weights.x + weights.y + weights.z + weights.w;
    // why: exporters round weights, so they are renormalized like three.js does; an unweighted vertex follows joint 0
    if sum > 0.0 { weights / sum } else { Vec4::new(1.0, 0.0, 0.0, 0.0) }
}

fn primitive_material(primitive: &gltf::Primitive, cache: &mut TextureCache<'_>) -> Result<(Material, u32)> {
    let gltf_mat = primitive.material();
    let pbr = gltf_mat.pbr_metallic_roughness();
    let (texture, tex_coord) = match pbr.base_color_texture() {
        Some(info) => (Some(cache.load_texture(info.texture(), false)?), info.tex_coord()),
        None => (None, 0),
    };
    let roughness_map = match pbr.metallic_roughness_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), true)?),
        None => None,
    };
    let normal_map = match gltf_mat.normal_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), true)?),
        None => None,
    };
    let emissive_map = match gltf_mat.emissive_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), false)?),
        None => None,
    };
    let ao_map = match gltf_mat.occlusion_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), true)?),
        None => None,
    };
    let extensions = gltf_mat.extensions();
    let transmission =
        extension_factor(extension(extensions, "KHR_materials_transmission"), "transmissionFactor").unwrap_or(0.0);
    let volume = extension(extensions, "KHR_materials_volume");
    let clearcoat = extension(extensions, "KHR_materials_clearcoat");
    let clearcoat_roughness = clearcoat.map_or(Material::default().clearcoat_roughness, |_| {
        extension_factor(clearcoat, "clearcoatRoughnessFactor").unwrap_or(0.0)
    });
    let emissive_strength =
        extension_factor(extension(extensions, "KHR_materials_emissive_strength"), "emissiveStrength")
            .unwrap_or(1.0)
            .max(0.0);
    let unlit = extension(extensions, "KHR_materials_unlit").is_some();
    let alpha_mode = match gltf_mat.alpha_mode() {
        gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
        gltf::material::AlphaMode::Mask => AlphaMode::Mask { cutoff: gltf_mat.alpha_cutoff().unwrap_or(0.5) },
        gltf::material::AlphaMode::Blend => AlphaMode::Blend,
    };
    let metalness_from_roughness = roughness_map.is_some();
    let material = Material {
        color: Vec4::from_array(pbr.base_color_factor()),
        metalness: pbr.metallic_factor(),
        roughness: pbr.roughness_factor().max(0.04),
        clearcoat: extension_factor(clearcoat, "clearcoatFactor").unwrap_or(0.0),
        clearcoat_roughness,
        emissive: Vec3::from_array(gltf_mat.emissive_factor()) * emissive_strength,
        double_sided: gltf_mat.double_sided(),
        unlit,
        alpha_mode,
        texture,
        emissive_map,
        normal_map,
        roughness_map,
        metalness_from_roughness,
        ao_map,
        transmission,
        ior: extension_factor(extension(extensions, "KHR_materials_ior"), "ior").unwrap_or(DEFAULT_IOR),
        thickness: volume.and_then(|volume| extension_factor(Some(volume), "thicknessFactor")).unwrap_or(0.0),
        attenuation_color: volume.and_then(|volume| extension_color(volume, "attenuationColor")).unwrap_or(Vec3::ONE),
        attenuation_distance: volume
            .and_then(|volume| extension_factor(Some(volume), "attenuationDistance"))
            .unwrap_or(f32::INFINITY),
        ..Material::default()
    };
    material.check().map_err(|error| {
        Error::new(format!("a model material {:?}: {}", gltf_mat.name().unwrap_or(""), error.message()))
    })?;
    Ok((material, tex_coord))
}

fn extension<'a>(
    extensions: Option<&'a serde_json::Map<String, serde_json::Value>>,
    name: &str,
) -> Option<&'a serde_json::Value> {
    extensions?.get(name)
}

fn extension_factor(extension: Option<&serde_json::Value>, key: &str) -> Option<f32> {
    extension?.get(key)?.as_f64().map(|value| value as f32)
}

fn extension_color(extension: &serde_json::Value, key: &str) -> Option<Vec3> {
    let channels = extension.get(key)?.as_array()?;
    Some(Vec3::new(
        channels.first()?.as_f64()? as f32,
        channels.get(1)?.as_f64()? as f32,
        channels.get(2)?.as_f64()? as f32,
    ))
}

fn flat_shaded(source: &Mesh) -> Result<Mesh> {
    if !source.indices.len().is_multiple_of(3) {
        return Err(Error::new("a model primitive has an index count that is not a multiple of three"));
    }
    let mut mesh = Mesh::default();
    for tri in source.indices.as_chunks::<3>().0 {
        let corners = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [a, b, c] = corners.map(|corner| source.positions[corner]);
        let normal = (b - a).cross(c - a).normalize_or(Vec3::Y);
        for corner in corners {
            mesh.positions.push(source.positions[corner]);
            mesh.normals.push(normal);
            if !source.uvs.is_empty() {
                mesh.uvs.push(source.uvs[corner]);
            }
            if !source.colors.is_empty() {
                mesh.colors.push(source.colors[corner]);
            }
            mesh.indices.push(mesh.positions.len() as u32 - 1);
        }
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::*;
    use crate::render;
    use crate::scene::{Camera, Environment, Light, LightKind, Object, Scene};

    fn png_bytes(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().expect("header").write_image_data(rgba).expect("png");
        out
    }

    fn jpeg_bytes(width: u32, height: u32, rgb: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::new();
        let buffer = image::RgbImage::from_raw(width, height, rgb).expect("rgb");
        image::DynamicImage::ImageRgb8(buffer)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Jpeg)
            .expect("jpeg");
        out
    }

    fn quad_bin() -> (Vec<u8>, usize, usize, usize) {
        let positions: [[f32; 3]; 4] = [[-1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0]];
        let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let indices: [u16; 6] = [0, 2, 1, 0, 3, 2];
        let mut bytes = Vec::new();
        for p in positions {
            for c in p {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let uv_offset = bytes.len();
        for uv in uvs {
            for c in uv {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let idx_offset = bytes.len();
        for i in indices {
            bytes.extend_from_slice(&i.to_le_bytes());
        }
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
        (bytes, uv_offset, idx_offset, positions.len() * 12)
    }

    const TEXTURED_MATERIAL: &str = r#"{"doubleSided": true, "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0, "roughnessFactor": 1}}"#;

    fn build_gltf_json(
        buf_len: usize,
        buf_uri: Option<&str>,
        uv_offset: usize,
        idx_offset: usize,
        pos_len: usize,
        img_json: &str,
        extra_views: &str,
        material_json: &str,
    ) -> String {
        let buffer_obj = match buf_uri {
            Some(uri) => format!(r#"{{"byteLength":{buf_len},"uri":"{uri}"}}"#),
            None => format!(r#"{{"byteLength":{buf_len}}}"#),
        };
        let media = if img_json.is_empty() {
            String::new()
        } else {
            format!(
                r#"  "textures": [{{"source": 0, "sampler": 0}}],
  "samplers": [{{"wrapS": 33071, "wrapT": 33071, "magFilter": 9728}}],
  "images": [{img_json}],
  "#
            )
        };
        format!(
            r#"{{
  "asset": {{"version": "2.0"}},
  "scene": 0,
  "scenes": [{{"nodes": [0]}}],
  "nodes": [{{"mesh": 0}}],
  "meshes": [{{
    "primitives": [{{
      "attributes": {{"POSITION": 0, "TEXCOORD_0": 1}},
      "indices": 2,
      "material": 0,
      "mode": 4
    }}]
  }}],
  "materials": [{material_json}],
{media}  "accessors": [
    {{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-1,-1,0], "max": [1,1,0]}},
    {{"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC2"}},
    {{"bufferView": 2, "componentType": 5123, "count": 6, "type": "SCALAR"}}
  ],
  "bufferViews": [
    {{"buffer": 0, "byteOffset": 0, "byteLength": {pos_len}}},
    {{"buffer": 0, "byteOffset": {uv_offset}, "byteLength": 32}},
    {{"buffer": 0, "byteOffset": {idx_offset}, "byteLength": 12}}{extra_views}
  ],
  "buffers": [{buffer_obj}]
}}"#
        )
    }

    fn build_glb(json_text: &str, bin: &[u8]) -> Vec<u8> {
        let mut json_chunk = json_text.as_bytes().to_vec();
        while !json_chunk.len().is_multiple_of(4) {
            json_chunk.push(b' ');
        }
        let mut bin_chunk = bin.to_vec();
        while !bin_chunk.len().is_multiple_of(4) {
            bin_chunk.push(0);
        }
        let total_len = 12 + 8 + json_chunk.len() + 8 + bin_chunk.len();
        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total_len as u32).to_le_bytes());
        out.extend_from_slice(&(json_chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&json_chunk);
        out.extend_from_slice(&(bin_chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin_chunk);
        out
    }

    fn scene_of(parts: Vec<ModelPart>) -> Scene {
        Scene {
            camera: Camera { position: Vec3::new(0.0, 0.0, 2.5), ..Camera::default() },
            environment: Environment::None,
            tone_mapping: crate::scene::ToneMapping::Linear,
            lights: vec![Light { kind: LightKind::Ambient, intensity: 1.0, ..Light::default() }],
            antialias: 1,
            objects: parts
                .into_iter()
                .map(|part| Object::Mesh { mesh: part.mesh, matrix: part.matrix, material: part.material })
                .collect(),
            ..Scene::default()
        }
    }

    fn render_parts(parts: Vec<ModelPart>) -> crate::render::Image {
        render::render(&scene_of(parts), 64, 64, 1).expect("renders")
    }

    fn at(image: &crate::render::Image, x: u32, y: u32) -> [u8; 4] {
        let off = ((y * image.width + x) * 4) as usize;
        image.rgba[off..off + 4].try_into().expect("pixel")
    }

    #[test]
    fn gltf_loads_and_renders_data_uri_png_and_jpeg_textures() -> Result<()> {
        let b64 = |data: &[u8]| base64::engine::general_purpose::STANDARD.encode(data);
        let (geom_bytes, uv_offset, idx_offset, pos_len) = quad_bin();
        let buf_uri = format!("data:application/octet-stream;base64,{}", b64(&geom_bytes));

        let png = png_bytes(1, 2, &[255, 0, 0, 255, 0, 0, 255, 255]);
        let png_uri = format!("data:image/png;base64,{}", b64(&png));
        let png_img = format!(r#"{{"uri":"{png_uri}"}}"#);
        let gltf_png = build_gltf_json(
            geom_bytes.len(),
            Some(&buf_uri),
            uv_offset,
            idx_offset,
            pos_len,
            &png_img,
            "",
            TEXTURED_MATERIAL,
        );
        let parts = load(gltf_png.as_bytes())?;
        let texture = parts[0].material.texture.as_ref().expect("png texture loaded");
        assert_eq!(texture.wrap_u, TextureWrap::ClampToEdge);
        assert_eq!(texture.filter, TextureFilter::Nearest);
        let img = render_parts(parts);
        let top = at(&img, 32, 20);
        let bottom = at(&img, 32, 44);
        assert!(top[0] > 200 && top[2] < 20, "top half shows red texel: {top:?}");
        assert!(bottom[2] > 200 && bottom[0] < 20, "bottom half shows blue texel: {bottom:?}");

        let jpg = jpeg_bytes(1, 2, vec![0, 255, 0, 0, 0, 255]);
        let jpg_uri = format!("data:image/jpeg;base64,{}", b64(&jpg));
        let jpg_img = format!(r#"{{"uri":"{jpg_uri}"}}"#);
        let gltf_jpg = build_gltf_json(
            geom_bytes.len(),
            Some(&buf_uri),
            uv_offset,
            idx_offset,
            pos_len,
            &jpg_img,
            "",
            TEXTURED_MATERIAL,
        );
        let img_jpg = render_parts(load(gltf_jpg.as_bytes())?);
        let top_g = at(&img_jpg, 32, 20);
        let bottom_b = at(&img_jpg, 32, 44);
        assert!(top_g[1] > 180 && top_g[0] < 40, "top half shows green JPEG texel: {top_g:?}");
        assert!(bottom_b[2] > 180 && bottom_b[0] < 40, "bottom half shows blue JPEG texel: {bottom_b:?}");
        Ok(())
    }

    #[test]
    fn glb_loads_and_renders_buffer_view_embedded_texture() -> Result<()> {
        let (mut bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let img_offset = bin.len();
        let png = png_bytes(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        let img_len = png.len();
        bin.extend_from_slice(&png);
        let extra = format!(r#", {{"buffer": 0, "byteOffset": {img_offset}, "byteLength": {img_len}}}"#);
        let json = build_gltf_json(
            bin.len(),
            None,
            uv_offset,
            idx_offset,
            pos_len,
            r#"{"bufferView":3,"mimeType":"image/png"}"#,
            &extra,
            TEXTURED_MATERIAL,
        );
        let glb = build_glb(&json, &bin);
        let parts = load(&glb)?;
        let img = render_parts(parts);
        let left = at(&img, 20, 32);
        let right = at(&img, 44, 32);
        assert!(left[0] > 200 && left[1] < 20, "left half red from GLB bufferView: {left:?}");
        assert!(right[1] > 200 && right[0] < 20, "right half green from GLB bufferView: {right:?}");
        Ok(())
    }

    struct ScopedTempDir(PathBuf);

    impl Drop for ScopedTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn external_texture_uri_loads_relative_to_model_path() -> Result<()> {
        let unique = format!(
            "nsh-motion-3d-gltf-{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("time").as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(dir.join("textures")).expect("create dir");
        let _guard = ScopedTempDir(dir.clone());

        let (geom_bytes, uv_offset, idx_offset, pos_len) = quad_bin();
        std::fs::write(dir.join("quad.bin"), &geom_bytes).expect("write bin");
        let png = png_bytes(1, 2, &[0, 0, 255, 255, 255, 255, 0, 255]);
        std::fs::write(dir.join("textures/albedo.png"), &png).expect("write png");

        let gltf = build_gltf_json(
            geom_bytes.len(),
            Some("quad.bin"),
            uv_offset,
            idx_offset,
            pos_len,
            r#"{"uri":"textures/albedo.png"}"#,
            "",
            TEXTURED_MATERIAL,
        );
        let model_path = dir.join("quad.gltf");
        std::fs::write(&model_path, gltf.as_bytes()).expect("write gltf");

        assert!(load(&std::fs::read(&model_path).expect("read")).is_err());

        let parts = load_from_path(&model_path)?;
        let img = render_parts(parts);
        let top = at(&img, 32, 20);
        let bottom = at(&img, 32, 44);
        assert!(top[2] > 200 && top[0] < 20, "external blue top: {top:?}");
        assert!(bottom[0] > 200 && bottom[1] > 200 && bottom[2] < 20, "external yellow bottom: {bottom:?}");
        Ok(())
    }

    #[test]
    fn gltf_transmission_ior_volume_and_clearcoat_extensions_map_to_the_material() -> Result<()> {
        let (bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let glass = r#"{"name":"BakuGlass","doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[0.92,0.96,1.0,1.0],"metallicFactor":0,"roughnessFactor":0.04},"extensions":{"KHR_materials_transmission":{"transmissionFactor":0.55},"KHR_materials_ior":{"ior":1.52},"KHR_materials_volume":{"thicknessFactor":0.4,"attenuationColor":[0.2,0.9,0.5],"attenuationDistance":0.8},"KHR_materials_clearcoat":{"clearcoatFactor":0.6,"clearcoatRoughnessFactor":0.03}}}"#;
        let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", glass);
        let parts = load(&build_glb(&json, &bin))?;
        let material = &parts[0].material;
        assert_eq!(material.alpha_mode, AlphaMode::Opaque, "transmission does not touch the glTF alpha mode");
        assert!((material.transmission - 0.55).abs() < 1e-6, "transmissionFactor: {}", material.transmission);
        assert!((material.ior - 1.52).abs() < 1e-6, "KHR_materials_ior: {}", material.ior);
        assert!((material.thickness - 0.4).abs() < 1e-6, "thicknessFactor: {}", material.thickness);
        assert!((material.attenuation_color - Vec3::new(0.2, 0.9, 0.5)).length() < 1e-6, "attenuationColor");
        assert!((material.attenuation_distance - 0.8).abs() < 1e-6, "attenuationDistance");
        assert!(
            (material.color.truncate() - Vec3::new(0.92, 0.96, 1.0)).length() < 1e-6,
            "the base colour is kept as the transmission tint: {:?}",
            material.color
        );
        assert_eq!(material.color.w, 1.0, "the base alpha is kept");
        assert!(material.is_transparent(), "a transmissive surface draws after the opaques it refracts");
        assert!((material.clearcoat - 0.6).abs() < 1e-6, "clearcoatFactor: {}", material.clearcoat);
        assert!(
            (material.clearcoat_roughness - 0.03).abs() < 1e-6,
            "clearcoatRoughnessFactor: {}",
            material.clearcoat_roughness
        );
        assert_eq!(material.metalness, 0.0);
        assert!(material.double_sided);
        let mut scene = scene_of(parts);
        scene.background = Some(Vec4::new(0.0, 0.0, 1.0, 1.0));
        let img = render::render(&scene, 64, 64, 1).expect("renders");
        let centre = at(&img, 32, 20);
        assert_eq!(centre[3], 255, "the backdrop shows through the glass at full alpha: {centre:?}");
        assert!(
            centre[0] > 150 && centre[2] < 250,
            "the glass body is opaque and its volume tints the backdrop: {centre:?}"
        );

        let plain = r#"{"pbrMetallicRoughness":{"baseColorFactor":[1,1,1,1]},"extensions":{}}"#;
        let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", plain);
        let material = &load(&build_glb(&json, &bin))?[0].material;
        assert_eq!((material.transmission, material.ior, material.thickness), (0.0, 1.5, 0.0), "defaults");
        assert_eq!(material.attenuation_color, Vec3::ONE);
        assert!(material.attenuation_distance.is_infinite());
        Ok(())
    }

    #[test]
    fn an_out_of_range_gltf_ior_fails_the_load_naming_the_material() -> Result<()> {
        let (bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let glass = r#"{"name":"BakuGlass","pbrMetallicRoughness":{"baseColorFactor":[1,1,1,1]},"extensions":{"KHR_materials_transmission":{"transmissionFactor":1},"KHR_materials_ior":{"ior":0.7}}}"#;
        let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", glass);
        let message = match load(&build_glb(&json, &bin)) {
            Err(error) => error.message().to_owned(),
            Ok(_) => panic!("ior 0.7 loads"),
        };
        assert!(message.contains("BakuGlass") && message.contains("ior") && message.contains("0.7"), "{message}");
        Ok(())
    }

    #[test]
    fn gltf_emissive_strength_and_unlit_extensions_map_to_material() -> Result<()> {
        let (bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let neon = r#"{"name":"Neon","emissiveFactor":[0.5,1.0,0.2],"extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":4.0},"KHR_materials_unlit":{}}}"#;
        let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", neon);
        let parts = load(&build_glb(&json, &bin))?;
        let material = &parts[0].material;
        assert!(material.unlit, "KHR_materials_unlit maps to unlit");
        assert!((material.emissive - Vec3::new(2.0, 4.0, 0.8)).length() < 1e-6, "emissiveStrength scales emissive");
        Ok(())
    }

    #[test]
    fn gltf_pbr_textures_load_with_correct_color_space_and_metalness_packing() -> Result<()> {
        let (mut bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let png = png_bytes(1, 1, &[128, 128, 255, 255]);
        let img_offset = bin.len();
        bin.extend_from_slice(&png);
        let img_view = format!(r#",{{"buffer":0,"byteOffset":{img_offset},"byteLength":{}}}"#, png.len());
        let mat = r#"{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicRoughnessTexture":{"index":0}},"normalTexture":{"index":0},"emissiveTexture":{"index":0},"occlusionTexture":{"index":0}}"#;
        let json = build_gltf_json(
            bin.len(),
            None,
            uv_offset,
            idx_offset,
            pos_len,
            r#"{"bufferView":3,"mimeType":"image/png"}"#,
            &img_view,
            mat,
        );
        let parts = load(&build_glb(&json, &bin))?;
        let material = &parts[0].material;
        assert!(material.texture.as_ref().is_some_and(|t| !t.linear), "baseColorTexture is sRGB");
        assert!(material.emissive_map.as_ref().is_some_and(|t| !t.linear), "emissiveTexture is sRGB");
        assert!(material.roughness_map.as_ref().is_some_and(|t| t.linear), "metallicRoughnessTexture is linear");
        assert!(material.metalness_from_roughness, "glTF metallicRoughnessTexture enables G/B unpacking");
        assert!(material.normal_map.as_ref().is_some_and(|t| t.linear), "normalTexture is linear");
        assert!(material.ao_map.as_ref().is_some_and(|t| t.linear), "occlusionTexture is linear");
        Ok(())
    }

    struct Bin {
        bytes: Vec<u8>,
        views: Vec<Value>,
        accessors: Vec<Value>,
    }

    impl Bin {
        fn new() -> Self {
            Self { bytes: Vec::new(), views: Vec::new(), accessors: Vec::new() }
        }

        fn push(&mut self, component_type: u64, kind: &str, count: usize, raw: &[u8]) -> usize {
            while !self.bytes.len().is_multiple_of(4) {
                self.bytes.push(0);
            }
            self.views.push(json!({"buffer": 0, "byteOffset": self.bytes.len(), "byteLength": raw.len()}));
            self.bytes.extend_from_slice(raw);
            self.accessors.push(json!({
                "bufferView": self.views.len() - 1,
                "componentType": component_type,
                "count": count,
                "type": kind
            }));
            self.accessors.len() - 1
        }

        fn f32(&mut self, kind: &str, values: &[f32]) -> usize {
            let components = match kind {
                "SCALAR" => 1,
                "VEC3" => 3,
                "VEC4" => 4,
                "MAT4" => 16,
                _ => unreachable!("a fixture accessor type"),
            };
            let raw: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
            self.push(5126, kind, values.len() / components, &raw)
        }

        fn positions(&mut self, values: &[f32]) -> usize {
            let accessor = self.f32("VEC3", values);
            let bounds = |pick: fn(f32, f32) -> f32| {
                (0..3)
                    .map(|axis| values.iter().skip(axis).step_by(3).copied().reduce(pick).expect("a position"))
                    .collect::<Vec<f32>>()
            };
            self.accessors[accessor]["min"] = json!(bounds(f32::min));
            self.accessors[accessor]["max"] = json!(bounds(f32::max));
            accessor
        }

        fn u16(&mut self, kind: &str, values: &[u16]) -> usize {
            let components = if kind == "VEC4" { 4 } else { 1 };
            let raw: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
            self.push(5123, kind, values.len() / components, &raw)
        }

        fn glb(&self, mut document: Value) -> Vec<u8> {
            document["accessors"] = json!(self.accessors);
            document["bufferViews"] = json!(self.views);
            document["buffers"] = json!([{"byteLength": self.bytes.len()}]);
            build_glb(&document.to_string(), &self.bytes)
        }
    }

    const QUAD_POSITIONS: [f32; 12] = [-0.5, 0.5, 0.0, 0.5, 0.5, 0.0, 0.5, -0.5, 0.0, -0.5, -0.5, 0.0];
    fn red_material() -> Value {
        json!({"pbrMetallicRoughness": {"baseColorFactor": [1.0, 0.0, 0.0, 1.0]}})
    }

    fn quad(bin: &mut Bin, positions: &[f32], extra: &[(&str, usize)]) -> Value {
        let positions = bin.positions(positions);
        let indices = bin.u16("SCALAR", &[0, 2, 1, 0, 3, 2]);
        let mut attributes = json!({"POSITION": positions});
        for (name, accessor) in extra {
            attributes[*name] = json!(accessor);
        }
        json!({"primitives": [{"attributes": attributes, "indices": indices, "material": 0, "mode": 4}]})
    }

    /// A quad on `node 0`, a child of `node 1`, with the clips "Bounce" (a linear translation and rotation and a
    /// step scale) and "Spline" (a cubic spline translation).
    fn bounce_model(parent_x: f32) -> Vec<u8> {
        let mut bin = Bin::new();
        let three_keys = bin.f32("SCALAR", &[0.0, 1.0, 2.0]);
        let two_keys = bin.f32("SCALAR", &[0.0, 1.0]);
        let translations = bin.f32("VEC3", &[0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0]);
        let (sin, cos) = (45.0f32.to_radians().sin(), 45.0f32.to_radians().cos());
        let rotations = bin.f32("VEC4", &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, sin, cos]);
        let scales = bin.f32("VEC3", &[1.0, 1.0, 1.0, 2.0, 2.0, 2.0]);
        let spline = bin
            .f32("VEC3", &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        let mesh = quad(&mut bin, &QUAD_POSITIONS, &[]);
        bin.glb(json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [1]}],
            "nodes": [{"mesh": 0}, {"translation": [parent_x, 0.0, 0.0], "children": [0]}],
            "meshes": [mesh],
            "materials": [red_material()],
            "animations": [
                {
                    "name": "Bounce",
                    "samplers": [
                        {"input": three_keys, "interpolation": "LINEAR", "output": translations},
                        {"input": two_keys, "interpolation": "LINEAR", "output": rotations},
                        {"input": two_keys, "interpolation": "STEP", "output": scales}
                    ],
                    "channels": [
                        {"sampler": 0, "target": {"node": 0, "path": "translation"}},
                        {"sampler": 1, "target": {"node": 0, "path": "rotation"}},
                        {"sampler": 2, "target": {"node": 0, "path": "scale"}}
                    ]
                },
                {
                    "name": "Spline",
                    "samplers": [{"input": two_keys, "interpolation": "CUBICSPLINE", "output": spline}],
                    "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]
                }
            ]
        }))
    }

    #[test]
    fn node_animation_interpolates_translation_rotation_and_scale_by_name_and_index() -> Result<()> {
        let asset = load_asset(&bounce_model(10.0))?;
        let at = |selector, time| asset.evaluate(Some(selector), time, false).map(|parts| parts[0].matrix);
        let half = at(ClipSelector::Name("Bounce"), 0.5)?;
        assert_eq!(half.transform_point3(Vec3::ZERO), Vec3::new(10.0, 1.0, 0.0), "half way up, under the parent");
        let y = half.transform_vector3(Vec3::Y);
        let diagonal = Vec3::new(-std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2, 0.0);
        assert!((y - diagonal).length() < 1e-5, "half way through a 90° turn about Z: {y}");
        assert!((half.transform_vector3(Vec3::X).length() - 1.0).abs() < 1e-6, "a step scale holds 1 before its key");

        let end = at(ClipSelector::Name("Bounce"), 1.0)?;
        assert_eq!(end.transform_point3(Vec3::ZERO), Vec3::new(10.0, 2.0, 0.0));
        assert!((end.transform_vector3(Vec3::Y).normalize() - -Vec3::X).length() < 1e-5, "90° about Z turns Y onto -X");
        assert!((end.transform_vector3(Vec3::X).length() - 2.0).abs() < 1e-6, "the step scale is 2 at its key");

        assert_eq!(at(ClipSelector::Index(0), 1.5)?, at(ClipSelector::Name("Bounce"), 1.5)?, "index 0 is Bounce");
        assert_eq!(at(ClipSelector::Index(0), -3.0)?, at(ClipSelector::Name("Bounce"), 0.0)?, "before the first key");
        assert_eq!(at(ClipSelector::Index(0), 9.0)?, at(ClipSelector::Name("Bounce"), 2.0)?, "after the last key");
        let rest = asset.evaluate(None, 9.0, true)?;
        assert_eq!(rest[0].matrix, Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)), "no clip is the rest pose");
        let posed = asset.evaluate(Some(ClipSelector::Index(0)), 0.5, false)?;
        assert!(Arc::ptr_eq(&rest[0].mesh, &posed[0].mesh), "a rigid part keeps its parsed mesh");
        Ok(())
    }

    #[test]
    fn looping_wraps_time_and_clamping_holds_the_end_keys() -> Result<()> {
        let asset = load_asset(&bounce_model(10.0))?;
        let at = |time: f32, looping: bool| {
            asset.evaluate(Some(ClipSelector::Name("Bounce")), time, looping).map(|parts| parts[0].matrix)
        };
        assert_eq!(at(2.5, true)?, at(0.5, true)?, "a looping clip wraps 2.5 s of a 2 s clip to 0.5 s");
        assert_eq!(at(-0.5, true)?, at(1.5, true)?, "a negative time wraps to the end of the loop");
        assert_eq!(at(2.0, true)?, at(0.0, true)?, "the end of the loop is its start");
        assert_eq!(at(2.5, false)?, at(2.0, false)?, "a clamped clip holds its last key");
        assert_eq!(at(-0.5, false)?, at(0.0, false)?, "a clamped clip holds its first key");
        assert_eq!(at(2.5, false)?.transform_point3(Vec3::ZERO), Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(at(1.5, true)?.transform_point3(Vec3::ZERO).y, 1.0);
        assert!(error_of(asset.evaluate(Some(ClipSelector::Name("Bounce")), f32::NAN, true)).contains("finite"));
        Ok(())
    }

    #[test]
    fn rotation_slerp_takes_the_shortest_arc_and_a_cubic_spline_bends_through_its_tangents() -> Result<()> {
        let mut bin = Bin::new();
        let times = bin.f32("SCALAR", &[0.0, 1.0]);
        let (sin, cos) = (85.0f32.to_radians().sin(), 85.0f32.to_radians().cos());
        let turn = bin.f32("VEC4", &[0.0, 0.0, sin, cos, 0.0, 0.0, -sin, cos]);
        let mesh = quad(&mut bin, &QUAD_POSITIONS, &[]);
        let glb = bin.glb(json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [mesh],
            "materials": [red_material()],
            "animations": [{"samplers": [{"input": times, "interpolation": "LINEAR", "output": turn}],
                            "channels": [{"sampler": 0, "target": {"node": 0, "path": "rotation"}}]}]
        }));
        let asset = load_asset(&glb)?;
        let x = asset.evaluate(Some(ClipSelector::Index(0)), 0.5, false)?[0].matrix.transform_vector3(Vec3::X);
        assert!((x - -Vec3::X).length() < 1e-4, "170° to -170° about Z slerps through 180°, not 0°: {x}");

        let asset = load_asset(&bounce_model(0.0))?;
        let by_index = asset.evaluate(Some(ClipSelector::Index(1)), 0.5, false)?;
        let by_name = asset.evaluate(Some(ClipSelector::Name("Spline")), 0.5, false)?;
        assert_eq!(by_index[0].matrix, by_name[0].matrix, "index 1 is the Spline clip");
        let point = by_index[0].matrix.transform_point3(Vec3::ZERO);
        assert!(
            (point.y - 0.875).abs() < 1e-5 && point.x == 0.0,
            "half way: 0.5·(p0 + p1) + span/8·(out0 − in1) = 0.875: {point}"
        );
        let start = asset.evaluate(Some(ClipSelector::Index(1)), 0.0, false)?[0].matrix;
        assert_eq!(start.transform_point3(Vec3::ZERO), Vec3::ZERO, "a spline passes through its keys");
        Ok(())
    }

    const STRIP_POSITIONS: [f32; 12] = [-0.25, 1.0, 0.0, 0.25, 1.0, 0.0, 0.25, 0.0, 0.0, -0.25, 0.0, 0.0];

    /// A quad skinned to a two-joint chain beside it in the scene: the top vertices are half `joint 0` and half
    /// `joint 1`, the bottom ones follow `joint 0`; the clip "Swing" turns `joint 1` 45° about Z.
    fn skinned_model(mesh_x: f32) -> Vec<u8> {
        let mut bin = Bin::new();
        let normals = bin.f32("VEC3", &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let joints = bin.u16("VEC4", &[0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let weights =
            bin.f32("VEC4", &[0.5, 0.5, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let bind = bin.f32(
            "MAT4",
            &[
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 1.0,
            ],
        );
        let times = bin.f32("SCALAR", &[0.0, 1.0]);
        let (sin, cos) = (22.5f32.to_radians().sin(), 22.5f32.to_radians().cos());
        let swing = bin.f32("VEC4", &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, sin, cos]);
        let mesh =
            quad(&mut bin, &STRIP_POSITIONS, &[("NORMAL", normals), ("JOINTS_0", joints), ("WEIGHTS_0", weights)]);
        bin.glb(json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0, 1]}],
            "nodes": [
                {"mesh": 0, "skin": 0, "translation": [mesh_x, 0.0, 0.0]},
                {"children": [2]},
                {"translation": [0.0, 1.0, 0.0]}
            ],
            "meshes": [mesh],
            "skins": [{"joints": [1, 2], "inverseBindMatrices": bind}],
            "materials": [red_material()],
            "animations": [{"name": "Swing", "samplers": [{"input": times, "interpolation": "LINEAR", "output": swing}],
                            "channels": [{"sampler": 0, "target": {"node": 2, "path": "rotation"}}]}]
        }))
    }

    fn error_of<T>(result: Result<T>) -> String {
        result.err().expect("an error").message().to_owned()
    }

    fn near(a: Vec3, b: Vec3, what: &str) {
        assert!((a - b).length() < 1e-5, "{what}: {a} vs {b}");
    }

    #[test]
    fn skinned_mesh_blends_joint_matrices_for_positions_and_normals() -> Result<()> {
        let asset = load_asset(&skinned_model(10.0))?;
        let bind = asset.evaluate(Some(ClipSelector::Name("Swing")), 0.0, true)?;
        assert_eq!(
            bind[0].matrix,
            Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            "a skinned part keeps its node's transform"
        );
        for (posed, source) in bind[0].mesh.positions.iter().zip(STRIP_POSITIONS.as_chunks::<3>().0) {
            near(
                *posed + Vec3::new(10.0, 0.0, 0.0),
                Vec3::from_array(*source),
                "the bind pose leaves every vertex where it was",
            );
        }
        for normal in &bind[0].mesh.normals {
            near(*normal, Vec3::X, "the bind pose leaves every normal where it was");
        }

        let half = asset.evaluate(Some(ClipSelector::Name("Swing")), 0.5, true)?;
        let world =
            |parts: &[ModelPart], vertex: usize| parts[0].matrix.transform_point3(parts[0].mesh.positions[vertex]);
        near(world(&half, 2), Vec3::new(0.25, 0.0, 0.0), "a vertex on joint 0 alone does not move");
        let (sin, cos) = (22.5f32.to_radians().sin(), 22.5f32.to_radians().cos());
        let right = (Vec3::new(0.25, 1.0, 0.0) + Vec3::new(0.25 * cos, 1.0 + 0.25 * sin, 0.0)) * 0.5;
        near(world(&half, 1), right, "a vertex half on each joint takes the average of both");
        let left = (Vec3::new(-0.25, 1.0, 0.0) + Vec3::new(-0.25 * cos, 1.0 - 0.25 * sin, 0.0)) * 0.5;
        near(world(&half, 0), left, "and so does its twin");
        near(half[0].mesh.normals[2], Vec3::X, "a joint 0 normal does not move");
        let (sin, cos) = (11.25f32.to_radians().sin(), 11.25f32.to_radians().cos());
        near(half[0].mesh.normals[1], Vec3::new(cos, sin, 0.0), "a blended normal is renormalized");
        assert_eq!(half[0].mesh.indices, bind[0].mesh.indices);
        assert_eq!(half[0].mesh.triangle_count(), 2);

        let moved = load_asset(&skinned_model(0.0))?.evaluate(Some(ClipSelector::Index(0)), 0.5, true)?;
        assert_eq!(moved[0].matrix, Mat4::IDENTITY, "without a node transform the part sits at the origin");
        for vertex in 0..4 {
            near(world(&half, vertex), world(&moved, vertex), "the mesh node's transform is ignored for skinning");
        }
        let again = asset.evaluate(Some(ClipSelector::Name("Swing")), 0.5, true)?;
        assert_eq!(
            again[0].mesh.positions, half[0].mesh.positions,
            "an evaluation is a pure function of the clip and time"
        );
        Ok(())
    }

    #[test]
    fn unknown_clips_node_cycles_and_broken_clips_are_errors() -> Result<()> {
        let asset = load_asset(&bounce_model(0.0))?;
        let error = |selector| error_of(asset.evaluate(Some(selector), 0.0, true));
        let message = error(ClipSelector::Name("Nope"));
        assert!(message.contains("\"Nope\"") && message.contains("Bounce, Spline"), "{message}");
        assert!(error(ClipSelector::Index(2)).contains("2 animations, not one at index 2"));

        let mut bin = Bin::new();
        let mesh = quad(&mut bin, &QUAD_POSITIONS, &[]);
        let head = json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "meshes": [mesh], "materials": [red_material()]});
        let mut still = head.clone();
        still["nodes"] = json!([{"mesh": 0}]);
        still["animations"] = json!([]);
        let still = load_asset(&bin.glb(still))?;
        assert!(error_of(still.evaluate(Some(ClipSelector::Index(0)), 0.0, true)).contains("0 animations"));
        assert!(
            error_of(still.evaluate(Some(ClipSelector::Name("X")), 0.0, true)).contains("no animation named \"X\"")
        );

        let mut cyclic = head.clone();
        cyclic["nodes"] = json!([{"mesh": 0, "children": [1]}, {"children": [0]}]);
        cyclic["animations"] = json!([]);
        let message = error_of(load_asset(&bin.glb(cyclic)));
        assert!(message.contains("cycle"), "{message}");

        let times = bin.f32("SCALAR", &[0.0, 1.0]);
        let one_value = bin.f32("VEC3", &[0.0, 0.0, 0.0]);
        let backwards = bin.f32("SCALAR", &[1.0, 0.0]);
        let values = bin.f32("VEC3", &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        for (input, output, expected) in
            [(times, one_value, "1 values where 2 are needed"), (backwards, values, "keyframe times out of order")]
        {
            let mut broken = head.clone();
            broken["nodes"] = json!([{"mesh": 0}]);
            broken["animations"] = json!([{"name": "Bounce",
                "samplers": [{"input": input, "interpolation": "LINEAR", "output": output}],
                "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]}]);
            let message = error_of(load_asset(&bin.glb(broken)));
            assert!(message.contains("Bounce") && message.contains(expected), "{message}");
        }
        Ok(())
    }

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
        let mse = squared / a.len() as f64;
        if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
    }

    fn animated_scenes() -> Result<Vec<Scene>> {
        let rigid = load_asset(&bounce_model(0.0))?;
        let skinned = load_asset(&skinned_model(0.0))?;
        Ok([
            rigid.evaluate(Some(ClipSelector::Name("Bounce")), 0.0, true)?,
            rigid.evaluate(Some(ClipSelector::Name("Bounce")), 0.5, true)?,
            rigid.evaluate(Some(ClipSelector::Name("Bounce")), 1.0, true)?,
            skinned.evaluate(Some(ClipSelector::Index(0)), 0.0, true)?,
            skinned.evaluate(Some(ClipSelector::Index(0)), 0.5, true)?,
        ]
        .map(scene_of)
        .to_vec())
    }

    #[test]
    fn an_animated_model_renders_the_same_bytes_from_any_thread_count() -> Result<()> {
        let frames: Vec<Vec<u8>> = animated_scenes()?
            .iter()
            .map(|scene| {
                let one = render::render(scene, 96, 96, 1)?;
                let four = render::render(scene, 96, 96, 4)?;
                assert_eq!(one.rgba, four.rgba);
                assert!(one.rgba.as_chunks::<4>().0.iter().any(|texel| texel[3] == 255), "the quad paints something");
                Ok(one.rgba)
            })
            .collect::<Result<_>>()?;
        assert_ne!(frames[0], frames[2], "the pose changes between frames");
        assert_ne!(frames[3], frames[4], "the skin deforms between frames");
        Ok(())
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn an_animated_model_renders_the_same_on_the_gpu_from_any_thread_count() -> Result<()> {
        let Some((device, queue)) = gpu_device() else {
            return Ok(());
        };
        let scenes = Arc::new(animated_scenes()?);
        for scene in scenes.iter() {
            let cpu = render::render(scene, 96, 96, 2)?;
            let gpu = crate::gpu::render_gpu(&device, &queue, scene, 96, 96)?.read(&device, &queue)?;
            assert!(cpu.rgba.as_chunks::<4>().0.iter().any(|texel| texel[3] == 255), "the quad paints something");
            let db = psnr(&cpu.rgba, &gpu.rgba);
            assert!(db >= 35.0, "the GPU picture matches the CPU picture: {db:.2} dB");
        }
        let renderer = Arc::new(crate::gpu::GpuRenderer::new(&device, &queue)?);
        let paint = |renderer: &crate::gpu::GpuRenderer, scene: &Scene| {
            let image = renderer.encode_and_submit(scene, 96, 96).expect("encodes");
            blake3::hash(&image.read(&device, &queue).expect("a readback").rgba)
        };
        let one = paint(&renderer, &scenes[4]);
        let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|index| {
                    let (renderer, scene) = (renderer.clone(), &scenes[3 + index % 2]);
                    let paint = &paint;
                    scope.spawn(move || paint(&renderer, scene))
                })
                .collect();
            handles.into_iter().map(|handle| handle.join().expect("a thread")).collect()
        });
        assert_eq!(hashes[1], one, "a skinned pose paints the same bytes from any thread");
        assert_ne!(hashes[0], hashes[1], "the two poses differ");
        Ok(())
    }

    #[cfg(feature = "gpu")]
    fn gpu_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok();
        let Some(adapter) = adapter else {
            if cfg!(target_os = "macos") {
                panic!("a Mac has a Metal adapter");
            }
            eprintln!("skipped: no GPU adapter on this machine");
            return None;
        };
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let descriptor = wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() };
        Some(pollster::block_on(adapter.request_device(&descriptor)).expect("the adapter opens a device"))
    }
}
