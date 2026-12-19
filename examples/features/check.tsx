import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, interpolate, spring, useCurrentFrame, useVideoConfig } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const SCENE = 90;
const DURATION = 360;

const SKY = "#38bdf8";
const ROSE = "#fb7185";
const AMBER = "#fbbf24";
const INK = "#f8fafc";
const MUTED = "#94a3b8";
const FAINT = "#475569";

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));
const rise = (progress: number, distance: number) =>
  `translateY(${interpolate(progress, [0, 1], [distance, 0], { extrapolateRight: "clamp" })}px)`;

function Stage(props: { label: string; children?: unknown }) {
  const frame = useCurrentFrame();
  const fade = () => clamp01(interpolate(frame(), [SCENE - 10, SCENE - 1], [1, 0]));
  return (
    <AbsoluteFill
      style={{
        opacity: fade(),
        backgroundColor: "#05070d",
        backgroundImage: "linear-gradient(135deg, #0b1220 0%, #111827 55%, #05070d 100%)",
        padding: 96,
        justifyContent: "space-between",
      }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: FAINT, fontSize: 20, letterSpacing: 5 }}>SUPERMOTION · REVIEW</Text>
        <Text style={{ color: SKY, fontSize: 20, fontWeight: 600, letterSpacing: 2 }}>{props.label}</Text>
      </View>
      {props.children}
    </AbsoluteFill>
  );
}

function Headline(props: { kicker: string; title: string; caption: string }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() + 12, fps, durationInFrames: 30, config: { stiffness: 110, damping: 16 } });
  return (
    <View style={{ gap: 18 }}>
      <Text style={{ color: SKY, fontSize: 22, fontWeight: 600, letterSpacing: 6, opacity: clamp01(enter() * 2) }}>
        {props.kicker}
      </Text>
      <Text
        style={{
          color: INK,
          fontSize: 96,
          fontWeight: 700,
          letterSpacing: -2,
          opacity: clamp01(enter()),
          transform: rise(enter(), 40),
        }}
      >
        {props.title}
      </Text>
      <Text style={{ color: MUTED, fontSize: 30, lineHeight: 42, opacity: clamp01(enter() * 1.5 - 0.3) }}>
        {props.caption}
      </Text>
    </View>
  );
}

const STRIP_FRAMES = [0, 45, 90, 135, 180, 225, 270, 315];
const TONES = [
  ["#0ea5e9", "#1e1b4b"],
  ["#8b5cf6", "#0f172a"],
  ["#f472b6", "#172554"],
  ["#34d399", "#0c4a6e"],
  ["#fbbf24", "#1e293b"],
  ["#fb7185", "#0f172a"],
  ["#38bdf8", "#312e81"],
  ["#a3e635", "#082f49"],
];

function Thumb(props: { index: number; frame: number }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () =>
    spring({ frame: frame() - 2 - props.index * 4, fps, durationInFrames: 26, config: { stiffness: 120, damping: 16 } });
  const [from, to] = TONES[props.index];
  const seconds = (props.frame / FPS).toFixed(2);
  const progress = props.frame / 315;
  return (
    <View style={{ width: 372, gap: 14, opacity: clamp01(enter()), transform: rise(enter(), 36) }}>
      <View
        style={{
          width: 372,
          height: 210,
          borderRadius: 18,
          overflow: "hidden",
          borderWidth: 1,
          borderColor: "#ffffff1f",
          backgroundImage: `linear-gradient(135deg, ${from} 0%, ${to} 100%)`,
        }}
      >
        <View
          style={{
            position: "absolute",
            left: 40 + progress * 220,
            top: 62,
            width: 88,
            height: 88,
            borderRadius: 44,
            backgroundColor: "#f8fafcd9",
          }}
        />
        <View style={{ position: "absolute", left: 0, bottom: 0, width: 372, height: 6, backgroundColor: "#ffffff26" }}>
          <View style={{ width: `${progress * 100}%`, height: 6, backgroundColor: SKY }} />
        </View>
      </View>
      <Text style={{ color: MUTED, fontSize: 22 }}>{`f${props.frame}  ${seconds}s`}</Text>
    </View>
  );
}

function StripScene() {
  return (
    <Stage label="strip ENTRY -o sheet.png --every 1.5s">
      <Headline
        kicker="STRIP"
        title="A contact sheet of frames"
        caption="Frames are sampled by count or by time, rendered at reduced scale, and labelled with the frame number and its time."
      />
      <View style={{ gap: 28, alignItems: "center" }}>
        <View style={{ flexDirection: "row", gap: 24 }}>
          {STRIP_FRAMES.slice(0, 4).map((frame, index) => (
            <Thumb index={index} frame={frame} />
          ))}
        </View>
        <View style={{ flexDirection: "row", gap: 24 }}>
          {STRIP_FRAMES.slice(4).map((frame, index) => (
            <Thumb index={index + 4} frame={frame} />
          ))}
        </View>
      </View>
    </Stage>
  );
}

const FINDINGS = [
  { severity: "error", code: "MOTION_E001", frames: "frames 0-89", node: '"Launch in 3 days"', message: "text is clipped by the frame edge (left by 40px)" },
  { severity: "warning", code: "MOTION_W001", frames: "frames 0-41", node: "", message: "nothing is drawn but the background for 1.4s" },
  { severity: "warning", code: "MOTION_W005", frames: "frame 0", node: '"legal line"', message: "text is 3.0px, under 2% of the 1080px frame height" },
  { severity: "warning", code: "MOTION_W006", frames: "frames 30-89", node: '"Subtle subtitle"', message: "text contrast is 1.3:1 against its background #f8fafc, under 3:1; #6b7280 passes" },
  { severity: "warning", code: "MOTION_W002", frames: "frames 60-209", node: "", message: "the picture does not change for 5.0s" },
  { severity: "warning", code: "MOTION_W007", frames: "frames 90-119", node: '"Summary"', message: "no registered or bundled font draws U+4E2D (中)" },
  { severity: "warning", code: "MOTION_W003", frames: "frame 180", node: "", message: "a 240x135 area changes 41% in one frame while the rest of the picture holds: a pop (look with --crop 960,540,240,135)" },
];

function FindingRow(props: { index: number; severity: string; code: string; frames: string; node: string; message: string }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () =>
    spring({ frame: frame() - 10 - props.index * 5, fps, durationInFrames: 22, config: { stiffness: 130, damping: 18 } });
  const tone = props.severity === "error" ? ROSE : AMBER;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 28,
        height: 58,
        paddingLeft: 28,
        paddingRight: 28,
        borderRadius: 16,
        backgroundColor: "#0f172a",
        borderWidth: 1,
        borderColor: "#ffffff14",
        opacity: clamp01(enter()),
        transform: `translateX(${interpolate(enter(), [0, 1], [60, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <View style={{ width: 8, height: 36, borderRadius: 4, backgroundColor: tone }} />
      <Text style={{ width: 124, color: tone, fontSize: 20, fontWeight: 700, letterSpacing: 2 }}>
        {props.severity.toUpperCase()}
      </Text>
      <Text style={{ width: 180, color: INK, fontSize: 22, fontWeight: 600 }}>{props.code}</Text>
      <Text style={{ width: 160, color: MUTED, fontSize: 22 }}>{props.frames}</Text>
      <Text style={{ width: 230, color: SKY, fontSize: 22 }}>{props.node}</Text>
      <Text style={{ flex: 1, color: MUTED, fontSize: 20 }}>{props.message}</Text>
    </View>
  );
}

function CheckScene() {
  return (
    <Stage label="check ENTRY --json · exit 1 on an error">
      <View style={{ gap: 44 }}>
        <Headline
          kicker="CHECK"
          title="Problems, by frame and node"
          caption="Each finding has a code, the frames it covers and the text it names. Warnings do not fail the check."
        />
        <View style={{ gap: 10 }}>
          {FINDINGS.map((finding, index) => (
            <FindingRow
              index={index}
              severity={finding.severity}
              code={finding.code}
              frames={finding.frames}
              node={finding.node}
              message={finding.message}
            />
          ))}
        </View>
      </View>
      <Text style={{ color: MUTED, fontSize: 22 }}>Illustrative findings: 1 error and 6 warnings in this reel.</Text>
    </Stage>
  );
}

const SIMILARITY = Array.from({ length: 30 }, (_, index) => 0.994 - 0.004 * Math.abs(Math.sin(index * 1.7)));
SIMILARITY[21] = 0.912;
const BAR_SPAN = 0.12;
const DIFF_WIDTH = 3 * 520 + 2 * 36;
const BAR_HEIGHT = 120;

function Panel(props: { title: string; shift: number; diff?: boolean }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - 8, fps, durationInFrames: 26, config: { stiffness: 100, damping: 18 } });
  return (
    <View style={{ gap: 14, opacity: clamp01(enter()) }}>
      <Text style={{ color: MUTED, fontSize: 22, letterSpacing: 2 }}>{props.title}</Text>
      <View
        style={{
          width: 520,
          height: 292,
          borderRadius: 18,
          overflow: "hidden",
          borderWidth: 1,
          borderColor: "#ffffff1f",
          backgroundColor: props.diff ? "#0b0f19" : "#0f172a",
          backgroundImage: props.diff
            ? "linear-gradient(135deg, #111827 0%, #05070d 100%)"
            : "linear-gradient(135deg, #0ea5e9 0%, #1e1b4b 100%)",
        }}
      >
        <View
          style={{
            position: "absolute",
            left: 120 + props.shift,
            top: 80,
            width: 120,
            height: 120,
            borderRadius: 60,
            backgroundColor: props.diff ? ROSE : "#f8fafcd9",
            opacity: props.diff ? 0.85 * enter() : 1,
          }}
        />
      </View>
    </View>
  );
}

function SimilarityBars() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return (
    <View style={{ gap: 18 }}>
      <Text style={{ color: ROSE, fontSize: 24, fontWeight: 600 }}>{`worst frame 21: similarity 0.9120, 1 below 0.98`}</Text>
      <View style={{ width: DIFF_WIDTH, flexDirection: "row", alignItems: "flex-end", gap: 10, height: BAR_HEIGHT + 12 }}>
        <View style={{ position: "absolute", left: 0, bottom: ((0.98 - (1 - BAR_SPAN)) / BAR_SPAN) * BAR_HEIGHT, width: DIFF_WIDTH, height: 2, backgroundColor: AMBER }} />
        {SIMILARITY.map((value, index) => {
          const grow = () => spring({ frame: frame() - 30 - index, fps, durationInFrames: 20, config: { stiffness: 140, damping: 20 } });
          const height = Math.max(4, ((value - (1 - BAR_SPAN)) / BAR_SPAN) * BAR_HEIGHT);
          return (
            <View
              style={{
                flex: 1,
                height: Math.max(0, grow()) * height,
                borderRadius: 6,
                backgroundColor: value < 0.98 ? ROSE : SKY,
              }}
            />
          );
        })}
      </View>
    </View>
  );
}

function DiffScene() {
  return (
    <Stage label="diff A B --threshold 0.98">
      <Headline
        kicker="DIFF"
        title="Two runs, frame by frame"
        caption="Videos or PNG directories are compared per frame. The worst frame is written as an image: A, B and their difference."
      />
      <View style={{ gap: 36, width: DIFF_WIDTH }}>
        <View style={{ flexDirection: "row", gap: 36 }}>
          <Panel title="A" shift={0} />
          <Panel title="B" shift={50} />
          <Panel title="difference" shift={0} diff />
        </View>
        <SimilarityBars />
      </View>
    </Stage>
  );
}

const PAINTERS = [
  { count: 1, relative: 1.0 },
  { count: 2, relative: 0.56 },
  { count: 4, relative: 0.36 },
  { count: 8, relative: 0.3 },
];

function BenchBar(props: { index: number; count: number; relative: number }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const grow = () =>
    spring({ frame: frame() - 12 - props.index * 6, fps, durationInFrames: 30, config: { stiffness: 90, damping: 16 } });
  return (
    <View style={{ width: 240, alignItems: "center", gap: 18 }}>
      <View style={{ width: 240, height: 520, justifyContent: "flex-end" }}>
        <View
          style={{
            width: 240,
            height: Math.max(0, grow()) * props.relative * 520,
            borderRadius: 22,
            backgroundImage: "linear-gradient(180deg, #38bdf8 0%, #6366f1 100%)",
          }}
        />
      </View>
      <Text style={{ color: INK, fontSize: 30, fontWeight: 600 }}>{`${props.count} painter${props.count === 1 ? "" : "s"}`}</Text>
    </View>
  );
}

function BenchScene() {
  return (
    <Stage label="bench ENTRY --concurrency 1,2,4,8">
      <Headline
        kicker="BENCH"
        title="Wall time per painter count"
        caption="The same composition renders at each painter count. The table prints time, fps and how many frames were held."
      />
      <View style={{ flexDirection: "row", justifyContent: "center", gap: 72 }}>
        {PAINTERS.map((painter, index) => (
          <BenchBar index={index} count={painter.count} relative={painter.relative} />
        ))}
      </View>
    </Stage>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d" }}>
      <Sequence from={0} durationInFrames={SCENE} name="strip">
        <StripScene />
      </Sequence>
      <Sequence from={SCENE} durationInFrames={SCENE} name="check">
        <CheckScene />
      </Sequence>
      <Sequence from={SCENE * 2} durationInFrames={SCENE} name="diff">
        <DiffScene />
      </Sequence>
      <Sequence from={SCENE * 3} durationInFrames={SCENE} name="bench">
        <BenchScene />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="review" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Reel} />
));
