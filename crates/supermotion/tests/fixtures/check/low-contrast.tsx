import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
        <View style={{ position: "absolute", left: frame() * 2, top: 110, width: 48, height: 28, borderRadius: 6, backgroundColor: "#38bdf8", opacity: 1 }} />
        <Text style={{ position: "absolute", left: 24, top: 24, color: "#1e293b", fontSize: 24, lineHeight: 48 }}>Low contrast</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
