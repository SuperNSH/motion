# Timeline

A generator timeline: one function describes tracks and their tweens, and every frame is read from the
result. The generator runs once, in simulated time, when the timeline is made; a read at any frame is a
binary search, so reading backwards and forwards gives the same values. Use it when a scene is a chain of
tweens that overlap, wait for each other or race, which per-value helpers make awkward.

## API

| export | signature | notes |
|---|---|---|
| `makeTimeline` | `<S>(fn: (t: TimelineBuilder<S>) => TimelineStep<unknown>, options?: TimelineOptions): Timeline<S>` | Runs `fn` once, outside any component. Use it for `durationInFrames` at module level. |
| `useTimeline` | `<S>(fn, options?): TimelineView<S>` | The same timeline as an accessor view: `tl.box.x()` reads the local frame in a JSX expression. Call it in a component body. |
| `Tl` | `{ wait, waitUntil, delay, chain, sequence, stagger, all, any, loop, loopFor, every, spawn, join, cancel }` | The verbs. Each returns a step to `yield*` inside `fn`. |
| `Timeline` | `{ duration: number; tracks; at(track, prop, frame): value }` | What `makeTimeline` returns. `duration` is the frame the last task finishes. |
| `TimelineView` | `{ duration: number } & { [track]: { [prop]: () => value; animated(prop): AnimatedNode } }` | What `useTimeline` returns. |
| `TimelineBuilder` | `{ track(name, initial): TimelineTrack }` | The `t` argument of `fn`. `initial` is an object of property values, such as `{ x: 0 }`. |
| `TimelineTrack` | `{ name; to(values, frames, easing?): TimelineStep }` | `to` tweens any subset of the track's properties. Default easing is `Easing.out(Easing.cubic)`. |
| `TimelineStep` | `Iterable<command, R, unknown>` | The result of a tween or a verb. `R` is the value `yield*` gives back (a task for `Tl.spawn`). |
| `TimelineTask` | `{ id: number }` | A spawned task, from `Tl.spawn`; pass it to `Tl.join` or `Tl.cancel`. |
| `TimelineOptions` | `{ markers?: Record<string, number> }` | Named frames for `Tl.waitUntil`. |
| `TimelineShape` | `Record<track, Record<prop, number \| string>>` | Pass one as the type argument to get typed reads. Without it, reads are typed as `number \| string`. |
| `TimelineValue`, `TimelineEase` | `number \| string`, `(progress: number) => number` | A property is a finite number or a CSS color; an easing takes progress in `0..1` and returns a finite number. |
| `TimelineTrackView` | `{ [prop]: () => value } & { animated(prop): AnimatedNode }` | One track of a `TimelineView`. |

### Verbs

| verb | meaning |
|---|---|
| `Tl.wait(frames)` | Waits. |
| `Tl.waitUntil(marker)` | Waits until a named frame of `markers`; a marker already past continues at once. |
| `Tl.delay(frames, step)` | Waits, then runs `step`. |
| `Tl.sequence(steps, gap?)` | Runs the steps one after another with `gap` frames between them. |
| `Tl.chain(...steps)` | `sequence` with no gap. |
| `Tl.stagger(steps, step)` | Starts step `i` at `i * step`, all running together; ends when the last one ends. |
| `Tl.all(...steps)` | Runs the steps together; ends when the last one ends. |
| `Tl.any(...steps)` | Runs the steps together; the first to finish ends the verb, and the others are cancelled at that frame. |
| `Tl.loop(times, body)` | Runs `body()` `times` times back to back. |
| `Tl.loopFor(frames, body)` | Runs `body()` back to back until `frames` have passed; a pass still running then is cut there. |
| `Tl.every(frames, count, body)` | Starts `count` passes of `body()`, each `frames` after the last; they overlap. |
| `Tl.spawn(step)` | Starts `step` at this frame, in code order, and returns a `TimelineTask`. It runs up to its first wait, tween or join before the caller continues. |
| `Tl.join(task)` | Waits until the task finishes (at once if it already has). |
| `Tl.cancel(task)` | Stops the task and every task it spawned at this frame, including tasks spawned by a task that had already finished. |

## Rules

- `to(values, frames)` takes whole frames, 0 or more, and sets every named property over those frames.
  A zero-frame tween sets the value on its frame.
- A later tween on the same property truncates the earlier one at its start frame; the earlier one holds where it
  was cut. A tween that starts on the same frame as an earlier one replaces it, and the one written later in code
  order wins, spawned tasks included.
- A cancelled tween holds the value it reached. Cancelling cuts only the tweens its own task wrote; a later tween on the same property keeps its frames. `any` cancels its losers the same way.
- A step that takes no time (a zero-frame tween, `Tl.wait(0)`, or a `Tl.waitUntil` on the current frame or a past
  one) continues at once. Inside `fn`, write `yield*` before each step; a bare `yield` of a step throws.
- `loop`, `loopFor` and `every` take a function that returns a step, because a generator object runs once.
  A pass of `loopFor` that takes no time throws, since it would never reach the window's end.
- `animated(prop)` (inside a composition) samples the property on every whole frame and interpolates
  linearly between them, so it is exact at whole frames and approximate between them. Colors have no animated value;
  read them with `tl.box.bg()`.
- A frame may run at most 100,000 steps without time passing, which is a loop with no wait or tween on each pass. A timeline is at most 1,000,000 frames long.
- Cancelling does not run `finally` blocks in the generator. Errors thrown by the generator propagate
  with their own line.
- Frames are whole numbers. `at` and `useCurrentFrame()` may be fractional under motion blur; `at` interpolates.

## Snippets

Ran as a composition: `nsh-motion compositions` lists `demo` at 50 frames.

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, makeTimeline, useTimeline } from "nsh-motion";

type Shape = { box: { x: number; opacity: number; bg: string } };

const DURATION = makeTimeline<Shape>(function* (t) {
  const box = t.track("box", { x: 0, opacity: 0, bg: "#38bdf8" });
  yield* Tl.all(box.to({ x: 600 }, 30, Easing.out(Easing.cubic)), Tl.delay(10, box.to({ opacity: 1 }, 15)));
  yield* box.to({ bg: "#f472b6" }, 20);
}).duration;

function Demo() {
  const tl = useTimeline<Shape>(function* (t) {
    const box = t.track("box", { x: 0, opacity: 0, bg: "#38bdf8" });
    yield* Tl.all(box.to({ x: 600 }, 30, Easing.out(Easing.cubic)), Tl.delay(10, box.to({ opacity: 1 }, 15)));
    yield* box.to({ bg: "#f472b6" }, 20);
  });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <View style={{ position: "absolute", left: 200, top: 400, width: 200, height: 200, borderRadius: 40, transform: "translateX(" + tl.box.x() + "px)", opacity: tl.box.opacity(), backgroundColor: tl.box.bg() }} />
      <Text style={{ position: "absolute", left: 200, top: 200, color: "#f8fafc", fontSize: 64 }}>{"frame " + DURATION}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="demo" width={1920} height={1080} fps={30} durationInFrames={DURATION} component={Demo} />);
```

Ran as a composition: the race is decided at frame 35 (the bar finishes, the ghost is cut at width 300), and the
loop then eases the bar from 400 to 100 over 10 frames.

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Tl, makeTimeline, useTimeline, type TimelineBuilder } from "nsh-motion";

type Shape = { bar: { width: number }; ghost: { width: number } };

const race = function* (t: TimelineBuilder<Shape>) {
  const bar = t.track("bar", { width: 0 });
  const ghost = t.track("ghost", { width: 0 });
  yield* Tl.waitUntil("go");
  yield* Tl.any(bar.to({ width: 400 }, 20, Easing.linear), ghost.to({ width: 900 }, 60, Easing.linear));
  yield* Tl.loop(2, () => Tl.chain(bar.to({ width: 100 }, 10), bar.to({ width: 400 }, 10)));
};
const MARKERS = { go: 15 };
const DURATION = makeTimeline<Shape>(race, { markers: MARKERS }).duration;

function Bars() {
  const tl = useTimeline<Shape>(race, { markers: MARKERS });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <View style={{ position: "absolute", left: 200, top: 300, width: tl.bar.width(), height: 80, backgroundColor: "#a78bfa" }} />
      <View style={{ position: "absolute", left: 200, top: 500, width: tl.ghost.width(), height: 80, backgroundColor: "#34d399" }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="reel" width={1920} height={1080} fps={30} durationInFrames={DURATION} component={Bars} />
));
```

The example reel, `examples/features/timeline.tsx`, is 14 seconds long and places each scene with a marker of
one master timeline, whose `duration` is the composition's `durationInFrames`.
