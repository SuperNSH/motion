# Changelog

## [Unreleased]

- `nsh-motion`: `preview --exact` is a Studio editor. The top bar's Text, Shape, Badge and Image buttons add Studio layers (text, badge, rect, ellipse, triangle, star, line, arrow, and images from the project) with presets Title, Subtitle, Caption, Lower third, Pill, Card, Glass card, Ellipse, Arrow, Line and Logo. A selected layer gets an 8-handle gizmo and a rotate handle on the canvas; text and badge layers edit in place. Layers take keyframes on x, y, scale, rotation and opacity with five easings, in and out transitions (fade, slide up, down, left or right, scale pop, blur, wipe, circle iris), blend, blur, backdrop blur, a gradient fill on rect and badge, and a shadow. The timeline shows Studio clips above the TSX tracks, tinted by kind, with trimming, the razor, snapping, markers, keyframe lanes and transition badges. The inspector has Edit, Props & Theme, Layers (with a history list) and QA & Export tabs. `POST /api/edits` keeps a document per composition, with undo and redo on the server (`/api/edits/undo`, `/api/edits/redo`); Save writes `<entry>.studio.json` (sidecar format 1), which `render`, `still` and `frames` take through `--studio <FILE>` to paint the layers over every frame. Copy TSX (`POST /api/edits/export-tsx`) puts the layers on the clipboard as a `StudioOverlay` module. The check (`POST /api/check`) paints with the Studio layers, and the Export dialog's render (`POST /api/render`) takes the same document: H.264, HEVC, ProRes 4444, GIF or WebP; full, half, quarter or custom size; a preset, a CRF, mute, all frames or the in-to-out range, and `overwrite` for an existing output (409 `ERR_EXACT_BUSY` otherwise). Every frame the page shows, Studio layers included, is the render's picture. The server refuses a foreign Host, Origin or Sec-Fetch-Site (403), a non-JSON POST (415) and a body over its route's limit (400, before reading it), confines image sources (400) and output paths (403) to the project, and answers a superseded frame request with 204. `?` opens the key sheet.
- `nsh-motion-3d` & `nsh-motion`: `Scene3D` takes `toneMapping` (`aces`, `neutral`, `linear`), `exposure`, `fog` (`linear`, `exp2`) and `bloom`; materials take `shadowCatcher` and `emissiveIntensity`; `Mesh`, `Surface3D` and `Text3D` take `castShadow` and `receiveShadow`. Each is drawn the same way by the CPU rasterizer and the GPU renderer. `Scene3D` keeps its last picture while the next one is made instead of clearing its image source.
- `nsh-motion`: the `glitch` transition is one shader pass (band shifts with a red and blue split, `seed` and the frame as uniforms) instead of six to twelve copies of the scene. Shader transitions mount their `ShaderEffect` only while they run, and the leaving item runs the shader too, so it dissolves, burns or breaks up over a transparent incoming scene. `wipe`, `clock-wipe`, `blinds` and `barn-door` take `feather`.
- `nsh-motion`: `Fx.bloom`, `Fx.chromaticAberration`, `Fx.edge` and `Fx.emboss` work on premultiplied colour, so glow and fringes reach transparent pixels and a nearly transparent pixel no longer draws an edge. New builders: `Fx.lut` (`.cube` 1D and 3D tables), `Fx.levels`, `Fx.vibrance`, `Fx.tiltShift`, `Fx.lensBlur`, `Fx.filmGrain` and `Fx.anamorphicFlare`; `Fx.halftone` takes `angle`, `spacing`, `shape`, `invert`, `colorMode` and `ink`.
- `nsh-motion`: `preview --exact` takes `--host ADDR` (LAN URLs are printed, and IP Host headers pass off loopback), `--system-fonts` and `--motion-blur N`. The studio draws waveforms in sound bars (`/api/waveform`), a filmstrip, a Layers tab with click-to-inspect (`/api/inspect`, `/api/selection`), Save props (`POST /api/props/save`) and a Render dialog (`POST /api/render`, `/api/render/status`, `/api/render/file`), confined to the entry's directory. `Schema.textarea` and `multiline`/`rows` make a text area.
- `nsh-motion`: one time grammar (`timespec`) for `still --frame`, `strip --at`, `inspect --frame` and the `--frames` ranges of `render`, `frames`, `strip` and `check`: frames, `3.2s`, `500ms`, `1:05.5`, `50%`, `start`, `end`, `<Sequence name>` scenes (`Intro`, `#2`, `Intro[1]`), scene offsets (`Intro@1.2s`, `Intro@end`), lists and ranges (`Intro..Outro`).
- `nsh-motion`: `check` takes `--frames`, `--every`, `--fail-on warning`, `--safe-area`, `--caption-zone`, `--snapshots`, `--renderer`, `--system-fonts` and `--timeout`; finds overlapping text (`MOTION_W011`, `MOTION_E003` when held), NaN or infinite display-list values (`MOTION_E004`), unreadable audio (`MOTION_E005`), text too brief to read (`MOTION_W012`), safe-area and caption-zone text (`MOTION_W013`, `MOTION_W014`) and silent audio (`MOTION_W015`); `MOTION_W003` works on an 8x8 grid, names a crop, reports one-frame glitches and no longer reports full-frame cuts; `MOTION_W006` names a `suggestedColor`.
- `nsh-motion`: `still` renders a list of times to numbered files, zooms a small `--crop` to about 960 pixels and draws numbered element boxes with `--ids`; `strip` takes `--frames`, `--at` and `--crop`; `timeline` lists scenes and clips; `inspect` reads a composition frame as well as a video; `capture` saves a web page as `page.png`, `tokens.json` and `visible-text.txt`. The MCP server adds `timeline`, `audio_analyze`, `audio_at` and the new `still`, `strip`, `check` and `inspect` arguments.
- Dependencies: NSH crates come from `longbridge/nsh` commit `797cd0d73` (wgpu 30) by git; `[patch.crates-io]` and the Rust-app runner send crates.io's NSH crates there, so one copy of each links and wgpu 29 is gone. `nsh-render`: GPU views draw on `SharedGpuContext`, which now opens with the adapter's stable features and limits; `ViewsDevice` is removed; a frame's pixels are read back only when a CPU painter loads them, and `GpuViewTextures` lends the GPU painter the texture (`GPU_VIEW_FRAME` keys). `--renderer auto` paints a frame that shows a GPU view on the GPU.
- `nsh-motion`: `<Layer clip matte filters outline blend opacity>` component (`tsx/layer.tsx`) unifies clipping (`inset`, `rect`, `circle`, `ellipse`, SVG `path`), masking (`matte`: CSS gradients, JSX elements, image sources, alpha/luminance/invert modes), `filters` (CSS strings/objects and `Fx` chains), outer `outline`, `blend`, and `opacity`, with types re-exported from `nsh-motion`.
- `nsh-motion`: `render` adds `--timings <PATH>` JSON stage profiling (`bundle_ms`, `audio_prepass_ms`, `step_ms`, `paint_ms`, `encode_ms`, `total_ms`, frame/held/cache counts), `--cache [DIR]` blake3-keyed persistent segment cache across `--segments` renders (default `.nsh-motion/cache/segments`), hidden `--encoder null` encoder-free pipeline benchmarking (`RenderJob::{timings, cache, null_encoder}`), and `bundle_may_emit_audio` skipping the `collect_audio` pre-pass on silent compositions.
- `nsh-motion`: `fonts list`, `fonts add`, `cache info`, and `cache clear` accept `--json` structured output and JSON errors.
- `nsh-motion`: `mcp` expands to 9 stdio JSON-RPC tools (`compositions`, `still`, `render`, `strip` with `onion`, `check`, `diff`, `inspect`, `doctor`, `skill`), confining paths to the working directory and returning structured layout/display-tree inspection via `inspect` (`studio: true`).
- `nsh-motion`: review adds `--onion` on `nsh-motion strip` wired to `StripOptions` / `review::strip_with` (compositing up to 3 prior sampled frames onto each tile) and single-PNG `.png` support in `diff` alongside PNG directories and videos (`review.rs`).
- `nsh-motion`: native preview audio playback (`preview::prepare` mixes audible tracks into `.nsh-motion/audio/*.wav` via ffmpeg or `mix_wav_clips_to_file` and populates `globalThis.__nshMotionPreviewAudio`; `tsx/player.tsx` plays audio through NSH `AudioPlayer` with `0.18 s` drift sync, `0.5x..2x` rate support, transport mute/volume controls, `Player` props/controller `muted`, `volume`, `audioSrc`, `onMuteChange`, `onVolumeChange`, `setMuted`, `toggleMute`, `isMuted`, `setVolume`, `getVolume`, and `audioState(): AudioStatus`; `preview.rs` also provides host-side `PreviewAudioPlayer` supporting `afplay` and `ffplay`).
- `nsh-motion`: `preview --exact` studio (`exact.rs`) replaces frame-0 backward-seek restarts with up to 8 incrementally built engine checkpoints, a 64 MiB / 512-entry `SteppedCache` display-list cache (capturing 16 lookbehind frames on backward seeks), and `cached_painter`, while staying bit-identical to forward playback.
- `nsh-motion`: `tsx/geo.tsx` caches projections, country fills, graticule lines, `Path2D` map/globe outlines, routes, and diagram layouts (`Gantt`, `CycleDiagram`, `FlowChart`) in deterministic bounded LRU caches (`numKey` normalizing `-0`).
- `nsh-motion`: `bench/` adds a reproducible benchmark suite (`bench/scenes/{simple,kinetic,hold,blur16,4k}.tsx`, `bench/run.py`, `bench/README.md`) measuring default vs `--concurrency 1` wall time, `--encoder null`, `--timings`, RSS/CPU, determinism (`--frame-hashes`), binary capability probing, and optional competitor CLI comparisons.
- `nsh-motion`: `voice` fixes the voice cache path from `.nsh/voice-cache` to `.nsh-motion/voice-cache` (including `README.md`), and `decode.rs` propagates `DecoderKill` generations so cancelled ffprobe/ffmpeg readers terminate cleanly.
- `nsh-motion-3d` & `nsh-motion`: glTF model loading (`gltf_model.rs`), `data:` material maps (`json.rs`), and `three.rs` `Loader::texture` (`Texture::from_encoded`) decode `PNG`, `JPEG` and `WebP` textures and respect sampler `TextureWrap`, `TextureFilter` and `AlphaMode`; `text3d.rs`, `kit/three.rs` (`three-text`), and `tsx/three.tsx` `<Text3D>` support multiline text (`\n`, `lineHeight`, `align`) and custom TTF/OTF fonts (`font`, `fontFamily`, `fontPath`, `fontSrc`, `fontData`) via `FontBook` (`skrifa`).
- `nsh-media` & `nsh-render`: `yuv.rs` adds `aarch64` NEON and runtime-dispatched `x86_64` AVX2 SIMD BT.709 NV12 conversion (bit-identical to scalar); `apple.rs` adds `aarch64` NEON RGBA-to-BGRA `CVPixelBuffer` conversion (`Opaque`, `Straight`, and `Premultiplied`, bit-identical to scalar); `painter.rs` adds a per-painter static-prefix pixel snapshot cache (`PrefixSnapshot`, restoring balanced shared prefixes via `BlendMode::Src`); `bounds.rs` tightens `SaveLayer*` device bounds (including nested rotated blur diagonal reach and clip containment); `gpu.rs`/`gpu_view.rs` wait on per-submission indices (`PollType::Wait`) instead of `wait_indefinitely`; `Cargo.toml` sets `lto = "thin"` and `codegen-units = 1` in `[profile.release]`.

- `nsh-media`: `--hardware auto` takes x264 for H.264 on 8 or more cores, where it outruns VideoToolbox; `--hardware videotoolbox` keeps the old path.
- `nsh-motion`: 3D scenes render in the painters and build their shadows on every core, about three times as fast; `nsh-scene`: `Pixels::rgba` is a `PixelBytes`, which can be made on first use.
- `nsh-media`: reading a sound longer than the limit no longer hangs on Windows when ffmpeg is a Chocolatey shim.
- `nsh-motion`: maps and diagrams from `tsx/geo.tsx`: `WorldMap` (equirectangular, mercator, robinson, orthographic), `Globe`, `MapRoute`, `MapPin`, `MapLabel`, `MapZoom`, `project`, `greatCircle`, `countryCodes` and `countryName`; and `FlowChart`, `OrgChart`, `MindMap`, `Sankey`, `NetworkGraph`, `Gantt`, `VennDiagram`, `Pyramid`, `CycleDiagram` and `Isometric`. The reference is `skills/nsh-motion/reference/geo.md`.
- `nsh-motion`: morph components (`MagicMove`, `TextMorph`, `CrossMorph`, `Flip`, `CountFlip`, `Ticker`, `Marker`, `ZoomTo`, `FocusBox`, `Scrolly`, `Parallax`, `LogoGrid` and `DeviceShowcase`) from `nsh-motion`, documented in the `morph` reference page.
- `nsh-motion`: fourteen more starter templates for `init --template` (podcast, quote, countdown, listicle, news, quiz, code, changelog, stats, bar-race, lyrics, event, pitch, showreel), each rendering at 16:9, 9:16 and 1:1; `init --list` prints every template's name, length and description.
- `nsh-motion`: `voice` synthesises a `.txt`, `.md` or `.json` script into one 48 kHz WAV and the timings JSON that `<Narration>` reads, with the platform's speech tool (say, espeak-ng, piper, PowerShell) or a `--command`; scenes are cached. `voices` lists the speech engines' voices, `transcribe` writes word-timed captions (`.json`, `.srt` or `.vtt`) from whisper.cpp, openai whisper or a `--command`, and `doctor` checks `speech` and `transcribe`. `tsx/narration.tsx` adds `<Narration>`, `<NarrationScene>`, `useScene`, `sceneSequence`, `narrationDuration` and `narrationWords`.
- `nsh-motion`: `preview --exact` is a studio: a timeline with a row per `<Sequence name>`, `<Audio>` and `<Video>`, in and out marks with loop, a transport with sound, a props form made from the composition's schema, a console, a composition picker and a render command. `nsh-motion/player` gains a controller, `inFrame` and `outFrame`, `loop`, `autoPlay`, `clickToPlay`, `spaceKey`, callbacks and `<Thumbnail>`.
- `nsh-motion`: `render --segments N|auto` encodes a video as segments, N at a time, each by its own ffmpeg, and joins them with a stream copy; `Segments` and `RenderJob::segments`. `nsh-media`: `BufferPool`, `FrameLayout`, `join_segments`, `nv12_from_premultiplied`, `nv12_from_straight`, `Frame::nv12`, `Frame::pooled` and `EncoderConfig::input`. Opaque 8-bit 4:2:0 video takes NV12 from the painters, a repeated frame reuses its pixels, and a loop reuses the last 64 frames (up to 512 MB).
- `nsh-motion`: motion blocks (`TitleCard`, `LowerThird`, `StatCard`, `Spotlight`, `QrCode`, device frames, chat and more) from `nsh-motion`, documented in the `blocks` skill page; `init --template` picks a starting composition and `init --format 16:9|9:16|1:1` sets the frame.
- `nsh-motion`: transitions gain push, slide-fade, blur, iris, circle-reveal, clock-wipe, blinds, barn-door, diagonal-wipe, flip, cube, none, dip-to-color, glitch and the shader transitions dissolve, ripple, swirl, burn and pixelate; eight directions; `linearTiming`, `springTiming`, `useTransitionProgress` and an item's `overlay`. A camera with `Camera`, `CameraLayer`, `cameraPath`, `shake`, `KenBurns`, `Trail` and `MotionBlurTrail`.
- `nsh-motion`: `<Audio>` and `<Video>` sound takes `fadeIn` and `fadeOut` (frames), `volume` up to 4, `pan`, `playbackRate` (0.5 to 2), `pitch` (semitones), `lowpass` and `highpass` (Hz); `duck` and `crossfade` return volume curves; `<Composition audio={{ loudness }}>` normalizes the mix with ffmpeg; `<Audio>` and `<Video>` inside `<Loop>` post one clip per pass, at most 1000.
- `nsh-media`: `AudioInput` has `pan`, `playback_rate`, `pitch_semitones`, `lowpass_hz` and `highpass_hz`; `EncoderConfig` has `loudness`; a mix whose filtergraph is too long for one argument is passed to ffmpeg with `-/filter_complex`.
- `nsh-motion`: `<Video>` takes `loop`, `reverse`, `freezeAt` and a `playbackRate` function; `<AnimatedImage>` plays GIF, WebP and APNG files with their frame delays; `useMediaInfo(src)` reads a file's length and streams. `nsh-media`: each `<Video>` decoder reads ahead on its own thread, and a WebP or APNG file without a container duration is as long as its last frame's delay.
- `nsh-motion skill` prints a guide that teaches AI coding agents to make videos; `skills/nsh-motion/` holds it.
- `nsh-motion`: `volume` on `<Audio>` and `<Video>` takes a function of the frame, for fades and ducking, and `<Audio loop>` repeats a clip.
- `nsh-media`: `AudioInput` has `envelope`, `looped`, `loop_length_s` and `loop_offset_s`.
- `nsh-motion`: `<Captions>`, `captionPages`, `parseSrt` and `parseVtt`: captions that highlight each word as it is spoken.
- `nsh-motion`: `<Captions>` takes `mode` (`word`, `highlight`, `karaoke`, `reveal`, `pop`, `pill`), `preset` (`clean`, `news`, `neon`, `tiktok`), `placement`, `safeArea`, `maxLines`, `spokenStyle`, `upcomingStyle` and `renderWord`; `captionPages` takes `maxEm` and makes overlapping pages wait for the page before them; `chunkCaptions`, `serializeSrt` and `serializeVtt` write cues; `captionsFromWhisper`, `captionsFromOpenAi` and `captionsFromElevenLabs` read speech-to-text JSON. Han and Kana text splits per character.
- `install.sh`, `install.ps1` and a release workflow for prebuilt programs. The release binary is stripped of symbols.
- `nsh-motion`: `render -o out.gif` writes an animated GIF. `nsh-media`: `Codec::Gif`, `Container::Gif`, `PixelFormat::Pal8`; `RenderSummary::audio_left_out`.
- `nsh-render`: characters that neither a registered font nor Inter has (emoji, Chinese, Arabic) are drawn with the machine's fonts instead of boxes, with one warning.
- `nsh-motion`: what an app logs (`console.log`, NSH's warnings such as an image path it cannot load) is printed on stderr.
- `nsh-motion`: `--props @file.json` reads the props from a file; `still -o` refuses extensions other than `.png`, `.jpg` and `.jpeg`.
- `nsh-render`: renders start faster: the bundled fonts are parsed once per process, so without `--system-fonts` no painter thread reads the system's font list.
- `nsh-motion`: `--codec hevc-alpha` writes Apple's HEVC with alpha (macOS only: `.mov` with either encoder, `.mp4` with ffmpeg) and keeps the background's transparency; other platforms refuse it. `nsh-media`: `Codec::HevcAlpha`.
- `nsh-motion`: a frame that fails to paint ends the render at once; Ctrl-C ends a `<Video>` decode at once; sound mounted by a scroll is in the mix.
- `nsh-motion`: `--fps N` on `render`, `still` and `frames` overrides the composition's fps. The number of frames stays, so the video gets shorter or longer, and `useVideoConfig().fps` is N.
- `nsh-motion`: `<Still>` (a one-frame composition), `<Loop>`, `<Freeze>`, `series`, `useAnimatedFrame()`, `interpolateColors` and `measureSpring`.
- `nsh-motion`: `registerFont(url)` and font files imported from the app (`.ttf`, `.otf`, `.woff`, `.woff2`). `--system-fonts` on `render`, `still` and `frames` adds the installed fonts as the last fallback.
- `nsh-motion`: scroll views and lists paint at their offset, clipped to their box; an animated `scrollTo` eases out over 300 ms.
- `nsh-scene`: layout animations apply to the frames, insertions and removals after them; a removed view fades out.
- `nsh-motion`: text inputs paint their text, placeholder and bullets, with no caret or selection.
- `nsh-scene`: stacks, screens and modals paint as the views they are; a stack shows only its top screen.
- `nsh-motion`: GPU views. A renderer an app's crate registers (`nsh-gpu`'s `GpuRenderer`, by `registry.gpu_renderer`) draws
  the box of `gpuView("name", { props })` on the GPU, with props and animated props, its events, and its frame time from the
  composition clock. Its frames are composited under the view's children and clipped to its radius. `nsh-scene`:
  `Scene::take_gpu_changes`, `Scene::gpu_views`, `Pixels::premultiplied` (hash version 10). `nsh-render`: `GpuViews`,
  `ERR_RENDER_GPU_VIEW`.
- `nsh-motion`: `preview <entry> --exact` serves the composition on 127.0.0.1 and opens a browser page whose frames are
  painted by the render's own engine, scene and painter. It rebuilds on save and keeps the playhead, and its audio is
  muxed by ffmpeg once per version. `--port` and `--no-open` go with it. Scrubbing back in a long composition steps
  through every frame before the one asked for.
- `nsh-motion`: `preview` takes `--composition`, `--scale` and `--props` only with `--video` or `--exact`, and `--watch`
  and `--quiet` only with `--video`. Other uses are a usage error (exit 2). `--scale` now applies to `--exact` as well.
- `nsh-media`: `encode_png`, `encode_jpeg` and `encode_audio` (an AAC mix of `<Audio>` clips, without video).
- `nsh-motion`: `preview <entry> --target <macos|linux|windows|web>` opens the preview in NSH's host for that platform
  (`nsh run --target`); `--port N` (with `--target web`) picks the web page's port. `--target` and `--video` cannot be
  combined. The window's Ctrl-C message says "press Ctrl-C to stop" for the web target.
- `nsh-motion`: the preview's `Date` reads the playhead's frame time, as a render's does (`tsx/preview.ts`).
- `nsh-motion`: `<Video>` shows the frame of a video file (`.mp4`, `.mov`, `.m4v`, `.webm`) at each composition frame, with
  `trimStart`, `trimEnd`, `playbackRate`, `volume`, `muted` and `resizeMode`. Frames are decoded by ffmpeg 5.1 or newer, from keyframes that open GOPs decode from, with cover art skipped,
  which is needed for `<Video>` even with `--encoder native`. Its sound is mixed as `<Audio>`'s is; a file without an audio track renders silently.
- `nsh-scene`: `ImageItem::pixels` draws pixels in place of a file; their bytes are an `Arc<Vec<u8>>` shared with the decoder,
  and the frame hash covers only their presence and size. `nsh-media`: `Decoders`, `VideoSource` and
  `probe_source` read frames by their timestamps; `MediaError::NoVideoStream`.
- `nsh-motion`: apps with Rust crates (`nsh.json` `"rust"`). `render`, `still`, `frames`, `compositions`, `dev` and
  `preview` build a runner in `<app>/.nsh-motion/runner` with cargo and run the command in it. `Extensions` on
  `RenderJob`, `StillJob`, `FramesJob` and `CompileOptions` carries an app's UI sets; `nsh_motion::cli::run` takes them
  for the command line. `ERR_MOTION_RUNNER` reports a runner that cannot be written, built or started.
- `nsh-motion`: WGSL shaders in compositions. `<Shader>`, `<ShaderEffect>`, `<ShaderTransition>`, `<ScreenEffect>` and
  `<ScreenTransition>` render offscreen on the GPU (wgpu), with `nsh.time`, `nsh.progress`, uniforms, sampled children,
  backdrops and transitions between pictures. A composition with a shader needs a GPU adapter (`ERR_RENDER_SHADER`
  otherwise). `NavShader` (page and dialog transitions) is not drawn.
- `nsh-motion`: `mixBlendMode: plus-darker` is painted, not drawn as normal. Gradient stops outside 0-100% shape the
  colors at the ends, and a zero-length repeating gradient paints the average of its stops.
- `nsh-motion`: views inside `<Text>` take their width in the line and sit on its baseline (SkParagraph placeholders);
  `verticalAlign` is not applied yet.
- `nsh-motion`: variable fonts take the requested weight as their `wght` axis.
- `nsh-render`: text in a box exactly as wide as it measured no longer wraps when that width is a fraction of a point.
- `nsh-motion`: canvas `drawImage` of an SVG honours its source rectangle and the canvas shadow.
- `nsh-media`: the native encoder on Windows (Media Foundation: H.264 and HEVC in MP4, with AAC) and on Linux (GStreamer
  through `gst-launch-1.0`: H.264 and HEVC in MP4, VP9 in WebM with Opus). `--encoder native` uses them; `--encoder auto` uses
  them when ffmpeg is not installed. Windows and Linux mix the audio clips in Rust (48 kHz, symphonia decoding).
- `nsh-motion`: `<Composition background>` sets the scene's clear color to any CSS color. `"transparent"` keeps alpha in PNG,
  ProRes 4444 and VP9 (WebM with a transparent or translucent background).
- `nsh-motion`: JPEG stills (`still -o out.jpg`) and `frames --format jpeg`, with `--quality` 1-100 (default 90). JPEG and the
  codecs without alpha composite each frame over opaque black; the background is already in the frame.
- `nsh-motion`: motion blur. `<Composition motionBlur={{ samples, shutterAngle }}>` and `render|still|frames --motion-blur N
  [--shutter DEG]` average `N` sub-frames per frame across the shutter, in linear light. Off by default.
  `useCurrentFrame()` is fractional under motion blur.
- `nsh-motion`: `transitionSeries` and `transitionSeriesDuration` (`nsh-motion`, `tsx/transitions.tsx`) with fade, slide,
  wipe, zoom and custom transitions.
- `nsh-motion`: Ctrl-C ends a `delayRender` that is never released, with `ERR_MOTION_CANCELLED`; `Driver::set_cancel_check`
  is the hook. A stuck wait used to hold the render for up to 30 s.
- Workspace with `nsh-scene`, `nsh-render`, `nsh-media` and `nsh-motion`.
- `nsh-media`: straight RGBA frames, PNG/JPEG stills, image sequences, an ffmpeg subprocess encoder
  (H.264, HEVC, ProRes 422/4444, VP9) with BT.709 tags and audio muxing, and ffprobe inspection.
- `nsh-motion`: `Cancel` handle on `RenderJob`, `StillJob` and `FramesJob`, and `ERR_MOTION_CANCELLED`. A cancelled
  render stops between frames and returns that error; `partial_path` names the file a video is written to first.
  `Cancel::discard_partial` removes the open partial video; a second Ctrl-C uses it.
- `nsh-motion`: Ctrl-C (and SIGTERM, SIGHUP) stops `render`, `still`, `frames` and `preview` with status 130 and
  removes the partial video. A second Ctrl-C exits at once. ffmpeg runs in its own process group. If a cancelled
  render is still blocked 5 s later, ffmpeg is killed, which ends the write it is blocked in.
- `nsh-motion`: video renders are written to `<name>.partial-<pid>.<ext>` and renamed on success, so a failed render no
  longer leaves a file under the output name.
- `nsh-media`: a native AVFoundation encoder on macOS (`--encoder native`): H.264, HEVC and ProRes 422/4444 through
  AVAssetWriter, with AAC audio. `--encoder auto` uses it when ffmpeg is not installed, so macOS renders need no ffmpeg
  for those codecs.
- `nsh-motion`: `preview <entry>` opens a live preview window (`nsh run`): play, scrub, frame steps, in and out points,
  loop, rates and a composition picker, reloading on save. A `<Player>` component is exported from `nsh-motion/player`.
- Breaking: `preview` without `--video` or `--exact` opens the window. `--watch` and `--quiet` now apply only with `--video`, and `--composition`, `--props` and `--scale` with `--video` or
  `--exact`. The half-scale MP4 stays behind `--video`. Before, `preview <entry> --watch` rendered.
- `nsh-motion init` writes `nsh-motion` and `nsh-motion/player` aliases into `nsh.json`; the first `preview` of an app
  without them adds them, keeping the rest of the file.
- `nsh-motion`: `render` prints a note when `--crf` is ignored because VideoToolbox encodes at a fixed bitrate.
- Dependencies: NSH crates are pinned exactly (`=0.9.0`) in the workspace; `ctrlc` 3 handles Ctrl-C.
- CI: Windows joins the Rust matrix (ffmpeg and LLVM from Chocolatey), the Rust job renders a scaffolded project on each OS after the tests, and a nightly job checks against longbridge/nsh main.
