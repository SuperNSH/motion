struct DispatchInfo {
    inv_src_w: f32,
    inv_src_h: f32,
    inv_aux_w: f32,
    inv_aux_h: f32,
}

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

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var aux_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var dst_tex: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(4) var<storage, read> jobs: array<TileJob>;
@group(0) @binding(5) var<storage, read> taps: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> matrices: array<vec4<f32>>;
@group(0) @binding(7) var<uniform> info: DispatchInfo;

fn sample_clamped_x(x: f32, y_uv: f32, py: i32, lo: f32, hi: f32, lo_i: i32, hi_i: i32) -> vec4<f32> {
    if (x >= lo && x <= hi) {
        return textureSampleLevel(src_tex, linear_sampler, vec2<f32>((x + 0.5) * info.inv_src_w, y_uv), 0.0);
    }
    let ix = i32(floor(x));
    let frac = x - f32(ix);
    var c0 = vec4<f32>(0.0);
    var c1 = vec4<f32>(0.0);
    if (ix >= lo_i && ix <= hi_i) {
        c0 = textureLoad(src_tex, vec2<i32>(ix, py), 0);
    }
    if (ix + 1 >= lo_i && ix + 1 <= hi_i) {
        c1 = textureLoad(src_tex, vec2<i32>(ix + 1, py), 0);
    }
    return mix(c0, c1, frac);
}

fn sample_clamped_y(x_uv: f32, px: i32, y: f32, lo: f32, hi: f32, lo_i: i32, hi_i: i32) -> vec4<f32> {
    if (y >= lo && y <= hi) {
        return textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, (y + 0.5) * info.inv_src_h), 0.0);
    }
    let iy = i32(floor(y));
    let frac = y - f32(iy);
    var c0 = vec4<f32>(0.0);
    var c1 = vec4<f32>(0.0);
    if (iy >= lo_i && iy <= hi_i) {
        c0 = textureLoad(src_tex, vec2<i32>(px, iy), 0);
    }
    if (iy + 1 >= lo_i && iy + 1 <= hi_i) {
        c1 = textureLoad(src_tex, vec2<i32>(px, iy + 1), 0);
    }
    return mix(c0, c1, frac);
}

fn sample_alpha_x(x: f32, y_uv: f32, py: i32, lo: f32, hi: f32, lo_i: i32, hi_i: i32) -> f32 {
    if (x >= lo && x <= hi) {
        return textureSampleLevel(src_tex, linear_sampler, vec2<f32>((x + 0.5) * info.inv_src_w, y_uv), 0.0).a;
    }
    let ix = i32(floor(x));
    let frac = x - f32(ix);
    var c0 = 0.0;
    var c1 = 0.0;
    if (ix >= lo_i && ix <= hi_i) {
        c0 = textureLoad(src_tex, vec2<i32>(ix, py), 0).a;
    }
    if (ix + 1 >= lo_i && ix + 1 <= hi_i) {
        c1 = textureLoad(src_tex, vec2<i32>(ix + 1, py), 0).a;
    }
    return mix(c0, c1, frac);
}

fn sample_alpha_y(x_uv: f32, px: i32, y: f32, lo: f32, hi: f32, lo_i: i32, hi_i: i32) -> f32 {
    if (y >= lo && y <= hi) {
        return textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, (y + 0.5) * info.inv_src_h), 0.0).a;
    }
    let iy = i32(floor(y));
    let frac = y - f32(iy);
    var c0 = 0.0;
    var c1 = 0.0;
    if (iy >= lo_i && iy <= hi_i) {
        c0 = textureLoad(src_tex, vec2<i32>(px, iy), 0).a;
    }
    if (iy + 1 >= lo_i && iy + 1 <= hi_i) {
        c1 = textureLoad(src_tex, vec2<i32>(px, iy + 1), 0).a;
    }
    return mix(c0, c1, frac);
}

@compute @workgroup_size(16, 8)
fn down_box(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let ds = job.scale_factor;
    let bx = job.src_x + gid.x * ds;
    let by = job.src_y + gid.y * ds;
    let end_x = job.src_x + job.src_w;
    let end_y = job.src_y + job.src_h;
    var acc = vec4<f32>(0.0);
    if (bx + ds <= end_x && by + ds <= end_y) {
        if (ds == 2u) {
            let uv = vec2<f32>((f32(bx) + 1.0) * info.inv_src_w, (f32(by) + 1.0) * info.inv_src_h);
            acc = textureSampleLevel(src_tex, linear_sampler, uv, 0.0);
        } else {
            let u0 = (f32(bx) + 1.0) * info.inv_src_w;
            let u1 = (f32(bx) + 3.0) * info.inv_src_w;
            let v0 = (f32(by) + 1.0) * info.inv_src_h;
            let v1 = (f32(by) + 3.0) * info.inv_src_h;
            acc = (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(u0, v0), 0.0)
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(u1, v0), 0.0)
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(u0, v1), 0.0)
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(u1, v1), 0.0)) * 0.25;
        }
    } else {
        let inv_n = 1.0 / f32(ds * ds);
        for (var dy = 0u; dy < ds; dy++) {
            let sy = by + dy;
            if (sy >= end_y) {
                continue;
            }
            for (var dx = 0u; dx < ds; dx++) {
                let sx = bx + dx;
                if (sx < end_x) {
                    acc += textureLoad(src_tex, vec2<i32>(i32(sx), i32(sy)), 0);
                }
            }
        }
        acc *= inv_n;
    }
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), acc);
}

@compute @workgroup_size(16, 8)
fn blur_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let px = i32(job.src_x + gid.x);
    let py = i32(job.src_y + gid.y);
    let fpx = f32(px);
    let y_uv = (f32(py) + 0.5) * info.inv_src_h;
    let lo_i = i32(job.src_x);
    let hi_i = i32(job.src_x + job.src_w - 1u);
    let lo = f32(lo_i);
    let hi = f32(hi_i);
    var acc = textureLoad(src_tex, vec2<i32>(px, py), 0) * job.center_weight;
    let groups = (job.tap_count + 1u) >> 1u;
    if (fpx - job.max_delta >= lo && fpx + job.max_delta <= hi) {
        let base_u = (fpx + 0.5) * info.inv_src_w;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            let du0 = pack.x * info.inv_src_w;
            acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u + du0, y_uv), 0.0)
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u - du0, y_uv), 0.0)) * pack.y;
            if (pack.w > 0.0) {
                let du1 = pack.z * info.inv_src_w;
                acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u + du1, y_uv), 0.0)
                    + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u - du1, y_uv), 0.0)) * pack.w;
            }
        }
    } else {
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            acc += (sample_clamped_x(fpx + pack.x, y_uv, py, lo, hi, lo_i, hi_i)
                + sample_clamped_x(fpx - pack.x, y_uv, py, lo, hi, lo_i, hi_i)) * pack.y;
            if (pack.w > 0.0) {
                acc += (sample_clamped_x(fpx + pack.z, y_uv, py, lo, hi, lo_i, hi_i)
                    + sample_clamped_x(fpx - pack.z, y_uv, py, lo, hi, lo_i, hi_i)) * pack.w;
            }
        }
    }
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), acc);
}

@compute @workgroup_size(16, 8)
fn blur_v(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let px = i32(job.src_x + gid.x);
    let py = i32(job.src_y + gid.y);
    let fpy = f32(py);
    let x_uv = (f32(px) + 0.5) * info.inv_src_w;
    let lo_i = i32(job.src_y);
    let hi_i = i32(job.src_y + job.src_h - 1u);
    let lo = f32(lo_i);
    let hi = f32(hi_i);
    var acc = textureLoad(src_tex, vec2<i32>(px, py), 0) * job.center_weight;
    let groups = (job.tap_count + 1u) >> 1u;
    if (fpy - job.max_delta >= lo && fpy + job.max_delta <= hi) {
        let base_v = (fpy + 0.5) * info.inv_src_h;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            let dv0 = pack.x * info.inv_src_h;
            acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v + dv0), 0.0)
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v - dv0), 0.0)) * pack.y;
            if (pack.w > 0.0) {
                let dv1 = pack.z * info.inv_src_h;
                acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v + dv1), 0.0)
                    + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v - dv1), 0.0)) * pack.w;
            }
        }
    } else {
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            acc += (sample_clamped_y(x_uv, px, fpy + pack.x, lo, hi, lo_i, hi_i)
                + sample_clamped_y(x_uv, px, fpy - pack.x, lo, hi, lo_i, hi_i)) * pack.y;
            if (pack.w > 0.0) {
                acc += (sample_clamped_y(x_uv, px, fpy + pack.z, lo, hi, lo_i, hi_i)
                    + sample_clamped_y(x_uv, px, fpy - pack.z, lo, hi, lo_i, hi_i)) * pack.w;
            }
        }
    }
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), acc);
}

@compute @workgroup_size(16, 8)
fn up_rgba(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let inv_ds = 1.0 / f32(job.scale_factor);
    let sx = f32(job.src_x) + (f32(gid.x) + 0.5) * inv_ds - 0.5;
    let sy = f32(job.src_y) + (f32(gid.y) + 0.5) * inv_ds - 0.5;
    let lo_x = f32(job.src_x);
    let hi_x = f32(job.src_x + job.src_w - 1u);
    let lo_y = f32(job.src_y);
    let hi_y = f32(job.src_y + job.src_h - 1u);
    let cx = clamp(sx, lo_x, hi_x);
    let cy = clamp(sy, lo_y, hi_y);
    let uv = vec2<f32>((cx + 0.5) * info.inv_src_w, (cy + 0.5) * info.inv_src_h);
    let c = textureSampleLevel(src_tex, linear_sampler, uv, 0.0);
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), c);
}

@compute @workgroup_size(16, 8)
fn ds_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let px = i32(job.src_x + gid.x);
    let py = i32(job.src_y + gid.y);
    let cx = f32(px) - job.offset_x;
    let y_uv = (f32(py) + 0.5) * info.inv_src_h;
    let lo_i = i32(job.src_x);
    let hi_i = i32(job.src_x + job.src_w - 1u);
    let lo = f32(lo_i);
    let hi = f32(hi_i);
    let groups = (job.tap_count + 1u) >> 1u;
    var acc = 0.0;
    if (cx - job.max_delta >= lo && cx + job.max_delta <= hi) {
        let base_u = (cx + 0.5) * info.inv_src_w;
        acc = textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u, y_uv), 0.0).a * job.center_weight;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            let du0 = pack.x * info.inv_src_w;
            acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u + du0, y_uv), 0.0).a
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u - du0, y_uv), 0.0).a) * pack.y;
            if (pack.w > 0.0) {
                let du1 = pack.z * info.inv_src_w;
                acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u + du1, y_uv), 0.0).a
                    + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(base_u - du1, y_uv), 0.0).a) * pack.w;
            }
        }
    } else {
        acc = sample_alpha_x(cx, y_uv, py, lo, hi, lo_i, hi_i) * job.center_weight;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            acc += (sample_alpha_x(cx + pack.x, y_uv, py, lo, hi, lo_i, hi_i)
                + sample_alpha_x(cx - pack.x, y_uv, py, lo, hi, lo_i, hi_i)) * pack.y;
            if (pack.w > 0.0) {
                acc += (sample_alpha_x(cx + pack.z, y_uv, py, lo, hi, lo_i, hi_i)
                    + sample_alpha_x(cx - pack.z, y_uv, py, lo, hi, lo_i, hi_i)) * pack.w;
            }
        }
    }
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), vec4<f32>(0.0, 0.0, 0.0, acc));
}

@compute @workgroup_size(16, 8)
fn ds_v_alpha(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let px = i32(job.src_x + gid.x);
    let py = i32(job.src_y + gid.y);
    let cy = f32(py);
    let x_uv = (f32(px) + 0.5) * info.inv_src_w;
    let lo_i = i32(job.src_y);
    let hi_i = i32(job.src_y + job.src_h - 1u);
    let lo = f32(lo_i);
    let hi = f32(hi_i);
    let groups = (job.tap_count + 1u) >> 1u;
    var acc = 0.0;
    if (cy - job.max_delta >= lo && cy + job.max_delta <= hi) {
        let base_v = (cy + 0.5) * info.inv_src_h;
        acc = textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v), 0.0).a * job.center_weight;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            let dv0 = pack.x * info.inv_src_h;
            acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v + dv0), 0.0).a
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v - dv0), 0.0).a) * pack.y;
            if (pack.w > 0.0) {
                let dv1 = pack.z * info.inv_src_h;
                acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v + dv1), 0.0).a
                    + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v - dv1), 0.0).a) * pack.w;
            }
        }
    } else {
        acc = sample_alpha_y(x_uv, px, cy, lo, hi, lo_i, hi_i) * job.center_weight;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            acc += (sample_alpha_y(x_uv, px, cy + pack.x, lo, hi, lo_i, hi_i)
                + sample_alpha_y(x_uv, px, cy - pack.x, lo, hi, lo_i, hi_i)) * pack.y;
            if (pack.w > 0.0) {
                acc += (sample_alpha_y(x_uv, px, cy + pack.z, lo, hi, lo_i, hi_i)
                    + sample_alpha_y(x_uv, px, cy - pack.z, lo, hi, lo_i, hi_i)) * pack.w;
            }
        }
    }
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), vec4<f32>(0.0, 0.0, 0.0, acc));
}

@compute @workgroup_size(16, 8)
fn up_ds_composite(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let px = i32(job.dst_x + gid.x);
    let py = i32(job.dst_y + gid.y);
    let fg = textureLoad(aux_tex, vec2<i32>(px, py), 0);
    if (fg.a >= 0.999) {
        textureStore(dst_tex, vec2<i32>(px, py), fg);
        return;
    }
    let inv_ds = 1.0 / f32(job.scale_factor);
    let sx = f32(job.src_x) + (f32(gid.x) - job.offset_x + 0.5) * inv_ds - 0.5;
    let sy = f32(job.src_y) + (f32(gid.y) - job.offset_y + 0.5) * inv_ds - 0.5;
    let lo_x = f32(job.src_x);
    let hi_x = f32(job.src_x + job.src_w - 1u);
    let lo_y = f32(job.src_y);
    let hi_y = f32(job.src_y + job.src_h - 1u);
    var acc = 0.0;
    if (sx >= lo_x && sx <= hi_x && sy >= lo_y && sy <= hi_y) {
        let uv = vec2<f32>((sx + 0.5) * info.inv_src_w, (sy + 0.5) * info.inv_src_h);
        acc = textureSampleLevel(src_tex, linear_sampler, uv, 0.0).a;
    } else if (sx > lo_x - 1.0 && sx < hi_x + 1.0 && sy > lo_y - 1.0 && sy < hi_y + 1.0) {
        let ix = i32(floor(sx));
        let iy = i32(floor(sy));
        let fx = sx - f32(ix);
        let fy = sy - f32(iy);
        let x_lo = i32(job.src_x);
        let x_hi = i32(job.src_x + job.src_w - 1u);
        let y_lo = i32(job.src_y);
        let y_hi = i32(job.src_y + job.src_h - 1u);
        var a00 = 0.0;
        var a10 = 0.0;
        var a01 = 0.0;
        var a11 = 0.0;
        if (ix >= x_lo && ix <= x_hi && iy >= y_lo && iy <= y_hi) { a00 = textureLoad(src_tex, vec2<i32>(ix, iy), 0).a; }
        if (ix + 1 >= x_lo && ix + 1 <= x_hi && iy >= y_lo && iy <= y_hi) { a10 = textureLoad(src_tex, vec2<i32>(ix + 1, iy), 0).a; }
        if (ix >= x_lo && ix <= x_hi && iy + 1 >= y_lo && iy + 1 <= y_hi) { a01 = textureLoad(src_tex, vec2<i32>(ix, iy + 1), 0).a; }
        if (ix + 1 >= x_lo && ix + 1 <= x_hi && iy + 1 >= y_lo && iy + 1 <= y_hi) { a11 = textureLoad(src_tex, vec2<i32>(ix + 1, iy + 1), 0).a; }
        acc = mix(mix(a00, a10, fx), mix(a01, a11, fx), fy);
    }
    let shadow_a = acc * job.color_a;
    let shadow = vec4<f32>(job.color_r * shadow_a, job.color_g * shadow_a, job.color_b * shadow_a, shadow_a);
    let out = fg + shadow * (1.0 - fg.a);
    textureStore(dst_tex, vec2<i32>(px, py), out);
}

@compute @workgroup_size(16, 8)
fn ds_v_composite(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let px = i32(job.dst_x + gid.x);
    let py = i32(job.dst_y + gid.y);
    let fg = textureLoad(aux_tex, vec2<i32>(px, py), 0);
    if (fg.a >= 0.999) {
        textureStore(dst_tex, vec2<i32>(px, py), fg);
        return;
    }
    let cy = f32(i32(job.src_y + gid.y)) - job.offset_y;
    let sx_i = i32(job.src_x + gid.x);
    let x_uv = (f32(sx_i) + 0.5) * info.inv_src_w;
    let lo_i = i32(job.src_y);
    let hi_i = i32(job.src_y + job.src_h - 1u);
    let lo = f32(lo_i);
    let hi = f32(hi_i);
    let groups = (job.tap_count + 1u) >> 1u;
    var acc = 0.0;
    if (cy - job.max_delta >= lo && cy + job.max_delta <= hi) {
        let base_v = (cy + 0.5) * info.inv_src_h;
        acc = textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v), 0.0).a * job.center_weight;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            let dv0 = pack.x * info.inv_src_h;
            acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v + dv0), 0.0).a
                + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v - dv0), 0.0).a) * pack.y;
            if (pack.w > 0.0) {
                let dv1 = pack.z * info.inv_src_h;
                acc += (textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v + dv1), 0.0).a
                    + textureSampleLevel(src_tex, linear_sampler, vec2<f32>(x_uv, base_v - dv1), 0.0).a) * pack.w;
            }
        }
    } else {
        acc = sample_alpha_y(x_uv, sx_i, cy, lo, hi, lo_i, hi_i) * job.center_weight;
        for (var g = 0u; g < groups; g++) {
            let pack = taps[job.tap_offset + g];
            acc += (sample_alpha_y(x_uv, sx_i, cy + pack.x, lo, hi, lo_i, hi_i)
                + sample_alpha_y(x_uv, sx_i, cy - pack.x, lo, hi, lo_i, hi_i)) * pack.y;
            if (pack.w > 0.0) {
                acc += (sample_alpha_y(x_uv, sx_i, cy + pack.z, lo, hi, lo_i, hi_i)
                    + sample_alpha_y(x_uv, sx_i, cy - pack.z, lo, hi, lo_i, hi_i)) * pack.w;
            }
        }
    }
    let shadow_a = acc * job.color_a;
    let shadow = vec4<f32>(job.color_r * shadow_a, job.color_g * shadow_a, job.color_b * shadow_a, shadow_a);
    let out = fg + shadow * (1.0 - fg.a);
    textureStore(dst_tex, vec2<i32>(px, py), out);
}

@compute @workgroup_size(16, 8)
fn color_matrix(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let at = vec2<i32>(i32(job.src_x + gid.x), i32(job.src_y + gid.y));
    var p = textureLoad(src_tex, at, 0);
    if (p.a <= 0.0) {
        textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), vec4<f32>(0.0));
        return;
    }
    for (var m = 0u; m < job.cm_count; m++) {
        let base = job.cm_offset + m * 5u;
        let r0 = matrices[base + 0u];
        let r1 = matrices[base + 1u];
        let r2 = matrices[base + 2u];
        let r3 = matrices[base + 3u];
        let off = matrices[base + 4u];
        let a = p.a;
        let straight = select(vec3<f32>(0.0), p.rgb / a, a > 0.0);
        let c = vec4<f32>(straight, a);
        let out_c = clamp(vec4<f32>(dot(r0, c), dot(r1, c), dot(r2, c), dot(r3, c)) + off, vec4<f32>(0.0), vec4<f32>(1.0));
        p = vec4<f32>(out_c.rgb * out_c.a, out_c.a);
    }
    textureStore(dst_tex, vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y)), p);
}

@compute @workgroup_size(16, 8)
fn copy_tiles(@builtin(global_invocation_id) gid: vec3<u32>) {
    let job = jobs[gid.z];
    if (gid.x >= job.dst_w || gid.y >= job.dst_h) {
        return;
    }
    let src_at = vec2<i32>(i32(job.src_x + gid.x), i32(job.src_y + gid.y));
    let dst_at = vec2<i32>(i32(job.dst_x + gid.x), i32(job.dst_y + gid.y));
    textureStore(dst_tex, dst_at, textureLoad(src_tex, src_at, 0));
}
