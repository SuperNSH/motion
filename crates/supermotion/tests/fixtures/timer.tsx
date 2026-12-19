import { mount, signal, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

const fired = signal(false);
setTimeout(() => fired.set(true), 200);

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`t ${fired()} f ${frame()} p ${performance.now().toFixed(3)}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="timer" width={640} height={360} fps={30} durationInFrames={30} component={Scene} />);
