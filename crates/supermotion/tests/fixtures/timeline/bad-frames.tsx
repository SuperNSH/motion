import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Tl, useTimeline } from "supermotion";

function Scene() {
  const tl = useTimeline(function* (t) {
    const dot = t.track("dot", { x: 0 });
    yield* Tl.wait(1);
    yield* dot.to({ x: 1 }, 2.5);
  });
  return (
    <AbsoluteFill>
      <View style={{ width: tl.dot.x(), height: 10, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
