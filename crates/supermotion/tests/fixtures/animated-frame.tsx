import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useAnimatedFrame } from "supermotion";

function Scene() {
  const frame = useAnimatedFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View
        style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, backgroundColor: "#ff0000", translate: [frame.mul(10), 0] }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="animated" width={120} height={20} fps={30} durationInFrames={10} component={Scene} />);
