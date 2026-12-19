import { mount, View } from "nsh";
import { Composition, Easing, Tl, makeTimeline } from "supermotion";

const TIMING = makeTimeline(
  function* (t) {
    const dot = t.track("dot", { x: 0 });
    yield* Tl.chain(Tl.waitUntil("end"), dot.to({ x: 1 }, 5, Easing.linear));
  },
  { markers: { end: 30 } },
);

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="markers" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
