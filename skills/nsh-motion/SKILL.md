---
name: nsh-motion
description: Makes, edits and renders launch, promo and explainer videos, social videos, animated charts, intros, lower thirds, captions or subtitles, GIFs and motion graphics from TSX with nsh-motion, a Remotion-style renderer, including vertical 9:16 clips for Reels, TikTok and Shorts. Use when asked for any of these, or when a project has a video.tsx that imports nsh-motion.
---

# nsh-motion

nsh-motion turns a TSX file into a video. Every frame is computed from its frame number alone, so the same file always gives the same pixels. It writes MP4, MOV, WebM and GIF video, and PNG or JPEG stills and frame sequences. Run `nsh-motion skill` to print this guide.

## The loop

A plain render (MP4 or MOV) needs no ffmpeg. GIF, `inspect`, `<Video>` and Opus audio need `ffmpeg` and `ffprobe` on PATH, or set `FFMPEG` and `FFPROBE`. The audio analysis hooks and components (`useAudioData`, `useBeats`, `Spectrum`, `BeatPulse` and the rest) need `ffmpeg` too.

1. Scaffold: `nsh-motion init my-video` writes `video.tsx`, `nsh.json`, `README.md` and `.gitignore` into `my-video/`. It refuses to replace existing files unless you pass `--force`. Pick a starting point with `--template NAME` (`nsh-motion init --list` prints the 20 names with their lengths), a frame with `--format 16:9|9:16|1:1`, and an art style with `--style NAME` (one of the ten `STYLE_IDS`).
2. Write the composition in `my-video/video.tsx`: one `mount(() => <Composition ... />)` per file.
3. Check that it registers: `nsh-motion compositions my-video/video.tsx` must print your id. If it prints only the file name, nothing is mounted. This command does not run components, so runtime errors appear in step 4.
4. Render 3 to 6 key stills. Run `mkdir -p my-video/out`, then `nsh-motion still my-video/video.tsx --frame 45 -o my-video/out/f45.png`. Always include frame 0, the last frame (`durationInFrames - 1`) and a frame in each beat or transition. `--props '{"title":"Launch"}'` changes the content; `--scale 0.5` renders faster.
5. Look at every PNG (in Claude Code, read the file), the last frame included. Check that text is inside the margins, not cut off or overlapping, and that each beat shows when you expect. Fix the code and render the same frames again. `console.log` output goes to stderr during a render.
6. Render: run `mkdir -p my-video/out` first, since a render does not create folders. Then `nsh-motion render my-video/video.tsx -o my-video/out/video.mp4`. Other options: `--codec hevc`; `--codec prores4444 -o out/x.mov` and `--codec vp9 -o out/x.webm` keep alpha when the background is transparent; `--crf 18 --hardware software` sets H.264 quality (VideoToolbox, the macOS default, ignores `--crf`); `--quiet` hides the progress line.
   For a GIF, use `nsh-motion render my-video/video.tsx -o my-video/out/anim.gif --scale 0.5`. `--scale 0.5` or `0.25` keeps it small. A GIF plays at 50 fps at most; `--fps 50` lowers the rate, and the frame count stays, so the length changes.
7. Inspect: `nsh-motion inspect my-video/out/video.mp4`. Check the frame count, fps, size, and `audio: yes` when the video should have sound.

## Five rules

1. **The component runs once.** `useCurrentFrame()` returns an accessor, not a number. Call `frame()` inside JSX, or in a function that JSX calls. A `const f = frame()` at the top of a component is read once and never changes.
2. **Every frame is a pure function of its frame number.** Drive motion from `frame()`, `useAnimatedFrame()`, `spring()` and `interpolate()`. Timers, `requestAnimationFrame`, `Date`, `crypto` and counters that change on each call are not frame numbers. `Math.random` is seeded, but its values depend on call order: use `random("seed")`.
3. **Files are imported, not fetched.** `import photo from "./assets/photo.png"` for an image or a clip. `<Audio src="assets/tone.wav" />` is relative to the folder that holds `nsh.json`. A plain string in `<Img src="./photo.png" />` draws nothing; the render prints a warning and continues.
4. **Remote URLs need `--allow-network`.** Without it an `http://` or `https://` source fails with `remote media needs --allow-network: <url>`. With it, each URL downloads once into `.nsh-motion/cache` (see `reference/fonts.md`). Importing the file is the portable choice.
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
**Scene changes.** Use `<Scenes />` in a composition whose `durationInFrames` is `transitionSeriesDuration(items)` (105 here). Overlaps shorten the total, and a longer composition shows the background after the last item, with no error. The series needs no `<Sequence>` wrapper. The slide runs over frames 30 to 44 and the fade over frames 60 to 74.
```tsx
import { Text } from "nsh";
import { AbsoluteFill, transitionSeries } from "nsh-motion";

const slide = (color: string, label: string) => () => (
  <AbsoluteFill style={{ backgroundColor: color, justifyContent: "center", alignItems: "center" }}>
    <Text style={{ color: "#ffffff", fontSize: 140, fontWeight: 700 }}>{label}</Text>
  </AbsoluteFill>
);

function Scenes() {
  return (
    <AbsoluteFill>
      {transitionSeries([
        { durationInFrames: 45, component: slide("#1e3a8a", "One") },
        { durationInFrames: 45, transition: { type: "slide", durationInFrames: 15, direction: "left" }, component: slide("#7c2d12", "Two") },
        { durationInFrames: 45, transition: { type: "fade", durationInFrames: 15 }, component: slide("#14532d", "Three") },
      ])}
    </AbsoluteFill>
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
**Background music that loops and fades, and a sound effect.** Use `<Soundtrack />`, with the files in `assets/`. `from` is a frame number. Check that `inspect` reports `audio: yes`.
```tsx
import { Text, View } from "nsh";
import { Audio, interpolate, useVideoConfig } from "nsh-motion";

function Soundtrack() {
  const { durationInFrames: end } = useVideoConfig();
  const music = (frame: number) => interpolate(frame, [0, 30, end - 30, end - 1], [0, 0.3, 0.3, 0]);
  return (
    <View style={{ alignItems: "center", gap: 24 }}>
      <Text style={{ color: "#f8fafc", fontSize: 72, fontWeight: 700 }}>Sound on</Text>
      <Audio src="assets/tone.wav" loop volume={music} />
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

**Bar chart from an array, driven by --props.** The whole file. `--props @data.json` takes a JSON object, so the array sits under a key: `{"bars":[{"label":"Mon","v":42},{"label":"Tue","v":67}]}`. Run `nsh-motion still my-video/video.tsx --props @data.json --frame 30 -o out/chart.png`.
```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, useCurrentFrame } from "nsh-motion";

function Chart(props: { bars: { label: string; v: number }[] }) {
  const frame = useCurrentFrame();
  const grow = () => interpolate(frame(), [0, 30], [0, 1], { extrapolateRight: "clamp" });
  const max = Math.max(...props.bars.map((bar) => bar.v));
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d", justifyContent: "center", alignItems: "center" }}>
      <View style={{ flexDirection: "row", alignItems: "flex-end", gap: 40, height: 600 }}>
        {props.bars.map((bar) => (
          <View style={{ alignItems: "center", gap: 12 }}>
            <View style={{ width: 120, height: (bar.v / max) * 600 * grow(), borderRadius: 16, backgroundColor: "#38bdf8" }} />
            <Text style={{ color: "#ffffff", fontSize: 36 }}>{bar.label}</Text>
          </View>
        ))}
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={60} component={Chart} defaultProps={{ bars: [{ label: "Mon", v: 1 }] }} />);
```
**Captions.** The whole file. `parseSrt` and `parseVtt` read subtitle text into words, cues separated by a blank line; `captionPages` groups them. A subtitle file cannot be imported, so paste its text.
```tsx
import { mount } from "nsh";
import { AbsoluteFill, Captions, Composition, parseSrt } from "nsh-motion";

const WORDS = parseSrt(`1
00:00:00,500 --> 00:00:02,000
Every word lights up

2
00:00:02,200 --> 00:00:04,000
in time with the voice`);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <Captions words={WORDS} maxWords={4} activeStyle={{ color: "#f472b6" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={150} component={Scene} />);
```

## API

Import these from `"nsh-motion"`. This table is the core. More features have their own pages: run
`nsh-motion skill <page>` with `animation`, `timeline`, `timing`, `video`, `data`, `transitions`, `morph`, `captions`, `text`, `tex`, `shapes`, `effects`, `lottie`, `three`, `geo`, `fonts`, `audio`, `voice`, `charts`, `code`, `blocks`, `templates`, `output`, `studio`, `review`, `styles`, `story`, `spec`, `craft-motion`, `storyboard`, `genre-launch`, `genre-explainer`, `genre-data`, `genre-vertical`, `genre-three`.

Types: `CompositionProps`, `MetadataInput`, `MetadataResult`, `StillProps`, `SequenceProps`, `LoopProps`, `FreezeProps`, `SeriesItem`, `AbsoluteFillProps`, `AudioProps`, `VideoProps`, `ImgProps`, `VideoConfig`, `FrameInfo`, `AnimatedNode`, `StyleProp`, `InterpolateOptions`, `EasingFn`, `Extrapolate`, `SpringConfig`, `SpringOptions`, `MeasureSpringOptions`, `Transition`, `TransitionItem`, `TransitionDirection`, `TransitionStyle`, `TransitionType`, `TransitionTiming`, `LinearTiming`, `SpringTiming`, `CaptionWord`, `CaptionCue`, `CaptionMetadata`, `CaptionPage`, `CaptionsProps`, `CaptionMode`, `CaptionPreset`, `CaptionPlacement`, `CaptionWordState`, `ChunkCaptionsOptions`, `AnimatedImageProps`, `VideoSource`, `MediaInfo`, `SoundProps`, `VoiceDuck`, `LoopVolumeCurveBehavior`, `StyleId`, `StylePreset`, `MotionTheme`, `StylePalette`, `StyleStatus`, `StyleTypography`, `StyleScale`, `StyleSurface`, `StyleMotion`, `StyleCut`, `CubicBezier`, `StyleBackground`, `StyleBackgroundKind`, `StyleCaption`, `StyleRegister`, `CaptionTheme`, `CustomChartPalette`, `ThemeProviderProps`.

| Export | Signature | Notes |
|---|---|---|
| `Composition` | `<Composition id width height fps durationInFrames component defaultProps? seed? background? motionBlur? audio? />` | Registers one video inside `mount()`. `background` defaults to `"#000000"`; `"transparent"` keeps alpha. `audio={{ loudness }}` normalizes the mix to that LUFS (ffmpeg only). |
| `Still` | `<Still id width height component />` | A one-frame composition at 30 fps. |
| `Sequence` | `<Sequence from? durationInFrames? name? children />` | Mounts children only inside its frame range. `children` may be `(frame) => JSX`. |
| `Loop` | `<Loop durationInFrames times? layout? children />` | Plays children `times` passes; the local frame wraps. `layout="none"` keeps the children in the parent's flow instead of an absolute fill. |
| `Freeze` | `<Freeze frame children />` | Children see `frame` at every frame. |
| `AbsoluteFill` | `<AbsoluteFill style? children />` | A layer covering the whole frame. |
| `series` | `series(items: SeriesItem[]): JSX.Element[]` | Items `{ durationInFrames, offset?, layout?, component }` run end to end; `layout` is passed to each item's `<Sequence>`. Call it inline in JSX. |
| `transitionSeries` | `transitionSeries(items: TransitionItem[]): JSX.Element[]` | As `series`; an item may set `transition: { type, durationInFrames \| timing, direction?, overlay? }`. |
| `transitionSeriesDuration` | `(items: TransitionItem[], fps?: number) => number` | Total frames of a transition series; `fps` is needed for a spring timing. |
| `linearTiming` | `linearTiming({ durationInFrames, easing? }): TransitionTiming` | A transition of fixed length. |
| `springTiming` | `springTiming({ config? }): TransitionTiming` | A transition whose length is the spring's settle time. |
| `useTransitionProgress` | `() => () => number` | The eased progress of the transition the calling item is in. Call the result in JSX. |
| `useCurrentFrame` | `() => () => number` | The frame, local to the nearest `Sequence`. Call the result in JSX. |
| `useAnimatedFrame` | `() => AnimatedNode` | The frame as a native value for `opacity`, `translate` and similar styles. |
| `useVideoConfig` | `() => { width, height, fps, durationInFrames }` | Size, rate and length of the selected composition. |
| `delayRender` | `(label?: string) => number` | Holds the frame until `continueRender(handle)`. Fails after 30 s. |
| `continueRender` | `(handle: number) => void` | Releases one `delayRender` handle. |
| `cancelRender` | `(message: string) => void` | Ends the render with `message` as its error. |
| `kitCall` | `(name: string, args?: object) => Promise<T>` | Asks the renderer for something native. Prefer the hook of the feature that uses it. |
| `useKit` | `(name: string, args: object, fallback: T) => () => T` | `kitCall` as an accessor: the frame that asked already has the answer. |
| `Audio` | `<Audio src from? trimStart? trimEnd? volume? loop? />` | Registers a sound and renders nothing. `trimStart` and `trimEnd` are seconds; `volume` is 0 to 4, or a function of the clip's own frame. Fades, `pan`, `playbackRate`, `pitch`, filters, voice ducking and the `nsh-motion audio` checks are in the audio reference. `loop` repeats it until its sequence or the composition ends. |
| `Video` | `<Video src style? trimStart? trimEnd? playbackRate? volume? muted? loop? reverse? freezeAt? resizeMode? />` | The frame of a video at the composition's time, with its sound. `playbackRate` may be a function of the frame; `loop` repeats the span, `reverse` plays it backwards, `freezeAt` holds the picture. The sound follows a constant `playbackRate` times the enclosing `<Sequence>` rates (the product 0.01 to 100; another product throws unless `muted`) and plays once per loop pass; `muted`, `reverse` and `freezeAt` silence it, and a `playbackRate` function needs `muted`. See the video and audio references. |
| `AnimatedImage` | `<AnimatedImage src style? loop? ... />` | Plays a `.gif`, `.webp` or `.apng` file with its frame delays, muted. |
| `useMediaInfo` | `(src: string) => () => MediaInfo \| null` | A file's length and streams. |
| `Img` | `<Img src style? />` | An image. `src` is an imported file. |
| `Easing` | `linear, quad, cubic, sin, exp, circle, bezier(x1, y1, x2, y2), in(e), out(e), inOut(e)` | Curves: functions from progress 0 to 1. `Ease` adds `quart, quint, expo, bounce, back, elastic, steps`. |
| `interpolate` | `(input, inputRange, outputRange, options?) => number` | Maps a value across ranges. Options: `easing` (one function or one per segment), `extrapolateLeft`, `extrapolateRight` (`extend`, `clamp`, `identity`, `wrap`), `posterize` (steps). |
| `interpolateColors` | `(input, inputRange, colors: string[], options?) => string` | Blends CSS colors; returns `rgba(...)`. `options.space`: `rgb` (default), `oklab`, `oklch` or `hsl`. |
| `measureSpring` | `({ fps, config?, threshold?, velocity? }) => number` | The frame at which a spring settles. |
| `noise` | `(x: number, seed?: number) => number` | Smooth noise from -1 to 1. |
| Motion helpers | `<Animate>`, `<Stagger>`, `<Idle>`, `keyframes`, `interpolateStyle`, `blendColors`, `noise2D`, `noise3D`, `fbm`, `wiggle`, `createRandom`, `useBaked`, `animatePresets`, `Ease` | see `reference/animation.md`. Motion presets, keyframes, colour spaces, seeded noise and baked curves. |
| `springPresets` | `{ gentle, snappy, bouncy, stiff, wobbly }` | Spring configs for the `config` of `spring` and `measureSpring`. |
| `random` | `(seed: string \| number) => number` | A repeatable value from 0 to 1 for a seed. |
| `spring` | `({ frame, fps, config?, from?, to?, durationInFrames?, delay?, velocity?, reverse?, durationRestThreshold? }) => number` | Damped spring from 0 to 1, optionally delayed, reversed or started with a velocity. `config`: `mass` 1, `stiffness` 100, `damping` 10, `overshootClamping`. |
| `stagger` | `(index: number, step?: number) => number` | `index * step`; `step` defaults to 1. |
| Morph | `<MagicMove>`, `<TextMorph>`, `<CrossMorph>`, `<Flip>`, `<CountFlip>`, `<Ticker>`, `<Marker>`, `<ZoomTo>`, `<FocusBox>`, `<Scrolly>`, `<Parallax>`, `<LogoGrid>`, `<DeviceShowcase>` | Shared-element and text morphs, card flips, split-flap counters, camera pushes, focus boxes, scrolls and hand-drawn marks. Props, defaults and limits: see `reference/morph.md`. |
| Text and shapes | `<AnimatedText>`, `<FitText>`, `<RollingText>`, `<TextPath>`, `<Code>`, `<Terminal>`, `<Rect>`, `<Path>` | see `reference/text.md`, `reference/code.md` and `reference/shapes.md`. |
| 3D | `<Scene3D>`, `<Mesh>`, `<Group3D>`, `<Light>`, `<Surface3D>`, `<Line3D>`, `<Text3D>`, `materials`, `orbit`, `turntable`, `projectToScreen` | Lit 3D scenes, models (glTF) and extruded text. See `reference/three.md`. |
| Lottie | `<Lottie>`, `getLottieInfo`, `useLottieInfo` | Plays Lottie JSON on the composition clock. See `reference/lottie.md`. |
| Maths | `<Tex>`, `<TexWrite>`, `<TexMorph>`, `texLayout` | TeX formulas, written on or morphed. See `reference/tex.md`. |
| Maps and diagrams | `<WorldMap>`, `<Globe>`, `<MapRoute>`, `<MapPin>`, `<MapZoom>`, `<FlowChart>`, `<OrgChart>`, `<MindMap>`, `<Sankey>`, `<NetworkGraph>`, `<Gantt>`, `<VennDiagram>`, `<Pyramid>`, `<CycleDiagram>`, `<Isometric>` | See `reference/geo.md`. |
| Voice-over | `<Narration>`, `<NarrationScene>`, `useScene`, `narrationWords` | Scenes timed by a voice track from `nsh-motion voice`. See `reference/voice.md`. |
| Fonts | `loadFont`, `useFont`, `loadFontFile` | Fonts by name, from `fonts/`, the machine or Google Fonts. See `reference/fonts.md`. |
| `Captions` | `<Captions words mode? preset? stylePreset? placement? safeArea? maxLines? maxWords? maxGapMs? offsetMs? style? wordStyle? activeStyle? spokenStyle? upcomingStyle? renderWord? />` | Shows caption pages. `mode`: `page` (default), `word`, `highlight`, `karaoke`, `reveal`, `pop`, `pill`; `preset`: `bold` (default), `clean`, `news`, `neon`, `tiktok`. Counts time from its `Sequence`. See `reference/captions.md`. |
| `captionPages` | `(words: CaptionWord[], options?: { maxWords?, maxGapMs?, maxEm? }) => CaptionPage[]` | Groups words into pages: 4 words and a 600 ms gap by default. |
| `parseSrt` | `(text: string) => CaptionWord[]` | Reads SRT cues into words `{ text, startMs, endMs }`. |
| `parseVtt` | `(text: string) => CaptionWord[]` | Reads WebVTT; the first line must be `WEBVTT`. Inline times are exact. |
| `chunkCaptions` | `(words: CaptionWord[], options?: { maxChars?, maxMs?, gapMs? }) => CaptionCue[]` | Groups words into cues: 42 characters, 4000 ms and an 800 ms gap by default. |
| `serializeSrt` | `(cues: CaptionCue[]) => string` | Writes SRT text. |
| `serializeVtt` | `(cues: CaptionCue[]) => string` | Writes WebVTT text. |
| `captionsFromWhisper` | `(json: unknown) => CaptionWord[]` | Reads Whisper JSON word or segment times, in seconds. |
| `captionsFromOpenAi` | `(json: unknown) => CaptionWord[]` | Reads an OpenAI transcription `verbose_json` with `words`, or its segments. |
| `captionsFromElevenLabs` | `(json: unknown) => CaptionWord[]` | Reads ElevenLabs speech-to-text words; spacing and audio events are dropped. |
| `ThemeProvider` | `<ThemeProvider theme={id \| preset}>` | Gives every block, chart, map, diagram and caption below it one art style. Explicit `theme` props still win. See `reference/styles.md`. |
| `useTheme` | `() => StylePreset` | The nearest provider's style; `editorial-folio` without one. Read it in the component body. |
| `stylePresets` | `Record<StyleId, StylePreset>` | The ten art styles: palette, type, surfaces, motion, background and captions. |
| `STYLE_IDS` | `readonly StyleId[]` | The style ids, in `stylePresets` order. |
| `DEFAULT_STYLE_ID` | `"editorial-folio"` | What `useTheme` and `styleSchema` fall back to. |
| `resolveStyle` | `(idOrPreset) => StylePreset` | Looks up an id, or checks a custom preset's colors. Throws on an unknown id. |
| `styleSchema` | `(options?: { default?, description? }) => SchemaType<StyleId>` | A `schema` field so Studio and `--props` pick the style. |
| `toBlockTheme` | `(style) => BlockTheme` | A style as a block `theme`. |
| `toChartTheme` | `(style) => CustomChartPalette` | A style as a chart `theme`. |
| `toGeoTheme` | `(style) => GeoTheme` | A style as a map or diagram `theme`. |
| `toCaptionTheme` | `(style) => CaptionTheme` | A style's caption look, sized at its `h2`. |
| `contrastRatio` | `(a: string, b: string) => number` | The WCAG contrast of two `#rrggbb` colours, 1 to 21. |
| `readableInk` | `(background: string, style) => string` | A text colour from the style that reads on `background` at 4.5:1, or black or white when none does. Use it for text on a status or accent colour. |

## If you know Remotion

| Topic | In nsh-motion |
|---|---|
| Frame and sequences | `useCurrentFrame()` returns an accessor, read as `frame()` in JSX. `series()` and `transitionSeries()` are inline functions, not tags. |
| Elements and styles | `View` and `Text` from `nsh`, not `div` and `span`; lowercase tags fail to bundle. A `style` object and `class` for Tailwind; no CSS files. Numbers are points. |
| Video and audio | `trimStart` and `trimEnd` are seconds. `<Audio>` renders nothing; its `from` is a frame. |
| Props and config | `defaultProps` and `--props` supply props. `<Composition>` adds `background`, `motionBlur` and `seed`. |

These do not exist in nsh-motion: `staticFile()`, `<Series>`, `<TransitionSeries>`, `<OffthreadVideo>`, `<Gif>`, `getInputProps()`, `div`, `span` and `className`. The player is `nsh-motion/player`: `createPlayerController()` plays, pauses, seeks and sets the rate of a player, and `<Thumbnail>` paints one frame. `reference/studio.md` describes the preview studio. For a composition whose length or size comes from its media, use `calculateMetadata` (see `reference/timing.md`).

## Errors

| Message (code) | Cause | Fix |
|---|---|---|
| `ERR_MOTION_METADATA: calculateMetadata of "<id>" failed` | A `calculateMetadata` throws or rejects, returns a value that is not a whole number from 1 (sizes and length) or a positive number (`fps`), or does not resolve within `--timeout` (30 s). | Fix the throw or the returned value; await `media(src)` for a clip's length. See `reference/timing.md`. |
| `ERR_MOTION_COMPOSITION: the bundle registered no <Composition>`, or `two compositions registered the id` | Nothing is mounted, or two `<Composition>` elements share an `id`. | Call `mount(() => <Composition ... />)` once, with a unique `id`. |
| `ERR_MOTION_BUNDLE:` with `Unexpected token`, `Expected` or `names nothing in scope` | A TSX syntax error, a lowercase tag such as `<div>`, or a name without an import. The message shows the line. | Fix that line; use `View`, `Text` or `Img`. |
| `ERR_MOTION_ENGINE: the app failed: Error:` | A component threw while a frame rendered: a bad `Loop` length, a sound option out of range (a `playbackRate` times its sequence rate outside 0.01 to 100 included), a sound inside a `<Loop>` that starts after its pass or sits in another `<Loop>`, or a sound that starts before the composition's first frame, such as a child `<Sequence>` whose `from` lies below an enclosing `trimBefore`. `compositions` does not run components; `still` and `render` do. | Fix the throw at the element it names; set `muted` on a `<Video>` at another speed; start the child sequence at or after the trim. |
| `ERR_MEDIA_IO: create` (still), `ERR_MEDIA_FFMPEG_FAILED` (render) | The output folder does not exist. | Run `mkdir -p` on it first. |
| `ERR_MEDIA_INVALID_CONFIG: GIF cannot play faster than 50 fps` | `--fps` above 50 for a GIF. | Use `--fps 50` or lower. |
| `ERR_MEDIA_INVALID_CONFIG:` with `Ogg/Opus` | Opus audio with the native encoder. | Add `--encoder ffmpeg`. |
| `ERR_MOTION_INVALID: a still is written as .png, .jpg, .jpeg or .webp` | `still -o` got another extension. | Use one of the four. |
| `remote media needs --allow-network: <url>` | An `http://` or `https://` source (an image, a clip, a sound, an animated image, a font) without the flag. | Pass `--allow-network` to `render`, `still`, `frames`, `strip`, `check`, `bench` or `preview`, or import the file. See `reference/fonts.md`. |
| `ERR_MOTION_IO: reading audio`, `ERR_MOTION_IO: finding` with `App.tsx` | A wrong `<Audio src>` path (relative to the folder with `nsh.json`), or a folder passed without an entry. | Fix the path, or pass `my-video/video.tsx`. |
| `ERR_MOTION_INVALID: --props` | `--props` is not one JSON object, or its `@file` is not. | Pass one JSON object. |
| `ERR_MEDIA_FFMPEG_NOT_FOUND` | GIF, `inspect`, `<Video>` or Opus needs ffmpeg, and it is not on PATH. | Install ffmpeg or set `FFMPEG`. |

A plain image path that cannot load is not an error: the render prints `warning: the image ... is not granted` and draws nothing.

## Creative craft and anti-slop gate

Plan before you code: beats in `reference/story.md`, numbers in `reference/spec.md`, motion in
`reference/craft-motion.md`, stills in `reference/storyboard.md`. Then pick the genre page and a style.

| The ask | Start with | Read | Styles that fit |
|---|---|---|---|
| Launch, promo, ad, pitch | `--template product`, `pitch`, `event` | `genre-launch` | `signal-magazine`, `kinetic-broadcast`, `broadside-poster` |
| Explainer, tutorial, code walkthrough | `--template explainer`, `code` | `genre-explainer` | `atelier-bloom`, `swiss-precision`, `drafting-vellum` |
| Data story, report, year in review | `--template stats`, `chart`, `bar-race` | `genre-data` | `signal-magazine`, `swiss-precision`, `risograph-cobalt` |
| Reel, TikTok, Short, quiz, list | `--format 9:16` with `social`, `listicle`, `quiz`, `lyrics` | `genre-vertical` | `neobrutal-zine`, `tactile-candy`, `kinetic-broadcast` |
| 3D product or hero shot | `Scene3D` inside any template | `genre-three` | Any; match `background` to `palette.ground` |
| Quote, editorial, podcast | `--template quote`, `podcast`, `news` | `story` | `editorial-folio`, `broadside-poster`, `atelier-bloom` |

Take colours, fonts, radii and timing from one style, `stylePresets[STYLE]` or `useTheme()` under
`<ThemeProvider theme={STYLE}>`, instead of typing hex values. A video that mixes two styles looks unfinished.

Before the full render, every answer below must be yes:

- Frame 0 shows the hook in words, and the last frame holds the ask with nothing still entering.
- Content stays at least 96 points from every edge of a 1920 by 1080 frame. In a 1080 by 1920 frame, text stays inside `<SafeArea format="reels">`.
- Body text at 1920 by 1080 is 36 points or more, captions at least 28, titles 96 or more. Text holds at least 2 seconds, plus about 0.3 seconds per word.
- Entrances use `spring({ ..., config: theme.motion.enterSpring })` or `Easing.out(Easing.cubic)` at full fps (never put `posterize` on primary card or headline entrances), exits are shorter than entrances, and one thing moves at a time. Nothing visible moves linearly except tickers, counters and progress bars.
- Holds stay gently alive after entrances settle (subtle ambient float, pulsing status dot, gliding `<Code activeLine={...} />`, ticking counter or thin progress hairline); avoid dead-frozen holds.
- Code walkthroughs use `<CodeWindow theme="auto" badge={...} status={...}>` with `<Code theme="auto" activeLine={...} />` for smooth gliding line focus matched to `<ThemeProvider>`.
- Every scene holds at least 1.5 seconds; transitions take 12 to 20 frames.
- Each scene has one focal point and at most one effect (blur, glow, particles or grain).
- No stock filler: no "Lorem ipsum", no "Welcome to", no "Revolutionary", no spinning logo without a reason, no all-`fade-up` entrances.
- Every still from step 4 has been read: no clipped text, no overlap, no box too small for its text. Give long text a width and `numberOfLines`, or shorten it.
- `nsh-motion check` reports no errors. Emoji, Chinese and Arabic draw with the machine's fonts and print a warning; import a font (`import Brand from "./fonts/Brand.ttf"`) for the same result on every machine.

Review the result with the director audit in `reference/review.md`.
