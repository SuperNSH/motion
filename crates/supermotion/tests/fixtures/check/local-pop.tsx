import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <View style={{ position: "absolute", left: 200, top: 40, width: 48, height: 28, backgroundColor: "#38bdf8", opacity: frame() < 45 ? 0 : 1 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
