import { AnimatedValue, mount, signal, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

const value = new AnimatedValue(0);
const done = signal(0);
// Twelve zero-duration timings finish at once (more rounds than the driver
// used to feed back), then one that needs 100 ms of video time from where it
// started.
let chain = Promise.resolve();
for (let i = 0; i < 12; i++) {
  chain = chain.then(() => value.timing(1, { duration: 0 })).then(() => done.set(done() + 1));
}
chain = chain.then(() => value.timing(1, { duration: 100 })).then(() => done.set(done() + 1));

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`done ${done()} f ${frame()}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="chain" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
