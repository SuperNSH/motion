import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Bar(props: { color: string; top: number }) {
  const frame = useCurrentFrame();
  return (
    <View
      style={{ position: "absolute", left: 0, top: props.top, width: frame() * 2, height: 40, backgroundColor: props.color }}
    />
  );
}

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence from={10} trimBefore={30} playbackRate={2}>
        <Bar color="#ff0000" top={0} />
        <Sequence from={4} playbackRate={0.5}>
          <Bar color="#00ff00" top={60} />
        </Sequence>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sequence" width={320} height={180} fps={30} durationInFrames={150} component={Scene} />);
