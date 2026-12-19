import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, Layer, useCurrentFrame } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 90;

function BlurScene() {
  const frame = useCurrentFrame();
  const progress = () => frame() / (DURATION - 1);
  const orbX = () => 180 + progress() * 960;
  const cardX = () => 340 + Math.sin(progress() * Math.PI * 2) * 260;
  const circleRadius = () => Math.max(40, interpolate(frame(), [0, DURATION - 1], [110, 210], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const layerBlur = () => Math.max(0, interpolate(frame(), [0, 45, DURATION - 1], [14, 2, 10], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const cardInset = () => Math.max(0, interpolate(frame(), [0, 45, DURATION - 1], [28, 6, 18], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const shadowOffset = () => interpolate(frame(), [0, DURATION - 1], [-18, 22], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });

  return (
    <AbsoluteFill style={{ backgroundColor: "#040710" }}>
      <View
        style={{
          position: "absolute",
          left: orbX(),
          top: 140,
          width: 440,
          height: 440,
          borderRadius: 220,
          backgroundColor: "#0ea5e9",
          opacity: 0.45,
          filter: "blur(54px)",
        }}
      />
      <View
        style={{
          position: "absolute",
          left: 1320 - orbX() * 0.5,
          top: 420,
          width: 480,
          height: 480,
          borderRadius: 240,
          backgroundColor: "#a855f7",
          opacity: 0.35,
          filter: "blur(64px)",
        }}
      />

      <Layer
        clip={{ kind: "circle", cx: 230, cy: 230, radius: circleRadius() }}
        filters={[
          { blur: layerBlur() },
          { dropShadow: { x: shadowOffset(), y: 18, blur: 22, color: "#000000aa" } },
        ]}
        outline={{ color: "#38bdf8", width: 3, offset: 8 }}
        blend="screen"
        style={{
          position: "absolute",
          left: 160 + progress() * 220,
          top: 290,
          width: 460,
          height: 460,
          backgroundImage: "linear-gradient(135deg, #38bdf8 0%, #6366f1 100%)",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 700 }}>LAYER</Text>
      </Layer>

      <Layer
        clip={{ kind: "inset", top: cardInset(), right: cardInset(), bottom: cardInset(), left: cardInset(), radius: 28 }}
        matte="linear-gradient(160deg, #000000 55%, transparent 100%)"
        filters={[
          { brightness: 1.08, saturate: 1.2 },
          { dropShadow: { x: 0, y: 20, blur: 28, color: "#38bdf855" } },
        ]}
        style={{
          position: "absolute",
          left: cardX(),
          top: 320,
          width: 720,
          height: 420,
          backgroundColor: "#0f172a",
          borderWidth: 1,
          borderColor: "#38bdf844",
          borderRadius: 32,
          padding: 48,
          justifyContent: "space-between",
          boxShadow: "0 24px 60px #00000088",
        }}
      >
        <Text style={{ color: "#38bdf8", fontSize: 26, fontWeight: 700, letterSpacing: 3 }}>BLUR 16 · MOTION & LAYER</Text>
        <Text style={{ color: "#f8fafc", fontSize: 72, fontWeight: 700 }}>Layered Filters</Text>
        <Text style={{ color: "#cbd5e1", fontSize: 30 }}>{`16 sub-samples · frame ${Math.floor(frame())}`}</Text>
      </Layer>

      <View
        style={{
          position: "absolute",
          left: 120,
          top: 96,
          right: 120,
          height: 84,
          borderRadius: 20,
          backgroundColor: "#0b1220cc",
          borderWidth: 1,
          borderColor: "#1e293b",
          boxShadow: "0 14px 30px #00000066",
          paddingHorizontal: 36,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          transform: `translateX(${Math.sin(progress() * Math.PI * 2) * 32}px)`,
        }}
      >
        <Text style={{ color: "#f8fafc", fontSize: 30, fontWeight: 700 }}>Shutter 180 deg</Text>
        <Text style={{ color: "#7dd3fc", fontSize: 26, fontWeight: 600 }}>CPU SaveLayerFilter</Text>
      </View>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="blur16"
    width={WIDTH}
    height={HEIGHT}
    fps={FPS}
    durationInFrames={DURATION}
    motionBlur={{ samples: 16, shutterAngle: 180 }}
    component={BlurScene}
  />
));
