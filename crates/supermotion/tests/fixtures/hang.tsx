import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, delayRender } from "supermotion";

delayRender("never");

function Scene() {
  return <AbsoluteFill><Text>waiting</Text></AbsoluteFill>;
}

mount(() => <Composition id="hang" width={640} height={360} fps={30} durationInFrames={10} component={Scene} />);