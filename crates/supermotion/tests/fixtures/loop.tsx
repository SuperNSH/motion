import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Loop, useCurrentFrame } from "supermotion";

function Pass() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`pass ${frame()}`}</Text>;
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`root ${frame()}`}</Text>
      <Loop durationInFrames={3} times={2}>
        <Pass />
      </Loop>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="loop" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
