import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Aurora,
  AnimatedGradient,
  Bubbles,
  ClipTo,
  Composition,
  Confetti,
  DotGrid,
  Effects,
  Embers,
  Fireworks,
  Fx,
  Glass,
  interpolate,
  LightRays,
  MeshGradient,
  NoiseFill,
  Plasma,
  Rain,
  Reveal,
  Sequence,
  Snow,
  Sparks,
  Starfield,
  useCurrentFrame,
  Voronoi,
  Waves,
} from "supermotion";
import type { RevealKind } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;

const enter = (frame: number, delay: number) =>
  interpolate(frame, [delay, delay + 14], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });

type CellProps = { x: number; y: number; width: number; height: number; delay: number; label: string; children?: unknown };

function Cell(props: CellProps) {
  const frame = useCurrentFrame();
  return (
    <View style={{ position: "absolute", left: props.x, top: props.y, width: props.width, height: props.height, overflow: "hidden", backgroundColor: "#0b1020" }}>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: props.width,
          height: props.height,
          opacity: enter(frame(), props.delay),
          transform: `translateY(${(1 - enter(frame(), props.delay)) * 18}px)`,
        }}
      >
        {props.children}
      </View>
      <View
        style={{
          position: "absolute",
          left: 12,
          top: props.height - 44,
          height: 30,
          paddingLeft: 10,
          paddingRight: 10,
          justifyContent: "center",
          borderRadius: 8,
          backgroundColor: "rgba(8, 12, 24, 0.72)",
        }}
      >
        <Text style={{ color: "#f8fafc", fontSize: 16, fontWeight: 600 }}>{props.label}</Text>
      </View>
    </View>
  );
}

function Pattern(props: { width: number; height: number }) {
  const w = props.width;
  const h = props.height;
  return (
    <>
      <View style={{ position: "absolute", left: 0, top: 0, width: w, height: h, backgroundColor: "#1e293b" }} />
      <View style={{ position: "absolute", left: w * 0.08, top: h * 0.12, width: w * 0.55, height: h * 0.5, backgroundColor: "#f97316", borderRadius: w * 0.05 }} />
      <View style={{ position: "absolute", left: w * 0.5, top: h * 0.3, width: w * 0.42, height: h * 0.44, backgroundColor: "#22d3ee", borderRadius: w * 0.25 }} />
      <View style={{ position: "absolute", left: 0, top: h * 0.8, width: w, height: h * 0.2, backgroundImage: "linear-gradient(90deg, #ef4444, #facc15, #22c55e, #3b82f6, #a855f7)" }} />
    </>
  );
}

const FX_BUILDERS = [
  "Fx.blur(6)", "Fx.brightness(1.4)", "Fx.contrast(1.5)", "Fx.saturate(2)", "Fx.hue(120)", "Fx.grayscale()", "Fx.sepia()",
  "Fx.invert()", "Fx.tint()", "Fx.duotone()", "Fx.temperature(0.6)", "Fx.vignette()", "Fx.chromaKey()", "Fx.wave()",
  "Fx.ripple()", "Fx.swirl()", "Fx.fisheye(0.5)", "Fx.pixelate(18)", "Fx.mirror()", "Fx.kaleidoscope()", "Fx.glitch()",
  "Fx.chromaticAberration(8)", "Fx.grain()", "Fx.halftone()", "Fx.scanlines()", "Fx.crt()", "Fx.vhs()", "Fx.posterize(4)",
  "Fx.edge()", "Fx.emboss()", "Fx.bloom()", "Fx.sharpen(1.5)", "Fx.dither()", "Fx.zoomBlur()", "Fx.lightLeak()",
];

const EFFECT_OF: Record<string, () => ReturnType<typeof Fx.blur>> = {
  "Fx.blur(6)": () => Fx.blur(6),
  "Fx.brightness(1.4)": () => Fx.brightness(1.4),
  "Fx.contrast(1.5)": () => Fx.contrast(1.5),
  "Fx.saturate(2)": () => Fx.saturate(2),
  "Fx.hue(120)": () => Fx.hue(120),
  "Fx.grayscale()": () => Fx.grayscale(),
  "Fx.sepia()": () => Fx.sepia(),
  "Fx.invert()": () => Fx.invert(),
  "Fx.tint()": () => Fx.tint(),
  "Fx.duotone()": () => Fx.duotone(),
  "Fx.temperature(0.6)": () => Fx.temperature(0.6),
  "Fx.vignette()": () => Fx.vignette(),
  "Fx.chromaKey()": () => Fx.chromaKey({ color: "#3b82f6", tolerance: 0.3, softness: 0.2 }),
  "Fx.wave()": () => Fx.wave(),
  "Fx.ripple()": () => Fx.ripple(),
  "Fx.swirl()": () => Fx.swirl({ angle: 120, radius: 200 }),
  "Fx.fisheye(0.5)": () => Fx.fisheye(0.5),
  "Fx.pixelate(18)": () => Fx.pixelate(18),
  "Fx.mirror()": () => Fx.mirror("x"),
  "Fx.kaleidoscope()": () => Fx.kaleidoscope(),
  "Fx.glitch()": () => Fx.glitch({ amount: 0.3 }),
  "Fx.chromaticAberration(8)": () => Fx.chromaticAberration(8),
  "Fx.grain()": () => Fx.grain(),
  "Fx.halftone()": () => Fx.halftone(),
  "Fx.scanlines()": () => Fx.scanlines(),
  "Fx.crt()": () => Fx.crt(),
  "Fx.vhs()": () => Fx.vhs(),
  "Fx.posterize(4)": () => Fx.posterize(4),
  "Fx.edge()": () => Fx.edge(),
  "Fx.emboss()": () => Fx.emboss(),
  "Fx.bloom()": () => Fx.bloom({ threshold: 0.5 }),
  "Fx.sharpen(1.5)": () => Fx.sharpen(1.5),
  "Fx.dither()": () => Fx.dither({ levels: 3 }),
  "Fx.zoomBlur()": () => Fx.zoomBlur({ strength: 0.4 }),
  "Fx.lightLeak()": () => Fx.lightLeak(),
};

function FxScene() {
  const columns = 7;
  const cellWidth = WIDTH / columns;
  const cellHeight = HEIGHT / 5;
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      {FX_BUILDERS.map((name, index) => (
        <Cell key={name} x={(index % columns) * cellWidth} y={Math.floor(index / columns) * cellHeight} width={cellWidth} height={cellHeight} delay={index} label={name}>
          <Effects chain={[EFFECT_OF[name]()]}>
            <Pattern width={cellWidth} height={cellHeight} />
          </Effects>
        </Cell>
      ))}
    </AbsoluteFill>
  );
}

function FillsScene() {
  const fills = [
    { label: "Plasma", node: <Plasma /> },
    { label: "Starfield", node: <Starfield /> },
    { label: "Aurora", node: <Aurora /> },
    { label: "Voronoi", node: <Voronoi /> },
    { label: "LightRays", node: <LightRays /> },
    { label: "DotGrid", node: <DotGrid /> },
    { label: "MeshGradient", node: <MeshGradient /> },
    { label: "AnimatedGradient", node: <AnimatedGradient /> },
    { label: "Waves", node: <Waves /> },
    { label: "NoiseFill", node: <NoiseFill /> },
  ];
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      {fills.map((fill, index) => (
        <Cell key={fill.label} x={(index % 5) * 384} y={Math.floor(index / 5) * 540} width={384} height={540} delay={index * 2} label={fill.label}>
          {fill.node}
        </Cell>
      ))}
    </AbsoluteFill>
  );
}

function ParticlesScene() {
  const cells = [
    { label: "Confetti", node: <Confetti /> },
    { label: "Snow", node: <Snow /> },
    { label: "Rain", node: <Rain /> },
    { label: "Sparks", node: <Sparks /> },
    { label: "Bubbles", node: <Bubbles /> },
    { label: "Fireworks", node: <Fireworks /> },
    { label: "Embers", node: <Embers /> },
    {
      label: "Glass",
      node: (
        <>
          <View style={{ position: "absolute", left: 0, top: 0, width: 480, height: 540, backgroundImage: "linear-gradient(135deg, #f97316, #7c3aed, #0ea5e9)" }} />
          <Glass style={{ position: "absolute", left: 80, top: 150, width: 320, height: 240 }} />
        </>
      ),
    },
  ];
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      {cells.map((cell, index) => (
        <Cell key={cell.label} x={(index % 4) * 480} y={Math.floor(index / 4) * 540} width={480} height={540} delay={index * 3} label={cell.label}>
          {cell.node}
        </Cell>
      ))}
    </AbsoluteFill>
  );
}

const REVEALS: RevealKind[] = ["left", "right", "top", "bottom", "top-left", "top-right", "bottom-left", "bottom-right", "circle", "ellipse", "clock", "split"];

function RevealsScene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      {REVEALS.map((kind, index) => (
        <Cell key={kind} x={(index % 4) * 480} y={Math.floor(index / 4) * 360} width={480} height={360} delay={index * 2} label={`Reveal "${kind}"`}>
          <Reveal kind={kind} start={index * 2} durationInFrames={30} style={{ position: "absolute", left: 0, top: 0, width: 480, height: 360 }}>
            <View style={{ position: "absolute", left: 0, top: 0, width: 480, height: 360, backgroundImage: "linear-gradient(90deg, #22d3ee, #a855f7)" }} />
          </Reveal>
        </Cell>
      ))}
    </AbsoluteFill>
  );
}

function ClipsScene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <Cell x={0} y={0} width={960} height={540} delay={0} label='ClipTo circle={0.9}'>
        <ClipTo circle={0.9} style={{ position: "absolute", left: 0, top: 0, width: 960, height: 540 }}>
          <View style={{ position: "absolute", left: 0, top: 0, width: 960, height: 540, backgroundImage: "linear-gradient(135deg, #f97316, #ec4899)" }} />
        </ClipTo>
      </Cell>
      <Cell x={960} y={0} width={960} height={540} delay={4} label="ClipTo rounded={80}">
        <ClipTo rounded={80} style={{ position: "absolute", left: 120, top: 80, width: 720, height: 380 }}>
          <View style={{ position: "absolute", left: 0, top: 0, width: 720, height: 380, backgroundImage: "linear-gradient(90deg, #22d3ee, #6366f1)" }} />
        </ClipTo>
      </Cell>
      <Cell x={0} y={540} width={960} height={540} delay={8} label="ClipTo path (a star outline)">
        <ClipTo path="M 50 0 L 61 35 L 98 35 L 68 57 L 79 91 L 50 70 L 21 91 L 32 57 L 2 35 L 39 35 Z" box={[100, 100]} style={{ position: "absolute", left: 270, top: 30, width: 420, height: 420 }}>
          <View style={{ position: "absolute", left: 0, top: 0, width: 420, height: 420, backgroundImage: "linear-gradient(180deg, #fde68a, #f59e0b)" }} />
        </ClipTo>
      </Cell>
      <Cell x={960} y={540} width={960} height={540} delay={12} label="Effects: saturate, lightLeak, grain over Aurora">
        <Effects chain={[Fx.saturate(1.5), Fx.lightLeak({ color: "#fb923c", intensity: 0.8 }), Fx.grain({ amount: 0.07 })]}>
          <Aurora />
        </Effects>
      </Cell>
    </AbsoluteFill>
  );
}

function Title() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Effects chain={[Fx.bloom({ threshold: 0.7, intensity: 0.5 }), Fx.vignette({ strength: 0.5 }), Fx.grain({ amount: 0.05 })]}>
        <Plasma />
      </Effects>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: WIDTH,
          height: HEIGHT,
          justifyContent: "center",
          alignItems: "center",
        }}
      >
        <Glass style={{ width: 1100, height: 430, opacity: enter(frame(), 0), transform: `translateY(${(1 - enter(frame(), 0)) * 40}px)` }}>
          <View style={{ flexGrow: 1, justifyContent: "center", alignItems: "center", gap: 18 }}>
            <Text style={{ color: "#f8fafc", fontSize: 128, fontWeight: 700, letterSpacing: -3 }}>Effects</Text>
            <Text style={{ color: "#e2e8f0", fontSize: 30, fontWeight: 500 }}>35 Fx builders · 10 fills · 7 particle layers · 12 reveals · clips</Text>
          </View>
        </Glass>
      </View>
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <Sequence from={0} durationInFrames={60}>
        <Title />
      </Sequence>
      <Sequence from={60} durationInFrames={60}>
        <FxScene />
      </Sequence>
      <Sequence from={120} durationInFrames={60}>
        <FillsScene />
      </Sequence>
      <Sequence from={180} durationInFrames={60}>
        <ParticlesScene />
      </Sequence>
      <Sequence from={240} durationInFrames={60}>
        <RevealsScene />
      </Sequence>
      <Sequence from={300} durationInFrames={60}>
        <ClipsScene />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="effects" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={360} component={Reel} />);
