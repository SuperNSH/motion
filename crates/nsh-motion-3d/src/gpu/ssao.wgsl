const TAU: f32 = 6.283185307179586;

const KERNEL: array<vec3f, 16> = array<vec3f, 16>(
    vec3f(0.0230965, 0.0000000, 0.0981993),
    vec3f(-0.0311263, 0.0285143, 0.0993111),
    vec3f(0.0053103, -0.0605076, 0.1057732),
    vec3f(0.0505550, 0.0659401, 0.1164650),
    vec3f(-0.1093754, -0.0193470, 0.1302660),
    vec3f(0.1229892, -0.0782357, 0.1460555),
    vec3f(-0.0487712, 0.1814266, 0.1627129),
    vec3f(-0.1096283, -0.2110827, 0.1791176),
    vec3f(0.2780533, 0.1015446, 0.1941490),
    vec3f(-0.3350769, 0.1383149, 0.2066866),
    vec3f(0.1853637, -0.3961114, 0.2156096),
    vec3f(0.1557564, 0.4965761, 0.2197975),
    vec3f(-0.5291467, -0.3066513, 0.2181297),
    vec3f(0.6939113, -0.1525545, 0.2094856),
    vec3f(-0.4697224, 0.6681318, 0.1927446),
    vec3f(-0.1194877, -0.9220786, 0.1667860),
);

struct SsaoParams {
    proj: vec4f,
    inv_proj: vec4f,
    settings: vec4f,
    size: vec4u,
}

@group(0) @binding(0) var<uniform> params: SsaoParams;
@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var occ_tex: texture_2d<f32>;
@group(0) @binding(3) var depth_ms: texture_depth_multisampled_2d;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_depth_resolve(@builtin(position) position: vec4f) -> @builtin(frag_depth) f32 {
    let coord = vec2i(position.xy);
    let d0 = textureLoad(depth_ms, coord, 0);
    let d1 = textureLoad(depth_ms, coord, 1);
    let d2 = textureLoad(depth_ms, coord, 2);
    let d3 = textureLoad(depth_ms, coord, 3);
    return min(min(d0, d1), min(d2, d3));
}

fn load_depth(px: i32, py: i32) -> f32 {
    let clamped = clamp(vec2i(px, py), vec2i(0), vec2i(i32(params.size.x) - 1, i32(params.size.y) - 1));
    return textureLoad(depth_tex, clamped, 0);
}

fn view_z(d: f32) -> f32 {
    if params.settings.w > 0.5 {
        return (d - params.proj.w) / params.proj.z;
    }
    return -params.proj.w / (d + params.proj.z);
}

fn view_pos(px: i32, py: i32, d: f32) -> vec3f {
    let uv = (vec2f(f32(px), f32(py)) + 0.5) / vec2f(f32(params.size.x), f32(params.size.y));
    let ndc = vec2f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let vz = view_z(d);
    if params.settings.w > 0.5 {
        return vec3f(ndc.x * params.inv_proj.x, ndc.y * params.inv_proj.y, vz);
    }
    return vec3f(ndc.x * params.inv_proj.x * (-vz), ndc.y * params.inv_proj.y * (-vz), vz);
}

fn project_uv(p: vec3f) -> vec2f {
    var ndc: vec2f;
    if params.settings.w > 0.5 {
        ndc = vec2f(p.x * params.proj.x, p.y * params.proj.y);
    } else {
        ndc = vec2f(p.x * params.proj.x / (-p.z), p.y * params.proj.y / (-p.z));
    }
    return vec2f(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}

fn normalize_or(value: vec3f, fallback: vec3f) -> vec3f {
    let length_squared = dot(value, value);
    if length_squared > 1e-20 && length_squared < 3.0e38 {
        return value * inverseSqrt(length_squared);
    }
    return fallback;
}

@fragment
fn fs_ssao(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let px = i32(position.x);
    let py = i32(position.y);
    let w = i32(params.size.x);
    let h = i32(params.size.y);
    let dc = load_depth(px, py);
    if dc >= 1.0 {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    let p = view_pos(px, py, dc);

    let valid_l = px > 0;
    let valid_r = px + 1 < w;
    let dl = select(1.0, load_depth(px - 1, py), valid_l);
    let dr = select(1.0, load_depth(px + 1, py), valid_r);
    let ok_l = valid_l && dl < 1.0;
    let ok_r = valid_r && dr < 1.0;
    var dp_dx = vec3f(1e-4, 0.0, 0.0);
    if ok_l && ok_r {
        if abs(dr - dc) < abs(dc - dl) {
            dp_dx = view_pos(px + 1, py, dr) - p;
        } else {
            dp_dx = p - view_pos(px - 1, py, dl);
        }
    } else if ok_r {
        dp_dx = view_pos(px + 1, py, dr) - p;
    } else if ok_l {
        dp_dx = p - view_pos(px - 1, py, dl);
    }

    let valid_u = py > 0;
    let valid_d = py + 1 < h;
    let du = select(1.0, load_depth(px, py - 1), valid_u);
    let dd = select(1.0, load_depth(px, py + 1), valid_d);
    let ok_u = valid_u && du < 1.0;
    let ok_d = valid_d && dd < 1.0;
    var dp_dy = vec3f(0.0, 1e-4, 0.0);
    if ok_u && ok_d {
        if abs(du - dc) < abs(dc - dd) {
            dp_dy = view_pos(px, py - 1, du) - p;
        } else {
            dp_dy = p - view_pos(px, py + 1, dd);
        }
    } else if ok_u {
        dp_dy = view_pos(px, py - 1, du) - p;
    } else if ok_d {
        dp_dy = p - view_pos(px, py + 1, dd);
    }

    let normal = normalize_or(cross(dp_dx, dp_dy), vec3f(0.0, 0.0, 1.0));
    let noise = fract(52.982918 * fract(0.06711056 * f32(px) + 0.00583715 * f32(py)));
    let angle = noise * TAU;
    let rvec = vec3f(cos(angle), sin(angle), 0.0);
    var tangent = rvec - normal * dot(normal, rvec);
    if dot(tangent, tangent) < 1e-8 {
        let fallback = select(vec3f(0.0, 1.0, 0.0), vec3f(1.0, 0.0, 0.0), abs(normal.x) < 0.9);
        tangent = fallback - normal * dot(normal, fallback);
    }
    tangent = normalize_or(tangent, vec3f(1.0, 0.0, 0.0));
    let bitangent = cross(normal, tangent);

    let radius = params.settings.x;
    let bias = params.settings.z;
    let is_ortho = params.settings.w > 0.5;
    var occlusion = 0.0;
    for (var i = 0u; i < 16u; i++) {
        let k = KERNEL[i];
        let sample_pos = p + (tangent * k.x + bitangent * k.y + normal * k.z) * radius;
        if !is_ortho && sample_pos.z >= -1e-4 {
            continue;
        }
        let suv = project_uv(sample_pos);
        if suv.x < 0.0 || suv.x >= 1.0 || suv.y < 0.0 || suv.y >= 1.0 {
            continue;
        }
        let sx = clamp(i32(floor(suv.x * f32(w))), 0, w - 1);
        let sy = clamp(i32(floor(suv.y * f32(h))), 0, h - 1);
        let sd = load_depth(sx, sy);
        if sd >= 1.0 {
            continue;
        }
        let sz = view_z(sd);
        if sz >= sample_pos.z + bias {
            let range_check = smoothstep(0.0, 1.0, radius / max(abs(p.z - sz), 1e-4));
            occlusion += range_check;
        }
    }
    return vec4f(clamp(occlusion / 16.0, 0.0, 1.0), 0.0, 0.0, 1.0);
}

@fragment
fn fs_ssao_blur(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let px = i32(position.x);
    let py = i32(position.y);
    let w = i32(params.size.x);
    let h = i32(params.size.y);
    let dc = load_depth(px, py);
    if dc >= 1.0 {
        return vec4f(1.0);
    }
    let vzc = view_z(dc);
    let inv_scale = 1.0 / max(params.settings.x * 0.5, 1e-4);
    var sum = 0.0;
    var wsum = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        let ny = clamp(py + dy, 0, h - 1);
        for (var dx = -1; dx <= 1; dx++) {
            let nx = clamp(px + dx, 0, w - 1);
            let dn = load_depth(nx, ny);
            if dn < 1.0 {
                let vzn = view_z(dn);
                let diff = abs(vzc - vzn) * inv_scale;
                let weight = exp(-2.0 * diff * diff);
                sum += textureLoad(occ_tex, vec2i(nx, ny), 0).x * weight;
                wsum += weight;
            }
        }
    }
    let occ = sum / max(wsum, 1e-4);
    let ao = clamp(1.0 - occ * params.settings.y, 0.0, 1.0);
    return vec4f(ao, ao, ao, 1.0);
}
