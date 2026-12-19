import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View
        style={{
          position: "absolute",
          left: interpolate(frame(), [0, 11], [0, 160], { extrapolateRight: "clamp" }),
          top: 40,
          width: 80,
          height: 100,
          backgroundColor: "#ff8800",
        }}
      />
      <Text style={{ position: "absolute", left: 12, top: 12, fontSize: 18, color: "#ffffff" }}>
        {`frame ${frame()}`}
      </Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="animated" width={320} height={180} fps={30} durationInFrames={12} component={Scene} />);