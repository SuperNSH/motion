import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, makeTimeline, type TimelineBuilder, useTimeline } from "supermotion";

type Shape = { dot: { w: number } };

const scene = function* (t: TimelineBuilder<Shape>) {
  const dot = t.track("dot", { w: 0 });
  yield* Tl.chain(Tl.wait(4), dot.to({ w: 80 }, 20, Easing.linear), Tl.wait(3), dot.to({ w: 10 }, 12, Easing.out(Easing.cubic)));
};

const FRAMES = [0, 3, 6, 10, 14, 24, 30, 36, 39];
const timeline = makeTimeline<Shape>(scene);
const forward = FRAMES.map((frame) => timeline.at("dot", "w", frame));
const backward = [...FRAMES].reverse().map((frame) => timeline.at("dot", "w", frame)).reverse();
if (forward.some((value, index) => value !== backward[index])) {
  throw new Error("seek: a backward read differs from the forward read");
}

function Seek() {
  const tl = useTimeline<Shape>(scene);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: tl.dot.w(), height: 6, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="seek" width={320} height={32} fps={30} durationInFrames={40} component={Seek} />);
