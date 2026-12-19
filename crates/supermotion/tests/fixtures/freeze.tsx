import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Freeze, Sequence, useCurrentFrame } from "supermotion";

function Frozen() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`frozen ${frame()}`}</Text>;
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`root ${frame()}`}</Text>
      <Sequence from={4} durationInFrames={3}>
        <Freeze frame={7}>
          <Frozen />
        </Freeze>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="freeze" width={320} height={180} fps={30} durationInFrames={8} component={Scene} />);
