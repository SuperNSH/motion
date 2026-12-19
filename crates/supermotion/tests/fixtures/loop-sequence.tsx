import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Loop, Sequence, useCurrentFrame } from "supermotion";

function Probe() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`in ${frame()}`}</Text>;
}

function Inner() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Loop durationInFrames={10}>
        <Sequence from={2} durationInFrames={3}>
          <Probe />
        </Sequence>
      </Loop>
    </AbsoluteFill>
  );
}

function Outer() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={5} durationInFrames={20}>
        <Loop durationInFrames={10}>
          <Sequence from={2} durationInFrames={3}>
            <Probe />
          </Sequence>
        </Loop>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="inner" width={320} height={180} fps={30} durationInFrames={25} component={Inner} />,
  <Composition id="outer" width={320} height={180} fps={30} durationInFrames={30} component={Outer} />,
]);
