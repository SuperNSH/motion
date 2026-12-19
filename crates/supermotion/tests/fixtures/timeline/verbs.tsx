import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, type TimelineBuilder, useTimeline } from "supermotion";

type Bar = { w: number };
type Shape = {
  st0: Bar;
  st1: Bar;
  st2: Bar;
  seq: Bar;
  loop: Bar;
  loopFor: Bar;
  every: Bar;
  early: Bar;
  late: Bar;
  delayed: Bar;
  joined: Bar;
};

const MARKERS = { early: 5, late: 30 };

const scene = function* (t: TimelineBuilder<Shape>) {
  const st0 = t.track("st0", { w: 0 });
  const st1 = t.track("st1", { w: 0 });
  const st2 = t.track("st2", { w: 0 });
  const seq = t.track("seq", { w: 0 });
  const loop = t.track("loop", { w: 0 });
  const loopFor = t.track("loopFor", { w: 0 });
  const every = t.track("every", { w: 0 });
  const early = t.track("early", { w: 0 });
  const late = t.track("late", { w: 0 });
  const delayed = t.track("delayed", { w: 0 });
  const joined = t.track("joined", { w: 0 });
  const join = function* () {
    const task = yield* Tl.spawn(joined.to({ w: 30 }, 10, Easing.linear));
    yield* Tl.join(task);
    yield* joined.to({ w: 60 }, 10, Easing.linear);
  };
  yield* Tl.all(
    Tl.stagger(
      [st0.to({ w: 40 }, 10, Easing.linear), st1.to({ w: 40 }, 10, Easing.linear), st2.to({ w: 40 }, 10, Easing.linear)],
      5,
    ),
    Tl.sequence([seq.to({ w: 20 }, 5, Easing.linear), seq.to({ w: 40 }, 5, Easing.linear)], 3),
    Tl.loop(2, () => Tl.chain(loop.to({ w: 60 }, 5, Easing.linear), loop.to({ w: 0 }, 5, Easing.linear))),
    Tl.loopFor(20, () => Tl.chain(loopFor.to({ w: 60 }, 8, Easing.linear), loopFor.to({ w: 0 }, 8, Easing.linear))),
    Tl.every(4, 3, () => every.to({ w: 40 }, 8, Easing.linear)),
    Tl.chain(Tl.wait(10), Tl.waitUntil("early"), early.to({ w: 30 }, 10, Easing.linear)),
    Tl.chain(Tl.waitUntil("late"), late.to({ w: 30 }, 10, Easing.linear)),
    Tl.delay(5, delayed.to({ w: 30 }, 10, Easing.linear)),
    join(),
  );
};

function Verbs() {
  const tl = useTimeline<Shape>(scene, { markers: MARKERS });
  const row = (top: number, width: number) => (
    <View style={{ position: "absolute", left: 0, top, width, height: 6, backgroundColor: "#ffffff" }} />
  );
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {row(0, tl.st0.w())}
      {row(8, tl.st1.w())}
      {row(16, tl.st2.w())}
      {row(24, tl.seq.w())}
      {row(32, tl.loop.w())}
      {row(40, tl.loopFor.w())}
      {row(48, tl.every.w())}
      {row(56, tl.early.w())}
      {row(64, tl.late.w())}
      {row(72, tl.delayed.w())}
      {row(80, tl.joined.w())}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="verbs" width={320} height={96} fps={30} durationInFrames={40} component={Verbs} />);
