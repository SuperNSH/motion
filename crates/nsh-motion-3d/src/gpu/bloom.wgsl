const TAPS: i32 = 16;

struct Bloom {
    params: vec4f,
    flags: vec4u,
    weights: array<vec4f, 9>,
}

@group(0) @binding(0) var<uniform> bloom: Bloom;
@group(0) @binding(1) var source: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_bright(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let factor = bloom.flags.x;
    let base = vec2u(position.xy) * factor;
    var sum = vec4f(0.0);
    for (var y = 0u; y < factor; y++) {
        for (var x = 0u; x < factor; x++) {
            sum += textureLoad(source, base + vec2u(x, y), 0);
        }
    }
    let average = sum / f32(factor * factor);
    if average.w <= 0.0 {
        return vec4f(0.0);
    }
    let straight = average.xyz * bloom.params.x / average.w;
    return vec4f(max(straight - vec3f(bloom.params.y), vec3f(0.0)) * average.w, 0.0);
}

fn fetch(along: i32, across: i32, limit: i32) -> vec3f {
    if along < 0 || along >= limit {
        return vec3f(0.0);
    }
    if bloom.flags.y != 0u {
        return textureLoad(source, vec2i(along, across), 0).xyz;
    }
    return textureLoad(source, vec2i(across, along), 0).xyz;
}

@fragment
fn fs_blur(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(source));
    let pixel = vec2i(position.xy);
    var along = pixel.y;
    var across = pixel.x;
    var limit = size.y;
    if bloom.flags.y != 0u {
        along = pixel.x;
        across = pixel.y;
        limit = size.x;
    }
    var sum = vec3f(0.0);
    for (var tap = -TAPS; tap <= TAPS; tap++) {
        let slot = u32(tap + TAPS);
        let weight = bloom.weights[slot / 4u][slot % 4u];
        let at = f32(along) + f32(tap) * bloom.params.z;
        let base = floor(at);
        let fraction = at - base;
        let index = i32(base);
        sum += mix(fetch(index, across, limit), fetch(index + 1, across, limit), fraction) * weight;
    }
    return vec4f(sum, 0.0);
}
