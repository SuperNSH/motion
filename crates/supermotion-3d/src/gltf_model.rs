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
        .map(|(index, node)| {
            Ok(AssetNode { parent: parent[index], rest: Pose { trs: rest_trs(node), weights: node_weights(node)? } })
        })
        .collect::<Result<_>>()?;
    let morph_targets: Vec<usize> = nodes.iter().map(|node| node.rest.weights.len()).collect();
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
    let clips = gltf
        .document
        .animations()
        .map(|animation| parse_clip(animation, &buffers, &morph_targets))
        .collect::<Result<_>>()?;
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
    rest: Pose,
}

#[derive(Clone)]
struct Pose {
    trs: Trs,
    weights: Vec<f32>,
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
    morph: Option<MorphTargets>,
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

const MAX_MORPH_TARGETS: usize = 64;
const MAX_MORPH_BYTES: usize = 64 << 20;

/// Position and normal deltas indexed like the primitive's vertices, one target after another; a flat-shaded
/// primitive has no normal deltas and recomputes its face normals after displacing.
struct MorphTargets {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    flat: bool,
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
    Weights {
        step: bool,
        values: Vec<Vec<f32>>,
    },
    WeightSpline {
        values: Vec<[Vec<f32>; 3]>,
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
        let mut pose: Vec<Pose> = self.nodes.iter().map(|node| node.rest.clone()).collect();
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
            world[node] =
                self.nodes[node].parent.map_or(Mat4::IDENTITY, |parent| world[parent]) * pose[node].trs.matrix();
        }
        let mut parts = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            let matrix = world[part.node];
            let weights = &pose[part.node].weights;
            let mesh = match &part.morph {
                Some(morph) if active(weights) => Arc::new(morph.apply(&part.mesh, weights)),
                _ => part.mesh.clone(),
            };
            let mesh = match &part.skin {
                None => mesh,
                // why: glTF ignores a skinned mesh node's transform, so the joints are brought back into its space
                // here and the renderer applies that transform again on top
                Some(skin) => Arc::new(skin_mesh(&mesh, skin, &self.skins[skin.skeleton], &world, matrix)),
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
    fn sample(&self, time: f32, pose: &mut Pose) {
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
                pose.trs.translation = blend(*step, values[left], values[right], t);
            }
            Keys::Rotation { step, values } => {
                pose.trs.rotation = if *step { values[left] } else { values[left].slerp(values[right], t) };
            }
            Keys::Scale { step, values } => {
                pose.trs.scale = blend(*step, values[left], values[right], t);
            }
            Keys::Spline { property, values } => {
                let span = self.times[right] - self.times[left];
                let [h00, h10, h01, h11] = hermite(t);
                let value = h00 * values[3 * left + 1]
                    + h10 * (span * values[3 * left + 2])
                    + h01 * values[3 * right + 1]
                    + h11 * (span * values[3 * right]);
                match property {
                    Property::Translation => pose.trs.translation = value,
                    Property::Rotation => {
                        // why: cubic spline rotations store x, y and z only; w is the positive remainder
                        pose.trs.rotation =
                            Quat::from_xyzw(value.x, value.y, value.z, (1.0 - value.dot(value)).max(0.0).sqrt());
                    }
                    Property::Scale => pose.trs.scale = value,
                }
            }
            Keys::Weights { step, values } => {
                for (weight, (from, to)) in pose.weights.iter_mut().zip(values[left].iter().zip(&values[right])) {
                    *weight = if *step { *from } else { from + (to - from) * t };
                }
            }
            Keys::WeightSpline { values } => {
                let [_, from, out_from] = &values[left];
                let [in_to, to, _] = &values[right];
                let span = self.times[right] - self.times[left];
                let [h00, h10, h01, h11] = hermite(t);
                for (index, weight) in pose.weights.iter_mut().enumerate() {
                    *weight = h00 * from[index]
                        + h10 * (span * out_from[index])
                        + h01 * to[index]
                        + h11 * (span * in_to[index]);
                }
            }
        }
    }
}

fn blend(step: bool, from: Vec3, to: Vec3, t: f32) -> Vec3 {
    if step { from } else { from.lerp(to, t) }
}

fn hermite(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, -2.0 * t3 + 3.0 * t2, t3 - t2]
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

fn parse_clip(
    animation: gltf::Animation,
    buffers: &[gltf::buffer::Data],
    morph_targets: &[usize],
) -> Result<AnimationClip> {
    let name = animation.name().map(str::to_owned);
    let label = || name.clone().unwrap_or_else(|| format!("#{}", animation.index()));
    let get_buffer_data = |buffer: gltf::Buffer| buffers.get(buffer.index()).map(|data| &data.0[..]);
    let mut channels = Vec::new();
    let mut duration: f32 = 0.0;
    for channel in animation.channels() {
        let (node, property) = (channel.target().node().index(), channel.target().property());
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
        let keys = match property {
            gltf::animation::Property::MorphTargetWeights => {
                weight_keys(sampler, &times, morph_targets[node], get_buffer_data, &label())?
            }
            gltf::animation::Property::Translation => {
                trs_keys(Property::Translation, sampler, times.len(), get_buffer_data, &label())?
            }
            gltf::animation::Property::Rotation => {
                trs_keys(Property::Rotation, sampler, times.len(), get_buffer_data, &label())?
            }
            gltf::animation::Property::Scale => {
                trs_keys(Property::Scale, sampler, times.len(), get_buffer_data, &label())?
            }
        };
        channels.push(Channel { node, times, keys });
    }
    Ok(AnimationClip { name, duration, channels })
}

fn trs_keys<'a, 's, F>(
    property: Property,
    sampler: gltf::animation::Sampler<'a>,
    keys: usize,
    get_buffer_data: F,
    label: &str,
) -> Result<Keys>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    match sampler.interpolation() {
        gltf::animation::Interpolation::CubicSpline => Ok(Keys::Spline {
            property,
            values: values::<[f32; 3], _>(sampler.output(), get_buffer_data, 3 * keys, label, "values")?
                .into_iter()
                .map(Vec3::from_array)
                .collect(),
        }),
        interpolation => {
            let step = interpolation == gltf::animation::Interpolation::Step;
            let rotations = || {
                values::<[f32; 4], F>(sampler.output(), get_buffer_data.clone(), keys, label, "values")
                    .map(|found| found.into_iter().map(Quat::from_array).map(Quat::normalize).collect())
            };
            let vec3s = || {
                values::<[f32; 3], F>(sampler.output(), get_buffer_data.clone(), keys, label, "values")
                    .map(|found| found.into_iter().map(Vec3::from_array).collect())
            };
            match property {
                Property::Rotation => Ok(Keys::Rotation { step, values: rotations()? }),
                Property::Translation => Ok(Keys::Translation { step, values: vec3s()? }),
                Property::Scale => Ok(Keys::Scale { step, values: vec3s()? }),
            }
        }
    }
}

fn weight_keys<'a, 's, F>(
    sampler: gltf::animation::Sampler<'a>,
    times: &[f32],
    targets: usize,
    get_buffer_data: F,
    label: &str,
) -> Result<Keys>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    if targets == 0 {
        return Err(Error::new(format!(
            "a model animation {label} animates the weights of a mesh without morph targets"
        )));
    }
    let interpolation = sampler.interpolation();
    let spline = interpolation == gltf::animation::Interpolation::CubicSpline;
    let per_key = if spline { 3 * targets } else { targets };
    let values = values::<f32, F>(sampler.output(), get_buffer_data, per_key * times.len(), label, "weights")?;
    if values.iter().any(|weight| !weight.is_finite()) {
        return Err(Error::new(format!("a model animation {label} has a non-finite weight")));
    }
    Ok(if spline {
        Keys::WeightSpline {
            values: values
                .chunks_exact(per_key)
                .map(|key| {
                    let (in_tangents, rest) = key.split_at(targets);
                    let (weights, out_tangents) = rest.split_at(targets);
                    [in_tangents, weights, out_tangents].map(<[f32]>::to_vec)
                })
                .collect(),
        }
    } else {
        Keys::Weights {
            step: interpolation == gltf::animation::Interpolation::Step,
            values: values.chunks_exact(targets).map(<[f32]>::to_vec).collect(),
        }
    })
}

fn values<'a, 's, T: gltf::accessor::Item, F>(
    accessor: gltf::Accessor<'a>,
    get_buffer_data: F,
    expected: usize,
    label: &str,
    what: &str,
) -> Result<Vec<T>>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    let found = accessor.count();
    if found != expected {
        return Err(Error::new(format!("a model animation {label} has {found} {what} where {expected} are needed")));
    }
    let Some(items) = gltf::accessor::Iter::<T>::new(accessor, get_buffer_data) else {
        return Err(Error::new(format!("a model animation {label} has a sampler without values")));
    };
    Ok(items.collect())
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct UvTransform {
    offset: Vec2,
    scale: Vec2,
    rotation: f32,
}

impl UvTransform {
    const IDENTITY: Self = Self { offset: Vec2::ZERO, scale: Vec2::ONE, rotation: 0.0 };

    fn key(self) -> [u32; 5] {
        let bits = |value: f32| if value == 0.0 { 0.0f32.to_bits() } else { value.to_bits() };
        [bits(self.scale.x), bits(self.scale.y), bits(self.offset.x), bits(self.offset.y), bits(self.rotation)]
    }
}

type SamplerKey = (usize, bool, u8, u8, u8, [u32; 5]);

struct TextureCache<'a> {
    buffers: &'a [gltf::buffer::Data],
    base: Option<&'a Path>,
    decoded: HashMap<(usize, bool), Texture>,
    sampled: HashMap<SamplerKey, Arc<Texture>>,
}

impl TextureCache<'_> {
    fn load_texture(
        &mut self,
        texture: gltf::Texture<'_>,
        linear: bool,
        transform: UvTransform,
    ) -> Result<Arc<Texture>> {
        let image = texture.source();
        let sampler = texture.sampler();
        let wrap_u = map_wrap(sampler.wrap_s());
        let wrap_v = map_wrap(sampler.wrap_t());
        let filter = match sampler.mag_filter() {
            Some(gltf::texture::MagFilter::Nearest) => TextureFilter::Nearest,
            _ => TextureFilter::Linear,
        };
        let key: SamplerKey = (image.index(), linear, wrap_u as u8, wrap_v as u8, filter as u8, transform.key());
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
        let mut entry = base_texture.with_sampler(wrap_u, wrap_v, filter);
        entry.repeat = transform.scale;
        entry.offset = transform.offset;
        entry.rotation = transform.rotation;
        let entry = Arc::new(entry);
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
        let weights = default_weights(node.weights(), mesh.weights(), mesh_morph_targets(&mesh)?)?;
        for primitive in mesh.primitives() {
            let (mesh, material, morph) = load_primitive(&primitive, buffers, cache)?;
            let mesh = match morph {
                Some(morph) if active(&weights) => Arc::new(morph.apply(&mesh, &weights)),
                _ => mesh,
            };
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
            let (mesh, material, morph) = load_primitive(&primitive, buffers, cache)?;
            let skin = match node.skin() {
                Some(skin) => skin_weights(&primitive, skin.index(), buffers, mesh.positions.len())?,
                None => None,
            };
            parts.push(AssetPart { mesh, material, node: node.index(), skin, morph });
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
) -> Result<(Arc<Mesh>, Material, Option<MorphTargets>)> {
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        return Err(Error::new("a model uses a primitive that is not a triangle list"));
    }
    let (material, tex_coord) = primitive_material(primitive, cache)?;
    let (mesh, morph) = primitive_mesh(primitive, buffers, tex_coord)?;
    Ok((Arc::new(mesh), material, morph))
}

fn primitive_mesh(
    primitive: &gltf::Primitive,
    buffers: &[gltf::buffer::Data],
    tex_coord: u32,
) -> Result<(Mesh, Option<MorphTargets>)> {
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
    let normals = reader.read_normals();
    let flat = normals.is_none();
    let morph = morph_targets(primitive, buffers, positions.len(), flat.then_some(indices.as_slice()))?;
    let mesh = match normals {
        Some(normals) => Mesh { normals: normals.map(Vec3::from_array).collect(), positions, uvs, colors, indices },
        None => flat_shaded(&Mesh { positions, uvs, colors, indices, ..Mesh::default() })?,
    };
    mesh.check()?;
    Ok((mesh, morph))
}

fn morph_targets(
    primitive: &gltf::Primitive,
    buffers: &[gltf::buffer::Data],
    vertices: usize,
    gather: Option<&[u32]>,
) -> Result<Option<MorphTargets>> {
    let targets: Vec<(Option<gltf::Accessor>, Option<gltf::Accessor>)> =
        primitive.morph_targets().map(|target| (target.positions(), target.normals())).collect();
    if targets.is_empty() {
        return Ok(None);
    }
    if targets.len() > MAX_MORPH_TARGETS {
        return Err(Error::new(format!(
            "a model primitive has {} morph targets, more than the {MAX_MORPH_TARGETS} supported",
            targets.len()
        )));
    }
    let stored = gather.map_or(vertices, <[u32]>::len);
    let normals = gather.is_none() && targets.iter().any(|(_, normals)| normals.is_some());
    let bytes = targets.len() * stored * size_of::<Vec3>() * (1 + usize::from(normals));
    if bytes > MAX_MORPH_BYTES {
        return Err(Error::new(format!(
            "a model primitive's {} morph targets over {stored} vertices take {} MiB, over the {} MiB limit",
            targets.len(),
            bytes.div_ceil(1 << 20),
            MAX_MORPH_BYTES >> 20
        )));
    }
    let mut positions = Vec::with_capacity(targets.len() * stored);
    let mut normal_deltas = Vec::new();
    for (index, (deltas, deltas_normals)) in targets.iter().enumerate() {
        let Some(deltas) = deltas else {
            return Err(Error::new(format!("a model primitive's morph target {index} has no position deltas")));
        };
        positions.extend(displacements(deltas, buffers, vertices, gather, index, "position")?);
        if normals {
            let count = normal_deltas.len();
            match deltas_normals {
                Some(deltas) => {
                    normal_deltas.extend(displacements(deltas, buffers, vertices, gather, index, "normal")?)
                }
                None => normal_deltas.resize(count + stored, Vec3::ZERO),
            }
        }
    }
    Ok(Some(MorphTargets { positions, normals: normal_deltas, flat: gather.is_some() }))
}

fn displacements(
    accessor: &gltf::Accessor,
    buffers: &[gltf::buffer::Data],
    vertices: usize,
    gather: Option<&[u32]>,
    target: usize,
    kind: &str,
) -> Result<Vec<Vec3>> {
    if accessor.data_type() != gltf::accessor::DataType::F32
        || accessor.dimensions() != gltf::accessor::Dimensions::Vec3
    {
        return Err(Error::new(format!(
            "a model primitive's morph target {target} has {kind} deltas that are not VEC3 float"
        )));
    }
    let count = accessor.count();
    if count == 0 || count != vertices {
        return Err(Error::new(format!(
            "a model primitive's morph target {target} has {count} {kind} deltas where the primitive has {vertices} vertices"
        )));
    }
    let get_buffer_data = |buffer: gltf::Buffer| buffers.get(buffer.index()).map(|data| &data.0[..]);
    let Some(items) = gltf::accessor::Iter::<[f32; 3]>::new(accessor.clone(), get_buffer_data) else {
        return Err(Error::new(format!(
            "a model primitive's morph target {target} has {kind} deltas outside its buffer"
        )));
    };
    let values: Vec<Vec3> = items.map(Vec3::from_array).collect();
    if values.iter().any(|value| !value.is_finite()) {
        return Err(Error::new(format!("a model primitive's morph target {target} has a non-finite {kind} delta")));
    }
    Ok(match gather {
        None => values,
        Some(indices) => gathered(&values, indices, "vertices")?,
    })
}

fn gathered<T: Copy>(values: &[T], indices: &[u32], what: &str) -> Result<Vec<T>> {
    indices
        .iter()
        .map(|&index| {
            values.get(index as usize).copied().ok_or_else(|| {
                Error::new(format!("a model primitive has an index {index} past its {} {what}", values.len()))
            })
        })
        .collect()
}

impl MorphTargets {
    fn apply(&self, base: &Mesh, weights: &[f32]) -> Mesh {
        let vertices = base.positions.len();
        let mut mesh = Mesh {
            positions: base.positions.clone(),
            normals: base.normals.clone(),
            uvs: base.uvs.clone(),
            colors: base.colors.clone(),
            indices: base.indices.clone(),
        };
        for (target, &weight) in self.positions.chunks_exact(vertices).zip(weights) {
            if weight == 0.0 {
                continue;
            }
            for (position, &delta) in mesh.positions.iter_mut().zip(target) {
                *position += weight * delta;
            }
        }
        for (target, &weight) in self.normals.chunks_exact(vertices).zip(weights) {
            if weight == 0.0 {
                continue;
            }
            for (normal, &delta) in mesh.normals.iter_mut().zip(target) {
                *normal += weight * delta;
            }
        }
        if self.flat {
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let normal = face_normal(triangle.map(|corner| mesh.positions[corner as usize]));
                for &corner in triangle {
                    mesh.normals[corner as usize] = normal;
                }
            }
        } else if !self.normals.is_empty() {
            for normal in &mut mesh.normals {
                *normal = normal.normalize_or(Vec3::Y);
            }
        }
        mesh
    }
}

fn mesh_morph_targets(mesh: &gltf::Mesh) -> Result<usize> {
    let counts: Vec<usize> =
        mesh.primitives().map(|primitive| primitive.morph_targets().count()).filter(|&count| count > 0).collect();
    if let Some(&other) = counts.iter().find(|&&count| count != counts[0]) {
        return Err(Error::new(format!("a model mesh has primitives with {} and {other} morph targets", counts[0])));
    }
    Ok(counts.first().copied().unwrap_or(0))
}

fn node_weights(node: &gltf::Node) -> Result<Vec<f32>> {
    let mesh = node.mesh();
    let targets = mesh.as_ref().map(mesh_morph_targets).transpose()?.unwrap_or(0);
    default_weights(node.weights(), mesh.as_ref().and_then(gltf::Mesh::weights), targets)
}

fn default_weights(node: Option<&[f32]>, mesh: Option<&[f32]>, targets: usize) -> Result<Vec<f32>> {
    let Some((holder, weights)) =
        node.map(|weights| ("node", weights)).or_else(|| mesh.map(|weights| ("mesh", weights)))
    else {
        return Ok(vec![0.0; targets]);
    };
    if targets == 0 {
        return Err(Error::new(format!(
            "a model {holder} has {} weights, but its mesh has no morph targets",
            weights.len()
        )));
    }
    check_weights(weights, targets, holder)?;
    Ok(weights.to_vec())
}

fn check_weights(weights: &[f32], targets: usize, holder: &str) -> Result<()> {
    if weights.len() != targets {
        return Err(Error::new(format!(
            "a model {holder} has {} weights, but its mesh has {targets} morph targets",
            weights.len()
        )));
    }
    if weights.iter().any(|weight| !weight.is_finite()) {
        return Err(Error::new(format!("a model {holder} has a non-finite weight")));
    }
    Ok(())
}

fn active(weights: &[f32]) -> bool {
    weights.iter().any(|&weight| weight != 0.0)
}

fn skin_weights(
    primitive: &gltf::Primitive,
    skeleton: usize,
    buffers: &[gltf::buffer::Data],
    vertices: usize,
) -> Result<Option<SkinWeights>> {
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| &data.0[..]));
    let (Some(joints), Some(weights)) = (reader.read_joints(0), reader.read_weights(0)) else {
        return Ok(None);
    };
    let mut joints: Vec<[u16; 4]> = joints.into_u16().collect();
    let mut weights: Vec<Vec4> = weights.into_f32().map(Vec4::from_array).map(normalized_weights).collect();
    if joints.len() != weights.len() {
        return Err(Error::new(format!(
            "a model primitive has {} joint sets and {} weight sets",
            joints.len(),
            weights.len()
        )));
    }
    let corners = reader.read_indices().map(|indices| indices.into_u32().collect::<Vec<u32>>());
    if joints.len() != vertices
        && let Some(corners) = corners.filter(|corners| corners.len() == vertices)
    {
        joints = gathered(&joints, &corners, "joint sets")?;
        weights = gathered(&weights, &corners, "weight sets")?;
    }
    if joints.len() != vertices {
        return Err(Error::new(format!("a model primitive has {} joint sets and {vertices} vertices", joints.len())));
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
    let mat_name = gltf_mat.name().unwrap_or("");
    let pbr = gltf_mat.pbr_metallic_roughness();
    let (texture, tex_coord) = match pbr.base_color_texture() {
        Some(info) => {
            let transform = texture_transform(info.extensions(), mat_name, "baseColorTexture")?;
            (Some(cache.load_texture(info.texture(), false, transform)?), info.tex_coord())
        }
        None => (None, 0),
    };
    let roughness_map = match pbr.metallic_roughness_texture() {
        Some(info) => {
            let transform = texture_transform(info.extensions(), mat_name, "metallicRoughnessTexture")?;
            Some(cache.load_texture(info.texture(), true, transform)?)
        }
        None => None,
    };
    let normal_map = match gltf_mat.normal_texture() {
        Some(info) => {
            let transform = texture_transform(info.extensions(), mat_name, "normalTexture")?;
            Some(cache.load_texture(info.texture(), true, transform)?)
        }
        None => None,
    };
    let emissive_map = match gltf_mat.emissive_texture() {
        Some(info) => {
            let transform = texture_transform(info.extensions(), mat_name, "emissiveTexture")?;
            Some(cache.load_texture(info.texture(), false, transform)?)
        }
        None => None,
    };
    let ao_map = match gltf_mat.occlusion_texture() {
        Some(info) => {
            let transform = texture_transform(info.extensions(), mat_name, "occlusionTexture")?;
            Some(cache.load_texture(info.texture(), true, transform)?)
        }
        None => None,
    };
    let extensions = gltf_mat.extensions();
    let defaults = Material::default();
    let (sheen, sheen_color, sheen_roughness) = match extension_object(extensions, "KHR_materials_sheen", mat_name)? {
        Some(ext) => {
            let color = ext_vec3(ext, "sheenColorFactor", mat_name, "KHR_materials_sheen")?.unwrap_or(Vec3::ZERO);
            let roughness = ext_f32(ext, "sheenRoughnessFactor", mat_name, "KHR_materials_sheen")?.unwrap_or(0.0);
            let factor = if color.max_element() > 0.0 { 1.0 } else { 0.0 };
            (factor, color, roughness)
        }
        None => (defaults.sheen, defaults.sheen_color, defaults.sheen_roughness),
    };
    let (anisotropy, anisotropy_rotation) = match extension_object(extensions, "KHR_materials_anisotropy", mat_name)? {
        Some(ext) => (
            ext_f32(ext, "anisotropyStrength", mat_name, "KHR_materials_anisotropy")?.unwrap_or(0.0),
            ext_f32(ext, "anisotropyRotation", mat_name, "KHR_materials_anisotropy")?.unwrap_or(0.0),
        ),
        None => (defaults.anisotropy, defaults.anisotropy_rotation),
    };
    let (iridescence, iridescence_ior, iridescence_thickness) =
        match extension_object(extensions, "KHR_materials_iridescence", mat_name)? {
            Some(ext) => (
                ext_f32(ext, "iridescenceFactor", mat_name, "KHR_materials_iridescence")?.unwrap_or(0.0),
                ext_f32(ext, "iridescenceIor", mat_name, "KHR_materials_iridescence")?.unwrap_or(1.3),
                ext_f32(ext, "iridescenceThicknessMaximum", mat_name, "KHR_materials_iridescence")?.unwrap_or(400.0),
            ),
            None => (defaults.iridescence, defaults.iridescence_ior, defaults.iridescence_thickness),
        };
    let transmission =
        extension_factor(extension(extensions, "KHR_materials_transmission"), "transmissionFactor").unwrap_or(0.0);
    let volume = extension(extensions, "KHR_materials_volume");
    let clearcoat = extension(extensions, "KHR_materials_clearcoat");
    let clearcoat_roughness = clearcoat.map_or(defaults.clearcoat_roughness, |_| {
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
        sheen,
        sheen_color,
        sheen_roughness,
        anisotropy,
        anisotropy_rotation,
        iridescence,
        iridescence_ior,
        iridescence_thickness,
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
        ..defaults
    };
    material.check().map_err(|error| Error::new(format!("a model material {mat_name:?}: {}", error.message())))?;
    Ok((material, tex_coord))
}

fn extension<'a>(
    extensions: Option<&'a serde_json::Map<String, serde_json::Value>>,
    name: &str,
) -> Option<&'a serde_json::Value> {
    extensions?.get(name)
}

fn extension_object<'a>(
    extensions: Option<&'a serde_json::Map<String, serde_json::Value>>,
    name: &str,
    mat_name: &str,
) -> Result<Option<&'a serde_json::Map<String, serde_json::Value>>> {
    let Some(value) = extension(extensions, name) else {
        return Ok(None);
    };
    value
        .as_object()
        .map(Some)
        .ok_or_else(|| Error::new(format!("a model material {mat_name:?}: {name} must be an object")))
}

fn finite_f32(value: &serde_json::Value, what: &str) -> Result<f32> {
    let number = value.as_f64().ok_or_else(|| Error::new(format!("{what} must be a finite number")))?;
    let cast = number as f32;
    if !cast.is_finite() {
        return Err(Error::new(format!("{what} must be a finite number, not {number}")));
    }
    Ok(cast)
}

fn ext_f32(
    ext: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    mat_name: &str,
    ext_name: &str,
) -> Result<Option<f32>> {
    let Some(value) = ext.get(key) else {
        return Ok(None);
    };
    finite_f32(value, &format!("a model material {mat_name:?}: {ext_name} {key}")).map(Some)
}

fn ext_vec2(
    ext: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    mat_name: &str,
    ext_name: &str,
) -> Result<Option<Vec2>> {
    let Some(value) = ext.get(key) else {
        return Ok(None);
    };
    let what = format!("a model material {mat_name:?}: {ext_name} {key}");
    let Some(items) = value.as_array() else {
        return Err(Error::new(format!("{what} must be an array of 2 finite numbers")));
    };
    if items.len() != 2 {
        return Err(Error::new(format!("{what} must have 2 elements, not {}", items.len())));
    }
    Ok(Some(Vec2::new(finite_f32(&items[0], &what)?, finite_f32(&items[1], &what)?)))
}

fn ext_vec3(
    ext: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    mat_name: &str,
    ext_name: &str,
) -> Result<Option<Vec3>> {
    let Some(value) = ext.get(key) else {
        return Ok(None);
    };
    let what = format!("a model material {mat_name:?}: {ext_name} {key}");
    let Some(items) = value.as_array() else {
        return Err(Error::new(format!("{what} must be an array of 3 finite numbers")));
    };
    if items.len() != 3 {
        return Err(Error::new(format!("{what} must have 3 elements, not {}", items.len())));
    }
    Ok(Some(Vec3::new(finite_f32(&items[0], &what)?, finite_f32(&items[1], &what)?, finite_f32(&items[2], &what)?)))
}

fn texture_transform(
    extensions: Option<&serde_json::Map<String, serde_json::Value>>,
    mat_name: &str,
    slot: &str,
) -> Result<UvTransform> {
    let Some(value) = extension(extensions, "KHR_texture_transform") else {
        return Ok(UvTransform::IDENTITY);
    };
    let ext_name = format!("{slot} KHR_texture_transform");
    let Some(ext) = value.as_object() else {
        return Err(Error::new(format!("a model material {mat_name:?}: {ext_name} must be an object")));
    };
    Ok(UvTransform {
        offset: ext_vec2(ext, "offset", mat_name, &ext_name)?.unwrap_or(Vec2::ZERO),
        scale: ext_vec2(ext, "scale", mat_name, &ext_name)?.unwrap_or(Vec2::ONE),
        rotation: ext_f32(ext, "rotation", mat_name, &ext_name)?.unwrap_or(0.0),
    })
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
        let normal = face_normal(corners.map(|corner| source.positions[corner]));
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

fn face_normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a).normalize_or(Vec3::Y)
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
            "supermotion-3d-gltf-{}",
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
    fn gltf_texture_transform_applies_independently_across_shared_images() -> Result<()> {
        let mut bin = Bin::new();
        let png = png_bytes(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255]);
        let img_view = bin.views.len();
        bin.views.push(json!({"buffer": 0, "byteOffset": bin.bytes.len(), "byteLength": png.len()}));
        bin.bytes.extend_from_slice(&png);
        let uvs = bin.f32("VEC2", &[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
        let quad_left = quad_primitive(
            &mut bin,
            &[-2.0, 0.5, 0.0, -1.0, 0.5, 0.0, -1.0, -0.5, 0.0, -2.0, -0.5, 0.0],
            &[("TEXCOORD_0", uvs)],
        );
        let mut quad_right = quad_primitive(
            &mut bin,
            &[-0.5, 0.5, 0.0, 0.5, 0.5, 0.0, 0.5, -0.5, 0.0, -0.5, -0.5, 0.0],
            &[("TEXCOORD_0", uvs)],
        );
        quad_right["material"] = json!(1);
        let mut quad_default = quad_primitive(
            &mut bin,
            &[1.0, 0.5, 0.0, 2.0, 0.5, 0.0, 2.0, -0.5, 0.0, 1.0, -0.5, 0.0],
            &[("TEXCOORD_0", uvs)],
        );
        quad_default["material"] = json!(2);
        let mut quad_copy = quad_primitive(
            &mut bin,
            &[-2.0, -1.0, 0.0, -1.0, -1.0, 0.0, -1.0, -2.0, 0.0, -2.0, -2.0, 0.0],
            &[("TEXCOORD_0", uvs)],
        );
        quad_copy["material"] = json!(3);
        let xform_left = json!({"KHR_texture_transform": {"offset": [0.5, 0.0], "scale": [1.0, 1.0], "rotation": 0.0}});
        let xform_emissive =
            json!({"KHR_texture_transform": {"offset": [0.25, 0.5], "scale": [2.0, 3.0], "rotation": 0.25}});
        let xform_normal =
            json!({"KHR_texture_transform": {"offset": [0.1, 0.2], "scale": [0.5, 0.5], "rotation": -0.5}});
        let xform_mr = json!({"KHR_texture_transform": {"offset": [0.0, 0.25], "scale": [4.0, 2.0], "rotation": 1.0}});
        let xform_ao = json!({"KHR_texture_transform": {"offset": [0.75, 0.25], "scale": [1.5, 0.5], "rotation": 0.5}});
        let xform_right = json!({"KHR_texture_transform": {"offset": [0.0, 0.0], "scale": [2.0, 2.0], "rotation": std::f32::consts::FRAC_PI_2}});
        let glb = bin.glb(json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [quad_left, quad_right, quad_default, quad_copy]}],
            "images": [{"bufferView": img_view, "mimeType": "image/png"}],
            "samplers": [
                {"wrapS": 10497, "wrapT": 10497, "magFilter": 9728},
                {"wrapS": 33071, "wrapT": 33071, "magFilter": 9728}
            ],
            "textures": [
                {"source": 0, "sampler": 0},
                {"source": 0, "sampler": 1}
            ],
            "materials": [
                {
                    "name": "Left",
                    "doubleSided": true,
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 0, "extensions": xform_left},
                        "metallicRoughnessTexture": {"index": 0, "extensions": xform_mr},
                        "metallicFactor": 0.0,
                        "roughnessFactor": 1.0
                    },
                    "emissiveTexture": {"index": 0, "extensions": xform_emissive},
                    "normalTexture": {"index": 0, "extensions": xform_normal},
                    "occlusionTexture": {"index": 0, "extensions": xform_ao}
                },
                {
                    "name": "Right",
                    "doubleSided": true,
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 1, "extensions": xform_right},
                        "metallicFactor": 0.0,
                        "roughnessFactor": 1.0
                    }
                },
                {
                    "name": "Default",
                    "doubleSided": true,
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 0},
                        "metallicFactor": 0.0,
                        "roughnessFactor": 1.0
                    }
                },
                {
                    "name": "LeftCopy",
                    "doubleSided": true,
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {"index": 0, "extensions": xform_left},
                        "metallicFactor": 0.0,
                        "roughnessFactor": 1.0
                    }
                }
            ]
        }));
        let parts = load(&glb)?;
        let left_mat = &parts[0].material;
        let right_mat = &parts[1].material;
        let default_mat = &parts[2].material;
        let copy_mat = &parts[3].material;
        let left = left_mat.texture.as_ref().expect("left baseColor");
        let right = right_mat.texture.as_ref().expect("right baseColor");
        let default = default_mat.texture.as_ref().expect("default baseColor");
        let copy = copy_mat.texture.as_ref().expect("copy baseColor");
        assert!(!Arc::ptr_eq(left, right), "distinct transforms do not share an Arc<Texture>");
        assert!(!Arc::ptr_eq(left, default), "transformed and identity textures do not share an Arc<Texture>");
        assert!(Arc::ptr_eq(left, copy), "identical sampler and transform reuse the cached Arc<Texture>");
        assert_eq!(left.offset, Vec2::new(0.5, 0.0));
        assert_eq!(left.repeat, Vec2::ONE);
        assert_eq!(left.rotation, 0.0);
        assert_eq!(left.wrap_u, TextureWrap::Repeat);
        assert_eq!(right.offset, Vec2::ZERO);
        assert_eq!(right.repeat, Vec2::new(2.0, 2.0));
        assert!((right.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(right.wrap_u, TextureWrap::ClampToEdge);
        assert_eq!(right.wrap_v, TextureWrap::ClampToEdge);
        assert_eq!(default.offset, Vec2::ZERO);
        assert_eq!(default.repeat, Vec2::ONE);
        assert_eq!(default.rotation, 0.0);

        let em = left_mat.emissive_map.as_ref().expect("emissive");
        assert_eq!((em.offset, em.repeat, em.rotation), (Vec2::new(0.25, 0.5), Vec2::new(2.0, 3.0), 0.25));
        let nm = left_mat.normal_map.as_ref().expect("normal");
        assert_eq!((nm.offset, nm.repeat, nm.rotation), (Vec2::new(0.1, 0.2), Vec2::new(0.5, 0.5), -0.5));
        let mr = left_mat.roughness_map.as_ref().expect("metallicRoughness");
        assert_eq!((mr.offset, mr.repeat, mr.rotation), (Vec2::new(0.0, 0.25), Vec2::new(4.0, 2.0), 1.0));
        let ao = left_mat.ao_map.as_ref().expect("occlusion");
        assert_eq!((ao.offset, ao.repeat, ao.rotation), (Vec2::new(0.75, 0.25), Vec2::new(1.5, 0.5), 0.5));

        let shifted_quad = build_glb(
            &build_gltf_json(
                {
                    let (mut b, _, _, _) = quad_bin();
                    b.extend_from_slice(&png);
                    b.len()
                },
                None,
                quad_bin().1,
                quad_bin().2,
                quad_bin().3,
                r#"{"bufferView":3,"mimeType":"image/png"}"#,
                &format!(r#",{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#, quad_bin().0.len(), png.len()),
                r#"{"doubleSided":true,"pbrMetallicRoughness":{"baseColorTexture":{"index":0,"extensions":{"KHR_texture_transform":{"offset":[0.5,0.0],"scale":[1.0,1.0],"rotation":0.0}}},"metallicFactor":0,"roughnessFactor":1}}"#,
            )
            .replace("33071", "10497"),
            &{
                let (mut b, _, _, _) = quad_bin();
                b.extend_from_slice(&png);
                b
            },
        );
        let shifted_img = render_parts(load(&shifted_quad)?);
        let top_left = at(&shifted_img, 20, 20);
        let top_right = at(&shifted_img, 44, 20);
        assert!(top_left[1] > 200 && top_left[0] < 20, "offset 0.5 shifts top-left to green: {top_left:?}");
        assert!(top_right[0] > 200 && top_right[1] < 20, "offset 0.5 wraps top-right to red: {top_right:?}");

        let rotated_quad = build_glb(
            &build_gltf_json(
                {
                    let (mut b, _, _, _) = quad_bin();
                    b.extend_from_slice(&png);
                    b.len()
                },
                None,
                quad_bin().1,
                quad_bin().2,
                quad_bin().3,
                r#"{"bufferView":3,"mimeType":"image/png"}"#,
                &format!(r#",{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#, quad_bin().0.len(), png.len()),
                &format!(
                    r#"{{"doubleSided":true,"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0,"extensions":{{"KHR_texture_transform":{{"rotation":{}}}}}}},"metallicFactor":0,"roughnessFactor":1}}}}"#,
                    std::f32::consts::FRAC_PI_2
                ),
            )
            .replace("33071", "10497"),
            &{
                let (mut b, _, _, _) = quad_bin();
                b.extend_from_slice(&png);
                b
            },
        );
        let rot_img = render_parts(load(&rotated_quad)?);
        let rot_tl = at(&rot_img, 20, 20);
        let rot_bl = at(&rot_img, 20, 44);
        assert!(rot_tl[1] > 200 && rot_tl[0] < 20, "rotation pi/2 hits green at top-left: {rot_tl:?}");
        assert!(rot_bl[0] > 200 && rot_bl[1] < 20, "rotation pi/2 hits red at bottom-left: {rot_bl:?}");
        Ok(())
    }

    #[test]
    fn gltf_sheen_anisotropy_and_iridescence_extensions_map_to_material() -> Result<()> {
        let (bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let load_mat = |mat_json: &Value| -> Result<Material> {
            let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", &mat_json.to_string());
            Ok(load(&build_glb(&json, &bin))?[0].material.clone())
        };

        let full = load_mat(&json!({
            "name": "DesignerFabric",
            "extensions": {
                "KHR_materials_sheen": {
                    "sheenColorFactor": [0.8, 0.4, 0.2],
                    "sheenRoughnessFactor": 0.35
                },
                "KHR_materials_anisotropy": {
                    "anisotropyStrength": 0.7,
                    "anisotropyRotation": 0.6
                },
                "KHR_materials_iridescence": {
                    "iridescenceFactor": 0.9,
                    "iridescenceIor": 1.8,
                    "iridescenceThicknessMaximum": 520.0
                }
            }
        }))?;
        assert_eq!(full.sheen, 1.0);
        assert!((full.sheen_color - Vec3::new(0.8, 0.4, 0.2)).length() < 1e-6);
        assert!((full.sheen_roughness - 0.35).abs() < 1e-6);
        assert!((full.anisotropy - 0.7).abs() < 1e-6);
        assert!((full.anisotropy_rotation - 0.6).abs() < 1e-6);
        assert!((full.iridescence - 0.9).abs() < 1e-6);
        assert!((full.iridescence_ior - 1.8).abs() < 1e-6);
        assert!((full.iridescence_thickness - 520.0).abs() < 1e-6);

        let empty_exts = load_mat(&json!({
            "name": "Defaults",
            "extensions": {
                "KHR_materials_sheen": {},
                "KHR_materials_anisotropy": {},
                "KHR_materials_iridescence": {}
            }
        }))?;
        assert_eq!(empty_exts.sheen, 0.0);
        assert_eq!(empty_exts.sheen_color, Vec3::ZERO);
        assert_eq!(empty_exts.sheen_roughness, 0.0);
        assert_eq!(empty_exts.anisotropy, 0.0);
        assert_eq!(empty_exts.anisotropy_rotation, 0.0);
        assert_eq!(empty_exts.iridescence, 0.0);
        assert!((empty_exts.iridescence_ior - 1.3).abs() < 1e-6);
        assert!((empty_exts.iridescence_thickness - 400.0).abs() < 1e-6);

        let hdr_sheen = load_mat(&json!({
            "name": "HdrSheen",
            "extensions": {
                "KHR_materials_sheen": {"sheenColorFactor": [1.5, 0.5, 0.0]}
            }
        }))?;
        assert_eq!(hdr_sheen.sheen, 1.0);
        assert!((hdr_sheen.sheen_color - Vec3::new(1.5, 0.5, 0.0)).length() < 1e-6);

        let zero_sheen = load_mat(&json!({
            "name": "ZeroSheen",
            "extensions": {
                "KHR_materials_sheen": {"sheenColorFactor": [0.0, 0.0, 0.0], "sheenRoughnessFactor": 0.8}
            }
        }))?;
        assert_eq!(zero_sheen.sheen, 0.0);
        assert_eq!(zero_sheen.sheen_color, Vec3::ZERO);
        assert!((zero_sheen.sheen_roughness - 0.8).abs() < 1e-6);

        let plain = load_mat(&json!({"pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1]}}))?;
        let def = Material::default();
        assert_eq!(
            (plain.sheen, plain.sheen_color, plain.sheen_roughness),
            (def.sheen, def.sheen_color, def.sheen_roughness)
        );
        assert_eq!((plain.anisotropy, plain.anisotropy_rotation), (def.anisotropy, def.anisotropy_rotation));
        assert_eq!(
            (plain.iridescence, plain.iridescence_ior, plain.iridescence_thickness),
            (def.iridescence, def.iridescence_ior, def.iridescence_thickness)
        );
        Ok(())
    }

    #[test]
    fn invalid_gltf_material_and_texture_extensions_fail_naming_the_material() -> Result<()> {
        let (mut bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let png = png_bytes(1, 1, &[255, 255, 255, 255]);
        let img_offset = bin.len();
        bin.extend_from_slice(&png);
        let img_view = format!(r#",{{"buffer":0,"byteOffset":{img_offset},"byteLength":{}}}"#, png.len());
        let load_err = |mat_json: Value| -> String {
            let json = build_gltf_json(
                bin.len(),
                None,
                uv_offset,
                idx_offset,
                pos_len,
                r#"{"bufferView":3,"mimeType":"image/png"}"#,
                &img_view,
                &mat_json.to_string(),
            );
            error_of(load(&build_glb(&json, &bin)))
        };

        let cases = [
            (
                json!({"name": "BadTexObj", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0, "extensions": {"KHR_texture_transform": 42}}}}),
                "BadTexObj",
                "KHR_texture_transform",
            ),
            (
                json!({"name": "BadOffsetLen", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0, "extensions": {"KHR_texture_transform": {"offset": [0.1, 0.2, 0.3]}}}}}),
                "BadOffsetLen",
                "offset",
            ),
            (
                json!({"name": "BadScaleInf", "normalTexture": {"index": 0, "extensions": {"KHR_texture_transform": {"scale": [1e39, 1.0]}}}}),
                "BadScaleInf",
                "scale",
            ),
            (
                json!({"name": "BadRotType", "emissiveTexture": {"index": 0, "extensions": {"KHR_texture_transform": {"rotation": "half"}}}}),
                "BadRotType",
                "rotation",
            ),
            (
                json!({"name": "BadRotInf", "occlusionTexture": {"index": 0, "extensions": {"KHR_texture_transform": {"rotation": 1e39}}}}),
                "BadRotInf",
                "rotation",
            ),
            (
                json!({"name": "BadMrOffset", "pbrMetallicRoughness": {"metallicRoughnessTexture": {"index": 0, "extensions": {"KHR_texture_transform": {"offset": [0.5]}}}}}),
                "BadMrOffset",
                "offset",
            ),
            (
                json!({"name": "BadSheenObj", "extensions": {"KHR_materials_sheen": []}}),
                "BadSheenObj",
                "KHR_materials_sheen",
            ),
            (
                json!({"name": "BadSheenLen", "extensions": {"KHR_materials_sheen": {"sheenColorFactor": [0.5, 0.2]}}}),
                "BadSheenLen",
                "sheenColorFactor",
            ),
            (
                json!({"name": "BadSheenNeg", "extensions": {"KHR_materials_sheen": {"sheenColorFactor": [-0.1, 0.0, 0.0]}}}),
                "BadSheenNeg",
                "sheenColor",
            ),
            (
                json!({"name": "BadSheenInf", "extensions": {"KHR_materials_sheen": {"sheenColorFactor": [1e39, 0.0, 0.0]}}}),
                "BadSheenInf",
                "sheenColorFactor",
            ),
            (
                json!({"name": "BadSheenRough", "extensions": {"KHR_materials_sheen": {"sheenRoughnessFactor": 1.2}}}),
                "BadSheenRough",
                "sheenRoughness",
            ),
            (
                json!({"name": "BadSheenRoughInf", "extensions": {"KHR_materials_sheen": {"sheenRoughnessFactor": -1e39}}}),
                "BadSheenRoughInf",
                "sheenRoughnessFactor",
            ),
            (
                json!({"name": "BadAnisoObj", "extensions": {"KHR_materials_anisotropy": null}}),
                "BadAnisoObj",
                "KHR_materials_anisotropy",
            ),
            (
                json!({"name": "BadAnisoStr", "extensions": {"KHR_materials_anisotropy": {"anisotropyStrength": 1.5}}}),
                "BadAnisoStr",
                "anisotropy",
            ),
            (
                json!({"name": "BadAnisoNeg", "extensions": {"KHR_materials_anisotropy": {"anisotropyStrength": -0.2}}}),
                "BadAnisoNeg",
                "anisotropy",
            ),
            (
                json!({"name": "BadAnisoRot", "extensions": {"KHR_materials_anisotropy": {"anisotropyRotation": 1e39}}}),
                "BadAnisoRot",
                "anisotropyRotation",
            ),
            (
                json!({"name": "BadIridObj", "extensions": {"KHR_materials_iridescence": true}}),
                "BadIridObj",
                "KHR_materials_iridescence",
            ),
            (
                json!({"name": "BadIridFactor", "extensions": {"KHR_materials_iridescence": {"iridescenceFactor": 1.1}}}),
                "BadIridFactor",
                "iridescence",
            ),
            (
                json!({"name": "BadIridIorLow", "extensions": {"KHR_materials_iridescence": {"iridescenceIor": 0.9}}}),
                "BadIridIorLow",
                "iridescenceIor",
            ),
            (
                json!({"name": "BadIridIorHigh", "extensions": {"KHR_materials_iridescence": {"iridescenceIor": 2.8}}}),
                "BadIridIorHigh",
                "iridescenceIor",
            ),
            (
                json!({"name": "BadIridThickNeg", "extensions": {"KHR_materials_iridescence": {"iridescenceThicknessMaximum": -10.0}}}),
                "BadIridThickNeg",
                "iridescenceThickness",
            ),
            (
                json!({"name": "BadIridThickHigh", "extensions": {"KHR_materials_iridescence": {"iridescenceThicknessMaximum": 1500.0}}}),
                "BadIridThickHigh",
                "iridescenceThickness",
            ),
            (
                json!({"name": "BadIridThickInf", "extensions": {"KHR_materials_iridescence": {"iridescenceThicknessMaximum": 1e39}}}),
                "BadIridThickInf",
                "iridescenceThicknessMaximum",
            ),
        ];
        for (mat_json, mat_name, field) in cases {
            let message = load_err(mat_json);
            assert!(
                message.contains(mat_name) && message.contains(field),
                "expected {mat_name} and {field} in: {message}"
            );
        }
        Ok(())
    }

    fn extended_materials_scene(with_extensions: bool) -> Result<Scene> {
        let mut bin = Bin::new();
        let png = png_bytes(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255]);
        let img_view = bin.views.len();
        bin.views.push(json!({"buffer": 0, "byteOffset": bin.bytes.len(), "byteLength": png.len()}));
        bin.bytes.extend_from_slice(&png);
        let uvs = bin.f32("VEC2", &[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
        let normals = bin.f32("VEC3", &QUAD_NORMALS);
        let mut p0 = quad_primitive(
            &mut bin,
            &[-1.8, 0.5, 0.0, -0.9, 0.5, 0.0, -0.9, -0.5, 0.0, -1.8, -0.5, 0.0],
            &[("NORMAL", normals), ("TEXCOORD_0", uvs)],
        );
        p0["material"] = json!(0);
        let mut p1 = quad_primitive(
            &mut bin,
            &[-0.8, 0.5, 0.0, 0.0, 0.5, 0.0, 0.0, -0.5, 0.0, -0.8, -0.5, 0.0],
            &[("NORMAL", normals)],
        );
        p1["material"] = json!(1);
        let mut p2 = quad_primitive(
            &mut bin,
            &[0.1, 0.5, 0.0, 0.9, 0.5, 0.0, 0.9, -0.5, 0.0, 0.1, -0.5, 0.0],
            &[("NORMAL", normals)],
        );
        p2["material"] = json!(2);
        let mut p3 = quad_primitive(
            &mut bin,
            &[1.0, 0.5, 0.0, 1.8, 0.5, 0.0, 1.8, -0.5, 0.0, 1.0, -0.5, 0.0],
            &[("NORMAL", normals)],
        );
        p3["material"] = json!(3);
        let materials = if with_extensions {
            json!([
                {
                    "doubleSided": true,
                    "pbrMetallicRoughness": {
                        "baseColorTexture": {
                            "index": 0,
                            "extensions": {"KHR_texture_transform": {"offset": [0.25, 0.0], "scale": [2.0, 2.0], "rotation": std::f32::consts::FRAC_PI_4}}
                        },
                        "metallicFactor": 0.0,
                        "roughnessFactor": 0.8
                    }
                },
                {
                    "doubleSided": true,
                    "pbrMetallicRoughness": {"baseColorFactor": [0.2, 0.2, 0.35, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8},
                    "extensions": {"KHR_materials_sheen": {"sheenColorFactor": [1.0, 0.85, 0.7], "sheenRoughnessFactor": 0.25}}
                },
                {
                    "doubleSided": true,
                    "pbrMetallicRoughness": {"baseColorFactor": [0.85, 0.85, 0.9, 1.0], "metallicFactor": 1.0, "roughnessFactor": 0.25},
                    "extensions": {"KHR_materials_anisotropy": {"anisotropyStrength": 0.85, "anisotropyRotation": 0.7}}
                },
                {
                    "doubleSided": true,
                    "pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.82, 0.88, 1.0], "metallicFactor": 0.9, "roughnessFactor": 0.2},
                    "extensions": {"KHR_materials_iridescence": {"iridescenceFactor": 1.0, "iridescenceIor": 1.6, "iridescenceThicknessMaximum": 420.0}}
                }
            ])
        } else {
            json!([
                {"doubleSided": true, "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 0.8}},
                {"doubleSided": true, "pbrMetallicRoughness": {"baseColorFactor": [0.2, 0.2, 0.35, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8}},
                {"doubleSided": true, "pbrMetallicRoughness": {"baseColorFactor": [0.85, 0.85, 0.9, 1.0], "metallicFactor": 1.0, "roughnessFactor": 0.25}},
                {"doubleSided": true, "pbrMetallicRoughness": {"baseColorFactor": [0.8, 0.82, 0.88, 1.0], "metallicFactor": 0.9, "roughnessFactor": 0.2}}
            ])
        };
        let glb = bin.glb(json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [p0, p1, p2, p3]}],
            "images": [{"bufferView": img_view, "mimeType": "image/png"}],
            "samplers": [{"wrapS": 10497, "wrapT": 10497, "magFilter": 9728}],
            "textures": [{"source": 0, "sampler": 0}],
            "materials": materials
        }));
        let parts = load(&glb)?;
        Ok(Scene {
            camera: Camera { position: Vec3::new(0.0, 0.4, 3.6), ..Camera::default() },
            environment: Environment::Studio,
            lights: vec![
                Light { kind: LightKind::Ambient, intensity: 0.2, ..Light::default() },
                Light {
                    kind: LightKind::Directional,
                    intensity: 2.5,
                    position: Vec3::new(2.0, 2.0, 3.0),
                    ..Light::default()
                },
            ],
            antialias: 1,
            objects: parts
                .into_iter()
                .map(|part| Object::Mesh { mesh: part.mesh, matrix: part.matrix, material: part.material })
                .collect(),
            ..Scene::default()
        })
    }

    #[test]
    fn gltf_material_and_texture_extensions_render_with_cpu_gpu_parity_and_determinism() -> Result<()> {
        let plain = render::render(&extended_materials_scene(false)?, 160, 96, 1)?;
        let scene = extended_materials_scene(true)?;
        let cpu_one = render::render(&scene, 160, 96, 1)?;
        let cpu_four = render::render(&scene, 160, 96, 4)?;
        assert_eq!(cpu_one.rgba, cpu_four.rgba, "extended glTF CPU 1T == 4T");
        assert_ne!(plain.rgba, cpu_one.rgba, "extensions visibly change the rendered image");
        #[cfg(feature = "gpu")]
        if let Some((device, queue)) = gpu_device() {
            let gpu = crate::gpu::render_gpu(&device, &queue, &scene, 160, 96)?.read(&device, &queue)?;
            let db = psnr(&cpu_one.rgba, &gpu.rgba);
            assert!(db >= 35.0, "extended glTF GPU matches CPU: {db:.2} dB");
            let renderer = Arc::new(crate::gpu::GpuRenderer::new(&device, &queue)?);
            let paint = |renderer: &crate::gpu::GpuRenderer| {
                let image = renderer.encode_and_submit(&scene, 160, 96).expect("encodes");
                blake3::hash(&image.read(&device, &queue).expect("readback").rgba)
            };
            let one = paint(&renderer);
            let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
                let handles: Vec<_> = (0..4)
                    .map(|_| {
                        let renderer = renderer.clone();
                        scope.spawn(move || paint(&renderer))
                    })
                    .collect();
                handles.into_iter().map(|handle| handle.join().expect("thread")).collect()
            });
            assert!(hashes.iter().all(|hash| *hash == one), "extended glTF GPU 1T == 4T");
        }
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
                "VEC2" => 2,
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

    fn quad_primitive(bin: &mut Bin, positions: &[f32], extra: &[(&str, usize)]) -> Value {
        let positions = bin.positions(positions);
        let indices = bin.u16("SCALAR", &[0, 2, 1, 0, 3, 2]);
        let mut attributes = json!({"POSITION": positions});
        for (name, accessor) in extra {
            attributes[*name] = json!(accessor);
        }
        json!({"attributes": attributes, "indices": indices, "material": 0, "mode": 4})
    }

    fn quad(bin: &mut Bin, positions: &[f32], extra: &[(&str, usize)]) -> Value {
        json!({"primitives": [quad_primitive(bin, positions, extra)]})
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
    const SHIFT_POSITIONS: [f32; 12] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    const X_NORMALS: [f32; 12] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    /// A quad skinned to a two-joint chain beside it in the scene: the top vertices are half `joint 0` and half
    /// `joint 1`, the bottom ones follow `joint 0`; "Swing" turns `joint 1` 45° about Z. `morph` adds a target that
    /// shifts every vertex one unit along X (node weight 1); without `normals` the primitive is flat-shaded.
    fn skinned_model(mesh_x: f32, morph: bool, normals: bool) -> Vec<u8> {
        let mut bin = Bin::new();
        let mut attributes = Vec::new();
        if normals {
            attributes.push(("NORMAL", bin.f32("VEC3", &X_NORMALS)));
        }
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
        attributes.extend([("JOINTS_0", joints), ("WEIGHTS_0", weights)]);
        let mut mesh = quad(&mut bin, &STRIP_POSITIONS, &attributes);
        let mut node = json!({"mesh": 0, "skin": 0, "translation": [mesh_x, 0.0, 0.0]});
        if morph {
            mesh["primitives"][0]["targets"] = json!([{"POSITION": bin.positions(&SHIFT_POSITIONS)}]);
            node["weights"] = json!([1.0]);
        }
        bin.glb(json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0, 1]}],
            "nodes": [
                node,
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
        let asset = load_asset(&skinned_model(10.0, false, true))?;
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

        let moved = load_asset(&skinned_model(0.0, false, true))?.evaluate(Some(ClipSelector::Index(0)), 0.5, true)?;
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

    const QUAD_NORMALS: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
    const TALL_POSITIONS: [f32; 12] = [0.0, 0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    const TALL_NORMALS: [f32; 12] = [0.6, 0.0, 0.0, 0.6, 0.0, 0.0, 0.6, 0.0, 0.0, 0.6, 0.0, 0.0];
    const WIDE_POSITIONS: [f32; 12] = [-0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.5, 0.0, 0.0, -0.5, 0.0, 0.0];
    const LIFT_POSITIONS: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

    /// The quad facing the camera with two morph targets: "Tall" lifts its top edge by 0.5 and tilts every normal
    /// towards +X, "Wide" moves its side edges out by 0.5; the TANGENT deltas are ignored.
    fn morph_primitive(bin: &mut Bin) -> Value {
        let (tall, tall_normals, tangent, wide) = (
            bin.positions(&TALL_POSITIONS),
            bin.f32("VEC3", &TALL_NORMALS),
            bin.f32("VEC3", &[0.0; 12]),
            bin.positions(&WIDE_POSITIONS),
        );
        let normals = bin.f32("VEC3", &QUAD_NORMALS);
        let mut primitive = quad_primitive(bin, &QUAD_POSITIONS, &[("NORMAL", normals)]);
        primitive["targets"] =
            json!([{ "POSITION": tall, "NORMAL": tall_normals, "TANGENT": tangent }, { "POSITION": wide }]);
        primitive
    }

    fn glb_of(bin: Bin, nodes: Value, mesh: Value, animations: Option<Value>) -> Vec<u8> {
        let roots: Vec<usize> = (0..nodes.as_array().expect("nodes").len()).collect();
        let mut document = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": roots}],
            "nodes": nodes,
            "meshes": [mesh],
            "materials": [red_material()]
        });
        if let Some(animations) = animations {
            document["animations"] = animations;
        }
        bin.glb(document)
    }

    fn weights_clip(bin: &mut Bin, name: &str, interpolation: &str, output: Vec<f32>) -> Value {
        let (times, output) = (bin.f32("SCALAR", &[0.0, 1.0]), bin.f32("SCALAR", &output));
        json!({
            "name": name,
            "samplers": [{"input": times, "interpolation": interpolation, "output": output}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]
        })
    }

    /// The clips "Fade" (LINEAR, keys `[0, 0]`, `[1, 0.5]`, `[0, 0]`), "Hold" (STEP, two keys) and "Spline"
    /// (CUBICSPLINE, out-tangent `[2, 0]` at the first key and in-tangent `[0, 1]` at the second).
    fn morph_clips(bin: &mut Bin) -> Vec<Value> {
        let three_keys = bin.f32("SCALAR", &[0.0, 1.0, 2.0]);
        let two_keys = bin.f32("SCALAR", &[0.0, 1.0]);
        let channel = json!([{"sampler": 0, "target": {"node": 0, "path": "weights"}}]);
        vec![
            json!({"name": "Fade", "samplers": [{"input": three_keys, "interpolation": "LINEAR", "output": bin.f32("SCALAR", &[0.0, 0.0, 1.0, 0.5, 0.0, 0.0])}], "channels": channel}),
            json!({"name": "Hold", "samplers": [{"input": two_keys, "interpolation": "STEP", "output": bin.f32("SCALAR", &[0.0, 0.0, 1.0, 0.5])}], "channels": channel}),
            json!({"name": "Spline", "samplers": [{"input": two_keys, "interpolation": "CUBICSPLINE", "output": bin.f32("SCALAR", &[0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 1.0, 0.5, 0.0, 0.0])}], "channels": channel}),
        ]
    }

    fn morph_quad(
        mesh_weights: Option<Value>,
        node_weights: Option<Value>,
        extra_clip: Option<&dyn Fn(&mut Bin) -> Value>,
    ) -> Vec<u8> {
        let mut bin = Bin::new();
        let primitive = morph_primitive(&mut bin);
        let mut animations = morph_clips(&mut bin);
        if let Some(extra) = extra_clip {
            animations.push(extra(&mut bin));
        }
        let mut mesh = json!({"primitives": [primitive]});
        if let Some(weights) = mesh_weights {
            mesh["weights"] = weights;
        }
        let mut node = json!({"mesh": 0});
        if let Some(weights) = node_weights {
            node["weights"] = weights;
        }
        glb_of(bin, json!([node]), mesh, Some(json!(animations)))
    }

    #[test]
    fn static_morph_weights_displace_a_still_model_and_node_weights_override_mesh_weights() -> Result<()> {
        let plain = load(&morph_quad(None, None, None))?;
        for (vertex, source) in plain[0].mesh.positions.iter().zip(QUAD_POSITIONS.as_chunks::<3>().0) {
            assert_eq!(*vertex, Vec3::from_array(*source), "no weights, no displacement");
        }
        assert_eq!(plain[0].mesh.normals, [Vec3::Z; 4]);
        let zero = load(&morph_quad(Some(json!([0.0, 0.0])), None, None))?;
        assert_eq!(zero[0].mesh.positions, plain[0].mesh.positions, "zero weights displace nothing");

        let tall = load(&morph_quad(Some(json!([1.0, 0.0])), None, None))?;
        assert_eq!(tall[0].mesh.positions[0], Vec3::new(-0.5, 1.0, 0.0), "the Tall target lifts the top edge");
        assert_eq!(tall[0].mesh.positions[2], Vec3::new(0.5, -0.5, 0.0), "and leaves the bottom edge");
        assert_eq!(tall[0].mesh.normals, [Vec3::new(0.6, 0.0, 1.0).normalize(); 4], "tilted, renormalized normals");
        assert_eq!(tall[0].mesh.indices, plain[0].mesh.indices);

        let wide = load(&morph_quad(Some(json!([1.0, 0.0])), Some(json!([0.0, 1.0])), None))?;
        assert_eq!(wide[0].mesh.positions[0], Vec3::new(-1.0, 0.5, 0.0), "node weights replace the mesh weights");
        assert_eq!(wide[0].mesh.positions[1], Vec3::new(1.0, 0.5, 0.0));
        assert_eq!(wide[0].mesh.normals, [Vec3::Z; 4], "a zero weight leaves the normals alone");

        let both = load(&morph_quad(Some(json!([0.5, 0.25])), None, None))?;
        assert_eq!(both[0].mesh.positions[0], Vec3::new(-0.625, 0.75, 0.0), "weights scale each target");
        assert_eq!(both[0].mesh.normals, [Vec3::new(0.3, 0.0, 1.0).normalize(); 4]);
        Ok(())
    }

    #[test]
    fn a_weights_channel_drives_morph_targets_with_linear_step_and_cubic_spline_keys() -> Result<()> {
        let asset = load_asset(&morph_quad(None, None, None))?;
        let corner =
            |selector, time| asset.evaluate(Some(selector), time, false).map(|parts| parts[0].mesh.positions[0]);
        near(
            corner(ClipSelector::Name("Fade"), 0.5)?,
            Vec3::new(-0.625, 0.75, 0.0),
            "LINEAR half way from [0, 0] to [1, 0.5]",
        );
        near(
            corner(ClipSelector::Name("Fade"), 1.5)?,
            Vec3::new(-0.625, 0.75, 0.0),
            "and half way back down its second segment",
        );
        near(corner(ClipSelector::Name("Hold"), 0.5)?, Vec3::new(-0.5, 0.5, 0.0), "STEP holds its first key");
        near(corner(ClipSelector::Name("Hold"), 1.0)?, Vec3::new(-0.75, 1.0, 0.0), "until the next one");
        near(
            corner(ClipSelector::Name("Spline"), 0.5)?,
            Vec3::new(-0.5625, 0.875, 0.0),
            "Hermite: half way each weight is 0.5·(p0 + p1) + span/8·(out0 − in1) = [0.75, 0.125]",
        );
        near(corner(ClipSelector::Name("Spline"), 0.0)?, Vec3::new(-0.5, 0.5, 0.0), "a spline passes through its keys");
        assert_eq!(
            corner(ClipSelector::Index(2), 0.5)?,
            corner(ClipSelector::Name("Spline"), 0.5)?,
            "index 2 is Spline"
        );

        let faded = asset.evaluate(Some(ClipSelector::Name("Fade")), 0.5, false)?;
        assert_eq!(
            faded[0].mesh.normals,
            [Vec3::new(0.3, 0.0, 1.0).normalize(); 4],
            "normal deltas scale by the weight and renormalize"
        );
        assert_eq!(faded[0].mesh.indices, plain_indices(), "morphing keeps the triangles");
        Ok(())
    }

    fn plain_indices() -> Vec<u32> {
        vec![0, 2, 1, 0, 3, 2]
    }

    #[test]
    fn a_weights_channel_wraps_or_clamps_like_a_trs_channel_and_replaces_the_static_weights() -> Result<()> {
        let asset = load_asset(&morph_quad(Some(json!([1.0, 0.0])), Some(json!([0.0, 1.0])), None))?;
        let corner =
            |selector, time, looping| asset.evaluate(selector, time, looping).map(|parts| parts[0].mesh.positions[0]);
        near(corner(None, 0.0, true)?, Vec3::new(-1.0, 0.5, 0.0), "the rest pose keeps the node weights");
        near(
            corner(Some(ClipSelector::Name("Fade")), 0.0, true)?,
            Vec3::new(-0.5, 0.5, 0.0),
            "a channel's first key replaces them",
        );
        near(
            corner(Some(ClipSelector::Name("Fade")), 2.5, true)?,
            Vec3::new(-0.625, 0.75, 0.0),
            "a looping clip wraps 2.5 s of a 2 s clip to 0.5 s",
        );
        near(
            corner(Some(ClipSelector::Name("Hold")), -0.5, true)?,
            Vec3::new(-0.5, 0.5, 0.0),
            "a negative time wraps into the loop",
        );
        near(
            corner(Some(ClipSelector::Name("Fade")), 2.5, false)?,
            Vec3::new(-0.5, 0.5, 0.0),
            "a clamped clip holds its last key",
        );
        near(corner(Some(ClipSelector::Name("Fade")), -0.5, false)?, Vec3::new(-0.5, 0.5, 0.0), "and its first");
        assert!(error_of(asset.evaluate(Some(ClipSelector::Name("Fade")), f32::NAN, true)).contains("finite"));
        Ok(())
    }

    #[test]
    fn morph_targets_are_applied_before_skinning() -> Result<()> {
        let asset = load_asset(&skinned_model(0.0, true, true))?;
        let rest = asset.evaluate(None, 0.0, true)?;
        for (posed, source) in rest[0].mesh.positions.iter().zip(STRIP_POSITIONS.as_chunks::<3>().0) {
            near(
                *posed,
                Vec3::from_array(*source) + Vec3::X,
                "the morph shifts every vertex and the bind pose keeps it",
            );
        }
        let half = asset.evaluate(Some(ClipSelector::Name("Swing")), 0.5, true)?;
        let world = |vertex: usize| half[0].matrix.transform_point3(half[0].mesh.positions[vertex]);
        near(world(2), Vec3::new(1.25, 0.0, 0.0), "a vertex on joint 0 alone moves by the morph only");
        let (sin, cos) = (22.5f32.to_radians().sin(), 22.5f32.to_radians().cos());
        let morphed_first = (Vec3::new(1.25, 1.0, 0.0) + Vec3::new(1.25 * cos, 1.0 + 1.25 * sin, 0.0)) * 0.5;
        near(world(1), morphed_first, "the morphed vertex is skinned");
        let skinned_first = (Vec3::new(0.25, 1.0, 0.0) + Vec3::new(0.25 * cos, 1.0 + 0.25 * sin, 0.0)) * 0.5 + Vec3::X;
        assert!((world(1) - skinned_first).length() > 0.05, "skinning first would give {skinned_first}");
        let (sin, cos) = (11.25f32.to_radians().sin(), 11.25f32.to_radians().cos());
        near(half[0].mesh.normals[1], Vec3::new(cos, sin, 0.0), "the morph leaves the normals to the skin");
        Ok(())
    }

    #[test]
    fn a_flat_shaded_skinned_primitive_poses_instead_of_running_past_its_joint_sets() -> Result<()> {
        let asset = load_asset(&skinned_model(0.0, false, false))?;
        let bind = asset.evaluate(Some(ClipSelector::Name("Swing")), 0.0, true)?;
        assert_eq!(bind[0].mesh.positions.len(), 6, "flat shading splits the quad's corners");
        assert_eq!(bind[0].mesh.normals, [Vec3::Z; 6], "a flat primitive carries face normals");
        let half = asset.evaluate(Some(ClipSelector::Name("Swing")), 0.5, true)?;
        assert_eq!(half[0].mesh.normals, [Vec3::Z; 6], "a turn about Z leaves them on Z");
        let top = half[0].matrix.transform_point3(half[0].mesh.positions[2]);
        assert!(top.y > 1.0 && top.x < 0.25, "a top corner is carried towards joint 1's turn: {top}");
        let bottom = half[0].matrix.transform_point3(half[0].mesh.positions[1]);
        assert_eq!(bottom, Vec3::new(0.25, 0.0, 0.0), "a bottom corner stays on joint 0");
        Ok(())
    }

    #[test]
    fn every_primitive_of_a_morphed_node_moves_and_primitives_without_targets_keep_their_mesh() -> Result<()> {
        let model = |node_weights: &[f32]| {
            let mut bin = Bin::new();
            let morphed = morph_primitive(&mut bin);
            let normals = bin.f32("VEC3", &QUAD_NORMALS);
            let plain = quad_primitive(&mut bin, &QUAD_POSITIONS, &[("NORMAL", normals)]);
            let clips = morph_clips(&mut bin);
            glb_of(
                bin,
                json!([{"mesh": 0, "weights": node_weights}]),
                json!({"primitives": [morphed, plain], "weights": [1.0, 0.0]}),
                Some(json!(clips)),
            )
        };
        let still = load(&model(&[0.0, 1.0]))?;
        assert_eq!(still.len(), 2);
        assert_eq!(
            still[0].mesh.positions[0],
            Vec3::new(-1.0, 0.5, 0.0),
            "the morphed primitive follows the node weights"
        );
        assert_eq!(still[1].mesh.positions[0], Vec3::new(-0.5, 0.5, 0.0), "a primitive without targets is untouched");

        let asset = load_asset(&model(&[0.0, 0.0]))?;
        let rest = asset.evaluate(None, 0.0, true)?;
        let posed = asset.evaluate(Some(ClipSelector::Name("Hold")), 1.0, false)?;
        assert!(Arc::ptr_eq(&asset.parts[0].mesh, &rest[0].mesh), "zero weights reuse the parsed mesh");
        assert!(Arc::ptr_eq(&asset.parts[1].mesh, &posed[1].mesh), "a primitive without targets always does");
        assert_eq!(posed[0].mesh.positions[0], Vec3::new(-0.75, 1.0, 0.0), "the node's weights animate");
        assert_eq!(posed[1].mesh.positions[0], Vec3::new(-0.5, 0.5, 0.0));
        Ok(())
    }

    #[test]
    fn a_primitive_without_normals_morphs_and_keeps_flat_face_normals() -> Result<()> {
        let model = |weights: &[f32]| {
            let mut bin = Bin::new();
            let lift = bin.positions(&LIFT_POSITIONS);
            let mut primitive = quad_primitive(&mut bin, &QUAD_POSITIONS, &[]);
            primitive["targets"] = json!([{"POSITION": lift}]);
            glb_of(bin, json!([{"mesh": 0, "weights": weights}]), json!({"primitives": [primitive]}), None)
        };
        let lifted = load(&model(&[1.0]))?;
        let (top_left, top_right, bottom_right, bottom_left) = (
            Vec3::new(-0.5, 0.5, 1.0),
            Vec3::new(0.5, 0.5, 1.0),
            Vec3::new(0.5, -0.5, 0.0),
            Vec3::new(-0.5, -0.5, 0.0),
        );
        assert_eq!(
            lifted[0].mesh.positions,
            [top_left, bottom_right, top_right, top_left, bottom_left, bottom_right],
            "every flat-shaded corner follows its vertex's displacement"
        );
        let face = (bottom_right - top_left).cross(top_right - top_left).normalize();
        assert_eq!(lifted[0].mesh.normals, [face; 6], "the face normals follow the morphed triangles");
        let plain = load(&model(&[0.0]))?;
        assert_eq!(plain[0].mesh.normals, [Vec3::Z; 6], "zero weights keep the flat quad");
        assert_eq!(
            plain[0].mesh.positions,
            [top_left, bottom_right, top_right, top_left, bottom_left, bottom_right]
                .map(|position| Vec3::new(position.x, position.y, 0.0)),
            "and its corners"
        );
        Ok(())
    }

    #[test]
    fn broken_morph_targets_and_weights_are_errors_naming_the_issue() -> Result<()> {
        let still = |glb: Vec<u8>| error_of(load(&glb));
        let animated = |glb: Vec<u8>| error_of(load_asset(&glb));
        assert!(
            still(morph_quad(Some(json!([1.0])), None, None))
                .contains("a model mesh has 1 weights, but its mesh has 2 morph targets")
        );
        assert!(
            still(morph_quad(Some(json!([1.0])), Some(json!([1.0, 0.0, 0.0])), None))
                .contains("a model node has 3 weights, but its mesh has 2 morph targets")
        );
        assert!(
            still(morph_quad(Some(json!([1e39, 0.0])), None, None)).contains("a model mesh has a non-finite weight")
        );
        assert!(
            still(morph_quad(None, Some(json!([0.0, -1e39])), None)).contains("a model node has a non-finite weight")
        );

        let mut bin = Bin::new();
        let plain = quad_primitive(&mut bin, &QUAD_POSITIONS, &[]);
        let no_targets = glb_of(bin, json!([{"mesh": 0, "weights": [0.0]}]), json!({"primitives": [plain]}), None);
        assert!(still(no_targets).contains("a model node has 1 weights, but its mesh has no morph targets"));

        let with_targets = |targets: &dyn Fn(&mut Bin) -> Value, weights: &[f32]| {
            let mut bin = Bin::new();
            let normals = bin.f32("VEC3", &QUAD_NORMALS);
            let mut primitive = quad_primitive(&mut bin, &QUAD_POSITIONS, &[("NORMAL", normals)]);
            primitive["targets"] = targets(&mut bin);
            glb_of(bin, json!([{"mesh": 0, "weights": weights}]), json!({"primitives": [primitive]}), None)
        };
        let tall = |bin: &mut Bin| bin.positions(&TALL_POSITIONS);
        let tall_normals = |bin: &mut Bin| bin.f32("VEC3", &TALL_NORMALS);
        let wide = |bin: &mut Bin| bin.positions(&WIDE_POSITIONS);
        let short = |bin: &mut Bin| bin.positions(&[0.0, 0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0]);
        let vec2 = |bin: &mut Bin| bin.f32("VEC2", &[0.0, 0.5, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0]);
        let nan = |bin: &mut Bin| bin.f32("VEC3", &[0.0, 0.5, 0.0, 0.0, 0.5, f32::NAN, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let both = [1.0, 1.0];
        let error = |targets: &dyn Fn(&mut Bin) -> Value| still(with_targets(targets, &both));
        let message = error(&|bin| json!([{"POSITION": short(bin)}, {"POSITION": wide(bin)}]));
        assert!(
            message.contains("morph target 0 has 3 position deltas where the primitive has 4 vertices"),
            "{message}"
        );
        assert!(
            error(&|bin| json!([{"POSITION": nan(bin)}, {"POSITION": wide(bin)}]))
                .contains("morph target 0 has a non-finite position delta")
        );
        assert!(
            error(&|bin| json!([{"POSITION": tall(bin), "NORMAL": nan(bin)}, {"POSITION": wide(bin)}]))
                .contains("morph target 0 has a non-finite normal delta")
        );
        assert!(
            error(&|bin| json!([{"POSITION": vec2(bin)}, {"POSITION": wide(bin)}]))
                .contains("morph target 0 has position deltas that are not VEC3 float")
        );
        assert!(
            error(&|bin| json!([{"POSITION": tall(bin), "NORMAL": tall_normals(bin)}, {"NORMAL": tall_normals(bin)}]))
                .contains("morph target 1 has no position deltas")
        );
        let message = still(with_targets(&|bin| json!(vec![json!({"POSITION": tall(bin)}); 65]), &vec![0.0; 65]));
        assert!(message.contains("a model primitive has 65 morph targets, more than the 64 supported"), "{message}");

        let mut bin = Bin::new();
        let mut two = morph_primitive(&mut bin);
        two["targets"] = json!(two["targets"].as_array().expect("targets")[..1]);
        let three = morph_primitive(&mut bin);
        let inconsistent = glb_of(bin, json!([{"mesh": 0}]), json!({"primitives": [two, three]}), None);
        assert!(still(inconsistent).contains("a model mesh has primitives with 1 and 2 morph targets"));

        let mut bin = Bin::new();
        let vertices = 90_000;
        let positions: Vec<f32> = (0..vertices).flat_map(|index| [index as f32 * 0.001, 0.0, 0.0]).collect();
        let positions = bin.positions(&positions);
        let normals = bin.f32("VEC3", &vec![0.0; 3 * vertices]);
        let targets: Vec<Value> = vec![json!({"POSITION": positions}); 64];
        let huge = glb_of(
            bin,
            json!([{"mesh": 0}]),
            json!({"primitives": [{"attributes": {"POSITION": positions, "NORMAL": normals}, "mode": 4, "targets": targets}]}),
            None,
        );
        assert!(
            still(huge).contains(
                "a model primitive's 64 morph targets over 90000 vertices take 66 MiB, over the 64 MiB limit"
            )
        );

        let short_clip = |bin: &mut Bin| weights_clip(bin, "Blink", "LINEAR", vec![0.0, 0.0, 1.0]);
        let short_spline = |bin: &mut Bin| weights_clip(bin, "Blink", "CUBICSPLINE", vec![0.0; 5]);
        let nan_clip = |bin: &mut Bin| weights_clip(bin, "Blink", "LINEAR", vec![0.0, 0.0, f32::NAN, 0.0]);
        assert!(
            animated(morph_quad(None, None, Some(&short_clip)))
                .contains("a model animation Blink has 3 weights where 4 are needed")
        );
        assert!(
            animated(morph_quad(None, None, Some(&short_spline)))
                .contains("a model animation Blink has 5 weights where 12 are needed")
        );
        assert!(
            animated(morph_quad(None, None, Some(&nan_clip)))
                .contains("a model animation Blink has a non-finite weight")
        );
        let mut bin = Bin::new();
        let plain = quad_primitive(&mut bin, &QUAD_POSITIONS, &[]);
        let clip = weights_clip(&mut bin, "Blink", "LINEAR", vec![0.0, 1.0]);
        let no_targets = glb_of(bin, json!([{"mesh": 0}]), json!({"primitives": [plain]}), Some(json!([clip])));
        assert!(
            animated(no_targets)
                .contains("a model animation Blink animates the weights of a mesh without morph targets")
        );
        Ok(())
    }

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
        let mse = squared / a.len() as f64;
        if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
    }

    fn animated_scenes() -> Result<Vec<Scene>> {
        let rigid = load_asset(&bounce_model(0.0))?;
        let skinned = load_asset(&skinned_model(0.0, false, true))?;
        let morphed = load_asset(&morph_quad(None, None, None))?;
        let morphed_skin = load_asset(&skinned_model(0.0, true, true))?;
        Ok([
            rigid.evaluate(Some(ClipSelector::Name("Bounce")), 0.0, true)?,
            rigid.evaluate(Some(ClipSelector::Name("Bounce")), 0.5, true)?,
            rigid.evaluate(Some(ClipSelector::Name("Bounce")), 1.0, true)?,
            skinned.evaluate(Some(ClipSelector::Index(0)), 0.0, true)?,
            skinned.evaluate(Some(ClipSelector::Index(0)), 0.5, true)?,
            morphed.evaluate(Some(ClipSelector::Name("Fade")), 0.5, true)?,
            morphed.evaluate(Some(ClipSelector::Name("Spline")), 0.5, true)?,
            morphed_skin.evaluate(Some(ClipSelector::Name("Swing")), 0.5, true)?,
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
        assert_ne!(frames[5], frames[6], "the morph weights change between clips");
        assert_ne!(frames[4], frames[7], "the morph moves the skinned strip");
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
        let mut singles = Vec::new();
        for scene in &scenes[3..] {
            let one = paint(&renderer, scene);
            let hashes: Vec<blake3::Hash> = std::thread::scope(|scope| {
                let handles: Vec<_> = (0..4)
                    .map(|_| {
                        let (renderer, paint) = (renderer.clone(), &paint);
                        scope.spawn(move || paint(&renderer, scene))
                    })
                    .collect();
                handles.into_iter().map(|handle| handle.join().expect("a thread")).collect()
            });
            assert!(
                hashes.iter().all(|hash| *hash == one),
                "a skinned or morphed pose paints the same bytes from any thread"
            );
            singles.push(one);
        }
        assert_ne!(singles[0], singles[1], "the two skin poses differ");
        assert_ne!(singles[2], singles[3], "the two morph poses differ");
        assert_ne!(singles[1], singles[4], "the morph moves the skinned strip");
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
