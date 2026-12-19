import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
        <View style={{ position: "absolute", left: frame() * 2, top: 110, width: 48, height: 28, borderRadius: 6, backgroundColor: "#38bdf8", opacity: 1 }} />
        <Text style={{ position: "absolute", left: -40, top: 40, color: "#f8fafc", fontSize: 24 }}>Overflowing title</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
