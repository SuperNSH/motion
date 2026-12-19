import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, useAnimatedFrame } from "supermotion";

function Box() {
  const frame = useAnimatedFrame();
  return (
    <View
      style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, backgroundColor: "#ff0000", translate: [frame.mul(10), 0] }}
    />
  );
}

function Plain() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Box />
    </AbsoluteFill>
  );
}

function Nested() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={4}>
        <Box />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="box" width={120} height={20} fps={30} durationInFrames={10} component={Plain} />,
  <Composition id="nested" width={120} height={20} fps={30} durationInFrames={10} component={Nested} />,
]);
