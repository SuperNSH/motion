import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, useAnimatedFrame, useCurrentFrame } from "supermotion";

function Child(props: { label: string }) {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`${props.label} ${frame()}`}</Text>;
}

function Probe() {
  const frame = useAnimatedFrame().interpolate({ inputRange: [0, 1], outputRange: [0, 1], extrapolate: "extend" });
  return <View style={{ width: 10, height: 10, translate: [frame, 0] }} />;
}

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={5} durationInFrames={5} premountFor={3} postmountFor={2}>
        <Child label="pre" />
        <Probe />
      </Sequence>
      <Sequence from={5} durationInFrames={0} premountFor={3} postmountFor={2}>
        <Child label="empty" />
      </Sequence>
      <Sequence from={5} durationInFrames={0.5} premountFor={3} postmountFor={2}>
        <Child label="half" />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sequence-premount" width={320} height={180} fps={30} durationInFrames={14} component={Scene} />);
