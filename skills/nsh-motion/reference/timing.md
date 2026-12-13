# Timing

Lengths, speeds and frame ranges: `calculateMetadata`, the trim and speed of `<Sequence>`, the `seconds` and `ms` helpers, and the `--frames` and `--timeout` flags.

## Exports

| export | signature | notes |
|---|---|---|
| `seconds` | `(value: number, fps?: number) => number` | Frames in `value` seconds, rounded to a whole frame. Without `fps` it uses the frame rate of the composition whose body calls it. Throws on a negative or non-finite value, and when no composition is rendering and `fps` is missing. |
| `ms` | `(value: number, fps?: number) => number` | Frames in `value` milliseconds, rounded. Same rules as `seconds`. |

Outside a composition's body, such as a `<Composition>` prop or `calculateMetadata`, pass the frame rate: `seconds(12, 30)`. An explicit `fps` is used as given, so `--fps` does not change it.

## Composition metadata

```tsx
type MediaInfo = { duration: number; width: number; height: number; fps: number; hasAudio: boolean; hasVideo: boolean };
<Composition calculateMetadata={async ({ props, media }) => ({ durationInFrames, fps, width, height, props })} />
```

- `media(src)` probes a file the way `<Video>` and `<Audio>` read it: `src` is a path relative to the app, an absolute path or an `asset:/` URL. `duration` is in seconds.
- Each value it returns replaces the composition's own; the rest stay. `durationInFrames` and the sizes round to whole numbers and must be at least 1; `fps` must be positive.
- Props merge in order: `defaultProps`, then the renderer's `--props`, then the `props` it returns. `--fps` wins over a returned `fps`.
- The body mounts after the metadata resolves. Waiting does not move the video clock.
- A rejection, or a value that breaks the rules above, fails the render with `ERR_MOTION_METADATA` and the composition's id. `compositions` lists the resolved values.
- Each engine a render starts (the audio pre-pass and the frame pass) resolves it once; the render fails if the two disagree.

Limits: in the preview window `media()` has no renderer and rejects. The composition then shows the error in place of its frames, at its own size and frame rate. A timer never fires while the render waits for metadata, so `calculateMetadata` may await `media()` and promises that settle without a timer; otherwise the render fails with `ERR_MOTION_METADATA` once the wait passes `--timeout` (30 s by default).

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Composition, seconds } from "nsh-motion";

mount(() => (
  <Composition
    id="reel"
    width={1920}
    height={1080}
    fps={30}
    durationInFrames={360}
    defaultProps={{ clip: "assets/tone.wav" }}
    calculateMetadata={async ({ props, media }) => {
      const clip = await media(props.clip);
      return { durationInFrames: seconds(Math.min(15, Math.max(12, Math.ceil(clip.duration) + 9)), 30) };
    }}
    component={() => <AbsoluteFill />}
  />
));
```

## Sequence trim and speed

`<Sequence from durationInFrames trimBefore playbackRate premountFor postmountFor layout name>`:

- The sequence's own frame is `trimBefore + (parent frame − from) × playbackRate`. `useCurrentFrame()` inside it returns that frame, and `useAnimatedFrame()` follows it.
- `from` and `durationInFrames` count the enclosing frames, so a 2× sequence of 60 frames covers 60 frames of its parent and shows 120 of its own.
- Rates multiply: a 0.5× sequence inside a 2× one plays at 1×. `trimBefore` must be at least 0 and `playbackRate` above 0.
- An `<Audio>` or unmuted `<Video>` plays its sound at its own `playbackRate` times the sequence rate, pitch kept by default (set `preservePitch={false}` for tape speed). The product must be from 0.01 to 100, or the render throws; a `<Video>` at another speed needs `muted`.
- An `<Audio>` or unmuted `<Video>` inside a `trimBefore` sequence starts its sound where its picture starts: `trimBefore` frames into the clip, at a `<Video>`'s own `playbackRate`.
- `premountFor` mounts the children that many parent frames before `from`, and `postmountFor` keeps them that many after the end. Outside its range the sequence is transparent, and both `useCurrentFrame()` and `useAnimatedFrame()` hold at the first or last frame it shows, so a video or font can load ahead. A sequence with `durationInFrames` of 0 or less never mounts.
- `layout="none"` renders the children without the full-size absolute wrapper, so they take part in the parent's flex layout. With `premountFor` or `postmountFor` they keep a plain wrapper that carries the opacity.
- A child `<Sequence>` whose `from` lies below an enclosing `trimBefore` starts before the frames that sequence shows. A sound in it fails the render with `ERR_MOTION_ENGINE`; start the child at or after the trim.

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "nsh-motion";

function Counter() {
  const frame = useCurrentFrame();
  return <Text style={{ color: "#ffffff", fontSize: 96, marginLeft: 48, marginTop: 48 }}>{`local ${Math.floor(frame())}`}</Text>;
}

mount(() => (
  <Composition id="seq" width={640} height={360} fps={30} durationInFrames={150} component={() => (
    <AbsoluteFill>
      <Sequence from={10} trimBefore={30} playbackRate={2}>
        <Counter />
      </Sequence>
    </AbsoluteFill>
  )} />
));
```

At composition frame 20 the counter reads `local 50`: `30 + (20 − 10) × 2`.

## Frame ranges and timeouts

`--frames` takes both ends included:

| form | frames |
|---|---|
| `30-59` | frames 30 to 59 |
| `1.5s..4s` | from the frame at 1.5 s to the frame at 4 s, `round(seconds × fps)`, both included: 76 frames at 30 fps |
| `10%..50%` | from `round(10% × (last frame))` to `round(50% × (last frame))` |
| `90..` | frame 90 to the last frame |
| `..end` | the first frame to the last |

To stop before a frame, end the span at the frame before it: `1.5s..3.97s` at 30 fps ends at frame 119. A bound past the last frame fails the render, and so does a span that starts there. `A-B` takes whole frame numbers only, as it always did, and both ends of `A-B` are included. `--timeout SECONDS` sets how long a `delayRender` may hold a frame (30 by default) on `render`, `still` and `frames`.
