import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  const x = () => 20 + frame() * 18;
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <View
        style={{
          position: "absolute",
          left: x(),
          top: 30,
          width: 90,
          height: 90,
          borderRadius: 45,
          backgroundColor: "#38bdf8",
          filter: "blur(12px)",
        }}
      />
      <View
        style={{
          position: "absolute",
          left: 180 - frame() * 6,
          top: 70,
          width: 110,
          height: 70,
          borderRadius: 12,
          backgroundColor: "#f97316",
          boxShadow: "0 12px 80px #000000aa",
        }}
      />
      <Text style={{ position: "absolute", left: 16, top: 140, color: "#f8fafc", fontSize: 22, fontWeight: 700 }}>
        GPU frame {frame()}
      </Text>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="gpu-heavy"
    width={320}
    height={180}
    fps={30}
    durationInFrames={8}
    motionBlur={{ samples: 4, shutterAngle: 180 }}
    component={Scene}
  />
));
