// The showcase: text, a bundled image, gradients, borders, shadows, transforms,
// opacity, a Sequence and an audio clip. Render it with:
//
//   supermotion render examples/showcase/video.tsx -o out.mp4
//
// Read the frame only inside JSX expressions: NSH calls components untracked.
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Audio, Composition, Easing, Img, Sequence, interpolate, spring, useAnimatedFrame, useCurrentFrame, useVideoConfig } from "supermotion";
import orb from "./assets/orb.png";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 180;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function Headline() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 36, config: { stiffness: 80, damping: 14 } });
  return (
    <View style={{ gap: 22, width: 880 }}>
      <Text style={{ color: "#7dd3fc", fontSize: 20, fontWeight: 600, letterSpacing: 7 }}>SUPERMOTION · SHOWCASE</Text>
      <Text
        style={{
          color: "#f8fafc",
          fontSize: 92,
          fontWeight: 700,
          lineHeight: 104,
          letterSpacing: -2,
          opacity: clamp01(enter()),
          transform: `translateY(${interpolate(enter(), [0, 1], [48, 0], { extrapolateRight: "clamp" })}px)`,
        }}
      >
        {`Deterministic video,\nin TSX.`}
      </Text>
      <Text
        style={{
          color: "#94a3b8",
          fontSize: 28,
          lineHeight: 40,
          opacity: interpolate(frame(), [12, 40], [0, 1], { easing: Easing.out(Easing.quad), extrapolateRight: "clamp" }),
        }}
      >
        One engine steps the composition. Skia paints the tree. ffmpeg encodes the frames. The worker count never
        changes a pixel.
      </Text>
    </View>
  );
}

function Orb() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 44, config: { stiffness: 70, damping: 13 } });
  return (
    <View
      style={{
        width: 540,
        height: 540,
        borderRadius: 44,
        boxShadow: "0 60px 120px #00000099, inset 0 0 0 1px #ffffff1f",
        borderWidth: 1,
        borderColor: "#ffffff26",
        opacity: clamp01(enter()),
        transform: `translateY(${interpolate(enter(), [0, 1], [90, 0], { extrapolateRight: "clamp" })}px) rotate(${interpolate(frame(), [0, DURATION], [-6, 6])}deg) scale(${interpolate(enter(), [0, 1], [0.86, 1], { extrapolateRight: "clamp" })})`,
        overflow: "hidden",
      }}
    >
      <Img src={orb} style={{ width: 540, height: 540, borderRadius: 44 }} />
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: 540,
          height: 540,
          backgroundImage: "linear-gradient(200deg, #ffffff00 40%, #02061766 100%)",
        }}
      />
      <Text style={{ position: "absolute", left: 36, bottom: 32, color: "#f8fafc", fontSize: 26, fontWeight: 600 }}>
        orb.png · 512×512
      </Text>
    </View>
  );
}

function Chip(props: { index: number; value: string; label: string; color: string }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - 20 - props.index * 6, fps, durationInFrames: 28 });
  return (
    <View
      style={{
        flex: 1,
        padding: 28,
        borderRadius: 24,
        backgroundColor: "#0b1220",
        backgroundImage: `linear-gradient(140deg, ${props.color}26 0%, #ffffff06 100%)`,
        borderWidth: 1,
        borderColor: "#ffffff1f",
        boxShadow: "0 24px 48px #00000059",
        gap: 8,
        opacity: clamp01(enter()),
        transform: `translateY(${interpolate(enter(), [0, 1], [40, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <Text style={{ color: props.color, fontSize: 40, fontWeight: 700 }}>{props.value}</Text>
      <Text style={{ color: "#94a3b8", fontSize: 20 }}>{props.label}</Text>
    </View>
  );
}

function LowerThird() {
  const frame = useCurrentFrame();
  const animated = useAnimatedFrame();
  const fade = animated.interpolate({ inputRange: [0, 10], outputRange: [0, 1], extrapolate: "clamp" });
  const rise = () =>
    interpolate(frame(), [0, 14], [60, 0], { easing: Easing.out(Easing.cubic), extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: "#020617b3", opacity: fade }}>
      <View
        style={{
          position: "absolute",
          left: 96,
          right: 96,
          bottom: 96,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 32,
          padding: 32,
          borderRadius: 32,
          backgroundColor: "#0b1220",
          backgroundImage: "linear-gradient(100deg, #7dd3fc1f 0%, #a78bfa1f 100%)",
          borderWidth: 1,
          borderColor: "#ffffff1f",
          boxShadow: "0 36px 72px #00000080",
          transform: `translateY(${rise()}px)`,
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: 32 }}>
          <Img src={orb} style={{ width: 132, height: 132, borderRadius: 26 }} />
          <View style={{ gap: 8 }}>
            <Text style={{ color: "#f8fafc", fontSize: 44, fontWeight: 700 }}>A Sequence, mid-video.</Text>
            <Text style={{ color: "#94a3b8", fontSize: 24 }}>{`local frame ${frame()} · opacity and translate are frame-derived`}</Text>
          </View>
        </View>
        <View
          style={{
            paddingHorizontal: 24,
            paddingVertical: 12,
            borderRadius: 18,
            backgroundColor: "#ffffff14",
            borderWidth: 1,
            borderColor: "#ffffff1f",
          }}
        >
          <Text style={{ color: "#e2e8f0", fontSize: 22, fontWeight: 600 }}>{`${frame()} / 60`}</Text>
        </View>
      </View>
    </AbsoluteFill>
  );
}

function Video() {
  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#04060c",
        backgroundImage: "linear-gradient(135deg, #0b1220 0%, #0f172a 45%, #04060c 100%)",
        padding: 96,
      }}
    >
      <View
        style={{
          position: "absolute",
          left: -220,
          top: -260,
          width: 900,
          height: 900,
          borderRadius: 450,
          backgroundImage: "radial-gradient(circle at 50% 50%, #38bdf83d 0%, #38bdf800 70%)",
        }}
      />
      <View style={{ flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
        <Headline />
        <Orb />
      </View>
      <View style={{ flexDirection: "row", gap: 24 }}>
        <Chip index={0} value="0.2 ms" label="engine work per frame" color="#7dd3fc" />
        <Chip index={1} value="11 ms" label="Skia raster per 1080p frame" color="#a78bfa" />
        <Chip index={2} value="4" label="painter threads, any count is identical" color="#34d399" />
      </View>
      <Sequence from={90} durationInFrames={60} name="lower-third">
        <LowerThird />
      </Sequence>
      <Audio src="assets/tone.wav" volume={0.5} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="showcase" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Video} />
));