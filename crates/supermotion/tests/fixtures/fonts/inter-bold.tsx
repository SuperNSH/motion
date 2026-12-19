import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 16, top: 16, fontFamily: "Inter", fontWeight: "700", fontSize: 48, color: "#ffffff" }}>Hello, motion</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="inter-bold" width={320} height={120} fps={30} durationInFrames={6} component={Scene} />);
