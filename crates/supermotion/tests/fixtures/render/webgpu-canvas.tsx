import { effect, mount, signal, Text, View } from "nsh";
import { Composition, continueRender, delayRender, useCurrentFrame } from "supermotion";
import { Canvas, useCanvasRef } from "nsh-webgpu";

const SHADER = `
struct Frame { angle: f32, spread: f32, pad0: f32, pad1: f32 };
@group(0) @binding(0) var<uniform> frame: Frame;
struct Out { @builtin(position) position: vec4f, @location(0) color: vec3f };

@vertex fn vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> Out {
  let corners = array(vec2f(0.0, 0.5), vec2f(-0.5, -0.4), vec2f(0.5, -0.4));
  let colors = array(vec3f(1.0, 0.25, 0.3), vec3f(0.2, 0.9, 0.45), vec3f(0.25, 0.45, 1.0));
  let turn = f32(i) * 2.0943951;
  let a = frame.angle + turn;
  let p = corners[v] * 0.55;
  let r = vec2f(p.x * cos(a) - p.y * sin(a), p.x * sin(a) + p.y * cos(a));
  let offset = vec2f(cos(turn + frame.angle * 0.5), sin(turn + frame.angle * 0.5)) * frame.spread;
  var out: Out;
  out.position = vec4f(r * vec2f(0.5625, 1.0) + offset, 0.0, 1.0);
  out.color = colors[(v + i) % 3u];
  return out;
}

@fragment fn fs(input: Out) -> @location(0) vec4f {
  return vec4f(input.color, 1.0);
}
`;

type Gpu = { device: GPUDevice; pipeline: GPURenderPipeline; uniforms: GPUBuffer; group: GPUBindGroup };

function Stage() {
  const frame = useCurrentFrame();
  const canvas = useCanvasRef();
  const gpu = signal<Gpu | null>(null);
  const format = navigator.gpu.getPreferredCanvasFormat();
  const handle = delayRender("webgpu device");
  void (async () => {
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) throw new Error("no GPU adapter");
    const device = await adapter.requestDevice();
    const module = device.createShaderModule({ code: SHADER });
    const pipeline = device.createRenderPipeline({
      layout: "auto",
      vertex: { module, entryPoint: "vs" },
      fragment: { module, entryPoint: "fs", targets: [{ format }] },
      primitive: { topology: "triangle-list" },
    });
    const uniforms = device.createBuffer({ size: 16, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    const group = device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0),
      entries: [{ binding: 0, resource: { buffer: uniforms } }],
    });
    gpu.set({ device, pipeline, uniforms, group });
    continueRender(handle);
  })();

  let context: GPUCanvasContext | null = null;
  effect(() => {
    const ready = gpu();
    const target = canvas.current;
    const now = frame();
    if (!ready || !target) return;
    if (!context) {
      context = target.getContext("webgpu");
      context?.configure({ device: ready.device, format, alphaMode: "premultiplied" });
    }
    if (!context) return;
    ready.device.queue.writeBuffer(ready.uniforms, 0, new Float32Array([now * 0.2, 0.3 + now * 0.02, 0, 0]));
    const encoder = ready.device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: context.getCurrentTexture().createView(),
          clearValue: { r: 0.05, g: 0.06, b: 0.12, a: 1 },
          loadOp: "clear",
          storeOp: "store",
        },
      ],
    });
    pass.setPipeline(ready.pipeline);
    pass.setBindGroup(0, ready.group);
    pass.draw(3, 3);
    pass.end();
    ready.device.queue.submit([encoder.finish()]);
    context.present();
  });

  return (
    <View style={{ width: 320, height: 180, backgroundColor: "#000000" }}>
      <Canvas ref={canvas} style={{ position: "absolute", left: 0, top: 0, width: 320, height: 180 }} />
      <Text style={{ position: "absolute", left: 16, top: 12, color: "#ffffff", fontSize: 28, fontWeight: "700" }}>
        WebGPU
      </Text>
    </View>
  );
}

mount(() => <Composition id="webgpu" width={320} height={180} fps={30} durationInFrames={8} component={Stage} />);
