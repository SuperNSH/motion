const PI: f32 = 3.14159265358979;
const MAX_LIGHTS: u32 = 32u;
const NO_SHADOW: u32 = 0xffffffffu;
const SHADOW_BIAS: f32 = 0.002;

struct Light {
    kind: vec4f,
    vector: vec4f,
    radiance: vec4f,
    axis: vec4f,
    cone: vec4f,
}

struct Frame {
    view_projection: mat4x4f,
    light_view_projection: mat4x4f,
    eye: vec4f,
    ambient: vec4f,
    sh: array<vec4f, 9>,
    info: vec4u,
    shadow: vec4f,
    fog: vec4f,
    fog_params: vec4f,
    lights: array<Light, MAX_LIGHTS>,
}

struct Draw {
    model: mat4x4f,
    normal: mat4x4f,
    color: vec4f,
    emissive: vec4f,
    surface: vec4f,
    flags: vec4u,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> draw: Draw;
@group(1) @binding(1) var albedo_map: texture_2d<f32>;
@group(1) @binding(2) var albedo_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) color: vec4f,
    @location(4) bary: vec3f,
}

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
    @location(1) @interpolate(perspective, centroid) normal: vec3f,
    @location(2) @interpolate(perspective, centroid) uv: vec2f,
    @location(3) @interpolate(perspective, centroid) color: vec4f,
    @location(4) bary: vec3f,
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
fn vs_shadow(vertex: VertexIn) -> @builtin(position) vec4f {
    return frame.light_view_projection * draw.model * vec4f(vertex.position, 1.0);
}

fn ggx(nh: f32, alpha2: f32) -> f32 {
    let denominator = nh * nh * (alpha2 - 1.0) + 1.0;
    return alpha2 / max(PI * denominator * denominator, 1e-7);
}

fn smith(nl: f32, nv: f32, alpha2: f32) -> f32 {
    let lambda_v = nl * sqrt(nv * nv * (1.0 - alpha2) + alpha2);
    let lambda_l = nv * sqrt(nl * nl * (1.0 - alpha2) + alpha2);
    return 0.5 / max(lambda_v + lambda_l, 1e-7);
}

fn pow5(value: f32) -> f32 {
    let squared = value * value;
    return squared * squared * value;
}

fn lobe(direction: vec3f, axis: vec3f, power: f32) -> f32 {
    return pow(max(dot(direction, normalize(axis)), 0.0), power);
}

fn sky(direction: vec3f) -> vec3f {
    let up = clamp(direction.y, -1.0, 1.0);
    switch frame.info.y {
        case 0u: {
            let base = mix(vec3f(0.05), vec3f(0.3), (up + 1.0) * 0.5);
            let ceiling = lobe(direction, vec3f(0.0, 1.0, 0.0), 2.0) * 0.8;
            let key = lobe(direction, vec3f(0.35, 1.0, 0.45), 5.0) * 2.4;
            let fill = lobe(direction, vec3f(-1.0, 0.25, 0.6), 8.0) * 0.9;
            let rim = lobe(direction, vec3f(0.2, 0.3, -1.0), 14.0) * 0.9;
            return base + vec3f(ceiling) + vec3f(key, key * 0.98, key * 0.95)
                + vec3f(fill * 0.95, fill, fill * 1.05) + vec3f(rim);
        }
        case 1u: {
            let horizon = vec3f(1.0, 0.52, 0.30) * 0.55;
            let zenith = vec3f(0.10, 0.14, 0.32) * 0.5;
            let ground = vec3f(0.10, 0.06, 0.05) * 0.4;
            var color = mix(horizon, ground, min(-up, 1.0));
            if up >= 0.0 {
                color = mix(horizon, zenith, pow(up, 0.6));
            }
            return color + vec3f(1.0, 0.78, 0.5) * lobe(direction, vec3f(-0.5, 0.22, -0.8), 40.0) * 7.0;
        }
        case 2u: {
            let zenith = vec3f(0.008, 0.012, 0.03);
            let horizon = vec3f(0.03, 0.04, 0.08);
            let color = mix(horizon, zenith, sqrt(max(up, 0.0)));
            return color + vec3f(0.7, 0.8, 1.0) * lobe(direction, vec3f(0.6, 0.7, -0.35), 60.0) * 3.0;
        }
        default: {
            return vec3f(0.0);
        }
    }
}

fn irradiance(n: vec3f) -> vec3f {
    let c1 = 0.429043;
    let c2 = 0.511664;
    let c3 = 0.743125;
    let c4 = 0.886227;
    let c5 = 0.247708;
    let sh = frame.sh;
    return c4 * sh[0].xyz + 2.0 * c2 * (sh[3].xyz * n.x + sh[1].xyz * n.y + sh[2].xyz * n.z)
        + c1 * sh[8].xyz * (n.x * n.x - n.y * n.y) + c3 * sh[6].xyz * n.z * n.z - c5 * sh[6].xyz
        + 2.0 * c1 * (sh[4].xyz * n.x * n.y + sh[7].xyz * n.x * n.z + sh[5].xyz * n.y * n.z);
}

fn shadow_factor(position: vec3f, normal: vec3f) -> f32 {
    let size = frame.shadow.y;
    let offset = position + normal * frame.shadow.x * 1.5;
    let clip = frame.light_view_projection * vec4f(offset, 1.0);
    let u = (clip.x * 0.5 + 0.5) * size;
    let v = (0.5 - clip.y * 0.5) * size;
    if u < 0.0 || u >= size || v < 0.0 || v >= size || clip.z < 0.0 || clip.z > 1.0 {
        return 1.0;
    }
    let texel = vec2f(floor(u), floor(v));
    var lit = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let at = clamp(texel + vec2f(f32(dx), f32(dy)), vec2f(0.0), vec2f(size - 1.0));
            lit += textureSampleCompareLevel(shadow_map, shadow_sampler, (at + 0.5) / size, clip.z - SHADOW_BIAS);
        }
    }
    return lit / 9.0;
}

fn smoothstep_clamped(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn shade(position: vec3f, normal: vec3f, albedo: vec3f, metalness: f32, roughness: f32, emissive: vec3f, receive: bool) -> vec3f {
    let view = normalize_or(frame.eye.xyz - position, vec3f(0.0, 0.0, 1.0));
    let nv = max(dot(normal, view), 1e-4);
    let alpha = max(roughness * roughness, 1e-3);
    let alpha2 = alpha * alpha;
    let f0 = mix(vec3f(0.04), albedo, metalness);
    let diffuse_albedo = albedo * (1.0 - metalness);
    var color = vec3f(0.0);
    for (var index = 0u; index < frame.info.x; index++) {
        let light = frame.lights[index];
        var to_light = light.vector.xyz;
        var radiance = light.radiance.xyz;
        if light.kind.x > 0.5 {
            let offset = light.vector.xyz - position;
            let distance2 = max(dot(offset, offset), 1e-4);
            to_light = offset / sqrt(distance2);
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
        if index == frame.info.z && receive {
            visibility = shadow_factor(position, normal);
        }
        if visibility <= 0.0 {
            continue;
        }
        let half_vector = normalize_or(to_light + view, vec3f(0.0));
        let nh = max(dot(normal, half_vector), 0.0);
        let vh = max(dot(view, half_vector), 0.0);
        let fresnel = f0 + (vec3f(1.0) - f0) * pow5(1.0 - vh);
        let specular = fresnel * (ggx(nh, alpha2) * smith(nl, nv, alpha2));
        let diffuse = (vec3f(1.0) - fresnel) * diffuse_albedo / PI;
        color += (diffuse + specular) * radiance * (nl * visibility);
    }
    color += diffuse_albedo * frame.ambient.xyz;
    let diffuse_light = irradiance(normal) / PI;
    let fresnel_ibl = f0 + (max(vec3f(1.0 - roughness), f0) - f0) * pow5(1.0 - nv);
    color += (vec3f(1.0) - fresnel_ibl) * diffuse_albedo * diffuse_light;
    let reflected = 2.0 * nv * normal - view;
    let sharp = sky(reflected);
    let blurred = irradiance(reflected) / PI;
    color += mix(sharp, blurred, roughness * roughness) * fresnel_ibl;
    return color + emissive;
}

fn fog_amount(distance: f32) -> f32 {
    if frame.fog.w == 1.0 {
        return clamp((distance - frame.fog_params.x) / max(frame.fog_params.y - frame.fog_params.x, 1e-6), 0.0, 1.0);
    }
    let depth = frame.fog_params.z * distance;
    return 1.0 - exp(-depth * depth);
}

fn edge_distance(weight: f32) -> f32 {
    let gradient = length(vec2f(dpdx(weight), dpdy(weight)));
    return weight / max(gradient, 1e-8);
}

@fragment
fn fs_main(input: VertexOut, @builtin(front_facing) front_facing: bool) -> @location(0) vec4f {
    let edges = vec3f(edge_distance(input.bary.x), edge_distance(input.bary.y), edge_distance(input.bary.z));
    let wireframe = draw.flags.y != 0u;
    let double_sided = draw.flags.z != 0u;
    let mirrored = (draw.flags.w & 2u) != 0u;
    let back = front_facing == mirrored;
    if back && !double_sided {
        discard;
    }
    if wireframe && all(edges >= vec3f(1.0)) {
        discard;
    }
    var albedo = draw.color.xyz * input.color.xyz;
    var alpha = draw.color.w * input.color.w;
    if (draw.flags.w & 1u) != 0u {
        let uv = select(vec2f(0.0), input.uv, input.uv == input.uv & abs(input.uv) < vec2f(3.0e38));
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
        var visibility = 1.0;
        if frame.info.z != NO_SHADOW {
            visibility = shadow_factor(input.world, normal);
        }
        let darkness = draw.surface.w * (1.0 - visibility);
        if darkness <= 0.0 {
            discard;
        }
        return vec4f(0.0, 0.0, 0.0, darkness);
    }
    var shaded = albedo;
    if !wireframe {
        let receive = (draw.flags.w & 4u) == 0u;
        shaded = shade(input.world, normal, albedo, draw.surface.x, draw.surface.y, draw.emissive.xyz, receive);
    }
    if frame.fog.w > 0.0 {
        shaded = mix(shaded, frame.fog.xyz, fog_amount(distance(input.world, frame.eye.xyz)));
    }
    return vec4f(shaded * alpha, alpha);
}
