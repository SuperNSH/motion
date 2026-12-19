const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: u32 = 32u;
const MAX_SHADOW_LAYERS: u32 = 24u;
const SHADOW_BIAS: f32 = 0.002;

struct Light {
    kind: vec4f,
    vector: vec4f,
    radiance: vec4f,
    axis: vec4f,
    cone: vec4f,
    shadow: vec4f,
}

struct ShadowLayer {
    view_projection: mat4x4f,
    params: vec4f,
    bounds: vec4f,
}

struct Frame {
    view_projection: mat4x4f,
    eye: vec4f,
    ambient: vec4f,
    sh: array<vec4f, 9>,
    info: vec4u,
    fog: vec4f,
    fog_params: vec4f,
    reflect_clip: vec4f,
    shadows: array<ShadowLayer, MAX_SHADOW_LAYERS>,
    lights: array<Light, MAX_LIGHTS>,
}

struct Draw {
    model: mat4x4f,
    normal: mat4x4f,
    color: vec4f,
    emissive: vec4f,
    surface: vec4f,
    coat: vec4f,
    sheen: vec4f,
    iridescence: vec4f,
    uv_repeat_0: vec4f,
    uv_repeat_1: vec4f,
    uv_xform_albedo: vec4f,
    uv_xform_emissive: vec4f,
    uv_xform_normal: vec4f,
    uv_xform_roughness: vec4f,
    uv_xform_ao: vec4f,
    flags: vec4u,
    clip_plane: vec4f,
    transmission: vec4f,
    attenuation: vec4f,
    aniso: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var shadow_map: texture_depth_2d_array;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(0) @binding(3) var env_map: texture_2d<f32>;
@group(0) @binding(4) var env_sampler: sampler;
@group(1) @binding(0) var<uniform> draw: Draw;
@group(1) @binding(1) var albedo_map: texture_2d<f32>;
@group(1) @binding(2) var albedo_sampler: sampler;
@group(1) @binding(3) var emissive_map: texture_2d<f32>;
@group(1) @binding(4) var emissive_sampler: sampler;
@group(1) @binding(5) var normal_map: texture_2d<f32>;
@group(1) @binding(6) var normal_sampler: sampler;
@group(1) @binding(7) var roughness_map: texture_2d<f32>;
@group(1) @binding(8) var roughness_sampler: sampler;
@group(1) @binding(9) var ao_map: texture_2d<f32>;
@group(1) @binding(10) var ao_sampler: sampler;
@group(2) @binding(0) var transmission_map: texture_2d<f32>;
@group(2) @binding(1) var transmission_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) bary: vec3f,
}

struct InstanceIn {
    @location(5) m0: vec4f,
    @location(6) m1: vec4f,
    @location(7) m2: vec4f,
    @location(8) m3: vec4f,
    @location(9) n0: vec3f,
    @location(10) n1: vec3f,
    @location(11) n2: vec3f,
    @location(12) color: vec4f,
}

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
    @location(1) @interpolate(perspective, centroid) normal: vec3f,
    @location(2) @interpolate(perspective, centroid) uv: vec2f,
    @location(3) @interpolate(perspective, centroid) color: vec4f,
    @location(4) bary: vec3f,
}

struct VertexPlainIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
}

struct VertexOutPlain {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
    @location(1) @interpolate(perspective, centroid) normal: vec3f,
}

struct VertexShadowCatcherIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(3) color: vec4f,
}

struct VertexOutShadow {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
    @location(1) @interpolate(perspective, centroid) normal: vec3f,
    @location(2) @interpolate(perspective, centroid) alpha: f32,
}

fn normalize_or(value: vec3f, fallback: vec3f) -> vec3f {
    let length_squared = dot(value, value);
    if length_squared > 1e-20 && length_squared < 3.0e38 {
        return value * inverseSqrt(length_squared);
    }
    return fallback;
}

@vertex
fn vs_main(vertex: VertexIn) -> VertexOut {
    var out: VertexOut;
    let world = draw.model * vec4f(vertex.position, 1.0);
    let normal_matrix = mat3x3f(draw.normal[0].xyz, draw.normal[1].xyz, draw.normal[2].xyz);
    out.clip = frame.view_projection * world;
    out.world = world.xyz;
    out.normal = normalize_or(normal_matrix * vertex.normal, vec3f(0.0, 1.0, 0.0));
    out.uv = vertex.uv;
    out.color = vertex.color;
    out.bary = vertex.bary;
    return out;
}

@vertex
fn vs_plain(vertex: VertexPlainIn) -> VertexOutPlain {
    var out: VertexOutPlain;
    let world = draw.model * vec4f(vertex.position, 1.0);
    let normal_matrix = mat3x3f(draw.normal[0].xyz, draw.normal[1].xyz, draw.normal[2].xyz);
    out.clip = frame.view_projection * world;
    out.world = world.xyz;
    out.normal = normalize_or(normal_matrix * vertex.normal, vec3f(0.0, 1.0, 0.0));
    return out;
}

@vertex
fn vs_shadow_catcher(vertex: VertexShadowCatcherIn) -> VertexOutShadow {
    var out: VertexOutShadow;
    let world = draw.model * vec4f(vertex.position, 1.0);
    let normal_matrix = mat3x3f(draw.normal[0].xyz, draw.normal[1].xyz, draw.normal[2].xyz);
    out.clip = frame.view_projection * world;
    out.world = world.xyz;
    out.normal = normalize_or(normal_matrix * vertex.normal, vec3f(0.0, 1.0, 0.0));
    out.alpha = vertex.color.w;
    return out;
}

@vertex
fn vs_instanced(vertex: VertexIn, inst: InstanceIn) -> VertexOut {
    var out: VertexOut;
    let model = mat4x4f(inst.m0, inst.m1, inst.m2, inst.m3);
    let world = model * vec4f(vertex.position, 1.0);
    let normal_matrix = mat3x3f(inst.n0, inst.n1, inst.n2);
    out.clip = frame.view_projection * world;
    out.world = world.xyz;
    out.normal = normalize_or(normal_matrix * vertex.normal, vec3f(0.0, 1.0, 0.0));
    out.uv = vertex.uv;
    out.color = vertex.color * inst.color;
    out.bary = vertex.bary;
    return out;
}

fn clipped_by_plane(world: vec3f) -> bool {
    return (draw.flags.w & 1024u) != 0u && dot(draw.clip_plane.xyz, world) + draw.clip_plane.w < 0.0;
}

fn clipped_by_scene(world: vec3f) -> bool {
    if clipped_by_plane(world) {
        return true;
    }
    return dot(frame.reflect_clip.xyz, frame.reflect_clip.xyz) > 0.0
        && dot(frame.reflect_clip.xyz, world) + frame.reflect_clip.w < 0.0;
}

fn ggx(nh: f32, alpha2: f32) -> f32 {
    let denominator = nh * nh * (alpha2 - 1.0) + 1.0;
    return alpha2 / max(PI * denominator * denominator, 1e-7);
}

fn smith_pre(nl: f32, nv: f32, nv_term: f32, alpha2: f32, one_minus_alpha2: f32) -> f32 {
    let lambda_v = nl * nv_term;
    let lambda_l = nv * sqrt(nl * nl * one_minus_alpha2 + alpha2);
    return 0.5 / max(lambda_v + lambda_l, 1e-7);
}

fn ggx_aniso(at: f32, ab: f32, th: f32, bh: f32, nh: f32) -> f32 {
    let a2 = at * ab;
    let vx = ab * th;
    let vy = at * bh;
    let vz = a2 * nh;
    let v2 = vx * vx + vy * vy + vz * vz;
    if v2 <= 1e-20 || a2 <= 0.0 {
        return 0.0;
    }
    let w = v2 / a2;
    return a2 / max(PI * w * w, 1e-7);
}

fn smith_aniso(at: f32, ab: f32, tv: f32, bv: f32, tl: f32, bl: f32, nv: f32, nl: f32) -> f32 {
    let lambda_v = nl * length(vec3f(at * tv, ab * bv, nv));
    let lambda_l = nv * length(vec3f(at * tl, ab * bl, nl));
    return 0.5 / max(lambda_v + lambda_l, 1e-7);
}

fn pow5(value: f32) -> f32 {
    let squared = value * value;
    return squared * squared * value;
}

fn env_brdf(roughness: f32, nv: f32) -> vec2f {
    let r = roughness * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    return vec2f(-1.04, 1.04) * a004 + r.zw;
}

fn lobe(direction: vec3f, axis: vec3f, power: f32, roughness: f32) -> f32 {
    let blur_exp = 1.0 / (1.0 + roughness * roughness * 14.0);
    let p = max(power * blur_exp, 1.0);
    return pow(max(dot(direction, normalize(axis)), 0.0), p) * sqrt(p / power);
}

const KEY_AXIS: vec3f = normalize(vec3f(-0.62, 0.72, 0.58));
const KEY_RIGHT: vec3f = normalize(cross(KEY_AXIS, vec3f(0.0, 1.0, 0.0)));
const KEY_UP: vec3f = cross(KEY_RIGHT, KEY_AXIS);

const STRIP_AXIS: vec3f = normalize(vec3f(0.98, 0.22, 0.18));
const STRIP_RIGHT: vec3f = normalize(cross(STRIP_AXIS, vec3f(0.0, 1.0, 0.0)));
const STRIP_UP: vec3f = cross(STRIP_RIGHT, STRIP_AXIS);

const RIM_AXIS: vec3f = normalize(vec3f(-0.28, 0.36, -0.96));
const RIM_RIGHT: vec3f = normalize(cross(RIM_AXIS, vec3f(0.0, 1.0, 0.0)));
const RIM_UP: vec3f = cross(RIM_RIGHT, RIM_AXIS);

const WARM_AXIS: vec3f = normalize(vec3f(0.58, -0.10, -0.78));
const WARM_RIGHT: vec3f = normalize(cross(WARM_AXIS, vec3f(0.0, 1.0, 0.0)));
const WARM_UP: vec3f = cross(WARM_RIGHT, WARM_AXIS);

const OVERHEAD_AXIS: vec3f = vec3f(0.0, 1.0, 0.0);
const OVERHEAD_RIGHT: vec3f = vec3f(1.0, 0.0, 0.0);
const OVERHEAD_UP: vec3f = vec3f(0.0, 0.0, 1.0);

fn softbox_eval(facing: f32, u: f32, v: f32, hemi: f32, hu: f32, hv: f32, blur: f32) -> f32 {
    let hu_hi = hu + blur;
    let hv_hi = hv + blur;
    if u >= hu_hi || v >= hv_hi {
        return 0.0;
    }
    let su = 1.0 - smoothstep(max(hu - blur, 0.0), hu_hi, u);
    let sv = 1.0 - smoothstep(max(hv - blur, 0.0), hv_hi, v);
    let blur_e = blur * 0.72;
    let energy = (hu * hv) / ((hu + blur_e) * (hv + blur_e));
    return su * sv * hemi * energy;
}

fn softbox_basis(direction: vec3f, axis: vec3f, right: vec3f, up_axis: vec3f, hu: f32, hv: f32, blur: f32) -> f32 {
    let facing = dot(direction, axis);
    if facing <= 0.0 {
        return 0.0;
    }
    let inv_f = 1.0 / max(facing, 0.18);
    let u = abs(dot(direction, right)) * inv_f;
    let v = abs(dot(direction, up_axis)) * inv_f;
    let hu_hi = hu + blur;
    let hv_hi = hv + blur;
    if u >= hu_hi || v >= hv_hi {
        return 0.0;
    }
    let su = 1.0 - smoothstep(max(hu - blur, 0.0), hu_hi, u);
    let sv = 1.0 - smoothstep(max(hv - blur, 0.0), hv_hi, v);
    let hemi = smoothstep(0.0, 0.28, facing);
    let blur_e = blur * 0.72;
    let energy = (hu * hv) / ((hu + blur_e) * (hv + blur_e));
    return su * sv * hemi * energy;
}

fn softbox_pair(
    direction: vec3f,
    axis: vec3f,
    right: vec3f,
    up_axis: vec3f,
    hu: f32,
    hv: f32,
    blur0: f32,
    blur1: f32,
) -> vec2f {
    let facing = dot(direction, axis);
    if facing <= 0.0 {
        return vec2f(0.0);
    }
    let inv_f = 1.0 / max(facing, 0.18);
    let u = abs(dot(direction, right)) * inv_f;
    let v = abs(dot(direction, up_axis)) * inv_f;
    let max_b = max(blur0, blur1);
    if u >= hu + max_b || v >= hv + max_b {
        return vec2f(0.0);
    }
    let hemi = smoothstep(0.0, 0.28, facing);
    return vec2f(
        softbox_eval(facing, u, v, hemi, hu, hv, blur0),
        softbox_eval(facing, u, v, hemi, hu, hv, blur1),
    );
}

fn softbox_overhead(direction: vec3f, hu: f32, hv: f32, blur: f32) -> f32 {
    let facing = direction.y;
    if facing <= 0.0 {
        return 0.0;
    }
    let inv_f = 1.0 / max(facing, 0.18);
    let u = abs(direction.x) * inv_f;
    let v = abs(direction.z) * inv_f;
    let hu_hi = hu + blur;
    let hv_hi = hv + blur;
    if u >= hu_hi || v >= hv_hi {
        return 0.0;
    }
    let su = 1.0 - smoothstep(max(hu - blur, 0.0), hu_hi, u);
    let sv = 1.0 - smoothstep(max(hv - blur, 0.0), hv_hi, v);
    let hemi = smoothstep(0.0, 0.28, facing);
    let blur_e = blur * 0.72;
    let energy = (hu * hv) / ((hu + blur_e) * (hv + blur_e));
    return su * sv * hemi * energy;
}

fn softbox_overhead_pair(direction: vec3f, hu: f32, hv: f32, blur0: f32, blur1: f32) -> vec2f {
    let facing = direction.y;
    if facing <= 0.0 {
        return vec2f(0.0);
    }
    let inv_f = 1.0 / max(facing, 0.18);
    let u = abs(direction.x) * inv_f;
    let v = abs(direction.z) * inv_f;
    let max_b = max(blur0, blur1);
    if u >= hu + max_b || v >= hv + max_b {
        return vec2f(0.0);
    }
    let hemi = smoothstep(0.0, 0.28, facing);
    return vec2f(
        softbox_eval(facing, u, v, hemi, hu, hv, blur0),
        softbox_eval(facing, u, v, hemi, hu, hv, blur1),
    );
}

struct SkyPair {
    base: vec3f,
    coat: vec3f,
}

fn env_sample(direction: vec3f, roughness: f32) -> vec3f {
    let uv = vec2f(
        atan2(direction.z, direction.x) * (1.0 / (2.0 * PI)) + 0.5,
        acos(clamp(direction.y, -1.0, 1.0)) * (1.0 / PI),
    );
    return textureSampleLevel(env_map, env_sampler, uv, roughness * f32(frame.info.w)).xyz;
}

fn env_radiance(direction: vec3f, roughness: f32) -> vec3f {
    if frame.info.y == 4u {
        return env_sample(direction, roughness);
    }
    return sky(direction, roughness);
}

fn sky_pair(direction: vec3f, roughness: f32, coat_roughness: f32) -> SkyPair {
    if frame.info.y == 4u {
        return SkyPair(env_sample(direction, roughness), env_sample(direction, coat_roughness));
    }
    if frame.info.y == 0u {
        let up = clamp(direction.y, -1.0, 1.0);
        let floor_c = vec3f(0.018, 0.019, 0.024);
        let horizon_c = vec3f(0.095, 0.10, 0.115);
        let ceiling_c = vec3f(0.042, 0.046, 0.058);
        var base = mix(horizon_c, floor_c, sqrt(max(-up, 0.0)));
        if up >= 0.0 {
            base = mix(horizon_c, ceiling_c, sqrt(up));
        }
        let b0 = 0.045 + roughness * roughness * 1.45;
        let b1 = 0.045 + coat_roughness * coat_roughness * 1.45;
        let key = softbox_pair(direction, KEY_AXIS, KEY_RIGHT, KEY_UP, 0.46, 0.27, b0, b1);
        let strip = softbox_pair(direction, STRIP_AXIS, STRIP_RIGHT, STRIP_UP, 0.13, 0.68, b0, b1);
        let rim = softbox_pair(direction, RIM_AXIS, RIM_RIGHT, RIM_UP, 0.68, 0.08, b0, b1);
        let warm = softbox_pair(direction, WARM_AXIS, WARM_RIGHT, WARM_UP, 0.34, 0.18, b0, b1);
        let over = softbox_overhead_pair(direction, 0.36, 0.36, b0, b1);
        let c0 = base
            + vec3f(3.15, 3.12, 3.22) * key.x
            + vec3f(2.45, 2.50, 2.65) * strip.x
            + vec3f(1.85, 1.95, 2.15) * rim.x
            + vec3f(1.35, 1.05, 0.72) * warm.x
            + vec3f(0.85, 0.88, 0.94) * over.x;
        let c1 = base
            + vec3f(3.15, 3.12, 3.22) * key.y
            + vec3f(2.45, 2.50, 2.65) * strip.y
            + vec3f(1.85, 1.95, 2.15) * rim.y
            + vec3f(1.35, 1.05, 0.72) * warm.y
            + vec3f(0.85, 0.88, 0.94) * over.y;
        return SkyPair(c0, c1);
    }
    return SkyPair(sky(direction, roughness), sky(direction, coat_roughness));
}

fn sky(direction: vec3f, roughness: f32) -> vec3f {
    let up = clamp(direction.y, -1.0, 1.0);
    switch frame.info.y {
        case 0u: {
            let floor_c = vec3f(0.018, 0.019, 0.024);
            let horizon_c = vec3f(0.095, 0.10, 0.115);
            let ceiling_c = vec3f(0.042, 0.046, 0.058);
            var base = mix(horizon_c, floor_c, sqrt(max(-up, 0.0)));
            if up >= 0.0 {
                base = mix(horizon_c, ceiling_c, sqrt(up));
            }
            let blur = 0.045 + roughness * roughness * 1.45;
            let key = softbox_basis(direction, KEY_AXIS, KEY_RIGHT, KEY_UP, 0.46, 0.27, blur);
            let strip = softbox_basis(direction, STRIP_AXIS, STRIP_RIGHT, STRIP_UP, 0.13, 0.68, blur);
            let rim = softbox_basis(direction, RIM_AXIS, RIM_RIGHT, RIM_UP, 0.68, 0.08, blur);
            let warm_accent = softbox_basis(direction, WARM_AXIS, WARM_RIGHT, WARM_UP, 0.34, 0.18, blur);
            let overhead = softbox_overhead(direction, 0.36, 0.36, blur);
            return base
                + vec3f(3.15, 3.12, 3.22) * key
                + vec3f(2.45, 2.50, 2.65) * strip
                + vec3f(1.85, 1.95, 2.15) * rim
                + vec3f(1.35, 1.05, 0.72) * warm_accent
                + vec3f(0.85, 0.88, 0.94) * overhead;
        }
        case 1u: {
            let horizon = vec3f(1.0, 0.52, 0.30) * 0.55;
            let zenith = vec3f(0.10, 0.14, 0.32) * 0.5;
            let ground = vec3f(0.10, 0.06, 0.05) * 0.4;
            var color = mix(horizon, ground, min(-up, 1.0));
            if up >= 0.0 {
                color = mix(horizon, zenith, pow(up, 0.6));
            }
            return color + vec3f(1.0, 0.78, 0.5) * lobe(direction, vec3f(-0.5, 0.22, -0.8), 40.0, roughness) * 7.0;
        }
        case 2u: {
            let zenith = vec3f(0.008, 0.012, 0.03);
            let horizon = vec3f(0.03, 0.04, 0.08);
            let color = mix(horizon, zenith, sqrt(max(up, 0.0)));
            return color + vec3f(0.7, 0.8, 1.0) * lobe(direction, vec3f(0.6, 0.7, -0.35), 60.0, roughness) * 3.0;
        }
        default: {
            return vec3f(0.0);
        }
    }
}

fn irradiance_div_pi(n: vec3f) -> vec3f {
    return frame.sh[0].xyz
        + frame.sh[3].xyz * n.x
        + frame.sh[1].xyz * n.y
        + frame.sh[2].xyz * n.z
        + frame.sh[8].xyz * (n.x * n.x - n.y * n.y)
        + frame.sh[6].xyz * (n.z * n.z)
        + frame.sh[4].xyz * (n.x * n.y)
        + frame.sh[7].xyz * (n.x * n.z)
        + frame.sh[5].xyz * (n.y * n.z);
}

const PCSS_BLOCKER_TAPS: array<vec2f, 16> = array<vec2f, 16>(
    vec2f(0.1767767, 0.0),
    vec2f(-0.2257722, 0.2068258),
    vec2f(0.0345581, -0.3937712),
    vec2f(0.2845712, 0.3711728),
    vec2f(-0.5222232, -0.0923739),
    vec2f(0.4946954, -0.3146847),
    vec2f(-0.1654659, 0.6155250),
    vec2f(-0.3155615, -0.6075944),
    vec2f(0.6846422, 0.2500302),
    vec2f(-0.7122561, 0.2940090),
    vec2f(0.3433545, -0.7337286),
    vec2f(0.2537302, 0.8089320),
    vec2f(-0.7647459, -0.4431859),
    vec2f(0.8971340, -0.1972324),
    vec2f(-0.5475069, 0.7787722),
    vec2f(-0.1264868, -0.9760897),
);

const PCSS_PCF_TAPS: array<vec2f, 24> = array<vec2f, 24>(
    vec2f(0.1443376, 0.0),
    vec2f(-0.1843422, 0.1688726),
    vec2f(0.0282165, -0.3215128),
    vec2f(0.2323514, 0.3030613),
    vec2f(-0.4263934, -0.0754230),
    vec2f(0.4039171, -0.2569390),
    vec2f(-0.1351024, 0.5025741),
    vec2f(-0.2576549, -0.4960988),
    vec2f(0.5590080, 0.2041488),
    vec2f(-0.5815547, 0.2400573),
    vec2f(0.2803478, -0.5990869),
    vec2f(0.2071699, 0.6604902),
    vec2f(-0.6244124, -0.3618598),
    vec2f(0.7325068, -0.1610396),
    vec2f(-0.4470375, 0.6358649),
    vec2f(-0.1032760, -0.7969739),
    vec2f(0.6340135, 0.5343472),
    vec2f(-0.8531834, 0.0352818),
    vec2f(0.6223318, -0.6193032),
    vec2f(-0.0416364, 0.9004257),
    vec2f(-0.5921507, -0.7095944),
    vec2f(0.9380321, 0.1262109),
    vec2f(-0.7947927, 0.5529960),
    vec2f(0.2171831, -0.9654005),
);

fn shadow_factor(position: vec3f, normal: vec3f, light: Light) -> f32 {
    let local = light.kind.x > 0.5;
    let radius = light.kind.z;
    var index = i32(light.shadow.x);
    var texel = frame.shadows[index].params.x;
    let softness = light.shadow.z;
    if local {
        let to_light = light.vector.xyz - position;
        texel *= length(to_light);
        if light.kind.y < 0.5 {
            let d = -to_light;
            let x = abs(d.x);
            let y = abs(d.y);
            let z = abs(d.z);
            if x >= y && x >= z {
                index += select(0i, 1i, d.x < 0.0);
            } else if y >= z {
                index += select(2i, 3i, d.y < 0.0);
            } else {
                index += select(4i, 5i, d.z < 0.0);
            }
        }
    }
    let layer = frame.shadows[index];
    let size = light.shadow.y;
    let offset = position + normal * texel * 1.5 * max(softness, 1.0);
    let clip = layer.view_projection * vec4f(offset, 1.0);
    let ndc = select(clip.xyz, clip.xyz / clip.w, local);
    let u = (ndc.x * 0.5 + 0.5) * size;
    let v = (0.5 - ndc.y * 0.5) * size;
    if u < layer.bounds.x
        || u >= layer.bounds.z
        || v < layer.bounds.y
        || v >= layer.bounds.w
        || ndc.z < 0.0
        || ndc.z > 1.0
    {
        return 1.0;
    }
    let params = layer.params;
    let depth = ndc.z
        - select(SHADOW_BIAS, params.w * (params.z - ndc.z) * (params.z - ndc.z), local);
    let inv_size = params.y;
    let hi = size - 0.5;
    let layer_index = u32(index);
    if radius > 0.0 {
        let max_radius = clamp(size * 0.03125, 2.0, 24.0);
        let min_radius = min(0.5 * max(softness, 1.0), max_radius);
        let min_search = min(max(min_radius, 1.5), max_radius);
        let search_radius = clamp(
            select(radius * 2.0 / texel, radius / texel, local),
            min_search,
            max_radius,
        );
        let max_texel = i32(size) - 1i;
        var blocker_sum = 0.0;
        var blocker_count = 0u;
        for (var i = 0u; i < 16u; i++) {
            let tap = PCSS_BLOCKER_TAPS[i];
            let sx = clamp(i32(floor(u + tap.x * search_radius)), 0i, max_texel);
            let sy = clamp(i32(floor(v + tap.y * search_radius)), 0i, max_texel);
            let sample_z = textureLoad(shadow_map, vec2i(sx, sy), index, 0i);
            if sample_z < depth {
                blocker_sum += sample_z;
                blocker_count += 1u;
            }
        }
        var raw = 1.0;
        if blocker_count > 0u {
            let avg_blocker = blocker_sum / f32(blocker_count);
            var penumbra_texels: f32;
            if local {
                let gap_ratio = max((depth - avg_blocker) / (params.z - depth), 0.0);
                penumbra_texels = (radius * gap_ratio) / texel;
            } else {
                penumbra_texels = radius * max(depth - avg_blocker, 0.0) * 2.0 * size;
            }
            let filter_radius = clamp(penumbra_texels, min_radius, max_radius);
            var lit = 0.0;
            for (var i = 0u; i < 24u; i++) {
                let tap = PCSS_PCF_TAPS[i];
                let su = clamp(u + tap.x * filter_radius, 0.5, hi) * inv_size;
                let sv = clamp(v + tap.y * filter_radius, 0.5, hi) * inv_size;
                lit += textureSampleCompareLevel(shadow_map, shadow_sampler, vec2f(su, sv), layer_index, depth);
            }
            raw = lit * (1.0 / 24.0);
        }
        return 1.0 - light.shadow.w * (1.0 - raw);
    }
    let px = u - 0.5;
    let py = v - 0.5;
    let x0 = floor(px);
    let y0 = floor(py);
    let fx = px - x0;
    let fy = py - y0;
    let w0x = 2.0 - fx;
    let w1x = 1.0 + fx;
    let w0y = 2.0 - fy;
    let w1y = 1.0 + fy;
    let u0 = clamp(u + (-1.0 - fx + 1.0 / w0x) * softness, 0.5, hi) * inv_size;
    let u1 = clamp(u + (1.0 - fx + fx / w1x) * softness, 0.5, hi) * inv_size;
    let v0 = clamp(v + (-1.0 - fy + 1.0 / w0y) * softness, 0.5, hi) * inv_size;
    let v1 = clamp(v + (1.0 - fy + fy / w1y) * softness, 0.5, hi) * inv_size;
    let s00 = textureSampleCompareLevel(shadow_map, shadow_sampler, vec2f(u0, v0), layer_index, depth);
    let s10 = textureSampleCompareLevel(shadow_map, shadow_sampler, vec2f(u1, v0), layer_index, depth);
    let s01 = textureSampleCompareLevel(shadow_map, shadow_sampler, vec2f(u0, v1), layer_index, depth);
    let s11 = textureSampleCompareLevel(shadow_map, shadow_sampler, vec2f(u1, v1), layer_index, depth);
    let raw = ((w0x * s00 + w1x * s10) * w0y + (w0x * s01 + w1x * s11) * w1y) / 9.0;
    return 1.0 - light.shadow.w * (1.0 - raw);
}

fn shadow_mask(position: vec3f, normal: vec3f) -> f32 {
    var mask = 1.0;
    for (var index = 0u; index < frame.info.x; index++) {
        let light = frame.lights[index];
        if light.shadow.x >= 0.0 {
            mask *= shadow_factor(position, normal, light);
        }
    }
    return mask;
}

fn smoothstep_clamped(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn charlie_d(nh: f32, inv_alpha: f32) -> f32 {
    let cos2h = nh * nh;
    let sin2h = max(1.0 - cos2h, 0.0078125);
    return (2.0 + inv_alpha) * pow(sin2h, inv_alpha * 0.5) / (2.0 * PI);
}

fn sheen_vis(nl: f32, nv: f32) -> f32 {
    return 1.0 / (4.0 * max(nl + nv - nl * nv, 0.1));
}

fn quantize_toon(value: f32, steps: f32) -> f32 {
    if value <= 0.0 {
        return 0.0;
    }
    return min(ceil(clamp(value, 0.0, 1.0) * steps), steps) / steps;
}

fn ior_to_fresnel0(transmitted_ior: f32, incident_ior: f32) -> f32 {
    let r = (transmitted_ior - incident_ior) / (transmitted_ior + incident_ior);
    return r * r;
}

fn ior_to_fresnel0_vec(transmitted_ior: vec3f, incident_ior: f32) -> vec3f {
    let r = (transmitted_ior - vec3f(incident_ior)) / (transmitted_ior + vec3f(incident_ior));
    return r * r;
}

fn fresnel0_to_ior(fresnel0: vec3f) -> vec3f {
    let sqrt_f0 = sqrt(clamp(fresnel0, vec3f(0.0), vec3f(0.9999)));
    return (vec3f(1.0) + sqrt_f0) / (vec3f(1.0) - sqrt_f0);
}

fn eval_sensitivity(opd: f32, shift: vec3f) -> vec3f {
    let phase = 2.0 * PI * opd * 1.0e-9;
    let val = vec3f(5.4856e-13, 4.4201e-13, 5.2481e-13);
    let pos = vec3f(1.6810e+06, 1.7953e+06, 2.2084e+06);
    let variance = vec3f(4.3278e+09, 9.3046e+09, 6.6121e+09);
    var xyz = val
        * sqrt(2.0 * PI * variance)
        * cos(pos * phase + shift)
        * exp(-phase * phase * variance);
    xyz.x += 9.7470e-14
        * sqrt(2.0 * PI * 4.5282e+09)
        * cos(2.2399e+06 * phase + shift.x)
        * exp(-4.5282e+09 * phase * phase);
    xyz = xyz / 1.0685e-7;
    return vec3f(
        dot(vec3f(3.2404542, -1.5371385, -0.4985314), xyz),
        dot(vec3f(-0.9692660, 1.8760108, 0.0415560), xyz),
        dot(vec3f(0.0556434, -0.2040259, 1.0572252), xyz),
    );
}

fn eval_iridescence(outside_ior: f32, eta2: f32, cos_theta1: f32, thickness_nm: f32, base_f0: vec3f) -> vec3f {
    let cos_t1 = clamp(cos_theta1, 0.0, 1.0);
    let thickness = clamp(thickness_nm, 0.0, 1200.0);
    let irid_ior = outside_ior + (max(eta2, 1.0) - outside_ior) * smoothstep_clamped(0.0, 0.03, thickness);
    let ratio = outside_ior / irid_ior;
    let sin_t2_sq = ratio * ratio * (1.0 - cos_t1 * cos_t1);
    let cos_t2_sq = 1.0 - sin_t2_sq;
    if cos_t2_sq < 0.0 {
        return vec3f(1.0);
    }
    let cos_t2 = sqrt(cos_t2_sq);
    let r0 = ior_to_fresnel0(irid_ior, outside_ior);
    let r12 = r0 + (1.0 - r0) * pow5(1.0 - cos_t1);
    let t121 = 1.0 - r12;
    let phi12 = select(0.0, PI, irid_ior < outside_ior);
    let phi21 = PI - phi12;
    let base_ior = fresnel0_to_ior(base_f0);
    let r1 = ior_to_fresnel0_vec(base_ior, irid_ior);
    let r23 = r1 + (vec3f(1.0) - r1) * pow5(1.0 - cos_t2);
    let phi23 = vec3f(
        select(0.0, PI, base_ior.x < irid_ior),
        select(0.0, PI, base_ior.y < irid_ior),
        select(0.0, PI, base_ior.z < irid_ior),
    );
    let opd = 2.0 * irid_ior * thickness * cos_t2;
    let phi = vec3f(phi21) + phi23;
    let r123 = clamp(r12 * r23, vec3f(1e-5), vec3f(0.9999));
    let sqrt_r123 = sqrt(r123);
    let rs = (t121 * t121) * r23 / (vec3f(1.0) - r123);
    var out = vec3f(r12) + rs;
    var cm = rs - vec3f(t121);
    cm *= sqrt_r123;
    out += cm * (2.0 * eval_sensitivity(opd, phi));
    cm *= sqrt_r123;
    out += cm * (2.0 * eval_sensitivity(2.0 * opd, 2.0 * phi));
    return clamp(out, vec3f(0.0), vec3f(1.0));
}

fn shade_rect_area(
    light: Light,
    position: vec3f,
    normal: vec3f,
    view: vec3f,
    nv: f32,
    albedo: vec3f,
    metalness: f32,
    roughness: f32,
    alpha: f32,
    alpha2: f32,
    one_minus_alpha2: f32,
    nv_term: f32,
    f0: vec3f,
    diffuse_div_pi: vec3f,
    energy_comp: vec3f,
    coat: f32,
    coat_alpha: f32,
    coat_alpha2: f32,
    coat_one_minus_alpha2: f32,
    coat_nv_term: f32,
    sheen: f32,
    sheen_tint: vec3f,
    sheen_inv_alpha: f32,
    rim_factor: f32,
    sheen_atten: f32,
    toon_steps: u32,
    has_aniso: bool,
    at: f32,
    ab: f32,
    tangent: vec3f,
    bitangent: vec3f,
    tv: f32,
    bv: f32,
    iridescence: f32,
    irid_ior: f32,
    irid_thickness: f32,
) -> vec3f {
    let light_pos = light.vector.xyz;
    let right = light.axis.xyz;
    let up = light.cone.xyz;
    let forward = cross(up, right);
    let half_width = light.axis.w;
    let half_height = light.cone.w;
    let from_light = position - light_pos;
    let d_plane = dot(from_light, forward);
    if d_plane <= 1e-5 {
        return vec3f(0.0);
    }
    let eu = right * half_width;
    let ev = up * half_height;
    let c_rel = -from_light;
    var corners = array<vec3f, 4>(
        c_rel - eu - ev,
        c_rel + eu - ev,
        c_rel + eu + ev,
        c_rel - eu + ev,
    );
    var heights = array<f32, 4>(
        dot(corners[0], normal),
        dot(corners[1], normal),
        dot(corners[2], normal),
        dot(corners[3], normal),
    );
    let max_h = max(max(heights[0], heights[1]), max(heights[2], heights[3]));
    if max_h <= 0.0 {
        return vec3f(0.0);
    }
    var poly: array<vec3f, 5>;
    var poly_count = 0u;
    if heights[0] >= 0.0 && heights[1] >= 0.0 && heights[2] >= 0.0 && heights[3] >= 0.0 {
        poly[0] = corners[0];
        poly[1] = corners[1];
        poly[2] = corners[2];
        poly[3] = corners[3];
        poly_count = 4u;
    } else {
        for (var i = 0u; i < 4u; i++) {
            let j = (i + 1u) & 3u;
            let curr = corners[i];
            let next = corners[j];
            let hc = heights[i];
            let hn = heights[j];
            if hc >= 0.0 {
                poly[poly_count] = curr;
                poly_count += 1u;
            }
            if (hc > 0.0 && hn < 0.0) || (hc < 0.0 && hn > 0.0) {
                let t = hc / (hc - hn);
                poly[poly_count] = curr + (next - curr) * t;
                poly_count += 1u;
            }
        }
    }
    var vec_irrad = vec3f(0.0);
    for (var i = 0u; i < poly_count; i++) {
        let j = select(i + 1u, 0u, i + 1u == poly_count);
        let a = normalize_or(poly[i], vec3f(0.0));
        let b = normalize_or(poly[j], vec3f(0.0));
        let c = cross(a, b);
        let s = length(c);
        let d = dot(a, b);
        if s > 1e-6 {
            vec_irrad += c * (atan2(s, d) / s);
        } else {
            vec_irrad += c;
        }
    }
    let form_factor = max(dot(vec_irrad, normal) * 0.5, 0.0);
    let to_diff = normalize_or(vec_irrad, normal);
    let half_diff = normalize_or(to_diff + view, vec3f(0.0));
    let vh_diff = max(dot(view, half_diff), 0.0);
    let f_diff_pow5 = pow5(1.0 - vh_diff);
    let is_toon = toon_steps >= 2u;
    let has_sheen = sheen > 0.0;
    let has_iridescence = iridescence > 0.0;
    var diffuse = vec3f(0.0);
    if is_toon {
        let q_ff = quantize_toon(form_factor, f32(toon_steps));
        diffuse = (vec3f(1.0) - f0) * diffuse_div_pi * q_ff;
    } else {
        var fresnel_diff = f0 + (vec3f(1.0) - f0) * f_diff_pow5;
        if has_iridescence {
            fresnel_diff = mix(fresnel_diff, eval_iridescence(1.0, irid_ior, vh_diff, irid_thickness, f0), iridescence);
        }
        diffuse = (vec3f(1.0) - fresnel_diff) * diffuse_div_pi * form_factor;
    }
    if has_sheen {
        diffuse = diffuse * sheen_atten + sheen_tint * (0.25 * rim_factor / PI * form_factor);
    }
    if coat > 0.0 {
        let f_coat_diff = (0.04 + 0.96 * f_diff_pow5) * coat;
        diffuse *= 1.0 - f_coat_diff;
    }
    let reflected = normalize_or(2.0 * nv * normal - view, normal);
    let r_u = dot(reflected, right);
    let r_v = dot(reflected, up);
    let r_z = dot(reflected, forward);
    let u0 = dot(from_light, right);
    let v0 = dot(from_light, up);
    var t_plane = 0.0;
    if r_z < -1e-4 {
        t_plane = d_plane / (-r_z);
    } else {
        t_plane = (d_plane / 1e-4) * (1.0 - max(r_z, 0.0));
    }
    let u = clamp(u0 + t_plane * r_u, -half_width, half_width);
    let v = clamp(v0 + t_plane * r_v, -half_height, half_height);
    let rep_offset = (right * u + up * v) - from_light;
    let dist2 = max(dot(rep_offset, rep_offset), 1e-4);
    let dist = sqrt(dist2);
    let to_light = rep_offset * inverseSqrt(dist2);
    let nl = dot(normal, to_light);
    var specular_total = vec3f(0.0);
    if nl > 0.0 {
        let cos_l = max(dot(-to_light, forward), 0.0);
        let area = 4.0 * half_width * half_height;
        let solid_angle = area * cos_l / dist2;
        let half_vector = normalize_or(to_light + view, vec3f(0.0));
        let nh = max(dot(normal, half_vector), 0.0);
        let vh = max(dot(view, half_vector), 0.0);
        let f_pow5 = pow5(1.0 - vh);
        if !is_toon && !has_sheen {
            var fresnel = f0 + (vec3f(1.0) - f0) * f_pow5;
            if has_iridescence {
                fresnel = mix(fresnel, eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
            }
            let radius = sqrt(area * cos_l / PI);
            let alpha_area = radius / (2.0 * dist * sqrt(max(vh, 0.1)));
            let norm_ratio = alpha / (alpha + alpha_area);
            let spec_norm = norm_ratio * norm_ratio;
            var ndf_vis = ggx(nh, alpha2) * smith_pre(nl, nv, nv_term, alpha2, one_minus_alpha2);
            if has_aniso {
                ndf_vis = ggx_aniso(at, ab, dot(tangent, half_vector), dot(bitangent, half_vector), nh)
                    * smith_aniso(at, ab, tv, bv, dot(tangent, to_light), dot(bitangent, to_light), nv, nl);
            }
            var base_spec = fresnel * energy_comp * (ndf_vis * spec_norm);
            if coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                let coat_ratio = coat_alpha / (coat_alpha + alpha_area);
                let coat_norm = coat_ratio * coat_ratio;
                let coat_spec = f_coat * ggx(nh, coat_alpha2)
                    * smith_pre(nl, nv, coat_nv_term, coat_alpha2, coat_one_minus_alpha2) * coat_norm;
                base_spec = base_spec * (1.0 - f_coat) + vec3f(coat_spec);
            }
            specular_total = base_spec * (solid_angle * nl);
        } else if is_toon {
            let gloss = clamp((0.8 - roughness) / 0.8, 0.0, 1.0);
            let spec_edge = 1.0 - 0.04 - roughness * 0.08;
            let cel_spec = smoothstep_clamped(spec_edge - 0.008, spec_edge + 0.008, nh) * smoothstep_clamped(0.0, 0.05, nl);
            var spec_base = mix(vec3f(0.4), albedo, metalness);
            if has_iridescence {
                spec_base = mix(spec_base, eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
            }
            var base_spec = spec_base * (cel_spec * gloss * solid_angle);
            if has_sheen {
                base_spec = base_spec * sheen_atten
                    + sheen_tint * (charlie_d(nh, sheen_inv_alpha) * sheen_vis(nl, nv) * solid_angle * nl);
            }
            if coat > 0.0 {
                let radius = sqrt(area * cos_l / PI);
                let alpha_area = radius / (2.0 * dist * sqrt(max(vh, 0.1)));
                let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                let coat_ratio = coat_alpha / (coat_alpha + alpha_area);
                let coat_norm = coat_ratio * coat_ratio;
                let coat_spec = f_coat * ggx(nh, coat_alpha2)
                    * smith_pre(nl, nv, coat_nv_term, coat_alpha2, coat_one_minus_alpha2) * coat_norm * (solid_angle * nl);
                base_spec = base_spec * (1.0 - f_coat) + vec3f(coat_spec);
            }
            specular_total = base_spec;
        } else {
            var fresnel = f0 + (vec3f(1.0) - f0) * f_pow5;
            if has_iridescence {
                fresnel = mix(fresnel, eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
            }
            let radius = sqrt(area * cos_l / PI);
            let alpha_area = radius / (2.0 * dist * sqrt(max(vh, 0.1)));
            let norm_ratio = alpha / (alpha + alpha_area);
            let spec_norm = norm_ratio * norm_ratio;
            var ndf_vis = ggx(nh, alpha2) * smith_pre(nl, nv, nv_term, alpha2, one_minus_alpha2);
            if has_aniso {
                ndf_vis = ggx_aniso(at, ab, dot(tangent, half_vector), dot(bitangent, half_vector), nh)
                    * smith_aniso(at, ab, tv, bv, dot(tangent, to_light), dot(bitangent, to_light), nv, nl);
            }
            var base_spec = fresnel * energy_comp * (ndf_vis * spec_norm);
            base_spec = base_spec * sheen_atten
                + sheen_tint * (charlie_d(nh, sheen_inv_alpha) * sheen_vis(nl, nv));
            if coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                let coat_ratio = coat_alpha / (coat_alpha + alpha_area);
                let coat_norm = coat_ratio * coat_ratio;
                let coat_spec = f_coat * ggx(nh, coat_alpha2)
                    * smith_pre(nl, nv, coat_nv_term, coat_alpha2, coat_one_minus_alpha2) * coat_norm;
                base_spec = base_spec * (1.0 - f_coat) + vec3f(coat_spec);
            }
            specular_total = base_spec * (solid_angle * nl);
        }
    }
    return (diffuse + specular_total) * light.radiance.xyz;
}

fn shade(
    position: vec3f,
    normal: vec3f,
    albedo: vec3f,
    metalness: f32,
    raw_roughness: f32,
    coat_raw: f32,
    coat_roughness_raw: f32,
    sheen_raw: f32,
    sheen_color_raw: vec3f,
    sheen_roughness_raw: f32,
    toon_steps: u32,
    anisotropy_raw: f32,
    aniso_cos: f32,
    aniso_sin: f32,
    iridescence_raw: f32,
    irid_ior_raw: f32,
    irid_thickness_raw: f32,
    emissive: vec3f,
    ao: f32,
    receive: bool,
    transmission: f32,
) -> vec3f {
    let view = normalize_or(frame.eye.xyz - position, vec3f(0.0, 0.0, 1.0));
    let nv = max(dot(normal, view), 1e-4);
    let roughness = clamp(raw_roughness, 0.04, 1.0);
    let alpha = max(roughness * roughness, 1e-3);
    let alpha2 = alpha * alpha;
    let one_minus_alpha2 = 1.0 - alpha2;
    let nv2 = nv * nv;
    let nv_term = sqrt(nv2 * one_minus_alpha2 + alpha2);
    let f0 = mix(vec3f(0.04), albedo, metalness);
    let diffuse_albedo = albedo * (1.0 - metalness);
    let diffuse_div_pi = diffuse_albedo * (1.0 / PI);
    let diffuse_scale = 1.0 - transmission;
    let brdf = env_brdf(roughness, nv);
    let ess = clamp(brdf.x + brdf.y, 1e-4, 1.0);
    let energy_comp = vec3f(1.0) + f0 * (1.0 / ess - 1.0);
    let coat = clamp(coat_raw, 0.0, 1.0);
    var coat_roughness = 0.04;
    var coat_alpha = 1e-3;
    var coat_alpha2 = 1e-6;
    var coat_one_minus_alpha2 = 1.0;
    var coat_nv_term = nv;
    if coat > 0.0 {
        coat_roughness = clamp(coat_roughness_raw, 0.04, 1.0);
        coat_alpha = max(coat_roughness * coat_roughness, 1e-3);
        coat_alpha2 = coat_alpha * coat_alpha;
        coat_one_minus_alpha2 = 1.0 - coat_alpha2;
        coat_nv_term = sqrt(nv2 * coat_one_minus_alpha2 + coat_alpha2);
    }
    let sheen = clamp(sheen_raw, 0.0, 1.0);
    let has_sheen = sheen > 0.0;
    let sheen_color = select(vec3f(0.0), max(sheen_color_raw, vec3f(0.0)), has_sheen);
    let sheen_tint = sheen_color * sheen;
    var sheen_inv_alpha = 0.0;
    var rim_factor = 0.0;
    var sheen_atten = 1.0;
    if has_sheen {
        let sr = clamp(sheen_roughness_raw, 0.04, 1.0);
        sheen_inv_alpha = 1.0 / max(sr * sr, 0.0016);
        let one_minus_nv = 1.0 - nv;
        rim_factor = one_minus_nv * one_minus_nv * one_minus_nv;
        let max_sheen = min(max(sheen_color.x, max(sheen_color.y, sheen_color.z)), 1.0);
        sheen_atten = 1.0 - 0.15 * sheen * max_sheen * rim_factor;
    }
    let is_toon = toon_steps >= 2u;
    let toon_f = f32(toon_steps);
    let anisotropy = clamp(anisotropy_raw, 0.0, 1.0);
    let has_aniso = anisotropy > 0.0;
    var at = alpha;
    var ab = alpha;
    var tangent = vec3f(1.0, 0.0, 0.0);
    var bitangent = vec3f(0.0, 1.0, 0.0);
    var tv = 0.0;
    var bv = 0.0;
    if has_aniso {
        let ref_up = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(normal.y) > 0.99);
        let t0 = normalize_or(cross(ref_up, normal), vec3f(1.0, 0.0, 0.0));
        let b0 = cross(normal, t0);
        tangent = t0 * aniso_cos + b0 * aniso_sin;
        bitangent = -t0 * aniso_sin + b0 * aniso_cos;
        at = max(mix(alpha, 1.0, anisotropy * anisotropy), 0.001);
        ab = max(alpha, 0.001);
        tv = dot(tangent, view);
        bv = dot(bitangent, view);
    }
    let iridescence = clamp(iridescence_raw, 0.0, 1.0);
    let has_iridescence = iridescence > 0.0;
    let irid_ior = clamp(irid_ior_raw, 1.0, 2.5);
    let irid_thickness = clamp(irid_thickness_raw, 0.0, 1200.0);
    var color = vec3f(0.0);
    var indirect_diffuse = frame.ambient.xyz;
    for (var index = 0u; index < frame.info.x; index++) {
        let light = frame.lights[index];
        if light.kind.x > 2.5 {
            color += shade_rect_area(
                light,
                position,
                normal,
                view,
                nv,
                albedo,
                metalness,
                roughness,
                alpha,
                alpha2,
                one_minus_alpha2,
                nv_term,
                f0,
                diffuse_div_pi,
                energy_comp,
                coat,
                coat_alpha,
                coat_alpha2,
                coat_one_minus_alpha2,
                coat_nv_term,
                sheen,
                sheen_tint,
                sheen_inv_alpha,
                rim_factor,
                sheen_atten,
                toon_steps,
                has_aniso,
                at,
                ab,
                tangent,
                bitangent,
                tv,
                bv,
                iridescence,
                irid_ior,
                irid_thickness,
            );
            continue;
        }
        if light.kind.x > 1.5 {
            let weight = 0.5 * dot(normal, light.vector.xyz) + 0.5;
            indirect_diffuse += mix(light.axis.xyz, light.radiance.xyz, weight);
            continue;
        }
        var to_light = light.vector.xyz;
        var radiance = light.radiance.xyz;
        if light.kind.x > 0.5 {
            let offset = light.vector.xyz - position;
            let distance2 = max(dot(offset, offset), 1e-4);
            to_light = offset * inverseSqrt(distance2);
            var falloff = 1.0;
            if light.kind.y > 0.5 {
                falloff = smoothstep_clamped(light.cone.x, light.cone.y, dot(-to_light, light.axis.xyz));
            }
            if falloff <= 0.0 {
                continue;
            }
            radiance = radiance * (falloff / distance2);
        }
        let nl = dot(normal, to_light);
        if nl <= 0.0 {
            continue;
        }
        var visibility = 1.0;
        if light.shadow.x >= 0.0 && receive {
            visibility = shadow_factor(position, normal, light);
        }
        if visibility <= 0.0 {
            continue;
        }
        let half_vector = normalize_or(to_light + view, vec3f(0.0));
        let nh = max(dot(normal, half_vector), 0.0);
        let vh = max(dot(view, half_vector), 0.0);
        let f_pow5 = pow5(1.0 - vh);
        if !is_toon && !has_sheen {
            var fresnel = f0 + (vec3f(1.0) - f0) * f_pow5;
            if has_iridescence {
                fresnel = mix(fresnel, eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
            }
            var ndf_vis = ggx(nh, alpha2) * smith_pre(nl, nv, nv_term, alpha2, one_minus_alpha2);
            if has_aniso {
                ndf_vis = ggx_aniso(at, ab, dot(tangent, half_vector), dot(bitangent, half_vector), nh)
                    * smith_aniso(at, ab, tv, bv, dot(tangent, to_light), dot(bitangent, to_light), nv, nl);
            }
            let specular = fresnel * energy_comp * ndf_vis;
            let diffuse = (vec3f(1.0) - fresnel) * diffuse_div_pi * diffuse_scale;
            var contrib = diffuse + specular;
            if coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                let coat_spec = f_coat * ggx(nh, coat_alpha2)
                    * smith_pre(nl, nv, coat_nv_term, coat_alpha2, coat_one_minus_alpha2);
                contrib = contrib * (1.0 - f_coat) + vec3f(coat_spec);
            }
            color += contrib * radiance * (nl * visibility);
        } else if is_toon {
            let toon_nl = quantize_toon(nl, toon_f);
            let diffuse = (vec3f(1.0) - f0) * diffuse_div_pi * diffuse_scale * toon_nl;
            let gloss = clamp((0.8 - roughness) / 0.8, 0.0, 1.0);
            let spec_edge = 1.0 - 0.04 - roughness * 0.08;
            let cel_spec = smoothstep_clamped(spec_edge - 0.008, spec_edge + 0.008, nh) * smoothstep_clamped(0.0, 0.05, nl);
            var spec_base = mix(vec3f(0.4), albedo, metalness);
            if has_iridescence {
                spec_base = mix(spec_base, eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
            }
            let specular = spec_base * (cel_spec * gloss);
            var contrib = diffuse + specular;
            if has_sheen {
                let sheen_direct = sheen_tint * (charlie_d(nh, sheen_inv_alpha) * sheen_vis(nl, nv) + 0.25 * rim_factor / PI);
                contrib = contrib * sheen_atten + sheen_direct * nl;
            }
            if coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                let coat_spec = f_coat * ggx(nh, coat_alpha2)
                    * smith_pre(nl, nv, coat_nv_term, coat_alpha2, coat_one_minus_alpha2) * nl;
                contrib = contrib * (1.0 - f_coat) + vec3f(coat_spec);
            }
            color += contrib * radiance * visibility;
        } else {
            var fresnel = f0 + (vec3f(1.0) - f0) * f_pow5;
            if has_iridescence {
                fresnel = mix(fresnel, eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
            }
            var ndf_vis = ggx(nh, alpha2) * smith_pre(nl, nv, nv_term, alpha2, one_minus_alpha2);
            if has_aniso {
                ndf_vis = ggx_aniso(at, ab, dot(tangent, half_vector), dot(bitangent, half_vector), nh)
                    * smith_aniso(at, ab, tv, bv, dot(tangent, to_light), dot(bitangent, to_light), nv, nl);
            }
            let specular = fresnel * energy_comp * ndf_vis;
            let diffuse = (vec3f(1.0) - fresnel) * diffuse_div_pi * diffuse_scale;
            let sheen_direct = sheen_tint * (charlie_d(nh, sheen_inv_alpha) * sheen_vis(nl, nv) + 0.25 * rim_factor / PI);
            var contrib = (diffuse + specular) * sheen_atten + sheen_direct;
            if coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                let coat_spec = f_coat * ggx(nh, coat_alpha2)
                    * smith_pre(nl, nv, coat_nv_term, coat_alpha2, coat_one_minus_alpha2);
                contrib = contrib * (1.0 - f_coat) + vec3f(coat_spec);
            }
            color += contrib * radiance * (nl * visibility);
        }
    }
    var ibl = diffuse_albedo * indirect_diffuse * diffuse_scale;
    var sheen_env = indirect_diffuse;
    var has_coat_ibl = false;
    var coat_f = 0.0;
    var coat_prefiltered = vec3f(0.0);
    let env_scale = frame.ambient.w;
    if frame.info.y != 3u && env_scale > 0.0 {
        let env_normal = rotate_env(normal);
        let diffuse_light = max(irradiance_div_pi(env_normal), vec3f(0.0)) * env_scale;
        var fss_ess = f0 * brdf.x + vec3f(brdf.y);
        if has_iridescence {
            let irid_f = eval_iridescence(1.0, irid_ior, nv, irid_thickness, f0);
            fss_ess = mix(fss_ess, irid_f * ess, iridescence);
        }
        let ems = 1.0 - ess;
        let favg = f0 + (vec3f(1.0) - f0) / 21.0;
        let fms = fss_ess * favg / max(vec3f(1.0) - ems * favg, vec3f(1e-4));
        let reflected = normalize_or(2.0 * nv * normal - view, normal);
        let env_reflected = rotate_env(reflected);
        let env_blur = max(irradiance_div_pi(env_reflected), vec3f(0.0)) * env_scale;
        var env_spec = vec3f(0.0);
        var coat_env = vec3f(0.0);
        if coat > 0.0 {
            let pair = sky_pair(env_reflected, roughness, coat_roughness);
            env_spec = pair.base * env_scale;
            coat_env = pair.coat * env_scale;
        } else {
            env_spec = env_radiance(env_reflected, roughness) * env_scale;
        }
        let prefiltered = mix(env_spec, env_blur, roughness * roughness * roughness);
        let specular_ibl = fss_ess * prefiltered + fms * ems * diffuse_light;
        let diffuse_ibl = max(vec3f(1.0) - fss_ess - fms * ems, vec3f(0.0)) * diffuse_albedo * diffuse_light * diffuse_scale;
        ibl += diffuse_ibl + specular_ibl;
        if has_sheen {
            sheen_env += diffuse_light;
        }
        if coat > 0.0 {
            let coat_brdf = env_brdf(coat_roughness, nv);
            coat_f = (0.04 * coat_brdf.x + coat_brdf.y) * coat;
            coat_prefiltered = mix(coat_env, env_blur, coat_roughness * coat_roughness * coat_roughness);
            has_coat_ibl = true;
        }
    }
    if has_sheen {
        ibl = ibl * sheen_atten + sheen_tint * (rim_factor * 0.5) * sheen_env;
    }
    if has_coat_ibl {
        ibl = ibl * (1.0 - coat_f) + coat_prefiltered * coat_f;
    }
    let out = color + ibl * ao + emissive;
    if has_sheen || is_toon || has_aniso || has_iridescence {
        return max(out, vec3f(0.0));
    }
    return out;
}

fn rotate_env(d: vec3f) -> vec3f {
    let c = frame.sh[0].w;
    let s = frame.sh[1].w;
    return vec3f(d.x * c - d.z * s, d.y, d.x * s + d.z * c);
}

fn fog_amount(world: vec3f) -> f32 {
    let d = distance(world, frame.eye.xyz);
    if frame.fog.w == 1.0 {
        return clamp((d - frame.fog_params.x) / max(frame.fog_params.y - frame.fog_params.x, 1e-6), 0.0, 1.0);
    }
    if frame.fog.w == 2.0 {
        let depth = frame.fog_params.z * d;
        return 1.0 - exp(-depth * depth);
    }
    let density = frame.fog_params.x;
    if density <= 0.0 || d <= 0.0 {
        return 0.0;
    }
    let base_y = frame.fog_params.y;
    let falloff = frame.fog_params.z;
    let min_h = clamp(falloff * (min(frame.eye.y, world.y) - base_y), -60.0, 60.0);
    let abs_k = falloff * abs(world.y - frame.eye.y);
    var factor = 1.0 - 0.5 * abs_k;
    if abs_k >= 1e-4 {
        factor = (1.0 - exp(-min(abs_k, 60.0))) / abs_k;
    }
    let optical = max(density * d * exp(-min_h) * factor, 0.0);
    return clamp(1.0 - exp(-optical), 0.0, 1.0);
}

fn edge_distance(weight: f32) -> f32 {
    let gradient = length(vec2f(dpdx(weight), dpdy(weight)));
    return weight / max(gradient, 1e-8);
}

fn transform_uv(safe_uv: vec2f, repeat: vec2f, xform: vec4f) -> vec2f {
    let scaled = safe_uv * repeat;
    if xform.x == 0.0 && xform.y == 0.0 && xform.z == 1.0 && xform.w == 0.0 {
        return scaled;
    }
    return vec2f(
        scaled.x * xform.z - scaled.y * xform.w + xform.x,
        scaled.x * xform.w + scaled.y * xform.z + xform.y,
    );
}

fn shade_opaque(input: VertexOut, normal: vec3f) -> vec4f {
    var albedo = draw.color.xyz * input.color.xyz;
    if (draw.flags.w & 1u) != 0u {
        let safe_uv = select(vec2f(0.0), input.uv, input.uv == input.uv & abs(input.uv) < vec2f(3.0e38));
        let uv = transform_uv(safe_uv, draw.uv_repeat_0.xy, draw.uv_xform_albedo);
        let texel = textureSampleLevel(albedo_map, albedo_sampler, uv, 0.0);
        albedo *= texel.xyz;
    }
    let receive = (draw.flags.w & 4u) == 0u;
    var shaded = shade(
        input.world,
        normal,
        albedo,
        draw.surface.x,
        draw.surface.y,
        draw.coat.x,
        draw.coat.y,
        draw.sheen.w,
        draw.sheen.xyz,
        draw.emissive.w,
        (draw.flags.w >> 12u) & 31u,
        draw.aniso.x,
        draw.aniso.y,
        draw.aniso.z,
        draw.iridescence.x,
        draw.iridescence.y,
        draw.iridescence.z,
        draw.emissive.xyz,
        1.0,
        receive,
        0.0,
    );
    if frame.fog.w > 0.0 {
        shaded = mix(shaded, frame.fog.xyz, fog_amount(input.world));
    }
    return vec4f(shaded, 1.0);
}

fn shade_no_coat(
    position: vec3f,
    normal: vec3f,
    albedo: vec3f,
    metalness: f32,
    raw_roughness: f32,
    emissive: vec3f,
    receive: bool,
) -> vec3f {
    let view = normalize_or(frame.eye.xyz - position, vec3f(0.0, 0.0, 1.0));
    let nv = max(dot(normal, view), 1e-4);
    let roughness = clamp(raw_roughness, 0.04, 1.0);
    let alpha = max(roughness * roughness, 1e-3);
    let alpha2 = alpha * alpha;
    let one_minus_alpha2 = 1.0 - alpha2;
    let nv_term = sqrt(nv * nv * one_minus_alpha2 + alpha2);
    let f0 = mix(vec3f(0.04), albedo, metalness);
    let diffuse_albedo = albedo * (1.0 - metalness);
    let diffuse_div_pi = diffuse_albedo * (1.0 / PI);
    let brdf = env_brdf(roughness, nv);
    let ess = clamp(brdf.x + brdf.y, 1e-4, 1.0);
    let energy_comp = vec3f(1.0) + f0 * (1.0 / ess - 1.0);
    var color = vec3f(0.0);
    var indirect_diffuse = frame.ambient.xyz;
    for (var index = 0u; index < frame.info.x; index++) {
        let light = frame.lights[index];
        if light.kind.x > 2.5 {
            color += shade_rect_area(
                light,
                position,
                normal,
                view,
                nv,
                albedo,
                metalness,
                roughness,
                alpha,
                alpha2,
                one_minus_alpha2,
                nv_term,
                f0,
                diffuse_div_pi,
                energy_comp,
                0.0,
                1e-3,
                1e-6,
                1.0,
                nv,
                0.0,
                vec3f(0.0),
                0.0,
                0.0,
                1.0,
                0u,
                false,
                alpha,
                alpha,
                vec3f(1.0, 0.0, 0.0),
                vec3f(0.0, 1.0, 0.0),
                0.0,
                0.0,
                0.0,
                1.3,
                380.0,
            );
            continue;
        }
        if light.kind.x > 1.5 {
            let weight = 0.5 * dot(normal, light.vector.xyz) + 0.5;
            indirect_diffuse += mix(light.axis.xyz, light.radiance.xyz, weight);
            continue;
        }
        var to_light = light.vector.xyz;
        var radiance = light.radiance.xyz;
        if light.kind.x > 0.5 {
            let offset = light.vector.xyz - position;
            let distance2 = max(dot(offset, offset), 1e-4);
            to_light = offset * inverseSqrt(distance2);
            var falloff = 1.0;
            if light.kind.y > 0.5 {
                falloff = smoothstep_clamped(light.cone.x, light.cone.y, dot(-to_light, light.axis.xyz));
            }
            if falloff <= 0.0 {
                continue;
            }
            radiance = radiance * (falloff / distance2);
        }
        let nl = dot(normal, to_light);
        if nl <= 0.0 {
            continue;
        }
        var visibility = 1.0;
        if light.shadow.x >= 0.0 && receive {
            visibility = shadow_factor(position, normal, light);
        }
        if visibility <= 0.0 {
            continue;
        }
        let half_vector = normalize_or(to_light + view, vec3f(0.0));
        let nh = max(dot(normal, half_vector), 0.0);
        let vh = max(dot(view, half_vector), 0.0);
        let fresnel = f0 + (vec3f(1.0) - f0) * pow5(1.0 - vh);
        let specular = fresnel * energy_comp * (ggx(nh, alpha2) * smith_pre(nl, nv, nv_term, alpha2, one_minus_alpha2));
        let diffuse = (vec3f(1.0) - fresnel) * diffuse_div_pi;
        color += (diffuse + specular) * radiance * (nl * visibility);
    }
    var ibl = diffuse_albedo * indirect_diffuse;
    let env_scale = frame.ambient.w;
    if frame.info.y != 3u && env_scale > 0.0 {
        let env_normal = rotate_env(normal);
        let diffuse_light = max(irradiance_div_pi(env_normal), vec3f(0.0)) * env_scale;
        let fss_ess = f0 * brdf.x + vec3f(brdf.y);
        let ems = 1.0 - ess;
        let favg = f0 + (vec3f(1.0) - f0) / 21.0;
        let fms = fss_ess * favg / max(vec3f(1.0) - ems * favg, vec3f(1e-4));
        let reflected = normalize_or(2.0 * nv * normal - view, normal);
        let env_reflected = rotate_env(reflected);
        let env_blur = max(irradiance_div_pi(env_reflected), vec3f(0.0)) * env_scale;
        let env_spec = env_radiance(env_reflected, roughness) * env_scale;
        let prefiltered = mix(env_spec, env_blur, roughness * roughness * roughness);
        let specular_ibl = fss_ess * prefiltered + fms * ems * diffuse_light;
        let diffuse_ibl = max(vec3f(1.0) - fss_ess - fms * ems, vec3f(0.0)) * diffuse_albedo * diffuse_light;
        ibl += diffuse_ibl + specular_ibl;
    }
    return color + ibl + emissive;
}

fn shade_plain_no_coat(world: vec3f, normal: vec3f) -> vec4f {
    let receive = (draw.flags.w & 4u) == 0u;
    var shaded = shade_no_coat(
        world,
        normal,
        draw.color.xyz,
        draw.surface.x,
        draw.surface.y,
        draw.emissive.xyz,
        receive,
    );
    if frame.fog.w > 0.0 {
        shaded = mix(shaded, frame.fog.xyz, fog_amount(world));
    }
    return vec4f(shaded, 1.0);
}

@fragment
fn fs_plain_no_coat(input: VertexOutPlain) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    return shade_plain_no_coat(input.world, normal);
}

@fragment
fn fs_plain_no_coat_double(input: VertexOutPlain, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let mirrored = (draw.flags.w & 2u) != 0u;
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if front_facing == mirrored {
        normal = -normal;
    }
    return shade_plain_no_coat(input.world, normal);
}

fn shade_plain(world: vec3f, normal: vec3f) -> vec4f {
    let receive = (draw.flags.w & 4u) == 0u;
    var shaded = shade(
        world,
        normal,
        draw.color.xyz,
        draw.surface.x,
        draw.surface.y,
        draw.coat.x,
        draw.coat.y,
        draw.sheen.w,
        draw.sheen.xyz,
        draw.emissive.w,
        (draw.flags.w >> 12u) & 31u,
        draw.aniso.x,
        draw.aniso.y,
        draw.aniso.z,
        draw.iridescence.x,
        draw.iridescence.y,
        draw.iridescence.z,
        draw.emissive.xyz,
        1.0,
        receive,
        0.0,
    );
    if frame.fog.w > 0.0 {
        shaded = mix(shaded, frame.fog.xyz, fog_amount(world));
    }
    return vec4f(shaded, 1.0);
}

@fragment
fn fs_plain(input: VertexOutPlain) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    return shade_plain(input.world, normal);
}

@fragment
fn fs_plain_double(input: VertexOutPlain, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let mirrored = (draw.flags.w & 2u) != 0u;
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if front_facing == mirrored {
        normal = -normal;
    }
    return shade_plain(input.world, normal);
}

@fragment
fn fs_opaque(input: VertexOut) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    return shade_opaque(input, normal);
}

@fragment
fn fs_opaque_double(input: VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let mirrored = (draw.flags.w & 2u) != 0u;
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if front_facing == mirrored {
        normal = -normal;
    }
    return shade_opaque(input, normal);
}

fn shade_transparent(input: VertexOut, normal: vec3f) -> vec4f {
    var albedo = draw.color.xyz * input.color.xyz;
    var alpha = draw.color.w * input.color.w;
    if (draw.flags.w & 1u) != 0u {
        let safe_uv = select(vec2f(0.0), input.uv, input.uv == input.uv & abs(input.uv) < vec2f(3.0e38));
        let uv = transform_uv(safe_uv, draw.uv_repeat_0.xy, draw.uv_xform_albedo);
        let texel = textureSampleLevel(albedo_map, albedo_sampler, uv, 0.0);
        albedo *= texel.xyz;
        alpha *= texel.w;
    }
    if alpha <= 0.0 {
        return vec4f(0.0);
    }
    let receive = (draw.flags.w & 4u) == 0u;
    var shaded = shade(
        input.world,
        normal,
        albedo,
        draw.surface.x,
        draw.surface.y,
        draw.coat.x,
        draw.coat.y,
        draw.sheen.w,
        draw.sheen.xyz,
        draw.emissive.w,
        (draw.flags.w >> 12u) & 31u,
        draw.aniso.x,
        draw.aniso.y,
        draw.aniso.z,
        draw.iridescence.x,
        draw.iridescence.y,
        draw.iridescence.z,
        draw.emissive.xyz,
        1.0,
        receive,
        0.0,
    );
    if frame.fog.w > 0.0 {
        shaded = mix(shaded, frame.fog.xyz, fog_amount(input.world));
    }
    return vec4f(shaded * alpha, alpha);
}

@fragment
fn fs_transparent(input: VertexOut) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    return shade_transparent(input, normal);
}

@fragment
fn fs_transparent_double(input: VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let mirrored = (draw.flags.w & 2u) != 0u;
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if front_facing == mirrored {
        normal = -normal;
    }
    return shade_transparent(input, normal);
}

@fragment
fn fs_shadow_catcher(input: VertexOutShadow, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    if clipped_by_scene(input.world) {
        discard;
    }
    let double_sided = draw.flags.z != 0u;
    let mirrored = (draw.flags.w & 2u) != 0u;
    let back = front_facing == mirrored;
    let alpha = select(draw.color.w * input.alpha, 1.0, draw.flags.x == 1u);
    if (back && !double_sided) || frame.info.z == 0u || alpha <= 0.0 {
        discard;
    }
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if back && double_sided {
        normal = -normal;
    }
    let darkness = draw.surface.w * (1.0 - shadow_mask(input.world, normal));
    if darkness <= 0.0 {
        discard;
    }
    return vec4f(0.0, 0.0, 0.0, darkness);
}

fn perturb_normal(dp1: vec3f, dp2: vec3f, duv1: vec2f, duv2: vec2f, normal: vec3f, map_sample: vec3f) -> vec3f {
    let ts = map_sample * 2.0 - vec3f(1.0);
    let det = duv1.x * duv2.y - duv1.y * duv2.x;
    if abs(det) < 1e-12 {
        return normal;
    }
    let inv_det = 1.0 / det;
    let raw_t = (dp1 * duv2.y - dp2 * duv1.y) * inv_det;
    let raw_b = (dp2 * duv1.x - dp1 * duv2.x) * inv_det;
    let t = normalize_or(raw_t - normal * dot(normal, raw_t), vec3f(1.0, 0.0, 0.0));
    let sign = select(1.0, -1.0, dot(cross(normal, t), raw_b) < 0.0);
    let b = cross(normal, t) * sign;
    return normalize_or(t * ts.x + b * ts.y + normal * ts.z, normal);
}

struct ShadedMain {
    out: vec4f,
    world: vec3f,
    normal: vec3f,
    albedo: vec3f,
    shaded: vec3f,
    alpha: f32,
    roughness: f32,
    refractive: bool,
}

fn shade_main(input: VertexOut, front_facing: bool) -> ShadedMain {
    let dp1 = dpdx(input.world);
    let dp2 = dpdy(input.world);
    let safe_uv = select(vec2f(0.0), input.uv, input.uv == input.uv & abs(input.uv) < vec2f(3.0e38));
    let duv1 = dpdx(safe_uv);
    let duv2 = dpdy(safe_uv);
    let wireframe = draw.flags.y != 0u;
    let double_sided = draw.flags.z != 0u;
    let mirrored = (draw.flags.w & 2u) != 0u;
    let back = front_facing == mirrored;
    if wireframe {
        let edges = vec3f(edge_distance(input.bary.x), edge_distance(input.bary.y), edge_distance(input.bary.z));
        if all(edges >= vec3f(1.0)) {
            discard;
        }
    }
    if clipped_by_scene(input.world) {
        discard;
    }
    if back && !double_sided {
        discard;
    }
    var albedo = draw.color.xyz * input.color.xyz;
    var alpha = draw.color.w * input.color.w;
    if (draw.flags.w & 2048u) != 0u {
        let d = length(safe_uv - vec2f(0.5));
        let t = clamp((0.5 - d) / (0.5 - 0.32), 0.0, 1.0);
        alpha *= t * t * (3.0 - 2.0 * t);
    }
    if (draw.flags.w & 1u) != 0u {
        let uv = transform_uv(safe_uv, draw.uv_repeat_0.xy, draw.uv_xform_albedo);
        let texel = textureSampleLevel(albedo_map, albedo_sampler, uv, 0.0);
        albedo *= texel.xyz;
        alpha *= texel.w;
    }
    if draw.flags.x == 1u {
        alpha = 1.0;
    } else if draw.flags.x == 2u {
        if alpha < draw.surface.z {
            discard;
        }
        alpha = 1.0;
    }
    if alpha <= 0.0 {
        discard;
    }
    var normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    if back && double_sided {
        normal = -normal;
    }
    if (draw.flags.w & 8u) != 0u {
        let darkness = draw.surface.w * (1.0 - shadow_mask(input.world, normal));
        if darkness <= 0.0 {
            discard;
        }
        return ShadedMain(vec4f(0.0, 0.0, 0.0, darkness), input.world, normal, albedo, vec3f(0.0), alpha, 0.0, false);
    }
    if (draw.flags.w & 16u) != 0u {
        return ShadedMain(vec4f(albedo * alpha, alpha), input.world, normal, albedo, vec3f(0.0), alpha, 0.0, false);
    }
    var shaded = albedo;
    var roughness = 0.0;
    if !wireframe {
        if (draw.flags.w & 64u) != 0u {
            let uv = transform_uv(safe_uv, draw.uv_repeat_1.xy, draw.uv_xform_normal);
            let n_sample = textureSampleLevel(normal_map, normal_sampler, uv, 0.0).xyz;
            normal = perturb_normal(dp1, dp2, duv1, duv2, normal, n_sample);
        }
        var metalness = draw.surface.x;
        roughness = draw.surface.y;
        if (draw.flags.w & 128u) != 0u {
            let uv = transform_uv(safe_uv, draw.uv_repeat_1.zw, draw.uv_xform_roughness);
            let r_sample = textureSampleLevel(roughness_map, roughness_sampler, uv, 0.0);
            roughness *= r_sample.y;
            if (draw.flags.w & 256u) != 0u {
                metalness *= r_sample.z;
            }
        }
        var emissive = draw.emissive.xyz;
        if (draw.flags.w & 32u) != 0u {
            let uv = transform_uv(safe_uv, draw.uv_repeat_0.zw, draw.uv_xform_emissive);
            emissive *= textureSampleLevel(emissive_map, emissive_sampler, uv, 0.0).xyz;
        }
        var ao = 1.0;
        if (draw.flags.w & 512u) != 0u {
            let uv = transform_uv(safe_uv, draw.coat.zw, draw.uv_xform_ao);
            ao = textureSampleLevel(ao_map, ao_sampler, uv, 0.0).x;
        }
        let receive = (draw.flags.w & 4u) == 0u;
        shaded = shade(
            input.world,
            normal,
            albedo,
            metalness,
            roughness,
            draw.coat.x,
            draw.coat.y,
            draw.sheen.w,
            draw.sheen.xyz,
            draw.emissive.w,
            (draw.flags.w >> 12u) & 31u,
            draw.aniso.x,
            draw.aniso.y,
            draw.aniso.z,
            draw.iridescence.x,
            draw.iridescence.y,
            draw.iridescence.z,
            emissive,
            ao,
            receive,
            draw.transmission.x,
        );
    }
    var fogged = shaded;
    if frame.fog.w > 0.0 {
        fogged = mix(shaded, frame.fog.xyz, fog_amount(input.world));
    }
    return ShadedMain(
        vec4f(fogged * alpha, alpha),
        input.world,
        normal,
        albedo,
        shaded,
        alpha,
        roughness,
        draw.transmission.x > 0.0 && !wireframe,
    );
}

fn refractive_fragment(m: ShadedMain) -> vec4f {
    let view = normalize_or(frame.eye.xyz - m.world, vec3f(0.0, 0.0, 1.0));
    let facing = select(-m.normal, m.normal, dot(m.normal, view) >= 0.0);
    let exit = m.world + refract(-view, facing, 1.0 / draw.transmission.y) * draw.transmission.z;
    var clip = frame.view_projection * vec4f(exit, 1.0);
    if clip.w <= 0.0 {
        clip = frame.view_projection * vec4f(m.world, 1.0);
    }
    let uv = clamp(vec2f(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5), vec2f(0.0), vec2f(1.0));
    let level = m.roughness * (f32(textureNumLevels(transmission_map)) - 1.0);
    let behind = textureSampleLevel(transmission_map, transmission_sampler, uv, level);
    let tint = exp(log(max(draw.attenuation.xyz, vec3f(1e-4))) * (draw.transmission.z * draw.transmission.w)) * m.albedo;
    let transmission = draw.transmission.x;
    var straight = m.shaded + transmission * behind.xyz * tint;
    if frame.fog.w > 0.0 {
        straight = mix(straight, frame.fog.xyz, fog_amount(m.world));
    }
    let coverage = 1.0 - transmission * (1.0 - behind.w);
    let glow = clamp(max(straight.x, max(straight.y, straight.z)), 0.0, 1.0) * (1.0 - coverage);
    return vec4f(straight * m.alpha, m.alpha * (coverage + glow));
}

@fragment
fn fs_main(input: VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    return shade_main(input, front_facing).out;
}

@fragment
fn fs_refractive(input: VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    let m = shade_main(input, front_facing);
    if m.refractive {
        return refractive_fragment(m);
    }
    return m.out;
}

@fragment
fn fs_reflector(input: VertexOut) -> @location(0) vec4f {
    let normal = normalize_or(input.normal, vec3f(0.0, 1.0, 0.0));
    let view = normalize_or(frame.eye.xyz - input.world, vec3f(0.0, 0.0, 1.0));
    let nv = clamp(dot(normal, view), 0.0, 1.0);
    let fresnel_term = pow(1.0 - nv, 5.0);
    let strength = clamp(draw.transmission.x * (1.0 + draw.transmission.y * fresnel_term), 0.0, 1.0);
    let clip = frame.view_projection * vec4f(input.world, 1.0);
    if clip.w <= 0.0 || strength <= 0.0 {
        discard;
    }
    let uv = clamp(vec2f(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5), vec2f(0.0), vec2f(1.0));
    let level = draw.surface.y * (f32(textureNumLevels(transmission_map)) - 1.0);
    let sample = textureSampleLevel(transmission_map, transmission_sampler, uv, level);
    let alpha = sample.w * strength;
    if alpha <= 0.0 {
        discard;
    }
    return vec4f(sample.xyz * draw.color.xyz * strength, alpha);
}
