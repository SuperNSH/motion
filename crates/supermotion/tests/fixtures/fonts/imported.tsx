// Custom.ttf is a subset of Inter Bold (SIL Open Font License 1.1: crates/nsh-render/fonts/Inter-OFL.txt).
import Custom from "./Custom.ttf";
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

// The import registers the font before the first frame; the family is the name in the file.
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 16, top: 16, fontFamily: Custom, fontWeight: "400", fontSize: 48, color: "#ffffff" }}>Hello, motion</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="imported" width={320} height={120} fps={30} durationInFrames={6} component={Scene} />);
