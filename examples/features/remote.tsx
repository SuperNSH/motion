import { mount, Text, View } from "nsh";
import type { JSX } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Sequence,
  interpolate,
  loadFont,
  loadFontFile,
  useCurrentFrame,
  useFont,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 390;

const BACKGROUND = "linear-gradient(135deg, #0b1220 0%, #111827 55%, #05070d 100%)";
const INK = "#f8fafc";
const MUTED = "#94a3b8";
const ACCENT = "#38bdf8";
const PANEL = "rgba(148, 163, 184, 0.10)";
const COMMAND = "#7dd3fc";

function inter(): string {
  return loadFont("Inter", { weights: [400, 600, 700] });
}

function outCubic(progress: number): number {
  return 1 - (1 - progress) ** 3;
}

const fade = { extrapolateLeft: "clamp", extrapolateRight: "clamp" } as const;

function Shot(props: { length: number; children: JSX.Element }) {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ opacity: interpolate(frame(), [props.length - 14, props.length - 2], [1, 0], fade) }}>
      {props.children}
    </AbsoluteFill>
  );
}

function Label(props: { children: string }) {
  const FAMILY = inter();
  return (
    <Text style={{ color: ACCENT, fontFamily: FAMILY, fontSize: 28, fontWeight: 600, letterSpacing: 4 }}>
      {props.children}
    </Text>
  );
}

function Title() {
  const FAMILY = inter();
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 28 }}>
      <View style={{ opacity: interpolate(frame(), [0, 24], [0, 1], fade), translate: [0, interpolate(frame(), [0, 24], [40, 0], { ...fade, easing: outCubic })] }}>
        <Text style={{ color: INK, fontFamily: FAMILY, fontSize: 176, fontWeight: 700, letterSpacing: -4 }}>
          Fonts by name
        </Text>
      </View>
      <View style={{ opacity: interpolate(frame(), [30, 54], [0, 1], fade) }}>
        <Text style={{ color: MUTED, fontFamily: FAMILY, fontSize: 40, fontWeight: 400 }}>
          Registered before the first frame is painted
        </Text>
      </View>
    </AbsoluteFill>
  );
}

function WeightLine(props: { weight: number; delay: number; note: string }) {
  const frame = useCurrentFrame();
  const family = useFont("Inter", { weights: [400, 600, 700] });
  const progress = () => interpolate(frame(), [props.delay, props.delay + 22], [0, 1], { ...fade, easing: outCubic });
  return (
    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", height: 200, opacity: progress() }}>
      <View style={{ width: 560 }}>
        <Text style={{ color: ACCENT, fontFamily: family(), fontSize: 30, fontWeight: 600 }}>{props.note}</Text>
      </View>
      <Text style={{ color: INK, fontFamily: family(), fontSize: 150, fontWeight: props.weight }}>Motion</Text>
    </View>
  );
}

function Weights() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: 1280, gap: 8 }}>
        <Label>LOADFONT · ONE FAMILY, THREE WEIGHTS</Label>
        <WeightLine weight={400} delay={0} note="weight 400 · Inter-Regular.ttf" />
        <WeightLine weight={600} delay={14} note="weight 600 · Inter-SemiBold.ttf" />
        <WeightLine weight={700} delay={28} note="weight 700 · Inter-Bold.ttf" />
      </View>
    </AbsoluteFill>
  );
}

function Card(props: { title: string; detail: string; family: () => string }) {
  return (
    <View style={{ width: 760, height: 430, padding: 56, borderRadius: 28, backgroundColor: PANEL, gap: 22, justifyContent: "center" }}>
      <Text style={{ color: ACCENT, fontFamily: props.family(), fontSize: 28, fontWeight: 600, letterSpacing: 3 }}>{props.title}</Text>
      <Text style={{ color: INK, fontFamily: props.family(), fontSize: 96, fontWeight: 700 }}>Aa Bb 123</Text>
      <Text style={{ color: MUTED, fontFamily: props.family(), fontSize: 30, fontWeight: 400 }}>{props.detail}</Text>
    </View>
  );
}

function Sources() {
  const frame = useCurrentFrame();
  const fromFile = loadFontFile("fonts/Inter-Bold.ttf");
  const byName = useFont("Inter", { weights: [700] });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 48 }}>
      <View style={{ opacity: interpolate(frame(), [0, 20], [0, 1], fade) }}>
        <Label>LOADFONTFILE · USEFONT</Label>
      </View>
      <View style={{ flexDirection: "row", gap: 48, opacity: interpolate(frame(), [8, 32], [0, 1], fade) }}>
        <Card title="loadFontFile(src)" detail="A file in the app's fonts folder" family={fromFile} />
        <Card title="useFont(family)" detail="The same name, read inside JSX" family={byName} />
      </View>
    </AbsoluteFill>
  );
}

function Command(props: { text: string }) {
  const FAMILY = inter();
  return (
    <View style={{ paddingVertical: 18, paddingHorizontal: 34, borderRadius: 999, backgroundColor: PANEL }}>
      <Text style={{ color: INK, fontFamily: FAMILY, fontSize: 30, fontWeight: 600 }}>{props.text}</Text>
    </View>
  );
}

function Network() {
  const FAMILY = inter();
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 40 }}>
      <View style={{ opacity: interpolate(frame(), [0, 16], [0, 1], fade) }}>
        <Label>REMOTE MEDIA · GOOGLE FONTS</Label>
      </View>
      <View style={{ paddingVertical: 36, paddingHorizontal: 64, borderRadius: 999, backgroundColor: PANEL, opacity: interpolate(frame(), [8, 28], [0, 1], fade) }}>
        <Text style={{ color: COMMAND, fontFamily: FAMILY, fontSize: 54, fontWeight: 600 }}>supermotion render remote.tsx --allow-network</Text>
      </View>
      <View style={{ opacity: interpolate(frame(), [22, 44], [0, 1], fade) }}>
        <Text style={{ color: MUTED, fontFamily: FAMILY, fontSize: 36, fontWeight: 400 }}>
          Without the flag, remote sources are refused. With it, each downloads once into .supermotion/cache.
        </Text>
      </View>
      <View style={{ flexDirection: "row", gap: 28, opacity: interpolate(frame(), [40, 60], [0, 1], fade) }}>
        <Command text="supermotion fonts add Poppins --weights 400,700" />
        <Command text="supermotion cache info" />
      </View>
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundImage: BACKGROUND }}>
      <Sequence from={0} durationInFrames={90}>
        <Shot length={90}>
          <Title />
        </Shot>
      </Sequence>
      <Sequence from={90} durationInFrames={120}>
        <Shot length={120}>
          <Weights />
        </Shot>
      </Sequence>
      <Sequence from={210} durationInFrames={90}>
        <Shot length={90}>
          <Sources />
        </Shot>
      </Sequence>
      <Sequence from={300} durationInFrames={90}>
        <Shot length={90}>
          <Network />
        </Shot>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="remote" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Reel} />);
