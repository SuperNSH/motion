// A supermotion composition: a title, six cards, a progress bar and an
// overlay scene, all a pure function of the frame. Render it with:
//
//   supermotion render video.tsx -o out.mp4
//
// Read the frame only inside JSX expressions: NSH calls components untracked,
// so a value read once at the top of a component never updates.
import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Easing,
  Sequence,
  interpolate,
  spring,
  stagger,
  useCurrentFrame,
  useVideoConfig,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 150;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

const ACCENTS = ["#38bdf8", "#a78bfa", "#f472b6", "#34d399", "#fbbf24", "#fb7185"];
const TITLES = ["Frame-pure", "Native engine", "Skia paint", "ffmpeg encode", "Deterministic", "TSX only"];

function Card(props: { index: number; color: string; title: string }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () =>
    spring({
      frame: frame() - stagger(props.index, 5),
      fps,
      durationInFrames: 26,
      config: { stiffness: 120, damping: 13 },
    });
  return (
    <View
      style={{
        width: 270,
        height: 300,
        borderRadius: 28,
        padding: 28,
        justifyContent: "space-between",
        backgroundColor: "#0f172a",
        backgroundImage: `linear-gradient(160deg, ${props.color}30 0%, #ffffff08 100%)`,
        borderWidth: 1.5,
        borderColor: "#ffffff1f",
        boxShadow: "0 28px 56px #00000066",
        opacity: clamp01(enter()),
        transform: `translateY(${interpolate(enter(), [0, 1], [64, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <View style={{ width: 48, height: 48, borderRadius: 16, backgroundColor: props.color }} />
      <View style={{ gap: 10 }}>
        <Text style={{ color: "#f8fafc", fontSize: 26, fontWeight: 700, lineHeight: 34 }}>{props.title}</Text>
        <Text style={{ color: "#94a3b8", fontSize: 21, lineHeight: 30 }}>{`card ${props.index + 1} of 6`}</Text>
      </View>
    </View>
  );
}

function Header() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 34, config: { stiffness: 90, damping: 14 } });
  return (
    <View style={{ flexDirection: "row", alignItems: "flex-end", justifyContent: "space-between" }}>
      <View style={{ gap: 14 }}>
        <Text style={{ color: "#38bdf8", fontSize: 20, fontWeight: 600, letterSpacing: 6 }}>NATIVE SHELL · MOTION</Text>
        <Text
          style={{
            color: "#f8fafc",
            fontSize: 108,
            fontWeight: 700,
            letterSpacing: -2,
            opacity: clamp01(enter()),
            transform: `translateY(${interpolate(enter(), [0, 1], [36, 0], { extrapolateRight: "clamp" })}px)`,
          }}
        >
          Headless video.
        </Text>
        <Text style={{ color: "#94a3b8", fontSize: 28 }}>One TSX file. One engine. Deterministic pixels.</Text>
      </View>
      <FrameCounter />
    </View>
  );
}

function FrameCounter() {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  return (
    <View style={{ alignItems: "flex-end", gap: 8 }}>
      <Text style={{ color: "#64748b", fontSize: 16, letterSpacing: 3 }}>FRAME</Text>
      <Text style={{ color: "#e2e8f0", fontSize: 34, fontWeight: 600 }}>
        {`${String(frame()).padStart(3, "0")} / ${durationInFrames}`}
      </Text>
    </View>
  );
}

function Progress() {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  const progress = () =>
    interpolate(frame(), [0, durationInFrames - 1], [0, 100], {
      easing: Easing.inOut(Easing.cubic),
      extrapolateRight: "clamp",
    });
  return (
    <View style={{ gap: 16 }}>
      <View style={{ height: 6, borderRadius: 3, backgroundColor: "#1e293b", overflow: "hidden" }}>
        <View style={{ width: `${progress()}%`, height: 6, borderRadius: 3, backgroundColor: "#38bdf8" }} />
      </View>
      <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
        <Text style={{ color: "#64748b", fontSize: 18 }}>supermotion render</Text>
        <Text style={{ color: "#64748b", fontSize: 18 }}>{`${Math.round(progress())}%`}</Text>
      </View>
    </View>
  );
}

function SecondScene() {
  const frame = useCurrentFrame();
  const fade = () => interpolate(frame(), [0, 12], [0, 1], { extrapolateRight: "clamp" });
  const slide = () =>
    interpolate(frame(), [0, 14], [40, 0], { easing: Easing.out(Easing.cubic), extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: "#020617cc", alignItems: "center", justifyContent: "center", opacity: fade() }}>
      <View
        style={{
          padding: 64,
          borderRadius: 36,
          backgroundColor: "#0b1220",
          backgroundImage: "linear-gradient(120deg, #38bdf822 0%, #a78bfa22 100%)",
          borderWidth: 1,
          borderColor: "#ffffff1f",
          alignItems: "center",
          gap: 20,
          transform: `translateY(${slide()}px)`,
        }}
      >
        <Text style={{ color: "#f8fafc", fontSize: 64, fontWeight: 700 }}>A Sequence swaps scenes.</Text>
        <Text style={{ color: "#94a3b8", fontSize: 28 }}>{`local frame ${frame()}`}</Text>
      </View>
    </AbsoluteFill>
  );
}

function Video() {
  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#05070d",
        backgroundImage: "linear-gradient(135deg, #0b1220 0%, #111827 55%, #05070d 100%)",
        padding: 96,
        justifyContent: "space-between",
      }}
    >
      <Header />
      <View style={{ flexDirection: "row", gap: 16, justifyContent: "center" }}>
        <Card index={0} color={ACCENTS[0]} title={TITLES[0]} />
        <Card index={1} color={ACCENTS[1]} title={TITLES[1]} />
        <Card index={2} color={ACCENTS[2]} title={TITLES[2]} />
        <Card index={3} color={ACCENTS[3]} title={TITLES[3]} />
        <Card index={4} color={ACCENTS[4]} title={TITLES[4]} />
        <Card index={5} color={ACCENTS[5]} title={TITLES[5]} />
      </View>
      <Progress />
      <Sequence from={90} durationInFrames={50} name="scene-two">
        <SecondScene />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Video} />
));
