import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Easing,
  Sequence,
  Tl,
  makeTimeline,
  useCurrentFrame,
  useTimeline,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const SCENE = 60;
const ACCENTS = { sky: "#38bdf8", violet: "#a78bfa", pink: "#f472b6", mint: "#34d399", amber: "#fbbf24" };

const reel = makeTimeline(
  function* () {
    yield* Tl.chain(
      Tl.waitUntil("easing"),
      Tl.waitUntil("cards"),
      Tl.waitUntil("chain"),
      Tl.waitUntil("race"),
      Tl.waitUntil("loops"),
      Tl.waitUntil("colors"),
      Tl.waitUntil("end"),
    );
  },
  { markers: { easing: 60, cards: 120, chain: 180, race: 240, loops: 300, colors: 360, end: 420 } },
);

function Caption(props: { kicker: string; title: string; note: string; color: string }) {
  const tl = useTimeline<{ caption: { o: number; y: number } }>(function* (t) {
    const caption = t.track("caption", { o: 0, y: 30 });
    yield* caption.to({ o: 1, y: 0 }, 18, Easing.out(Easing.cubic));
  });
  return (
    <View style={{ position: "absolute", left: 120, top: 100, gap: 12, opacity: tl.caption.o(), transform: "translateY(" + tl.caption.y() + "px)" }}>
      <Text style={{ color: props.color, fontSize: 24, fontWeight: 700, letterSpacing: 6 }}>{props.kicker}</Text>
      <Text style={{ color: "#f8fafc", fontSize: 76, fontWeight: 700, letterSpacing: -1.5 }}>{props.title}</Text>
      <Text style={{ color: "#94a3b8", fontSize: 28 }}>{props.note}</Text>
    </View>
  );
}

function Title() {
  const tl = useTimeline<{ stage: { o: number }; word: { o: number; y: number }; sub: { o: number } }>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const word = t.track("word", { o: 0, y: 70 });
    const sub = t.track("sub", { o: 0 });
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.delay(4, word.to({ o: 1, y: 0 }, 30, Easing.out(Easing.cubic))),
      Tl.delay(16, sub.to({ o: 1 }, 20)),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o(), alignItems: "center", justifyContent: "center", gap: 26 }}>
      <Text style={{ color: ACCENTS.sky, fontSize: 26, fontWeight: 700, letterSpacing: 8 }}>SUPERMOTION · TIMELINE</Text>
      <Text style={{ color: "#f8fafc", fontSize: 170, fontWeight: 800, letterSpacing: -5, opacity: tl.word.o(), transform: "translateY(" + tl.word.y() + "px)" }}>Timeline</Text>
      <Text style={{ color: "#94a3b8", fontSize: 34, opacity: tl.sub.o() }}>Generators, verbs and markers, sampled at any frame</Text>
    </AbsoluteFill>
  );
}

type Mover = { x: number };

function Easings() {
  const tl = useTimeline<{ stage: { o: number }; linear: Mover; out: Mover; inOut: Mover }>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const linear = t.track("linear", { x: 0 });
    const out = t.track("out", { x: 0 });
    const inOut = t.track("inOut", { x: 0 });
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.delay(8, linear.to({ x: 1200 }, 40, Easing.linear)),
      Tl.delay(8, out.to({ x: 1200 }, 40)),
      Tl.delay(8, inOut.to({ x: 1200 }, 40, Easing.inOut(Easing.cubic))),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  const rows = [
    { key: "linear", label: "linear", color: ACCENTS.sky, top: 480 },
    { key: "out", label: "default: out cubic", color: ACCENTS.violet, top: 600 },
    { key: "inOut", label: "inOut cubic", color: ACCENTS.mint, top: 720 },
  ] as const;
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o() }}>
      <Caption kicker="TO(VALUES, FRAMES, EASING)" title="Tweens with easing" note="one track per row; each row starts 8 frames later" color={ACCENTS.sky} />
      {rows.map((row) => (
        <View key={row.key} style={{ position: "absolute", left: 120, top: row.top, flexDirection: "row", alignItems: "center", gap: 28 }}>
          <Text style={{ color: "#cbd5e1", fontSize: 26, width: 300 }}>{row.label}</Text>
          <View style={{ position: "absolute", left: 300, width: 56, height: 56, borderRadius: 28, backgroundColor: row.color, transform: "translateX(" + (row.key === "linear" ? tl.linear.x() : row.key === "out" ? tl.out.x() : tl.inOut.x()) + "px)" }} />
        </View>
      ))}
    </AbsoluteFill>
  );
}

const CARDS = [
  { name: "Tl.all", note: "runs its steps together" },
  { name: "Tl.delay", note: "waits, then runs its step" },
  { name: "Tl.stagger", note: "starts each step one gap after the last" },
];

function Cards() {
  const tl = useTimeline<Record<string, { o: number; y: number }>>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const cards = CARDS.map((card) => t.track(card.name, { o: 0, y: 60 }));
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.delay(4, Tl.stagger(cards.map((card) => card.to({ o: 1, y: 0 }, 22, Easing.out(Easing.cubic))), 5)),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o() }}>
      <Caption kicker="TL.ALL · TL.DELAY · TL.STAGGER" title="Parallel and staggered" note="each card is one track, started 5 frames after the last" color={ACCENTS.violet} />
      <View style={{ position: "absolute", left: 120, top: 480, flexDirection: "row", gap: 30 }}>
        {CARDS.map((card, index) => (
          <View key={card.name} style={{ width: 540, height: 320, borderRadius: 28, padding: 36, justifyContent: "space-between", backgroundColor: "#111a33", borderWidth: 1.5, borderColor: "#ffffff1f", opacity: tl[card.name].o(), transform: "translateY(" + tl[card.name].y() + "px)" }}>
            <View style={{ width: 56, height: 56, borderRadius: 18, backgroundColor: [ACCENTS.sky, ACCENTS.violet, ACCENTS.mint][index] }} />
            <View style={{ gap: 12 }}>
              <Text style={{ color: "#f8fafc", fontSize: 40, fontWeight: 700 }}>{card.name}</Text>
              <Text style={{ color: "#94a3b8", fontSize: 26 }}>{card.note}</Text>
            </View>
          </View>
        ))}
      </View>
    </AbsoluteFill>
  );
}

const PILLS = [0, 1, 2, 3, 4];

function Chain() {
  const tl = useTimeline<Record<string, { w: number }>>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const pills = PILLS.map((index) => t.track("pill" + index, { w: 0 }));
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.delay(4, Tl.sequence(pills.map((pill) => pill.to({ w: 1100 }, 8, Easing.out(Easing.cubic))), 2)),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o() }}>
      <Caption kicker="TL.CHAIN · TL.SEQUENCE" title="One after another" note="sequence(steps, gap): a 2 frame gap between the bars" color={ACCENTS.mint} />
      {PILLS.map((index) => (
        <View key={index} style={{ position: "absolute", left: 420, top: 520 + index * 96, width: tl["pill" + index].w(), height: 50, borderRadius: 25, backgroundColor: [ACCENTS.sky, ACCENTS.violet, ACCENTS.pink, ACCENTS.mint, ACCENTS.amber][index] }} />
      ))}
    </AbsoluteFill>
  );
}

type Runner = { x: number };

function Race() {
  const tl = useTimeline<{ stage: { o: number }; fast: Runner; slow: Runner; ghost: Runner; flash: { o: number } }>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const fast = t.track("fast", { x: 0 });
    const slow = t.track("slow", { x: 0 });
    const ghost = t.track("ghost", { x: 0 });
    const flash = t.track("flash", { o: 0 });
    const race = function* () {
      const background = yield* Tl.spawn(ghost.to({ x: 1200 }, 45, Easing.linear));
      yield* Tl.any(fast.to({ x: 1200 }, 30, Easing.linear), slow.to({ x: 1200 }, 70, Easing.linear));
      yield* Tl.cancel(background);
      yield* flash.to({ o: 1 }, 8);
    };
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.delay(10, race()),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  const lanes = [
    { key: "fast", label: "any: fastest lane", color: ACCENTS.amber, top: 480 },
    { key: "slow", label: "any: cancelled at the finish", color: ACCENTS.pink, top: 600 },
    { key: "ghost", label: "spawn: cancelled when the race ends", color: ACCENTS.violet, top: 720 },
  ] as const;
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o() }}>
      <Caption kicker="TL.ANY · TL.SPAWN · TL.CANCEL" title="The first finisher wins" note="the losing runners stop where the race ends" color={ACCENTS.amber} />
      {lanes.map((lane) => (
        <View key={lane.key} style={{ position: "absolute", left: 120, top: lane.top, width: 1680, height: 90 }}>
          <Text style={{ position: "absolute", left: 0, top: 0, color: "#cbd5e1", fontSize: 26 }}>{lane.label}</Text>
          <View style={{ position: "absolute", left: 300, top: 60, width: 1320, height: 2, backgroundColor: "#1e293b" }} />
          <View style={{ position: "absolute", left: 300 + tl[lane.key].x(), top: 44, width: 120, height: 34, borderRadius: 17, backgroundColor: lane.color }} />
        </View>
      ))}
      <Text style={{ position: "absolute", left: 120, top: 860, color: "#f8fafc", fontSize: 40, fontWeight: 700, opacity: tl.flash.o() }}>Winner: fastest lane</Text>
    </AbsoluteFill>
  );
}

function Loops() {
  const tl = useTimeline<{ stage: { o: number }; loop: Runner; cut: Runner; pulse: { s: number } }>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const loop = t.track("loop", { x: 0 });
    const cut = t.track("cut", { x: 0 });
    const pulse = t.track("pulse", { s: 1 });
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.loop(2, () => Tl.chain(loop.to({ x: 900 }, 10, Easing.inOut(Easing.cubic)), loop.to({ x: 0 }, 10, Easing.inOut(Easing.cubic)))),
      Tl.loopFor(20, () => Tl.chain(cut.to({ x: 900 }, 8, Easing.inOut(Easing.cubic)), cut.to({ x: 0 }, 8, Easing.inOut(Easing.cubic)))),
      Tl.every(4, 4, () => Tl.chain(pulse.to({ s: 1.8 }, 4, Easing.out(Easing.cubic)), pulse.to({ s: 1 }, 6))),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o() }}>
      <Caption kicker="TL.LOOP · TL.LOOPFOR · TL.EVERY" title="Repeats" note="two passes, a 20 frame window that cuts a pass, and retriggered pulses" color={ACCENTS.pink} />
      <Text style={{ position: "absolute", left: 120, top: 512, color: "#cbd5e1", fontSize: 26 }}>loop, 2 passes</Text>
      <View style={{ position: "absolute", left: 420, top: 500, width: 56, height: 56, borderRadius: 28, backgroundColor: ACCENTS.sky, transform: "translateX(" + tl.loop.x() + "px)" }} />
      <Text style={{ position: "absolute", left: 120, top: 632, color: "#cbd5e1", fontSize: 26 }}>loopFor, 20 frames</Text>
      <View style={{ position: "absolute", left: 420, top: 620, width: 56, height: 56, borderRadius: 28, backgroundColor: ACCENTS.violet, transform: "translateX(" + tl.cut.x() + "px)" }} />
      <Text style={{ position: "absolute", left: 120, top: 752, color: "#cbd5e1", fontSize: 26 }}>every(4, 4) pulses</Text>
      <View style={{ position: "absolute", left: 420, top: 740, width: 56, height: 56, borderRadius: 28, backgroundColor: ACCENTS.mint, transform: "scale(" + tl.pulse.s() + ")" }} />
    </AbsoluteFill>
  );
}

type ColorsShape = { stage: { o: number }; panel: { bg: string }; ball: Runner };

function Colors() {
  const tl = useTimeline<ColorsShape>(function* (t) {
    const stage = t.track("stage", { o: 0 });
    const panel = t.track("panel", { bg: "#0ea5e9" });
    const ball = t.track("ball", { x: 0 });
    yield* Tl.all(
      stage.to({ o: 1 }, 10),
      Tl.delay(4, panel.to({ bg: "#f472b6" }, 40)),
      Tl.delay(4, ball.to({ x: 1000 }, 40, Easing.inOut(Easing.cubic))),
      Tl.delay(SCENE - 10, stage.to({ o: 0 }, 10)),
    );
  });
  return (
    <AbsoluteFill style={{ opacity: tl.stage.o() }}>
      <Caption kicker="COLORS · ANIMATED()" title="Colors and native clocks" note="colors interpolate; the ball's animated('x') runs natively in the view" color={ACCENTS.amber} />
      <View style={{ position: "absolute", left: 420, top: 560, width: 1200, height: 320, borderRadius: 36, backgroundColor: tl.panel.bg() }} />
      <View style={{ position: "absolute", left: 420, top: 760, width: 80, height: 80, borderRadius: 40, backgroundColor: "#ffffff", translate: [tl.ball.animated("x"), 0] }} />
    </AbsoluteFill>
  );
}

function Reel() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020", backgroundImage: "linear-gradient(160deg, #0b1020 0%, #111a33 100%)" }}>
      <Sequence from={0} durationInFrames={SCENE}>
        <Title />
      </Sequence>
      <Sequence from={60} durationInFrames={SCENE}>
        <Easings />
      </Sequence>
      <Sequence from={120} durationInFrames={SCENE}>
        <Cards />
      </Sequence>
      <Sequence from={180} durationInFrames={SCENE}>
        <Chain />
      </Sequence>
      <Sequence from={240} durationInFrames={SCENE}>
        <Race />
      </Sequence>
      <Sequence from={300} durationInFrames={SCENE}>
        <Loops />
      </Sequence>
      <Sequence from={360} durationInFrames={SCENE}>
        <Colors />
      </Sequence>
      <View style={{ position: "absolute", left: 0, bottom: 0, width: (frame() / reel.duration) * WIDTH, height: 6, backgroundColor: ACCENTS.sky }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="timeline" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={reel.duration} component={Reel} />
));
