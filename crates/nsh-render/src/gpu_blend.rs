use std::sync::{OnceLock, mpsc};

use crate::{
    blend::{LINEAR_TO_SRGB, SRGB_TO_LINEAR},
    gpu_context::SharedGpuContext,
};

pub(crate) const BATCH: usize = 16;
const WORKGROUP_X: u32 = 16;
const WORKGROUP_Y: u32 = 4;
const CLEAR: u32 = 1;
const TO_PIXELS: u32 = 2;
const TO_TARGET: u32 = 4;
const PARAMS_BYTES: u64 = 96;
const DUMMY_BYTES: u64 = 16;
const MAX_CACHED_GROUPS: usize = 8;

struct Pipeline {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    srgb_to_linear: wgpu::Buffer,
    linear_to_srgb: wgpu::Buffer,
}

pub(crate) struct BlendBuffers {
    size: (u32, u32),
    sums: wgpu::Buffer,
    sums_full: bool,
    pixels: wgpu::Buffer,
    readback: wgpu::Buffer,
    pixels_full: bool,
    params: wgpu::Buffer,
    pub(crate) target: wgpu::Texture,
    target_view: wgpu::TextureView,
    groups: Vec<(Vec<wgpu::Texture>, wgpu::BindGroup)>,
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

fn srgb_to_linear_words() -> Vec<u32> {
    SRGB_TO_LINEAR.iter().map(|&level| u32::from(level)).collect()
}

fn linear_to_srgb_words() -> Vec<u32> {
    LINEAR_TO_SRGB.as_chunks::<4>().0.iter().map(|bytes| u32::from_le_bytes(*bytes)).collect()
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
        let uniform = || wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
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
            entry(16, storage(false)),
            entry(17, uniform()),
            entry(18, uniform()),
            entry(19, storage(true)),
            entry(20, storage(false)),
            entry(
                21,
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
        let srgb_to_linear = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("nsh blend srgb_to_linear"),
            contents: bytemuck::cast_slice(&srgb_to_linear_words()),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let linear_to_srgb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("nsh blend linear_to_srgb"),
            contents: bytemuck::cast_slice(&linear_to_srgb_words()),
            usage: wgpu::BufferUsages::STORAGE,
        });
        Pipeline { pipeline, layout, srgb_to_linear, linear_to_srgb }
    })
}

fn make_buffer(device: &wgpu::Device, label: &str, bytes: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes, usage, mapped_at_creation: false })
}

fn buffers<'a>(
    device: &wgpu::Device,
    held: &'a mut Option<BlendBuffers>,
    size: (u32, u32),
    need_sums: bool,
    need_pixels: bool,
) -> &'a mut BlendBuffers {
    let pixels = u64::from(size.0) * u64::from(size.1);
    if held.as_ref().is_none_or(|buffers| buffers.size != size) {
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
        let target_view = target.create_view(&Default::default());
        *held = Some(BlendBuffers {
            size,
            sums: make_buffer(
                device,
                "nsh blend sums",
                if need_sums { pixels * 16 } else { DUMMY_BYTES },
                wgpu::BufferUsages::STORAGE,
            ),
            sums_full: need_sums,
            pixels: make_buffer(
                device,
                "nsh blend pixels",
                if need_pixels { pixels * 4 } else { DUMMY_BYTES },
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            ),
            readback: make_buffer(
                device,
                "nsh blend readback",
                if need_pixels { pixels * 4 } else { DUMMY_BYTES },
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            pixels_full: need_pixels,
            params: make_buffer(
                device,
                "nsh blend params",
                PARAMS_BYTES,
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            ),
            target,
            target_view,
            groups: Vec::new(),
        });
    }
    let buffers = held.as_mut().expect("the buffers were just made");
    if need_sums && !buffers.sums_full {
        buffers.sums = make_buffer(device, "nsh blend sums", pixels * 16, wgpu::BufferUsages::STORAGE);
        buffers.sums_full = true;
        buffers.groups.clear();
    }
    if need_pixels && !buffers.pixels_full {
        buffers.pixels = make_buffer(
            device,
            "nsh blend pixels",
            pixels * 4,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        buffers.readback = make_buffer(
            device,
            "nsh blend readback",
            pixels * 4,
            wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        );
        buffers.pixels_full = true;
        buffers.groups.clear();
    }
    buffers
}

impl BlendBuffers {
    fn group(&mut self, device: &wgpu::Device, pipeline: &Pipeline, frames: &[wgpu::Texture]) -> &wgpu::BindGroup {
        if let Some(index) = self.groups.iter().position(|(cached, _)| cached.as_slice() == frames) {
            return &self.groups[index].1;
        }
        let views: Vec<_> =
            (0..BATCH).map(|index| frames[index.min(frames.len() - 1)].create_view(&Default::default())).collect();
        let mut entries: Vec<_> = views
            .iter()
            .enumerate()
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect();
        entries.extend([
            wgpu::BindGroupEntry { binding: 16, resource: self.sums.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 17, resource: self.params.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 18, resource: pipeline.srgb_to_linear.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 19, resource: pipeline.linear_to_srgb.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 20, resource: self.pixels.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 21, resource: wgpu::BindingResource::TextureView(&self.target_view) },
        ]);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nsh blend"),
            layout: &pipeline.layout,
            entries: &entries,
        });
        if self.groups.len() >= MAX_CACHED_GROUPS {
            self.groups.remove(0);
        }
        self.groups.push((frames.to_vec(), group));
        &self.groups.last().expect("group inserted").1
    }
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
    let need_sums = !batch.first || batch.resolve.is_none();
    let need_pixels = batch.resolve == Some(Resolve::Pixels);
    let buffers = buffers(device, held, (width, height), need_sums, need_pixels);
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
    let group = buffers.group(device, pipeline, batch.frames);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh blend") });
    {
        let mut pass = encoder
            .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("nsh blend"), timestamp_writes: None });
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(width.div_ceil(WORKGROUP_X), height.div_ceil(WORKGROUP_Y), 1);
    }
    if need_pixels {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{blend, gpu::SHARED_TEXTURE_USAGES};

    fn premul_texel(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
        let scale = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
        [scale(r), scale(g), scale(b), a]
    }

    fn cpu_from_premul(frames: &[Vec<u8>], weights: &[u32], total: u32) -> Vec<u8> {
        let len = frames[0].len();
        let mut sums = vec![0u32; len];
        for (frame, &weight) in frames.iter().zip(weights) {
            let mut straight = vec![0u8; len];
            for (src, dst) in frame.as_chunks::<4>().0.iter().zip(straight.as_chunks_mut::<4>().0.iter_mut()) {
                let a = u32::from(src[3]);
                for c in 0..3 {
                    dst[c] = (u32::from(src[c]) * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
                }
                dst[3] = src[3];
            }
            blend::accumulate(&straight, weight, &mut sums, false);
        }
        let mut out = vec![0u8; len];
        blend::resolve(&sums, total, &mut out);
        out
    }

    fn upload_frame(shared: &SharedGpuContext, width: u32, height: u32, rgba: &[u8]) -> wgpu::Texture {
        let tex = shared.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("blend test"),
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
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        tex
    }

    #[test]
    fn a_16_frame_batch_blends_in_one_dispatch_matching_cpu_for_opaque_and_translucent_pixels() {
        let Ok(shared) = SharedGpuContext::get() else {
            return;
        };
        assert_eq!(BATCH, 16);
        let (width, height) = (16u32, 8u32);
        let mut raw_frames = Vec::new();
        let mut textures = Vec::new();
        let weights: Vec<u32> = (1..=16).map(|i| (i % 4) + 1).collect();
        let total: u32 = weights.iter().sum();
        for f in 0..16u32 {
            let mut rgba = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                for x in 0..width {
                    let a = match (x + y + f) % 5 {
                        0 => 0,
                        1 | 2 => 255,
                        3 => 128,
                        _ => ((x * 19 + f * 13) & 255) as u8,
                    };
                    let r = ((x * 17 + f * 29) & 255) as u8;
                    let g = ((y * 31 + f * 11) & 255) as u8;
                    let b = (((x + y) * 23 + f * 7) & 255) as u8;
                    rgba.extend_from_slice(&premul_texel(r, g, b, a));
                }
            }
            textures.push(upload_frame(shared, width, height, &rgba));
            raw_frames.push(rgba);
        }
        let expected = cpu_from_premul(&raw_frames, &weights, total);
        let mut held = None;
        let batch = Batch { frames: &textures, weights: &weights, total, first: true, resolve: Some(Resolve::Pixels) };
        let sub = super::blend(shared, &mut held, &batch).expect("blend 1").expect("submission");
        let mut out_a = vec![0u8; (width * height * 4) as usize];
        read_pixels(shared, &mut held, sub, &mut out_a).expect("read 1");
        assert_eq!(out_a, expected);

        let sub2 = super::blend(shared, &mut held, &batch).expect("blend 2").expect("submission");
        let mut out_b = vec![0u8; (width * height * 4) as usize];
        read_pixels(shared, &mut held, sub2, &mut out_b).expect("read 2");
        assert_eq!(out_b, expected);
    }

    #[test]
    fn multi_batch_over_16_frames_matches_cpu_blend() {
        let Ok(shared) = SharedGpuContext::get() else {
            return;
        };
        let (width, height) = (16u32, 8u32);
        let count = 20usize;
        let weights: Vec<u32> = (0..count).map(|i| (i as u32 % 3) + 1).collect();
        let total: u32 = weights.iter().sum();
        let mut raw_frames = Vec::new();
        let mut textures = Vec::new();
        for f in 0..count as u32 {
            let mut rgba = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                for x in 0..width {
                    let a = if (x + f) % 3 == 0 { 255 } else { ((y * 37 + f * 17) & 255) as u8 };
                    let r = ((x * 23 + f * 13) & 255) as u8;
                    let g = ((y * 19 + f * 7) & 255) as u8;
                    let b = (((x + y) * 11 + f * 31) & 255) as u8;
                    rgba.extend_from_slice(&premul_texel(r, g, b, a));
                }
            }
            textures.push(upload_frame(shared, width, height, &rgba));
            raw_frames.push(rgba);
        }
        let expected = cpu_from_premul(&raw_frames, &weights, total);
        let mut held = None;
        let first = Batch { frames: &textures[..BATCH], weights: &weights[..BATCH], total, first: true, resolve: None };
        super::blend(shared, &mut held, &first).expect("batch 1");
        let second = Batch {
            frames: &textures[BATCH..],
            weights: &weights[BATCH..],
            total,
            first: false,
            resolve: Some(Resolve::Pixels),
        };
        let sub = super::blend(shared, &mut held, &second).expect("batch 2").expect("submission");
        let mut out = vec![0u8; (width * height * 4) as usize];
        read_pixels(shared, &mut held, sub, &mut out).expect("read");
        assert_eq!(out, expected);
    }
}
