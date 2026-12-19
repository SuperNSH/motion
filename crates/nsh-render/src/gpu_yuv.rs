use std::sync::{OnceLock, mpsc};

use crate::gpu_context::SharedGpuContext;

const WORKGROUP_X: u32 = 16;
const WORKGROUP_Y: u32 = 4;
const BLOCK_WIDTH: u32 = 8;
const MAX_CACHED_GROUPS: usize = 16;

struct Converter {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

pub(crate) struct YuvBuffers {
    size: (u32, u32),
    planar: Option<bool>,
    planes: wgpu::Buffer,
    readback: wgpu::Buffer,
    frame: wgpu::Buffer,
    groups: Vec<(wgpu::Texture, wgpu::BindGroup)>,
}

impl YuvBuffers {
    fn group(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        texture: &wgpu::Texture,
    ) -> &wgpu::BindGroup {
        if let Some(index) = self.groups.iter().position(|(cached, _)| cached == texture) {
            return &self.groups[index].1;
        }
        let view = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nsh yuv"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: self.planes.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.frame.as_entire_binding() },
            ],
        });
        if self.groups.len() >= MAX_CACHED_GROUPS {
            self.groups.remove(0);
        }
        self.groups.push((texture.clone(), group));
        &self.groups.last().expect("group inserted").1
    }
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

fn buffers<'a>(device: &wgpu::Device, held: &'a mut Option<YuvBuffers>, size: (u32, u32)) -> &'a mut YuvBuffers {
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
            planar: None,
            planes: buffer("nsh yuv planes", wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC),
            readback: buffer("nsh yuv readback", wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
            frame: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nsh yuv frame"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            groups: Vec::new(),
        });
    }
    held.as_mut().expect("the buffers were just made")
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
    if buffers.planar != Some(planar) {
        let words = [width, height, u32::from(planar), 0];
        queue.write_buffer(&buffers.frame, 0, bytemuck::cast_slice(&words));
        buffers.planar = Some(planar);
    }
    let group = buffers.group(device, &converter.layout, texture);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh yuv") });
    {
        let mut pass =
            encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("nsh yuv"), timestamp_writes: None });
        pass.set_pipeline(&converter.pipeline);
        pass.set_bind_group(0, group, &[]);
        let blocks = (width / BLOCK_WIDTH, height / 2);
        pass.dispatch_workgroups(blocks.0.div_ceil(WORKGROUP_X), blocks.1.div_ceil(WORKGROUP_Y), 1);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::SHARED_TEXTURE_USAGES;

    #[test]
    fn cached_bind_group_reuses_entry_and_matches_cpu_yuv_for_planar_and_nv12() {
        let Ok(shared) = SharedGpuContext::get() else {
            return;
        };
        let (width, height) = (16u32, 8u32);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(&[((x * 17) & 255) as u8, ((y * 31) & 255) as u8, ((x + y) * 9) as u8, 255]);
            }
        }
        let tex = shared.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("yuv test"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: SHARED_TEXTURE_USAGES,
            view_formats: &[],
        });
        shared.queue().write_texture(
            tex.as_image_copy(),
            &rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let mut held = None;
        let len = (width * height * 3 / 2) as usize;
        let (mut planar_a, mut planar_b, mut nv12) = (vec![0u8; len], vec![0u8; len], vec![0u8; len]);
        convert(shared, &mut held, &tex, true, &mut planar_a).expect("planar 1");
        convert(shared, &mut held, &tex, true, &mut planar_b).expect("planar 2");
        assert_eq!(planar_a, planar_b);
        assert_eq!(held.as_ref().expect("buffers").groups.len(), 1, "reused texture reuses cached bind group");
        convert(shared, &mut held, &tex, false, &mut nv12).expect("nv12");
        assert_eq!(held.as_ref().expect("buffers").groups.len(), 1);
        let y_len = (width * height) as usize;
        let uv_len = y_len / 4;
        assert_eq!(&planar_a[..y_len], &nv12[..y_len]);
        for i in 0..uv_len {
            assert_eq!(planar_a[y_len + i], nv12[y_len + i * 2]);
            assert_eq!(planar_a[y_len + uv_len + i], nv12[y_len + i * 2 + 1]);
        }
        let luma = |r: i32, g: i32, b: i32| (16 + ((187 * r + 629 * g + 63 * b + 512) >> 10)) as u8;
        for y in 0..height as usize {
            for x in 0..width as usize {
                let p = &rgba[(y * width as usize + x) * 4..];
                assert_eq!(planar_a[y * width as usize + x], luma(p[0] as i32, p[1] as i32, p[2] as i32));
            }
        }
    }
}
