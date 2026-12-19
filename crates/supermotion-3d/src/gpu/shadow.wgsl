struct Layer {
    view_projection: mat4x4f,
}

struct Draw {
    model: mat4x4f,
    normal: mat4x4f,
    color: vec4f,
    emissive: vec4f,
    surface: vec4f,
    coat: vec4f,
    sheen: vec4f,
    iridescence: vec4f,
    uv_repeat_0: vec4f,
    uv_repeat_1: vec4f,
    uv_xform_albedo: vec4f,
    uv_xform_emissive: vec4f,
    uv_xform_normal: vec4f,
    uv_xform_roughness: vec4f,
    uv_xform_ao: vec4f,
    flags: vec4u,
    clip_plane: vec4f,
    transmission: vec4f,
    attenuation: vec4f,
    aniso: vec4f,
}

struct VertexShadowIn {
    @location(0) position: vec3f,
}

struct VertexShadowClipOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
}

struct InstanceIn {
    @location(5) m0: vec4f,
    @location(6) m1: vec4f,
    @location(7) m2: vec4f,
    @location(8) m3: vec4f,
}

@group(0) @binding(0) var<uniform> layer: Layer;
@group(1) @binding(0) var<uniform> draw: Draw;

@vertex
fn vs_shadow(vertex: VertexShadowIn) -> @builtin(position) vec4f {
    return layer.view_projection * draw.model * vec4f(vertex.position, 1.0);
}

@vertex
fn vs_shadow_instanced(vertex: VertexShadowIn, inst: InstanceIn) -> @builtin(position) vec4f {
    let model = mat4x4f(inst.m0, inst.m1, inst.m2, inst.m3);
    return layer.view_projection * model * vec4f(vertex.position, 1.0);
}

@vertex
fn vs_shadow_clip(vertex: VertexShadowIn) -> VertexShadowClipOut {
    var out: VertexShadowClipOut;
    let world = draw.model * vec4f(vertex.position, 1.0);
    out.clip = layer.view_projection * world;
    out.world = world.xyz;
    return out;
}

@vertex
fn vs_shadow_clip_instanced(vertex: VertexShadowIn, inst: InstanceIn) -> VertexShadowClipOut {
    var out: VertexShadowClipOut;
    let model = mat4x4f(inst.m0, inst.m1, inst.m2, inst.m3);
    let world = model * vec4f(vertex.position, 1.0);
    out.clip = layer.view_projection * world;
    out.world = world.xyz;
    return out;
}

fn clipped_by_plane(world: vec3f) -> bool {
    return (draw.flags.w & 1024u) != 0u && dot(draw.clip_plane.xyz, world) + draw.clip_plane.w < 0.0;
}

@fragment
fn fs_shadow_clip(input: VertexShadowClipOut) {
    if clipped_by_plane(input.world) {
        discard;
    }
}
