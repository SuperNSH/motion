import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useAnimatedFrame } from "supermotion";

// A 20 px box that moves 40 px per frame, long enough to render from a late start.
function Scene() {
  const frame = useAnimatedFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 40, width: 20, height: 20, backgroundColor: "#ffffff", translate: [frame.mul(40), 0] }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="long" width={320} height={180} fps={30} durationInFrames={300} component={Scene} />);
