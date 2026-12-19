import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 150;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function OrbitShapes() {
  const frame = useCurrentFrame();
  const angle = () => frame() * 2.4;
  const pulse = () => 1 + 0.08 * Math.sin(frame() / 10);
  const drift = () => Math.sin(frame() / 16) * 18;

  return (
    <View style={{ position: "absolute", right: 120, top: 220, width: 460, height: 460, alignItems: "center", justifyContent: "center" }}>
      <View
        style={{
          position: "absolute",
          width: 420,
          height: 420,
          borderRadius: 210,
          borderWidth: 2,
          borderColor: "#38bdf833",
          transform: `rotate(${angle()}deg) scale(${pulse()})`,
        }}
      />
      <View
        style={{
          position: "absolute",
          width: 300,
          height: 300,
          borderRadius: 68,
          backgroundImage: "linear-gradient(135deg, #0ea5e9 0%, #6366f1 100%)",
          boxShadow: "0 28px 64px #0ea5e944",
          transform: `translateY(${drift()}px) rotate(${-angle() * 0.6}deg)`,
        }}
      />
      <View
        style={{
          position: "absolute",
          left: 44,
          top: 52,
          width: 92,
          height: 92,
          borderRadius: 46,
          backgroundColor: "#f472b6",
          transform: `translateY(${-drift() * 1.4}px)`,
        }}
      />
      <View
        style={{
          position: "absolute",
          right: 40,
          bottom: 48,
          width: 112,
          height: 44,
          borderRadius: 22,
          backgroundColor: "#34d399",
          transform: `translateX(${drift()}px)`,
        }}
      />
    </View>
  );
}

function SimpleScene() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const badgeEnter = () => spring({ frame: frame(), fps, durationInFrames: 24, config: { damping: 16, stiffness: 120 } });
  const titleEnter = () => spring({ frame: frame() - 6, fps, durationInFrames: 30, config: { damping: 15, stiffness: 100 } });
  const subEnter = () => interpolate(frame(), [14, 38], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp", easing: Easing.out(Easing.cubic) });
  const progress = () => interpolate(frame(), [0, DURATION - 1], [0, WIDTH - 192], { extrapolateRight: "clamp" });

  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#060b16",
        backgroundImage: "linear-gradient(145deg, #060b16 0%, #0f172a 55%, #172554 100%)",
        padding: 96,
        justifyContent: "space-between",
      }}
    >
      <View
        style={{
          alignSelf: "flex-start",
          paddingHorizontal: 22,
          paddingVertical: 10,
          borderRadius: 999,
          backgroundColor: "#0ea5e922",
          borderWidth: 1,
          borderColor: "#38bdf866",
          opacity: clamp01(badgeEnter()),
          transform: `translateY(${(1 - badgeEnter()) * 20}px)`,
        }}
      >
        <Text style={{ color: "#38bdf8", fontSize: 22, fontWeight: 700, letterSpacing: 3 }}>BENCHMARK · SIMPLE</Text>
      </View>

      <OrbitShapes />

      <View style={{ width: 960, gap: 28 }}>
        <Text
          style={{
            color: "#f8fafc",
            fontSize: 112,
            fontWeight: 700,
            lineHeight: 120,
            letterSpacing: -2,
            opacity: clamp01(titleEnter()),
            transform: `translateY(${(1 - titleEnter()) * 42}px) scale(${0.96 + 0.04 * clamp01(titleEnter())})`,
          }}
        >
          Headless Native Motion
        </Text>
        <Text
          style={{
            color: "#94a3b8",
            fontSize: 36,
            lineHeight: 48,
            opacity: subEnter(),
            transform: `translateY(${(1 - subEnter()) * 24}px)`,
          }}
        >
          Deterministic 1080p frames stepped on one engine and painted across threads.
        </Text>
      </View>

      <View style={{ gap: 16 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
          <Text style={{ color: "#64748b", fontSize: 22, fontWeight: 600 }}>1920x1080 · 30 FPS</Text>
          <Text style={{ color: "#94a3b8", fontSize: 22, fontWeight: 600 }}>{`FRAME ${String(frame()).padStart(3, "0")} / ${DURATION}`}</Text>
        </View>
        <View style={{ width: WIDTH - 192, height: 10, borderRadius: 5, backgroundColor: "#1e293b" }}>
          <View style={{ width: progress(), height: 10, borderRadius: 5, backgroundColor: "#38bdf8" }} />
        </View>
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="simple" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={SimpleScene} />);
