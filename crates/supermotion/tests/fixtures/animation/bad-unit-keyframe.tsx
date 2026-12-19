import { mount, View } from "nsh";
import { AbsoluteFill, Composition, keyframes } from "supermotion";

const inset = keyframes([
  { at: 0, value: "10px" },
  { at: 10, value: "5em" },
]);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ width: 40, height: 40, backgroundColor: "#ffffff", transform: `translateX(${inset(0)})` }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad-unit-keyframe" width={80} height={80} fps={30} durationInFrames={20} component={Scene} />);
