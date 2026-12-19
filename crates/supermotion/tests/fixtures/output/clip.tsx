import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View style={{ width: frame() * 4, height: 36, backgroundColor: "#f5c542" }} />
      <View style={{ position: "absolute", left: 0, top: 20, width: 64, height: 6, backgroundColor: "#e0245e" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="clip" width={64} height={36} fps={30} durationInFrames={12} component={Scene} />);
