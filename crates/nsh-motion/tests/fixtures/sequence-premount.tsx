import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "nsh-motion";

function Child() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`pre ${frame()}`}</Text>;
}

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={5} durationInFrames={5} premountFor={3} postmountFor={2}>
        <Child />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sequence-premount" width={320} height={180} fps={30} durationInFrames={14} component={Scene} />);
