import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, type TimelineBuilder, useTimeline } from "supermotion";

type Shape = {
  bar: { width: number };
  ahead: { width: number };
  behind: { width: number };
  paint: { bg: string };
  drift: { x: number };
};

const scene = function* (t: TimelineBuilder<Shape>) {
  const bar = t.track("bar", { width: 0 });
  const ahead = t.track("ahead", { width: 0 });
  const behind = t.track("behind", { width: 0 });
  const paint = t.track("paint", { bg: "#000000" });
  const drift = t.track("drift", { x: 0 });
  yield* Tl.all(
    Tl.chain(bar.to({ width: 200 }, 20, Easing.linear), Tl.wait(10), bar.to({ width: 100 }, 20, Easing.linear)),
    Tl.any(ahead.to({ width: 160 }, 16, Easing.linear), behind.to({ width: 300 }, 60, Easing.linear)),
    paint.to({ bg: "#ffffff" }, 10, Easing.linear),
    drift.to({ x: 200 }, 60, Easing.linear),
  );
};

function Bars() {
  const tl = useTimeline<Shape>(scene);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: tl.bar.width(), height: 16, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 24, width: tl.ahead.width(), height: 16, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 48, width: tl.behind.width(), height: 16, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 72, width: 200, height: 16, backgroundColor: tl.paint.bg() }} />
      <View style={{ position: "absolute", left: 0, top: 96, width: 16, height: 16, backgroundColor: "#ffffff", translate: [tl.drift.animated("x"), 0] }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bars" width={320} height={128} fps={30} durationInFrames={60} component={Bars} />);
