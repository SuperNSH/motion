import { mount, View } from "nsh";
import { Composition, Tl, makeTimeline } from "supermotion";

const TIMING = makeTimeline(function* (t) {
  const dot = t.track("dot", { x: 0 });
  yield* Tl.loop(200000, () => dot.to({ x: 1 }, 0));
});

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="zero-time" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
