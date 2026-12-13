# Animation

Easing curves, springs, keyframes, colour spaces, seeded noise and the motion components `<Animate>`, `<Stagger>` and `<Idle>`.
Every export is a pure function of its arguments: there is no clock and no state between frames, so a frame is the same at any painter count.
The demo reel `examples/features/animation.tsx` shows every export on screen (1920x1080, 30 fps, 14 s).

## Exports

| export | signature | notes |
|---|---|---|
| `Ease` | `{ quart, quint, expo, bounce, back(s?), elastic(bounciness?), steps(n) }`, each an easing `(progress) => number` | Also added to `Easing`. `quart`, `quint`, `expo` and `back` ease in, like `Easing.cubic`. `elastic` and `bounce` ease out and end with an overshoot or bounces. Use `Easing.out` and `Easing.inOut` for other directions. `back` defaults to `s` 1.70158, `elastic` to bounciness 1. `steps(n)` holds n equal levels. Bad arguments throw. |
| `springPresets` | `{ gentle, snappy, bouncy, stiff, wobbly }`, each a `SpringConfig` | Stiffness and damping, mass 1: gentle 120/20, snappy 300/30, bouncy 200/10, stiff 400/36, wobbly 180/12. |
| `spring` | `({ frame, fps, config?, from?, to?, durationInFrames?, delay?, velocity? }) => number` | `delay` is the frames the spring waits, at `from` until then. `velocity` is the starting speed in `to - from` per second of the spring's own time, so with `durationInFrames` the real-time speed is scaled by the stretch; 0 starts at rest. With `delay` 0 and `velocity` 0 the result is the same as before these options existed. |
| `measureSpring` | `({ fps, config?, threshold?, velocity? }) => number` | Frames until the spring stays within `threshold` of its target. `velocity` is taken as in `spring`. It does not include `delay`. |
| `keyframes` | `(frames: { at, value, easing? }[]) => (frame) => value` | `value` is a number, a number array, a colour string or a string with a unit (`"10px"`). Holds before the first and after the last keyframe. `at` must not decrease; two keyframes at one frame hold the later value. A keyframe's `easing` shapes the segment that starts at it. Mixing kinds throws, and colour strings and units are checked when `keyframes` is called, so a bad one fails with its keyframe's index. Array values must be finite. |
| `interpolateStyle` | `(input, inputRange, outputRange: string[], options?) => string` | Interpolates strings that share one unit, such as `"0px"` to `"300px"`. Mixed units throw. |
| `interpolateColors` | `(input, inputRange, colors: string[], options?) => string` | `options.space`: `"rgb"` (default, premultiplied, unchanged), `"oklab"`, `"oklch"` (hue along the shortest arc) or `"hsl"`. Each segment is blended on its own: a colour with no chroma or saturation (`transparent`, black, white, greys) takes the hue of the other end of its segment, so a white stop between red and blue does not pass through pink. |
| `blendColors` | `(from, to, t, space?) => string` | Two colours at `t`, clamped to 0 to 1. |
| `noise2D` | `(x, y, seed?) => number` | Seeded gradient noise, roughly -1 to 1, exactly 0 at whole points. Seeds are integers from 0 to 4294967295. |
| `noise3D` | `(x, y, z, seed?) => number` | The same in three dimensions. |
| `noise4D` | `(seed, x, y, z, w) => number` | The same in four dimensions, clamped to -1..1; `seed` is an integer or a string. Loop a 3D field by moving `w` along a circle. |
| `fbm` | `(x, y, { octaves?, lacunarity?, gain?, seed? }?) => number` | Octaves of `noise2D`, normalised to the same range. Each octave above the first has its own seed derived from `seed`, so neighbouring seeds do not share layers. Defaults: 4 octaves, lacunarity 2, gain 0.5. |
| `wiggle` | `(frame, { freq?, amp?, seed? }?) => number` | Seeded one-dimensional gradient noise from `-amp` to `amp`, sampled at `frame * freq` plus an irrational offset, so whole frames do not land on the noise lattice (`freq` 0.05 and `amp` 1 unless set). It is smooth and has no flat stretches. |
| `createRandom` | `(seed: string \| number) => Random` | `next()` in 0 to 1, `int(min, max)` inclusive, `pick(items)`, `shuffle(items)` (a copy), `gaussian(mean?, deviation?)`. The same seed gives the same sequence. |
| `animatePresets` | `readonly AnimatePreset[]` | The 21 preset names. |
| `<Animate>` | props below | Enters with `in` and leaves with `out`. |
| `<Stagger>` | `{ each: number; children }` | Delays each `<Animate>` under it by `each` frames more than the one before. |
| `<Idle>` | `{ kind: "pulse" \| "float" \| "spin" \| "shake"; period?; amount?; style?; children? }` | Loops forever from the frame; your `style.transform` comes first. Defaults: pulse 60 frames, 0.05 of scale; float 90 frames, 12 px; spin 120 frames, 360 degrees per period; shake 6 frames, 8 px. |
| `useBaked` | `(fn: (frame) => number, { from, to }) => AnimatedNode` | Samples `fn` at each whole frame from `from` to `to`, both included, and returns a native node. Call it inside a `<Composition>`. |

`Easing`, `interpolate`, `interpolateColors` and `stagger` from `nsh-motion` keep their existing behaviour; `interpolateColors` now takes `space`.

## `<Animate>`

| prop | default | notes |
|---|---|---|
| `in` | none | An enter preset. |
| `out` | none | An exit preset. It reaches its end on the last frame of the enclosing `<Sequence>`, or of the composition outside one, and starts `outFrames` frames before that frame. It throws inside `<Loop>`. |
| `inFrames`, `outFrames` | 15 | Frames the animation takes; above 0. |
| `delay` | 0 | Frames before the enter starts. |
| `distance` | 40 | Pixels travelled by the offset presets (`fade-up`, `slide-left`, `drop`, `roll` and the rest). |
| `stagger` | 0 | With an array of children, each child gets its own wrapper and starts `stagger` frames after the one before. |
| `easing` | enter `Easing.out(Easing.cubic)`, exit `Easing.cubic` | One curve for both directions. |
| `style` | none | Passed to the wrapping View. The preset's opacity, transform and filter apply on top: your `opacity` is multiplied by the preset's, and your `transform` and `filter` come first. |

Presets: `fade`, `fade-up`, `fade-down`, `fade-left`, `fade-right` (opacity with an offset); `slide-up`, `slide-down`, `slide-left`, `slide-right` (offset only); `zoom` (0.5 to 1), `zoom-out` (1.5 to 1), `pop` (overshoot), `blur` (20 px to 0), `flip-x` and `flip-y` (90 degrees about an axis, 1000 px perspective), `rotate`, `swing`, `drop` (bounces down), `expand` (grows across), `skew` and `roll`.

## Snippets

A list that enters with a stagger and leaves before its sequence ends (rendered at frames 40 and 84):

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Animate, Composition, Sequence, Stagger } from "nsh-motion";

const ROWS = ["Render", "Check", "Ship"];

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b0f1a" }}>
      <Sequence from={0} durationInFrames={90}>
        <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
          <Stagger each={6}>
            {ROWS.map((row) => (
              <Animate in="slide-right" out="fade" inFrames={18} outFrames={12} distance={80}>
                <Text style={{ color: "#e8eef8", fontSize: 48, marginTop: 16 }}>{row}</Text>
              </Animate>
            ))}
          </Stagger>
        </AbsoluteFill>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="list" width={640} height={360} fps={30} durationInFrames={90} component={Scene} />);
```

Curves and a loop (rendered at frame 30):

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Ease, Idle, spring, springPresets, useBaked, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  const travel = useBaked((local: number) => 300 * Ease.elastic(1)(Math.min(1, local / 45)), { from: 0, to: 60 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b0f1a" }}>
      <View style={{ position: "absolute", left: 60, top: 80, width: 60, height: 60, borderRadius: 30, backgroundColor: "#4ea8ff", translate: [travel, 0] }} />
      <View style={{ position: "absolute", left: 60, top: 200, width: 500 * spring({ frame: frame(), fps: 30, config: springPresets.bouncy, delay: 12, velocity: 3 }), height: 20, backgroundColor: "#ffb020" }} />
      <Idle kind="pulse" style={{ position: "absolute", left: 540, top: 60, width: 60, height: 60 }}>
        <View style={{ width: 60, height: 60, borderRadius: 30, backgroundColor: "#3ddc97" }} />
      </Idle>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="curves" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
```

## Limits

- `<Animate>` wraps its children in a View that takes their layout. Give `style` a size when the children are absolutely positioned.
- `<Stagger>` gives each `<Animate>` mounted under it the next slot, so delays follow mount order. An `<Animate>` with an array of children takes one slot for the whole group, and its children stagger inside it. An `<Animate>` that mounts later, such as one under `<If>`, takes a later slot, so keep staggered elements mounted from the first frame. Other elements take no slot and are not delayed.
- `<Sequence>` lays its children in a full-size absolute view, so put a flow layout inside an `AbsoluteFill`.
- `<Idle>` pivots a spin about its wrapper, which has no size of its own: give it `style` with a width and height.
- `useBaked` takes at most 20000 frames (about 11 minutes at 30 fps), since every painter samples the whole range, and `fn` must return finite numbers. The curve is linear between kept stops. Points within 1e-9 of their neighbours' line are dropped; at most 512 stops are kept, so a longer curve is approximated.
- NSH's layout lengths take numbers: `width: "24px"` is ignored. `translate` and `transform` take strings, so `interpolateStyle` output goes there.
- `spring` `velocity` is in `to - from` per second of the spring's own time; a spring with no damping never settles, and `measureSpring` throws for it.
- Seeds are integers from 0 to 4294967295. A fractional seed throws rather than repeating the values of another seed.
- `noise2D` and `noise3D` are not periodic. A seed's permutation is cached for the process, which keeps the result the same for each seed.
