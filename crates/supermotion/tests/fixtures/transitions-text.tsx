import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, transitionSeries, transitionSeriesDuration } from "supermotion";

const items = [
  { durationInFrames: 10, component: () => <Text>{"A"}</Text> },
  { durationInFrames: 10, transition: { type: "fade", durationInFrames: 4 }, component: () => <Text>{"B"}</Text> },
  { durationInFrames: 10, transition: { type: "slide", durationInFrames: 4 }, component: () => <Text>{"C"}</Text> },
] as const;

function Scene() {
  return <AbsoluteFill>{transitionSeries([...items])}</AbsoluteFill>;
}

mount(() => (
  <Composition id="series" width={640} height={360} fps={30} durationInFrames={transitionSeriesDuration([...items])} component={Scene} />
));
