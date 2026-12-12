struct Frame {
    width: u32,
    height: u32,
    planar: u32,
    pad: u32,
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> planes: array<u32>;
@group(0) @binding(2) var<uniform> frame: Frame;

fn rgb(x: u32, y: u32) -> vec3<i32> {
    let texel = textureLoad(picture, vec2<i32>(i32(x), i32(y)), 0);
    return vec3<i32>(round(texel.rgb * 255.0));
}

fn luma(c: vec3<i32>) -> u32 {
    return u32(16 + ((187 * c.r + 629 * c.g + 63 * c.b + 512) >> 10u));
}

fn blue(c: vec3<i32>) -> i32 {
    return 128 + ((-103 * c.r - 347 * c.g + 450 * c.b + 512) >> 10u);
}

fn red(c: vec3<i32>) -> i32 {
    return 128 + ((450 * c.r - 409 * c.g - 41 * c.b + 512) >> 10u);
}

fn pack(bytes: vec4<u32>) -> u32 {
    return bytes.x | (bytes.y << 8u) | (bytes.z << 16u) | (bytes.w << 24u);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x * 8u;
    let y = id.y * 2u;
    if (x >= frame.width || y >= frame.height) {
        return;
    }
    var blues: array<u32, 4>;
    var reds: array<u32, 4>;
    for (var row = 0u; row < 2u; row++) {
        var lumas: array<u32, 8>;
        for (var k = 0u; k < 8u; k++) {
            lumas[k] = luma(rgb(x + k, y + row));
        }
        let word = ((y + row) * frame.width + x) / 4u;
        planes[word] = pack(vec4<u32>(lumas[0], lumas[1], lumas[2], lumas[3]));
        planes[word + 1u] = pack(vec4<u32>(lumas[4], lumas[5], lumas[6], lumas[7]));
    }
    for (var block = 0u; block < 4u; block++) {
        var sum_blue = 0;
        var sum_red = 0;
        for (var corner = 0u; corner < 4u; corner++) {
            let c = rgb(x + 2u * block + (corner & 1u), y + (corner >> 1u));
            sum_blue += blue(c);
            sum_red += red(c);
        }
        blues[block] = u32((sum_blue + 2) / 4);
        reds[block] = u32((sum_red + 2) / 4);
    }
    let luma_bytes = frame.width * frame.height;
    if (frame.planar == 1u) {
        let at = (y / 2u) * (frame.width / 2u) + x / 2u;
        planes[(luma_bytes + at) / 4u] = pack(vec4<u32>(blues[0], blues[1], blues[2], blues[3]));
        planes[(luma_bytes + luma_bytes / 4u + at) / 4u] = pack(vec4<u32>(reds[0], reds[1], reds[2], reds[3]));
    } else {
        let at = (luma_bytes + (y / 2u) * frame.width + x) / 4u;
        planes[at] = pack(vec4<u32>(blues[0], reds[0], blues[1], reds[1]));
        planes[at + 1u] = pack(vec4<u32>(blues[2], reds[2], blues[3], reds[3]));
    }
}
