struct Layer {
    view_projection: mat4x4f,
}

struct Draw {
    model: mat4x4f,
}

struct VertexShadowIn {
    @location(0) position: vec3f,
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
