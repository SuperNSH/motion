import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, continueRender, delayRender } from "supermotion";

const released = delayRender("released");
delayRender("never");
setTimeout(() => continueRender(released), 20);

function Scene() {
  return <AbsoluteFill><Text>waiting</Text></AbsoluteFill>;
}

mount(() => <Composition id="two-hang" width={320} height={180} fps={30} durationInFrames={5} component={Scene} />);
