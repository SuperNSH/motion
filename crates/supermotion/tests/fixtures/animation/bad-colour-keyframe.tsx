import { mount, View } from "nsh";
import { AbsoluteFill, Composition, keyframes } from "supermotion";

const fill = keyframes([
  { at: 0, value: "#ffffff" },
  { at: 10, value: "blue-ish" },
]);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ width: 40, height: 40, backgroundColor: fill(0) }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad-colour-keyframe" width={80} height={80} fps={30} durationInFrames={20} component={Scene} />);
