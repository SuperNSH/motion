import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Freeze, Sequence, useCurrentFrame } from "supermotion";

function Probe() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`in ${frame()}`}</Text>;
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`root ${frame()}`}</Text>
      <Freeze frame={5}>
        <Sequence from={4} durationInFrames={2}>
          <Probe />
        </Sequence>
      </Freeze>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="freeze-sequence" width={320} height={180} fps={30} durationInFrames={8} component={Scene} />);
