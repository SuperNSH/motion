import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, delayRender } from "supermotion";

delayRender("never released");

function Scene() {
  return <AbsoluteFill><Text>{"waiting"}</Text></AbsoluteFill>;
}

mount(() => <Composition id="stuck" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
