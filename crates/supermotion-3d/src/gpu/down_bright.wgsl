struct DownBright {
    exposure: f32,
    threshold: f32,
    inv_rad_w: f32,
    inv_rad_h: f32,
    glow_w: u32,
    glow_h: u32,
    pad0: u32,
    pad1: u32,
}

@group(0) @binding(0) var<uniform> params: DownBright;
@group(0) @binding(1) var radiance: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var down_rad: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var bright_out: texture_storage_2d<rgba16float, write>;

fn extract_bright(average: vec4f) -> vec3f {
    if average.w <= 0.0 {
        return vec3f(0.0);
    }
    let threshold = params.threshold;
    let knee = max(threshold * 0.25, 1e-4);
    let scaled = average.xyz * params.exposure;
    let peak = max(scaled.x, max(scaled.y, scaled.z));
    if peak <= (threshold - knee) * average.w {
        return vec3f(0.0);
    }
    let straight = clamp(scaled / average.w, vec3f(0.0), vec3f(64512.0));
    let brightness = max(straight.x, max(straight.y, straight.z));
    let soft_raw = clamp(brightness - threshold + knee, 0.0, 2.0 * knee);
    let soft = soft_raw * soft_raw / (4.0 * knee);
    let contribution = max(soft, brightness - threshold) / max(brightness, 1e-4);
    return min(straight * max(contribution, 0.0) * average.w, vec3f(64512.0));
}

@compute @workgroup_size(16, 8)
fn cs_down_bright(@builtin(global_invocation_id) gid: vec3u) {
    if gid.x >= params.glow_w || gid.y >= params.glow_h {
        return;
    }
    let ox = i32(gid.x * 2u);
    let oy = i32(gid.y * 2u);
    let step = vec2f(2.0 * params.inv_rad_w, 2.0 * params.inv_rad_h);
    let base = vec2f(f32(ox), f32(oy));
    let s00 = textureSampleLevel(radiance, linear_sampler, (base + vec2f(0.5, 0.5)) * step, 0.0);
    let s10 = textureSampleLevel(radiance, linear_sampler, (base + vec2f(1.5, 0.5)) * step, 0.0);
    let s01 = textureSampleLevel(radiance, linear_sampler, (base + vec2f(0.5, 1.5)) * step, 0.0);
    let s11 = textureSampleLevel(radiance, linear_sampler, (base + vec2f(1.5, 1.5)) * step, 0.0);
    textureStore(down_rad, vec2i(ox, oy), s00);
    textureStore(down_rad, vec2i(ox + 1, oy), s10);
    textureStore(down_rad, vec2i(ox, oy + 1), s01);
    textureStore(down_rad, vec2i(ox + 1, oy + 1), s11);
    let total = extract_bright(s00) + extract_bright(s10) + extract_bright(s01) + extract_bright(s11);
    textureStore(bright_out, vec2i(i32(gid.x), i32(gid.y)), vec4f(total * 0.25, 0.0));
}
