import { mount, View } from "nsh";
import { AbsoluteFill, Composition, noise2D } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ width: 40, height: 40, backgroundColor: noise2D(1.3, 2.7, 0.5) > 0 ? "#ffffff" : "#808080" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad-seed" width={80} height={80} fps={30} durationInFrames={1} component={Scene} />);
