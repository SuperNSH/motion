import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, interpolateColors, spring, stagger, useCurrentFrame, useVideoConfig } from "supermotion";

const WIDTH = 3840;
const HEIGHT = 2160;
const FPS = 30;
const DURATION = 60;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

const METRICS = [
  { label: "RESOLUTION", value: "3840x2160", delta: "8.29 MP" },
  { label: "BANDWIDTH", value: "NV12", delta: "1.5 B/px" },
  { label: "DETERMINISM", value: "BLAKE3", delta: "1T == NT" },
  { label: "TEXT", value: "INTER", delta: "SkParagraph" },
];

function MetricPanel(props: { item: (typeof METRICS)[number]; index: number }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - stagger(props.index, 4), fps, config: { stiffness: 150, damping: 18 } });
  const barWidth = () =>
    interpolate(frame(), [props.index * 3, DURATION - 1], [120, 680 - props.index * 55], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
    });
  const glowColor = () =>
    interpolateColors(
      frame() / (DURATION - 1),
      [0, 0.5, 1],
      ["#38bdf8", "#a855f7", "#34d399"],
      { space: "oklch" },
    );

  return (
    <View
      style={{
        width: 780,
        height: 440,
        borderRadius: 40,
        padding: 56,
        justifyContent: "space-between",
        backgroundColor: "#0f172a",
        borderWidth: 2,
        borderColor: "#ffffff20",
        boxShadow: "0 36px 80px #00000080",
        opacity: clamp01(enter()),
        transform: `translateY(${(1 - enter()) * 72}px)`,
      }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: "#94a3b8", fontSize: 34, fontWeight: 700, letterSpacing: 4 }}>{props.item.label}</Text>
        <Text style={{ color: glowColor(), fontSize: 34, fontWeight: 700 }}>{props.item.delta}</Text>
      </View>
      <Text style={{ color: "#f8fafc", fontSize: 96, fontWeight: 700, letterSpacing: -2 }}>{props.item.value}</Text>
      <View style={{ width: 668, height: 18, borderRadius: 9, backgroundColor: "#1e293b" }}>
        <View style={{ width: barWidth(), height: 18, borderRadius: 9, backgroundColor: glowColor() }} />
      </View>
    </View>
  );
}

function FourKScene() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const titleEnter = () => spring({ frame: frame(), fps, config: { stiffness: 110, damping: 16 } });
  const ringRotate = () => frame() * 3.0;
  const timeline = () => interpolate(frame(), [0, DURATION - 1], [0, WIDTH - 384], { extrapolateRight: "clamp" });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#040814",
        backgroundImage: "linear-gradient(135deg, #040814 0%, #0d162d 55%, #172554 100%)",
        padding: 192,
        justifyContent: "space-between",
      }}
    >
      <View
        style={{
          position: "absolute",
          right: 180,
          top: 160,
          width: 420,
          height: 420,
          borderRadius: 210,
          borderWidth: 16,
          borderColor: "#38bdf833",
          transform: `rotate(${ringRotate()}deg)`,
        }}
      >
        <View
          style={{
            position: "absolute",
            left: 170,
            top: -24,
            width: 48,
            height: 48,
            borderRadius: 24,
            backgroundColor: "#38bdf8",
          }}
        />
      </View>

      <View style={{ gap: 28, opacity: clamp01(titleEnter()), transform: `translateY(${(1 - titleEnter()) * 48}px)` }}>
        <Text style={{ color: "#38bdf8", fontSize: 38, fontWeight: 700, letterSpacing: 6 }}>BENCHMARK · ULTRA HD 4K</Text>
        <Text style={{ color: "#f8fafc", fontSize: 184, fontWeight: 700, lineHeight: 196, letterSpacing: -4 }}>
          Four-K Raster Pipeline
        </Text>
        <Text style={{ color: "#94a3b8", fontSize: 56 }}>
          High-resolution layout, shadows, gradients and color spaces across 60 frames.
        </Text>
      </View>

      <View style={{ flexDirection: "row", gap: 48 }}>
        {METRICS.map((item, index) => (
          <MetricPanel item={item} index={index} />
        ))}
      </View>

      <View style={{ gap: 24 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
          <Text style={{ color: "#64748b", fontSize: 36, fontWeight: 600 }}>3840x2160 · 30 FPS · OKLCH</Text>
          <Text style={{ color: "#e2e8f0", fontSize: 36, fontWeight: 700 }}>{`FRAME ${String(frame()).padStart(2, "0")} / ${DURATION}`}</Text>
        </View>
        <View style={{ width: WIDTH - 384, height: 18, borderRadius: 9, backgroundColor: "#1e293b" }}>
          <View style={{ width: timeline(), height: 18, borderRadius: 9, backgroundColor: "#38bdf8" }} />
        </View>
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="fourk" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={FourKScene} />);
