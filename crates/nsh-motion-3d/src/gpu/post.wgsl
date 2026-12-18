struct PostParams {
    grades: vec4f,
    grain: f32,
    seed: u32,
    width: u32,
    height: u32,
}

@group(0) @binding(0) var<uniform> post: PostParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn grain_hash(px: u32, py: u32, seed: u32) -> f32 {
    var h = (px * 0x9E3779B1u) ^ (py * 0x85EBCA77u) ^ (seed * 0xC2B2AE3Du);
    h ^= h >> 16u;
    h *= 0x7FEB352Du;
    h ^= h >> 15u;
    h *= 0x846CA68Bu;
    h ^= h >> 16u;
    return f32(h >> 8u) * (2.0 / 16777215.0) - 1.0;
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let size = vec2f(f32(post.width), f32(post.height));
    let px = min(u32(floor(position.x)), post.width - 1u);
    let py = min(u32(floor(position.y)), post.height - 1u);
    let coord = vec2i(i32(px), i32(py));
    let center = textureLoad(src, coord, 0);
    let uv = (vec2f(f32(px), f32(py)) + 0.5) / size;

    var rgb = center.rgb;
    let ca = post.grades.y;
    if ca > 0.0 {
        let dir = uv - 0.5;
        let uv_r = clamp(uv + dir * ca, vec2f(0.0), vec2f(1.0));
        let uv_b = clamp(uv - dir * ca, vec2f(0.0), vec2f(1.0));
        let r = textureSampleLevel(src, linear_sampler, uv_r, 0.0).r;
        let b = textureSampleLevel(src, linear_sampler, uv_b, 0.0).b;
        rgb = vec3f(r, center.g, b);
    }

    let contrast = post.grades.w;
    if contrast != 1.0 {
        rgb = clamp((rgb - 0.5) * contrast + 0.5, vec3f(0.0), vec3f(1.0));
    }

    let saturation = post.grades.z;
    if saturation != 1.0 {
        let luma = dot(rgb, vec3f(0.2126, 0.7152, 0.0722));
        rgb = clamp(vec3f(luma) + (rgb - vec3f(luma)) * saturation, vec3f(0.0), vec3f(1.0));
    }

    let vignette = post.grades.x;
    if vignette > 0.0 {
        let radius = length(uv * 2.0 - 1.0) / sqrt(2.0);
        let factor = 1.0 - vignette * smoothstep(0.35, 1.0, radius);
        rgb *= factor;
    }

    if post.grain > 0.0 {
        let noise = grain_hash(px, py, post.seed) * post.grain;
        rgb = clamp(rgb + vec3f(noise), vec3f(0.0), vec3f(1.0));
    }

    return vec4f(round(rgb * 255.0) / 255.0, center.a);
}
