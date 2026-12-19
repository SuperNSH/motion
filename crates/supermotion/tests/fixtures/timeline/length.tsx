import { mount, View } from "nsh";
import { Composition, Easing, Tl, makeTimeline } from "supermotion";

const LENGTH = makeTimeline(function* (t) {
  const dot = t.track("dot", { x: 0 });
  yield* Tl.chain(dot.to({ x: 1 }, 7, Easing.linear), Tl.wait(5));
});

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="length" width={320} height={180} fps={30} durationInFrames={LENGTH.duration} component={Scene} />);
