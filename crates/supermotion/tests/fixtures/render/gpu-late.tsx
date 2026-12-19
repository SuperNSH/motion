import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

// Frame 0 is a plain title card; every later frame adds a blurred layer, which --renderer auto paints on the GPU.
function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <Text style={{ position: "absolute", left: 16, top: 70, color: "#f8fafc", fontSize: 28, fontWeight: 700 }}>
        Title {frame()}
      </Text>
      {frame() >= 1 && (
        <View
          style={{
            position: "absolute",
            left: 40 + frame() * 12,
            top: 30,
            width: 90,
            height: 90,
            borderRadius: 45,
            backgroundColor: "#38bdf8",
            filter: "blur(12px)",
          }}
        />
      )}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="gpu-late" width={320} height={180} fps={30} durationInFrames={8} component={Scene} />
));
