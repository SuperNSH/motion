# Lottie

Lottie (Bodymovin) JSON, played frame for frame on the composition clock. `<Lottie>` draws on one NSH `Canvas`: `tsx/lottie.tsx` normalises the JSON once, samples the keyframes for each frame and paints the shapes, text and images. The file is read by `kit/lottie.rs` (`lottie-load`). Import from `nsh-motion`.

## Exports

| Export | Signature | Purpose |
|---|---|---|
| `Lottie` | `(props: LottieProps) => JSX.Element` | Plays an animation from `src` (a file, read by the renderer) or `data` (a parsed JSON object, such as an import). Fills its parent unless `style` sets a box. |
| `useLottieInfo` | `(src: string) => () => LottieInfo \| null` | The file's size, frame rate, length and markers as an accessor: `null` until the renderer has read it. Read it in JSX. |
| `getLottieInfo` | `(data: LottieData) => LottieInfo` | The same numbers from a parsed object. Throws when the header is missing or the length is not positive. |

Props of `Lottie` (`LottieProps`): `src` or `data`, not both (`data` works in a live preview; `src` needs a render). `playbackRate` (default 1, above 0) scales time. `loop` (default `false`) wraps the segment. `direction`: `"forward"`, `"reverse"` or `"alternate"` (ping-pong with `loop`). `from` and `to` are Lottie frames, `to` exclusive; `segment` is `[from, to]` and cannot be combined with them. `resizeMode`: `"contain"` (default), `"cover"`, `"fill"` or `"none"`. `colors` maps a source fill colour as `"#rrggbb"` to a replacement CSS colour, for solid fills and strokes. `style` is a `ViewStyle`.

Types: `LottieData` (the parsed JSON), `LottieInfo` (`width`, `height`, `fps`, `frames`, `duration` in seconds, `markers`), `LottieMarker` (`name`, `frame` from the start, `durationInFrames`), `LottieDirection`, `LottieResizeMode`.

## Snippets

Run with `nsh-motion still`: a loop with a reverse direction and a recolour, from a JSON import.

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "nsh-motion";
import bounce from "./bounce.json";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie data={bounce} loop resizeMode="contain" colors={{ "#fa7317": "#22c55e" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bounce" width={640} height={360} fps={30} durationInFrames={200} component={Scene} />);
```

The length and markers of a file, for sizing a timeline or a label:

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, getLottieInfo } from "nsh-motion";
import bounce from "./bounce.json";

function Scene() {
  const info = getLottieInfo(bounce);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: info.frames, height: 10, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="info" width={640} height={360} fps={30} durationInFrames={2} component={Scene} />);
```

## What is drawn

- Shape layers: groups, rectangles (with roundness) and ellipses, both honouring their direction, stars and polygons, paths with animated vertices (also animated mask paths), solid and gradient (linear and radial) fills and strokes with caps, joins, miter limit and dashes. Trim paths: simultaneous trims each path by the same window, individually treats the paths as one length in order; both take an offset. Repeaters: `copies` counts the original, which is the first copy; each copy adds the offset, then its scale, rotation, position and opacity, and `m` sets the order the copies are drawn in. Rounded corners on straight-edged paths, merge (union of contours). Fill rule even-odd is honoured.
- Transforms: anchor, position (joint or split x and y, spatial bezier tangents), scale, rotation, skew, opacity, with each keyframe's bezier ease per component and hold keyframes. A segment's ease and spatial tangents come from its start keyframe (`o` and `i` for the ease, `to` and `ti` for the spatial path), as Bodymovin writes them. Parenting by layer index.
- Layers: null, solid, shape, precomposition (time remap, start time, stretch, size clip), image (embedded base64 data URIs and files beside the JSON, both with `src`), text (plain positioned text), audio (silent). In and out points, hidden layers, markers.
- Shapes in a group: a fill or stroke paints the shapes above it in the group, including any trim, rounded corners or merge placed after it. A repeater copies the shapes and fills above it.
- Masks: add, subtract, intersect and inverted. The add masks form one union, then the subtract and intersect masks clip in list order. Track mattes: the layer above a matte-flagged layer supplies its shape (alpha and inverted alpha); the matte's fill luminance chooses luma mattes.

## Limits

Each of these fails the render with the layer's name: expressions on any property (named by its property, and by its shape for shape properties), effects, layer styles, 3D layers with rotation or depth, blend modes other than normal, auto-orient, text animators, text on a path, text strokes, pucker, bloat, twist, zigzag, offset and wiggle modifiers, merge modes other than merge, star roundness, gradient highlights, masks with opacity other than 100, expansion or feather, and embedded image data URIs in `data` (with `src`, the kit writes them out and draws them, see above). A `.lottie` archive is refused: unzip it and pass the animation JSON.

Approximations: layer opacity multiplies each painted shape, so overlapping shapes in one layer show their overlap at higher opacity than a group would. Track mattes and masks are clips: exact for opaque solid shapes, a binary cut for partial alpha. Luma mattes switch at a fill luminance of 0.5, and gradient mattes count as their average luminance. Union of masks is a nonzero union of their contours. Text uses the font family name when the app has it and sans-serif otherwise, one glyph at a time, so kerning is lost. Rounded corners only apply to paths whose segments are straight. A trim, rounded corner or merge placed after a repeater does not reach the copies of a fill or stroke that sits above that repeater.

`src` is read by the renderer, so a live preview or player shows nothing for it: use `data` there. The embedded images of a `src` file are decoded to `.nsh-motion/lottie/<hash>.<ext>` under the app folder and drawn from there, so a render writes those files.
