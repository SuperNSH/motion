# Architecture

```
 video.tsx
    │  compile_tsx: rolldown bundle + QuickJS bytecode (seeded Math.random)
    ▼
 nsh-engine LocalEngine ── manual clock, pinned environment ──┐
    │  one MountBatch per commit, per frame                   │  supermotion::Driver
    ▼                                                         │
 nsh-scene Scene ── retained tree + nsh_core Animator ────────┘
    │  Scene::apply(batch) → Scene::tick(t) → Scene::display_list()
    ▼
 DisplayList (Send, painter-agnostic, stable blake3 hash)
    │  bounded channel, one list per frame
    ├──────────────┬──────────────┬──────────────┐
    ▼              ▼              ▼              ▼
 painter 0      painter 1      painter 2      painter 3      nsh-render::Painter
 (Skia CPU)     (Skia CPU)     (Skia CPU)     (Skia CPU)     one per thread, not Send
    └──────────────┴──────┬───────┴──────────────┘
                          ▼
                    frame pump ── reorders, repeats held frames
                          ▼
                 nsh_media::OrderedWriter
                          ▼
                        ffmpeg ── rawvideo RGBA or NV12 → H.264/HEVC/HEVC with alpha/ProRes/VP9 + AAC/Opus (NEON/AVX2 SIMD NV12)
                        AVFoundation (macOS) ── BGRA CVPixelBuffers (aarch64 NEON swizzle/premul) → H.264/HEVC/HEVC with alpha (.mov)/ProRes + AAC
                        Media Foundation (Windows) ── NV12 buffers → H.264/HEVC + AAC, MP4
                        GStreamer (Linux) ── NV12 on stdin → gst-launch-1.0 → H.264/HEVC/VP9 + AAC/Opus
```

## Threads

| thread | owns | notes |
|---|---|---|
| engine (`supermotion-engine`) | `LocalEngine`, `nsh_scene::Scene`, `SkiaTextEngine`, a preload-only `Painter` | Steps frames **in order from 0**, applies batches, ticks the scene at `k / fps`, builds the display list and sends it to the paint queue. Image decodes are checked here before painting. |
| painters (`supermotion-paint-N`) | one `nsh_render::Painter` each, and one blend accumulator | Dequeue lists from the queue every segment shares, compute tight `SaveLayer*` device bounds (`bounds.rs`), draw filtered layers through a per-painter cache keyed by their content and scale (`layer_cache.rs`, 32 entries, 64 MB; a miss and a hit draw the same cached image, so output does not depend on hits), cache unchanged balanced display-item prefixes as `surface.image_snapshot()` (`PrefixSnapshot`, restoring via `BlendMode::Src` before painting trailing items), share decoded images (`ImageStore`, 512 MB) and fonts (64 MB cache), paint into a pooled buffer (straight RGBA, or BT.709 NV12 via NEON/AVX2 SIMD for opaque 4:2:0 video), or average a frame's sub-frame lists (on the GPU, a wgpu compute pass sums eight sub-frame textures at a time with the CPU blend's integer linear-light math from `nsh_render::blend`, and 4:2:0 output is converted on the GPU), and hand it to the sink. A repeated display list reuses the last 64 painted frames (up to 512 MB). A `Painter` owns Skia objects and is created inside the thread. |
| pump (`supermotion-pump`) | `OrderedWriter` | Writes frames to the encoder (ffmpeg, or the platform's native encoder) strictly by output index. A frame whose display-list hash equals the previous painted frame's is not repainted: the pump repeats the previous pixels. |
| writer (`nsh-media-writer`) | ffmpeg's stdin, or the native encoder | Owned by `OrderedWriter`; drains ffmpeg's stderr on its own thread. The native encoder runs on this thread too and interleaves audio with video. Media Foundation starts COM and Media Foundation on this thread, with the first frame. |
| caller | the progress callback | Receives an event per stepped frame and per written frame. |

All handoffs are bounded channels, so a slow encoder back-pressures the painters and the engine
instead of buffering a whole video in memory. With `--segments` the segments share the painter queue,
the engine routes each frame to the encoder that owns it, and at most N encoders run at once; adding `--cache [DIR]`
(default `.supermotion/cache/segments`) hashes normalized bundle bytes, canonical `props` JSON, composition id, segment
frame range, dimensions, scale, fps, codec, rate-control/encoding flags, background alpha, motion blur, container
extension and a `fonts/` fingerprint (`segment_cache_key`) with `blake3`, reusing matching segment files directly and
committing misses atomically via temp file + rename (bypassed when `--frame-hashes` is set). `--timings <PATH>`
(`Profiler`) writes JSON stage durations (`bundle_ms`, `audio_prepass_ms`, `step_ms`, `paint_ms`, `encode_ms`,
`total_ms`) plus frame, held-frame and `cache_hits` counts, and hidden `--encoder null` (`LaneTarget::Null` /
`pump_null`) drains ordered frames without an encoder to benchmark pipeline throughput.
`--concurrency` only changes how many painters exist; it never changes the frame content.

## Why one engine and N painters

The engine's work is a small part of a frame: G1 measured 0.008 ms/frame for native animation and
0.2 ms/frame for a 20-card JS-driven scene, while G2 measured ~11 ms/frame for CPU Skia at 1080p.
Splitting the engine across workers would require replaying frames from 0 (the only byte-identical
plan for NSH 0.9.0), which does not improve the critical path. One engine produces display lists;
painting, readback and encoding scale with threads.

## Determinism

- The scene owns the `nsh_core::Animator` and ticks it at exactly `k / fps`; the driver runs with
  `track_animations: false` and receives the scene's finished animations, so promise-chained
  animations resolve in the same frame.
- Painter threads receive complete display lists. They never see engine state, node ids or clock
  time, and each has its own Skia surface. The display-list hash ignores `NodeId`s.
- The pump assigns output indices in composition order regardless of which painter finished first.
- `--frame-hashes` writes a blake3 digest of every frame's straight RGBA. `--concurrency 1` and
  `--concurrency 4` produce identical files, and their decoded ffmpeg `framemd5` streams match.

## Held frames

A static composition would repaint identical pixels for every frame. The engine compares each
display list's stable hash with the previous **painted** frame's; when they match it dispatches a
held frame instead of a paint task. The pump writes the previous frame's pixels again at the new
index. A 20-frame static clip paints once and writes 20 frames.

Dedupe only applies to video. PNG stills and sequences always paint, because each file must exist.

## Layout animation, scrolling and inputs

The scene applies the batch's `LayoutAnimation` to the frames, insertions and removals after it, within the
batch only. A removed view stays in the tree and fades out (a `Live`); when it finishes, `Scene::tick`
deletes it with its subtree. An id the core deletes is re-keyed, so the core may reuse it at once.

A scroll view clips and offsets its children, and keeps the core's raw offset, which includes its content
inset; the engine is told the offset without it (UIKit's `contentOffset`). An animated `ScrollTo` eases out
over 300 ms of the scene's clock, as the core's `ease_out` does, stepped in `Scene::tick`.

The engine hears of a scroll at once. In each sub-frame, after `Scene::tick`, the driver reports the changed
offsets (`Scene::take_scroll_events`, `Driver::report_scroll`) and settles the engine at the same time
(`Driver::settle_batches`), so the cells the new offset shows are applied and the sub-frame paints them. This
repeats while a settle reports new offsets, at most 4 rounds; a sub-frame without a scroll change does nothing extra.

## Shaders

A shader view is a display item, not a platform view. `ShaderFill` draws the program over the box, under the children,
clipped to the rounded box. A `SaveLayerShader` … `RestoreLayer` pair holds the children of an effect or a transition:
the painter paints them into a transparent offscreen picture of the box and its overflow, and the program's frame
replaces them. A screen layer wraps the whole frame. A transition's list keeps the picture of its children from the
moment it starts (the whole screen, for a screen transition), so painters need no state between frames.

The program runs on the process's shared wgpu device (`SharedGpuContext`), the one Skia Ganesh and Scene3D use too.
`nsh_render::Gpu` opens it at the first shader a job needs, so a composition without shaders opens no device for them.
Painters share it: each one builds its own pictures, submits work, and polls on its own `submission_index`
(`PollType::Wait`). On Vulkan the queue lock covers only the submit, never the wait. Each frame runs inside a validation
error scope, which wgpu keeps per thread, so one painter's GPU error never fails another painter's frame. A program's pipeline is compiled once per program and kept. On the CPU painter
frames are premultiplied RGBA8, read back as the painter's input. On the GPU painter a frame stays a wgpu texture that Ganesh
borrows (`RenderedFrame::GpuTexture`), and the pictures a program reads are painted by Ganesh into wgpu textures, so nothing is
read back.

The hash covers each program's hash, its uniform words, its box, scale, progress, overflow and render scale, its
transition's picture, and `nsh.time` only for a program that reads it. A still shader's held frames repeat.
Determinism holds on one machine for any worker count. Two GPUs may round the same program differently (the output is
8 bits per channel), so the frames of a render differ between them, not between runs.

Readiness is decided on the engine thread, before the frame is built. When a fill or an effect is mounted with a new
source revision, the render compiles its pipeline (`Gpu::prepare`) and reports the first frame to the engine right after
that batch's tick, so `onReady` runs before the next frame. It does not wait for a paint. A program the device refuses
fails the render with `ERR_RENDER_SHADER`. A machine without a GPU adapter fails the first render
that holds a shader, checked once per job on the engine thread, with the same code. `Environment::shaders` stays `true`
on every machine, so `shadersAvailable()` says `true` there too; the render fails instead.

## GPU views

A GPU view is an app's `GpuRenderer` (`nsh-gpu`). `nsh-scene` keeps the source of each view's renderer and queues the
changes in mount order (`Scene::take_gpu_changes`: `Set`, `Props`, `Number`, `Color`, `Remove`); an animated prop is queued
when its value changes at a tick. The scene paints a `DisplayItem::Image` keyed `asset:/.supermotion-gpu/<id>` under the view's
children. `crates/supermotion/src/gpu_views.rs` runs on the engine thread for every sub-frame, painted or not: it applies the
changes, draws the due views with `nsh_render::GpuViews` (the frame time is the composition time since the renderer was set),
reports their events to the engine, and replaces each picture with the view's last frame. Views draw on
`SharedGpuContext`, holding its queue lock while their renderers run, into premultiplied RGBA8 textures. A frame's pixels
are a lazy `PixelBytes`: the GPU painter borrows the texture through `GpuViewTextures` and never reads it back, while a CPU
painter's first load copies it out once. Each draw takes a key `gpu-view:<n>` from a counter shared by the process, so a
held frame keeps its key and pixels and the frame cache still hits, and two frames never share a key. The key does not
reach the pixels, so frames stay byte-identical for any worker count. `--renderer auto` paints a frame that shows a view
on the GPU.

## Audio

ffmpeg's inputs are fixed when it starts, so clips must be known before the first frame is encoded. The native
encoder builds its audio composition at the same point.
`<Audio>` registers a clip when the component mounts, which can be inside a `<Sequence>` that shows
much later. Video renders first check `bundle_may_emit_audio(&bundle)` (whether Rolldown retained the
`"supermotion:audio"` clip poster); only unmuted video renders whose bundle can emit audio run the cheap
engine-only `collect_audio` pre-pass over 0..duration-1 before painting starts from frame 0, while silent
compositions skip the pre-pass completely.

The Windows and Linux native encoders mix the clips in Rust (`crates/nsh-media/src/mix.rs`). Each clip is decoded with symphonia
(the MP3 and Vorbis decoders trim their own encoder delay; MP4 edit lists are read by `mp4.rs`), resampled to 48 kHz with a Kaiser-windowed sinc kernel, downmixed to stereo and summed at its
volume, as ffmpeg's `amix` with `normalize=0` sums them, then run through a lookahead limiter with a -1 dBFS ceiling that matches the `alimiter` at the end of the ffmpeg graph. A changed speed goes through a cubic varispeed and a WSOLA time stretch (`stretch.rs`); voice ducking is a raised-cosine envelope over the merged voice spans (`duck.rs`). Only the clips that are playing are open. Media Foundation's audio runs on its own thread, which writes the mix as fast as the writer accepts it; GStreamer reads a WAV file that holds
the whole mix, written before the pipeline starts. The macOS native encoder (`apple/audio.rs`) decodes and resamples
each clip with its own `AVAssetReader` (48 kHz stereo float, the clip's pieces placed on an `AVMutableComposition`
timeline) and sums them in Rust with the same volume, envelope and 5 ms cut-edge de-click fades as `mix.rs`, then the same
-1 dBFS lookahead limiter (`master.rs`), so all three native mixes are mastered alike; `AVAudioMix` volume ramps are not used because AVFoundation slews every
volume change over about 50 ms. Its audio track ends with the last clip rather than at the video's end. File paths resolve against
the entry's app directory; `data:` sources are rejected with a clear error, and `http(s)` sources download into the content cache only with `--allow-network`.

## Video clips

`<Video>` renders an `<Image>` from an `asset:/` URL that the access check accepts: `asset:/.supermotion-video/<t>/<src>`,
`t` in whole microseconds and `src` the clip's source escaped into one path segment. On the engine thread,
`crates/supermotion/src/video.rs` resolves each such item after `Scene::display_list()`: it finds the frame of the file
at that time, sets `ImageItem::pixels` and `natural_size`, and renames the key to the file and frame
(`supermotion-video:<path>#<frame>@<len>-<mtime>`). Equal keys are equal pictures, so a composition frame that shows the same
source frame hashes alike and repeats as a held frame.

`nsh_media::Decoders` reads the frames. Each file is probed once: ffprobe lists the presentation time of every frame,
and frame `k` is the `k`-th of them, so the file's own timeline is kept. A frame is read forward from the last one
decoded when it is near. Otherwise the decoder starts at the keyframe before the last keyframe at or before the frame
(seeking to the midpoint before that keyframe, minus the file's start time) and reads on; that keyframe order is what
open GOPs need. Both give the same bytes. The pool runs six ffmpeg processes over all clips; a frame that needs more
may open up to 24, and a decoder no pass has used for 30 passes ends. Each decoder reads on its own thread, up to six
frames ahead of the frame the engine took last, through a bounded channel. The frames queued across the running decoders
take about 32 MB (fewer frames for larger pictures and when more decoders run), so the engine waits only for a frame
that is not read yet. A decoder also keeps the frames it has passed, up to 32 MB (at least the last frame), so a short step back costs no decode.
A read whose ffmpeg is killed by a cancel fails with an error. A panicked read-ahead thread is an error, not the end of
the clip. Cover art (`attached_pic`) is not a video stream.
A file whose packets carry no times is timed by the decoder at probe time, which decodes the file once. A file with no
container duration (animated WebP and APNG) has its length from its last frame time plus that frame's own delay (the
last packet's duration), as `media_info` reads it.
Only the paint pass decodes frames: the audio pre-pass starts no ffmpeg for pictures. `DisplayList::hash` covers an
image's pixels by presence and size only, which is why the key names them. The painter shares the pixel bytes with
Skia and draws a pixel image smaller than it is with mipmaps.

## Preview window

`supermotion preview <entry>` puts its files inside the entry's app: `.supermotion/supermotion/` holds the authoring
modules, the player and `preview.ts`, and `.supermotion/preview-<hash>.tsx` imports the preview module and then the
entry. The app's `nsh.json` gets two aliases, `supermotion` and `supermotion/player`, which point at those modules; nsh
takes the user's directory as the app, so assets, theme, locales, packages and hot reload work as they do for it. The
window's `<Composition>`s register instead of mounting: the first one registered shows the window (`previewOwner` in
`tsx/host.ts`), and a composition that unmounts removes itself. The playhead is a top-level signal in `tsx/preview.ts`,
so a reload of the composition keeps it. The stage renders the selected composition with its clock set from the
playhead, so `<Sequence>`, `<Loop>` and `<Freeze>` run unchanged. The preview posts nothing to a host. The playhead
arithmetic is pure (`tsx/playback.ts`).

`tsx/native-studio.tsx` is the window's view: a top bar, the stage, a dock and a sidebar. The stage draws the
composition through `CompositionStage`, then the overlay layers and the guides in a sibling view over it, all inside
one scaled, clipped frame. Overlay layers are a signal the window owns (`createStudio`), in composition pixels and
frames; they are not written back to the entry. `<Sequence>` adds its span to `previewSequences` (`tsx/host.ts`) while
the app is the preview, which the dock shows as a row per sequence; a render never registers one.

A render still builds its own scratch app. Its bundle carries no player code and no `nsh/base`: the player is reached
only through the `supermotion/player` alias, which a render points at a copy it writes and imports only on use. `host.ts`
and `index.tsx` gained the registry and the preview branch, which a render never runs.

For audio playback, `preview::prepare` (`prepare_entry_audio`) scans the entry's compositions (`detect_all_audio`) and
pre-mixes audible tracks into `.supermotion/audio/preview-<stem>-<index>.wav` via `mix_preview_audio` (using ffmpeg when
installed, or `mix_wav_clips_to_file` at 48 kHz stereo PCM16 in Rust), writing `.supermotion/preview-audio-<stem>.ts` to
register `globalThis.__superMotionPreviewAudio` before the entry loads. Inside NSH, `tsx/player.tsx` plays that WAV (or
an explicit `audioSrc`) via NSH's `AudioPlayer`, syncing seeks within `0.18 s` drift, `0.5..=2.0` playback rates, volume
and mute controls; `preview.rs` also provides host-side `PreviewAudioPlayer` (`AudioBackend::{Afplay, Ffplay}`, slicing
WAV frames for `afplay` seeks or using `-ss`/`-volume`/`atempo` for `ffplay`).

## Exact preview

`supermotion preview <entry> --exact` runs the render's own pipeline behind a small HTTP server on 127.0.0.1
(`crates/supermotion/src/exact.rs`; the page is `exact.html`). Each composition has a stage thread that manages a pool of
up to 8 `Engine` checkpoints (`Stepper` + `FramePainter`), an in-memory display-list cache (`SteppedCache`: up to 64 MiB
/ 512 `CachedStep` entries repainted directly via `cached_painter` without re-stepping JS), and an encoded frame LRU
(`CACHE_BYTES`: 256 MB, keyed by version, composition, frame, scale and format). `Stepper::step` is the per-frame loop of
`render::run`, so a frame in the page is the exact frame a render writes.

To make backward scrubbing instantaneous without losing determinism, each stage selects the closest engine checkpoint at
or before the requested frame, captures a 16-frame lookbehind window of display lists when seeking backwards, and while
idle (for compositions longer than 32 frames) incrementally advances background checkpoints across gaps in 8-frame chunks.
Of requests queued behind a stage, the newest is answered and older superseded requests receive 204 so the page retries quietly;
while idle, the stage also prefetches up to 30 frames past the last answered frame. Backward seeks produce pixels
bit-identical to forward playback (including with motion blur).

A save rebuilds on a worker after a 100 ms debounce. A successful build starts a new version and retires the stages; a failed
one keeps the version and sets the error. Frame and audio URLs carry the version, so a stale page gets 410 from the audio, timeline, waveform and inspect routes; the frame route answers 204 with `Retry-After`, and the page refreshes its state. The audio is
one file per version and composition, `.m4a` or `.wav`, made by the render's audio pass. Props are posted to `POST /api/props`
and rebuild the composition; the console and timeline come from `/api/state` and `/api/timeline`, which only a studio build records.

`--host` binds another address; on a non-loopback address the Host check also takes IP literals. `/api/waveform` reads
the version's WAV into peak and RMS buckets (`waveform.rs`). `/api/inspect` steps the composition on its own
inspector thread at scale 1, keeps that stepper for the next frame forward, and turns the frame's `DisplayList` into a
pre-order node list with composition-space bounds (`inspect.rs`); a pick is the last-painted leaf under the point.
`POST /api/render` runs `render::render` on a thread with the server's renderer, fonts and motion blur, one at a time;
its output and props saves go through `project_path`, which refuses `..`, absolute paths and symlinks out of the
entry's directory. The watcher ignores the render's output and its partial file, so a render does not rebuild.

## Apps with Rust crates

The binary links nsh/base only, so an entry that imports an app's own crate cannot bundle in it. For an app whose
`nsh.json` has `"rust"`, `runner.rs` writes `<app>/.supermotion/runner`: a package with its own `[workspace]`, the app's
crates as path dependencies named `app_<package>`, and supermotion by path. Its `main.rs` calls `supermotion::cli::run` with
`Extensions::default()` and each crate's `__nsh_native_module()`, the UI set `#[native_module]` makes at the crate root.
A command on such an entry builds that runner with `cargo build --release` (cargo's JSON messages name the binary), then
runs the binary with the same arguments and `SUPERMOTION_RUNNER=1`, which stops it from building again. The runner's files
are rewritten only when their text changes, so cargo's fingerprints hold.

The UI sets reach the bundle (`CompileOptions::extensions`: the bytecode and the bundler's `ui_sets`) and the engine from
the same `Bundle`, so the engine serves the sets the entry was compiled against. Ctrl-C reaches the runner from the
terminal, and the parent waits for it and passes its status on. After an interrupt the child gets 5 s to end, then SIGINT,
then 5 s more before it is killed; cargo is handled the same way during the build. The parent always reaps the child. The command ends with the child's own status; a child that a signal ended gives 130
after an interrupt, and 1 otherwise.

`AssetResolver` (`assets.rs`) resolves `asset:/` paths for the engine, the painter and the audio mixer: a UI set's file
is read from its source path, and any other path from the app's directory. The runner links nsh-core with its
`declarations` feature, which keeps those source paths in a release build.

## Crates

| crate | role | depends on |
|---|---|---|
| `crates/nsh-scene` | Retained tree, display list, animation evaluation, stable frame hash | `nsh-core`, `blake3` |
| `crates/nsh-render` | `SkiaTextEngine` (measurement/layout), `Painter` (CPU raster, tight layer bounds, static-prefix pixel snapshot cache, `ImageStore`) and `Gpu` (shader programs, wgpu per-submission waits) | `nsh-core`, `nsh-scene`, `nsh-gpu`, `skia-safe`, `wgpu`, `pollster`, `blake3` |
| `crates/supermotion-3d` | CPU PBR rasterizer with a shadow map and, behind `gpu`, a wgpu renderer (2048² PCF shadow map, MSAA, ACES) whose texture Ganesh draws directly; glTF loader (PNG/JPEG/WebP textures, sampler wrap/filter, `alphaMode`, animation clips and skins posed by `ModelAsset::evaluate`), extruded `skrifa` multiline & custom-font `Text3D` | `glam`, `gltf`, `image`, `image-webp`, `base64`, `skrifa`, `serde_json`, `rayon`, `wgpu` (`gpu`) |
| `crates/nsh-media` | PNG/JPEG/WebP stills, ffmpeg encoder subprocess, native encoders (AVFoundation with `aarch64` NEON BGRA fill in `apple.rs`, Media Foundation on Windows, `gst-launch-1.0` on Linux), audio mixer (`mix.rs`) and master limiter (`master.rs`), SIMD NEON/AVX2 NV12 conversion (`yuv.rs`), ordered writer, ffprobe | `png`, `jpeg-encoder`, `serde_json`; `symphonia` on Windows and Linux (and in the tests on macOS); on macOS the `objc2` family and `block2`; on Windows the `windows` crate |
| `crates/supermotion` | TSX bundling (`<Layer>` and authoring modules), frame driver, render pipeline (`--timings`, `--cache`, `--encoder null`), segmented encode, 3D scene/font loader & kit (`PNG`/`JPEG`/`WebP` `material.map`, multiline/custom-font `Text3D`), `review` (`check`, `strip --onion`, `diff`, `bench`), native preview audio (`AudioPlayer` & `PreviewAudioPlayer`), `fonts`/`cache` CLI (`--json`), 12-tool stdio `mcp`, checkpointed `exact` studio, CLI | all of the above, `nsh-engine`, `clap` |

Release binaries build with thin LTO (`lto = "thin"`, `codegen-units = 1`, `strip = "symbols"` in `Cargo.toml`).

The authoring module lives in `tsx/` and is embedded into the binary (`include_str!`) and extracted
into a scratch app for every build, so a bare `import … from "supermotion"` resolves without a
package install. `tsx/geo.tsx` bounds map/globe projections, country fills, graticule lines, `Path2D` country/globe
outlines, routes and diagram layouts in deterministic LRU caches (normalizing `-0` keys, plus per-mount layout caches
in `Gantt` and `CycleDiagram`) so repeated frames skip re-projection and path reconstruction. Fonts are bundled in
`crates/nsh-render/fonts` (Inter, SIL OFL); system fonts are off unless `--system-fonts`.

## Threading and safety invariants

- `DisplayList` and every frame buffer cross threads; `Painter`, `SkiaTextEngine` and `Scene` do not.
- `Scene::display_list()` evaluates animation bindings before building the list, so the list matches
  the last `Scene::tick`.
- The engine is the only source of frame indices; painters and the pump never invent or reorder
  composition frames.