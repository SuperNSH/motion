import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, type TimelineBuilder, useTimeline } from "supermotion";

type Bar = { w: number };
type Shape = { line: Bar; ramp: Bar; hold: Bar };

const scene = function* (t: TimelineBuilder<Shape>) {
  const line = t.track("line", { w: 0 });
  const ramp = t.track("ramp", { w: 0 });
  const hold = t.track("hold", { w: 0 });
  const first = yield* Tl.spawn(line.to({ w: 120 }, 60, Easing.linear));
  const early = yield* Tl.spawn(ramp.to({ w: 120 }, 60, Easing.linear));
  const held = yield* Tl.spawn(hold.to({ w: 100 }, 40, Easing.linear));
  yield* Tl.wait(10);
  yield* Tl.spawn(line.to({ w: 0 }, 40, Easing.linear));
  yield* Tl.all(ramp.to({ w: 0 }, 10, Easing.linear), Tl.cancel(early));
  yield* Tl.cancel(first);
  yield* Tl.cancel(held);
};

function Cancel() {
  const tl = useTimeline<Shape>(scene);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: tl.line.w(), height: 6, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 8, width: tl.ramp.w(), height: 6, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 16, width: tl.hold.w(), height: 6, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="cancel" width={320} height={32} fps={30} durationInFrames={60} component={Cancel} />);
