# Architecture

```
 video.tsx
    │  compile_tsx: rolldown bundle + QuickJS bytecode (seeded Math.random)
    ▼
 nsh-engine LocalEngine ── manual clock, pinned environment ──┐
    │  one MountBatch per commit, per frame                   │  nsh-motion::Driver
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
                        ffmpeg ── rawvideo RGBA → H.264/HEVC/ProRes/VP9 + AAC/Opus
                        AVFoundation (macOS) ── BGRA buffers → H.264/HEVC/ProRes + AAC
```

## Threads

| thread | owns | notes |
|---|---|---|
| engine (`nsh-motion-engine`) | `LocalEngine`, `nsh_scene::Scene`, `SkiaTextEngine`, a preload-only `Painter` | Steps frames **in order from 0**, applies batches, ticks the scene at `k / fps`, builds the display list and sends it to the paint queue. Image decodes are checked here before painting. |
| painters (`nsh-motion-paint-N`) | one `nsh_render::Painter` each, and one blend accumulator | Dequeue lists, paint straight RGBA into a fresh buffer (or average a frame's sub-frame lists), hand it to the sink. A `Painter` owns Skia objects and is created inside the thread. |
| pump (`nsh-motion-pump`) | `OrderedWriter` | Writes frames to the encoder (ffmpeg, or AVFoundation on macOS) strictly by output index. A frame whose display-list hash equals the previous painted frame's is not repainted: the pump repeats the previous pixels. |
| writer (`nsh-media-writer`) | ffmpeg's stdin, or the AVAssetWriter | Owned by `OrderedWriter`; drains ffmpeg's stderr on its own thread. The native encoder runs on this thread too and interleaves audio with video. |
| caller | the progress callback | Receives an event per stepped frame and per written frame. |

All handoffs are bounded channels, so a slow encoder back-pressures the painters and the engine
instead of buffering a whole video in memory. `force`/`--concurrency` only changes how many painters
exist; it never changes the frame content.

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

## Motion blur

With motion blur on, the engine steps each frame `samples` times, at the sub-frame offsets of its shutter, and
builds one display list per sub-frame. The held-frame key is the blake3 digest of those list hashes in order, so a
frame repeats only when every sub-frame repeats. A frame whose sub-frames all hash alike is painted from one list,
as without blur. Otherwise each run of equal consecutive lists is painted once and the painter averages the runs
(`blend` in `crates/nsh-motion/src/render.rs`): premultiplied, linear-light sums in `u32`, then un-premultiplied and
encoded with a fixed sRGB table. Each painter owns its accumulator, so memory stays bounded and the output does not
depend on the painter count.

## Backgrounds and alpha

The list's background is the scene's clear color and is part of the hash. The painter reads back straight RGBA, so
a transparent background keeps its alpha. Outputs without alpha (JPEG, H.264, HEVC, ProRes 422) composite each frame
over opaque black, in `nsh_media::flatten_over_black`, before the frame is written. The painter clears to the
background, so a translucent background is already in the frame with its alpha: compositing over black yields its
colour once, not twice.

## Audio

ffmpeg's inputs are fixed when it starts, so clips must be known before the first frame is encoded. The native
encoder builds its audio composition at the same point.
`<Audio>` registers a clip when the component mounts, which can be inside a `<Sequence>` that shows
much later. Video renders therefore make a cheap engine-only pre-pass over 0..duration-1 to collect
`driver.audio_clips()`; painting then runs a second engine from frame 0. File paths resolve against
the entry's app directory; `http(s)` and `data:` sources are rejected with a clear error.

## Preview window

`nsh-motion preview <entry>` puts its files inside the entry's app: `.nsh-motion/nsh-motion/` holds the authoring
modules, the player and `preview.ts`, and `.nsh-motion/preview-<hash>.tsx` imports the preview module and then the
entry. The app's `nsh.json` gets two aliases, `nsh-motion` and `nsh-motion/player`, which point at those modules; nsh
takes the user's directory as the app, so assets, theme, locales, packages and hot reload work as they do for it. The
window's `<Composition>`s register instead of mounting: the first one registered shows the window (`previewOwner` in
`tsx/host.ts`), and a composition that unmounts removes itself. The playhead is a top-level signal in `tsx/preview.ts`,
so a reload of the composition keeps it. The stage renders the selected composition with its clock set from the
playhead, so `<Sequence>`, `<Loop>` and `<Freeze>` run unchanged. The preview posts nothing to a host. The playhead
arithmetic is pure (`tsx/playback.ts`).

A render still builds its own scratch app. Its bundle carries no player code and no `nsh/base`: the player is reached
only through the `nsh-motion/player` alias, which a render points at a copy it writes and imports only on use. `host.ts`
and `index.tsx` gained the registry and the preview branch, which a render never runs.

## Apps with Rust crates

The binary links nsh/base only, so an entry that imports an app's own crate cannot bundle in it. For an app whose
`nsh.json` has `"rust"`, `runner.rs` writes `<app>/.nsh-motion/runner`: a package with its own `[workspace]`, the app's
crates as path dependencies named `app_<package>`, and nsh-motion by path. Its `main.rs` calls `nsh_motion::cli::run` with
`Extensions::default()` and each crate's `__nsh_native_module()`, the UI set `#[native_module]` makes at the crate root.
A command on such an entry builds that runner with `cargo build --release` (cargo's JSON messages name the binary), then
runs the binary with the same arguments and `NSH_MOTION_RUNNER=1`, which stops it from building again. The runner's files
are rewritten only when their text changes, so cargo's fingerprints hold.

The UI sets reach the bundle (`CompileOptions::extensions`: the bytecode and the bundler's `ui_sets`) and the engine from
the same `Bundle`, so the engine serves the sets the entry was compiled against. Ctrl-C reaches the runner from the
terminal, and the parent waits for it and passes its status on. After an interrupt the child gets 5 s to end, then SIGINT,
then 5 s more before it is killed; cargo is handled the same way during the build. The parent always reaps the child.

`AssetResolver` (`assets.rs`) resolves `asset:/` paths for the engine, the painter and the audio mixer: a UI set's file
is read from its source path, and any other path from the app's directory. The runner links nsh-core with its
`declarations` feature, which keeps those source paths in a release build.

## Crates

| crate | role | depends on |
|---|---|---|
| `crates/nsh-scene` | Retained tree, display list, animation evaluation, stable frame hash | `nsh-core`, `blake3` |
| `crates/nsh-render` | `SkiaTextEngine` (measurement/layout) and `Painter` (CPU raster, straight RGBA) | `nsh-core`, `nsh-scene`, `skia-safe` |
| `crates/nsh-media` | PNG stills, ffmpeg encoder subprocess, native AVFoundation encoder (macOS), ordered writer, audio muxing, ffprobe | `png`, `jpeg-encoder`, `serde_json`; on macOS the `objc2` family and `block2` |
| `crates/nsh-motion` | TSX bundling, frame driver, render pipeline, CLI | all of the above, `nsh-engine`, `clap` |

The authoring module lives in `tsx/` and is embedded into the binary (`include_str!`) and extracted
into a scratch app for every build, so a bare `import … from "nsh-motion"` resolves without a
package install. Fonts are bundled in `crates/nsh-render/fonts` (Inter, SIL OFL); system fonts are
off unless `--system-fonts`.

## Threading and safety invariants

- `DisplayList` and every frame buffer cross threads; `Painter`, `SkiaTextEngine` and `Scene` do not.
- `Scene::display_list()` evaluates animation bindings before building the list, so the list matches
  the last `Scene::tick`.
- The engine is the only source of frame indices; painters and the pump never invent or reorder
  composition frames.