import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

// "Custom" is not registered by this composition: its text falls back to Inter.
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 16, top: 16, fontFamily: "Custom", fontWeight: "400", fontSize: 48, color: "#ffffff" }}>Hello, motion</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="unregistered" width={320} height={120} fps={30} durationInFrames={6} component={Scene} />);
