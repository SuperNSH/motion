struct Bloom {
    params: vec4f,
    dir_step: vec4f,
    flags: vec4u,
    taps: array<vec4f, 8>,
}

@group(0) @binding(0) var<uniform> bloom: Bloom;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn extract_bright(average: vec4f) -> vec3f {
    if average.w <= 0.0 {
        return vec3f(0.0);
    }
    let threshold = bloom.params.y;
    let knee = max(threshold * 0.25, 1e-4);
    let scaled = average.xyz * bloom.params.x;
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

@fragment
fn fs_bright(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let factor = f32(bloom.flags.x);
    let inv_size = vec2f(1.0) / vec2f(textureDimensions(source));
    if bloom.flags.z > 1u {
        let base = (position.xy - vec2f(0.5)) * 2.0;
        let step = factor * inv_size;
        let uv00 = (base + vec2f(0.5, 0.5)) * step;
        let uv10 = (base + vec2f(1.5, 0.5)) * step;
        let uv01 = (base + vec2f(0.5, 1.5)) * step;
        let uv11 = (base + vec2f(1.5, 1.5)) * step;
        let total = extract_bright(textureSampleLevel(source, linear_sampler, uv00, 0.0))
            + extract_bright(textureSampleLevel(source, linear_sampler, uv10, 0.0))
            + extract_bright(textureSampleLevel(source, linear_sampler, uv01, 0.0))
            + extract_bright(textureSampleLevel(source, linear_sampler, uv11, 0.0));
        return vec4f(total * 0.25, 0.0);
    }
    let uv = position.xy * factor * inv_size;
    return vec4f(extract_bright(textureSampleLevel(source, linear_sampler, uv, 0.0)), 0.0);
}

fn blur_tap_border(
    along: f32,
    across_uv: f32,
    flimit: f32,
    inv_limit: f32,
    horizontal: bool,
    delta: f32,
    weight: f32,
) -> vec3f {
    var acc = vec3f(0.0);
    let at_pos = along + delta;
    let fade_pos = clamp(min(at_pos + 1.0, flimit - at_pos), 0.0, 1.0);
    if fade_pos > 0.0 {
        let coord = (at_pos + 0.5) * inv_limit;
        let uv = select(vec2f(across_uv, coord), vec2f(coord, across_uv), horizontal);
        acc += textureSampleLevel(source, linear_sampler, uv, 0.0).xyz * (weight * fade_pos);
    }
    let at_neg = along - delta;
    let fade_neg = clamp(min(at_neg + 1.0, flimit - at_neg), 0.0, 1.0);
    if fade_neg > 0.0 {
        let coord = (at_neg + 0.5) * inv_limit;
        let uv = select(vec2f(across_uv, coord), vec2f(coord, across_uv), horizontal);
        acc += textureSampleLevel(source, linear_sampler, uv, 0.0).xyz * (weight * fade_neg);
    }
    return acc;
}

@fragment
fn fs_blur(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let inv_size = vec2f(1.0) / vec2f(textureDimensions(source));
    let center_uv = position.xy * inv_size;
    var sum = textureSampleLevel(source, linear_sampler, center_uv, 0.0).xyz * bloom.params.z;
    let tap_count = bloom.flags.w;
    let horizontal = bloom.flags.y != 0u;
    let flimit = bloom.dir_step.z;
    let inv_limit = bloom.dir_step.w;
    let along = select(position.y - 0.5, position.x - 0.5, horizontal);
    let max_delta = bloom.params.w;
    if along >= max_delta && along <= flimit - 1.0 - max_delta {
        let dir = bloom.dir_step.xy;
        let groups = (tap_count + 1u) >> 1u;
        for (var g = 0u; g < groups; g++) {
            let pack = bloom.taps[g];
            let off0 = dir * pack.x;
            sum += (textureSampleLevel(source, linear_sampler, center_uv + off0, 0.0).xyz
                + textureSampleLevel(source, linear_sampler, center_uv - off0, 0.0).xyz) * pack.y;
            if pack.w > 0.0 {
                let off1 = dir * pack.z;
                sum += (textureSampleLevel(source, linear_sampler, center_uv + off1, 0.0).xyz
                    + textureSampleLevel(source, linear_sampler, center_uv - off1, 0.0).xyz) * pack.w;
            }
        }
        return vec4f(sum, 0.0);
    }
    let across_uv = select(center_uv.x, center_uv.y, horizontal);
    let groups = (tap_count + 1u) >> 1u;
    for (var g = 0u; g < groups; g++) {
        let pack = bloom.taps[g];
        sum += blur_tap_border(along, across_uv, flimit, inv_limit, horizontal, pack.x, pack.y);
        if pack.w > 0.0 {
            sum += blur_tap_border(along, across_uv, flimit, inv_limit, horizontal, pack.z, pack.w);
        }
    }
    return vec4f(sum, 0.0);
}
