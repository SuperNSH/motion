const PI: f32 = 3.14159265358979;

struct Tone {
    background: vec4f,
    info: vec4u,
    grade: vec4f,
    forward: vec4f,
    right: vec4f,
    up: vec4f,
    env: vec4f,
}

@group(0) @binding(0) var<uniform> tone: Tone;
@group(0) @binding(1) var radiance: texture_2d<f32>;
@group(0) @binding(2) var glow: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;
@group(1) @binding(0) var env_map: texture_2d<f32>;
@group(1) @binding(1) var env_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn aces(color: vec3f) -> vec3f {
    let input = mat3x3f(
        vec3f(0.59719, 0.07600, 0.02840),
        vec3f(0.35458, 0.90834, 0.13383),
        vec3f(0.04823, 0.01566, 0.83777),
    );
    let output = mat3x3f(
        vec3f(1.60475, -0.10208, -0.00327),
        vec3f(-0.53108, 1.10813, -0.07276),
        vec3f(-0.07367, -0.00605, 1.07602),
    );
    let v = input * clamp(color, vec3f(0.0), vec3f(65504.0));
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.432951) + 0.238081;
    return clamp(output * (a / b), vec3f(0.0), vec3f(1.0));
}

// why: Khronos PBR Neutral keeps hue and saturation below 0.76 so brand colours survive; constants are its spec's.
fn neutral(input: vec3f) -> vec3f {
    let start = 0.8 - 0.04;
    let desaturation = 0.15;
    let color_in = clamp(input, vec3f(0.0), vec3f(65504.0));
    let low = min(color_in.x, min(color_in.y, color_in.z));
    var offset = 0.04;
    if low < 0.08 {
        offset = low - 6.25 * low * low;
    }
    let color = color_in - vec3f(offset);
    let peak = max(color.x, max(color.y, color.z));
    if peak < start {
        return clamp(color, vec3f(0.0), vec3f(1.0));
    }
    let room = 1.0 - start;
    let new_peak = 1.0 - room * room / (peak + room - start);
    let scaled = color * (new_peak / peak);
    let fade = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return clamp(mix(scaled, vec3f(new_peak), fade), vec3f(0.0), vec3f(1.0));
}

fn tone_map(color: vec3f) -> vec3f {
    switch tone.info.z {
        case 1u: {
            return neutral(color);
        }
        case 2u: {
            return clamp(color, vec3f(0.0), vec3f(1.0));
        }
        default: {
            return aces(color);
        }
    }
}

fn normalize_or(value: vec3f, fallback: vec3f) -> vec3f {
    let length_squared = dot(value, value);
    if length_squared > 1e-20 && length_squared < 3.0e38 {
        return value * inverseSqrt(length_squared);
    }
    return fallback;
}

fn to_srgb3(value: vec3f) -> vec3f {
    let linear = clamp(value, vec3f(0.0), vec3f(1.0));
    let high = 1.055 * pow(linear, vec3f(1.0 / 2.4)) - vec3f(0.055);
    let encoded = select(linear * 12.92, high, linear > vec3f(0.0031308));
    return round(encoded * 255.0) / 255.0;
}

fn resolved_pixel(position: vec4f) -> vec4f {
    if tone.info.y == 1u {
        return textureLoad(radiance, vec2i(position.xy), 0);
    }
    let uv = position.xy * f32(tone.info.y) / vec2f(textureDimensions(radiance));
    return textureSampleLevel(radiance, linear_sampler, uv, 0.0);
}

fn sky_radiance(uv: vec2f) -> vec3f {
    let ndc = vec2f(uv.x, 1.0 - uv.y) * 2.0 - 1.0;
    var direction = tone.forward.xyz;
    if tone.up.w == 0.0 {
        let side = tone.right.xyz * (ndc.x * tone.forward.w) + tone.up.xyz * (ndc.y * tone.right.w);
        direction = normalize_or(tone.forward.xyz + side, tone.forward.xyz);
    }
    let rotated = vec3f(
        direction.x * tone.env.x - direction.z * tone.env.y,
        direction.y,
        direction.x * tone.env.y + direction.z * tone.env.x,
    );
    let sky_uv = vec2f(
        atan2(rotated.z, rotated.x) * (1.0 / (2.0 * PI)) + 0.5,
        acos(clamp(rotated.y, -1.0, 1.0)) * (1.0 / PI),
    );
    return textureSampleLevel(env_map, env_sampler, sky_uv, tone.env.w).xyz * tone.env.z;
}

fn backdrop_pixel(position: vec4f) -> vec4f {
    let average = resolved_pixel(position);
    var rgb = average.xyz;
    var alpha = average.w;
    if tone.info.x == 1u {
        let behind = 1.0 - alpha;
        rgb += tone.background.xyz * tone.background.w * behind;
        alpha += tone.background.w * behind;
    } else if tone.info.x == 2u {
        rgb += sky_radiance(position.xy * f32(tone.info.y) / vec2f(textureDimensions(radiance))) * (1.0 - alpha);
        alpha = 1.0;
    }
    return vec4f(rgb, alpha);
}

@fragment
fn fs_backdrop(@builtin(position) position: vec4f) -> @location(0) vec4f {
    return backdrop_pixel(position);
}

@fragment
fn fs_accum(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let pixel = select(resolved_pixel(position), backdrop_pixel(position), tone.info.x == 2u);
    return pixel * tone.grade.z;
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let factor = tone.info.y;
    let rad_size = vec2f(textureDimensions(radiance));
    let uv = position.xy * f32(factor) / rad_size;
    let average = resolved_pixel(position);
    var light = average.xyz * tone.grade.x;
    var alpha = average.w;
    if tone.info.w != 0u {
        let bloom = textureSampleLevel(glow, linear_sampler, uv, 0.0).xyz * tone.grade.y;
        light += bloom;
        alpha = clamp(alpha + max(bloom.x, max(bloom.y, bloom.z)) * (1.0 - alpha), 0.0, 1.0);
    }
    if alpha <= 0.0 && tone.info.x == 0u {
        return vec4f(0.0);
    }
    var rgb = vec3f(0.0);
    if alpha > 0.0 {
        rgb = tone_map(light / alpha) * alpha;
    }
    if tone.info.x == 1u {
        let behind = 1.0 - alpha;
        rgb += tone.background.xyz * tone.background.w * behind;
        alpha += tone.background.w * behind;
    } else if tone.info.x == 2u {
        rgb += tone_map(sky_radiance(uv) * tone.grade.x) * (1.0 - alpha);
        alpha = 1.0;
    }
    var straight = vec3f(0.0);
    if alpha > 0.0 {
        straight = rgb / alpha;
    }
    return vec4f(to_srgb3(straight), round(clamp(alpha, 0.0, 1.0) * 255.0) / 255.0);
}
