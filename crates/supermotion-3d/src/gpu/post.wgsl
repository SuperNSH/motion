struct PostParams {
    grades: vec4f,
    grain: f32,
    seed: u32,
    width: u32,
    height: u32,
    lut_min: vec4f,
    lut_inv_span: vec4f,
}

@group(0) @binding(0) var<uniform> post: PostParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var lut_tex: texture_3d<f32>;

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

fn sample_lut(rgb: vec3f) -> vec3f {
    let size = post.lut_inv_span.w;
    let max_base = i32(size) - 2i;
    let norm = clamp((rgb - post.lut_min.xyz) * post.lut_inv_span.xyz, vec3f(0.0), vec3f(1.0));
    let scaled = norm * (size - 1.0);
    let x0 = min(i32(floor(scaled.x)), max_base);
    let y0 = min(i32(floor(scaled.y)), max_base);
    let z0 = min(i32(floor(scaled.z)), max_base);
    let fr = scaled.x - f32(x0);
    let fg = scaled.y - f32(y0);
    let fb = scaled.z - f32(z0);
    let c000 = textureLoad(lut_tex, vec3i(x0, y0, z0), 0i).rgb;
    let c111 = textureLoad(lut_tex, vec3i(x0 + 1i, y0 + 1i, z0 + 1i), 0i).rgb;
    if fr > fg {
        if fg > fb {
            let c100 = textureLoad(lut_tex, vec3i(x0 + 1i, y0, z0), 0i).rgb;
            let c110 = textureLoad(lut_tex, vec3i(x0 + 1i, y0 + 1i, z0), 0i).rgb;
            return c000 + fr * (c100 - c000) + fg * (c110 - c100) + fb * (c111 - c110);
        } else if fr > fb {
            let c100 = textureLoad(lut_tex, vec3i(x0 + 1i, y0, z0), 0i).rgb;
            let c101 = textureLoad(lut_tex, vec3i(x0 + 1i, y0, z0 + 1i), 0i).rgb;
            return c000 + fr * (c100 - c000) + fb * (c101 - c100) + fg * (c111 - c101);
        } else {
            let c001 = textureLoad(lut_tex, vec3i(x0, y0, z0 + 1i), 0i).rgb;
            let c101 = textureLoad(lut_tex, vec3i(x0 + 1i, y0, z0 + 1i), 0i).rgb;
            return c000 + fb * (c001 - c000) + fr * (c101 - c001) + fg * (c111 - c101);
        }
    } else if fb > fg {
        let c001 = textureLoad(lut_tex, vec3i(x0, y0, z0 + 1i), 0i).rgb;
        let c011 = textureLoad(lut_tex, vec3i(x0, y0 + 1i, z0 + 1i), 0i).rgb;
        return c000 + fb * (c001 - c000) + fg * (c011 - c001) + fr * (c111 - c011);
    } else if fb > fr {
        let c010 = textureLoad(lut_tex, vec3i(x0, y0 + 1i, z0), 0i).rgb;
        let c011 = textureLoad(lut_tex, vec3i(x0, y0 + 1i, z0 + 1i), 0i).rgb;
        return c000 + fg * (c010 - c000) + fb * (c011 - c010) + fr * (c111 - c011);
    } else {
        let c010 = textureLoad(lut_tex, vec3i(x0, y0 + 1i, z0), 0i).rgb;
        let c110 = textureLoad(lut_tex, vec3i(x0 + 1i, y0 + 1i, z0), 0i).rgb;
        return c000 + fg * (c010 - c000) + fr * (c110 - c010) + fb * (c111 - c110);
    }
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

    if post.lut_inv_span.w > 0.0 && post.lut_min.w > 0.0 {
        let graded = clamp(sample_lut(rgb), vec3f(0.0), vec3f(1.0));
        rgb = mix(rgb, graded, post.lut_min.w);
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
