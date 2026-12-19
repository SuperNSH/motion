import { mount, View } from "nsh";
import { Composition, Tl, useTimeline } from "supermotion";

function Scene() {
  const tl = useTimeline<{ dot: { x: number } }>(function* (t) {
    const dot = t.track("dot", undefined as never);
    yield* Tl.wait(1);
    yield* dot.to({ x: 1 }, 2);
  });
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="bad-initial" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
