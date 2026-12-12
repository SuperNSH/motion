struct Tone {
    background: vec4f,
    info: vec4u,
}

@group(0) @binding(0) var<uniform> tone: Tone;
@group(0) @binding(1) var radiance: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn aces(x: f32) -> f32 {
    let value = max(x, 0.0);
    return clamp((value * (2.51 * value + 0.03)) / (value * (2.43 * value + 0.59) + 0.14), 0.0, 1.0);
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
    var rgb = vec3f(0.0);
    var alpha = 0.0;
    if average.w > 0.0 {
        alpha = average.w;
        let straight = average.xyz / alpha;
        rgb = vec3f(aces(straight.x), aces(straight.y), aces(straight.z)) * alpha;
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
