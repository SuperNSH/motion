import { mount, View } from "nsh";
import { Composition, Easing, Tl, makeTimeline } from "supermotion";

const TIMING = makeTimeline(function* (t) {
  const dot = t.track("dot", { x: 0 });
  yield* Tl.loopFor(40000, () => dot.to({ x: 1 }, 1, Easing.linear));
});

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="long-loop" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
