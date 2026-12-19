import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, type TimelineBuilder, useTimeline } from "supermotion";

type Bar = { w: number };
type Shape = { a: Bar; b: Bar };

const scene = function* (t: TimelineBuilder<Shape>) {
  const a = t.track("a", { w: 0 });
  const b = t.track("b", { w: 0 });
  const task = yield* Tl.spawn(
    Tl.all(a.to({ w: 100 }, 20, Easing.linear), Tl.delay(5, Tl.spawn(b.to({ w: 100 }, 5, Easing.linear)))),
  );
  yield* Tl.wait(8);
  yield* Tl.cancel(task);
  yield* Tl.wait(10);
};

function CancelCascade() {
  const tl = useTimeline<Shape>(scene);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: tl.a.w(), height: 6, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 8, width: tl.b.w(), height: 6, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="cancel-cascade" width={320} height={32} fps={30} durationInFrames={18} component={CancelCascade} />);
