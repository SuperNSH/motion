import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Camera,
  CameraLayer,
  Composition,
  KenBurns,
  MotionBlurTrail,
  Trail,
  cameraPath,
  interpolate,
  linearTiming,
  shake,
  springTiming,
  transitionSeries,
  transitionSeriesDuration,
  useCurrentFrame,
  useTransitionProgress,
  type TransitionItem,
} from "supermotion";

const FPS = 30;

function Label(props: { title: string; detail: string }) {
  return (
    <View style={{ position: "absolute", left: 120, bottom: 110, gap: 14 }}>
      <Text style={{ color: "#ffffff", fontSize: 128, fontWeight: 700, letterSpacing: -2 }}>{props.title}</Text>
      <Text style={{ color: "#e2e8f0", fontSize: 36, fontWeight: 500 }}>{props.detail}</Text>
    </View>
  );
}

function Scene(props: { title: string; detail: string; from: string; to: string }) {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: props.from, backgroundImage: `linear-gradient(135deg, ${props.from}, ${props.to})` }}>
      <View
        style={{
          position: "absolute",
          left: 1260,
          top: 180,
          width: 420,
          height: 420,
          borderRadius: 210,
          backgroundColor: "#ffffff1f",
          transform: `translateX(${interpolate(frame(), [0, 30], [0, -160], { extrapolateRight: "clamp" })}px)`,
        }}
      />
      <Label title={props.title} detail={props.detail} />
    </AbsoluteFill>
  );
}

function Progress() {
  const progress = useTransitionProgress();
  return (
    <View style={{ position: "absolute", left: 0, bottom: 0, width: 1920, height: 12, backgroundColor: "#00000040" }}>
      <View style={{ width: progress() * 1920, height: 12, backgroundColor: "#fde047" }} />
    </View>
  );
}

function Card(props: { title: string; detail: string; from: string; to: string }) {
  return (
    <AbsoluteFill>
      <Scene title={props.title} detail={props.detail} from={props.from} to={props.to} />
      <Progress />
    </AbsoluteFill>
  );
}

function Dot() {
  const frame = useCurrentFrame();
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: 88,
        height: 88,
        borderRadius: 44,
        backgroundColor: "#f472b6",
        transform: `translate(${200 + frame() * 16}px, 520px)`,
      }}
    />
  );
}

function Bar() {
  const frame = useCurrentFrame();
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: 340,
        height: 36,
        borderRadius: 18,
        backgroundColor: "#a3e635",
        transform: `translate(${200 + frame() * 30}px, 700px)`,
      }}
    />
  );
}

function CameraScene() {
  const frame = useCurrentFrame();
  const path = cameraPath([
    { frame: 0, x: 0, y: 0, zoom: 1, rotation: 0 },
    { frame: 45, x: 240, y: -60, zoom: 1.35, rotation: 4, easing: (p: number) => p * p * (3 - 2 * p) },
  ]);
  const tremble = shake({ seed: 11, amp: 5, freq: 0.4 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      <Camera
        x={() => path(frame()).x + tremble(frame()).x}
        y={() => path(frame()).y + tremble(frame()).y}
        zoom={() => path(frame()).zoom}
        rotation={() => path(frame()).rotation}
      >
        <CameraLayer depth={3}>
          {[0, 1, 2, 3, 4].map((i) => (
            <View key={i} style={{ position: "absolute", left: 300 + i * 260, top: 120 + (i % 2) * 260, width: 150, height: 150, borderRadius: 24, backgroundColor: "#1e293b" }} />
          ))}
        </CameraLayer>
        <CameraLayer depth={1}>
          <View style={{ position: "absolute", left: 560, top: 380, width: 360, height: 220, borderRadius: 28, backgroundColor: "#38bdf8" }} />
        </CameraLayer>
      </Camera>
      <Label title="Camera" detail="cameraPath, parallax depth 3 and 1, shake" />
    </AbsoluteFill>
  );
}

function Effects() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#111827" }}>
      <Trail layers={6} lag={2}>
        {() => <Dot />}
      </Trail>
      <MotionBlurTrail samples={8} shutterAngle={360}>
        {() => <Bar />}
      </MotionBlurTrail>
      <Label title="Trail and motion blur" detail="Trail layers 6, lag 2 · MotionBlurTrail 8 samples" />
    </AbsoluteFill>
  );
}

function Panning() {
  return (
    <KenBurns durationInFrames={FPS * 2} to={{ zoom: 1.18, x: -80, y: -30 }}>
      <AbsoluteFill style={{ backgroundImage: "linear-gradient(160deg, #7c3aed, #db2777 60%, #f97316)" }}>
        {Array.from({ length: 24 }, (_, i) => (
          <View
            key={i}
            style={{
              position: "absolute",
              left: 160 + (i % 6) * 280,
              top: 120 + Math.floor(i / 6) * 220,
              width: 220,
              height: 160,
              borderRadius: 24,
              backgroundColor: i % 3 === 0 ? "#ffffff2e" : "#0000001f",
            }}
          />
        ))}
        <Text style={{ position: "absolute", left: 160, top: 90, color: "#ffffff", fontSize: 64, fontWeight: 700 }}>KenBurns</Text>
      </AbsoluteFill>
    </KenBurns>
  );
}

const LONG = 30;
const SHORT = 12;

const ITEMS: TransitionItem[] = [
  { durationInFrames: 36, component: () => <Card title="Transitions" detail="transitionSeries · camera · 24 types" from="#1e3a8a" to="#0ea5e9" /> },
  { durationInFrames: LONG, transition: { type: "push", durationInFrames: SHORT, direction: "left" }, component: () => <Card title="push" detail="direction left, outgoing dims" from="#7c2d12" to="#f97316" /> },
  { durationInFrames: LONG, transition: { type: "slide-fade", durationInFrames: SHORT, direction: "top-right" }, component: () => <Card title="slide-fade" detail="direction top-right" from="#14532d" to="#65a30d" /> },
  { durationInFrames: LONG, transition: { type: "blur", durationInFrames: SHORT }, component: () => <Card title="blur" detail="blur out, blur in" from="#4c1d95" to="#a855f7" /> },
  { durationInFrames: LONG, transition: { type: "iris", durationInFrames: SHORT }, component: () => <Card title="iris" detail="radial mask from the centre" from="#831843" to="#f472b6" /> },
  { durationInFrames: LONG, transition: { type: "circle-reveal", durationInFrames: SHORT, direction: "bottom-right" }, component: () => <Card title="circle-reveal" detail="feathered circle from bottom-right" from="#0c4a6e" to="#22d3ee" /> },
  { durationInFrames: LONG, transition: { type: "clock-wipe", durationInFrames: SHORT, direction: "top" }, component: () => <Card title="clock-wipe" detail="conic mask, clockwise from top" from="#422006" to="#eab308" /> },
  { durationInFrames: LONG, transition: { type: "blinds", durationInFrames: SHORT, direction: "left" }, component: () => <Card title="blinds" detail="ten slats opening from the left" from="#1c1917" to="#78716c" /> },
  { durationInFrames: LONG, transition: { type: "barn-door", durationInFrames: SHORT, direction: "top" }, component: () => <Card title="barn-door" detail="an opening grows from the centre line" from="#052e16" to="#4ade80" /> },
  { durationInFrames: LONG, transition: { type: "flip", durationInFrames: SHORT, direction: "left" }, component: () => <Card title="flip" detail="perspective rotation about the centre" from="#172554" to="#60a5fa" /> },
  { durationInFrames: LONG, transition: { type: "cube", durationInFrames: SHORT, direction: "right" }, component: () => <Card title="cube" detail="depth-corrected cube faces" from="#3b0764" to="#c084fc" /> },
  { durationInFrames: LONG, transition: { type: "dip-to-color", durationInFrames: SHORT, color: "#f8fafc" }, component: () => <Card title="dip-to-color" detail="through a colour between the scenes" from="#0f172a" to="#334155" /> },
  { durationInFrames: LONG, transition: { type: "glitch", durationInFrames: SHORT, seed: 7 }, component: () => <Card title="glitch" detail="six bands, seeded offsets, wrapped at the edges" from="#1f2937" to="#06b6d4" /> },
  { durationInFrames: LONG, transition: { type: "dissolve", durationInFrames: SHORT }, component: () => <Card title="dissolve" detail="a grain-by-grain mix through a shader" from="#312e81" to="#818cf8" /> },
  { durationInFrames: LONG, transition: { type: "ripple", durationInFrames: SHORT }, component: () => <Card title="ripple" detail="rings travel out and settle" from="#134e4a" to="#2dd4bf" /> },
  { durationInFrames: LONG, transition: { type: "swirl", durationInFrames: SHORT }, component: () => <Card title="swirl" detail="the outgoing scene turns in, the incoming turns out" from="#4a044e" to="#f0abfc" /> },
  { durationInFrames: LONG, transition: { type: "burn", durationInFrames: SHORT }, component: () => <Card title="burn" detail="an ember front burns from the top" from="#431407" to="#fb923c" /> },
  { durationInFrames: LONG, transition: { type: "pixelate", durationInFrames: SHORT }, component: () => <Card title="pixelate" detail="blocks grow, then the new scene resolves" from="#1e1b4b" to="#a5b4fc" /> },
  { durationInFrames: LONG, transition: { type: "diagonal-wipe", durationInFrames: SHORT, direction: "top-left" }, component: () => <Card title="diagonal-wipe" detail="soft edge from the top-left corner" from="#3f1d38" to="#e879f9" /> },
  { durationInFrames: LONG, transition: { type: "slide", timing: springTiming({ config: { stiffness: 400, damping: 40 } }), direction: "bottom-left" }, component: () => <Card title="springTiming" detail="length from the spring's settle time" from="#451a03" to="#fb923c" /> },
  { durationInFrames: LONG, transition: { type: "wipe", timing: linearTiming({ durationInFrames: SHORT, easing: (p: number) => p * p }), direction: "bottom" }, component: () => <Card title="linearTiming" detail="eased with a quadratic" from="#083344" to="#2dd4bf" /> },
  { durationInFrames: 60, transition: { type: "fade", durationInFrames: SHORT }, component: () => <Panning /> },
  { durationInFrames: 45, transition: { type: "zoom", durationInFrames: SHORT }, component: () => <CameraScene /> },
  { durationInFrames: 36, transition: { type: "none", durationInFrames: 1 }, component: () => <Effects /> },
];

const TOTAL = transitionSeriesDuration(ITEMS, FPS);

function Reel() {
  return <AbsoluteFill style={{ backgroundColor: "#000000" }}>{transitionSeries(ITEMS)}</AbsoluteFill>;
}

mount(() => (
  <Composition id="transitions" width={1920} height={1080} fps={FPS} durationInFrames={TOTAL} component={Reel} />
));
