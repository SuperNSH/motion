# TSX API

A composition is a normal NSH TSX module: import `mount` from `nsh`, mount one `<Composition>`, and
render it with `nsh-motion render video.tsx -o out.mp4`.

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, View, interpolate, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d" }}>
      <Text style={{ color: "#f8fafc", fontSize: 96 }}>{`frame ${frame()}`}</Text>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: interpolate(frame(), [0, 149], [0, 900], { extrapolateRight: "clamp" }),
          width: 8,
          height: 1080,
          backgroundColor: "#38bdf8",
        }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={150} component={Scene} />);
```

## Components

| export | props | behaviour |
|---|---|---|
| `<Composition>` | `id: string`, `width: number`, `height: number`, `fps: number`, `durationInFrames: number`, `component: (props) => JSX`, `defaultProps?: object`, `seed?: number` | Registers the composition when it mounts and renders `component` only while the driver has selected this `id`. `defaultProps` are merged under the renderer's props (`nsh-motion render --props`, `Driver::set_props`), which win. `seed` reseeds `Math.random`; the last composition with a seed wins. |
| `<Sequence>` | `from?: number` (default 0), `durationInFrames?: number`, `name?: string` | Mounts its children only while the composition's frame is in `from..from + durationInFrames`. Components inside it see the rebased frame when they call `useCurrentFrame()`; JSX children are evaluated in the parent's scope, so an inline expression still reads the parent frame (same as Remotion). |
| `<AbsoluteFill>` | `style?: ViewStyle` | A view covering the whole composition, for stacking layers. |
| `<Audio>` | `src: string`, `from?: number`, `trimStart?: number`, `trimEnd?: number`, `volume?: number` | Registers one clip for the encoder and renders nothing. `from` is a composition frame shifted by enclosing sequences; `trimStart`/`trimEnd` are seconds in the source; `volume` is `0..1`. `src` is a path relative to the app directory (the entry's nearest `nsh.json` directory), an `asset:/…` URI, or an imported asset. `trimStart`/`trimEnd` must be finite and not negative, `trimEnd` after `trimStart`, and `volume` finite in `0..1`; a clip that fails is an `ERR_MOTION_COMPOSITION` error at registration. |
| `<Img>` | `src: string`, `style?: ViewStyle` | NSH's `Image` with the same props; `src` may be an imported image asset. |

`<Composition>` must be mounted: `mount(() => <Composition … />)`. A JSX value that is never mounted
registers nothing.

## Hooks

**Read the frame only inside JSX expressions.** NSH calls components untracked: a value read once at
the top of a component never re-renders. `useCurrentFrame()` therefore returns an accessor, not a
number; call it where the value is used.

```tsx
function Card() {
  const frame = useCurrentFrame();          // stable accessor
  return <Text>{`frame ${frame()}`}</Text>; // called in an expression, so it tracks
}
```

| hook | returns |
|---|---|
| `useCurrentFrame()` | `() => number`: the frame relative to the nearest `<Sequence>`, else the composition frame. A component inside a sequence gets the rebased frame by calling the hook in its own body; an inline expression in a parent's JSX is the parent's frame. |
| `useVideoConfig()` | `{ width, height, fps, durationInFrames }` of the selected composition. |

`<Sequence>` mounts its subtree only inside its range and changes the frame context for
components, but not for expressions the parent already evaluated. The two forms differ:

```tsx
function Caption() {
  const frame = useCurrentFrame();
  return <Text>{`local ${frame()}`}</Text>; // rebased: 0 at sequence frame 0
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <Sequence from={30} durationInFrames={10}>
      <Caption />
      <Text>{`composition ${frame()}`}</Text> {/* parent scope: 30, not 0 */}
    </Sequence>
  );
}
```

That is the same rule as Remotion: children are values built by the parent before `<Sequence>`
renders, so only a component that reads the hook itself sees the local frame.

## Timing helpers

All are pure functions of their arguments: no clock, no global state.

| export | signature | notes |
|---|---|---|
| `interpolate` | `(input, inputRange, outputRange, options?) => number` | Remotion-compatible segments. Defaults `extrapolateLeft`/`extrapolateRight` to `"extend"`; `"clamp"` and `"identity"` are supported. Input and range values must be finite, ranges the same length and strictly increasing. |
| `Easing` | `linear`, `quad`, `cubic`, `sin`, `exp`, `circle`, `bezier(x1,y1,x2,y2)`, `in(e)`, `out(e)`, `inOut(e)` | Each takes a progress in `0..1`. `bezier` solves with fixed iteration counts; `x1` and `x2` must be in `0..1` (the solver inverts a monotone x) and the `y`s finite. |
| `spring` | `({ frame, fps, config?, from?, to?, durationInFrames? }) => number` | Closed-form damped spring. Defaults: mass 1, stiffness 100, damping 10. `durationInFrames` scales time to the spring's settle time and reaches `to` exactly from that frame on; `config.overshootClamping` holds the peak at `to`. Non-finite frame/fps/from/to/duration/configuration values throw. |
| `stagger` | `(index, step = 1) => number` | `index * step`, for delayed entrances. |
| `random` | `(seed: string \| number) => number` | FNV-1a/mulberry32 draw in `0..1`; independent of `Math.random`. |
| `noise` | `(x, seed = 0) => number` | Smooth 1-D value noise in `-1..1`. |
| `delayRender` | `(label?: string) => number` | Holds the driver's ready gate until `continueRender(handle)`. The default timeout is 30 s and fails the render with the open labels. A wait that only a timer can release advances the video clock to that timer; `continueRender` from a `requestAnimationFrame` callback also works. |
| `continueRender` | `(handle: number) => void` | Releases one handle. |

Types are exported for every prop and option: `CompositionProps`, `SequenceProps`, `AudioProps`,
`ImgProps`, `AbsoluteFillProps`, `VideoConfig`, `FrameInfo`, `InterpolateOptions`, `Extrapolate`,
`SpringConfig`, `SpringOptions`.

## Determinism

- `Math.random` is replaced by a seeded xorshift32 before the bundle runs; `<Composition seed>`
  reseeds it. `Date.now()` starts at `2023-11-14T22:13:20Z` (`1700000000000`) and follows the manual
  video clock, and locale/time zone are pinned to `en-US`/`UTC`.
- A frame must be a function of the frame index. Imperative JS state that advances per rAF (`n += 1`)
  is not frame-pure and will differ from a re-render at a different frame.
- Reading `useCurrentFrame()` outside a JSX expression silently freezes at frame 0.
- Texture and layout depend only on the bundled Inter faces; system fonts are not used.
- The painter count never changes pixels. The same input produces byte-identical frames at any
  `--concurrency`.
- `performance.now()` and `Date.now()` follow the video clock. A `delayRender` released by a timer
  advances that clock to the timer (the gate is app time; later frames stay exactly one frame apart); a
  release that waits on real work shifts it by the real wait; the renderer's preload hook never moves it.
  Avoid timers whose firing frame matters when a gate may hold the frame.

## Rust API

The binary is a thin layer over the library:

```rust
use nsh_motion::{RenderJob, render};

let mut job = RenderJob::new("video.tsx", "out.mp4");
job.frames = Some(nsh_motion::FrameRange::new(0, 59)?);
let summary = render(&job, |progress| eprintln!("{}/{}", progress.done(), progress.total))?;
```

- `RenderJob`: `entry`, `composition`, `output`, `codec`, `crf`, `bitrate`, `hardware`, `frames`,
  `concurrency`, `scale`, `props`, `frame_hashes`.
- `RenderSummary`: `frames`, `painted`, `deduped`, `elapsed`, `fps`, `output`.
- `StillJob` / `render_still`, `FramesJob` / `render_frames`, `compositions`.
- `Driver` and `compile` are the lower-level pieces: one `LocalEngine` on a manual clock, stepped
  in order, returning the mount batches each frame. `Driver::set_props` overrides the composition's
  defaults, `Driver::set_ready_hook` holds frames while real work loads (it never moves the clock), and
  `DriverOptions { track_animations: false }` leaves the animation graph to the caller, which then calls
  `report_finished` with its own `Animator`'s finished list.

`render` returns `nsh_motion::Error`, whose `code()` is a stable `ERR_MOTION_*` (or the inner
`ERR_MEDIA_*` / `ERR_RENDER_*`).