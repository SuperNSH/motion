struct Blend {
    width: u32,
    height: u32,
    count: u32,
    flags: u32,
    total: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    weights: array<vec4<u32>, 2>,
}

const CLEAR: u32 = 1u;
const TO_PIXELS: u32 = 2u;
const TO_TARGET: u32 = 4u;
const RESOLVE: u32 = 6u;

@group(0) @binding(0) var frame0: texture_2d<f32>;
@group(0) @binding(1) var frame1: texture_2d<f32>;
@group(0) @binding(2) var frame2: texture_2d<f32>;
@group(0) @binding(3) var frame3: texture_2d<f32>;
@group(0) @binding(4) var frame4: texture_2d<f32>;
@group(0) @binding(5) var frame5: texture_2d<f32>;
@group(0) @binding(6) var frame6: texture_2d<f32>;
@group(0) @binding(7) var frame7: texture_2d<f32>;
@group(0) @binding(8) var<storage, read_write> sums: array<vec4<u32>>;
@group(0) @binding(9) var<uniform> blend: Blend;
@group(0) @binding(10) var<storage, read> curves: array<u32>;
@group(0) @binding(11) var<storage, read_write> pixels: array<u32>;
@group(0) @binding(12) var picture: texture_storage_2d<rgba8unorm, write>;

fn texel(index: u32, at: vec2<i32>) -> vec4<f32> {
    switch index {
        case 0u: { return textureLoad(frame0, at, 0); }
        case 1u: { return textureLoad(frame1, at, 0); }
        case 2u: { return textureLoad(frame2, at, 0); }
        case 3u: { return textureLoad(frame3, at, 0); }
        case 4u: { return textureLoad(frame4, at, 0); }
        case 5u: { return textureLoad(frame5, at, 0); }
        case 6u: { return textureLoad(frame6, at, 0); }
        default: { return textureLoad(frame7, at, 0); }
    }
}

fn to_linear(level: u32) -> u32 {
    return curves[level];
}

fn to_srgb(linear: u32) -> u32 {
    return (curves[256u + linear / 4u] >> ((linear % 4u) * 8u)) & 255u;
}

fn resolved(sum: vec4<u32>) -> vec4<u32> {
    let half = blend.total / 2u;
    let alpha = (sum.a + half) / blend.total;
    if (alpha == 0u) {
        return vec4<u32>(0u);
    }
    let premultiplied = (sum.rgb + half) / blend.total;
    let linear = min((premultiplied * 255u + alpha / 2u) / alpha, vec3<u32>(65535u));
    return vec4<u32>(to_srgb(linear.r), to_srgb(linear.g), to_srgb(linear.b), alpha);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= blend.width || id.y >= blend.height) {
        return;
    }
    let at = vec2<i32>(id.xy);
    let index = id.y * blend.width + id.x;
    var sum = vec4<u32>(0u);
    if ((blend.flags & CLEAR) == 0u) {
        sum = sums[index];
    }
    for (var i = 0u; i < blend.count; i++) {
        let premultiplied = vec4<u32>(round(texel(i, at) * 255.0));
        let alpha = premultiplied.a;
        if (alpha == 0u) {
            continue;
        }
        let straight = min((premultiplied.rgb * 255u + alpha / 2u) / alpha, vec3<u32>(255u));
        let linear = vec3<u32>(to_linear(straight.r), to_linear(straight.g), to_linear(straight.b));
        sum += blend.weights[i / 4u][i % 4u] * vec4<u32>((linear * alpha + 127u) / 255u, alpha);
    }
    if ((blend.flags & RESOLVE) == 0u) {
        sums[index] = sum;
        return;
    }
    let color = resolved(sum);
    if ((blend.flags & TO_PIXELS) != 0u) {
        pixels[index] = color.r | (color.g << 8u) | (color.b << 16u) | (color.a << 24u);
    }
    if ((blend.flags & TO_TARGET) != 0u) {
        let scaled = color.rgb * color.a + 128u;
        let eight = vec3<u32>(8u);
        let over_black = (scaled + (scaled >> eight)) >> eight;
        textureStore(picture, at, vec4<f32>(vec3<f32>(over_black), f32(color.a)) / 255.0);
    }
}
