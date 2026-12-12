use std::sync::{OnceLock, mpsc};

use crate::gpu_context::SharedGpuContext;

const WORKGROUP: u32 = 8;
const BLOCK_WIDTH: u32 = 8;

struct Converter {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

pub(crate) struct YuvBuffers {
    size: (u32, u32),
    planes: wgpu::Buffer,
    readback: wgpu::Buffer,
    frame: wgpu::Buffer,
}

pub(crate) fn fits(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width.is_multiple_of(BLOCK_WIDTH) && height.is_multiple_of(2)
}

fn converter(device: &wgpu::Device) -> &'static Converter {
    static CONVERTER: OnceLock<Converter> = OnceLock::new();
    CONVERTER.get_or_init(|| {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh yuv"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu_yuv.wgsl").into()),
        });
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh yuv"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nsh yuv"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("nsh yuv"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Converter { pipeline, layout }
    })
}

fn buffers<'a>(device: &wgpu::Device, held: &'a mut Option<YuvBuffers>, size: (u32, u32)) -> &'a YuvBuffers {
    if held.as_ref().is_none_or(|buffers| buffers.size != size) {
        let bytes = u64::from(size.0) * u64::from(size.1) * 3 / 2;
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes,
                usage,
                mapped_at_creation: false,
            })
        };
        *held = Some(YuvBuffers {
            size,
            planes: buffer("nsh yuv planes", wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC),
            readback: buffer("nsh yuv readback", wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
            frame: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nsh yuv frame"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        });
    }
    held.as_ref().expect("the buffers were just made")
}

pub(crate) fn convert(
    shared: &SharedGpuContext,
    held: &mut Option<YuvBuffers>,
    texture: &wgpu::Texture,
    planar: bool,
    out: &mut [u8],
) -> Result<(), String> {
    let (width, height) = (texture.width(), texture.height());
    let (device, queue) = (shared.device(), shared.queue());
    if !fits(width, height) || out.len() as u64 != u64::from(width) * u64::from(height) * 3 / 2 {
        return Err(format!("a {width}x{height} frame does not fit a {} byte 4:2:0 buffer", out.len()));
    }
    let converter = converter(device);
    let buffers = buffers(device, held, (width, height));
    let words = [width, height, u32::from(planar), 0];
    queue.write_buffer(&buffers.frame, 0, bytemuck::cast_slice(&words));
    let view = texture.create_view(&Default::default());
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("nsh yuv"),
        layout: &converter.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: buffers.planes.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: buffers.frame.as_entire_binding() },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh yuv") });
    {
        let mut pass =
            encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("nsh yuv"), timestamp_writes: None });
        pass.set_pipeline(&converter.pipeline);
        pass.set_bind_group(0, &group, &[]);
        let blocks = (width / BLOCK_WIDTH, height / 2);
        pass.dispatch_workgroups(blocks.0.div_ceil(WORKGROUP), blocks.1.div_ceil(WORKGROUP), 1);
    }
    encoder.copy_buffer_to_buffer(&buffers.planes, 0, &buffers.readback, 0, None);
    let submission = queue.submit([encoder.finish()]);
    let (sender, receiver) = mpsc::channel::<Result<(), wgpu::BufferAsyncError>>();
    buffers.readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    let read = device
        .poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: None })
        .map_err(|error| format!("waiting for the YUV frame: {error}"))
        .and_then(|_| {
            receiver
                .recv()
                .map_err(|_| "the YUV frame was never mapped".to_owned())?
                .map_err(|error| format!("mapping the YUV frame: {error}"))
        })
        .and_then(|()| {
            let data = buffers
                .readback
                .slice(..)
                .get_mapped_range()
                .map_err(|error| format!("reading the YUV frame: {error}"))?;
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
