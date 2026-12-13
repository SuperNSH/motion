use std::{
    borrow::Cow,
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError, Weak, mpsc},
};

use rustc_hash::FxHashMap;

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::error::{Error, Result};
use crate::render::{BLOOM_TAPS, Image, MAX_SIDE, bloom_weights, camera_up, face_normal, line_vertex, polyline_sides};
use crate::scene::{
    AlphaMode, Environment, Fog, LightKind, Material, Mesh, Object, Scene, Texture, TextureFilter, TextureWrap,
    ToneMapping, check_transform, linear_to_srgb,
};
use crate::shade::project;

const SHADOW_SIZE: u32 = 2048;
const MAX_LIGHTS: usize = 32;
const RADIANCE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const GLOW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OUTPUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const VERTEX_FLOATS: usize = 15;
const DRAW_BYTES: u64 = 192;
const FRAME_BYTES: usize = 64 * 2 + 16 * 2 + 16 * 9 + 16 * 4 + 80 * MAX_LIGHTS;
const MAX_TARGETS: usize = 8;
const MAX_LANES: usize = 16;
const MAX_POOLED_OUTPUTS: usize = 16;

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
            label: Some("nsh-motion-3d readback"),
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
    bloom_layout: wgpu::BindGroupLayout,
    bright_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    scene_module: wgpu::ShaderModule,
    scene_layout: wgpu::PipelineLayout,
    tone_pipeline: wgpu::RenderPipeline,
    shadow_sampler: wgpu::Sampler,
    white: wgpu::TextureView,
    unshadowed: wgpu::TextureView,
    no_glow: wgpu::TextureView,
    cache: Mutex<Cache>,
    encoding: Mutex<()>,
    lanes: Mutex<VecDeque<Lane>>,
    outputs: Mutex<Vec<wgpu::Texture>>,
}

#[derive(Default)]
struct Cache {
    meshes: FxHashMap<(usize, Shape), (Weak<Mesh>, Arc<Geometry>)>,
    textures: FxHashMap<usize, (Weak<Texture>, wgpu::TextureView)>,
    samplers: FxHashMap<(TextureWrap, TextureWrap, TextureFilter), wgpu::Sampler>,
    pipelines: FxHashMap<(u32, bool), wgpu::RenderPipeline>,
}

#[derive(Default)]
struct Lane {
    shadow_map: Option<wgpu::TextureView>,
    targets: FxHashMap<(u32, u32, u32), Targets>,
    glows: FxHashMap<(u32, u32), [wgpu::TextureView; 2]>,
}

#[derive(Clone)]
struct Targets {
    radiance: wgpu::TextureView,
    multisampled: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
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
    corners: Corners,
}

enum Corners {
    All,
    Some(Vec<u32>),
}

struct Pending {
    geometry: Arc<Geometry>,
    range: std::ops::Range<u32>,
    material: Material,
    matrix: Mat4,
    transparent: bool,
    casts_shadow: bool,
}

struct DrawCall {
    geometry: Arc<Geometry>,
    range: std::ops::Range<u32>,
    group: wgpu::BindGroup,
    transparent: bool,
    casts_shadow: bool,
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
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh-motion-3d frame"),
            entries: &[
                entry(0, both, uniform(false)),
                entry(
                    1,
                    fragment,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, fragment, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            ],
        });
        let shadow_frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh-motion-3d shadow frame"),
            entries: &[entry(0, wgpu::ShaderStages::VERTEX, uniform(false))],
        });
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh-motion-3d draw"),
            entries: &[
                entry(0, both, uniform(true)),
                entry(
                    1,
                    fragment,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, fragment, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let unfiltered = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let tone_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh-motion-3d tone"),
            entries: &[
                entry(0, fragment, uniform(false)),
                entry(1, fragment, unfiltered),
                entry(2, fragment, unfiltered),
            ],
        });
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh-motion-3d bloom"),
            entries: &[entry(0, fragment, uniform(false)), entry(1, fragment, unfiltered)],
        });
        let scene_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh-motion-3d scene"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("scene.wgsl"))),
        });
        let tone_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh-motion-3d tone"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("tone.wgsl"))),
        });
        let bloom_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh-motion-3d bloom"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("bloom.wgsl"))),
        });
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            let groups: Vec<Option<&wgpu::BindGroupLayout>> = groups.iter().copied().map(Some).collect();
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("nsh-motion-3d"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            })
        };
        let scene_layout = layout(&[&frame_layout, &draw_layout]);
        let shadow_layout = layout(&[&shadow_frame_layout, &draw_layout]);
        let tone_pipeline_layout = layout(&[&tone_layout]);
        let bloom_pipeline_layout = layout(&[&bloom_layout]);
        let bloom_pipeline = |entry_point: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("nsh-motion-3d bloom"),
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
                        format: GLOW,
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
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nsh-motion-3d shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &scene_module,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(vertex_layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let tone_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nsh-motion-3d tone"),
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
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nsh-motion-3d shadow"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("nsh-motion-3d white"),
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
        let no_glow = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("nsh-motion-3d no glow"),
                size: extent(1, 1),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GLOW,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[0; 16],
        );
        Self {
            device: device.clone(),
            queue: queue.clone(),
            frame_layout,
            shadow_frame_layout,
            draw_layout,
            tone_layout,
            bloom_layout,
            bright_pipeline,
            blur_pipeline,
            shadow_pipeline,
            scene_module,
            scene_layout,
            tone_pipeline,
            shadow_sampler,
            white: white.create_view(&Default::default()),
            unshadowed: depth_target(device, "nsh-motion-3d unshadowed", 1, 1, 1, true),
            no_glow: no_glow.create_view(&Default::default()),
            cache: Mutex::new(Cache::default()),
            encoding: Mutex::new(()),
            lanes: Mutex::new(VecDeque::new()),
            outputs: Mutex::new(Vec::new()),
        }
    }

    pub fn encode_and_submit(&self, scene: &Scene, width: u32, height: u32) -> Result<GpuImage> {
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
        // why: two encodes at once gave one scene a 1-LSB different pixel at startup (bench three3d at --concurrency 4).
        let _encoding = self.encoding.lock().unwrap_or_else(PoisonError::into_inner);
        self.cache().prune();
        let mut lane = self.lanes.lock().unwrap_or_else(PoisonError::into_inner).pop_front().unwrap_or_default();
        let encoded = self.encode_with(scene, (width, height), samples, factor, &mut lane);
        let image = encoded.map(|(image, commands)| {
            self.queue.submit([commands]);
            image
        });
        let mut lanes = self.lanes.lock().unwrap_or_else(PoisonError::into_inner);
        if lanes.len() < MAX_LANES {
            lanes.push_back(lane);
        }
        image
    }

    pub fn recycle(&self, texture: wgpu::Texture) {
        let mut outputs = self.outputs.lock().unwrap_or_else(PoisonError::into_inner);
        if outputs.len() < MAX_POOLED_OUTPUTS && texture.format() == OUTPUT && texture.usage() == OUTPUT_USAGES {
            outputs.push(texture);
        }
    }

    fn output(&self, width: u32, height: u32) -> wgpu::Texture {
        let mut outputs = self.outputs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(index) = outputs.iter().position(|texture| (texture.width(), texture.height()) == (width, height)) {
            return outputs.swap_remove(index);
        }
        drop(outputs);
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nsh-motion-3d image"),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OUTPUT,
            usage: OUTPUT_USAGES,
            view_formats: &[],
        })
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn encode_with(
        &self,
        scene: &Scene,
        (width, height): (u32, u32),
        samples: u32,
        factor: u32,
        lane: &mut Lane,
    ) -> Result<(GpuImage, wgpu::CommandBuffer)> {
        let camera = scene.camera;
        let view = Mat4::look_at_rh(camera.position, camera.target, camera_up(&camera));
        let projection = Mat4::perspective_rh(
            camera.fov_y_degrees.to_radians(),
            width as f32 / height as f32,
            camera.near,
            camera.far,
        );
        let view_projection = projection * view;
        if !view_projection.is_finite() {
            return Err(Error::new("Scene3D: the camera has a non-finite projection"));
        }
        if !(scene.exposure.is_finite() && scene.exposure > 0.0) {
            return Err(Error::new(format!("Scene3D: exposure must be above 0, not {}", scene.exposure)));
        }
        let alignment =
            DRAW_BYTES.next_multiple_of(u64::from(self.device.limits().min_uniform_buffer_offset_alignment));
        let mut draw_bytes: Vec<u8> = Vec::new();
        let mut draws: Vec<DrawCall> = Vec::new();
        let mut world: Vec<WorldTriangle> = Vec::new();
        let mut world_materials: Vec<Material> = Vec::new();
        let mut casters: Vec<Vec3> = Vec::new();
        let mut catchers: Vec<Vec3> = Vec::new();
        let mut pending: Vec<Pending> = Vec::new();
        for object in &scene.objects {
            match object {
                Object::Mesh { mesh, matrix, material } => {
                    check_transform(matrix)?;
                    if mesh.indices.is_empty() {
                        continue;
                    }
                    if material.is_transparent() {
                        if material.shadow_catcher.is_some() && scene.shadows {
                            catchers.extend(
                                mesh.indices
                                    .iter()
                                    .map(|&index| matrix.transform_point3(mesh.positions[index as usize])),
                            );
                        }
                        let index = world_materials.len();
                        world_materials.push(material.clone());
                        world_triangles(mesh, matrix, material, camera.position, index, &mut world);
                        continue;
                    }
                    let casts_shadow = !material.wireframe && material.cast_shadow;
                    let shape = if material.flat_shading || material.wireframe {
                        Shape::Expanded { flat: material.flat_shading }
                    } else {
                        Shape::Smooth
                    };
                    let geometry = self.cache().geometry(&self.device, mesh, shape);
                    if casts_shadow && scene.shadows {
                        match &geometry.corners {
                            Corners::All => {
                                casters.extend(mesh.positions.iter().map(|point| matrix.transform_point3(*point)));
                            }
                            Corners::Some(indices) => casters.extend(
                                indices.iter().map(|&index| matrix.transform_point3(mesh.positions[index as usize])),
                            ),
                        }
                    }
                    let count = geometry.count;
                    pending.push(Pending {
                        geometry,
                        range: 0..count,
                        material: material.clone(),
                        matrix: *matrix,
                        transparent: false,
                        casts_shadow,
                    });
                }
                Object::Line { points, width, color, matrix } => {
                    if !matrix.is_finite() || points.iter().any(|point| !point.is_finite()) {
                        return Err(Error::new("a line has a non-finite point or transform"));
                    }
                    let material = Material {
                        color: Vec4::new(0.0, 0.0, 0.0, color.w),
                        roughness: 1.0,
                        emissive: color.truncate(),
                        double_sided: true,
                        ..Material::default()
                    };
                    let index = world_materials.len();
                    world_materials.push(material);
                    line_triangles(points, *width, matrix, camera.position, index, &mut world);
                }
            }
        }
        let (opaque_world, mut transparent_world): (Vec<WorldTriangle>, Vec<WorldTriangle>) =
            world.into_iter().partition(|triangle| !world_materials[triangle.material].is_transparent());
        transparent_world.sort_by(|a, b| b.key.total_cmp(&a.key));
        let mut world_floats: Vec<f32> = Vec::new();
        let mut world_runs: Vec<(usize, std::ops::Range<u32>, bool)> = Vec::new();
        for (triangles, transparent) in [(&opaque_world, false), (&transparent_world, true)] {
            for triangle in triangles {
                let start = (world_floats.len() / VERTEX_FLOATS) as u32;
                triangle.corners.iter().for_each(|corner| world_floats.extend_from_slice(corner));
                match world_runs.last_mut() {
                    Some((material, range, run_transparent))
                        if *material == triangle.material && *run_transparent == transparent && range.end == start =>
                    {
                        range.end = start + 3;
                    }
                    _ => world_runs.push((triangle.material, start..start + 3, transparent)),
                }
            }
        }
        let world_geometry = (!world_floats.is_empty()).then(|| {
            Arc::new(Geometry {
                vertices: self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("nsh-motion-3d world triangles"),
                    contents: bytemuck::cast_slice(&world_floats),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                indices: None,
                count: (world_floats.len() / VERTEX_FLOATS) as u32,
                corners: Corners::All,
            })
        });
        for (material, range, transparent) in world_runs {
            if let Some(geometry) = &world_geometry {
                pending.push(Pending {
                    geometry: geometry.clone(),
                    range,
                    material: world_materials[material].clone(),
                    matrix: Mat4::IDENTITY,
                    transparent,
                    casts_shadow: false,
                });
            }
        }
        for draw in &pending {
            push_draw(&mut draw_bytes, &draw.material, &draw.matrix, alignment);
        }
        let draw_buffer = (!draw_bytes.is_empty()).then(|| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("nsh-motion-3d draws"),
                contents: &draw_bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            })
        });
        for Pending { geometry, range, material, transparent, casts_shadow, .. } in pending {
            let Some(buffer) = &draw_buffer else {
                break;
            };
            let view = match &material.texture {
                Some(texture) => self.cache().texture(&self.device, &self.queue, texture),
                None => self.white.clone(),
            };
            let sampler = self.cache().sampler(&self.device, material.texture.as_deref());
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("nsh-motion-3d draw"),
                layout: &self.draw_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer,
                            offset: 0,
                            size: wgpu::BufferSize::new(DRAW_BYTES),
                        }),
                    },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            });
            draws.push(DrawCall { geometry, range, group, transparent, casts_shadow });
        }

        let shadow = scene.shadows.then(|| shadow_view(scene, &casters, &catchers)).flatten();
        let frame_bytes = frame_uniform(
            scene,
            view_projection,
            shadow.as_ref().map(|(matrix, _)| *matrix),
            shadow.as_ref().map_or(0.0, |(_, texel)| *texel),
        )?;
        let frame_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("nsh-motion-3d frame"),
            contents: &frame_bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let shadow_view = match shadow {
            Some(_) => lane.shadow_map(&self.device),
            None => self.unshadowed.clone(),
        };
        let mut encoder =
            self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh-motion-3d") });
        {
            let shadow_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("nsh-motion-3d shadow frame"),
                layout: &self.shadow_frame_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: frame_buffer.as_entire_binding() }],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nsh-motion-3d shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if shadow.is_some() {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, &shadow_group, &[]);
                for (index, draw) in draws.iter().enumerate() {
                    if draw.casts_shadow {
                        record(&mut pass, draw, (index as u64 * alignment) as u32);
                    }
                }
            }
        }
        let (target_width, target_height) = (width * factor, height * factor);
        let Targets { radiance: radiance_view, multisampled, depth, .. } =
            lane.targets(&self.device, (target_width, target_height, samples));
        {
            let frame_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("nsh-motion-3d frame"),
                layout: &self.frame_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: frame_buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.shadow_sampler) },
                ],
            });
            let (view, resolve_target, store) = match &multisampled {
                Some(view) => (view, Some(&radiance_view), wgpu::StoreOp::Discard),
                None => (&radiance_view, None, wgpu::StoreOp::Store),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nsh-motion-3d scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &frame_group, &[]);
            for transparent in [false, true] {
                let pipeline = self.cache().pipeline(self, samples, transparent);
                pass.set_pipeline(&pipeline);
                for (index, draw) in draws.iter().enumerate() {
                    if draw.transparent == transparent {
                        record(&mut pass, draw, (index as u64 * alignment) as u32);
                    }
                }
            }
        }
        let glow = match scene.bloom {
            Some(bloom) => {
                let [first, second] = lane.glows(&self.device, (width, height));
                let step = bloom.radius * height as f32 / BLOOM_TAPS as f32;
                let passes = [
                    (
                        &self.bright_pipeline,
                        &radiance_view,
                        &first,
                        [scene.exposure, bloom.threshold, step],
                        [factor, 0],
                    ),
                    (&self.blur_pipeline, &first, &second, [scene.exposure, bloom.threshold, step], [factor, 1]),
                    (&self.blur_pipeline, &second, &first, [scene.exposure, bloom.threshold, step], [factor, 0]),
                ];
                for (pipeline, source, target, params, flags) in passes {
                    self.glow_pass(&mut encoder, pipeline, source, target, params, flags);
                }
                Some((first, bloom.intensity))
            }
            None => None,
        };
        let output = self.output(width, height);
        {
            let tone_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("nsh-motion-3d tone"),
                contents: &tone_uniform(scene, factor, glow.as_ref().map(|(_, intensity)| *intensity)),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let glow_view = glow.map_or_else(|| self.no_glow.clone(), |(view, _)| view);
            let tone_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("nsh-motion-3d tone"),
                layout: &self.tone_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: tone_buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&radiance_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&glow_view) },
                ],
            });
            let output_view = output.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nsh-motion-3d tone"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &output_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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
            pass.draw(0..3, 0..1);
        }
        Ok((GpuImage { texture: output, width, height }, encoder.finish()))
    }

    fn glow_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
        params: [f32; 3],
        flags: [u32; 2],
    ) {
        let mut bytes = Vec::with_capacity(32 + 16 * 9);
        let mut uniform = Bytes(&mut bytes);
        uniform.f32s(&[params[0], params[1], params[2], 0.0]);
        uniform.u32s(&[flags[0], flags[1], 0, 0]);
        uniform.f32s(&bloom_weights());
        bytes.resize(32 + 16 * 9, 0);
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("nsh-motion-3d bloom"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nsh-motion-3d bloom"),
            layout: &self.bloom_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(source) },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nsh-motion-3d bloom"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn scene_pipeline(&self, samples: u32, transparent: bool) -> wgpu::RenderPipeline {
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nsh-motion-3d scene"),
            layout: Some(&self.scene_layout),
            vertex: wgpu::VertexState {
                module: &self.scene_module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(vertex_layout())],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(!transparent)),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &self.scene_module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: RADIANCE,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

impl Lane {
    fn glows(&mut self, device: &wgpu::Device, (width, height): (u32, u32)) -> [wgpu::TextureView; 2] {
        if self.glows.len() >= MAX_TARGETS && !self.glows.contains_key(&(width, height)) {
            self.glows.clear();
        }
        self.glows
            .entry((width, height))
            .or_insert_with(|| {
                [0, 1].map(|_| {
                    device
                        .create_texture(&wgpu::TextureDescriptor {
                            label: Some("nsh-motion-3d glow"),
                            size: extent(width, height),
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: GLOW,
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        })
                        .create_view(&Default::default())
                })
            })
            .clone()
    }

    fn shadow_map(&mut self, device: &wgpu::Device) -> wgpu::TextureView {
        self.shadow_map
            .get_or_insert_with(|| depth_target(device, "nsh-motion-3d shadow map", SHADOW_SIZE, SHADOW_SIZE, 1, true))
            .clone()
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
                "nsh-motion-3d radiance",
                1,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            multisampled: (samples > 1)
                .then(|| color("nsh-motion-3d multisampled radiance", samples, wgpu::TextureUsages::RENDER_ATTACHMENT)),
            depth: depth_target(device, "nsh-motion-3d depth", width, height, samples, false),
        };
        if self.targets.len() >= MAX_TARGETS {
            self.targets.clear();
        }
        self.targets.insert(key, targets.clone());
        targets
    }
}

impl Cache {
    fn prune(&mut self) {
        self.meshes.retain(|_, (mesh, _)| mesh.strong_count() > 0);
        self.textures.retain(|_, (texture, _)| texture.strong_count() > 0);
    }

    fn geometry(&mut self, device: &wgpu::Device, mesh: &Arc<Mesh>, shape: Shape) -> Arc<Geometry> {
        let key = (Arc::as_ptr(mesh) as usize, shape);
        if let Some((held, geometry)) = self.meshes.get(&key)
            && held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, mesh))
        {
            return geometry.clone();
        }
        let geometry = Arc::new(upload_mesh(device, mesh, shape));
        self.meshes.insert(key, (Arc::downgrade(mesh), geometry.clone()));
        geometry
    }

    fn texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, texture: &Arc<Texture>) -> wgpu::TextureView {
        let key = Arc::as_ptr(texture) as usize;
        if let Some((held, view)) = self.textures.get(&key)
            && held.upgrade().is_some_and(|held| Arc::ptr_eq(&held, texture))
        {
            return view.clone();
        }
        let bytes: Vec<u8> = texture
            .texels
            .iter()
            .flat_map(|texel| {
                let encode = |channel: f32| (linear_to_srgb(channel.clamp(0.0, 1.0)) * 255.0).round() as u8;
                [encode(texel.x), encode(texel.y), encode(texel.z), (texel.w.clamp(0.0, 1.0) * 255.0).round() as u8]
            })
            .collect();
        let uploaded = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("nsh-motion-3d texture"),
                size: extent(texture.width, texture.height),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &bytes,
        );
        let view = uploaded.create_view(&Default::default());
        self.textures.insert(key, (Arc::downgrade(texture), view.clone()));
        view
    }

    fn sampler(&mut self, device: &wgpu::Device, texture: Option<&Texture>) -> wgpu::Sampler {
        let key = texture
            .map_or((TextureWrap::ClampToEdge, TextureWrap::ClampToEdge, TextureFilter::Nearest), |texture| {
                (texture.wrap_u, texture.wrap_v, texture.filter)
            });
        self.samplers
            .entry(key)
            .or_insert_with(|| {
                let filter = match key.2 {
                    TextureFilter::Linear => wgpu::FilterMode::Linear,
                    TextureFilter::Nearest => wgpu::FilterMode::Nearest,
                };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("nsh-motion-3d texture"),
                    address_mode_u: address(key.0),
                    address_mode_v: address(key.1),
                    mag_filter: filter,
                    min_filter: filter,
                    ..Default::default()
                })
            })
            .clone()
    }

    fn pipeline(&mut self, renderer: &GpuRenderer, samples: u32, transparent: bool) -> wgpu::RenderPipeline {
        self.pipelines
            .entry((samples, transparent))
            .or_insert_with(|| renderer.scene_pipeline(samples, transparent))
            .clone()
    }
}

fn record(pass: &mut wgpu::RenderPass<'_>, draw: &DrawCall, offset: u32) {
    pass.set_bind_group(1, &draw.group, &[offset]);
    pass.set_vertex_buffer(0, draw.geometry.vertices.slice(..));
    match &draw.geometry.indices {
        Some(indices) => {
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(draw.range.clone(), 0, 0..1);
        }
        None => pass.draw(draw.range.clone(), 0..1),
    }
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

fn depth_state(write: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(wgpu::CompareFunction::Less),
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
                label: Some("nsh-motion-3d indices"),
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
        label: Some("nsh-motion-3d vertices"),
        contents: bytemuck::cast_slice(&floats),
        usage: wgpu::BufferUsages::VERTEX,
    });
    Geometry { vertices, indices, count, corners: corners(mesh) }
}

fn corners(mesh: &Mesh) -> Corners {
    let mut used = vec![false; mesh.positions.len()];
    mesh.indices.iter().for_each(|&index| used[index as usize] = true);
    if used.iter().all(|used| *used) {
        return Corners::All;
    }
    Corners::Some((0..used.len() as u32).filter(|&index| used[index as usize]).collect())
}

fn world_triangles(
    mesh: &Mesh,
    matrix: &Mat4,
    material: &Material,
    eye: Vec3,
    index: usize,
    out: &mut Vec<WorldTriangle>,
) {
    let normal_matrix = Mat3::from_mat4(*matrix).inverse().transpose();
    let mirrored = matrix.determinant() < 0.0;
    for face in mesh.indices.as_chunks::<3>().0 {
        let order = if mirrored { [face[0], face[2], face[1]] } else { *face };
        let world = order.map(|index| matrix.transform_point3(mesh.positions[index as usize]));
        let flat = face_normal(world[0], world[1], world[2]);
        let centroid = (world[0] + world[1] + world[2]) / 3.0;
        let corners = [0, 1, 2].map(|k| {
            let source = order[k] as usize;
            let normal =
                if material.flat_shading { flat } else { (normal_matrix * mesh.normals[source]).normalize_or(Vec3::Y) };
            vertex(
                world[k],
                normal,
                mesh.uvs.get(source).copied().unwrap_or(Vec2::ZERO),
                mesh.colors.get(source).copied().unwrap_or(Vec4::ONE),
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

fn shadow_view(scene: &Scene, casters: &[Vec3], catchers: &[Vec3]) -> Option<(Mat4, f32)> {
    let light = scene.lights.iter().find(|light| light.kind == LightKind::Directional)?;
    if casters.is_empty() {
        return None;
    }
    let bounds = || casters.iter().chain(catchers);
    let (low, high) = bounds()
        .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(low, high), point| (low.min(*point), high.max(*point)));
    let center = (low + high) / 2.0;
    let radius = bounds().map(|point| point.distance(center)).fold(0.0f32, f32::max).max(1e-3);
    let to_light = (light.position - light.target).normalize_or(Vec3::Y);
    let up = if to_light.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let eye = center + to_light * radius * 2.0;
    let view = Mat4::look_at_rh(eye, center, up);
    let projection = Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, radius * 4.0);
    Some((projection * view, 2.0 * radius / SHADOW_SIZE as f32))
}

struct Bytes<'a>(&'a mut Vec<u8>);

impl Bytes<'_> {
    fn f32s(&mut self, values: &[f32]) {
        values.iter().for_each(|value| self.0.extend_from_slice(&value.to_le_bytes()));
    }

    fn u32s(&mut self, values: &[u32]) {
        values.iter().for_each(|value| self.0.extend_from_slice(&value.to_le_bytes()));
    }

    fn vec4(&mut self, value: Vec4) {
        self.f32s(&value.to_array());
    }

    fn mat4(&mut self, value: &Mat4) {
        self.f32s(&value.to_cols_array());
    }
}

fn push_draw(bytes: &mut Vec<u8>, material: &Material, matrix: &Mat4, alignment: u64) {
    let mut draw = Bytes(bytes);
    draw.mat4(matrix);
    draw.mat4(&Mat4::from_mat3(Mat3::from_mat4(*matrix).inverse().transpose()));
    draw.vec4(material.color);
    draw.vec4(material.emissive.extend(0.0));
    let (mode, cutoff) = match material.alpha_mode {
        AlphaMode::Auto | AlphaMode::Blend => (0, 0.0),
        AlphaMode::Opaque => (1, 0.0),
        AlphaMode::Mask { cutoff } => (2, cutoff),
    };
    draw.f32s(&[material.metalness, material.roughness, cutoff, material.shadow_catcher.unwrap_or(0.0)]);
    let bits = u32::from(material.texture.is_some())
        | (u32::from(matrix.determinant() < 0.0) << 1)
        | (u32::from(!material.receive_shadow) << 2)
        | (u32::from(material.shadow_catcher.is_some()) << 3);
    draw.u32s(&[mode, u32::from(material.wireframe), u32::from(material.double_sided), bits]);
    bytes.resize(bytes.len().next_multiple_of(alignment as usize), 0);
}

fn frame_uniform(scene: &Scene, view_projection: Mat4, shadow: Option<Mat4>, texel: f32) -> Result<Vec<u8>> {
    let direct = scene.lights.iter().filter(|light| light.kind != LightKind::Ambient).count();
    if direct > MAX_LIGHTS {
        return Err(Error::new(format!(
            "Scene3D: the GPU renderer takes up to {MAX_LIGHTS} lights, the scene has {direct}"
        )));
    }
    let mut out = Vec::with_capacity(FRAME_BYTES);
    let mut light_bytes = Vec::new();
    let mut frame = Bytes(&mut out);
    frame.mat4(&view_projection);
    frame.mat4(&shadow.unwrap_or(Mat4::IDENTITY));
    frame.vec4(scene.camera.position.extend(1.0));
    let mut ambient = Vec3::ZERO;
    let mut lights = Bytes(&mut light_bytes);
    let mut count = 0u32;
    let mut shadow_index = u32::MAX;
    for light in &scene.lights {
        let radiance = light.color * light.intensity;
        match light.kind {
            LightKind::Ambient => {
                ambient += radiance;
                continue;
            }
            LightKind::Directional => {
                if shadow_index == u32::MAX && shadow.is_some() {
                    shadow_index = count;
                }
                lights.f32s(&[0.0, 0.0, 0.0, 0.0]);
                lights.vec4((light.position - light.target).normalize_or(Vec3::Y).extend(0.0));
                lights.vec4(radiance.extend(0.0));
                lights.f32s(&[0.0; 8]);
            }
            LightKind::Point => {
                lights.f32s(&[1.0, 0.0, 0.0, 0.0]);
                lights.vec4(light.position.extend(1.0));
                lights.vec4(radiance.extend(0.0));
                lights.f32s(&[0.0; 8]);
            }
            LightKind::Spot { cone_degrees } => {
                let cone = cone_degrees.to_radians();
                lights.f32s(&[1.0, 1.0, 0.0, 0.0]);
                lights.vec4(light.position.extend(1.0));
                lights.vec4(radiance.extend(0.0));
                lights.vec4((light.target - light.position).normalize_or(Vec3::NEG_Y).extend(0.0));
                lights.f32s(&[cone.cos(), (cone * 0.8).cos(), 0.0, 0.0]);
            }
        }
        count += 1;
    }
    frame.vec4(ambient.extend(0.0));
    for coefficient in project(scene.environment) {
        frame.vec4(coefficient.extend(0.0));
    }
    let environment = match scene.environment {
        Environment::Studio => 0,
        Environment::Sunset => 1,
        Environment::Night => 2,
        Environment::None => 3,
    };
    frame.u32s(&[count, environment, shadow_index, 0]);
    frame.f32s(&[texel, SHADOW_SIZE as f32, 0.0, 0.0]);
    let (fog_color, mode, params) = match scene.fog {
        None => (Vec3::ZERO, 0.0, [0.0; 4]),
        Some(Fog::Linear { near, far, color }) => (color, 1.0, [near, far, 0.0, 0.0]),
        Some(Fog::Exp2 { density, color }) => (color, 2.0, [0.0, 0.0, density, 0.0]),
    };
    frame.vec4(fog_color.extend(mode));
    frame.f32s(&params);
    out.extend_from_slice(&light_bytes);
    out.resize(FRAME_BYTES, 0);
    Ok(out)
}

fn tone_uniform(scene: &Scene, factor: u32, bloom: Option<f32>) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    let mut tone = Bytes(&mut out);
    tone.vec4(scene.background.unwrap_or(Vec4::ZERO));
    let mode = match scene.tone_mapping {
        ToneMapping::Aces => 0,
        ToneMapping::Neutral => 1,
        ToneMapping::Linear => 2,
    };
    tone.u32s(&[u32::from(scene.background.is_some()), factor, mode, u32::from(bloom.is_some())]);
    tone.f32s(&[scene.exposure, bloom.unwrap_or(0.0), 0.0, 0.0]);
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
            (lane.shadow_map.clone().expect("a shadow map after a shadowed frame"), targets.radiance, targets.depth)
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
            let cache = renderer.cache.lock().unwrap_or_else(PoisonError::into_inner);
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
        assert!(busy.shadow_map.is_some() && other.shadow_map.is_some());
        assert!(busy.shadow_map != other.shadow_map, "a busy lane's shadow map is not shared");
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

    #[test]
    fn shadow_bounds_skip_vertices_no_triangle_uses() {
        let mut mesh = primitive("box", &[1.0, 1.0, 1.0]).expect("a box");
        let far = mesh.positions.len() as u32;
        mesh.positions.push(Vec3::splat(50.0));
        mesh.normals.push(Vec3::Y);
        if !mesh.uvs.is_empty() {
            mesh.uvs.push(glam::Vec2::ZERO);
        }
        let super::Corners::Some(used) = super::corners(&mesh) else {
            panic!("the far vertex is unused");
        };
        assert!(!used.contains(&far));
        let full = primitive("box", &[1.0, 1.0, 1.0]).expect("a box");
        assert!(matches!(super::corners(&full), super::Corners::All));
        let scene = shadowed_scene(1);
        let by_index: Vec<Vec3> = mesh.indices.iter().map(|&index| mesh.positions[index as usize]).collect();
        let by_corner: Vec<Vec3> = used.iter().map(|&index| mesh.positions[index as usize]).collect();
        let (left, right) = (super::shadow_view(&scene, &by_index, &[]), super::shadow_view(&scene, &by_corner, &[]));
        let bits = |view: Option<(Mat4, f32)>| {
            view.map(|(matrix, texel)| (matrix.to_cols_array().map(f32::to_bits), texel.to_bits()))
        };
        assert_eq!(bits(left), bits(right), "unique corners give bit-identical shadow bounds");
    }
}
