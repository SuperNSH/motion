import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, type TimelineBuilder, useTimeline } from "supermotion";

type Bar = { v: number };
type Shape = { x: Bar; y: Bar; z: Bar };

const scene = function* (t: TimelineBuilder<Shape>) {
  const x = t.track("x", { v: 0 });
  const y = t.track("y", { v: 0 });
  const z = t.track("z", { v: 0 });
  const cancelled = yield* Tl.spawn(z.to({ v: 100 }, 10, Easing.linear));
  yield* Tl.cancel(cancelled);
  yield* Tl.spawn(x.to({ v: 100 }, 10, Easing.linear));
  yield* x.to({ v: 50 }, 10, Easing.linear);
  yield* Tl.all(Tl.delay(0, y.to({ v: 100 }, 10, Easing.linear)), y.to({ v: 50 }, 10, Easing.linear));
};

function SpawnOrder() {
  const tl = useTimeline<Shape>(scene);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: tl.x.v(), height: 6, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 8, width: tl.y.v(), height: 6, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 16, width: tl.z.v(), height: 6, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="spawn-order" width={320} height={32} fps={30} durationInFrames={20} component={SpawnOrder} />);
