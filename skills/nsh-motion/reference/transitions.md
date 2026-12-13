# Transitions and camera

Transitions join the items of a series, and a camera moves layers across the frame. Both are plain TSX in `nsh-motion`, computed from the frame, so a frame renders the same at any painter count.

## Exports

| Export | Signature | Notes |
|---|---|---|
| `transitionSeries` | `transitionSeries(items: TransitionItem[]): JSX.Element[]` | Lays the items out, each entering over the one before through its `transition`. Call it inline in JSX. A spring timing uses the composition's `fps`, so an `--fps` override changes it. |
| `transitionSeriesDuration` | `transitionSeriesDuration(items: TransitionItem[], fps?: number): number` | Total frames of the series. A spring timing needs `fps`, so pass the composition's. |
| `linearTiming` | `linearTiming({ durationInFrames, easing? }): TransitionTiming` | A transition of fixed length; `easing` maps progress 0 to 1 onto eased progress. |
| `springTiming` | `springTiming({ config? }): TransitionTiming` | A transition as long as the spring takes to settle (threshold 0.001), at the composition's fps. Masks clamp the overshoot; sliding and pushing keep it. |
| `useTransitionProgress` | `useTransitionProgress(): () => number` | The eased progress of the transition the calling item is in: its entering transition while it comes in, its leaving one while it goes out, 1 while it sits between them. Read it in JSX. |
| `Camera` | `<Camera x? y? zoom? rotation? children />` | Holds the camera's state for its `CameraLayer`s. `x`, `y`, `rotation` are numbers or accessors; `zoom` is above 0. |
| `CameraLayer` | `<CameraLayer depth? children />` | Moves its children with the camera; `depth` 2 moves half as far as the camera, 1 moves with it. Default 1. |
| `cameraPath` | `cameraPath(keys: CameraKey[]): (frame: number) => CameraState` | Interpolates `x`, `y`, `zoom` and `rotation` between keys at their frames; a key's `easing` shapes the segment that starts at it. A channel a key leaves out keeps its value. |
| `shake` | `shake({ seed, amp, freq }): (frame: number) => { x: number; y: number }` | Seeded noise in points: `amp` is the reach, `freq` the noise steps per frame, `seed` an integer. |
| `KenBurns` | `<KenBurns from? to? durationInFrames? easing? children />` | Eases a camera from `from` to `to` over `durationInFrames`. The default is the length of the sequence or series item it sits in, or the composition's length with none around it. A `<Loop>` has no length of its own, so pass `durationInFrames` there. `to` zooms to 1.12 unless it sets `zoom`. |
| `Trail` | `<Trail layers? lag? children={() => JSX} />` | Draws `layers` copies of the content, each `lag` frames behind the last, fading. The content must read its frame inside its own component. |
| `MotionBlurTrail` | `<MotionBlurTrail samples? shutterAngle? children={() => JSX} />` | Draws `samples` copies spread over a shutter centred on the frame. The copy nearest the frame is drawn first at full opacity, and each farther copy is drawn over the ones before it at `1/(rank + 1)`, where `rank` counts outward from the frame. Same content rule as `Trail`. |

Types: `Transition`, `TransitionItem`, `TransitionType`, `TransitionDirection`, `TransitionStyle`, `TransitionTiming`, `LinearTiming`, `SpringTiming`, `CameraState`, `CameraValue`, `CameraProps`, `CameraLayerProps`, `CameraKey`, `ShakeOptions`, `KenBurnsProps`, `TrailProps`, `MotionBlurTrailProps`.

## Transition types

A transition belongs to the item it brings in: `transition: { type, durationInFrames | timing, direction?, color?, seed?, feather?, overlay? }`. The entering item moves, reveals or fades in; the leaving item does the opposite. The first item has no transition, and two transitions on one item may not overlap.

| `type` | Entering item | Leaving item |
|---|---|---|
| `fade`, `zoom`, `slide`, `wipe` | as before | as before |
| `push` | slides in from `direction` | slides out the other way and dims to 55% |
| `slide-fade` | slides in and fades in | slides out under the incoming scene, staying opaque |
| `blur` | fades in from a blur | blurs out under the incoming scene, staying opaque |
| `blur-slide` | slides in, blurred at the middle of its move | slides out, blurred the same way |
| `iris` | a circle grows from the centre | stays |
| `circle-reveal` | a feathered circle grows from the edge or corner of `direction` | stays |
| `clock-wipe` | a conic sweep runs clockwise from `direction` | stays |
| `blinds` | ten slats open from the side `direction` names | stays |
| `barn-door` | an opening grows from the centre line | the centre is cut out |
| `diagonal-wipe` | a soft edge sweeps from the corner `direction` names (default `top-left`) | stays |
| `flip` | turns in about the centre axis | turns away |
| `cube` | a cube face turns in | the cube face turns away |
| `none` | appears at once | disappears at once |
| `dip-to-color` | fades in from `color` (default `#000000`) | fades out to `color` |
| `glitch` | twelve bands jump sideways with their red and blue pulled apart, wrapping round the frame, and switch to the entering scene band by band (a shader); `seed` picks the pattern | the same, and each band goes once it has switched |
| `dissolve` | a grain-by-grain mix of the scene behind and its own (a shader) | each grain goes once the entering scene covers it |
| `ripple` | rings travel out from the centre while the two scenes mix (a shader) | ripples with it, and goes at the end |
| `swirl` | the entering scene turns out of a swirl over the scene behind (a shader) | turns into the swirl, and goes at the end |
| `burn` | an ember front burns from the top, showing the entering scene behind it (a shader) | burns away behind the front |
| `pixelate` | resolves from blocks after the midpoint (a shader) | breaks into blocks and goes at the midpoint |
| a function `(progress, entering) => ViewStyle` | its style | its style |

`direction` takes eight values, `left` by default: the edge the entering item comes from. `flip`, `cube`, `blinds` and `barn-door` take only `left`, `right`, `top` or `bottom`. `iris`, `blur`, `none`, `dip-to-color`, `glitch` and the shader types take no direction, and a direction on them throws. `color` is valid only on `dip-to-color`, and it takes `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb(r, g, b)` or `rgba(r, g, b, a)`. `seed` is valid only on `glitch`, and it is an integer. `feather` (0 by default, up to 1) softens the edge of `wipe` (left, right, top or bottom only), `clock-wipe`, `blinds` and `barn-door`: it is the width of the soft edge as a fraction of the wipe's travel, a full turn, a slat or half the frame; on any other type it throws. `overlay` is a component drawn over the cut while its transition runs.

## Snippets

Both ran as complete compositions at 1920x1080.

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, springTiming, transitionSeries, transitionSeriesDuration, useTransitionProgress, type TransitionItem } from "nsh-motion";

function Card(props: { title: string; color: string }) {
  const progress = useTransitionProgress();
  return (
    <AbsoluteFill style={{ backgroundColor: props.color, alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#ffffff", fontSize: 160, fontWeight: 700 }}>{props.title}</Text>
      <View style={{ position: "absolute", left: 0, bottom: 0, height: 12, width: progress() * 1920, backgroundColor: "#fde047" }} />
    </AbsoluteFill>
  );
}

const items: TransitionItem[] = [
  { durationInFrames: 45, component: () => <Card title="One" color="#1e3a8a" /> },
  { durationInFrames: 45, transition: { type: "iris", durationInFrames: 18 }, component: () => <Card title="Two" color="#be123c" /> },
  {
    durationInFrames: 45,
    transition: {
      type: "slide",
      timing: springTiming({ config: { stiffness: 400, damping: 40 } }),
      direction: "top-right",
      overlay: () => <View style={{ position: "absolute", left: 120, top: 120, width: 520, height: 16, backgroundColor: "#fde047" }} />,
    },
    component: () => <Card title="Three" color="#047857" />,
  },
];

mount(() => (
  <Composition
    id="snippet-transitions"
    width={1920}
    height={1080}
    fps={30}
    durationInFrames={transitionSeriesDuration(items, 30)}
    component={() => <AbsoluteFill style={{ backgroundColor: "#000000" }}>{transitionSeries(items)}</AbsoluteFill>}
  />
));
```

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Camera, CameraLayer, Composition, Trail, cameraPath, shake, useCurrentFrame } from "nsh-motion";

function Dot() {
  const frame = useCurrentFrame();
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: 80,
        height: 80,
        borderRadius: 40,
        backgroundColor: "#f472b6",
        transform: `translate(${200 + frame() * 12}px, 760px)`,
      }}
    />
  );
}

function Scene() {
  const frame = useCurrentFrame();
  const path = cameraPath([
    { frame: 0, x: 0, zoom: 1 },
    { frame: 90, x: 300, zoom: 1.4 },
  ]);
  const tremble = shake({ seed: 5, amp: 4, freq: 0.3 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      <Camera x={() => path(frame()).x + tremble(frame()).x} y={() => tremble(frame()).y} zoom={() => path(frame()).zoom}>
        <CameraLayer depth={2}>
          <View style={{ position: "absolute", left: 400, top: 120, width: 200, height: 200, backgroundColor: "#1e293b" }} />
        </CameraLayer>
        <CameraLayer depth={1}>
          <View style={{ position: "absolute", left: 700, top: 300, width: 240, height: 240, backgroundColor: "#38bdf8" }} />
        </CameraLayer>
      </Camera>
      <Trail layers={4} lag={2}>
        {() => <Dot />}
      </Trail>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="snippet-camera" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />
));
```

## Limits

- The shader types (`glitch` among them) draw each of the two items through a full-frame `ShaderEffect` only while the transition runs: two passes per frame then, none before or after. The item's subtree mounts again when the transition starts and when it ends.
- `blur` and `blur-slide` scale the layer up while it is blurred, by the blur's reach (three sigma), so its faded edge falls outside the frame: up to about 12% at the peak of the blur. The scale returns to 1 as the blur clears.
- `glitch` moves bands of the scene, so a scene with no edges or colour changes shows no glitch.
- `flip` and `cube` are perspective approximations of a flat frame: `flip` turns the leaving scene to edge-on at the middle and then the entering one out of it, and `cube` scales its face by depth; no face is rendered from its back.
- `barn-door` reveals the new scene through a growing opening; the two panels stay in place.
- `Trail` and `MotionBlurTrail` mount the content once per copy, so their cost grows with `layers` and `samples`.
- A `CameraLayer`'s children are placed in the frame; an opaque background on one layer hides the layers behind it. Only children inside a `CameraLayer` move with the camera.
- `KenBurns` and camera moves reveal the frame's edges unless the content is larger than the frame.
- A `springTiming` transition's length is measured at the composition's fps, so an `--fps` override can lengthen it past a neighbour, and that throws. `transitionSeriesDuration` throws without an fps.
- `MotionBlurTrail` stacks its copies with opacity rather than adding them, so where the copies overlap at a moving edge the weights are not an exact average. A static content is drawn exactly.
