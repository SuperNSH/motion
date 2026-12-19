import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, transitionSeries } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      {transitionSeries([
        { durationInFrames: 5, component: () => <Text>{"A"}</Text> },
        { durationInFrames: 10, transition: { type: "fade", durationInFrames: 8 }, component: () => <Text>{"B"}</Text> },
      ])}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="long" width={640} height={360} fps={30} durationInFrames={20} component={Scene} />);
