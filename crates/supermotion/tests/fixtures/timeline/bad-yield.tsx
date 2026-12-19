import { mount, View } from "nsh";
import { Composition, Easing, makeTimeline } from "supermotion";

const TIMING = makeTimeline(function* (t) {
  const box = t.track("box", { x: 0 });
  yield box.to({ x: 1 }, 5, Easing.linear);
});

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="bad-yield" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
