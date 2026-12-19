const DOF_TAPS: u32 = 32u;
const GOLDEN_ANGLE: f32 = 2.3999632;

struct DofParams {
    params0: vec4f,
    params1: vec4f,
}

@group(0) @binding(0) var<uniform> dof: DofParams;
@group(0) @binding(1) var radiance: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var depth_single: texture_depth_2d;
@group(0) @binding(4) var depth_msaa: texture_depth_multisampled_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn linearize_depth(d_in: f32) -> f32 {
    let d = clamp(d_in, 0.0, 1.0);
    let near = dof.params0.w;
    let far = dof.params1.x;
    if dof.params1.y > 0.5 {
        return near + d * (far - near);
    }
    return (near * far) / max(far - d * (far - near), 1e-6);
}

fn compute_coc(linear_depth: f32) -> f32 {
    let focus_distance = dof.params0.x;
    let aperture = dof.params0.y;
    let max_blur_px = dof.params0.z;
    return clamp(abs(linear_depth - focus_distance) * aperture / max(linear_depth, 1e-4), 0.0, 1.0) * max_blur_px;
}

fn tap_weight(center_z: f32, center_coc: f32, r: f32, sample_z: f32, sample_coc: f32) -> f32 {
    if sample_z >= center_z {
        return 1.0;
    }
    let depth_blend = smoothstep(0.0, 0.05 * max(center_z, 1e-4), center_z - sample_z);
    let dist = r * center_coc;
    let fg_w = smoothstep(0.0, 1.0, sample_coc / max(dist, 1.0));
    return mix(1.0, fg_w, depth_blend);
}

@fragment
fn fs_single(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let size_i = vec2i(textureDimensions(radiance));
    let max_coord = size_i - vec2i(1);
    let inv_size = vec2f(1.0) / vec2f(size_i);
    let center_coord = clamp(vec2i(floor(position.xy)), vec2i(0), max_coord);
    let center_col = textureLoad(radiance, center_coord, 0);
    let center_z = linearize_depth(textureLoad(depth_single, center_coord, 0));
    let center_coc = compute_coc(center_z);
    if center_coc <= 1e-4 {
        return center_col;
    }
    var acc = max(center_col, vec4f(0.0));
    var total_w = 1.0;
    for (var i = 0u; i < DOF_TAPS; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(DOF_TAPS));
        let theta = f32(i) * GOLDEN_ANGLE;
        let sample_px = position.xy + vec2f(r * cos(theta), r * sin(theta)) * center_coc;
        let sample_col = max(textureSampleLevel(radiance, linear_sampler, sample_px * inv_size, 0.0), vec4f(0.0));
        let p0 = clamp(vec2i(floor(sample_px - vec2f(0.5))), vec2i(0), max_coord);
        let p1 = clamp(p0 + vec2i(1, 1), vec2i(0), max_coord);
        let d00 = textureLoad(depth_single, p0, 0);
        let d10 = textureLoad(depth_single, vec2i(p1.x, p0.y), 0);
        let d01 = textureLoad(depth_single, vec2i(p0.x, p1.y), 0);
        let d11 = textureLoad(depth_single, p1, 0);
        let sample_z = linearize_depth(min(min(d00, d10), min(d01, d11)));
        let sample_coc = compute_coc(sample_z);
        let w = tap_weight(center_z, center_coc, r, sample_z, sample_coc);
        acc += sample_col * w;
        total_w += w;
    }
    return min(acc / total_w, vec4f(65504.0));
}

fn load_depth_msaa(coord: vec2i) -> f32 {
    let d0 = textureLoad(depth_msaa, coord, 0);
    let d1 = textureLoad(depth_msaa, coord, 1);
    let d2 = textureLoad(depth_msaa, coord, 2);
    let d3 = textureLoad(depth_msaa, coord, 3);
    return min(min(d0, d1), min(d2, d3));
}

@fragment
fn fs_msaa(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let size_i = vec2i(textureDimensions(radiance));
    let max_coord = size_i - vec2i(1);
    let inv_size = vec2f(1.0) / vec2f(size_i);
    let center_coord = clamp(vec2i(floor(position.xy)), vec2i(0), max_coord);
    let center_col = textureLoad(radiance, center_coord, 0);
    let center_z = linearize_depth(load_depth_msaa(center_coord));
    let center_coc = compute_coc(center_z);
    if center_coc <= 1e-4 {
        return center_col;
    }
    var acc = max(center_col, vec4f(0.0));
    var total_w = 1.0;
    for (var i = 0u; i < DOF_TAPS; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(DOF_TAPS));
        let theta = f32(i) * GOLDEN_ANGLE;
        let sample_px = position.xy + vec2f(r * cos(theta), r * sin(theta)) * center_coc;
        let sample_col = max(textureSampleLevel(radiance, linear_sampler, sample_px * inv_size, 0.0), vec4f(0.0));
        let p0 = clamp(vec2i(floor(sample_px - vec2f(0.5))), vec2i(0), max_coord);
        let p1 = clamp(p0 + vec2i(1, 1), vec2i(0), max_coord);
        let d00 = load_depth_msaa(p0);
        let d10 = load_depth_msaa(vec2i(p1.x, p0.y));
        let d01 = load_depth_msaa(vec2i(p0.x, p1.y));
        let d11 = load_depth_msaa(p1);
        let sample_z = linearize_depth(min(min(d00, d10), min(d01, d11)));
        let sample_coc = compute_coc(sample_z);
        let w = tap_weight(center_z, center_coc, r, sample_z, sample_coc);
        acc += sample_col * w;
        total_w += w;
    }
    return min(acc / total_w, vec4f(65504.0));
}
