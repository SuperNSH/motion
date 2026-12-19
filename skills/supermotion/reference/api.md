# Core API, Animation, Transitions, Morph & Data

Core composition primitives, timing, pure-frame animation, generator timelines, transitions, camera rigs, state morphs, schema validation, batch rendering, MCP server, and Remotion migration. Every helper is a pure function of the frame number.

## API

Direct exports of `tsx/index.tsx` (re-exported from `supermotion`):

| Export | Signature | Notes |
|---|---|---|
| `Composition` | `<Composition id width height fps durationInFrames component defaultProps? seed? background? motionBlur? audio? schema? calculateMetadata? />` | Registers a composition. `background` default `"#000000"`, `"transparent"` for alpha. `motionBlur`: `{ samples, shutterAngle? }`. `audio`: `{ loudness? }` (-70..-5 LUFS). |
| `Still` | `<Still id width height component defaultProps? seed? background? schema? />` | Single-frame composition (`fps={30} durationInFrames={1}`). |
| `Sequence` | `<Sequence from? durationInFrames? trimBefore? playbackRate? premountFor? postmountFor? layout? name? />` | Rebases `useCurrentFrame()` to `trimBefore + (parent - from) * playbackRate`. Function child `(frame) => JSX` reads local frame. `layout="none"` drops the full-size wrapper. |
| `Loop` | `<Loop durationInFrames times? layout? />` | Wraps local frame modulo `durationInFrames`, `times` passes (default `Infinity`). |
| `Freeze` | `<Freeze frame />` | Holds local frame at `frame` for its subtree (video sound keeps clip timing). |
| `series` | `(items: SeriesItem[]) => JSX.Element[]` | Inline sequential `<Sequence>` helper (`{ durationInFrames, offset?, layout?, component }`). |
| `AbsoluteFill` | `<AbsoluteFill style? />` | Full-bleed `position: "absolute"` container (`left: 0, top: 0, right: 0, bottom: 0`). |
| `useCurrentFrame` | `() => () => number` | Returns a frame accessor. Read `frame()` inside JSX or inside functions JSX reads. |
| `useAnimatedFrame` | `() => AnimatedNode` | Native animated frame node inside `<Composition>`. |
| `useVideoConfig` | `() => VideoConfig` | `{ width, height, fps, durationInFrames }`. |
| `delayRender` | `(label?: string) => number` | Holds the current frame until `continueRender(handle)` (default `--timeout 30` s). |
| `continueRender` | `(handle: number) => void` | Releases a `delayRender` handle. |
| `cancelRender` | `(message: string) => void` | Aborts the render with an error message. |
| `kitCall` | `<T>(name: string, payload?: object) => Promise<T>` | Low-level host kit RPC call. |
| `useKit` | `<T>(name: string, payload?: object) => () => T \| null` | Reactive host kit query; resolves before the frame paints. |
| `readGzipText` | `(assetPath: string) => Promise<string>` | Decompresses a gzipped UTF-8 asset (e.g. `.paths.gz`, confined to asset root, capped at 32 MB inflated, cached in `KitAnswers`). |
| `useGzipText` | `(assetPath: string) => () => string \| null` | Reactive accessor wrapper around `readGzipText`; settles before frame 0. |
| `Audio` | `<Audio src from? trimStart? trimEnd? loop? ...SoundProps />` | Places an audio clip; see `reference/audio-captions.md`. |
| `Img` | `<Img src style? />` | Renders an imported image (PNG, JPEG, WebP, SVG, `.svgz`) or `--allow-network` URL; see `reference/media-fx.md`. |
| `Video` | `<Video src trimStart? trimEnd? playbackRate? muted? loop? reverse? freezeAt? ...SoundProps />` | Decodes a video clip frame by frame; see `reference/media-fx.md`. |
| `AnimatedImage` | `<AnimatedImage src trimStart? trimEnd? playbackRate? loop? reverse? freezeAt? />` | Plays animated `.gif`, `.webp`, or `.apng`; see `reference/media-fx.md`. |
| `useMediaInfo` | `(src: string) => () => MediaInfo \| null` | Probes duration, dimensions, fps, and stream flags; see `reference/media-fx.md`. |
| `interpolate` | `(input, inputRange, outputRange, options?) => number` | Maps `input` across ranges (`easing`, `extrapolateLeft`/`Right`: `"extend" \| "clamp" \| "identity"`). |
| `interpolateColors` | `(input, inputRange, colors, options?) => string` | Color interpolation; `options.space`: `"rgb"` (default), `"oklab"`, `"oklch"`, `"hsl"`. |
| `spring` | `({ frame, fps, config?, from?, to?, durationInFrames?, delay?, velocity? }) => number` | Damped spring (`config`: `{ damping?, stiffness?, mass?, overshootClamping? }`). |
| `springPresets` | `{ gentle, snappy, bouncy, stiff, wobbly }` | Standard spring configs (120/20, 300/30, 200/10, 400/36, 180/12). |
| `measureSpring` | `({ fps, config?, threshold?, velocity? }) => number` | Frames until spring stays within `threshold` (excludes `delay`). |
| `Easing` | `{ linear, ease, quad, cubic, poly, sin, circle, exp, elastic, back, bounce, bezier, in, out, inOut, ... }` | Easing curves and combinators (includes `Ease` curves). |
| `stagger` | `(index: number, each: number) => number` | Returns `index * each` frame offset. |
| `random` | `(seed: string \| number) => number` | Deterministic number in `[0, 1)` from `seed`. |
| `noise` | `(x: number, y?: number, z?: number) => number` | Deterministic smooth noise. |
| `transitionSeries` | `(items: TransitionItem[]) => JSX.Element[]` | Lays out scenes joined by overlapping transitions; call inline in JSX. |
| `transitionSeriesDuration` | `(items: TransitionItem[], fps?: number) => number` | Total frame count of a `transitionSeries` (pass `fps` when using `springTiming`). |
| `linearTiming` | `({ durationInFrames, easing? }) => LinearTiming` | Fixed-length transition timing. |
| `springTiming` | `({ config? }) => SpringTiming` | Spring-settled transition timing (threshold 0.001 at composition `fps`). |
| `useTransitionProgress` | `() => () => number` | Eased transition progress of the enclosing series item (`1` between transitions). |
| `Captions` | `<Captions words mode? preset? stylePreset? placement? safeArea? maxLines? ... />` | Word-timed captions; see `reference/audio-captions.md`. |
| `captionPages` | `(words, options?) => CaptionPage[]` | Groups words into pages; see `reference/audio-captions.md`. |
| `parseSrt` | `(text: string) => CaptionWord[]` | Parses SRT subtitles; see `reference/audio-captions.md`. |
| `parseVtt` | `(text: string) => CaptionWord[]` | Parses WebVTT subtitles; see `reference/audio-captions.md`. |
| `chunkCaptions` | `(words, options?) => CaptionCue[]` | Groups words into cues; see `reference/audio-captions.md`. |
| `serializeSrt` | `(cues: CaptionCue[]) => string` | Serializes cues to SRT; see `reference/audio-captions.md`. |
| `serializeVtt` | `(cues: CaptionCue[]) => string` | Serializes cues to WebVTT; see `reference/audio-captions.md`. |
| `captionsFromWhisper` | `(json: unknown) => CaptionWord[]` | Converts Whisper JSON; see `reference/audio-captions.md`. |
| `captionsFromOpenAi` | `(json: unknown) => CaptionWord[]` | Converts OpenAI `verbose_json`; see `reference/audio-captions.md`. |
| `captionsFromElevenLabs` | `(json: unknown) => CaptionWord[]` | Converts ElevenLabs STT JSON; see `reference/audio-captions.md`. |
| `ThemeProvider` | `<ThemeProvider theme={id \| preset} />` | Applies a `StylePreset` to its subtree; see `reference/design.md`. |
| `useTheme` | `() => StylePreset` | Reads nearest `<ThemeProvider>` style; see `reference/design.md`. |
| `stylePresets` | `Record<StyleId, StylePreset>` | Ten bundled art styles; see `reference/design.md`. |
| `STYLE_IDS` | `readonly StyleId[]` | Canonical style ids; see `reference/design.md`. |
| `DEFAULT_STYLE_ID` | `"editorial-folio"` | Fallback style id; see `reference/design.md`. |
| `resolveStyle` | `(idOrPreset) => StylePreset` | Looks up or validates a style preset; see `reference/design.md`. |
| `styleSchema` | `(options?) => SchemaType<StyleId>` | Schema enum picker for art styles; see `reference/design.md`. |
| `toBlockTheme` | `(style) => BlockTheme` | Converts style to block theme; see `reference/design.md`. |
| `toChartTheme` | `(style) => CustomChartPalette` | Converts style to chart palette; see `reference/design.md`. |
| `toGeoTheme` | `(style) => GeoTheme` | Converts style to geo/diagram theme; see `reference/design.md`. |
| `toCaptionTheme` | `(style) => CaptionTheme` | Converts style to caption theme; see `reference/design.md`. |
| `contrastRatio` | `(a: string, b: string) => number` | WCAG 2 contrast ratio (`1..21`); see `reference/design.md`. |
| `readableInk` | `(background: string, style) => string` | Picks highest-contrast ink (`>= 4.5:1`); see `reference/design.md`. |

Types: `AbsoluteFillProps`, `AnimatedImageProps`, `AnimatedNode`, `AudioProps`, `CaptionCue`, `CaptionMetadata`, `CaptionMode`, `CaptionPage`, `CaptionPlacement`, `CaptionPreset`, `CaptionTheme`, `CaptionWord`, `CaptionWordState`, `CaptionsProps`, `ChunkCaptionsOptions`, `CompositionProps`, `CubicBezier`, `CustomChartPalette`, `EasingFn`, `Extrapolate`, `FrameInfo`, `FreezeProps`, `ImgProps`, `InterpolateOptions`, `LinearTiming`, `LoopProps`, `LoopVolumeCurveBehavior`, `MeasureSpringOptions`, `MediaInfo`, `MetadataInput`, `MetadataResult`, `MotionTheme`, `SequenceProps`, `SeriesItem`, `SoundProps`, `SpringConfig`, `SpringOptions`, `SpringTiming`, `StillProps`, `StyleBackground`, `StyleBackgroundKind`, `StyleCaption`, `StyleCut`, `StyleId`, `StyleMotion`, `StylePalette`, `StylePreset`, `StyleProp`, `StyleRegister`, `StyleScale`, `StyleStatus`, `StyleSurface`, `StyleTypography`, `ThemeProviderProps`, `Transition`, `TransitionDirection`, `TransitionItem`, `TransitionStyle`, `TransitionTiming`, `TransitionType`, `VideoConfig`, `VideoProps`, `VideoSource`, `VoiceDuck`.

## Timing & `calculateMetadata`

| Export | Signature | Notes |
|---|---|---|
| `seconds` | `(value: number, fps?: number) => number` | Whole frames in `value` seconds (reads composition `fps` when omitted; pass explicit `fps` outside a component body). |
| `ms` | `(value: number, fps?: number) => number` | Whole frames in `value` milliseconds. |

- **`calculateMetadata`:** `async ({ props, media }) => ({ durationInFrames?, fps?, width?, height?, props? })`. `media(src)` probes a local or `asset:/` file returning `MediaInfo`. Merge order: `defaultProps` -> `--props` -> returned `props`. CLI `--fps` overrides returned `fps`. Must settle without timers within `--timeout` (30 s default), else `ERR_MOTION_METADATA`.
- **`<Sequence>` trim/speed:** `from` and `durationInFrames` are in parent frames; nested `playbackRate` values multiply. Audio/unmuted `<Video>` retimes at the product of clip and sequence rates (`0.01..100`, pitch kept unless `preservePitch={false}`). `premountFor` / `postmountFor` mount children early/late at `opacity: 0` holding their first/last frame. A child `<Sequence>` starting below an enclosing `trimBefore` throws `ERR_MOTION_ENGINE` if it contains sound.
- **`--frames` spans:** Inclusive on both ends: `30-59`, `1.5s..4s`, `10%..50%`, `90..`, `..end`, `Intro`, `Intro..Outro`.

## Animation Helpers, Noise & Motion Components

| Export | Signature | Notes |
|---|---|---|
| `Ease` | `{ quart, quint, expo, bounce, back(s?), elastic(bounciness?), steps(n) }` | Extra easings (`quart`/`quint`/`expo`/`back` ease in; `elastic`/`bounce` ease out). |
| `keyframes` | `({ at, value, easing? }[]) => (frame) => value` | Interpolates numbers, number arrays, colors, or same-unit strings (`"10px"`). Holds outside bounds. |
| `interpolateStyle` | `(input, inputRange, outputRange: string[], options?) => string` | Interpolates strings sharing one unit (for `transform` / `translate`, not numeric layout lengths). |
| `blendColors` | `(from, to, t, space?) => string` | Blends two colors at `t` (`0..1`) in `rgb`, `oklab`, `oklch`, or `hsl`. |
| `noise2D` / `noise3D` | `(x, y, seed?)` / `(x, y, z, seed?)` | Seeded gradient noise (~`-1..1`, integer seed `0..4294967295`). |
| `noise4D` | `(seed, x, y, z, w) => number` | 4D noise (integer or string seed); move `w` on a circle for seamless 3D loops. |
| `fbm` | `(x, y, { octaves?, lacunarity?, gain?, seed? }?) => number` | Fractional Brownian motion over `noise2D` (defaults: 4, 2, 0.5). |
| `wiggle` | `(frame, { freq?, amp?, seed? }?) => number` | Smooth 1D seeded noise in `[-amp, amp]` (defaults: `freq 0.05`, `amp 1`). |
| `createRandom` | `(seed: string \| number) => Random` | `{ next(), int(min, max), pick(items), shuffle(items), gaussian(mean?, sd?) }`. |
| `animatePresets` | `readonly AnimatePreset[]` | 21 names: `fade`, `fade-up/down/left/right`, `slide-up/down/left/right`, `zoom`, `zoom-out`, `pop`, `blur`, `flip-x/y`, `rotate`, `swing`, `drop`, `expand`, `skew`, `roll`. |
| `<Animate>` | `{ in?, out?, inFrames? = 15, outFrames? = 15, delay? = 0, distance? = 40, stagger? = 0, easing?, style?, children }` | Enters with `in` and exits `outFrames` before the enclosing `<Sequence>` ends (`out` throws inside `<Loop>`). |
| `<Stagger>` | `{ each: number, children }` | Delays each `<Animate>` child in mount order by `each` frames. Keep children mounted from frame 0. |
| `<Idle>` | `{ kind: "pulse" \| "float" \| "spin" \| "shake", period?, amount?, style?, children }` | Continuous ambient loop; give `style` width/height so `spin` pivots cleanly. |
| `useBaked` | `(fn: (frame) => number, { from, to }) => AnimatedNode` | Samples `fn` over whole frames (max 20,000 frames, up to 512 kept stops) into a native `AnimatedNode`. |

### Reactive styles

- supermotion components take `style={() => ({ ... })}` (`StyleProp`). Raw `nsh` `View` ignores both a function style and accessor values inside a style object (`left: () => n` renders at `0`), so fade, move or grow a plain `View` by wrapping it in an `AbsoluteFill` with a function style. `<Text>` accepts a function child (`{() => String(frame())}`) even though its type says `string`.
- `backgroundImage` parses `linear-gradient(...)` and `radial-gradient(...)` without an explicit size (`ellipse at 50% 50%`, `circle at 20% 80%`, `farthest-corner at ...`). `ellipse 1200px 700px at ...` and `circle 300px at ...` silently draw nothing; size the box and use a plain `circle` gradient.

## Generator Timeline (`makeTimeline`, `useTimeline`, `Tl`)

Describe complex overlapping or racing tween choreography once in a generator; reads at any frame binary-search the precomputed track so forward/reverse seeks are identical.

| Export | Signature | Notes |
|---|---|---|
| `makeTimeline` | `<S>(fn: (t) => TimelineStep, options?: { markers? }) => Timeline<S>` | Runs `fn` once at module level; read `.duration` for `<Composition durationInFrames>` and `.at(track, prop, frame)`. |
| `useTimeline` | `<S>(fn, options?) => TimelineView<S>` | Accessor view inside a component: `tl.box.x()` reads local frame; `tl.box.animated("x")` returns an `AnimatedNode`. |
| `Tl` | `{ wait, waitUntil, delay, chain, sequence, stagger, all, any, loop, loopFor, every, spawn, join, cancel }` | Verbs to `yield*` inside `fn` (bare `yield` throws). |

- `t.track(name, initial)` creates a track; `track.to(values, frames, easing?)` tweens numbers or CSS colors (default `Easing.out(Easing.cubic)`).
- A later tween on the same property truncates the earlier one; `Tl.any` and `Tl.cancel` cut only their own task's tweens. `loop`, `loopFor`, and `every` take a factory `() => step`. Cap: 1,000,000 frames, 100,000 zero-time steps per frame.

## Transitions & 2D Camera

- **Transition types (`transition: { type, durationInFrames | timing, direction?, color?, seed?, feather?, overlay? }`):**
  `fade`, `zoom`, `slide`, `wipe`, `push`, `slide-fade`, `blur`, `blur-slide`, `iris`, `circle-reveal`, `clock-wipe`, `blinds`, `barn-door`, `diagonal-wipe`, `flip`, `cube`, `none`, `dip-to-color` (`color`), `glitch` (`seed`), `dissolve`, `ripple`, `swirl`, `burn`, `pixelate`, or a custom `(progress, entering) => ViewStyle`.
- `direction`: 8 directions (default `"left"`; `flip`/`cube`/`blinds`/`barn-door` accept only cardinal edges; `iris`/`blur`/`none`/`dip-to-color`/shader types reject `direction`). `feather` (`0..1`) softens `wipe`, `clock-wipe`, `blinds`, and `barn-door`. Shader transitions run a 2-pass `ShaderEffect` only while active.

| Export | Signature | Notes |
|---|---|---|
| `<Camera>` | `{ x?, y?, zoom?, rotation?, children }` | Numbers or accessors; `zoom > 0`. |
| `<CameraLayer>` | `{ depth? = 1, children }` | Parallax depth (`depth={2}` moves half as far). |
| `cameraPath` | `(keys: CameraKey[]) => (frame) => CameraState` | Keyframed camera interpolation with per-segment `easing`. |
| `shake` | `({ seed, amp, freq }) => (frame) => { x, y }` | Seeded camera shake in points. |
| `<KenBurns>` | `{ from?, to?, durationInFrames?, easing?, children }` | Eased pan/zoom (default `to.zoom = 1.12`; pass `durationInFrames` inside `<Loop>`). |
| `<Trail>` | `{ layers?, lag?, children: () => JSX }` | Draws `layers` lagging faded copies; children must read `useCurrentFrame()` inside their own component. |
| `<MotionBlurTrail>` | `{ samples?, shutterAngle?, children: () => JSX }` | Draws `samples` shutter-spread copies centered on the frame. |

## Morph & State Transitions

Pure-frame motion between explicit states (`easing` defaults to `"spring"`, stiffness 170 / damping 26):

| Export | Props | Purpose |
|---|---|---|
| `<MagicMove>` | `steps: MagicStep[], render: (id) => JSX, durationInFrames? = 30, stagger? = 0, easing?` | Interpolates box geometry, radius, rotation, opacity, and hex/`rgb()`/`rgba()` color between `steps` (`steps[0].at` must be `0`). |
| `<TextMorph>` | `texts, at, durationInFrames? = 36, match? = "char" \| "word", stagger?, fadeBlur? = 12, ...font` | Glides shared glyphs/words between single-line strings; non-shared parts blur/fade. |
| `<CrossMorph>` | `from, to, at, durationInFrames? = 30, scale? = 1.12, blur? = 24, easing?, style?` | Blurred scale cross-dissolve inside box. |
| `<Flip>` | `front, back, at: number[], durationInFrames? = 30, axis? = "y", perspective? = 1200, radius? = 0` | Perspective 180° card flip per frame in `at`. |
| `<CountFlip>` | `to, from? = 0, at? = 0, durationInFrames? = 60, decimals? = 0, cardColor?` | Split-flap airport clock tiles (max `1e15`). **Avoid in editorial KPI grids** — use hairline `<StatCard>` / `<Counter>` instead. |
| `<Ticker>` | `words, start? = 0, hold? = 40, slide? = 14, ...font` | Looping vertical word slot. |
| `<Marker>` | `kind: "circle" \| "arrow" \| "box" \| "strike" \| "highlight", box, at?, durationInFrames? = 24, color?, strokeWidth?, padding?, seed?` | Hand-drawn annotation around explicit `box: { x, y, width, height }`. |
| `<ZoomTo>` | `rect, children, at? = 0, durationInFrames? = 120` | Full-frame zoom into `rect` (35% in, 30% hold, 35% out). |
| `<FocusBox>` | `steps: FocusStep[], dim? = 0.72, ring?, durationInFrames? = 24` | Spotlight dim overlay gliding between `steps` (`steps[0]` shown from f0). |
| `<Scrolly>` | `anchors: ScrollAnchor[], height, children` | Viewport scrolling vertically to each anchor's `y` at its `at`. |
| `<Parallax>` | `layers: ParallaxLayer[], pan: { x, y }, at?, durationInFrames? = 120` | Moves each layer by `-pan * depth`. |
| `<LogoGrid>` | `items, cellWidth, cellHeight, columns?, gap? = 24, radius? = 24, cardColor?, at?, stagger? = 4` | Staggered grid of cards. |
| `<DeviceShowcase>` | `width, height, children, tilt? = { x: 12, y: -20 }, at?, durationInFrames? = 48, perspective? = 1600, radius?, color?` | Perspective tilted screen with animated glint. |

## Schema, Batch, JSON, Doctor & MCP

- **`Schema` (`Schema.object`, `string`, `textarea`, `number`, `boolean`, `enum`, `color`, `array`, `optional`):** Validates merged props before frame 0 (`null` triggers default or optional). Supports hex, CSS named colors, `rgb()`, `hsl()`, `oklab()`, `oklch()`, and `color-mix()`. Fails with field path (`props.hue must be between 0 and 360`).
- **Batch rendering:** `supermotion batch ENTRY --data rows.jsonl|.json|.csv -o "out/{id}.mp4" [--skip-existing] [--keep-going] [--composition ID] [--scale N] [--json]`. Each row runs in its own engine; `{index}` is 1-based; duplicate output paths fail up front.
- **`--json`:** Prints NDJSON progress lines + final `{"type":"result",...}` (or `{"type":"error","code":...}`) to stdout.
- **`supermotion doctor [--json]`:** Checks `ffmpeg`, `ffprobe`, encoders, native encoder, fonts, GPU adapter, painter count, speech, and transcription tools.
- **`supermotion mcp`:** JSON-RPC 2.0 stdio server exposing `compositions`, `still`, `render`, `strip`, `check`, `diff`, `inspect`, `audio_analyze`, `audio_at`, `doctor`, and `skill` (paths constrained to cwd).

## Glossy, Glass & Reveal Primitives

Star-exported from `tsx/glossy.tsx`; full props in `reference/media-fx.md` Section 7.

| Export | Signature | Notes |
|---|---|---|
| `<GlossyJelly>` | `kind? shapes? colors? colorMode? colorAngle? squash? rotation? scale? bevel? gloss? rim? glow? smoothness? opacity? width? height? style?` | Analytic SkSL 3D jelly: SDF silhouette and gradient turned into an inflated dome with a crisp key specular, soft fill, Fresnel rim, inner translucency and ambient halo. 11 built-in kinds plus up to 4 primitives blended by a smooth minimum. |
| `<GooeyMorph>` | `from to progress gooiness? fromColors? toColors? fromColorMode? toColorMode? ...` | Liquid-glass morph between two `JellyShape` values; `0.5` is one translucent liquid bridge, not a pixel dissolve. |
| `<GlassPill>` | `theme? tint? edge? blur? radius? width? height? paddingX? gap? rimColor? rimIntensity? shadow? style?` | Frosted capsule HUD with a hairline border, top sheen and a coloured top-rim bleed cast by the glossy icon hovering above it. |
| `<BlurRevealText>` | `text progress mode? maxBlur? driftX? driftY? spread? style?` | Left-to-right staggered de-blur, fade and drift; measured once so nothing jitters. |
| `jellyShapeKinds` | `readonly JellyShapeKind[]` | `circle`, `roundedBox`, `squircle`, `ring`, `pin`, `sparkle`, `capsule`, `heart`, `bag`, `doc`, `envelope`. |

Types: `GlossyJellyProps`, `GooeyMorphProps`, `GlassPillProps`, `BlurRevealTextProps`, `JellyShape`, `JellyShapeKind`, `JellyPrimitive`, `JellyColorMode`.

- **Reactivity:** every animated prop is `T | (() => T)`. Read it inside the accessor (`progress={() => frame() / 30}`); a hoisted `const p = frame() / 30` freezes at frame 0, because components execute once at mount.
- **Audio pass:** the three shader and reveal primitives skip their visual work there, and `<GlassPill>` still mounts its children, so audio inside a pill is preserved.
- **Placement:** each jelly canvas defaults to the composition size. Wrap it in a positioned `<View>` with an explicit `width`/`height` box; the shape is normalised to that box's short side.

## Remotion Migration Notes

| Remotion | supermotion |
|---|---|
| `useCurrentFrame()` returns number | Returns accessor `frame()` — call inside JSX |
| `<Series>` / `<TransitionSeries>` | Inline `series([...])` / `transitionSeries([...])` |
| `div`, `span`, `className`, CSS files | `View`, `Text`, `Img` from `"nsh"`, `style` object / Tailwind `class`, numbers in points |
| `staticFile()` / `getInputProps()` | `import asset from "./file"` / `defaultProps` + `--props` + `Schema` |
| `<OffthreadVideo>` / `<Gif>` | `<Video>` / `<AnimatedImage>` (`trimStart`/`trimEnd` in seconds) |
| `@remotion/player` | `supermotion/player` (`<Player>`, `<Thumbnail>`, `createPlayerController`) |
