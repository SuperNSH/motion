use std::sync::OnceLock;

use nsh_scene::display::LayerFilter;

use crate::{gpu::SHARED_TEXTURE_USAGES, gpu_context::SharedGpuContext};

const WG_X: u32 = 16;
const WG_Y: u32 = 8;
const MAX_ATLAS_WIDTH: u32 = 4096;
const MAX_ATLAS_HEIGHT: u32 = 4096;
const MAX_COMPUTE_SIGMA: f32 = 32.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DispatchInfo {
    inv_src_w: f32,
    inv_src_h: f32,
    inv_aux_w: f32,
    inv_aux_h: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TileJob {
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
    dst_x: u32,
    dst_y: u32,
    dst_w: u32,
    dst_h: u32,
    tap_offset: u32,
    tap_count: u32,
    center_weight: f32,
    max_delta: f32,
    offset_x: f32,
    offset_y: f32,
    color_r: f32,
    color_g: f32,
    color_b: f32,
    color_a: f32,
    cm_offset: u32,
    cm_count: u32,
    scale_factor: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
}

struct Pipelines {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    down_box: wgpu::ComputePipeline,
    blur_h: wgpu::ComputePipeline,
    blur_v: wgpu::ComputePipeline,
    up_rgba: wgpu::ComputePipeline,
    ds_h: wgpu::ComputePipeline,
    ds_v_alpha: wgpu::ComputePipeline,
    up_ds_composite: wgpu::ComputePipeline,
    ds_v_composite: wgpu::ComputePipeline,
    color_matrix: wgpu::ComputePipeline,
    copy_tiles: wgpu::ComputePipeline,
}

pub(crate) struct FilterAtlas {
    size: (u32, u32),
    small_size: (u32, u32),
    textures: [wgpu::Texture; 3],
    views: [wgpu::TextureView; 3],
    small_views: [wgpu::TextureView; 2],
    info_full: wgpu::Buffer,
    info_small: wgpu::Buffer,
    jobs_buf: wgpu::Buffer,
    jobs_cap: u64,
    taps_buf: wgpu::Buffer,
    taps_cap: u64,
    mats_buf: wgpu::Buffer,
    mats_cap: u64,
}

impl FilterAtlas {
    pub(crate) fn src_texture(&self) -> &wgpu::Texture {
        &self.textures[0]
    }
}

pub(crate) struct FilterTile {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) scale: (f32, f32),
    pub(crate) filters: Vec<LayerFilter>,
}

fn pipelines(device: &wgpu::Device) -> &'static Pipelines {
    static PIPELINES: OnceLock<Pipelines> = OnceLock::new();
    PIPELINES.get_or_init(|| {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nsh filter"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu_filter.wgsl").into()),
        });
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let sampled = || wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let storage_ro = || wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nsh filter"),
            entries: &[
                entry(0, sampled()),
                entry(1, sampled()),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    3,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
                entry(4, storage_ro()),
                entry(5, storage_ro()),
                entry(6, storage_ro()),
                entry(
                    7,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nsh filter"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make = |name: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nsh filter linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Pipelines {
            layout,
            sampler,
            down_box: make("down_box"),
            blur_h: make("blur_h"),
            blur_v: make("blur_v"),
            up_rgba: make("up_rgba"),
            ds_h: make("ds_h"),
            ds_v_alpha: make("ds_v_alpha"),
            up_ds_composite: make("up_ds_composite"),
            ds_v_composite: make("ds_v_composite"),
            color_matrix: make("color_matrix"),
            copy_tiles: make("copy_tiles"),
        }
    })
}

fn make_storage(device: &wgpu::Device, label: &str, bytes: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.max(64),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn make_atlas_tex(
    device: &wgpu::Device,
    label: &str,
    (width, height): (u32, u32),
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    })
}

fn make_info_buf(device: &wgpu::Device, queue: &wgpu::Queue, info: DispatchInfo) -> wgpu::Buffer {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nsh filter info"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buf, 0, bytemuck::bytes_of(&info));
    buf
}

// why: power-of-two atlas dimensions keep 1/size exact in IEEE-754 float so sampling never depends on worker history.
fn pow2_dim(v: u32, max_dim: u32) -> u32 {
    v.max(64).next_power_of_two().min(max_dim)
}

pub(crate) fn max_atlas_side(device: &wgpu::Device) -> u32 {
    device.limits().max_texture_dimension_2d.min(MAX_ATLAS_WIDTH).min(MAX_ATLAS_HEIGHT)
}

pub(crate) fn clamp_atlas_size(needed: (u32, u32), max_side: u32) -> (u32, u32) {
    (pow2_dim(needed.0, max_side), pow2_dim(needed.1, max_side))
}

pub(crate) fn prepare_atlas<'a>(
    shared: &SharedGpuContext,
    held: &'a mut Option<FilterAtlas>,
    needed: (u32, u32),
) -> &'a mut FilterAtlas {
    let device = shared.device();
    let max_side = max_atlas_side(device);
    let (alloc_w, alloc_h) = clamp_atlas_size(needed, max_side);
    let grows = held.as_ref().is_none_or(|a| a.size.0 < alloc_w || a.size.1 < alloc_h);
    if grows {
        let size = (
            held.as_ref().map_or(alloc_w, |a| a.size.0.max(alloc_w)).min(max_side),
            held.as_ref().map_or(alloc_h, |a| a.size.1.max(alloc_h)).min(max_side),
        );
        let small_limit = (max_side / 2).max(64);
        let small_size = (pow2_dim(size.0 / 2, small_limit), pow2_dim(size.1 / 2, small_limit));
        let usage = SHARED_TEXTURE_USAGES | wgpu::TextureUsages::STORAGE_BINDING;
        let small_usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING;
        let t0 = make_atlas_tex(device, "nsh filter atlas 0", size, usage);
        let t1 = make_atlas_tex(device, "nsh filter atlas 1", size, usage);
        let t2 = make_atlas_tex(device, "nsh filter atlas 2", size, usage);
        let s0 = make_atlas_tex(device, "nsh filter small 0", small_size, small_usage);
        let s1 = make_atlas_tex(device, "nsh filter small 1", small_size, small_usage);
        let views = [
            t0.create_view(&Default::default()),
            t1.create_view(&Default::default()),
            t2.create_view(&Default::default()),
        ];
        let small_views = [s0.create_view(&Default::default()), s1.create_view(&Default::default())];
        // why: wgpu zero-fills a texture it never wrote before sampling it, which would erase what Skia drew.
        let mut clear_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        clear_enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nsh filter atlas init"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &views[0],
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
        shared.queue().submit([clear_enc.finish()]);
        let info_full = make_info_buf(
            device,
            shared.queue(),
            DispatchInfo {
                inv_src_w: 1.0 / size.0 as f32,
                inv_src_h: 1.0 / size.1 as f32,
                inv_aux_w: 1.0 / size.0 as f32,
                inv_aux_h: 1.0 / size.1 as f32,
            },
        );
        let info_small = make_info_buf(
            device,
            shared.queue(),
            DispatchInfo {
                inv_src_w: 1.0 / small_size.0 as f32,
                inv_src_h: 1.0 / small_size.1 as f32,
                inv_aux_w: 1.0 / size.0 as f32,
                inv_aux_h: 1.0 / size.1 as f32,
            },
        );
        *held = Some(FilterAtlas {
            size,
            small_size,
            textures: [t0, t1, t2],
            views,
            small_views,
            info_full,
            info_small,
            jobs_buf: make_storage(device, "nsh filter jobs", 16384),
            jobs_cap: 16384,
            taps_buf: make_storage(device, "nsh filter taps", 16384),
            taps_cap: 16384,
            mats_buf: make_storage(device, "nsh filter mats", 4096),
            mats_cap: 4096,
        });
    }
    held.as_mut().expect("atlas allocated")
}

fn downscale_factor(sigma_x: f32, sigma_y: f32) -> u32 {
    let min_s = sigma_x.min(sigma_y);
    if min_s >= 12.0 {
        4
    } else if min_s >= 4.0 {
        2
    } else {
        1
    }
}

fn effective_sigma(sigma: f32, ds: u32) -> f32 {
    if ds <= 1 {
        return sigma;
    }
    let filter_var = (3 * ds * ds - 1) as f32 / 12.0;
    (sigma * sigma - filter_var).max(0.0).sqrt() / ds as f32
}

fn gaussian_taps(sigma: f32) -> (f32, f32, Vec<[f32; 4]>, u32) {
    if sigma <= 0.01 {
        return (1.0, 0.0, Vec::new(), 0);
    }
    let radius = (sigma * 3.0).ceil().max(1.0) as usize;
    let inv_two_sigma2 = 0.5 / (sigma * sigma);
    let mut raw = Vec::with_capacity(radius + 1);
    let mut total = 0.0f64;
    for k in 0..=radius {
        let w = (-(k as f64 * k as f64) * f64::from(inv_two_sigma2)).exp();
        raw.push(w);
        total += if k == 0 { w } else { w * 2.0 };
    }
    let inv_total = 1.0 / total;
    let center = (raw[0] * inv_total) as f32;
    let pair_count = radius.div_ceil(2);
    let mut pairs = Vec::with_capacity(pair_count);
    let mut max_delta = 0.0f32;
    for j in 0..pair_count {
        let i1 = 2 * j + 1;
        let i2 = 2 * j + 2;
        let w1 = raw[i1] * inv_total;
        let w2 = if i2 <= radius { raw[i2] * inv_total } else { 0.0 };
        let w = w1 + w2;
        let delta = if w > 0.0 { (i1 as f64 * w1 + i2 as f64 * w2) / w } else { i1 as f64 } as f32;
        max_delta = max_delta.max(delta);
        pairs.push((delta, w as f32));
    }
    let mut packed = Vec::with_capacity(pairs.len().div_ceil(2));
    for chunk in pairs.chunks(2) {
        let (d0, w0) = chunk[0];
        let (d1, w1) = chunk.get(1).copied().unwrap_or((0.0, 0.0));
        packed.push([d0, w0, d1, w1]);
    }
    (center, max_delta, packed, pairs.len() as u32)
}

pub(crate) fn supported_filters(filters: &[LayerFilter], scale: (f32, f32)) -> bool {
    let s = scale.0.max(scale.1);
    if !s.is_finite() || s <= 0.0 {
        return false;
    }
    let mut has_spatial = false;
    for filter in filters {
        match *filter {
            LayerFilter::Blur { sigma } => {
                if !sigma.is_finite() || sigma * s > MAX_COMPUTE_SIGMA {
                    return false;
                }
                if sigma > 0.01 {
                    has_spatial = true;
                }
            }
            LayerFilter::DropShadow { offset_x, offset_y, sigma, .. } => {
                if !offset_x.is_finite() || !offset_y.is_finite() || !sigma.is_finite() || sigma * s > MAX_COMPUTE_SIGMA
                {
                    return false;
                }
                has_spatial = true;
            }
            LayerFilter::ColorMatrix(m) => {
                if !m.iter().all(|v| v.is_finite()) || [m[4], m[9], m[14], m[19]].iter().any(|&v| v != 0.0) {
                    return false;
                }
            }
        }
    }
    has_spatial
}

#[derive(Clone, Copy)]
enum Op {
    ColorMatrix { cm_offset: u32, cm_count: u32 },
    Blur { sigma_x: f32, sigma_y: f32 },
    DropShadow { dx: f32, dy: f32, sigma_x: f32, sigma_y: f32, color: [f32; 4] },
}

fn compile_ops(filters: &[LayerFilter], scale: (f32, f32), mats: &mut Vec<[f32; 4]>) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut pending_cm_start: Option<u32> = None;
    let mut pending_cm_count = 0u32;
    let flush_cm = |ops: &mut Vec<Op>, start: &mut Option<u32>, count: &mut u32| {
        if let Some(offset) = start.take() {
            ops.push(Op::ColorMatrix { cm_offset: offset, cm_count: *count });
            *count = 0;
        }
    };
    for filter in filters {
        match *filter {
            LayerFilter::ColorMatrix(m) => {
                if pending_cm_start.is_none() {
                    pending_cm_start = Some(mats.len() as u32);
                }
                mats.push([m[0], m[1], m[2], m[3]]);
                mats.push([m[5], m[6], m[7], m[8]]);
                mats.push([m[10], m[11], m[12], m[13]]);
                mats.push([m[15], m[16], m[17], m[18]]);
                mats.push([m[4], m[9], m[14], m[19]]);
                pending_cm_count += 1;
            }
            LayerFilter::Blur { sigma } if sigma > 0.01 => {
                flush_cm(&mut ops, &mut pending_cm_start, &mut pending_cm_count);
                ops.push(Op::Blur { sigma_x: sigma * scale.0, sigma_y: sigma * scale.1 });
            }
            LayerFilter::Blur { .. } => {}
            LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => {
                flush_cm(&mut ops, &mut pending_cm_start, &mut pending_cm_count);
                ops.push(Op::DropShadow {
                    dx: offset_x * scale.0,
                    dy: offset_y * scale.1,
                    sigma_x: sigma * scale.0,
                    sigma_y: sigma * scale.1,
                    color: [
                        f32::from(color.r) / 255.0,
                        f32::from(color.g) / 255.0,
                        f32::from(color.b) / 255.0,
                        f32::from(color.a) / 255.0,
                    ],
                });
            }
        }
    }
    flush_cm(&mut ops, &mut pending_cm_start, &mut pending_cm_count);
    ops
}

fn ensure_storage(device: &wgpu::Device, buf: &mut wgpu::Buffer, cap: &mut u64, label: &str, needed: u64) {
    if *cap < needed {
        let next = needed.max(64).next_power_of_two();
        *buf = make_storage(device, label, next);
        *cap = next;
    }
}

#[derive(Clone, Copy)]
enum TexRef {
    Full(usize),
    Small(usize),
}

#[derive(Clone, Copy)]
enum PassKind {
    ColorMatrix,
    DownBox,
    BlurH,
    BlurV,
    UpRgba,
    DsH,
    DsVAlpha,
    UpDsComposite,
    DsVComposite,
    Copy,
}

struct PlannedDispatch {
    kind: PassKind,
    src: TexRef,
    aux: TexRef,
    dst: TexRef,
    use_small_info: bool,
    job_start: u32,
    job_count: u32,
    max_w: u32,
    max_h: u32,
}

fn align_jobs(jobs: &mut Vec<TileJob>) {
    // why: TileJob is 96 bytes; 8 entries = 768 bytes, satisfying wgpu's 256-byte storage offset alignment.
    let rem = jobs.len() % 8;
    if rem != 0 {
        jobs.resize(jobs.len() + (8 - rem), bytemuck::Zeroable::zeroed());
    }
}

fn pack_small(sizes: &[(u32, u32)], limit: (u32, u32)) -> Option<Vec<(u32, u32)>> {
    let mut out = vec![(0u32, 0u32); sizes.len()];
    let mut cx = 0u32;
    let mut cy = 0u32;
    let mut shelf = 0u32;
    for (idx, &(w, h)) in sizes.iter().enumerate() {
        if cx + w > limit.0 {
            cx = 0;
            cy += shelf + 1;
            shelf = 0;
        }
        if cy + h > limit.1 {
            return None;
        }
        out[idx] = (cx, cy);
        cx += w + 1;
        shelf = shelf.max(h);
    }
    Some(out)
}

fn zero_job() -> TileJob {
    bytemuck::Zeroable::zeroed()
}

pub(crate) fn run(shared: &SharedGpuContext, atlas: &mut FilterAtlas, tiles: &[FilterTile]) -> wgpu::Texture {
    let device = shared.device();
    let queue = shared.queue();
    let pipes = pipelines(device);

    let mut mats: Vec<[f32; 4]> = Vec::new();
    let tile_ops: Vec<Vec<Op>> = tiles.iter().map(|tile| compile_ops(&tile.filters, tile.scale, &mut mats)).collect();
    let max_steps = tile_ops.iter().map(Vec::len).max().unwrap_or(0);
    if max_steps == 0 {
        return atlas.textures[0].clone();
    }

    let mut slot = vec![0usize; tiles.len()];
    let mut jobs: Vec<TileJob> = Vec::new();
    let mut taps: Vec<[f32; 4]> = Vec::new();
    let mut dispatches: Vec<PlannedDispatch> = Vec::new();

    for step in 0..max_steps {
        let mut by_kind_src: Vec<(u8, usize, usize)> = Vec::new();
        for (i, ops) in tile_ops.iter().enumerate() {
            if let Some(op) = ops.get(step) {
                let kind_id = match op {
                    Op::ColorMatrix { .. } => 0,
                    Op::Blur { .. } => 1,
                    Op::DropShadow { .. } => 2,
                };
                by_kind_src.push((kind_id, slot[i], i));
            }
        }
        for src in 0..3usize {
            let tmp = (src + 1) % 3;
            let dst = (src + 2) % 3;

            let cm_indices: Vec<usize> =
                by_kind_src.iter().filter_map(|&(k, s, i)| (k == 0 && s == src).then_some(i)).collect();
            if !cm_indices.is_empty() {
                align_jobs(&mut jobs);
                let job_start = jobs.len() as u32;
                let (mut max_w, mut max_h) = (0u32, 0u32);
                for &i in &cm_indices {
                    let Op::ColorMatrix { cm_offset, cm_count } = tile_ops[i][step] else {
                        unreachable!();
                    };
                    let t = &tiles[i];
                    max_w = max_w.max(t.w);
                    max_h = max_h.max(t.h);
                    jobs.push(TileJob {
                        src_x: t.x,
                        src_y: t.y,
                        src_w: t.w,
                        src_h: t.h,
                        dst_x: t.x,
                        dst_y: t.y,
                        dst_w: t.w,
                        dst_h: t.h,
                        cm_offset,
                        cm_count,
                        ..zero_job()
                    });
                    slot[i] = dst;
                }
                dispatches.push(PlannedDispatch {
                    kind: PassKind::ColorMatrix,
                    src: TexRef::Full(src),
                    aux: TexRef::Full(src),
                    dst: TexRef::Full(dst),
                    use_small_info: false,
                    job_start,
                    job_count: cm_indices.len() as u32,
                    max_w,
                    max_h,
                });
            }

            let blur_indices: Vec<usize> =
                by_kind_src.iter().filter_map(|&(k, s, i)| (k == 1 && s == src).then_some(i)).collect();
            if !blur_indices.is_empty() {
                let mut small_list: Vec<(usize, u32, u32, u32)> = Vec::new();
                let mut full_list: Vec<usize> = Vec::new();
                for &i in &blur_indices {
                    let Op::Blur { sigma_x, sigma_y } = tile_ops[i][step] else {
                        unreachable!();
                    };
                    let ds = downscale_factor(sigma_x, sigma_y);
                    let t = &tiles[i];
                    if ds > 1 && t.w >= ds * 2 && t.h >= ds * 2 {
                        small_list.push((i, ds, t.w.div_ceil(ds), t.h.div_ceil(ds)));
                    } else {
                        full_list.push(i);
                    }
                }
                let small_sizes: Vec<(u32, u32)> = small_list.iter().map(|&(_, _, sw, sh)| (sw, sh)).collect();
                let small_packed =
                    if !small_list.is_empty() { pack_small(&small_sizes, atlas.small_size) } else { None };
                if small_packed.is_none() {
                    for (i, _, _, _) in small_list.drain(..) {
                        full_list.push(i);
                    }
                }

                if let Some(coords) = small_packed {
                    align_jobs(&mut jobs);
                    let job_start_d = jobs.len() as u32;
                    let (mut max_sw, mut max_sh) = (0u32, 0u32);
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let t = &tiles[i];
                        max_sw = max_sw.max(sw);
                        max_sh = max_sh.max(sh);
                        jobs.push(TileJob {
                            src_x: t.x,
                            src_y: t.y,
                            src_w: t.w,
                            src_h: t.h,
                            dst_x: sx,
                            dst_y: sy,
                            dst_w: sw,
                            dst_h: sh,
                            scale_factor: ds,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::DownBox,
                        src: TexRef::Full(src),
                        aux: TexRef::Full(src),
                        dst: TexRef::Small(0),
                        use_small_info: false,
                        job_start: job_start_d,
                        job_count: small_list.len() as u32,
                        max_w: max_sw,
                        max_h: max_sh,
                    });

                    align_jobs(&mut jobs);
                    let job_start_h = jobs.len() as u32;
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let Op::Blur { sigma_x, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(effective_sigma(sigma_x, ds));
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        jobs.push(TileJob {
                            src_x: sx,
                            src_y: sy,
                            src_w: sw,
                            src_h: sh,
                            dst_x: sx,
                            dst_y: sy,
                            dst_w: sw,
                            dst_h: sh,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::BlurH,
                        src: TexRef::Small(0),
                        aux: TexRef::Small(0),
                        dst: TexRef::Small(1),
                        use_small_info: true,
                        job_start: job_start_h,
                        job_count: small_list.len() as u32,
                        max_w: max_sw,
                        max_h: max_sh,
                    });

                    align_jobs(&mut jobs);
                    let job_start_v = jobs.len() as u32;
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let Op::Blur { sigma_y, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(effective_sigma(sigma_y, ds));
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        jobs.push(TileJob {
                            src_x: sx,
                            src_y: sy,
                            src_w: sw,
                            src_h: sh,
                            dst_x: sx,
                            dst_y: sy,
                            dst_w: sw,
                            dst_h: sh,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::BlurV,
                        src: TexRef::Small(1),
                        aux: TexRef::Small(1),
                        dst: TexRef::Small(0),
                        use_small_info: true,
                        job_start: job_start_v,
                        job_count: small_list.len() as u32,
                        max_w: max_sw,
                        max_h: max_sh,
                    });

                    align_jobs(&mut jobs);
                    let job_start_u = jobs.len() as u32;
                    let (mut max_w, mut max_h) = (0u32, 0u32);
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let t = &tiles[i];
                        max_w = max_w.max(t.w);
                        max_h = max_h.max(t.h);
                        jobs.push(TileJob {
                            src_x: sx,
                            src_y: sy,
                            src_w: sw,
                            src_h: sh,
                            dst_x: t.x,
                            dst_y: t.y,
                            dst_w: t.w,
                            dst_h: t.h,
                            scale_factor: ds,
                            ..zero_job()
                        });
                        slot[i] = dst;
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::UpRgba,
                        src: TexRef::Small(0),
                        aux: TexRef::Small(0),
                        dst: TexRef::Full(dst),
                        use_small_info: true,
                        job_start: job_start_u,
                        job_count: small_list.len() as u32,
                        max_w,
                        max_h,
                    });
                }

                if !full_list.is_empty() {
                    align_jobs(&mut jobs);
                    let job_start_h = jobs.len() as u32;
                    let (mut max_w, mut max_h) = (0u32, 0u32);
                    for &i in &full_list {
                        let Op::Blur { sigma_x, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(sigma_x);
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        let t = &tiles[i];
                        max_w = max_w.max(t.w);
                        max_h = max_h.max(t.h);
                        jobs.push(TileJob {
                            src_x: t.x,
                            src_y: t.y,
                            src_w: t.w,
                            src_h: t.h,
                            dst_x: t.x,
                            dst_y: t.y,
                            dst_w: t.w,
                            dst_h: t.h,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::BlurH,
                        src: TexRef::Full(src),
                        aux: TexRef::Full(src),
                        dst: TexRef::Full(tmp),
                        use_small_info: false,
                        job_start: job_start_h,
                        job_count: full_list.len() as u32,
                        max_w,
                        max_h,
                    });

                    align_jobs(&mut jobs);
                    let job_start_v = jobs.len() as u32;
                    for &i in &full_list {
                        let Op::Blur { sigma_y, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(sigma_y);
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        let t = &tiles[i];
                        jobs.push(TileJob {
                            src_x: t.x,
                            src_y: t.y,
                            src_w: t.w,
                            src_h: t.h,
                            dst_x: t.x,
                            dst_y: t.y,
                            dst_w: t.w,
                            dst_h: t.h,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            ..zero_job()
                        });
                        slot[i] = dst;
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::BlurV,
                        src: TexRef::Full(tmp),
                        aux: TexRef::Full(tmp),
                        dst: TexRef::Full(dst),
                        use_small_info: false,
                        job_start: job_start_v,
                        job_count: full_list.len() as u32,
                        max_w,
                        max_h,
                    });
                }
            }

            let ds_indices: Vec<usize> =
                by_kind_src.iter().filter_map(|&(k, s, i)| (k == 2 && s == src).then_some(i)).collect();
            if !ds_indices.is_empty() {
                let mut small_list: Vec<(usize, u32, u32, u32)> = Vec::new();
                let mut full_list: Vec<usize> = Vec::new();
                for &i in &ds_indices {
                    let Op::DropShadow { sigma_x, sigma_y, .. } = tile_ops[i][step] else {
                        unreachable!();
                    };
                    let ds = downscale_factor(sigma_x, sigma_y);
                    let t = &tiles[i];
                    if ds > 1 && t.w >= ds * 2 && t.h >= ds * 2 {
                        small_list.push((i, ds, t.w.div_ceil(ds), t.h.div_ceil(ds)));
                    } else {
                        full_list.push(i);
                    }
                }
                let small_sizes: Vec<(u32, u32)> = small_list.iter().map(|&(_, _, sw, sh)| (sw, sh)).collect();
                let small_packed =
                    if !small_list.is_empty() { pack_small(&small_sizes, atlas.small_size) } else { None };
                if small_packed.is_none() {
                    for (i, _, _, _) in small_list.drain(..) {
                        full_list.push(i);
                    }
                }

                if let Some(coords) = small_packed {
                    align_jobs(&mut jobs);
                    let job_start_d = jobs.len() as u32;
                    let (mut max_sw, mut max_sh) = (0u32, 0u32);
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let t = &tiles[i];
                        max_sw = max_sw.max(sw);
                        max_sh = max_sh.max(sh);
                        jobs.push(TileJob {
                            src_x: t.x,
                            src_y: t.y,
                            src_w: t.w,
                            src_h: t.h,
                            dst_x: sx,
                            dst_y: sy,
                            dst_w: sw,
                            dst_h: sh,
                            scale_factor: ds,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::DownBox,
                        src: TexRef::Full(src),
                        aux: TexRef::Full(src),
                        dst: TexRef::Small(0),
                        use_small_info: false,
                        job_start: job_start_d,
                        job_count: small_list.len() as u32,
                        max_w: max_sw,
                        max_h: max_sh,
                    });

                    align_jobs(&mut jobs);
                    let job_start_h = jobs.len() as u32;
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let Op::DropShadow { sigma_x, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(effective_sigma(sigma_x, ds));
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        jobs.push(TileJob {
                            src_x: sx,
                            src_y: sy,
                            src_w: sw,
                            src_h: sh,
                            dst_x: sx,
                            dst_y: sy,
                            dst_w: sw,
                            dst_h: sh,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::DsH,
                        src: TexRef::Small(0),
                        aux: TexRef::Small(0),
                        dst: TexRef::Small(1),
                        use_small_info: true,
                        job_start: job_start_h,
                        job_count: small_list.len() as u32,
                        max_w: max_sw,
                        max_h: max_sh,
                    });

                    align_jobs(&mut jobs);
                    let job_start_v = jobs.len() as u32;
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let Op::DropShadow { sigma_y, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(effective_sigma(sigma_y, ds));
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        jobs.push(TileJob {
                            src_x: sx,
                            src_y: sy,
                            src_w: sw,
                            src_h: sh,
                            dst_x: sx,
                            dst_y: sy,
                            dst_w: sw,
                            dst_h: sh,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::DsVAlpha,
                        src: TexRef::Small(1),
                        aux: TexRef::Small(1),
                        dst: TexRef::Small(0),
                        use_small_info: true,
                        job_start: job_start_v,
                        job_count: small_list.len() as u32,
                        max_w: max_sw,
                        max_h: max_sh,
                    });

                    align_jobs(&mut jobs);
                    let job_start_u = jobs.len() as u32;
                    let (mut max_w, mut max_h) = (0u32, 0u32);
                    for (&(i, ds, sw, sh), &(sx, sy)) in small_list.iter().zip(&coords) {
                        let Op::DropShadow { dx, dy, color, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let t = &tiles[i];
                        max_w = max_w.max(t.w);
                        max_h = max_h.max(t.h);
                        jobs.push(TileJob {
                            src_x: sx,
                            src_y: sy,
                            src_w: sw,
                            src_h: sh,
                            dst_x: t.x,
                            dst_y: t.y,
                            dst_w: t.w,
                            dst_h: t.h,
                            offset_x: dx,
                            offset_y: dy,
                            color_r: color[0],
                            color_g: color[1],
                            color_b: color[2],
                            color_a: color[3],
                            scale_factor: ds,
                            ..zero_job()
                        });
                        slot[i] = dst;
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::UpDsComposite,
                        src: TexRef::Small(0),
                        aux: TexRef::Full(src),
                        dst: TexRef::Full(dst),
                        use_small_info: true,
                        job_start: job_start_u,
                        job_count: small_list.len() as u32,
                        max_w,
                        max_h,
                    });
                }

                if !full_list.is_empty() {
                    align_jobs(&mut jobs);
                    let job_start_h = jobs.len() as u32;
                    let (mut max_w, mut max_h) = (0u32, 0u32);
                    for &i in &full_list {
                        let Op::DropShadow { dx, sigma_x, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(sigma_x);
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        let t = &tiles[i];
                        max_w = max_w.max(t.w);
                        max_h = max_h.max(t.h);
                        jobs.push(TileJob {
                            src_x: t.x,
                            src_y: t.y,
                            src_w: t.w,
                            src_h: t.h,
                            dst_x: t.x,
                            dst_y: t.y,
                            dst_w: t.w,
                            dst_h: t.h,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            offset_x: dx,
                            ..zero_job()
                        });
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::DsH,
                        src: TexRef::Full(src),
                        aux: TexRef::Full(src),
                        dst: TexRef::Full(tmp),
                        use_small_info: false,
                        job_start: job_start_h,
                        job_count: full_list.len() as u32,
                        max_w,
                        max_h,
                    });

                    align_jobs(&mut jobs);
                    let job_start_v = jobs.len() as u32;
                    for &i in &full_list {
                        let Op::DropShadow { dy, sigma_y, color, .. } = tile_ops[i][step] else {
                            unreachable!();
                        };
                        let (center, max_delta, packed, count) = gaussian_taps(sigma_y);
                        let tap_offset = taps.len() as u32;
                        taps.extend_from_slice(&packed);
                        let t = &tiles[i];
                        jobs.push(TileJob {
                            src_x: t.x,
                            src_y: t.y,
                            src_w: t.w,
                            src_h: t.h,
                            dst_x: t.x,
                            dst_y: t.y,
                            dst_w: t.w,
                            dst_h: t.h,
                            tap_offset,
                            tap_count: count,
                            center_weight: center,
                            max_delta,
                            offset_y: dy,
                            color_r: color[0],
                            color_g: color[1],
                            color_b: color[2],
                            color_a: color[3],
                            ..zero_job()
                        });
                        slot[i] = dst;
                    }
                    dispatches.push(PlannedDispatch {
                        kind: PassKind::DsVComposite,
                        src: TexRef::Full(tmp),
                        aux: TexRef::Full(src),
                        dst: TexRef::Full(dst),
                        use_small_info: false,
                        job_start: job_start_v,
                        job_count: full_list.len() as u32,
                        max_w,
                        max_h,
                    });
                }
            }
        }
    }

    let mut counts = [0usize; 3];
    for &s in &slot {
        counts[s] += 1;
    }
    let final_slot = (0..3).max_by_key(|&s| counts[s]).unwrap_or(0);
    for src in 0..3usize {
        if src == final_slot {
            continue;
        }
        let copy_indices: Vec<usize> = slot.iter().enumerate().filter_map(|(i, &s)| (s == src).then_some(i)).collect();
        if !copy_indices.is_empty() {
            align_jobs(&mut jobs);
            let job_start = jobs.len() as u32;
            let (mut max_w, mut max_h) = (0u32, 0u32);
            for &i in &copy_indices {
                let t = &tiles[i];
                max_w = max_w.max(t.w);
                max_h = max_h.max(t.h);
                jobs.push(TileJob {
                    src_x: t.x,
                    src_y: t.y,
                    src_w: t.w,
                    src_h: t.h,
                    dst_x: t.x,
                    dst_y: t.y,
                    dst_w: t.w,
                    dst_h: t.h,
                    ..zero_job()
                });
            }
            dispatches.push(PlannedDispatch {
                kind: PassKind::Copy,
                src: TexRef::Full(src),
                aux: TexRef::Full(src),
                dst: TexRef::Full(final_slot),
                use_small_info: false,
                job_start,
                job_count: copy_indices.len() as u32,
                max_w,
                max_h,
            });
        }
    }

    if taps.is_empty() {
        taps.push([0.0; 4]);
    }
    if mats.is_empty() {
        mats.push([0.0; 4]);
    }
    let jobs_bytes = bytemuck::cast_slice(&jobs);
    let taps_bytes = bytemuck::cast_slice(&taps);
    let mats_bytes = bytemuck::cast_slice(&mats);
    ensure_storage(device, &mut atlas.jobs_buf, &mut atlas.jobs_cap, "nsh filter jobs", jobs_bytes.len() as u64);
    ensure_storage(device, &mut atlas.taps_buf, &mut atlas.taps_cap, "nsh filter taps", taps_bytes.len() as u64);
    ensure_storage(device, &mut atlas.mats_buf, &mut atlas.mats_cap, "nsh filter mats", mats_bytes.len() as u64);
    queue.write_buffer(&atlas.jobs_buf, 0, jobs_bytes);
    queue.write_buffer(&atlas.taps_buf, 0, taps_bytes);
    queue.write_buffer(&atlas.mats_buf, 0, mats_bytes);

    let view_of = |r: TexRef| match r {
        TexRef::Full(i) => &atlas.views[i],
        TexRef::Small(i) => &atlas.small_views[i],
    };
    let job_stride = std::mem::size_of::<TileJob>() as u64;
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("nsh filter") });
    for d in &dispatches {
        let info_buf = if d.use_small_info { &atlas.info_small } else { &atlas.info_full };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nsh filter"),
            layout: &pipes.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view_of(d.src)) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view_of(d.aux)) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&pipes.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(view_of(d.dst)) },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &atlas.jobs_buf,
                        offset: u64::from(d.job_start) * job_stride,
                        size: wgpu::BufferSize::new(u64::from(d.job_count) * job_stride),
                    }),
                },
                wgpu::BindGroupEntry { binding: 5, resource: atlas.taps_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: atlas.mats_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: info_buf.as_entire_binding() },
            ],
        });
        let pipeline = match d.kind {
            PassKind::ColorMatrix => &pipes.color_matrix,
            PassKind::DownBox => &pipes.down_box,
            PassKind::BlurH => &pipes.blur_h,
            PassKind::BlurV => &pipes.blur_v,
            PassKind::UpRgba => &pipes.up_rgba,
            PassKind::DsH => &pipes.ds_h,
            PassKind::DsVAlpha => &pipes.ds_v_alpha,
            PassKind::UpDsComposite => &pipes.up_ds_composite,
            PassKind::DsVComposite => &pipes.ds_v_composite,
            PassKind::Copy => &pipes.copy_tiles,
        };
        let mut pass = encoder
            .begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("nsh filter"), timestamp_writes: None });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(d.max_w.div_ceil(WG_X), d.max_h.div_ceil(WG_Y), d.job_count);
    }
    // why: compute leaves the output in VK_IMAGE_LAYOUT_GENERAL, while Skia's Vulkan borrow expects COLOR_ATTACHMENT_OPTIMAL.
    if shared.backend() != wgpu::Backend::Metal {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nsh filter layout"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &atlas.views[final_slot],
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    queue.submit([encoder.finish()]);
    atlas.textures[final_slot].clone()
}

#[cfg(test)]
mod tests {
    use nsh_scene::display::{LayerFilter, Rgba};
    use skia_safe::{
        Color, Color4f, Paint as SkPaint, Rect as SkRect, Vector, canvas::SaveLayerRec, color_filters, image_filters,
    };

    use super::*;
    use crate::gpu_lane::GpuLane;

    fn psnr(a: &[u8], b: &[u8]) -> f64 {
        let sq: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
        let mse = sq / a.len() as f64;
        if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
    }

    fn read_tex(shared: &SharedGpuContext, tex: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
        let stride = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = shared.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("filter test read"),
            size: u64::from(stride) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = shared.device().create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let sub = shared.queue().submit([enc.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        shared.device().poll(wgpu::PollType::Wait { submission_index: Some(sub), timeout: None }).expect("poll");
        rx.recv().expect("recv").expect("map");
        let mapped = buf.slice(..).get_mapped_range().expect("range");
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&mapped[y * stride as usize..y * stride as usize + (w * 4) as usize]);
        }
        out
    }

    fn skia_ref(w: i32, h: i32, filters: &[LayerFilter], draw: impl Fn(&skia_safe::Canvas)) -> Vec<u8> {
        let mut surf = skia_safe::surfaces::raster_n32_premul((w, h)).expect("surface");
        let canvas = surf.canvas();
        canvas.clear(Color::TRANSPARENT);
        let mut chain: Option<skia_safe::ImageFilter> = None;
        for f in filters {
            chain = match *f {
                LayerFilter::Blur { sigma } => image_filters::blur((sigma, sigma), None, chain, None),
                LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => image_filters::drop_shadow(
                    Vector::new(offset_x, offset_y),
                    (sigma, sigma),
                    Color4f::from(Color::from_argb(color.a, color.r, color.g, color.b)),
                    None,
                    chain,
                    None,
                ),
                LayerFilter::ColorMatrix(m) => {
                    image_filters::color_filter(color_filters::matrix_row_major(&m, None), chain, None)
                }
            };
        }
        let mut paint = SkPaint::default();
        paint.set_image_filter(chain);
        canvas.save_layer(&SaveLayerRec::default().paint(&paint));
        draw(canvas);
        canvas.restore();
        let mut out = vec![0u8; (w * h * 4) as usize];
        let info =
            skia_safe::ImageInfo::new((w, h), skia_safe::ColorType::RGBA8888, skia_safe::AlphaType::Premul, None);
        assert!(surf.read_pixels(&info, &mut out, (w * 4) as usize, (0, 0)));
        out
    }

    #[test]
    fn gpu_filter_blur_drop_shadow_and_color_matrix_match_skia_above_48_db() {
        let Ok(mut lane) = GpuLane::open() else {
            return;
        };
        let shared = lane.shared();
        let (w, h) = (192u32, 160u32);
        let cm1 =
            [1.08, 0.0, 0.0, 0.0, 0.0, 0.0, 1.08, 0.0, 0.0, 0.0, 0.0, 0.0, 1.08, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let cm2 = [
            1.1574, -0.143, -0.0144, 0.0, 0.0, -0.0426, 1.057, -0.0144, 0.0, 0.0, -0.0426, -0.143, 1.1856, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0, 0.0,
        ];
        let cases: &[(&str, Vec<LayerFilter>)] = &[
            ("blur12", vec![LayerFilter::Blur { sigma: 12.0 }]),
            (
                "blur+ds",
                vec![
                    LayerFilter::Blur { sigma: 8.0 },
                    LayerFilter::DropShadow {
                        offset_x: -10.5,
                        offset_y: 14.0,
                        sigma: 9.0,
                        color: Rgba::new(0, 0, 0, 170),
                    },
                ],
            ),
            (
                "cm+cm+ds",
                vec![
                    LayerFilter::ColorMatrix(cm1),
                    LayerFilter::ColorMatrix(cm2),
                    LayerFilter::DropShadow {
                        offset_x: 0.0,
                        offset_y: 16.0,
                        sigma: 12.0,
                        color: Rgba::new(56, 189, 248, 95),
                    },
                ],
            ),
        ];
        let draw_shape = |canvas: &skia_safe::Canvas| {
            let mut p = SkPaint::default();
            p.set_anti_alias(true);
            p.set_color(Color::from_argb(255, 56, 189, 248));
            canvas.draw_rect(SkRect::from_xywh(60.0, 50.0, 72.0, 60.0), &p);
        };
        let mut held = None;
        for (name, filters) in cases {
            let atlas = prepare_atlas(shared, &mut held, (w, h));
            let src = atlas.src_texture().clone();
            let mut surf = lane.texture_surface(&src).expect("surf");
            surf.canvas().clear(Color::TRANSPARENT);
            draw_shape(surf.canvas());
            assert!(lane.hand_back(&mut surf));
            drop(surf);
            let tile = FilterTile { x: 0, y: 0, w, h, scale: (1.0, 1.0), filters: filters.clone() };
            let out_tex = run(shared, held.as_mut().expect("atlas"), &[tile]);
            let got = read_tex(shared, &out_tex, w, h);
            let expected = skia_ref(w as i32, h as i32, filters, draw_shape);
            let db = psnr(&got, &expected);
            assert!(db >= 48.0, "{name}: {db:.2} dB < 48 dB");
        }
        lane.release_held();
    }

    #[test]
    fn gpu_filter_multi_tile_atlas_has_zero_cross_tile_bleed() {
        let Ok(mut lane) = GpuLane::open() else {
            return;
        };
        let shared = lane.shared();
        let mut held = None;
        let atlas = prepare_atlas(shared, &mut held, (128, 64));
        let src = atlas.src_texture().clone();
        let mut surf = lane.texture_surface(&src).expect("surf");
        surf.canvas().clear(Color::TRANSPARENT);
        let mut red = SkPaint::default();
        red.set_color(Color::from_argb(255, 255, 0, 0));
        surf.canvas().draw_rect(SkRect::from_xywh(0.0, 0.0, 64.0, 64.0), &red);
        assert!(lane.hand_back(&mut surf));
        drop(surf);
        let tiles = [
            FilterTile {
                x: 0,
                y: 0,
                w: 64,
                h: 64,
                scale: (1.0, 1.0),
                filters: vec![LayerFilter::Blur { sigma: 10.0 }],
            },
            FilterTile {
                x: 64,
                y: 0,
                w: 64,
                h: 64,
                scale: (1.0, 1.0),
                filters: vec![LayerFilter::Blur { sigma: 10.0 }],
            },
        ];
        let out_tex = run(shared, held.as_mut().expect("atlas"), &tiles);
        let pixels = read_tex(shared, &out_tex, 128, 64);
        for y in 0..64usize {
            for x in 64..128usize {
                let p = &pixels[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4];
                assert_eq!(p, &[0, 0, 0, 0], "bleed at ({x}, {y}): {p:?}");
            }
        }
        lane.release_held();
    }

    #[test]
    fn gpu_filter_atlas_is_bit_identical_across_different_atlas_sizes() {
        let Ok(mut lane) = GpuLane::open() else {
            return;
        };
        let shared = lane.shared();
        let filters = vec![
            LayerFilter::Blur { sigma: 10.0 },
            LayerFilter::DropShadow { offset_x: -12.5, offset_y: 18.0, sigma: 11.0, color: Rgba::new(0, 0, 0, 170) },
        ];
        let draw_shape = |canvas: &skia_safe::Canvas| {
            let mut p = SkPaint::default();
            p.set_anti_alias(true);
            p.set_color(Color::from_argb(255, 56, 189, 248));
            canvas.draw_rect(SkRect::from_xywh(60.0, 50.0, 72.0, 60.0), &p);
        };
        let mut render_with_alloc = |alloc: (u32, u32)| {
            let mut held = None;
            let atlas = prepare_atlas(shared, &mut held, alloc);
            let src = atlas.src_texture().clone();
            let mut surf = lane.texture_surface(&src).expect("surf");
            surf.canvas().clear(Color::TRANSPARENT);
            draw_shape(surf.canvas());
            assert!(lane.hand_back(&mut surf));
            drop(surf);
            let tile = FilterTile { x: 0, y: 0, w: 192, h: 160, scale: (1.0, 1.0), filters: filters.clone() };
            let out_tex = run(shared, held.as_mut().expect("atlas"), &[tile]);
            read_tex(shared, &out_tex, 192, 160)
        };
        let small = render_with_alloc((192, 160));
        let large = render_with_alloc((2048, 2048));
        lane.release_held();
        assert_eq!(small, large, "different power-of-two atlas allocations must produce bit-identical pixels");
    }

    #[test]
    fn clamp_atlas_size_respects_2048_device_limit() {
        assert_eq!(clamp_atlas_size((3000, 2500), 2048), (2048, 2048));
        assert_eq!(clamp_atlas_size((1000, 1500), 2048), (1024, 2048));
        assert_eq!(clamp_atlas_size((3000, 2500), 4096), (4096, 4096));
    }

    #[test]
    fn supported_filters_rejects_color_matrix_with_nonzero_offsets() {
        let mut with_alpha_offset = [0.0f32; 20];
        with_alpha_offset[0] = 1.0;
        with_alpha_offset[6] = 1.0;
        with_alpha_offset[12] = 1.0;
        with_alpha_offset[18] = 1.0;
        with_alpha_offset[19] = 0.25;
        let filters = [LayerFilter::ColorMatrix(with_alpha_offset), LayerFilter::Blur { sigma: 6.0 }];
        assert!(!supported_filters(&filters, (1.0, 1.0)));

        let mut with_rgb_offset = with_alpha_offset;
        with_rgb_offset[19] = 0.0;
        with_rgb_offset[4] = 0.1;
        let filters_rgb = [LayerFilter::ColorMatrix(with_rgb_offset), LayerFilter::Blur { sigma: 6.0 }];
        assert!(!supported_filters(&filters_rgb, (1.0, 1.0)));
    }
}
