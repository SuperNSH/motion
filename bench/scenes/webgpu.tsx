import { effect, mount, signal, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  continueRender,
  delayRender,
  interpolateColors,
  spring,
  springPresets,
  stagger,
  useCurrentFrame,
  useVideoConfig,
} from "supermotion";
import { Canvas, useCanvasRef } from "nsh-webgpu";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 150;
const INSTANCES = 4096;
const WORDS = ["WGSL", "INSTANCED", "ZERO-COPY", "DETERMINISTIC"];

const SHADER = `
struct Frame { time: f32, aspect: f32, count: f32, pad: f32 };
@group(0) @binding(0) var<uniform> frame: Frame;

struct Out {
  @builtin(position) position: vec4f,
  @location(0) color: vec3f,
  @location(1) local: vec2f,
};

fn hue(h: f32) -> vec3f {
  let k = vec3f(1.0, 2.0 / 3.0, 1.0 / 3.0);
  return clamp(abs(fract(vec3f(h) + k) * 6.0 - 3.0) - 1.0, vec3f(0.0), vec3f(1.0));
}

@vertex fn vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> Out {
  let quad = array(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
  let t = f32(i) / frame.count;
  let arm = f32(i % 5u) * 1.2566371;
  let radius = 0.08 + t * 0.92;
  let angle = arm + t * 9.0 + frame.time * (0.35 + 0.4 * (1.0 - t));
  let wobble = sin(frame.time * 2.0 + f32(i) * 0.37) * 0.025;
  let center = vec2f(cos(angle), sin(angle)) * (radius + wobble);
  let spin = frame.time * 1.5 + f32(i);
  let corner = quad[v];
  let size = 0.006 + 0.012 * (1.0 - t);
  let rotated = vec2f(corner.x * cos(spin) - corner.y * sin(spin), corner.x * sin(spin) + corner.y * cos(spin)) * size;
  var out: Out;
  out.position = vec4f((center + rotated) * vec2f(1.0 / frame.aspect, 1.0) * 0.95, 0.0, 1.0);
  out.color = hue(fract(t * 1.5 + frame.time * 0.05)) * (0.55 + 0.45 * (1.0 - t));
  out.local = corner;
  return out;
}

@fragment fn fs(input: Out) -> @location(0) vec4f {
  let fade = clamp(1.0 - length(input.local), 0.0, 1.0);
  return vec4f(input.color * fade, fade);
}
`;

type Gpu = { device: GPUDevice; pipeline: GPURenderPipeline; uniforms: GPUBuffer; group: GPUBindGroup };

function Galaxy() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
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
      fragment: {
        module,
        entryPoint: "fs",
        targets: [
          {
            format,
            blend: {
              color: { srcFactor: "one", dstFactor: "one", operation: "add" },
              alpha: { srcFactor: "one", dstFactor: "one-minus-src-alpha", operation: "add" },
            },
          },
        ],
      },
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
    ready.device.queue.writeBuffer(ready.uniforms, 0, new Float32Array([now / fps, WIDTH / HEIGHT, INSTANCES, 0]));
    const encoder = ready.device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: context.getCurrentTexture().createView(),
          clearValue: { r: 0.012, g: 0.016, b: 0.04, a: 1 },
          loadOp: "clear",
          storeOp: "store",
        },
      ],
    });
    pass.setPipeline(ready.pipeline);
    pass.setBindGroup(0, ready.group);
    pass.draw(6, INSTANCES);
    pass.end();
    ready.device.queue.submit([encoder.finish()]);
    context.present();
  });

  return <Canvas ref={canvas} style={{ position: "absolute", left: 0, top: 0, width: WIDTH, height: HEIGHT }} />;
}

function Overlay() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return (
    <View style={{ position: "absolute", left: 96, top: 88, gap: 18 }}>
      <Text style={{ color: "#f8fafc", fontSize: 96, fontWeight: 800, letterSpacing: -3 }}>nsh-webgpu</Text>
      <View style={{ flexDirection: "row", gap: 18 }}>
        {WORDS.map((word, index) => {
          const enter = () => spring({ frame: frame() - stagger(index, 6), fps, config: springPresets.snappy });
          const color = () =>
            interpolateColors((frame() + index * 15) % 90, [0, 45, 90], ["#e2e8f0", "#38bdf8", "#e2e8f0"], {
              space: "oklab",
            });
          return (
            <View
              style={{
                paddingHorizontal: 20,
                paddingVertical: 8,
                borderRadius: 14,
                backgroundColor: "#0f172acc",
                borderWidth: 1,
                borderColor: "#334155",
                opacity: Math.min(1, Math.max(0, enter())),
                transform: `translateY(${(1 - enter()) * 40}px) scale(${0.86 + 0.14 * enter()})`,
              }}
            >
              <Text style={{ color: color(), fontSize: 40, fontWeight: 700 }}>{word}</Text>
            </View>
          );
        })}
      </View>
      <Text style={{ color: "#94a3b8", fontSize: 30, fontWeight: 600 }}>
        {() => `${INSTANCES} instances · frame ${String(frame()).padStart(3, "0")}`}
      </Text>
    </View>
  );
}

function WebGpuScene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#03040a" }}>
      <Galaxy />
      <Overlay />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="webgpu" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={WebGpuScene} />
));
