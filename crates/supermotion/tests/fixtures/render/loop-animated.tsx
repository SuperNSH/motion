import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Loop, Sequence, useAnimatedFrame } from "supermotion";

function Box() {
  const frame = useAnimatedFrame();
  return (
    <View
      style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, backgroundColor: "#ff0000", translate: [frame.mul(10), 0] }}
    />
  );
}

function Looped() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Loop durationInFrames={10}>
        <Box />
      </Loop>
    </AbsoluteFill>
  );
}

function Nested() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={30}>
        <Loop durationInFrames={10}>
          <Box />
        </Loop>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="loop" width={320} height={180} fps={30} durationInFrames={120} component={Looped} />,
  <Composition id="sequence" width={320} height={180} fps={30} durationInFrames={120} component={Nested} />,
]);
