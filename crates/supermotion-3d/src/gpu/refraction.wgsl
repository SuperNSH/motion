@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn tap(base: vec2i, offset: vec2i, dims: vec2i) -> vec4f {
    return textureLoad(source, min(base + offset, dims - vec2i(1)), 0);
}

@fragment
fn fs_mip(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let dims = vec2i(textureDimensions(source));
    let base = vec2i(position.xy) * 2;
    return (tap(base, vec2i(0, 0), dims) + tap(base, vec2i(1, 0), dims) + tap(base, vec2i(0, 1), dims)
        + tap(base, vec2i(1, 1), dims)) * 0.25;
}
