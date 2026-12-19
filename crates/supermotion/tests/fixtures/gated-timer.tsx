import { mount, signal, Text } from "nsh";
import { AbsoluteFill, Composition, continueRender, delayRender, useCurrentFrame } from "supermotion";

const fired = signal(false);
setTimeout(() => fired.set(true), 200);
const handle = delayRender("slow-load");
setTimeout(() => continueRender(handle), 1000);

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`t ${fired()} f ${frame()} p ${performance.now().toFixed(3)}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="gated" width={640} height={360} fps={30} durationInFrames={30} component={Scene} />);
