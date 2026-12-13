struct Tone {
    background: vec4f,
    info: vec4u,
    grade: vec4f,
}

@group(0) @binding(0) var<uniform> tone: Tone;
@group(0) @binding(1) var radiance: texture_2d<f32>;
@group(0) @binding(2) var glow: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn aces(x: f32) -> f32 {
    let value = max(x, 0.0);
    return clamp((value * (2.51 * value + 0.03)) / (value * (2.43 * value + 0.59) + 0.14), 0.0, 1.0);
}

// why: Khronos PBR Neutral keeps hue and saturation below 0.76 so brand colours survive; constants are its spec's.
fn neutral(input: vec3f) -> vec3f {
    let start = 0.8 - 0.04;
    let desaturation = 0.15;
    let color_in = max(input, vec3f(0.0));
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
            return vec3f(aces(color.x), aces(color.y), aces(color.z));
        }
    }
}

fn to_srgb(value: f32) -> f32 {
    let linear = clamp(value, 0.0, 1.0);
    var encoded = linear * 12.92;
    if linear > 0.0031308 {
        encoded = 1.055 * pow(linear, 1.0 / 2.4) - 0.055;
    }
    return round(encoded * 255.0) / 255.0;
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let factor = tone.info.y;
    let base = vec2u(position.xy) * factor;
    var sum = vec4f(0.0);
    for (var y = 0u; y < factor; y++) {
        for (var x = 0u; x < factor; x++) {
            sum += textureLoad(radiance, base + vec2u(x, y), 0);
        }
    }
    let average = sum / f32(factor * factor);
    var light = average.xyz * tone.grade.x;
    var alpha = average.w;
    if tone.info.w != 0u {
        let bloom = textureLoad(glow, vec2u(position.xy), 0).xyz * tone.grade.y;
        light += bloom;
        alpha = clamp(alpha + max(bloom.x, max(bloom.y, bloom.z)) * (1.0 - alpha), 0.0, 1.0);
    }
    var rgb = vec3f(0.0);
    if alpha > 0.0 {
        rgb = tone_map(light / alpha) * alpha;
    }
    if tone.info.x != 0u {
        let behind = 1.0 - alpha;
        rgb += tone.background.xyz * tone.background.w * behind;
        alpha += tone.background.w * behind;
    }
    var straight = vec3f(0.0);
    if alpha > 0.0 {
        straight = rgb / alpha;
    }
    return vec4f(to_srgb(straight.x), to_srgb(straight.y), to_srgb(straight.z), round(clamp(alpha, 0.0, 1.0) * 255.0) / 255.0);
}
