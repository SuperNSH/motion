import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolateColors, spring, springPresets, stagger, useCurrentFrame, useVideoConfig } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 150;
const WORDS = ["STEP", "LAYOUT", "PAINT", "ENCODE", "VERIFY", "REPEAT"];

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function KineticHeadline() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  return (
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 22, alignItems: "center" }}>
      {WORDS.map((word, index) => {
        const enter = () =>
          spring({
            frame: frame() - stagger(index, 4),
            fps,
            config: springPresets.snappy,
          });
        const color = () =>
          interpolateColors(
            (frame() + index * 12) % 90,
            [0, 45, 90],
            ["#f8fafc", "#38bdf8", "#f8fafc"],
            { space: "oklab" },
          );
        return (
          <View
            style={{
              paddingHorizontal: 22,
              paddingVertical: 10,
              borderRadius: 16,
              backgroundColor: "#0f172a",
              borderWidth: 1,
              borderColor: "#334155",
              opacity: clamp01(enter()),
              transform: `translateY(${(1 - enter()) * 44}px) scale(${0.86 + 0.14 * enter()})`,
            }}
          >
            <Text style={{ color: color(), fontSize: 48, fontWeight: 700, letterSpacing: -1 }}>{word}</Text>
          </View>
        );
      })}
    </View>
  );
}

function Card(props: { index: number }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () =>
    spring({
      frame: frame() - 8 - stagger(props.index, 2),
      fps,
      config: { mass: 1, stiffness: 180, damping: 14 },
    });
  const swayY = () => Math.sin((frame() + props.index * 5) / 14) * 10;
  const swayX = () => Math.cos((frame() + props.index * 3) / 19) * 6;
  const tilt = () => Math.sin((frame() + props.index * 7) / 20) * 3.5;
  const accent = () =>
    interpolateColors(
      (frame() + props.index * 9) % 120,
      [0, 60, 120],
      ["#38bdf8", "#f472b6", "#38bdf8"],
      { space: "oklab" },
    );

  return (
    <View
      style={{
        width: 332,
        height: 164,
        borderRadius: 22,
        padding: 20,
        justifyContent: "space-between",
        backgroundColor: "#0f172a",
        borderWidth: 1,
        borderColor: "#ffffff1e",
        boxShadow: "0 18px 36px #00000077",
        opacity: clamp01(enter()),
        transform: `translateX(${swayX()}px) translateY(${(1 - enter()) * 64 + swayY()}px) rotate(${tilt()}deg)`,
      }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <View style={{ width: 14, height: 14, borderRadius: 7, backgroundColor: accent() }} />
        <Text style={{ color: "#94a3b8", fontSize: 18, fontWeight: 600 }}>{`NODE ${String(props.index + 1).padStart(2, "0")}`}</Text>
      </View>
      <Text style={{ color: "#f8fafc", fontSize: 38, fontWeight: 700 }}>{`${Math.round(frame() * 2.4 + props.index * 17)}`}</Text>
      <View style={{ width: "100%", height: 6, borderRadius: 3, backgroundColor: "#1e293b" }}>
        <View
          style={{
            width: `${25 + ((frame() * 3 + props.index * 19) % 75)}%`,
            height: 6,
            borderRadius: 3,
            backgroundColor: accent(),
          }}
        />
      </View>
    </View>
  );
}

function KineticScene() {
  const frame = useCurrentFrame();

  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#040711",
        backgroundImage: () => `linear-gradient(${120 + frame() * 0.4}deg, #040711 0%, #111827 52%, #1e1b4b 100%)`,
        padding: 72,
        gap: 36,
      }}
    >
      <KineticHeadline />
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 24 }}>
        {Array.from({ length: 20 }, (_, index) => (
          <Card index={index} />
        ))}
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="kinetic" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={KineticScene} />);
