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
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 150;

const STYLE: StyleId = "swiss-precision";
const S = stylePresets[STYLE];

const PAD = 96;
const GAP = 16;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

const ACCENTS = S.palette.series.slice(0, 6);
const TITLES = ["Frame-pure", "Native engine", "Skia paint", "ffmpeg encode", "Deterministic", "TSX only"];

function Card(props: { index: number; color: string; title: string; width: number }) {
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
        width: props.width,
        height: Math.round(props.width * 0.8),
        borderRadius: 28,
        padding: 28,
        justifyContent: "space-between",
        backgroundColor: S.palette.surface,
        backgroundImage: `linear-gradient(160deg, ${props.color}30 0%, #ffffff08 100%)`,
        borderWidth: 1.5,
        borderColor: S.palette.border,
        boxShadow: "0 28px 56px #00000066",
        opacity: clamp01(enter()),
        transform: `translateY(${interpolate(enter(), [0, 1], [64, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <View style={{ width: 48, height: 48, borderRadius: 16, backgroundColor: props.color }} />
      <View style={{ gap: 10 }}>
        <Text style={{ color: S.palette.ink, fontSize: 26, fontWeight: 700, lineHeight: 34 }}>{props.title}</Text>
        <Text style={{ color: S.palette.inkMuted, fontSize: 21, lineHeight: 30 }}>{`card ${props.index + 1} of 6`}</Text>
      </View>
    </View>
  );
}

function Header() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 34, config: { stiffness: 90, damping: 14 } });
  return (
    <View style={{ gap: 14 }}>
      <Text style={{ color: S.palette.accent, fontSize: 20, fontWeight: 600, letterSpacing: 6 }}>NATIVE SHELL · MOTION</Text>
      <Text
        style={{
          color: S.palette.ink,
          fontSize: 96,
          fontFamily: S.typography.displayFamily,
          fontWeight: S.typography.displayWeight,
          letterSpacing: -2,
          opacity: clamp01(enter()),
          transform: `translateY(${interpolate(enter(), [0, 1], [36, 0], { extrapolateRight: "clamp" })}px)`,
        }}
      >
        Headless video.
      </Text>
      <Text style={{ color: S.palette.inkMuted, fontSize: 28 }}>One TSX file. One engine. Deterministic pixels.</Text>
      <FrameCounter />
    </View>
  );
}

function FrameCounter() {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();
  return (
    <View style={{ gap: 8 }}>
      <Text style={{ color: S.palette.inkMuted, fontSize: 16, letterSpacing: 3 }}>FRAME</Text>
      <Text style={{ color: S.palette.ink, fontSize: 34, fontWeight: 600 }}>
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
      <View style={{ height: 6, borderRadius: 3, backgroundColor: S.palette.surfaceAlt, overflow: "hidden" }}>
        <View style={{ width: `${progress()}%`, height: 6, borderRadius: 3, backgroundColor: S.palette.accent }} />
      </View>
      <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
        <Text style={{ color: S.palette.inkMuted, fontSize: 18 }}>supermotion render</Text>
        <Text style={{ color: S.palette.inkMuted, fontSize: 18 }}>{`${Math.round(progress())}%`}</Text>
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
    <AbsoluteFill style={{ backgroundColor: `${S.palette.ground}cc`, alignItems: "center", justifyContent: "center", opacity: fade() }}>
      <View
        style={{
          maxWidth: "92%",
          padding: 64,
          borderRadius: 36,
          backgroundColor: S.palette.surface,
          backgroundImage: `linear-gradient(120deg, ${S.palette.accent}22 0%, ${S.palette.series[1]}22 100%)`,
          borderWidth: 1,
          borderColor: S.palette.border,
          alignItems: "center",
          gap: 20,
          transform: `translateY(${slide()}px)`,
        }}
      >
        <Text style={{ color: S.palette.ink, fontSize: 52, fontWeight: 700, textAlign: "center" }}>A Sequence swaps scenes.</Text>
        <Text style={{ color: S.palette.inkMuted, fontSize: 28 }}>{`local frame ${frame()}`}</Text>
      </View>
    </AbsoluteFill>
  );
}

function Video() {
  const { width } = useVideoConfig();
  const cardWidth = Math.floor((width - 2 * PAD - 2 * GAP) / 3);
  return (
    <AbsoluteFill
      style={{
        backgroundColor: S.palette.ground,
        backgroundImage: `linear-gradient(135deg, ${S.palette.groundAlt} 0%, ${S.palette.ground} 100%)`,
        padding: PAD,
        justifyContent: "space-between",
      }}
    >
      <Header />
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: GAP, justifyContent: "center" }}>
        {ACCENTS.map((color, index) => (
          <Card index={index} color={color} title={TITLES[index]} width={cardWidth} />
        ))}
      </View>
      <Progress />
      <Sequence from={90} durationInFrames={50} name="scene-two">
        <SecondScene />
      </Sequence>
    </AbsoluteFill>
  );
}

function Styled() {
  return (
    <ThemeProvider theme={STYLE}>
      <Video />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Styled} />
));
