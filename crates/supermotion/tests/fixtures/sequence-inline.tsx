import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Child() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`child ${frame()}`}</Text>;
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`root ${frame()}`}</Text>
      <Sequence from={20} durationInFrames={10}>
        <Child />
        <Text style={{ fontSize: 24, color: "#ffffff" }}>{`inline ${frame()}`}</Text>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
