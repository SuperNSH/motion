import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`root ${frame()}`}</Text>
      <Sequence from={20} durationInFrames={5}>
        {(local) => <Text style={{ fontSize: 24, color: "#ffffff" }}>{`local ${local()}`}</Text>}
      </Sequence>
      <Sequence from={10} durationInFrames={3}>
        <Text style={{ fontSize: 24, color: "#ffffff" }}>plain</Text>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
