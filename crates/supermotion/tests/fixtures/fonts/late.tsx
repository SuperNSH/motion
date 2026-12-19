// Custom.ttf is a subset of Inter Bold (SIL Open Font License 1.1: crates/nsh-render/fonts/Inter-OFL.txt).
import { mount, registerFont, Text, View } from "nsh";
import { AbsoluteFill, Composition, Sequence } from "supermotion";

// Mounts at frame 3 and registers the app's own font file, so frames 0-2 keep the fallback.
function Register() {
  registerFont("asset:/Custom.ttf");
  return <View />;
}

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 16, top: 16, fontFamily: "Custom", fontWeight: "400", fontSize: 48, color: "#ffffff" }}>Hello, motion</Text>
      <Sequence from={3} durationInFrames={1}>
        <Register />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="late" width={320} height={120} fps={30} durationInFrames={6} component={Scene} />);
