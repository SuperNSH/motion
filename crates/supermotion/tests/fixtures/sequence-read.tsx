import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`root ${frame()}`}</Text>
      <Sequence from={0} durationInFrames={10}>
        {(f) => {
          const n = f();
          return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`${n}`}</Text>;
        }}
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sequence-read" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
