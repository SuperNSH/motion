import { mount, signal, Text } from "nsh";
import { AbsoluteFill, Composition, continueRender, delayRender, useCurrentFrame } from "supermotion";

const ready = signal(false);
const handle = delayRender("test-load");
setTimeout(() => {
  ready.set(true);
  continueRender(handle);
}, 40);

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{ready() ? `ready ${frame()}` : `waiting ${frame()}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="delay" width={640} height={360} fps={30} durationInFrames={10} component={Scene} />);