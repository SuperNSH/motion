import { mount, View } from "nsh";
import { Composition, Tl, makeTimeline } from "supermotion";

const TIMING = makeTimeline(
  function* () {
    yield* Tl.waitUntil("nope");
  },
  { markers: { end: 5 } },
);

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="bad-marker" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
