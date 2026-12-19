import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "transparent" }}>
      <View style={{ width: frame() * 4 + 4, height: 36, backgroundColor: "#f5c542" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="alpha" width={64} height={36} fps={30} durationInFrames={12} background="transparent" component={Scene} />);
