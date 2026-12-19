import { mount, View } from "nsh";
import { Composition, Tl, makeTimeline, type TimelineStep } from "supermotion";

const spin = function* (): TimelineStep {
  yield* Tl.spawn(spin());
};

const TIMING = makeTimeline(spin);

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="spawn-chain" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
