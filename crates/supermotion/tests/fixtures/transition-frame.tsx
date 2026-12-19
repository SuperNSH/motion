import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, transitionSeries, useCurrentFrame } from "supermotion";

// The second item reads its own frame: it should count from its start at frame 10, not from the composition's.
function Local() {
  const frame = useCurrentFrame();
  return <Text>{`local ${frame()}`}</Text>;
}

function Scene() {
  return (
    <AbsoluteFill>
      {transitionSeries([
        { durationInFrames: 20, component: () => <Text>{"first"}</Text> },
        { durationInFrames: 20, transition: { type: "fade", durationInFrames: 10 }, component: () => <Local /> },
      ])}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="local" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
