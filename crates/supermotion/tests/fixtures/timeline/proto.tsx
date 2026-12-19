import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, type TimelineBuilder, useTimeline } from "supermotion";

type Shape = { __proto__: { w: number } };

const scene = function* (t: TimelineBuilder<Shape>) {
  const bar = t.track("__proto__", { w: 0 });
  yield* bar.to({ w: 30 }, 10, Easing.linear);
};

function Proto() {
  const tl = useTimeline<Shape>(scene);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: tl.__proto__.w(), height: 6, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="proto" width={320} height={32} fps={30} durationInFrames={20} component={Proto} />);
