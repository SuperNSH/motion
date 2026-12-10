---
name: nsh-motion
description: Makes, edits and renders videos, GIFs and motion graphics from code with nsh-motion, a headless renderer for TSX compositions. Use when asked to make, change or render a video, GIF or motion graphic, or to add captions, charts, transitions or music to one.
---

# nsh-motion

nsh-motion turns a TSX file into a video. Every frame is computed from its frame number alone, so the same file always gives the same pixels. It encodes MP4, MOV and WebM with ffmpeg, and writes PNG or JPEG stills and frame sequences. It has no GIF output: convert a frame sequence with ffmpeg (see the loop). Run `nsh-motion skill` to print this guide.

## The loop

Commands that encode need `ffmpeg` and `ffprobe` on PATH, or set the `FFMPEG` and `FFPROBE` environment variables.

1. Scaffold: `nsh-motion init my-video` writes `video.tsx`, `nsh.json`, `README.md` and `.gitignore` into `my-video/`. It refuses to replace existing files unless you pass `--force`.
2. Write the composition in `my-video/video.tsx`: one `mount(() => <Composition ... />)` per file.
3. Check that it registers: `nsh-motion compositions my-video/video.tsx` must print your id. If it prints only the file name, nothing is mounted. This command does not run components, so runtime errors appear in step 4.
4. Render 3 to 6 key stills: `mkdir -p my-video/out`, then `nsh-motion still my-video/video.tsx --frame 45 -o my-video/out/f45.png`. Use frame 0, the last frame (`durationInFrames - 1`) and a frame in each beat or transition. `--props '{"title":"Launch"}'` changes the content; `--scale 0.5` renders faster.
5. Look at every PNG (in Claude Code, read the file). Check that text is inside the margins, not cut off or overlapping, and that each beat is on screen when you expect. Fix the code and render the same frames again.
6. Render the video: `nsh-motion render my-video/video.tsx -o my-video/out/video.mp4`. Options that matter: `--codec hevc`; `--codec prores4444 -o out/x.mov` and `--codec vp9 -o out/x.webm` keep alpha when the background is transparent; `--crf 18 --hardware software` sets H.264 quality (VideoToolbox, the macOS default, ignores `--crf`); `--quiet` hides the progress line.
7. Inspect: `nsh-motion inspect my-video/out/video.mp4`. Check the frame count, fps, size, and `audio: yes` when the video should have sound.

For a GIF, render frames and convert them:

```sh
nsh-motion frames my-video/video.tsx -o my-video/out/frames --frames 0-29
ffmpeg -loglevel error -y -framerate 30 -i my-video/out/frames/frame-%05d.png -vf fps=15,scale=640:-1:flags=lanczos my-video/out/anim.gif
```

## Five rules

1. **The component runs once.** `useCurrentFrame()` returns an accessor, not a number. Call `frame()` inside JSX, or in a function that JSX calls. A `const f = frame()` at the top of a component is read once and never changes.
2. **Every frame is a pure function of its frame number.** Drive motion from `frame()`, `useAnimatedFrame()`, `spring()` and `interpolate()`. Timers, `requestAnimationFrame`, `Date`, `crypto` and counters that change on each call are not frame numbers. `Math.random` is seeded, but its values depend on call order: use `random("seed")`.
3. **Files are imported, not fetched.** `import photo from "./assets/photo.png"` for an image or a clip. `<Audio src="assets/tone.wav" />` is relative to the folder that holds `nsh.json`. A plain string in `<Img src="./photo.png" />` draws nothing and reports no error.
4. **Remote URLs are refused.** An `http://` or `https://` image fails with `ERR_RENDER_IMAGE_DECODE`; an audio URL fails with `ERR_MOTION_INVALID`. Download the file into the project first.
5. **Lengths are numbers in points.** The `width` and `height` of `<Composition>` are the frame size: 1920 by 1080 is full HD. `--scale 0.5` renders half the pixels without changing the layout. Percentages are strings, such as `"50%"`.

## Starter

Save this as `my-video/video.tsx` for a 5-second video at 30 fps. It is a complete file.

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, spring, stagger, useCurrentFrame, useVideoConfig } from "nsh-motion";

const ITEMS = ["Write the scene in TSX", "Render it headless", "Check it frame by frame"];

function Scene() {
  const frame = useCurrentFrame();
  const { fps, durationInFrames } = useVideoConfig();
  const title = () => spring({ frame: frame(), fps, config: { stiffness: 120, damping: 18 } });
  const width = () => interpolate(frame(), [0, durationInFrames - 1], [0, 1680], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d", padding: 120, justifyContent: "center", gap: 48 }}>
      <Text style={{ color: "#f8fafc", fontSize: 120, fontWeight: 700, opacity: Math.min(1, title()), translate: [0, (1 - title()) * 60] }}>Hello, Motion</Text>
      <View style={{ gap: 20 }}>
        {ITEMS.map((label, index) => {
          const enter = () => spring({ frame: frame() - 40 - stagger(index, 8), fps, config: { stiffness: 140, damping: 20 } });
          return <Text style={{ color: "#94a3b8", fontSize: 56, opacity: Math.min(1, enter()), translate: [(1 - enter()) * 40, 0] }}>{label}</Text>;
        })}
      </View>
      <View style={{ width: width(), height: 12, borderRadius: 6, backgroundColor: "#38bdf8" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={150} component={Scene} />);
```

## Cookbook

Each snippet was rendered with `nsh-motion still` inside a minimal composition. Put its imports at the top of your file and use the component inside a composition.

**Title that springs in.** Use `<Title text="Hello, Motion" />`.
```tsx
import { Text } from "nsh";
import { spring, useCurrentFrame, useVideoConfig } from "nsh-motion";

function Title(props: { text: string }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, config: { stiffness: 120, damping: 16 } });
  return <Text style={{ color: "#f8fafc", fontSize: 120, fontWeight: 700, opacity: Math.min(1, enter()), translate: [0, (1 - enter()) * 60] }}>{props.text}</Text>;
}
```

**Staggered list.** Use `<List />`. Each item starts 6 frames after the one before it.
```tsx
import { Text, View } from "nsh";
import { spring, stagger, useCurrentFrame, useVideoConfig } from "nsh-motion";

const ITEMS = ["Render", "Encode", "Inspect"];

function List() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  return (
    <View style={{ gap: 20 }}>
      {ITEMS.map((label, index) => {
        const enter = () => spring({ frame: frame() - stagger(index, 6), fps, config: { stiffness: 140, damping: 18 } });
        return (
          <View style={{ width: 720, height: 110, justifyContent: "center", paddingHorizontal: 40, borderRadius: 24, backgroundColor: "#0f172a", opacity: Math.min(1, enter()), translate: [(1 - enter()) * 80, 0] }}>
            <Text style={{ color: "#e2e8f0", fontSize: 44, fontWeight: 600 }}>{label}</Text>
          </View>
        );
      })}
    </View>
  );
}
```

**Scene changes.** Use `<Scenes />` in a composition with `durationInFrames={105}`. The slide runs over frames 30 to 44 and the fade over frames 60 to 74.
```tsx
import { Text } from "nsh";
import { AbsoluteFill, Sequence, transitionSeries } from "nsh-motion";

const slide = (color: string, label: string) => () => (
  <AbsoluteFill style={{ backgroundColor: color, justifyContent: "center", alignItems: "center" }}>
    <Text style={{ color: "#ffffff", fontSize: 140, fontWeight: 700 }}>{label}</Text>
  </AbsoluteFill>
);

function Scenes() {
  return (
    <Sequence>
      {transitionSeries([
        { durationInFrames: 45, component: slide("#1e3a8a", "One") },
        { durationInFrames: 45, transition: { type: "slide", durationInFrames: 15, direction: "left" }, component: slide("#7c2d12", "Two") },
        { durationInFrames: 45, transition: { type: "fade", durationInFrames: 15 }, component: slide("#14532d", "Three") },
      ])}
    </Sequence>
  );
}
```

**Number that counts up.** Use `<Counter to={1280} />`. It counts over the first 60 frames.
```tsx
import { Text } from "nsh";
import { interpolate, useCurrentFrame } from "nsh-motion";

function Counter(props: { to: number }) {
  const frame = useCurrentFrame();
  const value = () => Math.round(interpolate(frame(), [0, 60], [0, props.to], { extrapolateRight: "clamp" }));
  return <Text style={{ color: "#f8fafc", fontSize: 220, fontWeight: 700 }}>{String(value())}</Text>;
}
```

**Bar chart from an array.** Use `<BarChart />`. Each bar grows over the first 30 frames.
```tsx
import { View } from "nsh";
import { interpolate, useCurrentFrame } from "nsh-motion";

const DATA = [42, 67, 35, 80, 58];

function BarChart() {
  const frame = useCurrentFrame();
  const grow = () => interpolate(frame(), [0, 30], [0, 1], { extrapolateRight: "clamp" });
  const max = Math.max(...DATA);
  return (
    <View style={{ flexDirection: "row", alignItems: "flex-end", gap: 40, height: 600 }}>
      {DATA.map((value) => (
        <View style={{ width: 120, height: (value / max) * 600 * grow(), borderRadius: 16, backgroundColor: "#38bdf8" }} />
      ))}
    </View>
  );
}
```

**Line that draws itself.** Use `<DrawnLine />`. The dash is 2000 points, longer than the path, and its offset moves from 2000 to 0 over frames 0 to 60: blank at frame 0, whole at frame 60.
```tsx
import { Canvas } from "nsh";
import { interpolate, useCurrentFrame } from "nsh-motion";

function DrawnLine() {
  const frame = useCurrentFrame();
  const progress = () => interpolate(frame(), [0, 60], [0, 1], { extrapolateRight: "clamp" });
  return (
    <Canvas
      style={{ width: 1200, height: 500 }}
      draw={(cx, { width, height }) => {
        cx.strokeStyle = "#38bdf8"; cx.lineWidth = 14; cx.lineCap = "round";
        cx.setLineDash([2000, 2000]);
        cx.lineDashOffset = 2000 * (1 - progress());
        cx.beginPath();
        cx.moveTo(0, height); cx.lineTo(width * 0.4, height * 0.3); cx.lineTo(width, height * 0.6);
        cx.stroke();
      }}
    />
  );
}
```

**Image with a slow zoom.** Use `<SlowZoom />`. `scale` takes an `[x, y]` pair.
```tsx
import orb from "./assets/orb.png";
import { Img, interpolate, useCurrentFrame } from "nsh-motion";

function SlowZoom() {
  const frame = useCurrentFrame();
  const zoom = () => interpolate(frame(), [0, 149], [1, 1.12], { extrapolateRight: "clamp" });
  return <Img src={orb} style={{ width: 720, height: 720, borderRadius: 40, scale: [zoom(), zoom()] }} />;
}
```

**Background music and a sound effect.** Use `<Soundtrack />`, with the files in `assets/`. `from` is a frame number. Check that `inspect` reports `audio: yes`.
```tsx
import { Text, View } from "nsh";
import { Audio } from "nsh-motion";

function Soundtrack() {
  return (
    <View style={{ alignItems: "center", gap: 24 }}>
      <Text style={{ color: "#f8fafc", fontSize: 72, fontWeight: 700 }}>Sound on</Text>
      <Audio src="assets/tone.wav" volume={0.3} />
      <Audio src="assets/tone.wav" from={30} volume={0.8} />
    </View>
  );
}
```

**Video clip with a caption.** Use `<ClipWithCaption />`. The clip is imported. A `<Video>` without a `style` fills its parent.
```tsx
import clip from "./assets/clip.mp4";
import { Text, View } from "nsh";
import { Video } from "nsh-motion";

function ClipWithCaption() {
  return (
    <View style={{ width: 1920, height: 1080 }}>
      <Video src={clip} />
      <View style={{ position: "absolute", left: 96, right: 96, bottom: 96, padding: 32, borderRadius: 20, backgroundColor: "#000000b3" }}>
        <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 600 }}>A caption over the clip</Text>
      </View>
    </View>
  );
}
```

**Transparent overlay for a video editor.** Use `<LowerThird name="Ada Lovelace" role="Analyst" />` in a scene mounted with `background="transparent"`. Render with `--codec prores4444 -o out/overlay.mov`; `inspect` then reports a pixel format with alpha (`yuva444p12le`).
```tsx
import { Text, View } from "nsh";
import { Easing, interpolate, useCurrentFrame } from "nsh-motion";

function LowerThird(props: { name: string; role: string }) {
  const frame = useCurrentFrame();
  const enter = () => interpolate(frame(), [0, 18], [0, 1], { extrapolateRight: "clamp", easing: Easing.out(Easing.cubic) });
  return (
    <View style={{ position: "absolute", left: 96, bottom: 120, padding: 32, gap: 8, borderRadius: 16, backgroundColor: "#0b1220e6", opacity: enter(), translate: [(1 - enter()) * -40, 0] }}>
      <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 700 }}>{props.name}</Text>
      <Text style={{ color: "#cbd5e1", fontSize: 36 }}>{props.role}</Text>
    </View>
  );
}
```

**Vertical 9:16.** Mount the composition with `width={1080} height={1920}` and keep text at least 96 points from the sides and 250 points from the top and bottom.

**Driving the content with --props.** The whole file. `--props` merges over `defaultProps`: `nsh-motion still my-video/video.tsx --frame 30 --props '{"title":"Launch day","color":"#f472b6"}' -o out/props.png`.
```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, useCurrentFrame } from "nsh-motion";

function Scene(props: { title: string; color: string }) {
  const frame = useCurrentFrame();
  const width = () => interpolate(frame(), [0, 60], [0, 1600], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d", justifyContent: "center", padding: 120, gap: 40 }}>
      <Text style={{ color: props.color, fontSize: 110, fontWeight: 700 }}>{props.title}</Text>
      <View style={{ width: width(), height: 16, borderRadius: 8, backgroundColor: props.color }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} defaultProps={{ title: "Default", color: "#38bdf8" }} />);
```

## API

Import these from `"nsh-motion"`. Types, which are not listed: `CompositionProps`, `StillProps`, `SequenceProps`, `LoopProps`, `FreezeProps`, `SeriesItem`, `AbsoluteFillProps`, `AudioProps`, `VideoProps`, `ImgProps`, `VideoConfig`, `FrameInfo`, `AnimatedNode`, `InterpolateOptions`, `Extrapolate`, `SpringConfig`, `SpringOptions`, `MeasureSpringOptions`, `Transition`, `TransitionItem`, `TransitionDirection`, `TransitionStyle`.

| Export | Signature | Notes |
|---|---|---|
| `Composition` | `<Composition id width height fps durationInFrames component defaultProps? seed? background? motionBlur? />` | Registers one video inside `mount()`. `background` defaults to `"#000000"`; `"transparent"` keeps alpha. |
| `Still` | `<Still id width height component />` | A one-frame composition at 30 fps. |
| `Sequence` | `<Sequence from? durationInFrames? name? children />` | Mounts children only inside its frame range. `children` may be `(frame) => JSX`. |
| `Loop` | `<Loop durationInFrames times? children />` | Plays children `times` passes; the local frame wraps. No `<Audio>` inside. |
| `Freeze` | `<Freeze frame children />` | Children see `frame` at every frame. |
| `AbsoluteFill` | `<AbsoluteFill style? children />` | A layer covering the whole frame. |
| `series` | `series(items: SeriesItem[]): JSX.Element[]` | Items `{ durationInFrames, offset?, component }` run end to end. Call it inline in JSX. |
| `transitionSeries` | `transitionSeries(items: TransitionItem[]): JSX.Element[]` | As `series`; an item may set `transition: { type, durationInFrames, direction?, easing? }`. |
| `transitionSeriesDuration` | `(items: TransitionItem[]) => number` | Total frames of a transition series. |
| `useCurrentFrame` | `() => () => number` | The frame, local to the nearest `Sequence`. Call the result in JSX. |
| `useAnimatedFrame` | `() => AnimatedNode` | The frame as a native value for `opacity`, `translate` and similar styles. |
| `useVideoConfig` | `() => { width, height, fps, durationInFrames }` | Size, rate and length of the selected composition. |
| `delayRender` | `(label?: string) => number` | Holds the frame until `continueRender(handle)`. Fails after 30 s. |
| `continueRender` | `(handle: number) => void` | Releases one `delayRender` handle. |
| `Audio` | `<Audio src from? trimStart? trimEnd? volume? />` | Registers a sound and renders nothing. `trimStart` and `trimEnd` are seconds; `volume` is 0 to 1. |
| `Video` | `<Video src style? trimStart? trimEnd? playbackRate? volume? muted? resizeMode? />` | The frame of an imported video at the composition's time, with its sound. Sound needs `playbackRate={1}` and no `<Loop>`. |
| `Img` | `<Img src style? />` | An image. `src` is an imported file. |
| `Easing` | `linear, quad, cubic, sin, exp, circle, bezier(x1, y1, x2, y2), in(e), out(e), inOut(e)` | Curves: functions from progress 0 to 1. |
| `interpolate` | `(input, inputRange, outputRange, options?) => number` | Maps a value across ranges. Options: `easing`, `extrapolateLeft`, `extrapolateRight` (`extend`, `clamp`, `identity`). |
| `interpolateColors` | `(input, inputRange, colors: string[], options?) => string` | Blends CSS colors; returns `rgba(...)`. |
| `measureSpring` | `({ fps, config?, threshold? }) => number` | The frame at which a spring settles. |
| `noise` | `(x: number, seed?: number) => number` | Smooth noise from -1 to 1. |
| `random` | `(seed: string \| number) => number` | A repeatable value from 0 to 1 for a seed. |
| `spring` | `({ frame, fps, config?, from?, to?, durationInFrames? }) => number` | Damped spring from 0 to 1. `config`: `mass` 1, `stiffness` 100, `damping` 10, `overshootClamping`. |
| `stagger` | `(index: number, step?: number) => number` | `index * step`; `step` defaults to 1. |

## If you know Remotion

| Topic | In nsh-motion |
|---|---|
| Frame | `useCurrentFrame()` returns an accessor. Read it as `frame()` in JSX. |
| Sequences | `series()` and `transitionSeries()` are functions called inline, not tags. |
| Elements | `View` and `Text` from `nsh` instead of `div` and `span`. Lowercase tags fail to bundle. |
| Styles and units | A `style` object, and `class` for Tailwind classes. No CSS files. Numbers are points; a string is for percentages. |
| Video and audio | `trimStart` and `trimEnd` are seconds. `<Audio>` renders nothing and registers a clip, with `from` in frames. |
| Composition | Adds `background`, `motionBlur` and `seed`. Props come from `defaultProps` and `--props`. |

These do not exist in nsh-motion: `staticFile()`, `<Series>`, `<TransitionSeries>`, `<OffthreadVideo>`, `<Gif>`, `<Lottie>`, `getInputProps()`, `calculateMetadata`, `div`, `span` and `className`. Use an import, `defaultProps` with `--props`, `<Video>` or PNG frames. The player is `nsh-motion/player`.

## Errors

| Message (code) | Cause | Fix |
|---|---|---|
| `ERR_MOTION_COMPOSITION: the bundle registered no <Composition>` | Nothing is mounted. | Call `mount(() => <Composition ... />)`. |
| `ERR_MOTION_COMPOSITION: two compositions registered the id` | Two `<Composition>` elements share an `id`. | Give each one its own id. |
| `ERR_MOTION_COMPOSITION: no composition` | `--composition` names an id that is not registered. The message lists the ids. | Use a listed id. |
| `ERR_MOTION_BUNDLE:` with `Unexpected token` or `lowercase tag` | A TSX syntax error, or an HTML tag such as `<div>`. The message shows the line. | Fix that line; use `View`, `Text` or `Img`. |
| `ERR_MOTION_ENGINE: the app failed: Error:` | A component threw while a frame rendered, such as `Loop: durationInFrames must be a positive integer`. `compositions` does not run components; `still` and `render` do. | Fix the throw. |
| `ERR_RENDER_IMAGE_DECODE:` with `http(s) images are not supported` | A remote image. | Download it and import it. |
| `ERR_MOTION_INVALID:` with `is a URL` | A remote audio source. | Download it and use a local file. |
| `ERR_MOTION_IO: reading audio` | The `<Audio src>` path is wrong. It is relative to the folder with `nsh.json`. | Fix the path. |
| `ERR_MOTION_IO: finding` with `App.tsx` | A folder was passed, and it has no `App.tsx` or `nsh.json` entry. | Pass `my-video/video.tsx`. |
| `ERR_MEDIA_IO: create` | The output folder does not exist. | `mkdir -p` the folder. |
| `ERR_MOTION_INVALID: --props` | `--props` is not one JSON object. | Pass one JSON object in single quotes. |
| `ERR_MEDIA_FFMPEG_NOT_FOUND` | ffmpeg is not on PATH. | Install ffmpeg or set `FFMPEG`. |
| `ERR_MOTION_DELAY_RENDER` | A `delayRender` handle stayed open for 30 s. | Call `continueRender(handle)`. |

## Layout and design

- Keep content at least 96 points from every edge of a 1920 by 1080 frame (a padded `AbsoluteFill`). In a 1080 by 1920 frame, keep text 250 points from the top and bottom, where phone interface covers it.
- Body text at 1920 by 1080 is 36 points or more, captions at least 28, titles 96 or more. Hold text at least 2 seconds, plus about 0.3 seconds per word.
- Enter with `spring()` (damping 16 to 20) or `Easing.out(Easing.cubic)`. Leave faster than you entered. Do not use linear motion for anything visible.
- Move one thing at a time. A list can stagger, but do not start the title, the list and a chart in the same 10 frames.
- Check every still for clipped text and boxes that are too small. Give long text a width and `numberOfLines`, or shorten it.
- Use light text on a dark background, or the reverse, with a contrast of at least 4.5 to 1. Hold each scene at least 1.5 seconds; transitions take 12 to 20 frames.
