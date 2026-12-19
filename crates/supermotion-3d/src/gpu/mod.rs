use std::{
    borrow::Cow,
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, PoisonError, RwLock, Weak, mpsc},
};

use rustc_hash::FxHashMap;

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::env_map::EnvMap;
use crate::error::{Error, Result};
use crate::lut::Lut3D;
use crate::refraction::{Refraction, attenuation_ratio};
use crate::render::{
    BLOOM_TAPS, Image, MAX_SIDE, bloom_weights, camera_basis, camera_up, check_material, face_normal, line_vertex,
    point_quads, points_material, polyline_sides, reflection_matrix, reflector_plane, reflector_quad, sprite_material,
    sprite_quad,
};
use crate::scene::{
    AlphaMode, Blending, Dof, Environment, Fog, Instance, LightKind, MAX_SHADER_UNIFORMS, Material, Mesh, Object,
    PostFx, Scene, ShaderMaterial, ShaderUniformKind, Ssao, Texture, TextureFilter, TextureWrap, ToneMapping,
    check_clip_plane, check_lights, check_points, check_reflector, check_sprite, check_transform, linear_to_srgb,
    rect_area_basis,
};
use crate::shade::project;
use crate::shadow::{self, DepthBias, MAX_LAYERS};

const MAX_LIGHTS: usize = 32;
const LIGHT_BYTES: usize = 96;
const SHADOW_LAYER_BYTES: u64 = 64;
const FRAME_HEAD_BYTES: usize = 64 + 16 + 16 + 16 * 9 + 16 + 16 + 16 + 16;
const SHADOWS_OFFSET: usize = FRAME_HEAD_BYTES;
const LIGHTS_OFFSET: usize = SHADOWS_OFFSET + 96 * MAX_LAYERS;
const FRAME_BYTES: usize = LIGHTS_OFFSET + LIGHT_BYTES * MAX_LIGHTS;
const RADIANCE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const GLOW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OUTPUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const VERTEX_FLOATS: usize = 15;
const INSTANCE_FLOATS: usize = 29;
const DRAW_BYTES: u64 = 416;
const SHADER_PARAMS_BYTES: u64 = 16 + 16 * MAX_SHADER_UNIFORMS as u64;
const MAX_CUSTOM_PIPELINES: usize = 64;
const BLOOM_BYTES: usize = 16 * 3 + 16 * 8;
const DOWN_BRIGHT_BYTES: usize = 32;
const SSAO_BYTES: usize = 64;
const DOF_BYTES: usize = 32;
const POST_BYTES: usize = 64;
const TONE_BYTES: usize = 48 + 16 * 4;
const MAX_TARGETS: usize = 8;
const MAX_LANES: usize = 16;
const MAX_POOLED_OUTPUTS: usize = 16;
const FIRST_PRUNE: usize = 32;

type SamplerKey = (TextureWrap, TextureWrap, TextureFilter);
type DrawGroupKey = ([usize; 5], [SamplerKey; 5]);
type DrawGroupEntry = ([Option<Weak<Texture>>; 5], wgpu::BindGroup);
type BloomGroupKey = (u32, u32, u32, u32, u32, bool);
type AccumBloomGroupKey = ((u32, u32), (u32, u32));
type ToneGroupKey = (u32, u32, u32, Option<(u32, u32)>, bool, bool);
type AccumToneGroupKey = ((u32, u32), Option<(u32, u32)>);
type PostGroupKey = (u32, u32, [u8; 32]);
type PostGroupEntry = (Option<Weak<Lut3D>>, wgpu::BindGroup);

pub const OUTPUT_USAGES: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::COPY_DST);

#[derive(Clone, Debug)]
pub struct GpuImage {
    pub texture: wgpu::Texture,
    pub width: u32,
    pub height: u32,
}

impl GpuImage {
    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Image> {
        let (width, height) = (self.width, self.height);
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("supermotion-3d readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            extent(width, height),
        );
        let submission = queue.submit([encoder.finish()]);
        let (sender, receiver) = mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
            .map_err(|error| Error::new(format!("Scene3D: waiting for the GPU image: {error}")))?;
        receiver
            .recv()
            .map_err(|_| Error::new("Scene3D: the GPU image was never mapped"))?
            .map_err(|error| Error::new(format!("Scene3D: mapping the GPU image: {error}")))?;
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|error| Error::new(format!("Scene3D: reading the GPU image: {error}")))?;
        let row = width as usize * 4;
        let mut rgba = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            rgba.extend_from_slice(&data[y * stride as usize..y * stride as usize + row]);
        }
        Ok(Image { width, height, rgba })
    }
}

pub fn render_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    scene: &Scene,
    width: u32,
    height: u32,
) -> Result<GpuImage> {
    let renderer = GpuRenderer::new(device, queue)?;
    renderer.encode_and_submit(scene, width, height)
}

pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    frame_layout: wgpu::BindGroupLayout,
    shadow_frame_layout: wgpu::BindGroupLayout,
    draw_layout: wgpu::BindGroupLayout,
    tone_layout: wgpu::BindGroupLayout,
    tone_env_layout: wgpu::BindGroupLayout,
    bloom_layout: wgpu::BindGroupLayout,
    ssao_depth_layout: wgpu::BindGroupLayout,
    ssao_occ_layout: wgpu::BindGroupLayout,
    ssao_blur_layout: wgpu::BindGroupLayout,
    dof_single_layout: wgpu::BindGroupLayout,
    dof_msaa_layout: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,
    transmission_layout: wgpu::BindGroupLayout,
    refraction_layout: wgpu::PipelineLayout,
    mip_layout: wgpu::BindGroupLayout,
    mip_pipeline: wgpu::RenderPipeline,
    backdrop_pipeline: wgpu::RenderPipeline,
    accum_pipeline: wgpu::RenderPipeline,
    down_bright: Option<(wgpu::BindGroupLayout, wgpu::ComputePipeline)>,
    glow_format: wgpu::TextureFormat,
    bright_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    ssao_depth_pipeline: wgpu::RenderPipeline,
    ssao_occ_pipeline: wgpu::RenderPipeline,
    ssao_blur_pipeline: wgpu::RenderPipeline,
    dof_single_pipeline: wgpu::RenderPipeline,
    dof_msaa_pipeline: wgpu::RenderPipeline,
    post_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_instanced_pipeline: wgpu::RenderPipeline,
    shadow_clip_pipeline: wgpu::RenderPipeline,
    shadow_clip_instanced_pipeline: wgpu::RenderPipeline,
    shadow_stride: u64,
    scene_module: wgpu::ShaderModule,
    scene_layout: wgpu::PipelineLayout,
    shader_params_layout: wgpu::BindGroupLayout,
    custom_pipeline_layout: wgpu::PipelineLayout,
    shader_compile: Mutex<()>,
    tone_pipeline: wgpu::RenderPipeline,
    shadow_sampler: wgpu::Sampler,
    linear_sampler: wgpu::Sampler,
    env_sampler: wgpu::Sampler,
    transmission_sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    flat_normal: wgpu::TextureView,
    unshadowed: wgpu::TextureView,
    no_glow: wgpu::TextureView,
    no_lut: wgpu::TextureView,
    env_dummy: wgpu::TextureView,
    env_dummy_group: wgpu::BindGroup,
    cache: RwLock<Cache>,
    encoding: Mutex<()>,
    lanes: Mutex<VecDeque<Lane>>,
    outputs: Mutex<Vec<(wgpu::Texture, wgpu::TextureView)>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PipelineKind {
    OpaquePlainNoCoatBack,
    OpaquePlainNoCoatFront,
    OpaquePlainNoCoatDouble,
    OpaquePlainBack,
    OpaquePlainFront,
    OpaquePlainDouble,
    OpaqueBack,
    OpaqueFront,
    OpaqueDouble,
    OpaqueInstanced,
    AlphaTest,
    Refractive,
    Reflector,
    Transparent,
    TransparentBack,
    TransparentDouble,
    TransparentNoDepth,
    Additive,
    AdditiveInstanced,
    AdditiveNoDepth,
    ShadowCatcher,
    CustomOpaque,
    CustomTransparent,
    CustomAdditive,
}

impl PipelineKind {
    fn is_transparent(self) -> bool {
        matches!(
            self,
            Self::Refractive
                | Self::Transparent
                | Self::TransparentBack
                | Self::TransparentDouble
                | Self::TransparentNoDepth
                | Self::Additive
                | Self::AdditiveInstanced
                | Self::AdditiveNoDepth
                | Self::ShadowCatcher
                | Self::CustomTransparent
                | Self::CustomAdditive
        )
    }

    fn sort_key(self) -> u8 {
        self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CustomPipelineKey {
    wgsl_hash: [u8; 32],
    samples: u32,
    blending: Blending,
    cull_mode: u8,
    transparent: bool,
    instanced: bool,
    reflected: bool,
}

#[derive(Default)]
struct Cache {
    meshes: FxHashMap<(usize, Shape), (Weak<Mesh>, Arc<Geometry>)>,
    bounds: FxHashMap<usize, (Weak<Mesh>, Option<[Vec3; 2]>)>,
    textures: FxHashMap<usize, (Weak<Texture>, wgpu::TextureView)>,
    env_maps: FxHashMap<usize, (Weak<EnvMap>, GpuEnv)>,
    luts: FxHashMap<[u8; 32], (Weak<Lut3D>, wgpu::TextureView)>,
    samplers: FxHashMap<SamplerKey, wgpu::Sampler>,
    pipelines: FxHashMap<(u32, PipelineKind), wgpu::RenderPipeline>,
    reflected_pipelines: FxHashMap<(u32, PipelineKind), wgpu::RenderPipeline>,
    custom_pipelines: FxHashMap<CustomPipelineKey, (wgpu::RenderPipeline, u64)>,
    custom_order: BTreeMap<u64, CustomPipelineKey>,
    custom_clock: u64,
    custom_pipeline_compiles: usize,
    prune_meshes_at: usize,
    prune_bounds_at: usize,
    prune_textures_at: usize,
    prune_env_maps_at: usize,
    prune_luts_at: usize,
}

#[derive(Clone)]
struct GpuEnv {
    view: wgpu::TextureView,
    tone_group: wgpu::BindGroup,
}

#[derive(Default)]
struct Lane {
    shadow_maps: Option<ShadowMaps>,
    targets: FxHashMap<(u32, u32, u32), Targets>,
    accums: FxHashMap<(u32, u32), wgpu::TextureView>,
    glows: FxHashMap<(u32, u32), [wgpu::TextureView; 2]>,
    dof_radiances: FxHashMap<(u32, u32), wgpu::TextureView>,
    down_rads: FxHashMap<(u32, u32), wgpu::TextureView>,
    bright_storages: FxHashMap<(u32, u32), wgpu::TextureView>,
    frame_buffer: Option<wgpu::Buffer>,
    shadow_layer_buffer: Option<wgpu::Buffer>,
    shadow_frame_group: Option<wgpu::BindGroup>,
    frame_group_shadowed: Option<(Option<wgpu::TextureView>, wgpu::BindGroup)>,
    frame_group_unshadowed: Option<(Option<wgpu::TextureView>, wgpu::BindGroup)>,
    draw_buffer: Option<(wgpu::Buffer, u64)>,
    shader_buffer: Option<(wgpu::Buffer, u64)>,
    shader_group: Option<wgpu::BindGroup>,
    default_draw_group: Option<wgpu::BindGroup>,
    draw_groups: FxHashMap<DrawGroupKey, DrawGroupEntry>,
    frame_draw_groups: Vec<Option<wgpu::BindGroup>>,
    world_buffer: Option<(wgpu::Buffer, u64)>,
    instance_buffer: Option<(wgpu::Buffer, u64)>,
    bloom_buffers: Option<[wgpu::Buffer; 3]>,
    down_bright_buffer: Option<wgpu::Buffer>,
    dof_buffer: Option<wgpu::Buffer>,
    bloom_groups: FxHashMap<BloomGroupKey, [wgpu::BindGroup; 3]>,
    accum_bloom_groups: FxHashMap<AccumBloomGroupKey, [wgpu::BindGroup; 3]>,
    down_bright_groups: FxHashMap<(u32, u32, u32, bool), wgpu::BindGroup>,
    dof_groups: FxHashMap<(u32, u32, u32), wgpu::BindGroup>,
    transmission: Option<TransmissionCache>,
    reflect_slots: Vec<ReflectSlot>,
    blur_storage_groups: FxHashMap<(u32, u32), [wgpu::BindGroup; 2]>,
    ssao_depths: FxHashMap<(u32, u32), wgpu::TextureView>,
    ssao_occs: FxHashMap<(u32, u32), wgpu::TextureView>,
    ssao_buffer: Option<wgpu::Buffer>,
    ssao_depth_groups: FxHashMap<(u32, u32, u32), wgpu::BindGroup>,
    ssao_occ_groups: FxHashMap<(u32, u32, u32), wgpu::BindGroup>,
    ssao_blur_groups: FxHashMap<(u32, u32, u32), wgpu::BindGroup>,
    tone_buffer: Option<wgpu::Buffer>,
    tone_groups: FxHashMap<ToneGroupKey, wgpu::BindGroup>,
    accum_tone_groups: FxHashMap<AccumToneGroupKey, wgpu::BindGroup>,
    post_sources: FxHashMap<(u32, u32), wgpu::TextureView>,
    post_buffer: Option<wgpu::Buffer>,
    post_groups: FxHashMap<PostGroupKey, PostGroupEntry>,
}

#[derive(Clone)]
struct Targets {
    radiance: wgpu::TextureView,
    multisampled: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
}

#[derive(Clone)]
struct TransmissionCache {
    size: (u32, u32),
    levels: Vec<wgpu::TextureView>,
    group: wgpu::BindGroup,
    mip_groups: Vec<wgpu::BindGroup>,
}

#[derive(Clone)]
struct ShadowMaps {
    layers: u32,
    size: u32,
    texture: wgpu::Texture,
    array: wgpu::TextureView,
    views: Vec<wgpu::TextureView>,
}

struct ReflectSlot {
    frame_buffer: wgpu::Buffer,
    tone_buffer: wgpu::Buffer,
    frame_group_shadowed: Option<(wgpu::TextureView, Option<wgpu::TextureView>, wgpu::BindGroup)>,
    frame_group_unshadowed: Option<(Option<wgpu::TextureView>, wgpu::BindGroup)>,
    snapshot: Option<TransmissionCache>,
}

struct PreparedReflector {
    draw: PreparedDraw,
    frame_bytes: [u8; FRAME_BYTES],
    frame_write_len: usize,
    tone_bytes: [u8; TONE_BYTES],
    mip_levels: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Smooth,
    Expanded { flat: bool },
}

struct Geometry {
    vertices: wgpu::Buffer,
    indices: Option<wgpu::Buffer>,
    count: u32,
    local_bounds: Option<[Vec3; 2]>,
    has_vertex_alpha: bool,
    has_vertex_color: bool,
}

enum DrawMesh {
    Static(Arc<Geometry>),
    Instanced { geometry: Arc<Geometry>, instances: std::ops::Range<u32> },
    World,
}

struct DrawMaps {
    textures: [Option<(Arc<Texture>, wgpu::TextureView)>; 5],
    sampler_keys: [SamplerKey; 5],
    samplers: [wgpu::Sampler; 5],
}

impl DrawMaps {
    fn has_any(&self) -> bool {
        self.textures.iter().any(Option::is_some)
    }
}

struct PreparedDraw {
    mesh: DrawMesh,
    range: std::ops::Range<u32>,
    maps: DrawMaps,
    pipeline: PipelineKind,
    casts_shadow: bool,
    clipped: bool,
    draw_offset: u32,
    custom: Option<(usize, u32)>,
    camera_dist_sq: f32,
}

struct PreparedBloom {
    glow_size: (u32, u32),
    glow_scale: u32,
    bytes: [[u8; BLOOM_BYTES]; 3],
    down_bright_bytes: Option<[u8; DOWN_BRIGHT_BYTES]>,
}

struct PreparedFrame {
    draws: Vec<PreparedDraw>,
    world_floats: Vec<f32>,
    instance_floats: Vec<f32>,
    draw_bytes: Vec<u8>,
    shader_bytes: Vec<u8>,
    frame_bytes: [u8; FRAME_BYTES],
    frame_write_len: usize,
    shadow: Option<ShadowSet>,
    env: Option<GpuEnv>,
    ssao_bytes: Option<[u8; SSAO_BYTES]>,
    dof: Option<[u8; DOF_BYTES]>,
    bloom: Option<PreparedBloom>,
    refraction_levels: Option<u32>,
    reflectors: Vec<PreparedReflector>,
    tone_bytes: [u8; TONE_BYTES],
    post: Option<[u8; POST_BYTES]>,
    post_lut: Option<([u8; 32], Weak<Lut3D>, wgpu::TextureView)>,
    pipelines: FxHashMap<PipelineKind, wgpu::RenderPipeline>,
    reflect_pipelines: FxHashMap<PipelineKind, wgpu::RenderPipeline>,
    custom_pipelines: Vec<wgpu::RenderPipeline>,
    custom_reflect_pipelines: Vec<Option<wgpu::RenderPipeline>>,
}

#[derive(Clone, Copy)]
struct BoundBox {
    min: Vec3,
    max: Vec3,
    matrix: Mat4,
    caster: bool,
}

struct ShadowSet {
    lights: Vec<ShadowLight>,
    layers: Vec<ShadowLayer>,
    size: u32,
    bytes: Vec<u8>,
}

struct ShadowLight {
    light: usize,
    first: usize,
    size: f32,
    softness: f32,
    strength: f32,
    radius: f32,
}

struct ShadowLayer {
    view_projection: Mat4,
    size: u32,
    texel: f32,
    depth_bias: DepthBias,
    bounds: [f32; 4],
}

struct WorldTriangle {
    corners: [[f32; VERTEX_FLOATS]; 3],
    key: f32,
    material: usize,
}

impl GpuRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Self> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = Self::build(device, queue);
        match pollster::block_on(scope.pop()) {
            Some(error) => Err(Error::new(format!("Scene3D: the GPU refused the 3D pipeline: {error}"))),
            None => Ok(renderer),
        }
    }

    fn build(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let entry = |binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let uniform = |dynamic: bool| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        };
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let filtered = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let filtering_sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d frame"),
            entries: &[
                entry(0, both, uniform(false)),
                entry(
                    1,
                    fragment,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(2, fragment, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
                entry(3, fragment, filtered),
                entry(4, fragment, filtering_sampler),
            ],
        });
        let shadow_frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d shadow frame"),
            entries: &[entry(0, wgpu::ShaderStages::VERTEX, uniform(true))],
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d draw"),
            entries: &[
                entry(0, both, uniform(true)),
                entry(1, fragment, filtered),
                entry(2, fragment, filtering_sampler),
                entry(3, fragment, filtered),
                entry(4, fragment, filtering_sampler),
                entry(5, fragment, filtered),
                entry(6, fragment, filtering_sampler),
                entry(7, fragment, filtered),
                entry(8, fragment, filtering_sampler),
                entry(9, fragment, filtered),
                entry(10, fragment, filtering_sampler),
            ],
        });
        let tone_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d tone"),
            entries: &[
                entry(0, fragment, uniform(false)),
                entry(1, fragment, filtered),
                entry(2, fragment, filtered),
                entry(3, fragment, filtering_sampler),
            ],
        });
        let tone_env_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d tone environment"),
            entries: &[entry(0, fragment, filtered), entry(1, fragment, filtering_sampler)],
        });
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d bloom"),
            entries: &[
                entry(0, fragment, uniform(false)),
                entry(1, fragment, filtered),
                entry(2, fragment, filtering_sampler),
            ],
        });
        let depth_1x = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let depth_ms = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: true,
        };
        let ssao_depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d ssao depth"),
            entries: &[entry(3, fragment, depth_ms)],
        });
        let ssao_occ_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d ssao occ"),
            entries: &[entry(0, fragment, uniform(false)), entry(1, fragment, depth_1x)],
        });
        let ssao_blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d ssao blur"),
            entries: &[entry(0, fragment, uniform(false)), entry(1, fragment, depth_1x), entry(2, fragment, filtered)],
        });
        let dof_layout_with = |binding: u32, multisampled: bool| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("supermotion-3d dof"),
                entries: &[
                    entry(0, fragment, uniform(false)),
                    entry(1, fragment, filtered),
                    entry(2, fragment, filtering_sampler),
                    entry(
                        binding,
                        fragment,
                        wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled,
                        },
                    ),
                ],
            })
        };
        let dof_single_layout = dof_layout_with(3, false);
        let dof_msaa_layout = dof_layout_with(4, true);
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d post"),
            entries: &[
                entry(0, fragment, uniform(false)),
                entry(1, fragment, filtered),
                entry(2, fragment, filtering_sampler),
                entry(
                    3,
                    fragment,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                ),
            ],
        });
        let transmission_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d transmission"),
            entries: &[entry(0, fragment, filtered), entry(1, fragment, filtering_sampler)],
        });
        let shader_params_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d custom shader"),
            entries: &[entry(0, fragment, uniform(true))],
        });
        let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("supermotion-3d transmission mip"),
            entries: &[entry(0, fragment, filtered)],
        });
        let glow_format = if device.features().contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE) {
            wgpu::TextureFormat::Rg11b10Ufloat
        } else {
            GLOW
        };
        let scene_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d scene"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("scene.wgsl"))),
        });
        let shadow_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d shadow"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shadow.wgsl"))),
        });
        let tone_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d tone"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("tone.wgsl"))),
        });
        let bloom_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d bloom"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("bloom.wgsl"))),
        });
        let ssao_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d ssao"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("ssao.wgsl"))),
        });
        let dof_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d dof"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("dof.wgsl"))),
        });
        let post_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d post"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("post.wgsl"))),
        });
        let mip_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d transmission mip"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("refraction.wgsl"))),
        });
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            let groups: Vec<Option<&wgpu::BindGroupLayout>> = groups.iter().copied().map(Some).collect();
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("supermotion-3d"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            })
        };
        let scene_layout = layout(&[&frame_layout, &draw_layout]);
        let custom_pipeline_layout = layout(&[&frame_layout, &draw_layout, &shader_params_layout]);
        let refraction_layout = layout(&[&frame_layout, &draw_layout, &transmission_layout]);
        let shadow_layout = layout(&[&shadow_frame_layout, &draw_layout]);
        let tone_pipeline_layout = layout(&[&tone_layout, &tone_env_layout]);
        let bloom_pipeline_layout = layout(&[&bloom_layout]);
        let ssao_depth_pipeline_layout = layout(&[&ssao_depth_layout]);
        let ssao_occ_pipeline_layout = layout(&[&ssao_occ_layout]);
        let ssao_blur_pipeline_layout = layout(&[&ssao_blur_layout]);
        let dof_single_pipeline_layout = layout(&[&dof_single_layout]);
        let dof_msaa_pipeline_layout = layout(&[&dof_msaa_layout]);
        let post_pipeline_layout = layout(&[&post_layout]);
        let mip_pipeline_layout = layout(&[&mip_layout]);
        let down_bright = (device.limits().max_storage_textures_per_shader_stage >= 2).then(|| {
            let compute = wgpu::ShaderStages::COMPUTE;
            let storage_rgba16 = wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: RADIANCE,
                view_dimension: wgpu::TextureViewDimension::D2,
            };
            let down_bright_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("supermotion-3d down bright"),
                entries: &[
                    entry(0, compute, uniform(false)),
                    entry(1, compute, filtered),
                    entry(2, compute, filtering_sampler),
                    entry(3, compute, storage_rgba16),
                    entry(4, compute, storage_rgba16),
                ],
            });
            let down_bright_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("supermotion-3d down bright"),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("down_bright.wgsl"))),
            });
            let down_bright_pipeline_layout = layout(&[&down_bright_layout]);
            let down_bright_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("supermotion-3d down bright"),
                layout: Some(&down_bright_pipeline_layout),
                module: &down_bright_module,
                entry_point: Some("cs_down_bright"),
                compilation_options: Default::default(),
                cache: None,
            });
            (down_bright_layout, down_bright_pipeline)
        });
        let bloom_pipeline = |entry_point: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("supermotion-3d bloom"),
                layout: Some(&bloom_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &bloom_module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &bloom_module,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: glow_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let bright_pipeline = bloom_pipeline("fs_bright");
        let blur_pipeline = bloom_pipeline("fs_blur");
        let ssao_depth_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d ssao depth"),
            layout: Some(&ssao_depth_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ssao_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &ssao_module,
                entry_point: Some("fs_depth_resolve"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let ssao_occ_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d ssao occ"),
            layout: Some(&ssao_occ_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ssao_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &ssao_module,
                entry_point: Some("fs_ssao"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let ssao_blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d ssao blur"),
            layout: Some(&ssao_blur_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ssao_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &ssao_module,
                entry_point: Some("fs_ssao_blur"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: RADIANCE,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::Src,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let fullscreen = |module: &wgpu::ShaderModule, entry_point: &str, pipeline_layout, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("supermotion-3d fullscreen"),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let dof_single_pipeline = fullscreen(&dof_module, "fs_single", &dof_single_pipeline_layout, RADIANCE);
        let dof_msaa_pipeline = fullscreen(&dof_module, "fs_msaa", &dof_msaa_pipeline_layout, RADIANCE);
        let mip_pipeline = fullscreen(&mip_module, "fs_mip", &mip_pipeline_layout, RADIANCE);
        let backdrop_pipeline = fullscreen(&tone_module, "fs_backdrop", &tone_pipeline_layout, RADIANCE);
        let accum_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d accum"),
            layout: Some(&tone_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &tone_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &tone_module,
                entry_point: Some("fs_accum"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: RADIANCE,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(shadow_vertex_layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(true, true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let shadow_instanced_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d shadow instanced"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs_shadow_instanced"),
                compilation_options: Default::default(),
                buffers: &[Some(shadow_vertex_layout()), Some(instance_vertex_layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(true, true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let shadow_clip_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d shadow clip"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs_shadow_clip"),
                compilation_options: Default::default(),
                buffers: &[Some(shadow_vertex_layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(true, true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shadow_module,
                entry_point: Some("fs_shadow_clip"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_clip_instanced_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d shadow clip instanced"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_module,
                entry_point: Some("vs_shadow_clip_instanced"),
                compilation_options: Default::default(),
                buffers: &[Some(shadow_vertex_layout()), Some(instance_vertex_layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(true, true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shadow_module,
                entry_point: Some("fs_shadow_clip"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let tone_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d tone"),
            layout: Some(&tone_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &tone_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &tone_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OUTPUT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let post_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d post"),
            layout: Some(&post_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &post_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &post_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OUTPUT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("supermotion-3d shadow"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("supermotion-3d linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let transmission_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("supermotion-3d transmission"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let env_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("supermotion-3d environment"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("supermotion-3d white"),
                size: extent(1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255; 4],
        );
        let flat_normal = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("supermotion-3d flat normal"),
                size: extent(1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[128, 128, 255, 255],
        );
        let no_glow = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("supermotion-3d no glow"),
                size: extent(1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GLOW,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[0; 8],
        );
        let no_lut = device
            .create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("supermotion-3d no lut"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D3,
                    format: wgpu::TextureFormat::Rgba32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &[0u8; 16],
            )
            .create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D3),
                ..Default::default()
            });
        let env_dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("supermotion-3d no environment"),
                size: extent(1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let env_dummy_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d tone environment"),
            layout: &tone_env_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&env_dummy) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&env_sampler) },
            ],
        });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            frame_layout,
            shadow_frame_layout,
            draw_layout,
            tone_layout,
            tone_env_layout,
            bloom_layout,
            ssao_depth_layout,
            ssao_occ_layout,
            ssao_blur_layout,
            dof_single_layout,
            dof_msaa_layout,
            post_layout,
            transmission_layout,
            refraction_layout,
            mip_layout,
            mip_pipeline,
            backdrop_pipeline,
            accum_pipeline,
            down_bright,
            glow_format,
            bright_pipeline,
            blur_pipeline,
            ssao_depth_pipeline,
            ssao_occ_pipeline,
            ssao_blur_pipeline,
            dof_single_pipeline,
            dof_msaa_pipeline,
            post_pipeline,
            shadow_pipeline,
            shadow_instanced_pipeline,
            shadow_clip_pipeline,
            shadow_clip_instanced_pipeline,
            scene_module,
            scene_layout,
            shader_params_layout,
            custom_pipeline_layout,
            shader_compile: Mutex::new(()),
            tone_pipeline,
            shadow_sampler,
            linear_sampler,
            env_sampler,
            transmission_sampler,
            white: white.create_view(&Default::default()),
            flat_normal: flat_normal.create_view(&Default::default()),
            unshadowed: shadow_array(device, "supermotion-3d unshadowed", 1, 1).1,
            no_glow: no_glow.create_view(&Default::default()),
            no_lut,
            env_dummy,
            env_dummy_group,
            cache: RwLock::new(Cache::default()),
            encoding: Mutex::new(()),
            lanes: Mutex::new(VecDeque::new()),
            outputs: Mutex::new(Vec::new()),
            shadow_stride: SHADOW_LAYER_BYTES
                .next_multiple_of(u64::from(device.limits().min_uniform_buffer_offset_alignment)),
        }
    }

    pub fn custom_pipeline_stats(&self) -> (usize, usize) {
        let cache = self.cache_read();
        (cache.custom_pipelines.len(), cache.custom_pipeline_compiles)
    }

    pub fn encode_and_submit(&self, scene: &Scene, width: u32, height: u32) -> Result<GpuImage> {
        let (samples, factor) = self.scene_sample_config(scene, width, height)?;
        let prepared = self.prepare(scene, (width, height), samples, factor)?;
        let output = self.output(width, height);
        // why: two encodes at once gave one scene a 1-LSB different pixel at startup (bench three3d at --concurrency 4).
        let _encoding = self.encoding.lock().unwrap_or_else(PoisonError::into_inner);
        let mut lane = self.lanes.lock().unwrap_or_else(PoisonError::into_inner).pop_front().unwrap_or_default();
        let (image, commands) = self.encode_prepared(&prepared, output, (width, height), samples, factor, &mut lane);
        self.queue.submit([commands]);
        let mut lanes = self.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        if lanes.len() < MAX_LANES {
            lanes.push_back(lane);
        }
        Ok(image)
    }

    pub fn encode_and_submit_scenes(&self, scenes: &[&Scene], width: u32, height: u32) -> Result<GpuImage> {
        let Some((&first, rest)) = scenes.split_first() else {
            return Err(Error::new("Scene3D: motionBlur needs at least 1 scene"));
        };
        if rest.is_empty() {
            return self.encode_and_submit(first, width, height);
        }
        let mut prepared_scenes = Vec::with_capacity(scenes.len());
        for &scene in scenes {
            let (samples, factor) = self.scene_sample_config(scene, width, height)?;
            let prepared = self.prepare(scene, (width, height), samples, factor)?;
            prepared_scenes.push((scene, samples, factor, prepared));
        }
        let weight = 1.0 / scenes.len() as f32;
        let center = scenes[scenes.len() / 2];
        let final_bloom = self.prepare_bloom(center, (width, height), 1);
        let final_tone_bytes = tone_uniform_with_opts(
            center,
            1,
            center.bloom.map(|bloom| bloom.intensity),
            (width, height),
            camera_basis(&center.camera),
            false,
            0.0,
        );
        let final_post =
            center.post.as_ref().filter(|post| post.is_active()).map(|post| post_uniform(post, (width, height)));
        let final_post_lut = prepared_scenes[scenes.len() / 2].3.post_lut.as_ref();
        let output = self.output(width, height);
        // why: two encodes at once gave one scene a 1-LSB different pixel at startup (bench three3d at --concurrency 4).
        let _encoding = self.encoding.lock().unwrap_or_else(PoisonError::into_inner);
        let mut lane = self.lanes.lock().unwrap_or_else(PoisonError::into_inner).pop_front().unwrap_or_default();
        let accum_view = lane.accum_view(&self.device, (width, height));
        for (index, (scene, samples, factor, prepared)) in prepared_scenes.iter().enumerate() {
            let mut encoder =
                self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("supermotion-3d") });
            let (post_radiance, target_key, dof_active) =
                self.encode_scene_radiance(&mut encoder, prepared, (width, height), *samples, *factor, &mut lane);
            let accum_tone_bytes = tone_uniform_with_opts(
                scene,
                *factor,
                None,
                (width, height),
                camera_basis(&scene.camera),
                true,
                weight,
            );
            let tone_buffer = lane.tone_buffer(&self.device).clone();
            self.queue.write_buffer(&tone_buffer, 0, &accum_tone_bytes);
            let tone_group =
                lane.tone_group(self, target_key, None, false, dof_active, &post_radiance, &self.no_glow.clone());
            let tone_env = prepared.env.as_ref().map_or(&self.env_dummy_group, |env| &env.tone_group);
            {
                let load = if index == 0 { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("supermotion-3d accum"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &accum_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.accum_pipeline);
                pass.set_bind_group(0, &tone_group, &[]);
                pass.set_bind_group(1, tone_env, &[]);
                pass.draw(0..3, 0..1);
            }
            // why: subsequent subframes overwrite shared lane uniform and vertex buffers, so each subframe submits before the next writes.
            self.queue.submit([encoder.finish()]);
        }
        let mut finish_encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("supermotion-3d") });
        let glow_size_and_view = final_bloom.as_ref().map(|bloom| {
            let [first, second] = lane.glows(&self.device, self.glow_format, bloom.glow_size);
            let buffers = lane.bloom_buffers(&self.device);
            for (buffer, bytes) in buffers.iter().zip(&bloom.bytes) {
                self.queue.write_buffer(buffer, 0, bytes);
            }
            let groups = lane.accum_bloom_groups(self, (width, height), bloom.glow_size, &accum_view, &first, &second);
            for (pipeline, group, target) in [
                (&self.bright_pipeline, &groups[0], &first),
                (&self.blur_pipeline, &groups[1], &second),
                (&self.blur_pipeline, &groups[2], &first),
            ] {
                let mut pass = fullscreen_pass(&mut finish_encoder, "supermotion-3d bloom", target);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
            (bloom.glow_size, first)
        });
        let post_source_view = final_post.is_some().then(|| lane.post_source(&self.device, (width, height)));
        let tone_buffer = lane.tone_buffer(&self.device).clone();
        self.queue.write_buffer(&tone_buffer, 0, &final_tone_bytes);
        {
            let (glow_key, glow_view) = match glow_size_and_view {
                Some((size, view)) => (Some(size), view),
                None => (None, self.no_glow.clone()),
            };
            let tone_group = lane.accum_tone_group(self, (width, height), glow_key, &accum_view, &glow_view);
            let tone_target = post_source_view.as_ref().unwrap_or(&output.1);
            let mut pass = fullscreen_pass(&mut finish_encoder, "supermotion-3d tone", tone_target);
            pass.set_pipeline(&self.tone_pipeline);
            pass.set_bind_group(0, &tone_group, &[]);
            pass.set_bind_group(1, &self.env_dummy_group, &[]);
            pass.draw(0..3, 0..1);
        }
        if let (Some(post_bytes), Some(post_source)) = (&final_post, post_source_view.as_ref()) {
            let post_buffer = lane.post_buffer(&self.device).clone();
            self.queue.write_buffer(&post_buffer, 0, post_bytes);
            let post_group = lane.post_group(self, (width, height), post_source, final_post_lut);
            let mut pass = fullscreen_pass(&mut finish_encoder, "supermotion-3d post", &output.1);
            pass.set_pipeline(&self.post_pipeline);
            pass.set_bind_group(0, &post_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([finish_encoder.finish()]);
        let mut lanes = self.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        if lanes.len() < MAX_LANES {
            lanes.push_back(lane);
        }
        Ok(GpuImage { texture: output.0, width, height })
    }

    fn scene_sample_config(&self, scene: &Scene, width: u32, height: u32) -> Result<(u32, u32)> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(Error::new(format!(
                "Scene3D: the image is {width}x{height}: each side must be from 1 to {MAX_SIDE}"
            )));
        }
        let (samples, factor) = match scene.antialias {
            1 => (1, 1),
            2 => (4, 1),
            4 => (4, 2),
            other => return Err(Error::new(format!("Scene3D: antialias must be 1, 2 or 4, not {other}"))),
        };
        let limit = self.device.limits().max_texture_dimension_2d;
        if width * factor > limit || height * factor > limit {
            return Err(Error::new(format!(
                "Scene3D: a {width}x{height} image at antialias {} is larger than the GPU's {limit} pixels a side",
                scene.antialias
            )));
        }
        Ok((samples, factor))
    }

    fn prepare_bloom(&self, scene: &Scene, (width, height): (u32, u32), factor: u32) -> Option<PreparedBloom> {
        scene.bloom.map(|bloom| {
            let half = width >= 512
                && height >= 512
                && width.is_multiple_of(2)
                && height.is_multiple_of(2)
                && bloom.radius * height as f32 >= 8.0;
            let glow_scale = if half { 2u32 } else { 1u32 };
            let glow_size = (width / glow_scale, height / glow_scale);
            let radius_px = bloom.radius * glow_size.1 as f32;
            let taps = bloom_taps(radius_px);
            let bytes = [
                bloom_bright_uniform(scene.exposure, bloom.threshold, factor, glow_scale),
                bloom_blur_uniform(scene.exposure, bloom.threshold, glow_size, true, factor, glow_scale, &taps),
                bloom_blur_uniform(scene.exposure, bloom.threshold, glow_size, false, factor, glow_scale, &taps),
            ];
            let down_bright_bytes = (self.down_bright.is_some() && factor == 2 && glow_scale == 2).then(|| {
                down_bright_uniform(scene.exposure, bloom.threshold, (width * factor, height * factor), glow_size)
            });
            PreparedBloom { glow_size, glow_scale, bytes, down_bright_bytes }
        })
    }

    pub fn recycle(&self, texture: wgpu::Texture) {
        if texture.format() != OUTPUT || texture.usage() != OUTPUT_USAGES {
            return;
        }
        let view = texture.create_view(&Default::default());
        let mut outputs = self.outputs.lock().unwrap_or_else(PoisonError::into_inner);
        if outputs.len() < MAX_POOLED_OUTPUTS {
            outputs.push((texture, view));
        }
    }

    fn output(&self, width: u32, height: u32) -> (wgpu::Texture, wgpu::TextureView) {
        let mut outputs = self.outputs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(index) =
            outputs.iter().position(|(texture, _)| (texture.width(), texture.height()) == (width, height))
        {
            return outputs.swap_remove(index);
        }
        drop(outputs);
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("supermotion-3d image"),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OUTPUT,
            usage: OUTPUT_USAGES,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        (texture, view)
    }

    fn cache_read(&self) -> std::sync::RwLockReadGuard<'_, Cache> {
        self.cache.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn cache_write(&self) -> std::sync::RwLockWriteGuard<'_, Cache> {
        self.cache.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn prepare(&self, scene: &Scene, (width, height): (u32, u32), samples: u32, factor: u32) -> Result<PreparedFrame> {
        let camera = scene.camera;
        let view = Mat4::look_at_rh(camera.position, camera.target, camera_up(&camera));
        let projection = camera.projection(width as f32 / height as f32);
        let view_projection = projection * view;
        if !view_projection.is_finite() {
            return Err(Error::new("Scene3D: the camera has a non-finite projection"));
        }
        if !(scene.exposure.is_finite() && scene.exposure > 0.0) {
            return Err(Error::new(format!("Scene3D: exposure must be above 0, not {}", scene.exposure)));
        }
        scene.check_sky()?;
        if let Some(ssao) = scene.ssao {
            ssao.check()?;
        }
        if let Some(dof) = scene.dof {
            dof.check()?;
        }
        if let Some(post) = &scene.post {
            post.check()?;
        }
        if let Some(fog) = scene.fog {
            fog.check()?;
        }
        if let Some(blur) = scene.motion_blur {
            blur.check()?;
        }
        check_lights(&scene.lights)?;
        scene.objects.iter().try_for_each(check_material)?;
        let alignment =
            DRAW_BYTES.next_multiple_of(u64::from(self.device.limits().min_uniform_buffer_offset_alignment));
        let shader_alignment =
            SHADER_PARAMS_BYTES.next_multiple_of(u64::from(self.device.limits().min_uniform_buffer_offset_alignment));
        let mut opaque_world: Vec<WorldTriangle> = Vec::new();
        let mut transparent_world: Vec<WorldTriangle> = Vec::new();
        let mut world_materials: Vec<Material> = Vec::new();
        let mut shadow_boxes: Vec<BoundBox> = Vec::new();
        let mut has_casters = false;
        let mut draws: Vec<PreparedDraw> = Vec::with_capacity(scene.objects.len());
        let mut draw_bytes: Vec<u8> = Vec::with_capacity(scene.objects.len() * alignment as usize);
        let mut shader_bytes: Vec<u8> = Vec::new();
        let mut instance_floats: Vec<f32> = Vec::new();
        let mut pipelines: FxHashMap<PipelineKind, wgpu::RenderPipeline> = FxHashMap::default();
        let mut custom_map: FxHashMap<CustomPipelineKey, usize> = FxHashMap::default();
        let mut custom_pipelines: Vec<wgpu::RenderPipeline> = Vec::new();
        let mut custom_shaders: Vec<(CustomPipelineKey, &ShaderMaterial)> = Vec::new();
        let has_normal_transparent = scene_has_normal_transparent(scene);
        let mut cache_hit_all = true;
        {
            let cache = self.cache_read();
            for object in &scene.objects {
                match object {
                    Object::Mesh { mesh, matrix, material } => {
                        check_mesh_object(matrix, material)?;
                        if mesh.indices.is_empty() {
                            continue;
                        }
                        if material.is_transparent() {
                            if material.shadow_catcher.is_some() && scene.shadows {
                                match cache.get_bounds(mesh) {
                                    Some(Some([min, max])) => {
                                        shadow_boxes.push(BoundBox { min, max, matrix: *matrix, caster: false });
                                    }
                                    Some(None) => {}
                                    None => {
                                        cache_hit_all = false;
                                        break;
                                    }
                                }
                            }
                            continue;
                        }
                        let casts_shadow = !material.wireframe && material.cast_shadow;
                        let shape = if material.flat_shading || material.wireframe {
                            Shape::Expanded { flat: material.flat_shading }
                        } else {
                            Shape::Smooth
                        };
                        let Some(geometry) = cache.get_geometry(mesh, shape) else {
                            cache_hit_all = false;
                            break;
                        };
                        if casts_shadow
                            && scene.shadows
                            && let Some([min, max]) = geometry.local_bounds
                        {
                            shadow_boxes.push(BoundBox { min, max, matrix: *matrix, caster: true });
                            has_casters = true;
                        }
                        let count = geometry.count;
                        let mirrored = matrix.determinant() < 0.0;
                        let pipeline = pipeline_kind(
                            material,
                            mirrored,
                            geometry.has_vertex_alpha,
                            geometry.has_vertex_color,
                            false,
                        );
                        let camera_dist_sq = draw_dist_sq(geometry.local_bounds, matrix, camera.position);
                        let Some(maps) = cache.get_draw_maps(material) else {
                            cache_hit_all = false;
                            break;
                        };
                        let custom = if let Some(shader) = &material.shader {
                            let key = custom_pipeline_key(
                                shader,
                                samples,
                                material.blending,
                                material.double_sided,
                                mirrored,
                                false,
                                false,
                                false,
                            );
                            let Some(idx) = lookup_custom_cached(
                                &cache,
                                key,
                                shader,
                                &mut custom_map,
                                &mut custom_pipelines,
                                &mut custom_shaders,
                            ) else {
                                cache_hit_all = false;
                                break;
                            };
                            let offset = push_custom_params(
                                &mut shader_bytes,
                                shader,
                                false,
                                material.blending,
                                shader_alignment,
                            );
                            Some((idx, offset))
                        } else {
                            if let std::collections::hash_map::Entry::Vacant(slot) = pipelines.entry(pipeline) {
                                let Some(pipe) = cache.pipelines.get(&(samples, pipeline)).cloned() else {
                                    cache_hit_all = false;
                                    break;
                                };
                                slot.insert(pipe);
                            }
                            None
                        };
                        let draw_offset = draw_bytes.len() as u32;
                        push_draw(&mut draw_bytes, material, matrix, mirrored, alignment);
                        draws.push(PreparedDraw {
                            mesh: DrawMesh::Static(geometry),
                            range: 0..count,
                            maps,
                            pipeline,
                            casts_shadow,
                            clipped: material.clip_plane.is_some(),
                            draw_offset,
                            custom,
                            camera_dist_sq,
                        });
                    }
                    Object::InstancedMesh { mesh, matrix, material, instances } => {
                        check_mesh_object(matrix, material)?;
                        if mesh.indices.is_empty() || instances.is_empty() {
                            continue;
                        }
                        if instanced_uses_world_transparent(mesh, material, instances, has_normal_transparent) {
                            if material.shadow_catcher.is_some() && scene.shadows {
                                match cache.get_bounds(mesh) {
                                    Some(Some([min, max])) => {
                                        for inst in instances {
                                            let combined = *matrix * inst.matrix;
                                            check_transform(&combined)?;
                                            shadow_boxes.push(BoundBox { min, max, matrix: combined, caster: false });
                                        }
                                    }
                                    Some(None) => {}
                                    None => {
                                        cache_hit_all = false;
                                        break;
                                    }
                                }
                            }
                            continue;
                        }
                        let casts_shadow = !material.is_transparent() && !material.wireframe && material.cast_shadow;
                        let shape = if material.flat_shading || material.wireframe {
                            Shape::Expanded { flat: material.flat_shading }
                        } else {
                            Shape::Smooth
                        };
                        let Some(geometry) = cache.get_geometry(mesh, shape) else {
                            cache_hit_all = false;
                            break;
                        };
                        let Some(maps) = cache.get_draw_maps(material) else {
                            cache_hit_all = false;
                            break;
                        };
                        let pipeline = if material.shader.is_some() {
                            if material.blending == Blending::Additive {
                                PipelineKind::CustomAdditive
                            } else {
                                PipelineKind::CustomOpaque
                            }
                        } else if material.blending == Blending::Additive {
                            PipelineKind::AdditiveInstanced
                        } else {
                            PipelineKind::OpaqueInstanced
                        };
                        let custom_batch = if let Some(shader) = &material.shader {
                            let transparent = material.is_transparent();
                            let (mut has_normal, mut has_mirrored) = (false, false);
                            for inst in instances {
                                let combined = *matrix * inst.matrix;
                                check_transform(&combined)?;
                                if combined.determinant() < 0.0 {
                                    has_mirrored = true;
                                } else {
                                    has_normal = true;
                                }
                            }
                            let offset = push_custom_params(
                                &mut shader_bytes,
                                shader,
                                transparent,
                                material.blending,
                                shader_alignment,
                            );
                            let mut pair = [None, None];
                            let mut missed = false;
                            for (slot, (needed, mirrored)) in
                                [(has_normal, false), (has_mirrored, true)].into_iter().enumerate()
                            {
                                if !needed {
                                    continue;
                                }
                                let key = custom_pipeline_key(
                                    shader,
                                    samples,
                                    material.blending,
                                    material.double_sided,
                                    mirrored,
                                    transparent,
                                    true,
                                    false,
                                );
                                let Some(idx) = lookup_custom_cached(
                                    &cache,
                                    key,
                                    shader,
                                    &mut custom_map,
                                    &mut custom_pipelines,
                                    &mut custom_shaders,
                                ) else {
                                    missed = true;
                                    break;
                                };
                                pair[slot] = Some((idx, offset));
                            }
                            if missed {
                                cache_hit_all = false;
                                break;
                            }
                            Some(pair)
                        } else {
                            if let std::collections::hash_map::Entry::Vacant(slot) = pipelines.entry(pipeline) {
                                let Some(pipe) = cache.pipelines.get(&(samples, pipeline)).cloned() else {
                                    cache_hit_all = false;
                                    break;
                                };
                                slot.insert(pipe);
                            }
                            None
                        };
                        push_instanced_draws(
                            geometry,
                            matrix,
                            material,
                            instances,
                            maps,
                            pipeline,
                            custom_batch,
                            casts_shadow,
                            scene.shadows,
                            alignment,
                            &mut shadow_boxes,
                            &mut has_casters,
                            &mut instance_floats,
                            &mut draw_bytes,
                            &mut draws,
                        )?;
                    }
                    Object::Line { points, matrix, .. } => {
                        if !matrix.is_finite() || points.iter().any(|point| !point.is_finite()) {
                            return Err(Error::new("a line has a non-finite point or transform"));
                        }
                    }
                    Object::Points { positions, colors, sizes, size, color, texture, matrix, .. } => {
                        check_points(positions, colors, sizes, *size, *color, texture.as_deref(), matrix)?;
                    }
                    Object::Sprite { position, size, center, rotation, color, texture, matrix, .. } => {
                        check_sprite(*position, *size, *center, *rotation, *color, texture.as_deref(), matrix)?;
                    }
                    Object::Reflector { width, depth, matrix, color, reflectivity, fresnel, roughness } => {
                        check_reflector(*width, *depth, *color, *reflectivity, *fresnel, *roughness, matrix)?;
                    }
                }
            }
        }
        let mut env = None;
        if cache_hit_all && let Some(map) = &scene.env_map {
            match self.cache_read().get_env_map(map) {
                Some(gpu) => env = Some(gpu),
                None => cache_hit_all = false,
            }
        }
        if !cache_hit_all {
            draws.clear();
            draw_bytes.clear();
            shader_bytes.clear();
            custom_map.clear();
            custom_pipelines.clear();
            custom_shaders.clear();
            instance_floats.clear();
            shadow_boxes.clear();
            has_casters = false;
            let mut cache = self.cache_write();
            cache.maybe_prune();
            if let Some(map) = &scene.env_map {
                env = Some(cache.env_map(self, map));
            }
            for object in &scene.objects {
                match object {
                    Object::Mesh { mesh, matrix, material } => {
                        check_mesh_object(matrix, material)?;
                        if mesh.indices.is_empty() {
                            continue;
                        }
                        if material.is_transparent() {
                            if material.shadow_catcher.is_some()
                                && scene.shadows
                                && let Some([min, max]) = cache.mesh_bounds(mesh)
                            {
                                shadow_boxes.push(BoundBox { min, max, matrix: *matrix, caster: false });
                            }
                            continue;
                        }
                        let casts_shadow = !material.wireframe && material.cast_shadow;
                        let shape = if material.flat_shading || material.wireframe {
                            Shape::Expanded { flat: material.flat_shading }
                        } else {
                            Shape::Smooth
                        };
                        let geometry = cache.geometry(&self.device, mesh, shape);
                        if casts_shadow
                            && scene.shadows
                            && let Some([min, max]) = geometry.local_bounds
                        {
                            shadow_boxes.push(BoundBox { min, max, matrix: *matrix, caster: true });
                            has_casters = true;
                        }
                        let count = geometry.count;
                        let mirrored = matrix.determinant() < 0.0;
                        let pipeline = pipeline_kind(
                            material,
                            mirrored,
                            geometry.has_vertex_alpha,
                            geometry.has_vertex_color,
                            false,
                        );
                        let camera_dist_sq = draw_dist_sq(geometry.local_bounds, matrix, camera.position);
                        let maps = cache.draw_maps(&self.device, &self.queue, material);
                        let custom = if let Some(shader) = &material.shader {
                            let key = custom_pipeline_key(
                                shader,
                                samples,
                                material.blending,
                                material.double_sided,
                                mirrored,
                                false,
                                false,
                                false,
                            );
                            let idx = resolve_custom_pipeline(
                                self,
                                &mut cache,
                                key,
                                shader,
                                &mut custom_map,
                                &mut custom_pipelines,
                                &mut custom_shaders,
                            )?;
                            let offset = push_custom_params(
                                &mut shader_bytes,
                                shader,
                                false,
                                material.blending,
                                shader_alignment,
                            );
                            Some((idx, offset))
                        } else {
                            pipelines.entry(pipeline).or_insert_with(|| cache.pipeline(self, samples, pipeline));
                            None
                        };
                        let draw_offset = draw_bytes.len() as u32;
                        push_draw(&mut draw_bytes, material, matrix, mirrored, alignment);
                        draws.push(PreparedDraw {
                            mesh: DrawMesh::Static(geometry),
                            range: 0..count,
                            maps,
                            pipeline,
                            casts_shadow,
                            clipped: material.clip_plane.is_some(),
                            draw_offset,
                            custom,
                            camera_dist_sq,
                        });
                    }
                    Object::InstancedMesh { mesh, matrix, material, instances } => {
                        check_mesh_object(matrix, material)?;
                        if mesh.indices.is_empty() || instances.is_empty() {
                            continue;
                        }
                        if instanced_uses_world_transparent(mesh, material, instances, has_normal_transparent) {
                            if material.shadow_catcher.is_some()
                                && scene.shadows
                                && let Some([min, max]) = cache.mesh_bounds(mesh)
                            {
                                for inst in instances {
                                    let combined = *matrix * inst.matrix;
                                    check_transform(&combined)?;
                                    shadow_boxes.push(BoundBox { min, max, matrix: combined, caster: false });
                                }
                            }
                            continue;
                        }
                        let casts_shadow = !material.is_transparent() && !material.wireframe && material.cast_shadow;
                        let shape = if material.flat_shading || material.wireframe {
                            Shape::Expanded { flat: material.flat_shading }
                        } else {
                            Shape::Smooth
                        };
                        let geometry = cache.geometry(&self.device, mesh, shape);
                        let maps = cache.draw_maps(&self.device, &self.queue, material);
                        let pipeline = if material.shader.is_some() {
                            if material.blending == Blending::Additive {
                                PipelineKind::CustomAdditive
                            } else {
                                PipelineKind::CustomOpaque
                            }
                        } else if material.blending == Blending::Additive {
                            PipelineKind::AdditiveInstanced
                        } else {
                            PipelineKind::OpaqueInstanced
                        };
                        let custom_batch = if let Some(shader) = &material.shader {
                            let transparent = material.is_transparent();
                            let (mut has_normal, mut has_mirrored) = (false, false);
                            for inst in instances {
                                let combined = *matrix * inst.matrix;
                                check_transform(&combined)?;
                                if combined.determinant() < 0.0 {
                                    has_mirrored = true;
                                } else {
                                    has_normal = true;
                                }
                            }
                            let offset = push_custom_params(
                                &mut shader_bytes,
                                shader,
                                transparent,
                                material.blending,
                                shader_alignment,
                            );
                            let mut pair = [None, None];
                            for (slot, (needed, mirrored)) in
                                [(has_normal, false), (has_mirrored, true)].into_iter().enumerate()
                            {
                                if !needed {
                                    continue;
                                }
                                let key = custom_pipeline_key(
                                    shader,
                                    samples,
                                    material.blending,
                                    material.double_sided,
                                    mirrored,
                                    transparent,
                                    true,
                                    false,
                                );
                                let idx = resolve_custom_pipeline(
                                    self,
                                    &mut cache,
                                    key,
                                    shader,
                                    &mut custom_map,
                                    &mut custom_pipelines,
                                    &mut custom_shaders,
                                )?;
                                pair[slot] = Some((idx, offset));
                            }
                            Some(pair)
                        } else {
                            pipelines.entry(pipeline).or_insert_with(|| cache.pipeline(self, samples, pipeline));
                            None
                        };
                        push_instanced_draws(
                            geometry,
                            matrix,
                            material,
                            instances,
                            maps,
                            pipeline,
                            custom_batch,
                            casts_shadow,
                            scene.shadows,
                            alignment,
                            &mut shadow_boxes,
                            &mut has_casters,
                            &mut instance_floats,
                            &mut draw_bytes,
                            &mut draws,
                        )?;
                    }
                    Object::Line { points, matrix, .. } => {
                        if !matrix.is_finite() || points.iter().any(|point| !point.is_finite()) {
                            return Err(Error::new("a line has a non-finite point or transform"));
                        }
                    }
                    Object::Points { positions, colors, sizes, size, color, texture, matrix, .. } => {
                        check_points(positions, colors, sizes, *size, *color, texture.as_deref(), matrix)?;
                    }
                    Object::Sprite { position, size, center, rotation, color, texture, matrix, .. } => {
                        check_sprite(*position, *size, *center, *rotation, *color, texture.as_deref(), matrix)?;
                    }
                    Object::Reflector { width, depth, matrix, color, reflectivity, fresnel, roughness } => {
                        check_reflector(*width, *depth, *color, *reflectivity, *fresnel, *roughness, matrix)?;
                    }
                }
            }
        }
        draws.sort_by(|a, b| {
            a.pipeline.sort_key().cmp(&b.pipeline.sort_key()).then(a.camera_dist_sq.total_cmp(&b.camera_dist_sq))
        });
        for object in &scene.objects {
            match object {
                Object::Mesh { mesh, matrix, material } if !mesh.indices.is_empty() && material.is_transparent() => {
                    let index = intern_material(&mut world_materials, material);
                    world_triangles(mesh, matrix, material, Vec4::ONE, camera.position, index, &mut transparent_world);
                }
                Object::InstancedMesh { mesh, matrix, material, instances }
                    if !mesh.indices.is_empty()
                        && !instances.is_empty()
                        && instanced_uses_world_transparent(mesh, material, instances, has_normal_transparent) =>
                {
                    let index = intern_material(&mut world_materials, material);
                    for inst in instances {
                        let combined = *matrix * inst.matrix;
                        check_transform(&combined)?;
                        world_triangles(
                            mesh,
                            &combined,
                            material,
                            inst.color,
                            camera.position,
                            index,
                            &mut transparent_world,
                        );
                    }
                }
                Object::Line { points, width, color, matrix } => {
                    let material = Material {
                        color: Vec4::new(0.0, 0.0, 0.0, color.w),
                        roughness: 1.0,
                        emissive: color.truncate(),
                        double_sided: true,
                        ..Material::default()
                    };
                    let transparent = material.is_transparent();
                    let index = intern_material(&mut world_materials, &material);
                    let target = if transparent { &mut transparent_world } else { &mut opaque_world };
                    line_triangles(points, *width, matrix, camera.position, index, target);
                }
                Object::Points {
                    positions,
                    colors,
                    sizes,
                    size,
                    color,
                    size_attenuation,
                    blending,
                    texture,
                    matrix,
                } => {
                    if positions.is_empty() {
                        continue;
                    }
                    let material = points_material(*color, *blending, texture);
                    let index = intern_material(&mut world_materials, &material);
                    point_quads(
                        &camera,
                        height as f32,
                        positions,
                        colors,
                        sizes,
                        *size,
                        *size_attenuation,
                        matrix,
                        |corners, sort_key| push_world_tri(&mut transparent_world, index, corners, sort_key),
                    );
                }
                Object::Sprite {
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
                } => {
                    let material = sprite_material(*color, *blending, *depth_test, texture);
                    let index = intern_material(&mut world_materials, &material);
                    sprite_quad(
                        &camera,
                        height as f32,
                        *position,
                        *size,
                        *center,
                        *rotation,
                        *size_attenuation,
                        matrix,
                        |corners, sort_key| push_world_tri(&mut transparent_world, index, corners, sort_key),
                    );
                }
                _ => {}
            }
        }
        let mut world_floats: Vec<f32> =
            Vec::with_capacity((opaque_world.len() + transparent_world.len()) * 3 * VERTEX_FLOATS);
        let mut world_runs: Vec<(usize, std::ops::Range<u32>, bool)> = Vec::new();
        for triangle in &opaque_world {
            let start = (world_floats.len() / VERTEX_FLOATS) as u32;
            triangle.corners.iter().for_each(|corner| world_floats.extend_from_slice(corner));
            match world_runs.last_mut() {
                Some((material, range, false)) if *material == triangle.material && range.end == start => {
                    range.end = start + 3;
                }
                _ => world_runs.push((triangle.material, start..start + 3, false)),
            }
        }
        if !transparent_world.is_empty() {
            let mut order: Vec<(f32, u32)> =
                transparent_world.iter().enumerate().map(|(i, tri)| (tri.key, i as u32)).collect();
            let refractive =
                |index: u32| world_materials[transparent_world[index as usize].material].transmission > 0.0;
            order.sort_by(|a, b| refractive(b.1).cmp(&refractive(a.1)).then_with(|| b.0.total_cmp(&a.0)));
            for (_, idx) in order {
                let triangle = &transparent_world[idx as usize];
                let start = (world_floats.len() / VERTEX_FLOATS) as u32;
                triangle.corners.iter().for_each(|corner| world_floats.extend_from_slice(corner));
                match world_runs.last_mut() {
                    Some((material, range, true)) if *material == triangle.material && range.end == start => {
                        range.end = start + 3;
                    }
                    _ => world_runs.push((triangle.material, start..start + 3, true)),
                }
            }
        }
        if !world_runs.is_empty() {
            let mut world_hit_all = true;
            let base_draws = draws.len();
            let base_draw_bytes = draw_bytes.len();
            let base_shader_bytes = shader_bytes.len();
            let base_custom_len = custom_shaders.len();
            {
                let cache = self.cache_read();
                for &(material_idx, ref range, transparent) in &world_runs {
                    let mat = &world_materials[material_idx];
                    let pipeline = pipeline_kind(mat, false, false, true, transparent);
                    let Some(maps) = cache.get_draw_maps(mat) else {
                        world_hit_all = false;
                        break;
                    };
                    let custom = if let Some(shader) = &mat.shader {
                        let key = custom_pipeline_key(
                            shader,
                            samples,
                            mat.blending,
                            mat.double_sided,
                            false,
                            transparent,
                            false,
                            false,
                        );
                        let Some(idx) = lookup_custom_cached(
                            &cache,
                            key,
                            shader,
                            &mut custom_map,
                            &mut custom_pipelines,
                            &mut custom_shaders,
                        ) else {
                            world_hit_all = false;
                            break;
                        };
                        let offset =
                            push_custom_params(&mut shader_bytes, shader, transparent, mat.blending, shader_alignment);
                        Some((idx, offset))
                    } else {
                        if let std::collections::hash_map::Entry::Vacant(slot) = pipelines.entry(pipeline) {
                            let Some(pipe) = cache.pipelines.get(&(samples, pipeline)).cloned() else {
                                world_hit_all = false;
                                break;
                            };
                            slot.insert(pipe);
                        }
                        None
                    };
                    let draw_offset = draw_bytes.len() as u32;
                    push_draw(&mut draw_bytes, mat, &Mat4::IDENTITY, false, alignment);
                    draws.push(PreparedDraw {
                        mesh: DrawMesh::World,
                        range: range.clone(),
                        maps,
                        pipeline,
                        casts_shadow: false,
                        clipped: mat.clip_plane.is_some(),
                        draw_offset,
                        custom,
                        camera_dist_sq: f32::INFINITY,
                    });
                }
            }
            if !world_hit_all {
                draws.truncate(base_draws);
                draw_bytes.truncate(base_draw_bytes);
                shader_bytes.truncate(base_shader_bytes);
                custom_pipelines.truncate(base_custom_len);
                custom_shaders.truncate(base_custom_len);
                custom_map.retain(|_, &mut idx| idx < base_custom_len);
                let mut cache = self.cache_write();
                for (material_idx, range, transparent) in world_runs {
                    let mat = &world_materials[material_idx];
                    let pipeline = pipeline_kind(mat, false, false, true, transparent);
                    let maps = cache.draw_maps(&self.device, &self.queue, mat);
                    let custom = if let Some(shader) = &mat.shader {
                        let key = custom_pipeline_key(
                            shader,
                            samples,
                            mat.blending,
                            mat.double_sided,
                            false,
                            transparent,
                            false,
                            false,
                        );
                        let idx = resolve_custom_pipeline(
                            self,
                            &mut cache,
                            key,
                            shader,
                            &mut custom_map,
                            &mut custom_pipelines,
                            &mut custom_shaders,
                        )?;
                        let offset =
                            push_custom_params(&mut shader_bytes, shader, transparent, mat.blending, shader_alignment);
                        Some((idx, offset))
                    } else {
                        pipelines.entry(pipeline).or_insert_with(|| cache.pipeline(self, samples, pipeline));
                        None
                    };
                    let draw_offset = draw_bytes.len() as u32;
                    push_draw(&mut draw_bytes, mat, &Mat4::IDENTITY, false, alignment);
                    draws.push(PreparedDraw {
                        mesh: DrawMesh::World,
                        range,
                        maps,
                        pipeline,
                        casts_shadow: false,
                        clipped: mat.clip_plane.is_some(),
                        draw_offset,
                        custom,
                        camera_dist_sq: f32::INFINITY,
                    });
                }
            }
        }
        let mut reflector_specs = Vec::new();
        for object in &scene.objects {
            if let Object::Reflector { width, depth, matrix, color, reflectivity, fresnel, roughness } = *object
                && reflectivity > 0.0
            {
                reflector_specs.push((width, depth, matrix, color, reflectivity, fresnel, roughness));
            }
        }
        let mut reflector_quads: Vec<(usize, std::ops::Range<u32>, Material)> = Vec::new();
        for (idx, &(rw, rd, matrix, color, reflectivity, fresnel, roughness)) in reflector_specs.iter().enumerate() {
            let (origin, normal, _) = reflector_plane(&matrix);
            if normal.dot(camera.position - origin) <= 0.0 {
                continue;
            }
            let start = (world_floats.len() / VERTEX_FLOATS) as u32;
            for tri in reflector_quad(rw, rd, &matrix, normal) {
                for v in tri {
                    world_floats.extend_from_slice(&vertex(v.world, v.normal, v.uv, v.color, Vec3::ZERO));
                }
            }
            let mat = Material {
                color: color.extend(1.0),
                transmission: reflectivity,
                ior: fresnel,
                roughness,
                unlit: true,
                ..Material::default()
            };
            reflector_quads.push((idx, start..start + 6, mat));
        }
        let shadow =
            if scene.shadows && has_casters { shadow_set(scene, &shadow_boxes, self.shadow_stride)? } else { None };
        let (frame_bytes, frame_write_len) =
            frame_uniform_with(scene, view_projection, scene.camera.position, Vec4::ZERO, shadow.as_ref())?;
        let mut reflectors: Vec<PreparedReflector> = Vec::with_capacity(reflector_quads.len());
        let mut reflect_pipelines: FxHashMap<PipelineKind, wgpu::RenderPipeline> = FxHashMap::default();
        let mut custom_reflect_pipelines: Vec<Option<wgpu::RenderPipeline>> = vec![None; custom_pipelines.len()];
        if !reflector_quads.is_empty() {
            let (forward, right, up) = camera_basis(&scene.camera);
            let mut cache = self.cache_write();
            pipelines
                .entry(PipelineKind::Reflector)
                .or_insert_with(|| cache.pipeline(self, samples, PipelineKind::Reflector));
            for draw in &draws {
                if matches!(
                    draw.pipeline,
                    PipelineKind::Refractive | PipelineKind::ShadowCatcher | PipelineKind::Reflector
                ) {
                    continue;
                }
                if let Some((idx, _)) = draw.custom {
                    if custom_reflect_pipelines[idx].is_none() {
                        let (key, shader) = custom_shaders[idx];
                        let reflected_key = CustomPipelineKey { reflected: true, ..key };
                        let pipe = cache.custom_pipeline(self, reflected_key, shader)?;
                        custom_reflect_pipelines[idx] = Some(pipe);
                    }
                    continue;
                }
                reflect_pipelines
                    .entry(draw.pipeline)
                    .or_insert_with(|| cache.reflected_pipeline(self, samples, draw.pipeline));
            }
            let empty_maps = cache.draw_maps(&self.device, &self.queue, &Material::default());
            drop(cache);
            for (spec_idx, range, mat) in reflector_quads {
                let (_, _, matrix, _, _, _, roughness) = reflector_specs[spec_idx];
                let (origin, normal, clip_plane) = reflector_plane(&matrix);
                let reflect = reflection_matrix(normal, origin);
                let reflect_vp = view_projection * reflect;
                let reflect_eye = reflect.transform_point3(camera.position);
                let (r_frame_bytes, r_frame_write_len) =
                    frame_uniform_with(scene, reflect_vp, reflect_eye, clip_plane, shadow.as_ref())?;
                let r_basis = (
                    reflect.transform_vector3(forward),
                    reflect.transform_vector3(right),
                    reflect.transform_vector3(up),
                );
                let r_tone_bytes = tone_uniform_with_basis(scene, factor, None, (width, height), r_basis);
                let mip_levels = if roughness > 0.0 { Refraction::mip_count((width, height)) } else { 1 };
                let draw_offset = draw_bytes.len() as u32;
                push_draw(&mut draw_bytes, &mat, &Mat4::IDENTITY, false, alignment);
                let maps = DrawMaps {
                    textures: empty_maps.textures.clone(),
                    sampler_keys: empty_maps.sampler_keys,
                    samplers: empty_maps.samplers.clone(),
                };
                reflectors.push(PreparedReflector {
                    draw: PreparedDraw {
                        mesh: DrawMesh::World,
                        range,
                        maps,
                        pipeline: PipelineKind::Reflector,
                        casts_shadow: false,
                        clipped: false,
                        draw_offset,
                        custom: None,
                        camera_dist_sq: f32::INFINITY,
                    },
                    frame_bytes: r_frame_bytes,
                    frame_write_len: r_frame_write_len,
                    tone_bytes: r_tone_bytes,
                    mip_levels,
                });
            }
        }
        let dof = scene.dof.filter(Dof::is_active).map(|dof| dof_uniform(dof, &camera, (height * factor) as f32));
        let bloom = self.prepare_bloom(scene, (width, height), factor);
        let ssao_bytes = scene.ssao.filter(|ssao| ssao.intensity > 0.0).map(|ssao| {
            ssao_uniform(ssao, projection, camera.ortho_height.is_some(), (width * factor, height * factor))
        });
        let tone_factor = if bloom.as_ref().is_some_and(|b| b.down_bright_bytes.is_some()) { 1 } else { factor };
        let tone_bytes = tone_uniform(scene, tone_factor, scene.bloom.map(|bloom| bloom.intensity), (width, height));
        let active_post = scene.post.as_ref().filter(|post| post.is_active());
        let post = active_post.map(|post| post_uniform(post, (width, height)));
        let post_lut = if let Some(lut) = active_post.filter(|p| p.lut_intensity > 0.0).and_then(|p| p.lut.as_ref()) {
            let cached = self.cache_read().get_lut(lut);
            let view = cached.unwrap_or_else(|| self.cache_write().lut(&self.device, &self.queue, lut));
            Some((lut.hash, Arc::downgrade(lut), view))
        } else {
            None
        };
        let refraction_levels = draws
            .iter()
            .any(|draw| draw.pipeline == PipelineKind::Refractive)
            .then(|| Refraction::mip_count((width, height)));
        Ok(PreparedFrame {
            draws,
            world_floats,
            instance_floats,
            draw_bytes,
            shader_bytes,
            frame_bytes,
            frame_write_len,
            shadow,
            env,
            ssao_bytes,
            dof,
            bloom,
            refraction_levels,
            reflectors,
            tone_bytes,
            post,
            post_lut,
            pipelines,
            reflect_pipelines,
            custom_pipelines,
            custom_reflect_pipelines,
        })
    }

    fn encode_prepared(
        &self,
        prepared: &PreparedFrame,
        (output, output_view): (wgpu::Texture, wgpu::TextureView),
        (width, height): (u32, u32),
        samples: u32,
        factor: u32,
        lane: &mut Lane,
    ) -> (GpuImage, wgpu::CommandBuffer) {
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("supermotion-3d") });
        let (post_radiance, target_key, dof_active) =
            self.encode_scene_radiance(&mut encoder, prepared, (width, height), samples, factor, lane);
        let tone_buffer = lane.tone_buffer(&self.device).clone();
        self.queue.write_buffer(&tone_buffer, 0, &prepared.tone_bytes);
        let mut tone_radiance = post_radiance.clone();
        let mut downsampled = false;
        let glow_size_and_view = prepared.bloom.as_ref().map(|bloom| {
            let [first, second] = lane.glows(&self.device, self.glow_format, bloom.glow_size);
            if let (Some((down_layout, down_pipeline)), Some(down_bytes)) =
                (&self.down_bright, &bloom.down_bright_bytes)
            {
                let down_buf = lane.down_bright_buffer(&self.device).clone();
                self.queue.write_buffer(&down_buf, 0, down_bytes);
                let buffers = lane.bloom_buffers(&self.device);
                self.queue.write_buffer(&buffers[1], 0, &bloom.bytes[1]);
                self.queue.write_buffer(&buffers[2], 0, &bloom.bytes[2]);
                let down_rad = lane.down_rad(&self.device, (width, height));
                let bright_storage = lane.bright_storage(&self.device, bloom.glow_size);
                let down_group = lane.down_bright_group(
                    self,
                    down_layout,
                    target_key,
                    dof_active,
                    &post_radiance,
                    &down_rad,
                    &bright_storage,
                );
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("supermotion-3d down bright"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(down_pipeline);
                    pass.set_bind_group(0, &down_group, &[]);
                    pass.dispatch_workgroups(bloom.glow_size.0.div_ceil(16), bloom.glow_size.1.div_ceil(8), 1);
                }
                let blur_groups = lane.blur_storage_groups(self, bloom.glow_size, &bright_storage, &second);
                for (group, target) in [(&blur_groups[0], &second), (&blur_groups[1], &first)] {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("supermotion-3d bloom"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                // SAFETY: fullscreen triangle writes every pixel with blend disabled.
                                load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(&self.blur_pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(0..3, 0..1);
                }
                tone_radiance = down_rad;
                downsampled = true;
                (bloom.glow_size, first)
            } else {
                let buffers = lane.bloom_buffers(&self.device);
                for (buffer, bytes) in buffers.iter().zip(&bloom.bytes) {
                    self.queue.write_buffer(buffer, 0, bytes);
                }
                let groups =
                    lane.bloom_groups(self, target_key, bloom.glow_size, dof_active, &post_radiance, &first, &second);
                let passes = [
                    (&self.bright_pipeline, &groups[0], &first),
                    (&self.blur_pipeline, &groups[1], &second),
                    (&self.blur_pipeline, &groups[2], &first),
                ];
                for (pipeline, group, target) in passes {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("supermotion-3d bloom"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                // SAFETY: fullscreen triangle writes every pixel with blend disabled.
                                load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(0..3, 0..1);
                }
                (bloom.glow_size, first)
            }
        });
        let post_source_view = prepared.post.is_some().then(|| lane.post_source(&self.device, (width, height)));
        {
            let (glow_key, glow_view) = match glow_size_and_view {
                Some((size, view)) => (Some(size), view),
                None => (None, self.no_glow.clone()),
            };
            let tone_group =
                lane.tone_group(self, target_key, glow_key, downsampled, dof_active, &tone_radiance, &glow_view);
            let tone_env = prepared.env.as_ref().map_or(&self.env_dummy_group, |env| &env.tone_group);
            let tone_target = post_source_view.as_ref().unwrap_or(&output_view);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("supermotion-3d tone"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: tone_target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // SAFETY: fullscreen triangle writes every pixel with blend disabled.
                        load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.tone_pipeline);
            pass.set_bind_group(0, &tone_group, &[]);
            pass.set_bind_group(1, tone_env, &[]);
            pass.draw(0..3, 0..1);
        }
        if let (Some(post_bytes), Some(post_source)) = (&prepared.post, post_source_view.as_ref()) {
            let post_buffer = lane.post_buffer(&self.device).clone();
            self.queue.write_buffer(&post_buffer, 0, post_bytes);
            let post_group = lane.post_group(self, (width, height), post_source, prepared.post_lut.as_ref());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("supermotion-3d post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &output_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // SAFETY: fullscreen triangle writes every pixel with blend disabled.
                        load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.post_pipeline);
            pass.set_bind_group(0, &post_group, &[]);
            pass.draw(0..3, 0..1);
        }
        let _ = bloom_scale_used(prepared.bloom.as_ref());
        (GpuImage { texture: output, width, height }, encoder.finish())
    }

    fn encode_scene_radiance(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        prepared: &PreparedFrame,
        (width, height): (u32, u32),
        samples: u32,
        factor: u32,
        lane: &mut Lane,
    ) -> (wgpu::TextureView, (u32, u32, u32), bool) {
        let frame_buffer = lane.frame_buffer(&self.device).clone();
        self.queue.write_buffer(&frame_buffer, 0, &prepared.frame_bytes[..prepared.frame_write_len]);
        if !prepared.draw_bytes.is_empty() {
            let draw_buffer = lane.draw_buffer(&self.device, prepared.draw_bytes.len() as u64).clone();
            self.queue.write_buffer(&draw_buffer, 0, &prepared.draw_bytes);
        }
        let shader_group = (!prepared.shader_bytes.is_empty()).then(|| {
            let (buffer, group) =
                lane.shader_buffer(&self.device, &self.shader_params_layout, prepared.shader_bytes.len() as u64);
            self.queue.write_buffer(buffer, 0, &prepared.shader_bytes);
            group.clone()
        });
        let world_buffer = (!prepared.world_floats.is_empty()).then(|| {
            let bytes = bytemuck::cast_slice(&prepared.world_floats);
            let buffer = lane.world_buffer(&self.device, bytes.len() as u64).clone();
            self.queue.write_buffer(&buffer, 0, bytes);
            buffer
        });
        let instance_buffer = (!prepared.instance_floats.is_empty()).then(|| {
            let bytes = bytemuck::cast_slice(&prepared.instance_floats);
            let buffer = lane.instance_buffer(&self.device, bytes.len() as u64).clone();
            self.queue.write_buffer(&buffer, 0, bytes);
            buffer
        });
        let default_group = (!prepared.draws.is_empty() || !prepared.reflectors.is_empty()).then(|| {
            let key = sampler_key(None);
            let cached = self.cache_read().samplers.get(&key).cloned();
            let sampler = cached.unwrap_or_else(|| self.cache_write().sampler_by_key(&self.device, key));
            lane.default_group(self, key, &sampler)
        });
        let mut draw_groups = std::mem::take(&mut lane.frame_draw_groups);
        draw_groups.clear();
        draw_groups.reserve(prepared.draws.len());
        for draw in &prepared.draws {
            if draw.maps.has_any() {
                draw_groups.push(Some(lane.draw_group(self, &draw.maps)));
            } else {
                draw_groups.push(None);
            }
        }

        let maps = prepared
            .shadow
            .as_ref()
            .filter(|set| !set.layers.is_empty())
            .map(|set| lane.shadow_maps(&self.device, set.layers.len() as u32, set.size))
            .cloned();
        let shadow_view = maps.as_ref().map_or(&self.unshadowed, |maps| &maps.array);
        let shadow_group = lane.shadow_frame_group(self);
        let shadow_layer_buffer = lane.shadow_layer_buffer(&self.device, self.shadow_stride).clone();
        let env_view = prepared.env.as_ref().map(|env| &env.view);
        let frame_group = lane.frame_group(self, maps.is_some(), shadow_view, env_view);

        if let (Some(maps), Some(set), Some(default_group)) = (maps.as_ref(), &prepared.shadow, &default_group) {
            self.queue.write_buffer(&shadow_layer_buffer, 0, &set.bytes);
            for (index, layer) in set.layers.iter().enumerate() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("supermotion-3d shadow"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &maps.views[index],
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &shadow_group, &[index as u32 * self.shadow_stride as u32]);
                pass.set_viewport(0.0, 0.0, layer.size as f32, layer.size as f32, 0.0, 1.0);
                let mut bound_mesh: Option<usize> = None;
                let mut shadow_active: Option<(bool, bool)> = None;
                for draw in &prepared.draws {
                    if !draw.casts_shadow {
                        continue;
                    }
                    let key = (matches!(draw.mesh, DrawMesh::Instanced { .. }), draw.clipped);
                    if shadow_active != Some(key) {
                        pass.set_pipeline(match key {
                            (false, false) => &self.shadow_pipeline,
                            (false, true) => &self.shadow_clip_pipeline,
                            (true, false) => &self.shadow_instanced_pipeline,
                            (true, true) => &self.shadow_clip_instanced_pipeline,
                        });
                        shadow_active = Some(key);
                    }
                    record(
                        &mut pass,
                        draw,
                        default_group,
                        world_buffer.as_ref(),
                        instance_buffer.as_ref(),
                        draw.draw_offset,
                        &mut bound_mesh,
                    );
                }
            }
        }
        let target_key = (width * factor, height * factor, samples);
        let Targets { radiance: radiance_view, multisampled, depth, .. } = lane.targets(&self.device, target_key);
        let mut reflect_groups: Vec<wgpu::BindGroup> = Vec::with_capacity(prepared.reflectors.len());
        for (index, reflector) in prepared.reflectors.iter().enumerate() {
            while lane.reflect_slots.len() <= index {
                lane.reflect_slots.push(ReflectSlot {
                    frame_buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("supermotion-3d reflect frame"),
                        size: FRAME_BYTES as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    tone_buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("supermotion-3d reflect tone"),
                        size: TONE_BYTES as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    }),
                    frame_group_shadowed: None,
                    frame_group_unshadowed: None,
                    snapshot: None,
                });
            }
            let slot = &mut lane.reflect_slots[index];
            self.queue.write_buffer(&slot.frame_buffer, 0, &reflector.frame_bytes[..reflector.frame_write_len]);
            self.queue.write_buffer(&slot.tone_buffer, 0, &reflector.tone_bytes);
            let r_frame_group = {
                let cached = if maps.is_some() {
                    slot.frame_group_shadowed.as_ref().and_then(|(held_shadow, held_env, group)| {
                        (held_shadow == shadow_view && held_env.as_ref() == env_view).then(|| group.clone())
                    })
                } else {
                    slot.frame_group_unshadowed
                        .as_ref()
                        .and_then(|(held_env, group)| (held_env.as_ref() == env_view).then(|| group.clone()))
                };
                if let Some(group) = cached {
                    group
                } else {
                    let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("supermotion-3d reflect frame"),
                        layout: &self.frame_layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: slot.frame_buffer.as_entire_binding() },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(shadow_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(env_view.unwrap_or(&self.env_dummy)),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::Sampler(&self.env_sampler),
                            },
                        ],
                    });
                    if maps.is_some() {
                        slot.frame_group_shadowed = Some((shadow_view.clone(), env_view.cloned(), group.clone()));
                    } else {
                        slot.frame_group_unshadowed = Some((env_view.cloned(), group.clone()));
                    }
                    group
                }
            };
            {
                let (view, resolve_target) = match &multisampled {
                    Some(view) => (view, Some(&radiance_view)),
                    None => (&radiance_view, None),
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("supermotion-3d reflection"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: if multisampled.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &r_frame_group, &[]);
                if let Some(default_group) = &default_group {
                    for transparent in [false, true] {
                        let mut active: Option<PipelineKind> = None;
                        let mut active_custom: Option<usize> = None;
                        let mut bound_mesh: Option<usize> = None;
                        for (draw, group) in prepared.draws.iter().zip(&draw_groups) {
                            if draw.pipeline.is_transparent() != transparent
                                || matches!(
                                    draw.pipeline,
                                    PipelineKind::Refractive | PipelineKind::ShadowCatcher | PipelineKind::Reflector
                                )
                            {
                                continue;
                            }
                            if let Some((idx, shader_offset)) = draw.custom {
                                if active_custom != Some(idx) {
                                    let pipe = prepared.custom_reflect_pipelines[idx]
                                        .as_ref()
                                        .expect("reflected custom pipeline");
                                    pass.set_pipeline(pipe);
                                    active_custom = Some(idx);
                                    active = None;
                                }
                                if let Some(sg) = shader_group.as_ref() {
                                    pass.set_bind_group(2, sg, &[shader_offset]);
                                }
                            } else if active != Some(draw.pipeline) {
                                pass.set_pipeline(&prepared.reflect_pipelines[&draw.pipeline]);
                                active = Some(draw.pipeline);
                                active_custom = None;
                            }
                            let bind_group = group.as_ref().unwrap_or(default_group);
                            record(
                                &mut pass,
                                draw,
                                bind_group,
                                world_buffer.as_ref(),
                                instance_buffer.as_ref(),
                                draw.draw_offset,
                                &mut bound_mesh,
                            );
                        }
                    }
                }
            }
            let cached_ok = slot
                .snapshot
                .as_ref()
                .is_some_and(|c| c.size == (width, height) && c.levels.len() == reflector.mip_levels as usize);
            if !cached_ok {
                slot.snapshot = Some(build_snapshot_cache(self, (width, height), reflector.mip_levels));
            }
            let snapshot = slot.snapshot.as_ref().expect("snapshot created");
            {
                let r_tone_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("supermotion-3d reflect tone"),
                    layout: &self.tone_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: slot.tone_buffer.as_entire_binding() },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&radiance_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&self.no_glow),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                        },
                    ],
                });
                let mut pass = fullscreen_pass(encoder, "supermotion-3d reflection backdrop", &snapshot.levels[0]);
                pass.set_pipeline(&self.backdrop_pipeline);
                pass.set_bind_group(0, &r_tone_group, &[]);
                pass.set_bind_group(1, prepared.env.as_ref().map_or(&self.env_dummy_group, |env| &env.tone_group), &[]);
                pass.draw(0..3, 0..1);
            }
            for (target, group) in snapshot.levels.iter().skip(1).zip(&snapshot.mip_groups) {
                let mut pass = fullscreen_pass(encoder, "supermotion-3d reflection mip", target);
                pass.set_pipeline(&self.mip_pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
            reflect_groups.push(snapshot.group.clone());
        }
        let dof_active = prepared.dof.is_some();
        let refracts = prepared.refraction_levels.is_some();
        {
            let (view, resolve_target, store) = match &multisampled {
                Some(view) if refracts => (view, Some(&radiance_view), wgpu::StoreOp::Store),
                Some(view) => (view, Some(&radiance_view), wgpu::StoreOp::Discard),
                None => (&radiance_view, None, wgpu::StoreOp::Store),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("supermotion-3d scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: if refracts || dof_active || prepared.ssao_bytes.is_some() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &frame_group, &[]);
            if let Some(default_group) = &default_group {
                for transparent in [false, true] {
                    if transparent && !reflect_groups.is_empty() {
                        pass.set_pipeline(&prepared.pipelines[&PipelineKind::Reflector]);
                        let mut bound_mesh: Option<usize> = None;
                        for (reflector, snap_group) in prepared.reflectors.iter().zip(&reflect_groups) {
                            pass.set_bind_group(2, snap_group, &[]);
                            record(
                                &mut pass,
                                &reflector.draw,
                                default_group,
                                world_buffer.as_ref(),
                                instance_buffer.as_ref(),
                                reflector.draw.draw_offset,
                                &mut bound_mesh,
                            );
                        }
                        let _ = &bound_mesh;
                    }
                    if transparent && refracts {
                        break;
                    }
                    let mut active: Option<PipelineKind> = None;
                    let mut active_custom: Option<usize> = None;
                    let mut bound_mesh: Option<usize> = None;
                    for (draw, group) in prepared.draws.iter().zip(&draw_groups) {
                        if draw.pipeline.is_transparent() != transparent {
                            continue;
                        }
                        if let Some((idx, shader_offset)) = draw.custom {
                            if active_custom != Some(idx) {
                                pass.set_pipeline(&prepared.custom_pipelines[idx]);
                                active_custom = Some(idx);
                                active = None;
                            }
                            if let Some(sg) = shader_group.as_ref() {
                                pass.set_bind_group(2, sg, &[shader_offset]);
                            }
                        } else if active != Some(draw.pipeline) {
                            pass.set_pipeline(&prepared.pipelines[&draw.pipeline]);
                            active = Some(draw.pipeline);
                            active_custom = None;
                        }
                        let bind_group = group.as_ref().unwrap_or(default_group);
                        record(
                            &mut pass,
                            draw,
                            bind_group,
                            world_buffer.as_ref(),
                            instance_buffer.as_ref(),
                            draw.draw_offset,
                            &mut bound_mesh,
                        );
                    }
                }
            }
        }
        if let Some(levels) = prepared.refraction_levels {
            let transmission = lane.transmission(self, (width, height), levels);
            {
                let group =
                    lane.tone_group(self, target_key, None, false, false, &radiance_view, &self.no_glow.clone());
                let mut pass =
                    fullscreen_pass(encoder, "supermotion-3d transmission backdrop", &transmission.levels[0]);
                pass.set_pipeline(&self.backdrop_pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.set_bind_group(1, prepared.env.as_ref().map_or(&self.env_dummy_group, |env| &env.tone_group), &[]);
                pass.draw(0..3, 0..1);
            }
            for (target, group) in transmission.levels.iter().skip(1).zip(&transmission.mip_groups) {
                let mut pass = fullscreen_pass(encoder, "supermotion-3d transmission mip", target);
                pass.set_pipeline(&self.mip_pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
            let (view, resolve_target, store) = match &multisampled {
                Some(view) => (view, Some(&radiance_view), wgpu::StoreOp::Discard),
                None => (&radiance_view, None, wgpu::StoreOp::Store),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("supermotion-3d transmission"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &frame_group, &[]);
            if let Some(default_group) = &default_group {
                let mut active: Option<PipelineKind> = None;
                let mut active_custom: Option<usize> = None;
                let mut bound_mesh: Option<usize> = None;
                for (draw, group) in prepared.draws.iter().zip(&draw_groups) {
                    if !draw.pipeline.is_transparent() {
                        continue;
                    }
                    if let Some((idx, shader_offset)) = draw.custom {
                        if active_custom != Some(idx) {
                            pass.set_pipeline(&prepared.custom_pipelines[idx]);
                            active_custom = Some(idx);
                            active = None;
                        }
                        if let Some(sg) = shader_group.as_ref() {
                            pass.set_bind_group(2, sg, &[shader_offset]);
                        }
                    } else if active != Some(draw.pipeline) {
                        pass.set_pipeline(&prepared.pipelines[&draw.pipeline]);
                        active = Some(draw.pipeline);
                        active_custom = None;
                    }
                    if draw.pipeline == PipelineKind::Refractive {
                        pass.set_bind_group(2, &transmission.group, &[]);
                    }
                    let bind_group = group.as_ref().unwrap_or(default_group);
                    record(
                        &mut pass,
                        draw,
                        bind_group,
                        world_buffer.as_ref(),
                        instance_buffer.as_ref(),
                        draw.draw_offset,
                        &mut bound_mesh,
                    );
                }
            }
        }
        lane.frame_draw_groups = draw_groups;
        if let Some(ssao_bytes) = &prepared.ssao_bytes {
            let ssao_size = (width * factor, height * factor);
            let ssao_buffer = lane.ssao_buffer(&self.device).clone();
            self.queue.write_buffer(&ssao_buffer, 0, ssao_bytes);
            let depth_1x = if samples > 1 {
                let resolved = lane.ssao_depth(&self.device, ssao_size);
                let depth_group = lane.ssao_depth_group(self, target_key, &depth);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("supermotion-3d ssao depth"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &resolved,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.ssao_depth_pipeline);
                pass.set_bind_group(0, &depth_group, &[]);
                pass.draw(0..3, 0..1);
                resolved
            } else {
                depth.clone()
            };
            let ssao_occ = lane.ssao_occ(&self.device, ssao_size);
            let occ_group = lane.ssao_occ_group(self, target_key, &depth_1x);
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("supermotion-3d ssao occ"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &ssao_occ,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.ssao_occ_pipeline);
                pass.set_bind_group(0, &occ_group, &[]);
                pass.draw(0..3, 0..1);
            }
            let blur_group = lane.ssao_blur_group(self, target_key, &depth_1x, &ssao_occ);
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("supermotion-3d ssao blur"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &radiance_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.ssao_blur_pipeline);
                pass.set_bind_group(0, &blur_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        let post_radiance = if let Some(dof_bytes) = &prepared.dof {
            let dof_buf = lane.dof_buffer(&self.device).clone();
            self.queue.write_buffer(&dof_buf, 0, dof_bytes);
            let dof_view = lane.dof_radiance(&self.device, (width * factor, height * factor));
            let dof_group = lane.dof_group(self, target_key, &radiance_view, &depth);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("supermotion-3d dof"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dof_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // SAFETY: fullscreen triangle writes every pixel with blend disabled.
                        load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if samples > 1 { &self.dof_msaa_pipeline } else { &self.dof_single_pipeline });
            pass.set_bind_group(0, &dof_group, &[]);
            pass.draw(0..3, 0..1);
            dof_view
        } else {
            radiance_view.clone()
        };
        (post_radiance, target_key, dof_active)
    }

    fn scene_pipeline(&self, samples: u32, kind: PipelineKind, reflected: bool) -> wgpu::RenderPipeline {
        let additive_blend = Some(additive_blend_state());
        let (vs_entry, v_layout, instanced, fs_entry, cull_mode, depth_write, blend) = match kind {
            PipelineKind::OpaquePlainNoCoatBack => {
                ("vs_plain", plain_vertex_layout(), false, "fs_plain_no_coat", Some(wgpu::Face::Back), true, None)
            }
            PipelineKind::OpaquePlainNoCoatFront => {
                ("vs_plain", plain_vertex_layout(), false, "fs_plain_no_coat", Some(wgpu::Face::Front), true, None)
            }
            PipelineKind::OpaquePlainNoCoatDouble => {
                ("vs_plain", plain_vertex_layout(), false, "fs_plain_no_coat_double", None, true, None)
            }
            PipelineKind::OpaquePlainBack => {
                ("vs_plain", plain_vertex_layout(), false, "fs_plain", Some(wgpu::Face::Back), true, None)
            }
            PipelineKind::OpaquePlainFront => {
                ("vs_plain", plain_vertex_layout(), false, "fs_plain", Some(wgpu::Face::Front), true, None)
            }
            PipelineKind::OpaquePlainDouble => {
                ("vs_plain", plain_vertex_layout(), false, "fs_plain_double", None, true, None)
            }
            PipelineKind::OpaqueBack => {
                ("vs_main", vertex_layout(), false, "fs_opaque", Some(wgpu::Face::Back), true, None)
            }
            PipelineKind::OpaqueFront => {
                ("vs_main", vertex_layout(), false, "fs_opaque", Some(wgpu::Face::Front), true, None)
            }
            PipelineKind::OpaqueDouble => ("vs_main", vertex_layout(), false, "fs_opaque_double", None, true, None),
            PipelineKind::OpaqueInstanced => ("vs_instanced", vertex_layout(), true, "fs_main", None, true, None),
            PipelineKind::AlphaTest => (
                "vs_main",
                vertex_layout(),
                false,
                "fs_main",
                None,
                true,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::Refractive => (
                "vs_main",
                vertex_layout(),
                false,
                "fs_refractive",
                None,
                false,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::Reflector => (
                "vs_main",
                vertex_layout(),
                false,
                "fs_reflector",
                Some(wgpu::Face::Back),
                true,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::Transparent | PipelineKind::TransparentNoDepth => (
                "vs_main",
                vertex_layout(),
                false,
                "fs_main",
                None,
                false,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::TransparentBack => (
                "vs_main",
                vertex_layout(),
                false,
                "fs_transparent",
                Some(wgpu::Face::Back),
                false,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::TransparentDouble => (
                "vs_main",
                vertex_layout(),
                false,
                "fs_transparent_double",
                None,
                false,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::Additive | PipelineKind::AdditiveNoDepth => {
                ("vs_main", vertex_layout(), false, "fs_main", None, false, additive_blend)
            }
            PipelineKind::AdditiveInstanced => {
                ("vs_instanced", vertex_layout(), true, "fs_main", None, false, additive_blend)
            }
            PipelineKind::ShadowCatcher => (
                "vs_shadow_catcher",
                shadow_catcher_vertex_layout(),
                false,
                "fs_shadow_catcher",
                None,
                false,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            PipelineKind::CustomOpaque | PipelineKind::CustomTransparent | PipelineKind::CustomAdditive => {
                unreachable!("custom shader materials compile their own pipeline")
            }
        };
        let depth_test = !matches!(kind, PipelineKind::TransparentNoDepth | PipelineKind::AdditiveNoDepth);
        let buffers_single = [Some(v_layout.clone())];
        let buffers_instanced = [Some(v_layout), Some(instance_vertex_layout())];
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] =
            if instanced { &buffers_instanced } else { &buffers_single };
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d scene"),
            layout: Some(if matches!(kind, PipelineKind::Refractive | PipelineKind::Reflector) {
                &self.refraction_layout
            } else {
                &self.scene_layout
            }),
            vertex: wgpu::VertexState {
                module: &self.scene_module,
                entry_point: Some(vs_entry),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                front_face: if reflected { wgpu::FrontFace::Cw } else { wgpu::FrontFace::Ccw },
                cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(depth_state(depth_write, depth_test)),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &self.scene_module,
                entry_point: Some(fs_entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: RADIANCE,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    fn compile_custom_pipeline(&self, wgsl: &str, key: CustomPipelineKey) -> Result<wgpu::RenderPipeline> {
        // why: wgpu validation error scopes on one device must not interleave across threads.
        let _guard = self.shader_compile.lock().unwrap_or_else(PoisonError::into_inner);
        let module_scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("supermotion-3d custom material"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(wgsl)),
        });
        if let Some(error) = pollster::block_on(module_scope.pop()) {
            return Err(Error::new(format!("Material: custom shader failed to compile: {error}")));
        }
        let cull_mode = match key.cull_mode {
            0 => None,
            1 => Some(wgpu::Face::Back),
            _ => Some(wgpu::Face::Front),
        };
        let blend = match key.blending {
            Blending::Additive => Some(additive_blend_state()),
            Blending::Normal if key.transparent => Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            Blending::Normal => None,
        };
        let depth_write = !key.transparent && key.blending != Blending::Additive;
        let single_layout = [Some(vertex_layout())];
        let instanced_layout = [Some(vertex_layout()), Some(instance_vertex_layout())];
        let (vs_entry, buffers): (&str, &[Option<wgpu::VertexBufferLayout<'_>>]) =
            if key.instanced { ("nsh_vs_instanced", &instanced_layout) } else { ("nsh_vs_main", &single_layout) };
        let pipe_scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("supermotion-3d custom material"),
            layout: Some(&self.custom_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(vs_entry),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                front_face: if key.reflected { wgpu::FrontFace::Cw } else { wgpu::FrontFace::Ccw },
                cull_mode,
                ..Default::default()
            },
            depth_stencil: Some(depth_state(depth_write, true)),
            multisample: wgpu::MultisampleState { count: key.samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("nsh_fs_custom"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: RADIANCE,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        if let Some(error) = pollster::block_on(pipe_scope.pop()) {
            return Err(Error::new(format!("Material: custom shader pipeline rejected: {error}")));
        }
        Ok(pipeline)
    }
}

fn additive_blend_state() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn custom_pipeline_key(
    shader: &ShaderMaterial,
    samples: u32,
    blending: Blending,
    double_sided: bool,
    mirrored: bool,
    transparent: bool,
    instanced: bool,
    reflected: bool,
) -> CustomPipelineKey {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(shader.wgsl.len() as u64).to_le_bytes());
    hasher.update(shader.wgsl.as_bytes());
    hasher.update(&(shader.uniform_layout.len() as u64).to_le_bytes());
    for (name, kind) in &shader.uniform_layout {
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&[match kind {
            ShaderUniformKind::Float => 0,
            ShaderUniformKind::Vec2 => 1,
            ShaderUniformKind::Vec3 => 2,
            ShaderUniformKind::Vec4 => 3,
        }]);
    }
    let cull_mode = if double_sided {
        0
    } else if mirrored {
        2
    } else {
        1
    };
    CustomPipelineKey {
        wgsl_hash: *hasher.finalize().as_bytes(),
        samples,
        blending,
        cull_mode,
        transparent,
        instanced,
        reflected,
    }
}

fn push_custom_params(
    bytes: &mut Vec<u8>,
    shader: &ShaderMaterial,
    transparent: bool,
    blending: Blending,
    alignment: u64,
) -> u32 {
    let start = bytes.len();
    let stride = alignment as usize;
    bytes.resize(start + stride, 0);
    let mut out = SliceBytes::new(&mut bytes[start..start + stride]);
    let mode = if blending == Blending::Additive {
        2.0
    } else if transparent {
        1.0
    } else {
        0.0
    };
    out.f32s(&[shader.time, mode, 0.0, 0.0]);
    for slot in &shader.uniforms {
        out.vec4(*slot);
    }
    start as u32
}

fn lookup_custom_cached<'a>(
    cache: &Cache,
    key: CustomPipelineKey,
    shader: &'a ShaderMaterial,
    custom_map: &mut FxHashMap<CustomPipelineKey, usize>,
    custom_pipelines: &mut Vec<wgpu::RenderPipeline>,
    custom_shaders: &mut Vec<(CustomPipelineKey, &'a ShaderMaterial)>,
) -> Option<usize> {
    if let Some(&idx) = custom_map.get(&key) {
        return Some(idx);
    }
    let pipe = cache.get_custom_pipeline(&key)?;
    let idx = custom_pipelines.len();
    custom_pipelines.push(pipe);
    custom_shaders.push((key, shader));
    custom_map.insert(key, idx);
    Some(idx)
}

fn resolve_custom_pipeline<'a>(
    renderer: &GpuRenderer,
    cache: &mut Cache,
    key: CustomPipelineKey,
    shader: &'a ShaderMaterial,
    custom_map: &mut FxHashMap<CustomPipelineKey, usize>,
    custom_pipelines: &mut Vec<wgpu::RenderPipeline>,
    custom_shaders: &mut Vec<(CustomPipelineKey, &'a ShaderMaterial)>,
) -> Result<usize> {
    if let Some(&idx) = custom_map.get(&key) {
        return Ok(idx);
    }
    let pipe = cache.custom_pipeline(renderer, key, shader)?;
    let idx = custom_pipelines.len();
    custom_pipelines.push(pipe);
    custom_shaders.push((key, shader));
    custom_map.insert(key, idx);
    Ok(idx)
}

fn compose_custom_wgsl(shader: &ShaderMaterial) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(shader.wgsl.len() + 3072);
    out.push_str(
        r#"struct nsh_Frame {
    view_projection: mat4x4f,
    eye: vec4f,
    ambient: vec4f,
    sh: array<vec4f, 9>,
    info: vec4u,
    fog: vec4f,
    fog_params: vec4f,
    reflect_clip: vec4f,
}

struct nsh_Draw {
    model: mat4x4f,
    normal: mat4x4f,
    color: vec4f,
    emissive: vec4f,
    surface: vec4f,
    coat: vec4f,
    sheen: vec4f,
    iridescence: vec4f,
    uv_repeat_0: vec4f,
    uv_repeat_1: vec4f,
    uv_xform_albedo: vec4f,
    uv_xform_emissive: vec4f,
    uv_xform_normal: vec4f,
    uv_xform_roughness: vec4f,
    uv_xform_ao: vec4f,
    flags: vec4u,
    clip_plane: vec4f,
    transmission: vec4f,
    attenuation: vec4f,
    aniso: vec4f,
}

@group(0) @binding(0) var<uniform> nsh_frame: nsh_Frame;
@group(1) @binding(0) var<uniform> nsh_draw: nsh_Draw;
@group(1) @binding(1) var nsh_albedo_map: texture_2d<f32>;
@group(1) @binding(2) var nsh_albedo_sampler: sampler;
"#,
    );
    if shader.uniform_layout.is_empty() {
        out.push_str(
            r#"struct nsh_Params {
    clock: vec4f,
    u: array<vec4f, 16>,
}
"#,
        );
    } else {
        out.push_str("struct nsh_CustomUniforms {\n");
        for (slot, (name, kind)) in shader.uniform_layout.iter().enumerate() {
            match kind {
                ShaderUniformKind::Float => {
                    let _ = writeln!(
                        out,
                        "    {name}: f32,\n    nsh_pad_{slot}_0: f32,\n    nsh_pad_{slot}_1: f32,\n    nsh_pad_{slot}_2: f32,"
                    );
                }
                ShaderUniformKind::Vec2 => {
                    let _ = writeln!(out, "    {name}: vec2f,\n    nsh_pad_{slot}_0: f32,\n    nsh_pad_{slot}_1: f32,");
                }
                ShaderUniformKind::Vec3 => {
                    let _ = writeln!(out, "    {name}: vec3f,\n    nsh_pad_{slot}_0: f32,");
                }
                ShaderUniformKind::Vec4 => {
                    let _ = writeln!(out, "    {name}: vec4f,");
                }
            }
        }
        out.push_str(
            r#"}
struct nsh_Params {
    clock: vec4f,
    u: nsh_CustomUniforms,
}
"#,
        );
    }
    out.push_str(
        r#"@group(2) @binding(0) var<uniform> params: nsh_Params;

struct CustomInput {
    world: vec3f,
    normal: vec3f,
    uv: vec2f,
    color: vec4f,
    view_dir: vec3f,
    time: f32,
    eye: vec3f,
    front_facing: bool,
}

struct nsh_VertexIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) bary: vec3f,
}

struct nsh_InstanceIn {
    @location(5) m0: vec4f,
    @location(6) m1: vec4f,
    @location(7) m2: vec4f,
    @location(8) m3: vec4f,
    @location(9) n0: vec3f,
    @location(10) n1: vec3f,
    @location(11) n2: vec3f,
    @location(12) color: vec4f,
}

struct nsh_VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
    @location(1) @interpolate(perspective, centroid) normal: vec3f,
    @location(2) @interpolate(perspective, centroid) uv: vec2f,
    @location(3) @interpolate(perspective, centroid) color: vec4f,
    @location(4) bary: vec3f,
}

fn normalize_or(value: vec3f, fallback: vec3f) -> vec3f {
    let length_squared = dot(value, value);
    if length_squared > 1e-20 && length_squared < 3.0e38 {
        return value * inverseSqrt(length_squared);
    }
    return fallback;
}

fn nsh_transform_uv(safe_uv: vec2f, repeat: vec2f, xform: vec4f) -> vec2f {
    let scaled = safe_uv * repeat;
    if xform.x == 0.0 && xform.y == 0.0 && xform.z == 1.0 && xform.w == 0.0 {
        return scaled;
    }
    return vec2f(
        scaled.x * xform.z - scaled.y * xform.w + xform.x,
        scaled.x * xform.w + scaled.y * xform.z + xform.y,
    );
}

fn sample_map(uv: vec2f) -> vec4f {
    if (nsh_draw.flags.w & 1u) == 0u {
        return vec4f(1.0);
    }
    let safe_uv = select(vec2f(0.0), uv, uv == uv & abs(uv) < vec2f(3.0e38));
    let mapped = nsh_transform_uv(safe_uv, nsh_draw.uv_repeat_0.xy, nsh_draw.uv_xform_albedo);
    return textureSampleLevel(nsh_albedo_map, nsh_albedo_sampler, mapped, 0.0);
}

fn nsh_clipped_by_scene(world: vec3f) -> bool {
    if (nsh_draw.flags.w & 1024u) != 0u && dot(nsh_draw.clip_plane.xyz, world) + nsh_draw.clip_plane.w < 0.0 {
        return true;
    }
    return dot(nsh_frame.reflect_clip.xyz, nsh_frame.reflect_clip.xyz) > 0.0
        && dot(nsh_frame.reflect_clip.xyz, world) + nsh_frame.reflect_clip.w < 0.0;
}

fn nsh_fog_amount(world: vec3f) -> f32 {
    let d = distance(world, nsh_frame.eye.xyz);
    if nsh_frame.fog.w == 1.0 {
        return clamp((d - nsh_frame.fog_params.x) / max(nsh_frame.fog_params.y - nsh_frame.fog_params.x, 1e-6), 0.0, 1.0);
    }
    if nsh_frame.fog.w == 2.0 {
        let depth = nsh_frame.fog_params.z * d;
        return 1.0 - exp(-depth * depth);
    }
    let density = nsh_frame.fog_params.x;
    if density <= 0.0 || d <= 0.0 {
        return 0.0;
    }
    let base_y = nsh_frame.fog_params.y;
    let falloff = nsh_frame.fog_params.z;
    let min_h = clamp(falloff * (min(nsh_frame.eye.y, world.y) - base_y), -60.0, 60.0);
    let abs_k = falloff * abs(world.y - nsh_frame.eye.y);
    var factor = 1.0 - 0.5 * abs_k;
    if abs_k >= 1e-4 {
        factor = (1.0 - exp(-min(abs_k, 60.0))) / abs_k;
    }
    let optical = max(density * d * exp(-min_h) * factor, 0.0);
    return clamp(1.0 - exp(-optical), 0.0, 1.0);
}

fn nsh_edge_distance(weight: f32) -> f32 {
    let gradient = length(vec2f(dpdx(weight), dpdy(weight)));
    return weight / max(gradient, 1e-8);
}

@vertex
fn nsh_vs_main(vertex: nsh_VertexIn) -> nsh_VertexOut {
    var out: nsh_VertexOut;
    let world = nsh_draw.model * vec4f(vertex.position, 1.0);
    let normal_matrix = mat3x3f(nsh_draw.normal[0].xyz, nsh_draw.normal[1].xyz, nsh_draw.normal[2].xyz);
    out.clip = nsh_frame.view_projection * world;
    out.world = world.xyz;
    out.normal = normalize_or(normal_matrix * vertex.normal, vec3f(0.0, 1.0, 0.0));
    out.uv = vertex.uv;
    out.color = vertex.color;
    out.bary = vertex.bary;
    return out;
}

@vertex
fn nsh_vs_instanced(vertex: nsh_VertexIn, inst: nsh_InstanceIn) -> nsh_VertexOut {
    var out: nsh_VertexOut;
    let model = mat4x4f(inst.m0, inst.m1, inst.m2, inst.m3);
    let world = model * vec4f(vertex.position, 1.0);
    let normal_matrix = mat3x3f(inst.n0, inst.n1, inst.n2);
    out.clip = nsh_frame.view_projection * world;
    out.world = world.xyz;
    out.normal = normalize_or(normal_matrix * vertex.normal, vec3f(0.0, 1.0, 0.0));
    out.uv = vertex.uv;
    out.color = vertex.color * inst.color;
    out.bary = vertex.bary;
    return out;
}

"#,
    );
    out.push_str(&shader.wgsl);
    out.push_str(
        r#"

@fragment
fn nsh_fs_custom(input: nsh_VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    let wireframe = nsh_draw.flags.y != 0u;
    if wireframe {
        let edges = vec3f(
            nsh_edge_distance(input.bary.x),
            nsh_edge_distance(input.bary.y),
            nsh_edge_distance(input.bary.z),
        );
        if all(edges >= vec3f(1.0)) {
            discard;
        }
    }
    if nsh_clipped_by_scene(input.world) {
        discard;
    }
    let double_sided = nsh_draw.flags.z != 0u;
    let mirrored = (nsh_draw.flags.w & 2u) != 0u;
    let back = front_facing == mirrored;
    if back && !double_sided {
        discard;
    }
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if back && double_sided {
        normal = -normal;
    }
    let safe_uv = select(vec2f(0.0), input.uv, input.uv == input.uv & abs(input.uv) < vec2f(3.0e38));
    let view_dir = normalize_or(nsh_frame.eye.xyz - input.world, vec3f(0.0, 0.0, 1.0));
    let ci = CustomInput(
        input.world,
        normal,
        safe_uv,
        nsh_draw.color * input.color,
        view_dir,
        params.clock.x,
        nsh_frame.eye.xyz,
        !back,
    );
    let out = shade_custom(ci);
    var rgb = out.xyz;
    if nsh_frame.fog.w > 0.0 {
        rgb = mix(rgb, nsh_frame.fog.xyz, nsh_fog_amount(input.world));
    }
    if params.clock.y == 0.0 {
        return vec4f(rgb, 1.0);
    }
    let alpha = clamp(out.w, 0.0, 1.0);
    if alpha <= 0.0 {
        return vec4f(0.0);
    }
    return vec4f(rgb * alpha, alpha);
}
"#,
    );
    out
}

impl Lane {
    fn accum_view(&mut self, device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
        if self.accums.len() >= MAX_TARGETS && !self.accums.contains_key(&size) {
            self.accums.clear();
            self.accum_bloom_groups.clear();
            self.accum_tone_groups.clear();
        }
        self.accums
            .entry(size)
            .or_insert_with(|| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("supermotion-3d accum radiance"),
                        size: extent(size.0, size.1),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: RADIANCE,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .clone()
    }

    fn accum_bloom_groups(
        &mut self,
        renderer: &GpuRenderer,
        size: (u32, u32),
        glow_size: (u32, u32),
        accum: &wgpu::TextureView,
        first: &wgpu::TextureView,
        second: &wgpu::TextureView,
    ) -> [wgpu::BindGroup; 3] {
        let key = (size, glow_size);
        if let Some(groups) = self.accum_bloom_groups.get(&key) {
            return groups.clone();
        }
        let buffers = self.bloom_buffers(&renderer.device).clone();
        let sources = [accum, first, second];
        let groups = [0, 1, 2].map(|index| {
            renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("supermotion-3d bloom"),
                layout: &renderer.bloom_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffers[index].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sources[index]) },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler),
                    },
                ],
            })
        });
        self.accum_bloom_groups.insert(key, groups.clone());
        groups
    }

    fn accum_tone_group(
        &mut self,
        renderer: &GpuRenderer,
        size: (u32, u32),
        glow_key: Option<(u32, u32)>,
        accum: &wgpu::TextureView,
        glow: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let key = (size, glow_key);
        if let Some(group) = self.accum_tone_groups.get(&key) {
            return group.clone();
        }
        let buffer = self.tone_buffer(&renderer.device).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d tone"),
            layout: &renderer.tone_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(accum) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(glow) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler) },
            ],
        });
        self.accum_tone_groups.insert(key, group.clone());
        group
    }

    fn glows(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        (width, height): (u32, u32),
    ) -> [wgpu::TextureView; 2] {
        if self.glows.len() >= MAX_TARGETS && !self.glows.contains_key(&(width, height)) {
            self.glows.clear();
            self.bloom_groups.clear();
            self.accum_bloom_groups.clear();
            self.blur_storage_groups.clear();
            self.tone_groups.clear();
            self.accum_tone_groups.clear();
        }
        self.glows
            .entry((width, height))
            .or_insert_with(|| {
                [0, 1].map(|_| {
                    device
                        .create_texture(&wgpu::TextureDescriptor {
                            label: Some("supermotion-3d glow"),
                            size: extent(width, height),
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format,
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        })
                        .create_view(&Default::default())
                })
            })
            .clone()
    }

    fn transmission(&mut self, renderer: &GpuRenderer, size: (u32, u32), levels: u32) -> TransmissionCache {
        if let Some(cached) = &self.transmission
            && cached.size == size
            && cached.levels.len() == levels as usize
        {
            return cached.clone();
        }
        let cached = build_snapshot_cache(renderer, size, levels);
        self.transmission = Some(cached.clone());
        cached
    }

    fn down_rad(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
        if self.down_rads.len() >= MAX_TARGETS && !self.down_rads.contains_key(&(width, height)) {
            self.down_rads.clear();
            self.down_bright_groups.clear();
            self.tone_groups.clear();
        }
        self.down_rads
            .entry((width, height))
            .or_insert_with(|| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("supermotion-3d down rad"),
                        size: extent(width, height),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: RADIANCE,
                        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .clone()
    }

    fn bright_storage(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
        if self.bright_storages.len() >= MAX_TARGETS && !self.bright_storages.contains_key(&(width, height)) {
            self.bright_storages.clear();
            self.down_bright_groups.clear();
            self.blur_storage_groups.clear();
        }
        self.bright_storages
            .entry((width, height))
            .or_insert_with(|| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("supermotion-3d bright storage"),
                        size: extent(width, height),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: RADIANCE,
                        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .clone()
    }

    fn down_bright_buffer(&mut self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.down_bright_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d down bright"),
                size: DOWN_BRIGHT_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn dof_radiance(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
        if self.dof_radiances.len() >= MAX_TARGETS && !self.dof_radiances.contains_key(&(width, height)) {
            self.dof_radiances.clear();
            self.dof_groups.clear();
            self.bloom_groups.clear();
            self.down_bright_groups.clear();
            self.tone_groups.clear();
        }
        self.dof_radiances
            .entry((width, height))
            .or_insert_with(|| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("supermotion-3d dof radiance"),
                        size: extent(width, height),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: RADIANCE,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .clone()
    }

    fn dof_buffer(&mut self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.dof_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d dof"),
                size: DOF_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn dof_group(
        &mut self,
        renderer: &GpuRenderer,
        target_key: (u32, u32, u32),
        radiance: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if let Some(group) = self.dof_groups.get(&target_key) {
            return group.clone();
        }
        let buffer = self.dof_buffer(&renderer.device).clone();
        let (layout, depth_binding) =
            if target_key.2 > 1 { (&renderer.dof_msaa_layout, 4) } else { (&renderer.dof_single_layout, 3) };
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d dof"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(radiance) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler) },
                wgpu::BindGroupEntry { binding: depth_binding, resource: wgpu::BindingResource::TextureView(depth) },
            ],
        });
        self.dof_groups.insert(target_key, group.clone());
        group
    }

    fn down_bright_group(
        &mut self,
        renderer: &GpuRenderer,
        layout: &wgpu::BindGroupLayout,
        target_key: (u32, u32, u32),
        dof_active: bool,
        radiance: &wgpu::TextureView,
        down_rad: &wgpu::TextureView,
        bright_storage: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let key = (target_key.0, target_key.1, target_key.2, dof_active);
        if let Some(group) = self.down_bright_groups.get(&key) {
            return group.clone();
        }
        let buffer = self.down_bright_buffer(&renderer.device).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d down bright"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(radiance) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(down_rad) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(bright_storage) },
            ],
        });
        self.down_bright_groups.insert(key, group.clone());
        group
    }

    fn blur_storage_groups(
        &mut self,
        renderer: &GpuRenderer,
        glow_size: (u32, u32),
        bright_storage: &wgpu::TextureView,
        second: &wgpu::TextureView,
    ) -> [wgpu::BindGroup; 2] {
        if let Some(groups) = self.blur_storage_groups.get(&glow_size) {
            return groups.clone();
        }
        let buffers = self.bloom_buffers(&renderer.device).clone();
        let sources = [bright_storage, second];
        let groups = [0, 1].map(|index| {
            renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("supermotion-3d blur storage"),
                layout: &renderer.bloom_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffers[index + 1].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sources[index]) },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler),
                    },
                ],
            })
        });
        self.blur_storage_groups.insert(glow_size, groups.clone());
        groups
    }

    fn shadow_maps(&mut self, device: &wgpu::Device, layers: u32, size: u32) -> &ShadowMaps {
        if !self.shadow_maps.as_ref().is_some_and(|maps| maps.layers >= layers && maps.size == size) {
            let (texture, array) = shadow_array(device, "supermotion-3d shadow map", size, layers);
            self.shadow_maps = Some(ShadowMaps { layers, size, texture, array, views: Vec::new() });
            self.frame_group_shadowed = None;
        }
        let maps = self.shadow_maps.as_mut().expect("shadow maps allocated");
        while maps.views.len() < layers as usize {
            let base_array_layer = maps.views.len() as u32;
            maps.views.push(maps.texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                base_array_layer,
                array_layer_count: Some(1),
                ..Default::default()
            }));
        }
        maps
    }

    fn targets(&mut self, device: &wgpu::Device, key: (u32, u32, u32)) -> Targets {
        if let Some(targets) = self.targets.get(&key) {
            return targets.clone();
        }
        let (width, height, samples) = key;
        let color = |label, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent(width, height),
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format: RADIANCE,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let targets = Targets {
            radiance: color(
                "supermotion-3d radiance",
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            multisampled: (samples > 1).then(|| {
                color("supermotion-3d multisampled radiance", samples, wgpu::TextureUsages::RENDER_ATTACHMENT)
            }),
            depth: depth_target(device, "supermotion-3d depth", width, height, samples, true),
        };
        if self.targets.len() >= MAX_TARGETS {
            self.targets.clear();
            self.dof_groups.clear();
            self.bloom_groups.clear();
            self.down_bright_groups.clear();
            self.ssao_depth_groups.clear();
            self.ssao_occ_groups.clear();
            self.ssao_blur_groups.clear();
            self.tone_groups.clear();
        }
        self.targets.insert(key, targets.clone());
        targets
    }

    fn frame_buffer(&mut self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.frame_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d frame"),
                size: FRAME_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn shadow_layer_buffer(&mut self, device: &wgpu::Device, stride: u64) -> &wgpu::Buffer {
        self.shadow_layer_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d shadow layers"),
                size: stride * MAX_LAYERS as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn shadow_frame_group(&mut self, renderer: &GpuRenderer) -> wgpu::BindGroup {
        if let Some(group) = &self.shadow_frame_group {
            return group.clone();
        }
        let buffer = self.shadow_layer_buffer(&renderer.device, renderer.shadow_stride).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d shadow frame"),
            layout: &renderer.shadow_frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(SHADOW_LAYER_BYTES),
                }),
            }],
        });
        self.shadow_frame_group = Some(group.clone());
        group
    }

    fn frame_group(
        &mut self,
        renderer: &GpuRenderer,
        has_shadow: bool,
        shadow_view: &wgpu::TextureView,
        env: Option<&wgpu::TextureView>,
    ) -> wgpu::BindGroup {
        let held = if has_shadow { &self.frame_group_shadowed } else { &self.frame_group_unshadowed };
        if let Some((held, group)) = held
            && held.as_ref() == env
        {
            return group.clone();
        }
        let buffer = self.frame_buffer(&renderer.device).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d frame"),
            layout: &renderer.frame_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(shadow_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&renderer.shadow_sampler) },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(env.unwrap_or(&renderer.env_dummy)),
                },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&renderer.env_sampler) },
            ],
        });
        let slot = if has_shadow { &mut self.frame_group_shadowed } else { &mut self.frame_group_unshadowed };
        *slot = Some((env.cloned(), group.clone()));
        group
    }

    fn draw_buffer(&mut self, device: &wgpu::Device, needed: u64) -> &wgpu::Buffer {
        let grows = self.draw_buffer.as_ref().is_none_or(|(_, cap)| *cap < needed);
        if grows {
            let cap = needed.max(DRAW_BYTES * 64).next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d draws"),
                size: cap,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.draw_buffer = Some((buffer, cap));
            self.default_draw_group = None;
            self.draw_groups.clear();
        }
        &self.draw_buffer.as_ref().expect("draw buffer created").0
    }

    fn shader_buffer(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        needed: u64,
    ) -> (&wgpu::Buffer, &wgpu::BindGroup) {
        let grows = self.shader_buffer.as_ref().is_none_or(|(_, cap)| *cap < needed);
        if grows {
            let cap = needed.max(SHADER_PARAMS_BYTES * 8).next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d custom shaders"),
                size: cap,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("supermotion-3d custom shader"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(SHADER_PARAMS_BYTES),
                    }),
                }],
            });
            self.shader_buffer = Some((buffer, cap));
            self.shader_group = Some(group);
        }
        (&self.shader_buffer.as_ref().expect("shader buffer").0, self.shader_group.as_ref().expect("shader group"))
    }

    fn default_group(
        &mut self,
        renderer: &GpuRenderer,
        sampler_key: SamplerKey,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        if let Some(group) = &self.default_draw_group {
            return group.clone();
        }
        let maps = DrawMaps {
            textures: [None, None, None, None, None],
            sampler_keys: [sampler_key; 5],
            samplers: [sampler.clone(), sampler.clone(), sampler.clone(), sampler.clone(), sampler.clone()],
        };
        let group = self.draw_group(renderer, &maps);
        self.default_draw_group = Some(group.clone());
        group
    }

    fn draw_group(&mut self, renderer: &GpuRenderer, maps: &DrawMaps) -> wgpu::BindGroup {
        let tex_keys: [usize; 5] =
            std::array::from_fn(|i| maps.textures[i].as_ref().map_or(0, |(a, _)| Arc::as_ptr(a) as usize));
        let key = (tex_keys, maps.sampler_keys);
        if let Some((held, group)) = self.draw_groups.get(&key) {
            let valid = held.iter().zip(&maps.textures).all(|(h, t)| match (h, t) {
                (None, None) => true,
                (Some(weak), Some((arc, _))) => weak.upgrade().is_some_and(|strong| Arc::ptr_eq(&strong, arc)),
                _ => false,
            });
            if valid {
                return group.clone();
            }
        }
        let buffer = &self.draw_buffer.as_ref().expect("draw buffer initialized").0;
        let views: [&wgpu::TextureView; 5] = [
            maps.textures[0].as_ref().map_or(&renderer.white, |(_, v)| v),
            maps.textures[1].as_ref().map_or(&renderer.white, |(_, v)| v),
            maps.textures[2].as_ref().map_or(&renderer.flat_normal, |(_, v)| v),
            maps.textures[3].as_ref().map_or(&renderer.white, |(_, v)| v),
            maps.textures[4].as_ref().map_or(&renderer.white, |(_, v)| v),
        ];
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d draw"),
            layout: &renderer.draw_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(DRAW_BYTES),
                    }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(views[0]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&maps.samplers[0]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(views[1]) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&maps.samplers[1]) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(views[2]) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&maps.samplers[2]) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(views[3]) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::Sampler(&maps.samplers[3]) },
                wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(views[4]) },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::Sampler(&maps.samplers[4]) },
            ],
        });
        if self.draw_groups.len() >= 128 {
            self.draw_groups
                .retain(|_, (held, _)| held.iter().all(|h| h.as_ref().is_none_or(|w| w.strong_count() > 0)));
            if self.draw_groups.len() >= 128 {
                self.draw_groups.clear();
            }
        }
        let held = std::array::from_fn(|i| maps.textures[i].as_ref().map(|(arc, _)| Arc::downgrade(arc)));
        self.draw_groups.insert(key, (held, group.clone()));
        group
    }

    fn instance_buffer(&mut self, device: &wgpu::Device, needed: u64) -> &wgpu::Buffer {
        if self.instance_buffer.as_ref().is_none_or(|(_, cap)| *cap < needed) {
            let cap = needed.max(4096).next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d instances"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_buffer = Some((buffer, cap));
        }
        &self.instance_buffer.as_ref().expect("instance buffer created").0
    }

    fn world_buffer(&mut self, device: &wgpu::Device, needed: u64) -> &wgpu::Buffer {
        if self.world_buffer.as_ref().is_none_or(|(_, cap)| *cap < needed) {
            let cap = needed.max(4096).next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d world triangles"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.world_buffer = Some((buffer, cap));
        }
        &self.world_buffer.as_ref().expect("world buffer created").0
    }

    fn bloom_buffers(&mut self, device: &wgpu::Device) -> &[wgpu::Buffer; 3] {
        self.bloom_buffers.get_or_insert_with(|| {
            [0, 1, 2].map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("supermotion-3d bloom"),
                    size: BLOOM_BYTES as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
        })
    }

    fn bloom_groups(
        &mut self,
        renderer: &GpuRenderer,
        target_key: (u32, u32, u32),
        glow_size: (u32, u32),
        dof_active: bool,
        radiance: &wgpu::TextureView,
        first: &wgpu::TextureView,
        second: &wgpu::TextureView,
    ) -> [wgpu::BindGroup; 3] {
        let key = (target_key.0, target_key.1, target_key.2, glow_size.0, glow_size.1, dof_active);
        if let Some(groups) = self.bloom_groups.get(&key) {
            return groups.clone();
        }
        let buffers = self.bloom_buffers(&renderer.device).clone();
        let sources = [radiance, first, second];
        let groups = [0, 1, 2].map(|index| {
            renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("supermotion-3d bloom"),
                layout: &renderer.bloom_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffers[index].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sources[index]) },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler),
                    },
                ],
            })
        });
        self.bloom_groups.insert(key, groups.clone());
        groups
    }

    fn ssao_buffer(&mut self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.ssao_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d ssao"),
                size: SSAO_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn ssao_depth(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
        if self.ssao_depths.len() >= MAX_TARGETS && !self.ssao_depths.contains_key(&(width, height)) {
            self.ssao_depths.clear();
            self.ssao_occ_groups.clear();
            self.ssao_blur_groups.clear();
        }
        self.ssao_depths
            .entry((width, height))
            .or_insert_with(|| depth_target(device, "supermotion-3d ssao depth", width, height, 1, true))
            .clone()
    }

    fn ssao_occ(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
        if self.ssao_occs.len() >= MAX_TARGETS && !self.ssao_occs.contains_key(&(width, height)) {
            self.ssao_occs.clear();
            self.ssao_blur_groups.clear();
        }
        self.ssao_occs
            .entry((width, height))
            .or_insert_with(|| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("supermotion-3d ssao occ"),
                        size: extent(width, height),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::R8Unorm,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .clone()
    }

    fn ssao_depth_group(
        &mut self,
        renderer: &GpuRenderer,
        target_key: (u32, u32, u32),
        depth_ms: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if let Some(group) = self.ssao_depth_groups.get(&target_key) {
            return group.clone();
        }
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d ssao depth"),
            layout: &renderer.ssao_depth_layout,
            entries: &[wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(depth_ms) }],
        });
        self.ssao_depth_groups.insert(target_key, group.clone());
        group
    }

    fn ssao_occ_group(
        &mut self,
        renderer: &GpuRenderer,
        target_key: (u32, u32, u32),
        depth_1x: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if let Some(group) = self.ssao_occ_groups.get(&target_key) {
            return group.clone();
        }
        let buffer = self.ssao_buffer(&renderer.device).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d ssao occ"),
            layout: &renderer.ssao_occ_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth_1x) },
            ],
        });
        self.ssao_occ_groups.insert(target_key, group.clone());
        group
    }

    fn ssao_blur_group(
        &mut self,
        renderer: &GpuRenderer,
        target_key: (u32, u32, u32),
        depth_1x: &wgpu::TextureView,
        occ: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if let Some(group) = self.ssao_blur_groups.get(&target_key) {
            return group.clone();
        }
        let buffer = self.ssao_buffer(&renderer.device).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d ssao blur"),
            layout: &renderer.ssao_blur_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth_1x) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(occ) },
            ],
        });
        self.ssao_blur_groups.insert(target_key, group.clone());
        group
    }

    fn tone_buffer(&mut self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.tone_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d tone"),
                size: TONE_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn tone_group(
        &mut self,
        renderer: &GpuRenderer,
        target_key: (u32, u32, u32),
        glow_key: Option<(u32, u32)>,
        downsampled: bool,
        dof_active: bool,
        radiance: &wgpu::TextureView,
        glow: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let key = (target_key.0, target_key.1, target_key.2, glow_key, downsampled, dof_active);
        if let Some(group) = self.tone_groups.get(&key) {
            return group.clone();
        }
        let buffer = self.tone_buffer(&renderer.device).clone();
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d tone"),
            layout: &renderer.tone_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(radiance) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(glow) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler) },
            ],
        });
        self.tone_groups.insert(key, group.clone());
        group
    }

    fn post_source(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
        if self.post_sources.len() >= MAX_TARGETS && !self.post_sources.contains_key(&(width, height)) {
            self.post_sources.clear();
            self.post_groups.clear();
        }
        self.post_sources
            .entry((width, height))
            .or_insert_with(|| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("supermotion-3d post source"),
                        size: extent(width, height),
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: OUTPUT,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .clone()
    }

    fn post_buffer(&mut self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.post_buffer.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("supermotion-3d post"),
                size: POST_BYTES as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        })
    }

    fn post_group(
        &mut self,
        renderer: &GpuRenderer,
        size: (u32, u32),
        source: &wgpu::TextureView,
        lut: Option<&([u8; 32], Weak<Lut3D>, wgpu::TextureView)>,
    ) -> wgpu::BindGroup {
        let key = (size.0, size.1, lut.map_or([0u8; 32], |(hash, _, _)| *hash));
        if let Some((held, group)) = self.post_groups.get(&key)
            && held.as_ref().is_none_or(|weak| weak.strong_count() > 0)
        {
            return group.clone();
        }
        if self.post_groups.len() >= MAX_TARGETS * 2 {
            self.post_groups.retain(|_, (held, _)| held.as_ref().is_none_or(|weak| weak.strong_count() > 0));
        }
        let buffer = self.post_buffer(&renderer.device).clone();
        let (held, lut_view) = match lut {
            Some((_, weak, view)) => (Some(weak.clone()), view),
            None => (None, &renderer.no_lut),
        };
        let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d post"),
            layout: &renderer.post_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&renderer.linear_sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(lut_view) },
            ],
        });
        self.post_groups.insert(key, (held, group.clone()));
        group
    }
}

impl Cache {
    fn maybe_prune(&mut self) {
        if self.meshes.len() >= self.prune_meshes_at.max(FIRST_PRUNE) {
            self.meshes.retain(|_, (mesh, _)| mesh.strong_count() > 0);
            self.prune_meshes_at = (self.meshes.len() * 2).max(FIRST_PRUNE);
        }
        if self.bounds.len() >= self.prune_bounds_at.max(FIRST_PRUNE) {
            self.bounds.retain(|_, (mesh, _)| mesh.strong_count() > 0);
            self.prune_bounds_at = (self.bounds.len() * 2).max(FIRST_PRUNE);
        }
        if self.textures.len() >= self.prune_textures_at.max(FIRST_PRUNE) {
            self.textures.retain(|_, (texture, _)| texture.strong_count() > 0);
            self.prune_textures_at = (self.textures.len() * 2).max(FIRST_PRUNE);
        }
        if self.env_maps.len() >= self.prune_env_maps_at.max(FIRST_PRUNE) {
            self.env_maps.retain(|_, (map, _)| map.strong_count() > 0);
            self.prune_env_maps_at = (self.env_maps.len() * 2).max(FIRST_PRUNE);
        }
        if self.luts.len() >= self.prune_luts_at.max(FIRST_PRUNE) {
            self.luts.retain(|_, (lut, _)| lut.strong_count() > 0);
            self.prune_luts_at = (self.luts.len() * 2).max(FIRST_PRUNE);
        }
    }

    fn get_bounds(&self, mesh: &Arc<Mesh>) -> Option<Option<[Vec3; 2]>> {
        let key = Arc::as_ptr(mesh) as usize;
        let (held, bounds) = self.bounds.get(&key)?;
        held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, mesh)).then_some(*bounds)
    }

    fn mesh_bounds(&mut self, mesh: &Arc<Mesh>) -> Option<[Vec3; 2]> {
        if let Some(bounds) = self.get_bounds(mesh) {
            return bounds;
        }
        let bounds = local_bounds(mesh);
        self.bounds.insert(Arc::as_ptr(mesh) as usize, (Arc::downgrade(mesh), bounds));
        bounds
    }

    fn get_geometry(&self, mesh: &Arc<Mesh>, shape: Shape) -> Option<Arc<Geometry>> {
        let key = (Arc::as_ptr(mesh) as usize, shape);
        let (held, geometry) = self.meshes.get(&key)?;
        held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, mesh)).then(|| geometry.clone())
    }

    fn geometry(&mut self, device: &wgpu::Device, mesh: &Arc<Mesh>, shape: Shape) -> Arc<Geometry> {
        if let Some(existing) = self.get_geometry(mesh, shape) {
            return existing;
        }
        let geometry = Arc::new(upload_mesh(device, mesh, shape));
        self.meshes.insert((Arc::as_ptr(mesh) as usize, shape), (Arc::downgrade(mesh), geometry.clone()));
        geometry
    }

    fn get_texture(&self, texture: &Arc<Texture>) -> Option<wgpu::TextureView> {
        let key = Arc::as_ptr(texture) as usize;
        let (held, view) = self.textures.get(&key)?;
        held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, texture)).then(|| view.clone())
    }

    fn texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, texture: &Arc<Texture>) -> wgpu::TextureView {
        if let Some(existing) = self.get_texture(texture) {
            return existing;
        }
        let view = upload_texture(device, queue, texture);
        self.textures.insert(Arc::as_ptr(texture) as usize, (Arc::downgrade(texture), view.clone()));
        view
    }

    fn get_env_map(&self, map: &Arc<EnvMap>) -> Option<GpuEnv> {
        let (held, env) = self.env_maps.get(&(Arc::as_ptr(map) as usize))?;
        held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, map)).then(|| env.clone())
    }

    fn env_map(&mut self, renderer: &GpuRenderer, map: &Arc<EnvMap>) -> GpuEnv {
        if let Some(existing) = self.get_env_map(map) {
            return existing;
        }
        let view = upload_env(&renderer.device, &renderer.queue, map);
        let tone_group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("supermotion-3d tone environment"),
            layout: &renderer.tone_env_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&renderer.env_sampler) },
            ],
        });
        let env = GpuEnv { view: view.clone(), tone_group };
        self.env_maps.insert(Arc::as_ptr(map) as usize, (Arc::downgrade(map), env.clone()));
        env
    }

    fn get_lut(&self, lut: &Arc<Lut3D>) -> Option<wgpu::TextureView> {
        let (held, view) = self.luts.get(&lut.hash)?;
        (held.strong_count() > 0).then(|| view.clone())
    }

    fn lut(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, lut: &Arc<Lut3D>) -> wgpu::TextureView {
        if let Some(existing) = self.get_lut(lut) {
            return existing;
        }
        let view = upload_lut(device, queue, lut);
        self.luts.insert(lut.hash, (Arc::downgrade(lut), view.clone()));
        view
    }

    fn sampler_by_key(&mut self, device: &wgpu::Device, key: SamplerKey) -> wgpu::Sampler {
        self.samplers
            .entry(key)
            .or_insert_with(|| {
                let filter = match key.2 {
                    TextureFilter::Linear => wgpu::FilterMode::Linear,
                    TextureFilter::Nearest => wgpu::FilterMode::Nearest,
                };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("supermotion-3d texture"),
                    address_mode_u: address(key.0),
                    address_mode_v: address(key.1),
                    mag_filter: filter,
                    min_filter: filter,
                    ..Default::default()
                })
            })
            .clone()
    }

    fn get_draw_maps(&self, material: &Material) -> Option<DrawMaps> {
        let slots: [Option<&Arc<Texture>>; 5] = [
            material.texture.as_ref(),
            material.emissive_map.as_ref(),
            material.normal_map.as_ref(),
            material.roughness_map.as_ref(),
            material.ao_map.as_ref(),
        ];
        let mut textures: [Option<(Arc<Texture>, wgpu::TextureView)>; 5] = [None, None, None, None, None];
        let mut sampler_keys = [sampler_key(None); 5];
        let mut samplers_vec = Vec::with_capacity(5);
        for (i, slot) in slots.iter().enumerate() {
            if let Some(tex) = slot {
                let view = self.get_texture(tex)?;
                textures[i] = Some(((*tex).clone(), view));
            }
            let key = sampler_key(slot.map(|t| t.as_ref()));
            sampler_keys[i] = key;
            samplers_vec.push(self.samplers.get(&key)?.clone());
        }
        let samplers: [wgpu::Sampler; 5] = samplers_vec.try_into().ok()?;
        Some(DrawMaps { textures, sampler_keys, samplers })
    }

    fn draw_maps(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, material: &Material) -> DrawMaps {
        let slots: [Option<&Arc<Texture>>; 5] = [
            material.texture.as_ref(),
            material.emissive_map.as_ref(),
            material.normal_map.as_ref(),
            material.roughness_map.as_ref(),
            material.ao_map.as_ref(),
        ];
        let mut textures: [Option<(Arc<Texture>, wgpu::TextureView)>; 5] = [None, None, None, None, None];
        let mut sampler_keys = [sampler_key(None); 5];
        let mut samplers_vec = Vec::with_capacity(5);
        for (i, slot) in slots.iter().enumerate() {
            if let Some(tex) = slot {
                let view = self.texture(device, queue, tex);
                textures[i] = Some(((*tex).clone(), view));
            }
            let key = sampler_key(slot.map(|t| t.as_ref()));
            sampler_keys[i] = key;
            samplers_vec.push(self.sampler_by_key(device, key));
        }
        let samplers: [wgpu::Sampler; 5] = samplers_vec.try_into().expect("5 samplers");
        DrawMaps { textures, sampler_keys, samplers }
    }

    fn pipeline(&mut self, renderer: &GpuRenderer, samples: u32, kind: PipelineKind) -> wgpu::RenderPipeline {
        self.pipelines.entry((samples, kind)).or_insert_with(|| renderer.scene_pipeline(samples, kind, false)).clone()
    }

    fn reflected_pipeline(&mut self, renderer: &GpuRenderer, samples: u32, kind: PipelineKind) -> wgpu::RenderPipeline {
        self.reflected_pipelines
            .entry((samples, kind))
            .or_insert_with(|| renderer.scene_pipeline(samples, kind, true))
            .clone()
    }

    fn get_custom_pipeline(&self, key: &CustomPipelineKey) -> Option<wgpu::RenderPipeline> {
        self.custom_pipelines.get(key).map(|(pipe, _)| pipe.clone())
    }

    fn custom_pipeline(
        &mut self,
        renderer: &GpuRenderer,
        key: CustomPipelineKey,
        shader: &ShaderMaterial,
    ) -> Result<wgpu::RenderPipeline> {
        if let Some((_, used)) = self.custom_pipelines.get_mut(&key) {
            self.custom_clock += 1;
            let old = *used;
            *used = self.custom_clock;
            self.custom_order.remove(&old);
            self.custom_order.insert(self.custom_clock, key);
            return Ok(self.custom_pipelines[&key].0.clone());
        }
        let wgsl = compose_custom_wgsl(shader);
        let pipe = renderer.compile_custom_pipeline(&wgsl, key)?;
        self.custom_pipeline_compiles += 1;
        while self.custom_pipelines.len() >= MAX_CUSTOM_PIPELINES {
            let Some((_, oldest)) = self.custom_order.pop_first() else {
                break;
            };
            self.custom_pipelines.remove(&oldest);
        }
        self.custom_clock += 1;
        self.custom_order.insert(self.custom_clock, key);
        self.custom_pipelines.insert(key, (pipe.clone(), self.custom_clock));
        Ok(pipe)
    }
}

fn build_snapshot_cache(renderer: &GpuRenderer, size: (u32, u32), levels: u32) -> TransmissionCache {
    let texture = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("supermotion-3d transmission"),
        size: extent(size.0, size.1),
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: RADIANCE,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let level_view = |level: u32| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("supermotion-3d transmission level"),
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    let views: Vec<wgpu::TextureView> = (0..levels).map(level_view).collect();
    let group = renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("supermotion-3d transmission"),
        layout: &renderer.transmission_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&renderer.transmission_sampler),
            },
        ],
    });
    let mip_groups: Vec<wgpu::BindGroup> = views
        .iter()
        .take(views.len().saturating_sub(1))
        .map(|source| {
            renderer.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("supermotion-3d transmission mip"),
                layout: &renderer.mip_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) }],
            })
        })
        .collect();
    TransmissionCache { size, levels: views, group, mip_groups }
}

fn upload_texture(device: &wgpu::Device, queue: &wgpu::Queue, texture: &Texture) -> wgpu::TextureView {
    let encoded: Vec<u8>;
    let bytes: &[u8] = match &texture.raw_rgba8 {
        Some(raw) => raw.as_slice(),
        None => {
            encoded = texture
                .texels
                .iter()
                .flat_map(|texel| {
                    let encode = |channel: f32| {
                        let v = if texture.linear {
                            channel.clamp(0.0, 1.0)
                        } else {
                            linear_to_srgb(channel.clamp(0.0, 1.0))
                        };
                        (v * 255.0).round() as u8
                    };
                    [encode(texel.x), encode(texel.y), encode(texel.z), (texel.w.clamp(0.0, 1.0) * 255.0).round() as u8]
                })
                .collect();
            &encoded
        }
    };
    let format = if texture.linear { wgpu::TextureFormat::Rgba8Unorm } else { wgpu::TextureFormat::Rgba8UnormSrgb };
    let uploaded = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("supermotion-3d texture"),
            size: extent(texture.width, texture.height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytes,
    );
    uploaded.create_view(&Default::default())
}

fn upload_env(device: &wgpu::Device, queue: &wgpu::Queue, map: &EnvMap) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("supermotion-3d environment map"),
        size: extent(map.width, map.height),
        mip_level_count: map.mips.len() as u32 + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (width, height, texels)) in map.levels().enumerate() {
        let half: Vec<u16> =
            texels.iter().flat_map(|texel| [to_f16(texel.x), to_f16(texel.y), to_f16(texel.z), 0x3c00]).collect();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&half),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 8), rows_per_image: Some(height) },
            extent(width, height),
        );
    }
    texture.create_view(&Default::default())
}

fn upload_lut(device: &wgpu::Device, queue: &wgpu::Queue, lut: &Lut3D) -> wgpu::TextureView {
    let side = lut.size as u32;
    let size = wgpu::Extent3d { width: side, height: side, depth_or_array_layers: side };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("supermotion-3d post lut"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let data: Vec<f32> = lut.data.iter().flat_map(|c| [c.x, c.y, c.z, 1.0]).collect();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&data),
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 16), rows_per_image: Some(side) },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D3),
        ..Default::default()
    })
}

fn to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 112;
    let mantissa = bits & 0x7f_ffff;
    if exponent >= 0x1f {
        return sign | 0x7c00;
    }
    if exponent <= 0 {
        if exponent < -10 {
            return sign;
        }
        let mantissa = mantissa | 0x80_0000;
        let shift = 14 - exponent;
        let kept = mantissa >> shift;
        let dropped = mantissa & ((1 << shift) - 1);
        let up = dropped > 1 << (shift - 1) || dropped == 1 << (shift - 1) && kept & 1 == 1;
        return sign | (kept + u32::from(up)) as u16;
    }
    let kept = (mantissa + 0x0fff + ((mantissa >> 13) & 1)) >> 13;
    sign | ((exponent as u32) << 10 | kept) as u16
}

fn sampler_key(texture: Option<&Texture>) -> SamplerKey {
    texture.map_or((TextureWrap::ClampToEdge, TextureWrap::ClampToEdge, TextureFilter::Nearest), |texture| {
        (texture.wrap_u, texture.wrap_v, texture.filter)
    })
}

fn record(
    pass: &mut wgpu::RenderPass<'_>,
    draw: &PreparedDraw,
    group: &wgpu::BindGroup,
    world_buffer: Option<&wgpu::Buffer>,
    instance_buffer: Option<&wgpu::Buffer>,
    offset: u32,
    bound_mesh: &mut Option<usize>,
) {
    pass.set_bind_group(1, group, &[offset]);
    match &draw.mesh {
        DrawMesh::Static(geometry) => {
            let key = Arc::as_ptr(geometry) as usize;
            if *bound_mesh != Some(key) {
                pass.set_vertex_buffer(0, geometry.vertices.slice(..));
                if let Some(indices) = &geometry.indices {
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                }
                *bound_mesh = Some(key);
            }
            match &geometry.indices {
                Some(_) => pass.draw_indexed(draw.range.clone(), 0, 0..1),
                None => pass.draw(draw.range.clone(), 0..1),
            }
        }
        DrawMesh::Instanced { geometry, instances } => {
            if let Some(inst_buf) = instance_buffer {
                let key = Arc::as_ptr(geometry) as usize;
                if *bound_mesh != Some(key) {
                    pass.set_vertex_buffer(0, geometry.vertices.slice(..));
                    if let Some(indices) = &geometry.indices {
                        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    }
                    *bound_mesh = Some(key);
                }
                pass.set_vertex_buffer(1, inst_buf.slice(..));
                match &geometry.indices {
                    Some(_) => pass.draw_indexed(draw.range.clone(), 0, instances.clone()),
                    None => pass.draw(draw.range.clone(), instances.clone()),
                }
            }
        }
        DrawMesh::World => {
            if let Some(vertices) = world_buffer {
                if *bound_mesh != Some(0) {
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    *bound_mesh = Some(0);
                }
                pass.draw(draw.range.clone(), 0..1);
            }
        }
    }
}

fn fullscreen_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    label: &str,
    target: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                // SAFETY: fullscreen triangle writes every pixel with blend disabled.
                load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

fn address(wrap: TextureWrap) -> wgpu::AddressMode {
    match wrap {
        TextureWrap::Repeat => wgpu::AddressMode::Repeat,
        TextureWrap::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        TextureWrap::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
    }
}

fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d { width, height, depth_or_array_layers: 1 }
}

fn depth_target(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    samples: u32,
    sampled: bool,
) -> wgpu::TextureView {
    let usage = if sampled {
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
    } else {
        wgpu::TextureUsages::RENDER_ATTACHMENT
    };
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn shadow_array(device: &wgpu::Device, label: &str, size: u32, layers: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let array = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (texture, array)
}

fn depth_state(write: bool, test: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(if test { wgpu::CompareFunction::Less } else { wgpu::CompareFunction::Always }),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Float32x3];
    wgpu::VertexBufferLayout {
        array_stride: (VERTEX_FLOATS * 4) as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn plain_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
    wgpu::VertexBufferLayout {
        array_stride: (VERTEX_FLOATS * 4) as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn shadow_catcher_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 3] = [
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 32, shader_location: 3 },
    ];
    wgpu::VertexBufferLayout {
        array_stride: (VERTEX_FLOATS * 4) as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn shadow_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x3];
    wgpu::VertexBufferLayout {
        array_stride: (VERTEX_FLOATS * 4) as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

fn instance_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
        5 => Float32x4,
        6 => Float32x4,
        7 => Float32x4,
        8 => Float32x4,
        9 => Float32x3,
        10 => Float32x3,
        11 => Float32x3,
        12 => Float32x4
    ];
    wgpu::VertexBufferLayout {
        array_stride: (INSTANCE_FLOATS * 4) as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &ATTRIBUTES,
    }
}

fn scene_has_normal_transparent(scene: &Scene) -> bool {
    scene.objects.iter().any(|object| match object {
        Object::Mesh { mesh, material, .. } => {
            !mesh.indices.is_empty() && material.is_transparent() && material.blending != Blending::Additive
        }
        Object::InstancedMesh { mesh, material, instances, .. } => {
            !mesh.indices.is_empty()
                && !instances.is_empty()
                && material.blending != Blending::Additive
                && (material.is_transparent()
                    || (material.alpha_mode == AlphaMode::Auto
                        && (mesh.colors.iter().any(|c| c.w < 1.0) || instances.iter().any(|i| i.color.w < 1.0))))
        }
        Object::Line { color, .. } => color.w < 1.0,
        Object::Points { positions, blending, .. } => !positions.is_empty() && *blending != Blending::Additive,
        Object::Sprite { blending, .. } => *blending != Blending::Additive,
        Object::Reflector { .. } => false,
    })
}

fn instanced_uses_world_transparent(
    mesh: &Mesh,
    material: &Material,
    instances: &[Instance],
    has_normal_transparent: bool,
) -> bool {
    if material.blending == Blending::Additive {
        return has_normal_transparent;
    }
    material.is_transparent()
        || (material.alpha_mode == AlphaMode::Auto
            && (mesh.colors.iter().any(|c| c.w < 1.0) || instances.iter().any(|inst| inst.color.w < 1.0)))
}

fn push_instanced_draws(
    geometry: Arc<Geometry>,
    parent_matrix: &Mat4,
    material: &Material,
    instances: &[Instance],
    maps: DrawMaps,
    pipeline: PipelineKind,
    custom_batch: Option<[Option<(usize, u32)>; 2]>,
    casts_shadow: bool,
    shadows: bool,
    alignment: u64,
    shadow_boxes: &mut Vec<BoundBox>,
    has_casters: &mut bool,
    instance_floats: &mut Vec<f32>,
    draw_bytes: &mut Vec<u8>,
    draws: &mut Vec<PreparedDraw>,
) -> Result<()> {
    let mut normal_insts: Vec<(Mat4, Vec4)> = Vec::new();
    let mut mirrored_insts: Vec<(Mat4, Vec4)> = Vec::new();
    for inst in instances {
        let combined = *parent_matrix * inst.matrix;
        check_transform(&combined)?;
        if casts_shadow
            && shadows
            && let Some([min, max]) = geometry.local_bounds
        {
            shadow_boxes.push(BoundBox { min, max, matrix: combined, caster: true });
            *has_casters = true;
        }
        if combined.determinant() < 0.0 {
            mirrored_insts.push((combined, inst.color));
        } else {
            normal_insts.push((combined, inst.color));
        }
    }
    let count = geometry.count;
    let batches: [(bool, Vec<(Mat4, Vec4)>); 2] = [(false, normal_insts), (true, mirrored_insts)];
    let mut maps_opt = Some(maps);
    for (batch_idx, (mirrored, batch)) in batches.into_iter().enumerate() {
        if batch.is_empty() {
            continue;
        }
        let start = (instance_floats.len() / INSTANCE_FLOATS) as u32;
        instance_floats.reserve(batch.len() * INSTANCE_FLOATS);
        for (model, color) in &batch {
            let n = Mat3::from_mat4(*model).inverse().transpose();
            instance_floats.extend_from_slice(&model.to_cols_array());
            instance_floats.extend_from_slice(&n.x_axis.to_array());
            instance_floats.extend_from_slice(&n.y_axis.to_array());
            instance_floats.extend_from_slice(&n.z_axis.to_array());
            instance_floats.extend_from_slice(&color.to_array());
        }
        let end = (instance_floats.len() / INSTANCE_FLOATS) as u32;
        let draw_offset = draw_bytes.len() as u32;
        push_draw(draw_bytes, material, &Mat4::IDENTITY, mirrored, alignment);
        let draw_maps = maps_opt.take().unwrap_or_else(|| {
            let prev = draws.last().expect("previous batch").maps.samplers.clone();
            let prev_keys = draws.last().expect("previous batch").maps.sampler_keys;
            let prev_tex = draws.last().expect("previous batch").maps.textures.clone();
            DrawMaps { textures: prev_tex, sampler_keys: prev_keys, samplers: prev }
        });
        draws.push(PreparedDraw {
            mesh: DrawMesh::Instanced { geometry: geometry.clone(), instances: start..end },
            range: 0..count,
            maps: draw_maps,
            pipeline,
            casts_shadow,
            clipped: material.clip_plane.is_some(),
            draw_offset,
            custom: custom_batch.and_then(|pair| pair[batch_idx]),
            camera_dist_sq: 0.0,
        });
    }
    Ok(())
}

fn draw_dist_sq(local_bounds: Option<[Vec3; 2]>, matrix: &Mat4, eye: Vec3) -> f32 {
    let center = match local_bounds {
        Some([min, max]) => matrix.transform_point3((min + max) * 0.5),
        None => matrix.w_axis.truncate(),
    };
    center.distance_squared(eye)
}

fn bloom_scale_used(bloom: Option<&PreparedBloom>) -> u32 {
    bloom.map_or(0, |b| b.glow_scale)
}

fn vertex(position: Vec3, normal: Vec3, uv: Vec2, color: Vec4, bary: Vec3) -> [f32; VERTEX_FLOATS] {
    [
        position.x, position.y, position.z, normal.x, normal.y, normal.z, uv.x, uv.y, color.x, color.y, color.z,
        color.w, bary.x, bary.y, bary.z,
    ]
}

const CORNERS: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

fn upload_mesh(device: &wgpu::Device, mesh: &Mesh, shape: Shape) -> Geometry {
    let attributes = |index: usize, normal: Vec3, bary: Vec3| {
        vertex(
            mesh.positions[index],
            normal,
            mesh.uvs.get(index).copied().unwrap_or(Vec2::ZERO),
            mesh.colors.get(index).copied().unwrap_or(Vec4::ONE),
            bary,
        )
    };
    let mut floats = Vec::new();
    let (indices, count) = match shape {
        Shape::Smooth => {
            for (index, normal) in mesh.normals.iter().enumerate() {
                floats.extend_from_slice(&attributes(index, *normal, Vec3::ZERO));
            }
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("supermotion-3d indices"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            (Some(buffer), mesh.indices.len() as u32)
        }
        Shape::Expanded { flat } => {
            for face in mesh.indices.as_chunks::<3>().0 {
                let corners = face.map(|index| mesh.positions[index as usize]);
                let normal = face_normal(corners[0], corners[1], corners[2]);
                for (corner, bary) in face.iter().zip(CORNERS) {
                    let index = *corner as usize;
                    floats.extend_from_slice(&attributes(index, if flat { normal } else { mesh.normals[index] }, bary));
                }
            }
            (None, mesh.indices.len() as u32 / 3 * 3)
        }
    };
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("supermotion-3d vertices"),
        contents: bytemuck::cast_slice(&floats),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let has_vertex_alpha = mesh.colors.iter().any(|color| color.w < 1.0);
    let has_vertex_color = mesh.colors.iter().any(|color| *color != Vec4::ONE);
    Geometry { vertices, indices, count, local_bounds: local_bounds(mesh), has_vertex_alpha, has_vertex_color }
}

fn push_world_tri(out: &mut Vec<WorldTriangle>, material: usize, corners: [crate::raster::WVertex; 3], key: f32) {
    out.push(WorldTriangle {
        corners: [0, 1, 2]
            .map(|k| vertex(corners[k].world, corners[k].normal, corners[k].uv, corners[k].color, CORNERS[k])),
        key,
        material,
    });
}

fn pipeline_kind(
    material: &Material,
    mirrored: bool,
    has_vertex_alpha: bool,
    has_vertex_color: bool,
    transparent: bool,
) -> PipelineKind {
    if material.shader.is_some() {
        return if material.blending == Blending::Additive {
            PipelineKind::CustomAdditive
        } else if transparent {
            PipelineKind::CustomTransparent
        } else {
            PipelineKind::CustomOpaque
        };
    }
    if !material.depth_test {
        return if material.blending == Blending::Additive {
            PipelineKind::AdditiveNoDepth
        } else {
            PipelineKind::TransparentNoDepth
        };
    }
    if material.blending == Blending::Additive {
        return PipelineKind::Additive;
    }
    if transparent {
        if material.shadow_catcher.is_some()
            && !material.wireframe
            && !matches!(material.alpha_mode, AlphaMode::Mask { .. })
            && material.texture.is_none()
        {
            return PipelineKind::ShadowCatcher;
        }
        if material.transmission > 0.0 {
            return PipelineKind::Refractive;
        }
        if !material.wireframe
            && !material.unlit
            && !material.has_extra_maps()
            && !matches!(material.alpha_mode, AlphaMode::Mask { .. })
            && material.shadow_catcher.is_none()
            && material.alpha_mode != AlphaMode::Opaque
        {
            return if material.double_sided { PipelineKind::TransparentDouble } else { PipelineKind::TransparentBack };
        }
        return PipelineKind::Transparent;
    }
    let solid = !material.wireframe
        && !material.unlit
        && !material.has_extra_maps()
        && !matches!(material.alpha_mode, AlphaMode::Mask { .. })
        && material.shadow_catcher.is_none()
        && (material.alpha_mode == AlphaMode::Opaque
            || (material.color.w >= 1.0
                && !has_vertex_alpha
                && material.texture.as_ref().is_none_or(|texture| !texture.has_alpha)));
    if !solid {
        return PipelineKind::AlphaTest;
    }
    let plain = material.texture.is_none() && !has_vertex_color;
    let no_coat = material.clearcoat <= 0.0
        && material.sheen <= 0.0
        && material.toon_steps == 0
        && material.anisotropy <= 0.0
        && material.iridescence <= 0.0;
    if material.double_sided {
        if plain && no_coat {
            PipelineKind::OpaquePlainNoCoatDouble
        } else if plain {
            PipelineKind::OpaquePlainDouble
        } else {
            PipelineKind::OpaqueDouble
        }
    } else if mirrored {
        if plain && no_coat {
            PipelineKind::OpaquePlainNoCoatFront
        } else if plain {
            PipelineKind::OpaquePlainFront
        } else {
            PipelineKind::OpaqueFront
        }
    } else if plain && no_coat {
        PipelineKind::OpaquePlainNoCoatBack
    } else if plain {
        PipelineKind::OpaquePlainBack
    } else {
        PipelineKind::OpaqueBack
    }
}

fn local_bounds(mesh: &Mesh) -> Option<[Vec3; 2]> {
    if mesh.indices.is_empty() {
        return None;
    }
    let mut low = Vec3::splat(f32::MAX);
    let mut high = Vec3::splat(f32::MIN);
    for &index in &mesh.indices {
        let point = mesh.positions[index as usize];
        low = low.min(point);
        high = high.max(point);
    }
    Some([low, high])
}

fn same_opt_tex(a: &Option<Arc<Texture>>, b: &Option<Arc<Texture>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(ta), Some(tb)) => Arc::ptr_eq(ta, tb),
        _ => false,
    }
}

fn same_material(a: &Material, b: &Material) -> bool {
    same_opt_tex(&a.texture, &b.texture)
        && same_opt_tex(&a.emissive_map, &b.emissive_map)
        && same_opt_tex(&a.normal_map, &b.normal_map)
        && same_opt_tex(&a.roughness_map, &b.roughness_map)
        && same_opt_tex(&a.ao_map, &b.ao_map)
        && a.metalness_from_roughness == b.metalness_from_roughness
        && a.unlit == b.unlit
        && a.blending == b.blending
        && a.color.to_array().map(f32::to_bits) == b.color.to_array().map(f32::to_bits)
        && a.metalness.to_bits() == b.metalness.to_bits()
        && a.roughness.to_bits() == b.roughness.to_bits()
        && a.clearcoat.to_bits() == b.clearcoat.to_bits()
        && a.clearcoat_roughness.to_bits() == b.clearcoat_roughness.to_bits()
        && a.sheen.to_bits() == b.sheen.to_bits()
        && a.sheen_color.to_array().map(f32::to_bits) == b.sheen_color.to_array().map(f32::to_bits)
        && a.sheen_roughness.to_bits() == b.sheen_roughness.to_bits()
        && a.toon_steps == b.toon_steps
        && a.anisotropy.to_bits() == b.anisotropy.to_bits()
        && a.anisotropy_rotation.to_bits() == b.anisotropy_rotation.to_bits()
        && a.iridescence.to_bits() == b.iridescence.to_bits()
        && a.iridescence_ior.to_bits() == b.iridescence_ior.to_bits()
        && a.iridescence_thickness.to_bits() == b.iridescence_thickness.to_bits()
        && a.emissive.to_array().map(f32::to_bits) == b.emissive.to_array().map(f32::to_bits)
        && a.wireframe == b.wireframe
        && a.flat_shading == b.flat_shading
        && a.double_sided == b.double_sided
        && a.alpha_mode == b.alpha_mode
        && a.shadow_catcher.map(f32::to_bits) == b.shadow_catcher.map(f32::to_bits)
        && a.cast_shadow == b.cast_shadow
        && a.receive_shadow == b.receive_shadow
        && a.clip_plane.map(|p| p.to_array().map(f32::to_bits)) == b.clip_plane.map(|p| p.to_array().map(f32::to_bits))
        && a.point_disc == b.point_disc
        && a.depth_test == b.depth_test
        && a.transmission.to_bits() == b.transmission.to_bits()
        && a.ior.to_bits() == b.ior.to_bits()
        && a.thickness.to_bits() == b.thickness.to_bits()
        && a.attenuation_color.to_array().map(f32::to_bits) == b.attenuation_color.to_array().map(f32::to_bits)
        && a.attenuation_distance.to_bits() == b.attenuation_distance.to_bits()
        && a.shader == b.shader
}

fn check_mesh_object(matrix: &Mat4, material: &Material) -> Result<()> {
    check_transform(matrix)?;
    material.check()?;
    if let Some(plane) = material.clip_plane {
        check_clip_plane(plane)?;
    }
    Ok(())
}

fn intern_material(materials: &mut Vec<Material>, material: &Material) -> usize {
    if let Some(index) = materials.iter().position(|existing| same_material(existing, material)) {
        return index;
    }
    let index = materials.len();
    materials.push(material.clone());
    index
}

fn world_triangles(
    mesh: &Mesh,
    matrix: &Mat4,
    material: &Material,
    tint: Vec4,
    eye: Vec3,
    index: usize,
    out: &mut Vec<WorldTriangle>,
) {
    let normal_matrix = Mat3::from_mat4(*matrix).inverse().transpose();
    let mirrored = matrix.determinant() < 0.0;
    let cull_back = !material.double_sided;
    out.reserve(mesh.indices.len() / 3);
    for face in mesh.indices.as_chunks::<3>().0 {
        let order = if mirrored { [face[0], face[2], face[1]] } else { *face };
        let world = order.map(|index| matrix.transform_point3(mesh.positions[index as usize]));
        let cross = (world[1] - world[0]).cross(world[2] - world[0]);
        if cull_back && cross.dot(eye - world[0]) < -1e-6 {
            continue;
        }
        let flat = if material.flat_shading { cross.normalize_or(Vec3::Y) } else { Vec3::Y };
        let centroid = (world[0] + world[1] + world[2]) * (1.0 / 3.0);
        let corners = [0, 1, 2].map(|k| {
            let source = order[k] as usize;
            let normal =
                if material.flat_shading { flat } else { (normal_matrix * mesh.normals[source]).normalize_or(Vec3::Y) };
            vertex(
                world[k],
                normal,
                mesh.uvs.get(source).copied().unwrap_or(Vec2::ZERO),
                mesh.colors.get(source).copied().unwrap_or(Vec4::ONE) * tint,
                CORNERS[k],
            )
        });
        out.push(WorldTriangle { corners, key: centroid.distance_squared(eye), material: index });
    }
}

fn line_triangles(points: &[Vec3], width: f32, matrix: &Mat4, eye: Vec3, index: usize, out: &mut Vec<WorldTriangle>) {
    let world: Vec<Vec3> = points.iter().map(|point| matrix.transform_point3(*point)).collect();
    if world.len() < 2 {
        return;
    }
    let sides = polyline_sides(&world, eye, width * 0.5);
    for (segment, pair) in world.windows(2).enumerate() {
        let (start, end) = (pair[0], pair[1]);
        let (start_side, end_side) = (sides[segment], sides[segment + 1]);
        let quad = [
            line_vertex(start - start_side, eye, Vec2::new(0.0, 0.0)),
            line_vertex(start + start_side, eye, Vec2::new(0.0, 1.0)),
            line_vertex(end + end_side, eye, Vec2::new(1.0, 1.0)),
            line_vertex(end - end_side, eye, Vec2::new(1.0, 0.0)),
        ];
        for corners in [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]] {
            let centroid = (corners[0].world + corners[1].world + corners[2].world) / 3.0;
            out.push(WorldTriangle {
                corners: [0, 1, 2]
                    .map(|k| vertex(corners[k].world, corners[k].normal, corners[k].uv, corners[k].color, CORNERS[k])),
                key: centroid.distance_squared(eye),
                material: index,
            });
        }
    }
}

fn box_corners(min: Vec3, max: Vec3) -> [Vec3; 8] {
    [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ]
}

fn shadow_set(scene: &Scene, boxes: &[BoundBox], stride: u64) -> Result<Option<ShadowSet>> {
    if boxes.is_empty() || !scene.lights.iter().any(shadow::casts) {
        return Ok(None);
    }
    let world_corners =
        || boxes.iter().flat_map(|b| box_corners(b.min, b.max).map(|corner| b.matrix.transform_point3(corner)));
    let (low, high) = world_corners()
        .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(low, high), point| (low.min(point), high.max(point)));
    let center = (low + high) / 2.0;
    let radius = world_corners().map(|point| point.distance_squared(center)).fold(0.0f32, f32::max).sqrt().max(1e-3);
    let plans = shadow::plan(&scene.lights, center, radius)?;
    let layer_count: usize = plans.iter().map(|plan| plan.view_projections.len()).sum();
    let casters: Vec<&BoundBox> = boxes.iter().filter(|b| b.caster).collect();
    let mut bytes = vec![0u8; layer_count * stride as usize];
    let mut lights = Vec::new();
    let mut layers = Vec::with_capacity(layer_count);
    for (light_index, light) in scene.lights.iter().enumerate() {
        if !shadow::casts(light) {
            continue;
        }
        let plan = &plans[lights.len()];
        let first = layers.len();
        for (face, &view_projection) in plan.view_projections.iter().enumerate() {
            layers.push(ShadowLayer {
                view_projection,
                size: plan.size as u32,
                texel: plan.texel,
                depth_bias: plan.depth_bias,
                bounds: texel_bounds(
                    view_projection,
                    plan.depth_bias,
                    &casters,
                    plan.size as f32,
                    plan.softness,
                    plan.shadow_radius,
                ),
            });
            let at = (first + face) * stride as usize;
            bytes[at..at + SHADOW_LAYER_BYTES as usize]
                .copy_from_slice(bytemuck::cast_slice(&view_projection.to_cols_array()));
        }
        lights.push(ShadowLight {
            light: light_index,
            first,
            size: plan.size as f32,
            softness: plan.softness,
            strength: plan.strength,
            radius: plan.shadow_radius,
        });
    }
    let size = layers.iter().map(|layer| layer.size).max().unwrap_or(1).next_power_of_two();
    Ok(Some(ShadowSet { lights, layers, size, bytes }))
}

fn texel_bounds(
    view_projection: Mat4,
    depth_bias: DepthBias,
    casters: &[&BoundBox],
    size: f32,
    softness: f32,
    shadow_radius: f32,
) -> [f32; 4] {
    let mut min_u = size;
    let mut min_v = size;
    let mut max_u = 0.0f32;
    let mut max_v = 0.0f32;
    let mut in_front = true;
    let perspective = depth_bias != DepthBias::Orthographic;
    for b in casters {
        let mvp = view_projection * b.matrix;
        for corner in box_corners(b.min, b.max) {
            let clip = mvp * corner.extend(1.0);
            if perspective && clip.w <= 0.0 {
                in_front = false;
                continue;
            }
            let ndc = if perspective { clip.truncate() / clip.w } else { clip.truncate() };
            let u = (ndc.x * 0.5 + 0.5) * size;
            let v = (0.5 - ndc.y * 0.5) * size;
            min_u = min_u.min(u);
            min_v = min_v.min(v);
            max_u = max_u.max(u);
            max_v = max_v.max(v);
        }
    }
    if !in_front {
        return [0.0, 0.0, size, size];
    }
    let pad = 2.5 * softness.max(1.0) + if shadow_radius > 0.0 { shadow::pcss_max_radius(size) } else { 0.0 };
    [(min_u - pad).max(0.0), (min_v - pad).max(0.0), (max_u + pad).min(size), (max_v + pad).min(size)]
}

struct BloomTaps {
    center_weight: f32,
    max_delta: f32,
    tap_count: u32,
    pairs: [f32; 32],
}

fn bloom_taps(radius_px: f32) -> BloomTaps {
    let mut pairs = [0.0f32; 32];
    if radius_px <= 0.0 {
        return BloomTaps { center_weight: 1.0, max_delta: 0.0, tap_count: 0, pairs };
    }
    if radius_px <= BLOOM_TAPS as f32 {
        let n = (radius_px.ceil() as usize).clamp(1, BLOOM_TAPS as usize);
        let mut raw = [0.0f32; BLOOM_TAPS as usize + 1];
        let mut total = 0.0f32;
        for (k, slot) in raw.iter_mut().take(n + 1).enumerate() {
            let x = k as f32 / radius_px;
            *slot = (-4.5 * x * x).exp();
            total += if k == 0 { *slot } else { *slot * 2.0 };
        }
        let inv_total = 1.0 / total;
        let center_weight = raw[0] * inv_total;
        let tap_count = n.div_ceil(2);
        let mut max_delta = 0.0f32;
        for j in 0..tap_count {
            let i1 = 2 * j + 1;
            let i2 = 2 * j + 2;
            let w1 = raw[i1] * inv_total;
            let w2 = if i2 <= n { raw[i2] * inv_total } else { 0.0 };
            let weight = w1 + w2;
            let delta = if weight > 0.0 { (i1 as f32 * w1 + i2 as f32 * w2) / weight } else { i1 as f32 };
            pairs[j * 2] = delta;
            pairs[j * 2 + 1] = weight;
            max_delta = max_delta.max(delta);
        }
        return BloomTaps { center_weight, max_delta, tap_count: tap_count as u32, pairs };
    }
    let step = radius_px / BLOOM_TAPS as f32;
    let weights = bloom_weights();
    let center_weight = weights[BLOOM_TAPS as usize];
    for tap in 1..=BLOOM_TAPS as usize {
        pairs[(tap - 1) * 2] = tap as f32 * step;
        pairs[(tap - 1) * 2 + 1] = weights[BLOOM_TAPS as usize + tap];
    }
    BloomTaps { center_weight, max_delta: BLOOM_TAPS as f32 * step, tap_count: BLOOM_TAPS as u32, pairs }
}

fn down_bright_uniform(
    exposure: f32,
    threshold: f32,
    rad_size: (u32, u32),
    glow_size: (u32, u32),
) -> [u8; DOWN_BRIGHT_BYTES] {
    let mut out = [0u8; DOWN_BRIGHT_BYTES];
    let mut w = SliceBytes::new(&mut out);
    w.f32s(&[exposure, threshold, 1.0 / rad_size.0 as f32, 1.0 / rad_size.1 as f32]);
    w.u32s(&[glow_size.0, glow_size.1, 0, 0]);
    out
}

fn bloom_bright_uniform(exposure: f32, threshold: f32, factor: u32, glow_scale: u32) -> [u8; BLOOM_BYTES] {
    let mut out = [0u8; BLOOM_BYTES];
    let mut w = SliceBytes::new(&mut out);
    w.f32s(&[exposure, threshold, 0.0, 0.0]);
    w.f32s(&[0.0; 4]);
    w.u32s(&[factor, 0, glow_scale, 0]);
    out
}

fn bloom_blur_uniform(
    exposure: f32,
    threshold: f32,
    glow_size: (u32, u32),
    horizontal: bool,
    factor: u32,
    glow_scale: u32,
    taps: &BloomTaps,
) -> [u8; BLOOM_BYTES] {
    let mut out = [0u8; BLOOM_BYTES];
    let mut w = SliceBytes::new(&mut out);
    let (flimit, inv_limit, dir_u, dir_v) = if horizontal {
        let l = glow_size.0 as f32;
        (l, 1.0 / l, 1.0 / l, 0.0)
    } else {
        let l = glow_size.1 as f32;
        (l, 1.0 / l, 0.0, 1.0 / l)
    };
    w.f32s(&[exposure, threshold, taps.center_weight, taps.max_delta]);
    w.f32s(&[dir_u, dir_v, flimit, inv_limit]);
    w.u32s(&[factor, u32::from(horizontal), glow_scale, taps.tap_count]);
    w.f32s(&taps.pairs);
    out
}

struct SliceBytes<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> SliceBytes<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn f32s(&mut self, values: &[f32]) {
        let bytes = bytemuck::cast_slice(values);
        self.buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        self.pos += bytes.len();
    }

    fn u32s(&mut self, values: &[u32]) {
        let bytes = bytemuck::cast_slice(values);
        self.buf[self.pos..self.pos + bytes.len()].copy_from_slice(bytes);
        self.pos += bytes.len();
    }

    fn vec4(&mut self, value: Vec4) {
        self.f32s(&value.to_array());
    }

    fn mat4(&mut self, value: &Mat4) {
        self.f32s(&value.to_cols_array());
    }
}

fn uv_xform(texture: Option<&Arc<Texture>>) -> [f32; 4] {
    match texture {
        Some(t) if t.rotation != 0.0 || t.offset != Vec2::ZERO => {
            let (s, c) = t.rotation.sin_cos();
            [t.offset.x, t.offset.y, c, s]
        }
        _ => [0.0, 0.0, 1.0, 0.0],
    }
}

fn push_draw(bytes: &mut Vec<u8>, material: &Material, matrix: &Mat4, mirrored: bool, alignment: u64) {
    let start = bytes.len();
    let stride = alignment as usize;
    bytes.resize(start + stride, 0);
    let mut draw = SliceBytes::new(&mut bytes[start..start + stride]);
    draw.mat4(matrix);
    draw.mat4(&Mat4::from_mat3(Mat3::from_mat4(*matrix).inverse().transpose()));
    draw.vec4(material.color);
    draw.vec4(material.emissive.extend(material.sheen_roughness));
    let (mode, cutoff) = match material.alpha_mode {
        AlphaMode::Auto | AlphaMode::Blend => (0, 0.0),
        AlphaMode::Opaque => (1, 0.0),
        AlphaMode::Mask { cutoff } => (2, cutoff),
    };
    draw.f32s(&[material.metalness, material.roughness, cutoff, material.shadow_catcher.unwrap_or(0.0)]);
    let ao_repeat = material.ao_map.as_ref().map_or(Vec2::ONE, |t| t.repeat);
    draw.f32s(&[material.clearcoat, material.clearcoat_roughness, ao_repeat.x, ao_repeat.y]);
    draw.vec4(material.sheen_color.extend(material.sheen));
    draw.vec4(Vec4::new(material.iridescence, material.iridescence_ior, material.iridescence_thickness, 0.0));
    let albedo_repeat = material.texture.as_ref().map_or(Vec2::ONE, |t| t.repeat);
    let emissive_repeat = material.emissive_map.as_ref().map_or(Vec2::ONE, |t| t.repeat);
    let normal_repeat = material.normal_map.as_ref().map_or(Vec2::ONE, |t| t.repeat);
    let rough_repeat = material.roughness_map.as_ref().map_or(Vec2::ONE, |t| t.repeat);
    draw.f32s(&[albedo_repeat.x, albedo_repeat.y, emissive_repeat.x, emissive_repeat.y]);
    draw.f32s(&[normal_repeat.x, normal_repeat.y, rough_repeat.x, rough_repeat.y]);
    draw.f32s(&uv_xform(material.texture.as_ref()));
    draw.f32s(&uv_xform(material.emissive_map.as_ref()));
    draw.f32s(&uv_xform(material.normal_map.as_ref()));
    draw.f32s(&uv_xform(material.roughness_map.as_ref()));
    draw.f32s(&uv_xform(material.ao_map.as_ref()));
    let bits = u32::from(material.texture.is_some())
        | (u32::from(mirrored) << 1)
        | (u32::from(!material.receive_shadow) << 2)
        | (u32::from(material.shadow_catcher.is_some()) << 3)
        | (u32::from(material.unlit) << 4)
        | (u32::from(material.emissive_map.is_some()) << 5)
        | (u32::from(material.normal_map.is_some()) << 6)
        | (u32::from(material.roughness_map.is_some()) << 7)
        | (u32::from(material.metalness_from_roughness) << 8)
        | (u32::from(material.ao_map.is_some()) << 9)
        | (u32::from(material.clip_plane.is_some()) << 10)
        | (u32::from(material.point_disc) << 11)
        | ((material.toon_steps & 31) << 12);
    draw.u32s(&[mode, u32::from(material.wireframe), u32::from(material.double_sided), bits]);
    draw.vec4(material.clip_plane.map_or(Vec4::ZERO, |plane| plane / plane.truncate().length()));
    draw.f32s(&[
        material.transmission,
        material.ior,
        material.thickness,
        attenuation_ratio(material.attenuation_distance),
    ]);
    draw.f32s(&[material.attenuation_color.x, material.attenuation_color.y, material.attenuation_color.z, 0.0]);
    let (aniso_sin, aniso_cos) =
        if material.anisotropy > 0.0 { material.anisotropy_rotation.sin_cos() } else { (0.0, 1.0) };
    draw.f32s(&[material.anisotropy, aniso_cos, aniso_sin, 0.0]);
}

fn frame_uniform_with(
    scene: &Scene,
    view_projection: Mat4,
    eye: Vec3,
    reflect_clip: Vec4,
    shadows: Option<&ShadowSet>,
) -> Result<([u8; FRAME_BYTES], usize)> {
    let direct = scene.lights.iter().filter(|light| light.kind != LightKind::Ambient).count();
    if direct > MAX_LIGHTS {
        return Err(Error::new(format!(
            "Scene3D: the GPU renderer takes up to {MAX_LIGHTS} lights, the scene has {direct}"
        )));
    }
    let mut out = [0u8; FRAME_BYTES];
    let mut ambient = Vec3::ZERO;
    let mut count = 0u32;
    let mut lights = SliceBytes::new(&mut out[LIGHTS_OFFSET..]);
    for (index, light) in scene.lights.iter().enumerate() {
        let radiance = light.color * light.intensity;
        let shadow = shadows.and_then(|set| set.lights.iter().find(|entry| entry.light == index));
        let (slot, radius) = match shadow {
            Some(entry) => ([entry.first as f32, entry.size, entry.softness, entry.strength], entry.radius),
            None => ([-1.0, 0.0, 0.0, 0.0], 0.0),
        };
        match light.kind {
            LightKind::Ambient => {
                ambient += radiance;
                continue;
            }
            LightKind::Hemisphere { ground_color } => {
                lights.f32s(&[2.0, 0.0, 0.0, 0.0]);
                lights.vec4((light.position - light.target).normalize_or(Vec3::Y).extend(0.0));
                lights.vec4(radiance.extend(0.0));
                lights.vec4((ground_color * light.intensity).extend(0.0));
                lights.f32s(&[0.0; 4]);
                lights.f32s(&slot);
            }
            LightKind::Directional => {
                lights.f32s(&[0.0, 0.0, radius, 0.0]);
                lights.vec4((light.position - light.target).normalize_or(Vec3::Y).extend(0.0));
                lights.vec4(radiance.extend(0.0));
                lights.f32s(&[0.0; 8]);
                lights.f32s(&slot);
            }
            LightKind::Point => {
                lights.f32s(&[1.0, 0.0, radius, 0.0]);
                lights.vec4(light.position.extend(1.0));
                lights.vec4(radiance.extend(0.0));
                lights.f32s(&[0.0; 8]);
                lights.f32s(&slot);
            }
            LightKind::Spot { cone_degrees } => {
                let cone = cone_degrees.to_radians();
                lights.f32s(&[1.0, 1.0, radius, 0.0]);
                lights.vec4(light.position.extend(1.0));
                lights.vec4(radiance.extend(0.0));
                lights.vec4((light.target - light.position).normalize_or(Vec3::NEG_Y).extend(0.0));
                lights.f32s(&[cone.cos(), (cone * 0.8).cos(), 0.0, 0.0]);
                lights.f32s(&slot);
            }
            LightKind::RectArea { .. } => {
                let (right, up, _, half_width, half_height) = rect_area_basis(light)?;
                lights.f32s(&[3.0, 0.0, 0.0, 0.0]);
                lights.vec4(light.position.extend(1.0));
                lights.vec4(radiance.extend(0.0));
                lights.vec4(right.extend(half_width));
                lights.vec4(up.extend(half_height));
                lights.f32s(&slot);
            }
        }
        count += 1;
    }
    let mut frame = SliceBytes::new(&mut out[..LIGHTS_OFFSET]);
    frame.mat4(&view_projection);
    frame.vec4(eye.extend(0.0));
    frame.vec4(ambient.extend(scene.env_intensity.max(0.0)));
    let sh = scene.env_map.as_ref().map_or_else(|| project(scene.environment), |map| map.sh);
    let inv_pi = 1.0 / std::f32::consts::PI;
    let c1 = 0.429_043 * inv_pi;
    let c2 = 0.511_664 * inv_pi;
    let c3 = 0.743_125 * inv_pi;
    let c4 = 0.886_227 * inv_pi;
    let c5 = 0.247_708 * inv_pi;
    let scaled_sh = [
        c4 * sh[0] - c5 * sh[6],
        2.0 * c2 * sh[1],
        2.0 * c2 * sh[2],
        2.0 * c2 * sh[3],
        2.0 * c1 * sh[4],
        2.0 * c1 * sh[5],
        c3 * sh[6],
        2.0 * c1 * sh[7],
        c1 * sh[8],
    ];
    let (env_sin, env_cos) = scene.env_rotation.sin_cos();
    for (index, coefficient) in scaled_sh.into_iter().enumerate() {
        let w = match index {
            0 => env_cos,
            1 => env_sin,
            _ => 0.0,
        };
        frame.vec4(coefficient.extend(w));
    }
    let (environment, env_level) = match &scene.env_map {
        Some(map) => (4, map.max_level() as u32),
        None => (
            match scene.environment {
                Environment::Studio => 0,
                Environment::Sunset => 1,
                Environment::Night => 2,
                Environment::None => 3,
            },
            0,
        ),
    };
    let layer_count = shadows.map_or(0, |set| set.layers.len()) as u32;
    frame.u32s(&[count, environment, layer_count, env_level]);
    let (fog_color, mode, params) = match scene.fog.filter(Fog::is_active) {
        None => (Vec3::ZERO, 0.0, [0.0; 4]),
        Some(Fog::Linear { near, far, color }) => (color, 1.0, [near, far, 0.0, 0.0]),
        Some(Fog::Exp2 { density, color }) => (color, 2.0, [0.0, 0.0, density, 0.0]),
        Some(Fog::Height { density, base_y, falloff, color }) => (color, 3.0, [density, base_y, falloff, 0.0]),
    };
    frame.vec4(fog_color.extend(mode));
    frame.f32s(&params);
    frame.vec4(reflect_clip);
    if let Some(set) = shadows {
        let mut layers = SliceBytes::new(&mut out[SHADOWS_OFFSET..]);
        let inv_layer_size = 1.0 / set.size as f32;
        for layer in &set.layers {
            let (offset, scale) = match layer.depth_bias {
                DepthBias::Orthographic => (0.0, 0.0),
                DepthBias::Perspective { offset, scale, .. } => (offset, scale),
            };
            layers.mat4(&layer.view_projection);
            layers.f32s(&[layer.texel, inv_layer_size, offset, scale]);
            layers.f32s(&layer.bounds);
        }
    }
    let write_len = (LIGHTS_OFFSET + count as usize * LIGHT_BYTES).next_multiple_of(4);
    Ok((out, write_len))
}

fn ssao_uniform(ssao: Ssao, projection: Mat4, ortho: bool, size: (u32, u32)) -> [u8; SSAO_BYTES] {
    let mut out = [0u8; SSAO_BYTES];
    let mut bytes = SliceBytes::new(&mut out);
    let p00 = projection.col(0).x;
    let p11 = projection.col(1).y;
    let p22 = projection.col(2).z;
    let p32 = projection.col(3).z;
    bytes.f32s(&[p00, p11, p22, p32]);
    bytes.f32s(&[1.0 / p00, 1.0 / p11, 0.0, 0.0]);
    bytes.f32s(&[ssao.radius, ssao.intensity, ssao.bias, if ortho { 1.0 } else { 0.0 }]);
    bytes.u32s(&[size.0, size.1, 0, 0]);
    out
}

fn dof_uniform(dof: Dof, camera: &crate::scene::Camera, viewport_height: f32) -> [u8; DOF_BYTES] {
    let mut out = [0u8; DOF_BYTES];
    let mut w = SliceBytes::new(&mut out);
    let ortho = if camera.ortho_height.is_some() { 1.0 } else { 0.0 };
    w.f32s(&[dof.focus_distance, dof.aperture, dof.max_blur * viewport_height, camera.near]);
    w.f32s(&[camera.far, ortho, 0.0, 0.0]);
    out
}

fn post_uniform(post: &PostFx, size: (u32, u32)) -> [u8; POST_BYTES] {
    let mut out = [0u8; POST_BYTES];
    let mut w = SliceBytes::new(&mut out);
    w.f32s(&[post.vignette, post.chromatic_aberration, post.saturation, post.contrast]);
    w.f32s(&[post.grain]);
    w.u32s(&[post.grain_seed, size.0, size.1]);
    if let Some(lut) = post.lut.as_deref().filter(|_| post.lut_intensity > 0.0) {
        let inv_span = Vec3::ONE / (lut.domain_max - lut.domain_min);
        w.vec4(lut.domain_min.extend(post.lut_intensity));
        w.vec4(inv_span.extend(lut.size as f32));
    } else {
        w.f32s(&[0.0; 8]);
    }
    out
}

fn tone_uniform(scene: &Scene, factor: u32, bloom: Option<f32>, size: (u32, u32)) -> [u8; TONE_BYTES] {
    tone_uniform_with_basis(scene, factor, bloom, size, camera_basis(&scene.camera))
}

fn tone_uniform_with_basis(
    scene: &Scene,
    factor: u32,
    bloom: Option<f32>,
    size: (u32, u32),
    basis: (Vec3, Vec3, Vec3),
) -> [u8; TONE_BYTES] {
    tone_uniform_with_opts(scene, factor, bloom, size, basis, true, 0.0)
}

fn tone_uniform_with_opts(
    scene: &Scene,
    factor: u32,
    bloom: Option<f32>,
    size: (u32, u32),
    (forward, right, up): (Vec3, Vec3, Vec3),
    allow_sky: bool,
    weight: f32,
) -> [u8; TONE_BYTES] {
    let mut out = [0u8; TONE_BYTES];
    let mut tone = SliceBytes::new(&mut out);
    tone.vec4(scene.background.unwrap_or(Vec4::ZERO));
    let mode = match scene.tone_mapping {
        ToneMapping::Aces => 0,
        ToneMapping::Neutral => 1,
        ToneMapping::Linear => 2,
    };
    let sky = allow_sky && scene.background_environment && scene.env_map.is_some();
    let backdrop = if sky { 2 } else { u32::from(scene.background.is_some()) };
    tone.u32s(&[backdrop, factor, mode, u32::from(bloom.is_some())]);
    tone.f32s(&[scene.exposure, bloom.unwrap_or(0.0), weight, 0.0]);
    let half_tangent = (scene.camera.fov_y_degrees.to_radians() * 0.5).tan();
    tone.vec4(forward.extend(half_tangent * size.0 as f32 / size.1 as f32));
    tone.vec4(right.extend(half_tangent));
    tone.vec4(up.extend(if scene.camera.ortho_height.is_some() { 1.0 } else { 0.0 }));
    let (env_sin, env_cos) = scene.sky_rotation().sin_cos();
    tone.vec4(Vec4::new(env_cos, env_sin, scene.env_intensity.max(0.0), scene.sky_level()));
    out
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, PoisonError};

    use glam::{Mat4, Vec3, Vec4};

    use super::GpuRenderer;
    use crate::{Light, LightKind, Material, Object, Scene, primitive};

    fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            if cfg!(target_os = "macos") {
                panic!("a Mac has a Metal adapter");
            }
            return None;
        };
        let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let descriptor = wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() };
        Some(pollster::block_on(adapter.request_device(&descriptor)).expect("the adapter opens a device"))
    }

    fn shadowed_scene(antialias: u32) -> Scene {
        let sun = Light {
            kind: LightKind::Directional,
            position: Vec3::new(2.0, 4.0, 3.0),
            intensity: 2.0,
            ..Light::default()
        };
        let mut scene = Scene {
            shadows: true,
            antialias,
            background: Some(Vec4::new(0.02, 0.03, 0.05, 1.0)),
            lights: vec![sun],
            ..Scene::default()
        };
        scene.camera.position = Vec3::new(0.4, 1.2, 4.6);
        let mesh = |geometry: &str, args: &[f32], matrix: Mat4| Object::Mesh {
            mesh: Arc::new(primitive(geometry, args).expect("a primitive")),
            matrix,
            material: Material::default(),
        };
        scene.objects = vec![
            mesh("sphere", &[0.6], Mat4::IDENTITY),
            mesh("box", &[5.0, 0.1, 5.0], Mat4::from_translation(Vec3::new(0.0, -0.65, 0.0))),
        ];
        scene
    }

    #[test]
    fn frames_reuse_the_shadow_map_and_targets_and_stay_bit_identical() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("a renderer");
        let scene = shadowed_scene(4);
        let held = |key| {
            let lanes = renderer.lanes.lock().unwrap_or_else(PoisonError::into_inner);
            let lane = lanes.front().expect("a lane after a frame");
            let targets = lane.targets.get(&key).cloned().expect("targets after a frame");
            (
                lane.shadow_maps.as_ref().expect("a shadow map after a shadowed frame").array.clone(),
                targets.radiance,
                targets.depth,
            )
        };
        let mut frames = Vec::new();
        let mut outputs = Vec::new();
        let mut first = None;
        for _ in 0..3 {
            let image = renderer.encode_and_submit(&scene, 96, 64).expect("the scene encodes");
            frames.push(image.read(&device, &queue).expect("a readback").rgba);
            outputs.push(image.texture);
            let now = held((192, 128, 4));
            assert_eq!(*first.get_or_insert_with(|| now.clone()), now, "the shadow map and targets are reused");
        }
        assert!(frames.windows(2).all(|pair| pair[0] == pair[1]), "repeated frames are bit-identical");
        assert!(
            frames[0].as_chunks::<4>().0.iter().any(|pixel| pixel[..3] != frames[0][..3]),
            "the frame is not blank"
        );
        assert!(outputs[0] != outputs[1] && outputs[1] != outputs[2], "each frame has its own output texture");
        let image = renderer.encode_and_submit(&scene, 48, 32).expect("a smaller frame encodes");
        assert_eq!(image.read(&device, &queue).expect("a readback").width, 48);
        let resized = held((96, 64, 4));
        let first = first.expect("a first frame");
        assert_eq!(resized.0, first.0, "the shadow map does not depend on the size");
        assert!(resized.1 != first.1, "a new size has its own targets");
        renderer.encode_and_submit(&scene, 96, 64).expect("the first size encodes again");
        assert_eq!(held((192, 128, 4)), first, "going back to a size reuses its targets");
    }

    struct Cached(crate::MeshCache);

    impl crate::Assets for Cached {
        fn model(&mut self, src: &str) -> crate::Result<Arc<Vec<crate::ModelPart>>> {
            Err(crate::Error::new(format!("no model {src}")))
        }

        fn texture(&mut self, src: &str) -> crate::Result<Arc<crate::Texture>> {
            Err(crate::Error::new(format!("no texture {src}")))
        }

        fn mesh(
            &mut self,
            key: crate::MeshKey,
            build: &mut dyn FnMut() -> crate::Result<crate::Mesh>,
        ) -> crate::Result<Arc<crate::Mesh>> {
            self.0.get_or_build(key, build)
        }
    }

    #[test]
    fn frames_of_cached_meshes_upload_their_geometry_once() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("a renderer");
        let mut assets = Cached(crate::MeshCache::new(16));
        let identity = "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]";
        let geometries = |renderer: &GpuRenderer| {
            let cache = renderer.cache.read().unwrap_or_else(PoisonError::into_inner);
            let mut held: Vec<Arc<super::Geometry>> =
                cache.meshes.values().map(|(_, geometry)| geometry.clone()).collect();
            held.sort_unstable_by_key(|geometry| Arc::as_ptr(geometry) as usize);
            held
        };
        let mut seen: Vec<Vec<Arc<super::Geometry>>> = Vec::new();
        for x in [0.0, 0.5, 1.0] {
            let json = format!(
                r#"{{"camera":{{"position":[{x},1,5],"target":[0,0,0],"up":[0,1,0],"fov":45,"near":0.1,"far":100}},"environment":"none","objects":[{{"kind":"mesh","component":"Mesh","geometry":"sphere","args":[0.6],"matrix":{identity}}},{{"kind":"extrude","component":"Text3D","contours":[[0,0,1,0,0,1]],"depth":0.2,"matrix":{identity}}}]}}"#
            );
            let scene = crate::parse_scene(&json, &mut assets).expect("the scene parses");
            renderer.encode_and_submit(&scene, 32, 32).expect("the scene encodes");
            drop(scene);
            seen.push(geometries(&renderer));
        }
        assert_eq!(seen[0].len(), 2);
        let same = |left: &[Arc<super::Geometry>], right: &[Arc<super::Geometry>]| {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| Arc::ptr_eq(left, right))
        };
        assert!(seen.windows(2).all(|pair| same(&pair[0], &pair[1])), "every frame draws the first frame's geometry");
    }

    #[test]
    fn an_encode_while_a_lane_is_busy_draws_into_its_own_shadow_map_and_targets() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("a renderer");
        let scene = shadowed_scene(2);
        renderer.encode_and_submit(&scene, 32, 32).expect("the scene encodes");
        let busy = renderer.lanes.lock().unwrap_or_else(PoisonError::into_inner).pop_front().expect("a lane");
        renderer.encode_and_submit(&scene, 32, 32).expect("the scene encodes beside a busy lane");
        let lanes = renderer.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        let other = lanes.front().expect("a second lane");
        let array = |lane: &super::Lane| lane.shadow_maps.as_ref().map(|maps| maps.array.clone());
        assert!(array(&busy).is_some() && array(other).is_some());
        assert_ne!(array(&busy), array(other), "a busy lane's shadow map is not shared");
        let key = (32, 32, 4);
        assert!(busy.targets[&key].radiance != other.targets[&key].radiance, "a busy lane's targets are not shared");
    }

    #[test]
    fn a_recycled_output_texture_is_drawn_into_again() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("a renderer");
        let scene = shadowed_scene(1);
        let first = renderer.encode_and_submit(&scene, 24, 16).expect("the scene encodes");
        let pixels = first.read(&device, &queue).expect("a readback").rgba;
        renderer.recycle(first.texture.clone());
        let second = renderer.encode_and_submit(&scene, 24, 16).expect("the scene encodes again");
        assert!(second.texture == first.texture, "the recycled texture is reused");
        assert_eq!(second.read(&device, &queue).expect("a readback").rgba, pixels);
        let third = renderer.encode_and_submit(&scene, 24, 16).expect("a third frame encodes");
        assert!(third.texture != first.texture, "a texture in use is not handed out twice");
    }

    enum Corners {
        All,
        Some(Vec<u32>),
    }

    fn corners(mesh: &crate::Mesh) -> Corners {
        let mut used = vec![false; mesh.positions.len()];
        mesh.indices.iter().for_each(|&index| used[index as usize] = true);
        if used.iter().all(|used| *used) {
            return Corners::All;
        }
        Corners::Some((0..used.len() as u32).filter(|&index| used[index as usize]).collect())
    }

    #[test]
    fn shadow_bounds_skip_vertices_no_triangle_uses() {
        let mut mesh = primitive("box", &[1.0, 1.0, 1.0]).expect("a box");
        let far = mesh.positions.len() as u32;
        mesh.positions.push(Vec3::splat(50.0));
        mesh.normals.push(Vec3::Y);
        if !mesh.uvs.is_empty() {
            mesh.uvs.push(glam::Vec2::ZERO);
        }
        let Corners::Some(used) = corners(&mesh) else {
            panic!("the far vertex is unused");
        };
        assert!(!used.contains(&far));
        let full = primitive("box", &[1.0, 1.0, 1.0]).expect("a box");
        assert!(matches!(corners(&full), Corners::All));
        let scene = shadowed_scene(1);
        let by_index: Vec<Vec3> = mesh.indices.iter().map(|&index| mesh.positions[index as usize]).collect();
        let by_corner: Vec<Vec3> = used.iter().map(|&index| mesh.positions[index as usize]).collect();
        let planned = |points: &[Vec3]| {
            let (center, radius) = crate::shadow::scene_bounds(points.iter().copied());
            crate::shadow::plan(&scene.lights, center, radius).expect("a plan").remove(0)
        };
        let (left, right) = (planned(&by_index), planned(&by_corner));
        let [min, max] = super::local_bounds(&mesh).expect("box bounds");
        let streamed =
            super::shadow_set(&scene, &[super::BoundBox { min, max, matrix: Mat4::IDENTITY, caster: true }], 256)
                .expect("a shadow set")
                .expect("a layer")
                .layers
                .remove(0);
        let bits = |matrix: &Mat4, texel: f32| (matrix.to_cols_array().map(f32::to_bits), texel.to_bits());
        assert_eq!(
            bits(&left.view_projections[0], left.texel),
            bits(&right.view_projections[0], right.texel),
            "unique corners give bit-identical shadow bounds"
        );
        assert_eq!(
            bits(&right.view_projections[0], right.texel),
            bits(&streamed.view_projection, streamed.texel),
            "AABB shadow bounds are bit-identical for axis-aligned box"
        );
    }

    #[test]
    fn lane_reuses_uniform_buffers_and_bind_groups_across_frames() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("a renderer");
        let mut scene = shadowed_scene(2);
        scene.bloom = Some(crate::Bloom::default());
        renderer.encode_and_submit(&scene, 64, 64).expect("first frame");
        let first = {
            let lanes = renderer.lanes.lock().unwrap_or_else(PoisonError::into_inner);
            let lane = lanes.front().expect("lane");
            (
                lane.frame_buffer.clone().expect("frame buffer"),
                lane.draw_buffer.as_ref().expect("draw buffer").0.clone(),
                lane.draw_groups.len(),
                lane.bloom_groups.len(),
                lane.tone_groups.len(),
            )
        };
        renderer.encode_and_submit(&scene, 64, 64).expect("second frame");
        let second = {
            let lanes = renderer.lanes.lock().unwrap_or_else(PoisonError::into_inner);
            let lane = lanes.front().expect("lane");
            (
                lane.frame_buffer.clone().expect("frame buffer"),
                lane.draw_buffer.as_ref().expect("draw buffer").0.clone(),
                lane.draw_groups.len(),
                lane.bloom_groups.len(),
                lane.tone_groups.len(),
            )
        };
        assert_eq!(first, second, "persistent buffers and bind groups are reused across frames");
        assert_eq!(first.2, 1, "untextured meshes share one draw bind group");
    }

    #[test]
    fn opaque_fast_path_matches_cpu_for_mirrored_and_double_sided_meshes() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mut scene = shadowed_scene(1);
        let mirrored_box = Object::Mesh {
            mesh: Arc::new(primitive("box", &[0.8, 0.8, 0.8]).expect("box")),
            matrix: Mat4::from_translation(Vec3::new(-1.1, 0.0, 0.0)) * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)),
            material: Material { color: Vec4::new(0.8, 0.3, 0.2, 1.0), ..Material::default() },
        };
        let double_plane = Object::Mesh {
            mesh: Arc::new(primitive("plane", &[0.9, 0.9]).expect("plane")),
            matrix: Mat4::from_translation(Vec3::new(1.1, 0.1, 0.0)) * Mat4::from_rotation_y(std::f32::consts::PI),
            material: Material { color: Vec4::new(0.2, 0.6, 0.9, 1.0), double_sided: true, ..Material::default() },
        };
        scene.objects.push(mirrored_box);
        scene.objects.push(double_plane);
        let cpu = crate::render(&scene, 128, 96, 2).expect("cpu");
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let gpu = renderer.encode_and_submit(&scene, 128, 96).expect("gpu").read(&device, &queue).expect("read");
        let mse: f64 = cpu
            .rgba
            .iter()
            .zip(&gpu.rgba)
            .map(|(&a, &b)| {
                let d = f64::from(a) - f64::from(b);
                d * d
            })
            .sum::<f64>()
            / cpu.rgba.len() as f64;
        let psnr = if mse == 0.0 { 99.0 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
        assert!(psnr >= 45.0, "mirrored and double-sided opaque pipelines match CPU: {psnr:.2} dB");
    }

    #[test]
    fn shadow_catcher_pipeline_and_four_tap_pcf_match_cpu() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mut scene = Scene {
            shadows: true,
            antialias: 1,
            environment: crate::Environment::None,
            background: None,
            lights: vec![Light {
                kind: LightKind::Directional,
                position: Vec3::new(3.0, 6.0, 2.0),
                target: Vec3::ZERO,
                intensity: 2.0,
                ..Light::default()
            }],
            ..Scene::default()
        };
        scene.camera.position = Vec3::new(0.0, 3.5, 5.5);
        scene.camera.target = Vec3::new(0.0, -0.5, 0.0);
        scene.objects = vec![
            Object::Mesh {
                mesh: Arc::new(primitive("plane", &[24.0, 24.0]).expect("plane")),
                matrix: Mat4::from_translation(Vec3::new(0.0, -1.0, 0.0))
                    * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                material: Material {
                    shadow_catcher: Some(0.6),
                    cast_shadow: false,
                    receive_shadow: true,
                    ..Material::default()
                },
            },
            Object::Mesh {
                mesh: Arc::new(primitive("sphere", &[0.6]).expect("sphere")),
                matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0)),
                material: Material { color: Vec4::new(0.7, 0.7, 0.7, 1.0), ..Material::default() },
            },
        ];
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let prepared = renderer.prepare(&scene, (128, 96), 1, 1).expect("prepare");
        assert!(
            prepared.draws.iter().any(|draw| draw.pipeline == super::PipelineKind::ShadowCatcher),
            "shadow catcher routes to dedicated pipeline"
        );
        let cpu = crate::render(&scene, 128, 96, 2).expect("cpu");
        let gpu = renderer.encode_and_submit(&scene, 128, 96).expect("gpu").read(&device, &queue).expect("read");
        let mse: f64 = cpu
            .rgba
            .iter()
            .zip(&gpu.rgba)
            .map(|(&a, &b)| {
                let d = f64::from(a) - f64::from(b);
                d * d
            })
            .sum::<f64>()
            / cpu.rgba.len() as f64;
        let psnr = if mse == 0.0 { 99.0 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
        assert!(psnr >= 45.0, "shadow catcher fast path and 4-tap PCF match CPU: {psnr:.2} dB");
    }

    #[test]
    fn transparent_fast_path_and_material_interning_merge_identical_glass_meshes() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mut scene = shadowed_scene(1);
        let glass = Material {
            color: Vec4::new(0.7, 0.85, 1.0, 0.36),
            metalness: 0.05,
            roughness: 0.1,
            clearcoat: 0.9,
            clearcoat_roughness: 0.06,
            ..Material::default()
        };
        let box_mesh = Arc::new(primitive("roundedBox", &[0.8, 1.4, 0.2, 0.04]).expect("rbox"));
        scene.objects.push(Object::Mesh {
            mesh: box_mesh.clone(),
            matrix: Mat4::from_translation(Vec3::new(-0.9, 0.0, 0.5)) * Mat4::from_rotation_y(0.3),
            material: glass.clone(),
        });
        scene.objects.push(Object::Mesh {
            mesh: box_mesh,
            matrix: Mat4::from_translation(Vec3::new(0.9, 0.0, 0.4)) * Mat4::from_rotation_y(-0.3),
            material: glass,
        });
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let prepared = renderer.prepare(&scene, (128, 96), 1, 1).expect("prepare");
        let glass_draws: Vec<_> =
            prepared.draws.iter().filter(|draw| draw.pipeline == super::PipelineKind::TransparentBack).collect();
        assert_eq!(glass_draws.len(), 1, "identical single-sided glass meshes merge into one draw call");
        let cpu = crate::render(&scene, 128, 96, 2).expect("cpu");
        let gpu = renderer.encode_and_submit(&scene, 128, 96).expect("gpu").read(&device, &queue).expect("read");
        let mse: f64 = cpu
            .rgba
            .iter()
            .zip(&gpu.rgba)
            .map(|(&a, &b)| {
                let d = f64::from(a) - f64::from(b);
                d * d
            })
            .sum::<f64>()
            / cpu.rgba.len() as f64;
        let psnr = if mse == 0.0 { 99.0 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
        assert!(psnr >= 45.0, "merged single-sided clearcoat glass matches CPU: {psnr:.2} dB");
    }

    #[test]
    fn half_float_conversion_rounds_to_nearest_even_and_saturates() {
        let half = super::to_f16;
        assert_eq!(half(0.0), 0x0000);
        assert_eq!(half(-0.0), 0x8000);
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(-2.0), 0xc000);
        assert_eq!(half(65504.0), 0x7bff);
        assert_eq!(half(65520.0), 0x7c00, "the rounding boundary above the largest half float is infinity");
        assert_eq!(half(1.0 + 2.0f32.powi(-12)), 0x3c00, "below half an ulp stays");
        assert_eq!(half(1.0 + 2.0f32.powi(-11)), 0x3c00, "a tie rounds to the even mantissa");
        assert_eq!(half(1.0 + 2.0f32.powi(-11) + 2.0f32.powi(-20)), 0x3c01, "above the tie rounds up");
        assert_eq!(half(2.0f32.powi(-14)), 0x0400, "the smallest normal");
        assert_eq!(half(2.0f32.powi(-24)), 0x0001, "the smallest subnormal");
        assert_eq!(half(2.0f32.powi(-25)), 0x0000, "half the smallest subnormal is a tie to zero");
        assert_eq!(half(5.0 * 2.0f32.powi(-26)), 0x0001);
        assert_eq!(half(3.0 * 2.0f32.powi(-25)), 0x0002, "1.5 subnormals tie to the even one");
        assert_eq!(half(65519.0), 0x7bff, "below 65520 it stays the largest finite");
        assert_eq!(half(65521.0), 0x7c00, "above 65520 it is infinity");
        assert_eq!(half(2.0f32.powi(-14) - 2.0f32.powi(-26)), 0x0400, "a subnormal carry becomes the smallest normal");
    }

    #[test]
    fn bloom_taps_pairs_sub_radius_and_falls_back_above_max_taps() {
        for (radius_px, max_taps) in [(0.0f32, 0u32), (6.0, 3), (13.5, 7), (16.0, 8), (32.0, 16)] {
            let taps = super::bloom_taps(radius_px);
            assert_eq!(taps.tap_count, max_taps, "tap count for radius {radius_px}");
            let mut sum = taps.center_weight;
            for i in 0..taps.tap_count as usize {
                sum += 2.0 * taps.pairs[i * 2 + 1];
            }
            assert!((sum - 1.0).abs() < 1e-5, "weights sum to 1.0 for radius {radius_px}: {sum}");
        }
    }

    #[test]
    fn cold_cache_miss_still_rejects_non_finite_line() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let mut scene = shadowed_scene(1);
        scene.objects.push(Object::Line {
            points: vec![Vec3::ZERO, Vec3::new(f32::NAN, 1.0, 0.0)],
            width: 0.05,
            color: Vec4::ONE,
            matrix: Mat4::IDENTITY,
        });
        assert!(renderer.encode_and_submit(&scene, 32, 32).is_err(), "cold cache miss must reject NaN line");
    }

    #[test]
    fn bounds_cache_prunes_dead_shadow_catcher_meshes_independently() {
        let mut cache = super::Cache::default();
        for _ in 0..=super::FIRST_PRUNE {
            let mesh = Arc::new(primitive("plane", &[4.0, 4.0]).expect("plane"));
            assert!(cache.mesh_bounds(&mesh).is_some());
        }
        cache.maybe_prune();
        assert!(cache.bounds.is_empty(), "dead catcher bounds should prune even with zero cached meshes");
    }

    #[test]
    fn opaque_shadow_catcher_with_zero_color_alpha_still_renders_shadow() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mut scene = Scene {
            shadows: true,
            antialias: 1,
            environment: crate::Environment::None,
            background: None,
            lights: vec![Light {
                kind: LightKind::Directional,
                position: Vec3::new(2.0, 6.0, 1.0),
                target: Vec3::ZERO,
                intensity: 2.0,
                ..Light::default()
            }],
            ..Scene::default()
        };
        scene.camera.position = Vec3::new(0.0, 4.0, 0.01);
        scene.camera.target = Vec3::ZERO;
        scene.objects = vec![
            Object::Mesh {
                mesh: Arc::new(primitive("plane", &[10.0, 10.0]).expect("plane")),
                matrix: Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0))
                    * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                material: Material {
                    color: Vec4::new(1.0, 1.0, 1.0, 0.0),
                    alpha_mode: crate::AlphaMode::Opaque,
                    shadow_catcher: Some(0.7),
                    cast_shadow: false,
                    receive_shadow: true,
                    ..Material::default()
                },
            },
            Object::Mesh {
                mesh: Arc::new(primitive("sphere", &[0.6]).expect("sphere")),
                matrix: Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)),
                material: Material::default(),
            },
        ];
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let gpu = renderer.encode_and_submit(&scene, 96, 96).expect("gpu").read(&device, &queue).expect("read");
        let max_shadow_alpha = gpu
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] == 0 && px[1] == 0 && px[2] == 0 && px[3] < 250)
            .map(|px| px[3])
            .max()
            .unwrap_or(0);
        assert!(
            max_shadow_alpha > 100,
            "Opaque shadow catcher with color.w=0 must still darken shadow: {max_shadow_alpha}"
        );
    }

    #[test]
    fn opaque_line_uses_opaque_double_pipeline() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mut scene = shadowed_scene(1);
        scene.objects = vec![Object::Line {
            points: vec![Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)],
            width: 0.1,
            color: Vec4::new(1.0, 0.5, 0.2, 1.0),
            matrix: Mat4::IDENTITY,
        }];
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let prepared = renderer.prepare(&scene, (64, 64), 1, 1).expect("prepare");
        assert_eq!(prepared.draws.len(), 1);
        assert_eq!(prepared.draws[0].pipeline, super::PipelineKind::OpaqueDouble);
    }

    #[test]
    fn opaque_plain_meshes_use_compact_pipeline_and_sort_front_to_back() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mut scene = shadowed_scene(1);
        let far_mesh = Arc::new(primitive("sphere", &[0.4]).expect("sphere"));
        let near_mesh = Arc::new(primitive("box", &[0.4, 0.4, 0.4]).expect("box"));
        let coat_mesh = Arc::new(primitive("box", &[0.3, 0.3, 0.3]).expect("box"));
        let mat = Material { color: Vec4::new(0.8, 0.4, 0.2, 1.0), roughness: 0.4, ..Material::default() };
        let coat_mat = Material { clearcoat: 0.8, ..mat.clone() };
        let irid_mesh = Arc::new(primitive("box", &[0.3, 0.3, 0.3]).expect("box"));
        let irid_mat = Material { iridescence: 0.7, ..mat.clone() };
        scene.objects = vec![
            Object::Mesh {
                mesh: far_mesh,
                matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, -3.0)),
                material: mat.clone(),
            },
            Object::Mesh { mesh: near_mesh, matrix: Mat4::from_translation(Vec3::new(0.0, 0.0, 1.5)), material: mat },
            Object::Mesh {
                mesh: coat_mesh,
                matrix: Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)),
                material: coat_mat,
            },
            Object::Mesh {
                mesh: irid_mesh,
                matrix: Mat4::from_translation(Vec3::new(-1.0, 0.0, 0.0)),
                material: irid_mat,
            },
        ];
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        let prepared = renderer.prepare(&scene, (128, 96), 1, 1).expect("prepare");
        assert_eq!(prepared.draws.len(), 4);
        assert_eq!(prepared.draws[0].pipeline, super::PipelineKind::OpaquePlainNoCoatBack);
        assert_eq!(prepared.draws[1].pipeline, super::PipelineKind::OpaquePlainNoCoatBack);
        assert_eq!(prepared.draws[2].pipeline, super::PipelineKind::OpaquePlainBack);
        assert_eq!(prepared.draws[3].pipeline, super::PipelineKind::OpaquePlainBack);
        assert!(prepared.draws[0].camera_dist_sq <= prepared.draws[1].camera_dist_sq);
    }

    #[test]
    fn rg11b10_glow_and_fused_downsample_bright_match_cpu_at_antialias_4() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            return;
        };
        let features = adapter.features() & wgpu::Features::RG11B10UFLOAT_RENDERABLE;
        let limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: features,
            required_limits: limits,
            ..Default::default()
        }))
        .expect("device");
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        assert!(renderer.down_bright.is_some());
        if features.contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE) {
            assert_eq!(renderer.glow_format, wgpu::TextureFormat::Rg11b10Ufloat);
        }
        let mut scene = shadowed_scene(4);
        scene.bloom = Some(crate::Bloom { threshold: 0.8, intensity: 0.45, radius: 0.025 });
        let emissive = Material {
            color: Vec4::new(1.0, 0.9, 0.6, 1.0),
            emissive: Vec3::new(2.5, 1.8, 0.8),
            roughness: 0.2,
            ..Material::default()
        };
        scene.objects.push(Object::Mesh {
            mesh: Arc::new(primitive("sphere", &[0.35]).expect("sphere")),
            matrix: Mat4::from_translation(Vec3::new(0.6, 0.4, 0.4)),
            material: emissive,
        });
        let cpu = crate::render(&scene, 512, 512, 4).expect("cpu");
        let gpu_a = renderer.encode_and_submit(&scene, 512, 512).expect("gpu a").read(&device, &queue).expect("read a");
        let gpu_b = renderer.encode_and_submit(&scene, 512, 512).expect("gpu b").read(&device, &queue).expect("read b");
        assert_eq!(gpu_a.rgba, gpu_b.rgba);
        let mse: f64 = cpu
            .rgba
            .iter()
            .zip(&gpu_a.rgba)
            .map(|(&a, &b)| {
                let d = f64::from(a) - f64::from(b);
                d * d
            })
            .sum::<f64>()
            / cpu.rgba.len() as f64;
        let psnr = if mse == 0.0 { 99.0 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() };
        assert!(psnr >= 37.0, "aa4 bloom + rg11b10 + fused downsample matches CPU: {psnr:.2} dB");
    }

    #[test]
    fn extreme_hdr_blue_emissive_stays_finite_with_rg11b10_glow() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            return;
        };
        let features = adapter.features() & wgpu::Features::RG11B10UFLOAT_RENDERABLE;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: features,
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .expect("device");
        let renderer = GpuRenderer::new(&device, &queue).expect("renderer");
        for antialias in [2u32, 4] {
            let mut scene = shadowed_scene(antialias);
            scene.environment = crate::Environment::None;
            scene.background = Some(Vec4::new(0.0, 0.0, 0.0, 1.0));
            scene.lights.clear();
            scene.bloom = Some(crate::Bloom { threshold: 1.0, intensity: 0.6, radius: 0.04 });
            let blue_sun = Material {
                color: Vec4::new(0.0, 0.0, 0.0, 1.0),
                emissive: Vec3::new(0.0, 0.0, 100_000.0),
                roughness: 1.0,
                ..Material::default()
            };
            scene.objects = vec![Object::Mesh {
                mesh: Arc::new(primitive("sphere", &[0.5]).expect("sphere")),
                matrix: Mat4::IDENTITY,
                material: blue_sun,
            }];
            let img = renderer.encode_and_submit(&scene, 512, 512).expect("gpu").read(&device, &queue).expect("read");
            let bright_blue = img.rgba.as_chunks::<4>().0.iter().filter(|p| p[2] > 200).count();
            let halo_blue = img.rgba.as_chunks::<4>().0.iter().filter(|p| p[2] > 10 && p[2] < 240).count();
            let center_b = img.rgba[(256 * 512 + 256) * 4 + 2];
            assert!(
                bright_blue > 5000 && halo_blue > 500 && center_b > 200,
                "aa={antialias} blue bloom halo corrupted: bright={bright_blue}, halo={halo_blue}, center_b={center_b}"
            );
        }
    }

    #[test]
    fn draw_groups_cache_never_exceeds_hard_cap_with_live_textures() {
        let Some((device, queue)) = device() else {
            return;
        };
        let renderer = GpuRenderer::new(&device, &queue).expect("a renderer");
        let plane = Arc::new(primitive("plane", &[0.2, 0.2]).expect("plane"));
        let textures: Vec<Arc<crate::Texture>> = (0..140u8)
            .map(|i| Arc::new(crate::Texture::from_srgb_rgba8(1, 1, &[i, 255 - i, 128, 255]).expect("tex")))
            .collect();
        let mut scene = Scene { environment: crate::Environment::None, antialias: 1, ..Scene::default() };
        scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
        scene.objects = textures
            .iter()
            .enumerate()
            .map(|(i, tex)| {
                let mat = Material { texture: Some(tex.clone()), unlit: true, ..Material::default() };
                Object::Mesh {
                    mesh: plane.clone(),
                    matrix: Mat4::from_translation(Vec3::new(
                        (i % 14) as f32 * 0.2 - 1.3,
                        (i / 14) as f32 * 0.2 - 1.0,
                        0.0,
                    )),
                    material: mat,
                }
            })
            .collect();
        renderer.encode_and_submit(&scene, 64, 64).expect("renders");
        let lanes = renderer.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        let lane = lanes.front().expect("lane");
        assert!(lane.draw_groups.len() <= 128, "draw_groups exceeded hard cap: {}", lane.draw_groups.len());
    }
}
