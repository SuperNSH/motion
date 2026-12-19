import { mount, View } from "nsh";
import { Composition, Tl, useTimeline } from "supermotion";

function Scene() {
  const tl = useTimeline<{ dot: { x: number } }>(function* (t) {
    const dot = t.track("dot", { x: 0 });
    yield* Tl.wait(1);
    yield* dot.to({ x: 1 }, 5, () => Number.NaN);
  });
  return <View style={{ width: tl.dot.x(), height: 10 }} />;
}

mount(() => <Composition id="bad-easing" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
