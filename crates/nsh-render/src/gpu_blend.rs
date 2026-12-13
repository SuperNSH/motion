use std::sync::{OnceLock, mpsc};

use crate::{
    blend::{LINEAR_TO_SRGB, SRGB_TO_LINEAR},
    gpu_context::SharedGpuContext,
};

pub(crate) const BATCH: usize = 8;
const WORKGROUP: u32 = 8;
const CLEAR: u32 = 1;
const TO_PIXELS: u32 = 2;
const TO_TARGET: u32 = 4;
const PARAMS_BYTES: u64 = 64;

struct Pipeline {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    curves: wgpu::Buffer,
}

pub(crate) struct BlendBuffers {
    size: (u32, u32),
    sums: wgpu::Buffer,
    pixels: wgpu::Buffer,
    readback: wgpu::Buffer,
    params: wgpu::Buffer,
    pub(crate) target: wgpu::Texture,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resolve {
    Pixels,
    Target,
}

pub(crate) struct Batch<'a> {
    pub(crate) frames: &'a [wgpu::Texture],
    pub(crate) weights: &'a [u32],
    pub(crate) total: u32,
    pub(crate) first: bool,
    pub(crate) resolve: Option<Resolve>,
}

fn curves() -> Vec<u32> {
    let mut words: Vec<u32> = SRGB_TO_LINEAR.iter().map(|&level| u32::from(level)).collect();
    words.extend(LINEAR_TO_SRGB.as_chunks::<4>().0.iter().map(|bytes| u32::from_le_bytes(*bytes)));
    words
}

fn pipeline(device: &wgpu::Device) -> &'static Pipeline {
    static PIPELINE: OnceLock<Pipeline> = OnceLock::new();
    PIPELINE.get_or_init(|| {
        use wgpu::util::DeviceExt;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh blend"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu_blend.wgsl").into()),
        });
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let storage = |read_only| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let mut entries: Vec<_> = (0..BATCH as u32)
            .map(|binding| {
                entry(
                    binding,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                )
            })
            .collect();
        entries.extend([
            entry(8, storage(false)),
            entry(
                9,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(10, storage(true)),
            entry(11, storage(false)),
            entry(
                12,
                wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    view_dimension: wgpu::TextureViewDimension::D2,
                },
            ),
        ]);
        let layout = device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("nsh blend"), entries: &entries });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nsh blend"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("nsh blend"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let curves = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("nsh blend curves"),
            contents: bytemuck::cast_slice(&curves()),
            usage: wgpu::BufferUsages::STORAGE,
        });
        Pipeline { pipeline, layout, curves }
    })
}

fn buffers<'a>(device: &wgpu::Device, held: &'a mut Option<BlendBuffers>, size: (u32, u32)) -> &'a BlendBuffers {
    if held.as_ref().is_none_or(|buffers| buffers.size != size) {
        let pixels = u64::from(size.0) * u64::from(size.1);
        let buffer = |label, bytes, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nsh blend target"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        *held = Some(BlendBuffers {
            size,
            sums: buffer("nsh blend sums", pixels * 16, wgpu::BufferUsages::STORAGE),
            pixels: buffer("nsh blend pixels", pixels * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC),
            readback: buffer(
                "nsh blend readback",
                pixels * 4,
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            params: buffer(
                "nsh blend params",
                PARAMS_BYTES,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            ),
            target,
        });
    }
    held.as_ref().expect("the buffers were just made")
}

pub(crate) fn blend(
    shared: &SharedGpuContext,
    held: &mut Option<BlendBuffers>,
    batch: &Batch<'_>,
) -> Result<Option<wgpu::SubmissionIndex>, String> {
    let Some(first) = batch.frames.first() else {
        return Err("a blend batch has no frames".to_owned());
    };
    if batch.frames.len() > BATCH || batch.weights.len() != batch.frames.len() || batch.total == 0 {
        return Err(format!("a blend batch of {} frames does not fit", batch.frames.len()));
    }
    let (width, height) = (first.width(), first.height());
    let (device, queue) = (shared.device(), shared.queue());
    let pipeline = pipeline(device);
    let buffers = buffers(device, held, (width, height));
    let flags = (u32::from(batch.first) * CLEAR)
        | match batch.resolve {
            Some(Resolve::Pixels) => TO_PIXELS,
            Some(Resolve::Target) => TO_TARGET,
            None => 0,
        };
    let mut words = [0u32; PARAMS_BYTES as usize / 4];
    words[..5].copy_from_slice(&[width, height, batch.frames.len() as u32, flags, batch.total]);
    words[8..8 + batch.weights.len()].copy_from_slice(batch.weights);
    queue.write_buffer(&buffers.params, 0, bytemuck::cast_slice(&words));
    let views: Vec<_> = (0..BATCH)
        .map(|index| batch.frames[index.min(batch.frames.len() - 1)].create_view(&Default::default()))
        .collect();
    let target = buffers.target.create_view(&Default::default());
    let mut entries: Vec<_> = views
        .iter()
        .enumerate()
        .map(|(binding, view)| wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: wgpu::BindingResource::TextureView(view),
        })
        .collect();
    entries.extend([
        wgpu::BindGroupEntry { binding: 8, resource: buffers.sums.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 9, resource: buffers.params.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 10, resource: pipeline.curves.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 11, resource: buffers.pixels.as_entire_binding() },
        wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(&target) },
    ]);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nsh blend"),
        layout: &pipeline.layout,
        entries: &entries,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh blend") });
    {
        let mut pass = encoder
            .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("nsh blend"), timestamp_writes: None });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(width.div_ceil(WORKGROUP), height.div_ceil(WORKGROUP), 1);
    }
    if batch.resolve == Some(Resolve::Pixels) {
        encoder.copy_buffer_to_buffer(&buffers.pixels, 0, &buffers.readback, 0, None);
    }
    let submission = queue.submit([encoder.finish()]);
    Ok(batch.resolve.map(|_| submission))
}

pub(crate) fn read_pixels(
    shared: &SharedGpuContext,
    held: &mut Option<BlendBuffers>,
    submission: wgpu::SubmissionIndex,
    out: &mut [u8],
) -> Result<(), String> {
    let Some(buffers) = held.as_ref() else {
        return Err("no blend was resolved".to_owned());
    };
    if out.len() as u64 != buffers.readback.size() {
        return Err(format!("a {}x{} blend does not fit {} bytes", buffers.size.0, buffers.size.1, out.len()));
    }
    let (sender, receiver) = mpsc::channel::<Result<(), wgpu::BufferAsyncError>>();
    buffers.readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    let read = shared
        .device()
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|error| format!("waiting for the blended frame: {error}"))
        .and_then(|_| {
            receiver
                .recv()
                .map_err(|_| "the blended frame was never mapped".to_owned())?
                .map_err(|error| format!("mapping the blended frame: {error}"))
        })
        .and_then(|()| {
            let data = buffers
                .readback
                .slice(..)
                .get_mapped_range()
                .map_err(|error| format!("reading the blended frame: {error}"))?;
            out.copy_from_slice(&data);
            Ok(())
        });
    // why: a failed read can leave the readback mapped, and the next frame's copy into a mapped buffer is invalid.
    if read.is_err() {
        *held = None;
    } else {
        buffers.readback.unmap();
    }
    read
}
