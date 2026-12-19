import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  AnimatedText,
  Composition,
  Counter,
  FitText,
  GradientText,
  HighlightText,
  NumberWheel,
  OutlineText,
  RollingText,
  Scramble,
  Sequence,
  TextPath,
  Typewriter,
  UnderlineText,
  interpolate,
  textPresets,
  useCurrentFrame,
  useMeasureText,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 450;

const BACKGROUND = "linear-gradient(135deg, #0b1220 0%, #111827 55%, #05070d 100%)";
const INK = "#f8fafc";
const MUTED = "#94a3b8";
const ACCENT = "#38bdf8";

function Label(props: { children: string }) {
  return <Text style={{ color: MUTED, fontSize: 26, fontWeight: 600, letterSpacing: 2 }}>{props.children}</Text>;
}

function Title() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 36, padding: 96 }}>
      <Label>SUPER MOTION · TEXT</Label>
      <AnimatedText by="char" preset="rise" stagger={2} fontSize={150} fontWeight={800} color={INK}>
        Text, measured
      </AnimatedText>
      <View style={{ opacity: interpolate(frame(), [40, 60], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }) }}>
        <Typewriter speed={18} fontSize={48} color={MUTED} cursor="|">
          Shaped by the renderer, the same glyphs that paint the frame
        </Typewriter>
      </View>
    </AbsoluteFill>
  );
}

function Presets() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: 1280, gap: 8 }}>
        <Label>ANIMATED TEXT · PRESETS</Label>
        {textPresets.map((preset, index) => (
          <View key={preset} style={{ flexDirection: "row", alignItems: "center", height: 70 }}>
            <View style={{ width: 340 }}>
              <Text style={{ color: MUTED, fontSize: 30, fontWeight: 500 }}>{preset}</Text>
            </View>
            <AnimatedText preset={preset} by="word" stagger={4} delay={index * 6} fontSize={56} fontWeight={700} color={INK}>
              Words arrive together
            </AnimatedText>
          </View>
        ))}
      </View>
    </AbsoluteFill>
  );
}

function MeasuredPill() {
  const measured = useMeasureText({ text: "Measured by the renderer", fontSize: 40, fontWeight: 600 });
  return (
    <View
      style={{
        width: measured().width + 64,
        height: measured().height + 24,
        borderRadius: 999,
        backgroundColor: "#1e293b",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <Text style={{ color: INK, fontSize: 40, fontWeight: 600 }}>Measured by the renderer</Text>
    </View>
  );
}

function Numbers() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: 96, gap: 44 }}>
      <Label>FIT TEXT · MEASURED WIDTH · COUNTER · NUMBER WHEEL · SCRAMBLE</Label>
      <FitText within={1500} max={260} min={40} color={INK} fontWeight={800}>
        Fits its width
      </FitText>
      <MeasuredPill />
      <View style={{ flexDirection: "row", alignItems: "center", gap: 80 }}>
        <Counter to={1284390} durationInFrames={60} fontSize={120} fontWeight={800} color={ACCENT} separators="," />
        <View style={{ flexDirection: "row", alignItems: "center" }}>
          <Text style={{ color: MUTED, fontSize: 120, fontWeight: 800 }}>{"\u2192 "}</Text>
          <NumberWheel to={2026} durationInFrames={45} fontSize={120} fontWeight={800} color={INK} separators="" />
        </View>
      </View>
      <Scramble durationInFrames={40} fontSize={96} fontWeight={700} color="#f472b6">
        SUPER MOTION
      </Scramble>
    </AbsoluteFill>
  );
}

function Cell(props: { label: string; children: unknown }) {
  return (
    <View style={{ width: 560, height: 400, alignItems: "center", gap: 28 }}>
      <Label>{props.label}</Label>
      <View style={{ flexGrow: 1, alignItems: "center", justifyContent: "center" }}>{props.children}</View>
    </View>
  );
}

function Effects() {
  const frame = useCurrentFrame();
  const progress = () => interpolate(frame(), [0, 60], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: 60 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", width: 1800, justifyContent: "center" }}>
        <Cell label="OUTLINE">
          <OutlineText fontSize={110} fontWeight={800} color={INK} strokeColor="#f472b6" strokeWidth={6}>
            Outline
          </OutlineText>
        </Cell>
        <Cell label="GRADIENT">
          <GradientText fontSize={110} fontWeight={800} colors={["#38bdf8", "#a78bfa", "#f472b6"]} shift={3}>
            Gradient
          </GradientText>
        </Cell>
        <Cell label="HIGHLIGHT">
          <HighlightText fontSize={96} fontWeight={800} color={INK} highlight="#2563eb">
            Highlight
          </HighlightText>
        </Cell>
        <Cell label="UNDERLINE">
          <UnderlineText fontSize={96} fontWeight={800} color={INK} lineColor={ACCENT}>
            Underline
          </UnderlineText>
        </Cell>
        <Cell label="ROLLING">
          <RollingText from="SALES" to="SHIPS" fontSize={110} fontWeight={800} color={INK} />
        </Cell>
        <Cell label="TEXT PATH">
          <TextPath
            width={520}
            height={260}
            points={[[0, 230], [260, 20], [520, 230]]}
            fontSize={44}
            fontWeight={700}
            color={INK}
            progress={progress}
          >
            Text on a path
          </TextPath>
        </Cell>
      </View>
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundImage: BACKGROUND }}>
      <Sequence from={0} durationInFrames={90} name="title">
        <Title />
      </Sequence>
      <Sequence from={90} durationInFrames={120} name="presets">
        <Presets />
      </Sequence>
      <Sequence from={210} durationInFrames={90} name="numbers">
        <Numbers />
      </Sequence>
      <Sequence from={300} durationInFrames={150} name="effects">
        <Effects />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="text" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Reel} />
));
