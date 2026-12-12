use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, PoisonError, mpsc},
};

use nsh_core::{
    geometry::{Percentage, Points, Size},
    shader::{Shader, ShaderInput, builtins},
};
use nsh_scene::display::ShaderItem;

use crate::gpu_context::SharedGpuContext;

// why: nsh-engine renders a larger shader frame at a lower scale past this side; painted frames match it.
pub const MAX_SIDE: u32 = 4096;

pub const NO_ADAPTER: &str = "this composition uses a shader, and no GPU adapter was found";

#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub(crate) const SHARED_TEXTURE_USAGES: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::COPY_DST);

#[derive(Clone, Debug)]
pub enum RenderedFrame {
    Pixels(Picture),
    GpuTexture { texture: wgpu::Texture, width: u32, height: u32, premultiplied: bool },
}

pub struct Gpu {
    pipelines: Mutex<HashMap<u64, Arc<wgpu::RenderPipeline>>>,
}

struct Device {
    shared: &'static SharedGpuContext,
    device: wgpu::Device,
    queue: wgpu::Queue,
    layouts: [wgpu::BindGroupLayout; 4],
    pipeline_layouts: [wgpu::PipelineLayout; 4],
    sampler: wgpu::Sampler,
    empty: wgpu::TextureView,
    compile: Mutex<()>,
}

impl Gpu {
    pub fn lazy() -> Arc<Gpu> {
        Arc::new(Gpu { pipelines: Mutex::new(HashMap::new()) })
    }

    pub fn available(&self) -> bool {
        self.open().is_ok()
    }

    pub fn prepare(&self, shader: &Shader) -> Result<(), String> {
        let device = self.open()?;
        self.pipeline(device, shader).map(|_| ())
    }

    pub fn render(
        &self,
        item: &ShaderItem,
        inputs: &[(ShaderInput, &RenderedFrame)],
        resident: bool,
    ) -> Result<RenderedFrame, String> {
        let words = item.shader.uniform_size() / 4;
        if item.words.len() as u32 != words {
            return Err(format!("the shader's uniforms take {words} words, the layer holds {}", item.words.len()));
        }
        let device = self.open()?;
        // why: wgpu 30 error scopes are per thread, so another worker's errors on the shared device stay out of this frame.
        let scope = device.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let frame = self.render_on(device, item, inputs, resident);
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(format!("the GPU refused the shader frame: {error}"));
        }
        frame
    }

    fn render_on(
        &self,
        device: &Device,
        item: &ShaderItem,
        inputs: &[(ShaderInput, &RenderedFrame)],
        resident: bool,
    ) -> Result<RenderedFrame, String> {
        let index = layout_index(&item.shader);
        let (width, height) = frame_size(item);
        let limit = device.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(format!(
                "a shader frame of {width}x{height} is larger than the device's {limit} pixels a side"
            ));
        }
        let pipeline = self.pipeline(device, &item.shader)?;

        let builtins_bytes = builtins_bytes(item);
        let builtins_buffer = device.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nsh shader builtins"),
            size: builtins_bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        device.queue.write_buffer(&builtins_buffer, 0, &builtins_bytes);
        let uniform_buffer = (item.shader.uniform_size() > 0).then(|| {
            let bytes: Vec<u8> = item.words.iter().flat_map(|w| w.to_le_bytes()).collect();
            let buffer = device.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nsh shader uniforms"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            device.queue.write_buffer(&buffer, 0, &bytes);
            buffer
        });

        let mut uploaded: [Option<wgpu::TextureView>; 4] = [None, None, None, None];
        for (input, frame) in inputs {
            uploaded[input.index()] = Some(match frame {
                RenderedFrame::Pixels(picture) => upload(device, picture)?,
                RenderedFrame::GpuTexture { texture, .. } => texture.create_view(&Default::default()),
            });
        }
        let views: [&wgpu::TextureView; 4] = std::array::from_fn(|i| uploaded[i].as_ref().unwrap_or(&device.empty));

        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: builtins_buffer.as_entire_binding() }];
        if let Some(buffer) = &uniform_buffer {
            entries.push(wgpu::BindGroupEntry { binding: 1, resource: buffer.as_entire_binding() });
        }
        if index >= 2 {
            entries
                .push(wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&device.sampler) });
            for (i, view) in views.iter().enumerate() {
                entries.push(wgpu::BindGroupEntry {
                    binding: 3 + i as u32,
                    resource: wgpu::BindingResource::TextureView(view),
                });
            }
        }
        let group = device.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nsh shader"),
            layout: &device.layouts[index],
            entries: &entries,
        });

        let target = device.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nsh shader frame"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: SHARED_TEXTURE_USAGES,
            view_formats: &[],
        });
        let target_view = target.create_view(&Default::default());

        let mut encoder = device.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("nsh shader"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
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
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        if resident {
            let queue = device.shared.lock_queue();
            device.queue.submit([encoder.finish()]);
            drop(queue);
            return Ok(RenderedFrame::GpuTexture { texture: target, width, height, premultiplied: true });
        }
        let pixels = read_back(device, encoder, &target, (width, height))?;
        Ok(RenderedFrame::Pixels(Picture { width, height, pixels }))
    }

    fn open(&self) -> Result<&Device, String> {
        static DEVICE: OnceLock<Result<Device, String>> = OnceLock::new();
        DEVICE.get_or_init(open_shader_device).as_ref().map_err(Clone::clone)
    }

    fn pipeline(&self, device: &Device, shader: &Shader) -> Result<Arc<wgpu::RenderPipeline>, String> {
        let key = shader.hash();
        if let Some(pipeline) = self.pipelines.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return Ok(Arc::clone(pipeline));
        }
        let _compiling = device.compile.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(pipeline) = self.pipelines.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return Ok(Arc::clone(pipeline));
        }
        // why: wgpu 30 error scopes are per thread, so this scope sees only this program's errors.
        let scope = device.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(shader.wgsl())),
        });
        let pipeline = device.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nsh shader"),
            layout: Some(&device.pipeline_layouts[layout_index(shader)]),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("nsh_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("nsh_fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let pipeline = match pollster::block_on(scope.pop()) {
            Some(error) => return Err(format!("the GPU refused the shader: {error}")),
            None => Arc::new(pipeline),
        };
        self.pipelines.lock().unwrap_or_else(PoisonError::into_inner).insert(key, Arc::clone(&pipeline));
        Ok(pipeline)
    }
}

// why: Ganesh draws only on Vulkan or Metal, so Linux and Windows try Vulkan before GL and DX12.
fn backend_order() -> Vec<wgpu::Backends> {
    if cfg!(target_os = "linux") {
        vec![wgpu::Backends::VULKAN, wgpu::Backends::GL, wgpu::Backends::PRIMARY]
    } else if cfg!(windows) {
        vec![wgpu::Backends::VULKAN, wgpu::Backends::DX12, wgpu::Backends::PRIMARY | wgpu::Backends::GL]
    } else {
        vec![wgpu::Backends::PRIMARY | wgpu::Backends::GL]
    }
}

fn takes(info: &wgpu::AdapterInfo, last_entry: bool) -> bool {
    last_entry || info.device_type != wgpu::DeviceType::Cpu
}

// why: DX12 sizes its descriptor heap from max_non_sampler_bindings when the device opens.
pub(crate) fn device_limits(adapter: wgpu::Limits) -> wgpu::Limits {
    wgpu::Limits { max_non_sampler_bindings: adapter.max_non_sampler_bindings.min(65_536), ..adapter }
}

pub(crate) fn open_device(
    no_adapter: &str,
    request: impl Fn(&wgpu::Adapter) -> wgpu::DeviceDescriptor<'static>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let order = backend_order();
    let mut last = no_adapter.to_owned();
    let mut opened = None;
    for (i, &backends) in order.iter().enumerate() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            flags: wgpu::InstanceFlags::empty().with_env(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })) {
            Ok(adapter) => adapter,
            Err(e) => {
                last = format!("{no_adapter} ({e})");
                continue;
            }
        };
        if !takes(&adapter.get_info(), i + 1 == order.len()) {
            continue;
        }
        match pollster::block_on(adapter.request_device(&request(&adapter))) {
            Ok((device, queue)) => {
                opened = Some((adapter, device, queue));
                break;
            }
            Err(e) => last = format!("{no_adapter} ({e})"),
        }
    }
    opened.ok_or(last)
}

fn read_back(
    device: &Device,
    mut encoder: wgpu::CommandEncoder,
    target: &wgpu::Texture,
    (width, height): (u32, u32),
) -> Result<Vec<u8>, String> {
    let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = device.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nsh shader readback"),
        size: u64::from(stride) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    let queue = device.shared.lock_queue();
    let submission = device.queue.submit([encoder.finish()]);
    // why: the lock guards only the submit; holding it through the wait stalls every Skia context on the queue.
    drop(queue);
    let (sender, receiver) = mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .device
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|e| format!("waiting for the shader's frame: {e}"))?;
    receiver
        .recv()
        .map_err(|_| "the shader's frame was never mapped".to_string())?
        .map_err(|e| format!("mapping the shader's frame: {e}"))?;
    let row = (width * 4) as usize;
    let mut pixels = Vec::with_capacity(row * height as usize);
    let data = readback.slice(..).get_mapped_range().map_err(|e| format!("reading the shader's frame: {e}"))?;
    for y in 0..height as usize {
        let start = y * stride as usize;
        pixels.extend_from_slice(&data[start..start + row]);
    }
    Ok(pixels)
}

fn open_shader_device() -> Result<Device, String> {
    let shared = SharedGpuContext::get()?;
    let (device, queue) = (shared.device().clone(), shared.queue().clone());
    // why: wgpu panics on an error no scope catches; each render reads its own errors from its scope.
    device.on_uncaptured_error(Arc::new(|error: wgpu::Error| log::warn!("an uncaptured GPU error: {error}")));

    let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    let uniform = || wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let pictures = || {
        let fragment = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        std::iter::once(fragment(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering))).chain(
            ShaderInput::ALL.into_iter().map(move |input| {
                fragment(
                    3 + input.index() as u32,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                )
            }),
        )
    };
    let layouts = [
        vec![entry(0, uniform())],
        vec![entry(0, uniform()), entry(1, uniform())],
        std::iter::once(entry(0, uniform())).chain(pictures()).collect(),
        [entry(0, uniform()), entry(1, uniform())].into_iter().chain(pictures()).collect(),
    ]
    .map(|entries: Vec<wgpu::BindGroupLayoutEntry>| {
        device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("nsh shader"), entries: &entries })
    });
    let pipeline_layouts = [0, 1, 2, 3].map(|i| {
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nsh shader"),
            bind_group_layouts: &[Some(&layouts[i])],
            immediate_size: 0,
        })
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("nsh shader pictures"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let empty_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nsh shader empty picture"),
        size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        empty_texture.as_image_copy(),
        &[0, 0, 0, 0],
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
        wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
    );
    let empty = empty_texture.create_view(&Default::default());
    Ok(Device { shared, device, queue, layouts, pipeline_layouts, sampler, empty, compile: Mutex::new(()) })
}

fn upload(device: &Device, picture: &Picture) -> Result<wgpu::TextureView, String> {
    let limit = device.device.limits().max_texture_dimension_2d;
    if picture.width > limit || picture.height > limit {
        return Err(format!(
            "a shader's picture of {}x{} is larger than the device's {limit} pixels a side",
            picture.width, picture.height
        ));
    }
    let texture = device.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nsh shader picture"),
        size: wgpu::Extent3d { width: picture.width, height: picture.height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    device.queue.write_texture(
        texture.as_image_copy(),
        &picture.pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(picture.width * 4),
            rows_per_image: Some(picture.height),
        },
        wgpu::Extent3d { width: picture.width, height: picture.height, depth_or_array_layers: 1 },
    );
    Ok(texture.create_view(&Default::default()))
}

fn layout_index(shader: &Shader) -> usize {
    usize::from(shader.uniform_size() > 0) + 2 * usize::from(!shader.inputs().is_empty())
}

pub fn frame_size(item: &ShaderItem) -> (u32, u32) {
    let (w, h) = grown(item);
    let mut scale = item.scale.max(0.0) * item.render_scale;
    let side = w.max(h) * scale;
    if side > MAX_SIDE as f32 {
        scale *= MAX_SIDE as f32 / side;
    }
    // why: wgpu refuses a zero-size texture, so a box under half a pixel still gets one pixel.
    (pixels(w * scale).max(1), pixels(h * scale).max(1))
}

pub fn picture_size(item: &ShaderItem) -> (u32, u32) {
    let (w, h) = grown(item);
    (pixels(w * item.scale), pixels(h * item.scale))
}

fn grown(item: &ShaderItem) -> (f32, f32) {
    let grow = 2.0 * item.overflow;
    (item.size.width + grow, item.size.height + grow)
}

fn pixels(n: f32) -> u32 {
    n.round().max(0.0) as u32
}

fn builtins_bytes(item: &ShaderItem) -> [u8; 32] {
    let (frame_w, _) = frame_size(item);
    let (w, _) = grown(item);
    // why: nsh-engine defines nsh.scale as the frame's pixels per point after the render scale and the side limit.
    let scale = frame_w as f32 / w.max(f32::MIN_POSITIVE);
    let words = builtins(
        Size { width: Points(item.size.width), height: Points(item.size.height) },
        item.time_s,
        scale,
        Percentage(item.progress),
        Points(item.overflow),
    );
    let mut bytes = [0; 32];
    for (to, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *to = word.to_le_bytes();
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_asks_for_the_adapters_limits_with_bindings_capped() {
        let adapter = wgpu::Limits {
            max_texture_dimension_2d: 16_384,
            max_non_sampler_bindings: 1_000_000,
            ..Default::default()
        };
        let limits = device_limits(adapter.clone());
        assert_eq!(limits.max_non_sampler_bindings, 65_536);
        assert_eq!(limits.max_texture_dimension_2d, 16_384, "the adapter's resolution");
        let small = wgpu::Limits { max_non_sampler_bindings: 1_000, ..wgpu::Limits::downlevel_webgl2_defaults() };
        assert_eq!(device_limits(small.clone()), small, "a GL adapter's own limits are kept");
    }
}
