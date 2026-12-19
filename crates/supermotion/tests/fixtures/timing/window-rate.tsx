import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, transitionSeries } from "supermotion";

function Block(props: { color: string }) {
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", backgroundColor: props.color }} />
  );
}

function Scene() {
  return (
    <AbsoluteFill>
      <Sequence playbackRate={2}>
        {transitionSeries([
          { durationInFrames: 30, component: () => <Block color="#ff0000" /> },
          { durationInFrames: 30, component: () => <Block color="#00ff00" /> },
        ])}
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="window-rate" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
