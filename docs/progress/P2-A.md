# P2-A — Render pipeline + CLI (M2 orchestrator, M3 audio, M5 CLI)

Status: **done**. Date: 2026-12-10. Repo `/Users/hmziq/nsh/motion`, branch `master`, not committed.
Owner: `t17y` / P2-A. Gates at the bottom; every command there was run.

## What was built

### `crates/supermotion/src/render.rs` — the pipeline

```rust
pub struct RenderJob { entry, composition, output, codec, crf, bitrate, hardware, frames,
                       concurrency, scale, props, frame_hashes }
pub fn render(job, progress) -> Result<RenderSummary, Error>   // frames, painted, deduped, elapsed, fps, output
pub struct StillJob  / render_still  -> StillSummary { frame, path, width, height, elapsed }
pub struct FramesJob / render_frames -> FramesSummary { frames, dir, elapsed }
pub fn compositions(entry) -> Result<Vec<CompositionMeta>, Error>
pub struct FrameRange { start, end } // inclusive; FrameRange::new validates
pub struct Progress { frame, total, painted, deduped } // Progress::done()
```

Threads: engine (`supermotion-engine`), N painters (`supermotion-paint-N`), a frame pump
(`supermotion-pump`), nsh-media's writer and ffmpeg's stderr thread, plus the caller's progress callback.

- Engine thread compiles the entry, starts one `Driver` with `SkiaTextEngine::new()` and
  `DriverOptions { track_animations: false }`, selects the composition, applies each batch to one
  `nsh_scene::Scene`, ticks at `k/fps`, reports the scene's finished animations, and sends each
  `DisplayList` on a bounded queue. Frames are stepped from 0 even for `--frames a-b`; frames before
  `a` are stepped and ticked but not painted.
- Image gate: a `Painter` on the engine thread (asset root set) calls `preload` whenever a display
  list carries a new image key; a decode failure fails the render with `ERR_RENDER_IMAGE_DECODE`.
  The driver's `set_ready_hook` is wired to the preload state. **Limitation:** P1-D's hook runs
  after `drain` but before `step` returns the batches, so it cannot see a brand-new image; the
  meaningful check is the synchronous preload right after the list is built (documented in code).
- Held frames: `DisplayList::hash()` equal to the previous **painted** frame's → a `Duplicate`
  task instead of a paint task. The pump writes the previous frame's pixels again at the new index,
  so a static clip costs one paint and N-1 memcpys, not N repaints.
- Painters construct their own `Painter` inside the thread, set the bundle's asset root (needed for
  `asset:/…` keys when the core hands no bytes), paint straight RGBA, and send `Frame`s to the pump.
- Pump: reorders by composition index, maps absolute indices to 0-based encoder indices (important
  for `--frames a-b`), holds the last painted frame for duplicate runs, hashes frames when
  `--frame-hashes` is set, and forwards to `nsh_media::OrderedWriter`.
- `--scale` is the engine's and the scene's pixel ratio, so everything — layout rounding, text
  `TextItem::scale`, surface size — scales together.
- `--props` is sent before selection (`Driver::set_props`, a host message); the authoring module
  merges it over `defaultProps`.
- Audio: a cheap engine-only pre-pass steps the whole duration to collect `driver.audio_clips()`
  (a clip inside a `<Sequence>` only registers when that sequence shows), then the real pass
  renders. `src` resolves against the bundle's asset root (the entry's app directory); `asset:/…`
  is stripped; `http(s)` and `data:` are rejected with clear messages. The enclosing sequence's end
  caps the source trim.
- Progress events are aggregated on the caller's thread and passed to the callback; hashes are
  written at the end as `00000 <64 hex>` lines.

### CLI `src/cli.rs` + `src/main.rs` (clap derive)

`init [dir] [--force]`, `render`, `still`, `frames`, `compositions`, `inspect`, `preview [--watch]`,
and the existing `dev`. Render flags: `-o`, `--composition`, `--codec h264|hevc|prores|prores4444|vp9`,
`--crf`, `--bitrate` (`12M`, `8000k`, bps), `--hardware auto|software|videotoolbox`, `--frames A-B`,
`--concurrency`, `--scale`, `--props JSON`, `--frame-hashes PATH`, `--quiet`. Errors print the stable
code and exit 1; clap usage errors exit 2.

`preview` renders an H.264 half-scale MP4 with `Hardware::Auto` (VideoToolbox on macOS) to
`$TMPDIR/supermotion/preview-<pid>.mp4`, opens it with `open`/`xdg-open`/`cmd /C start`, and
`--watch` polls the entry's directory (recursive, depth 8, skipping `out`, `target`,
`node_modules`, `.git`) and re-renders on an mtime/size change.

### `src/init.rs` + `templates/`

`init` writes `video.tsx`, `nsh.json`, `README.md`, `.gitignore`; refuses to overwrite any of them
without `--force`. The demo composition is 1920×1080 at 30 fps for 150 frames: gradient background,
a spring-entrance headline, six staggered cards (each a spring), a frame counter, an eased progress
bar, and a `<Sequence>` lower-third from frame 90. It uses `interpolate`, `spring`, `stagger`,
`Easing.inOut(Easing.cubic)` and `Easing.out(Easing.cubic)`.

### Examples

- `examples/hello/video.tsx` — the init template, with its `nsh.json`.
- `examples/showcase/video.tsx` (+ `nsh.json`, `assets/orb.png` 27 KB, `assets/tone.wav` 96 KB):
  imported image, gradients, borders, box shadows, transforms, opacity, a Sequence lower-third and
  `<Audio>`. Both assets were generated with ffmpeg (`gradients`, `sine`+`afade`; see the report).

### Tests (`crates/supermotion/tests/render.rs`, 12)

- `renders_every_frame_as_h264_yuv420p` — 10-frame range → ffprobe: h264, 320×180, yuv420p, 10
  decoded frames, 30/1, BT.709, no audio.
- `held_frames_are_written_without_repainting` — 20-frame static clip: `painted == 1`,
  `deduped == 19`, the file still has 20 frames.
- `still_matches_known_pixels` — exact RGBA at four known coordinates (red column, green and blue
  quadrants, last row).
- `a_frame_range_steps_the_engine_from_zero_and_hashes_each_frame` — `--frames 5-7` → 3 decoded
  frames and three hash lines `00005..00007`.
- `the_worker_count_does_not_change_a_pixel` — 1 vs 4 painters, software encoder: identical RGBA
  hash files and identical `ffmpeg -f framemd5` output.
- `audio_clips_are_muxed` — ffmpeg-generated WAV in a temp app; `probe.has_audio`.
- `init_scaffolds_a_project_that_renders` — scaffold, overwrite refusal/`--force`, a 960×540 still
  and a 480×270 two-frame MP4.
- `a_range_of_held_frames_is_renumbered_for_the_encoder` — `--frames 5-9` on a static clip: 1
  painted, 4 held, 5 decoded frames, hashes named 00005–00009 with one digest.
- `frames_write_a_png_sequence`, `props_override_the_composition_defaults`,
  `a_bad_frame_range_names_the_composition_length`, `frames_render_progress_and_report_it`.

Unit tests in `render.rs`: `fps_from_f64` (30 → 30/1, 23.976 → 24000/1001, 29.97 → 30000/1001,
12.5, rejects 0/NaN) and `FrameRange` validation/count.

Fixtures: `tests/fixtures/render/{static,animated}.tsx` (320×180; static = 20 frames, animated = 12).

## Changes outside my files (for the auditor)

1. `crates/supermotion/src/driver.rs` (additive): `PROPS_EVENT`, `Driver::set_props`, and
   `config.assets = Some(Arc::new(DirectoryAssets::new(bundle.asset_root())))`. The last one is what
   makes imported `asset:/` images, fonts and `<Audio>` files resolve headlessly; without it the
   scene gets keys but no bytes. `set_props` is three lines plus a settle.
2. `tsx/host.ts` + `tsx/index.tsx` (additive): a `propsOverride` signal listening on
   `supermotion:props`, merged over `defaultProps` in `<Composition>`.
3. `examples/*/nsh.json` (new): without it the bundler walks up to the repo root's `nsh.json` and
   treats the repository as the app, so `assets/tone.wav` resolved to `<repo>/assets/tone.wav`.
   Each example is its own app.
4. `crates/supermotion/Cargo.toml`: added `clap` (direct version `4`), path deps on `nsh-media`,
   `nsh-render`, `nsh-scene`, `blake3`, and `png` as a dev-dependency. No root `Cargo.toml` edits.
5. `crates/supermotion/tests/fixtures/render/*` (new fixtures).

I also adopted `Painter::set_asset_root` on every painter and the preloader after `motion-renderfix`
announced it; it fixed the showcase's `asset:/` image failure.

Two cross-agent fixes were needed for the workspace gate (both in `driver.rs`, while the driver agent
was mid-edit):

6. The driver's new `audio_rejects_trims_and_volumes_it_cannot_play` test passed `NaN`/`INFINITY` to
   `json!`, but serde_json has no such values: the keys became `null`, `parse_audio` read them as
   unset, and the clip was valid. I removed those four unreachable cases (with a comment: a JS NaN
   arrives as null over the JSON channel).
7. That test also asserted the error names `trimEnd`, and the message said "trims to … not after its
   trim start". I changed the message to "trimEnd must be after trimStart at …", which is the field
   a user has to fix. No behaviour change.

## Verification (release binary, this Mac)

Build: `cargo build --release -p supermotion` — 2 m 20 s cold (Skia/clap), 40 s incremental; the
binary is 96 MiB with debug info.

Scratch project:

```
$ supermotion init demo
scaffolded video.tsx, nsh.json, README.md, .gitignore in demo
next: supermotion render video.tsx -o out.mp4

$ cd demo && supermotion render video.tsx -o out.mp4
out.mp4 - 150 frames (150 painted, 0 held) in 0.95s (157.5 fps)
```

Repeat runs of the same 150-frame 1080p30 render: 0.83 s / 1.01 s / 0.84 s, and the final build
0.82 s (183.5 fps). Software encoder, 1080p30: one painter 1.62 s (92.5 fps), eight painters
0.84 s (179.3 fps). Frame-independent work (compile, engine start, audio pre-pass) dominates at
this scene size; the numbers are wall time from process start to the summary line. The default
`--hardware auto` used VideoToolbox for the 0.82 s run.

`ffprobe -show_streams -count_frames` on `out.mp4`:

```
codec_name=h264   codec_type=video   width=1920   height=1080   pix_fmt=yuv420p
r_frame_rate=30/1 avg_frame_rate=30/1 nb_frames=150 nb_read_frames=150 duration=5.000000
color_space=bt709 color_primaries=bt709 color_transfer=bt709 color_range=tv
```

Determinism (1080p30, 150 frames):

```
render --concurrency 1 --hardware software --frame-hashes c1.txt  -> 1.62 s (92.5 fps)
render --concurrency 8 --hardware software --frame-hashes c8.txt  -> 0.84 s (179.3 fps)
cmp c1.txt c8.txt                                                 -> identical (150 lines)
ffmpeg -i c1.mp4 -f framemd5 c1.md5; same for c8 -> cmp          -> identical
```

Showcase (image + audio): `180 frames (180 painted, 0 held) in 1.10s (163.7 fps)`;
`inspect`: h264, 1920×1080, yuv420p, 30/1, 180 frames, 6.000 s, `audio: yes`; ffprobe
`nb_read_frames=180`.

Preview: half-scale MP4 at 960×540, 150 frames, 5.000 s, 259–317 fps; `--watch` re-rendered exactly
once after `touch video.tsx` (tested with a fake `open` that exits 0, so no player window opened).

Other commands run: `still --frame 42 --scale 0.5` (960×540), `frames --frames 10-12 --scale 0.5`
(three PNGs), `compositions`, `inspect`, `dev`. Error paths: missing entry → `ERR_MOTION_IO`;
H.264 to `.webm` → `ERR_MEDIA_INVALID_CONFIG`; frame range 200–210 of 150 → `ERR_MOTION_INVALID`;
all exit 1.

## Evidence (`docs/evidence`, extracted from `out.mp4` with ffmpeg `select`)

- `init-frame-000.png` — frame 0: dark blue-black gradient, the cyan "NATIVE SHELL · MOTION"
  eyebrow at top left, the subtitle "One TSX file. One engine. Deterministic pixels.", the
  "FRAME 000 / 150" counter at top right and an empty progress track at the bottom. The headline and
  the six cards are mid-entrance (spring value 0, so opacity 0).
- `init-frame-075.png` — the settled frame: 108px white "Headless video." headline, six 270×300
  rounded cards with cyan, purple, pink, green, amber and rose accents and gradient tints, their
  titles ("Frame-pure", "Native engine", "Skia paint", "ffmpeg encode", "Deterministic", "TSX only")
  and "card N of 6" captions, counter "075 / 150", progress at 51%.
- `init-frame-149.png` — the same layout at "149 / 150" with the bar at 100%; the Sequence
  lower-third (90–140) is gone again, which proves the unmount path.
- `showcase-frame-060.png` — the showcase at frame 60: "Deterministic video, in TSX." over a dark
  gradient, the orb image in a rotated rounded card with a border, three stat chips with borders
  and shadows.
- `showcase-frame-120.png` — the lower-third: a dimmed full-frame overlay with the orb thumbnail,
  "A Sequence, mid-video.", "local frame 30" and a "30 / 60" badge.

## Decisions

- **One engine, N painters, one pump.** Matches the G1/G2 finding that engine work is ~1–2% of CPU
  raster; no replay, no NodeId normalization needed.
- **A pump between painters and `OrderedWriter`.** `OrderedWriter` needs a real `Frame` per index;
  the pump is the only place that knows the previous frame's pixels and can repeat them, and it
  owns the absolute→0-based index mapping for `--frames`.
- **Frames are allocated per paint** (`vec![0; w*h*4]`). The writer takes ownership, so a true pool
  would need a recycle channel through `nsh-media`; measured throughput did not justify it.
- **Audio pre-pass.** ffmpeg fixes its inputs at spawn; a clip can register at any frame inside a
  sequence. The pre-pass costs engine-only time (≈0.2 ms/frame worst case) and is skipped for
  stills/PNG sequences.
- **`--frames` keeps composition frame numbers** in `--frame-hashes` and PNG file names; only the
  encoder index is rebased.
- **VideoToolbox is for speed, not bit-reproducibility.** RGBA frames are identical either way; the
  determinism test and the README use `--hardware software` for byte-identical video.
- `--fps` from an early plan sketch is not a render flag: fps is a `<Composition>` property, and a
  flag would silently desynchronise the engine and the encoder.

## Limits / not verified

- The ready hook cannot gate a brand-new image (P1-D API shape); the synchronous preload after each
  list is the real gate and fails the render on undecodable bytes.
- VideoToolbox output is not bit-stable under load (observed once when the whole test binary ran
  in parallel); `--hardware software` is.
- `--watch` re-renders on any file change in the entry tree, including editor swap files; there is
  no debounce beyond the 500 ms poll and no incremental reload.
- `preview` uses the OS opener; a native player is v2.
- Images are decoded per painter thread (each 8 MiB-ish cache); N painters decode the same image N
  times. Acceptable for v1, worth a shared decode cache later.
- The audio mux is AAC in mp4/mov and Opus in webm (nsh-media's choice); sample-accurate placement
  is limited to ffmpeg's millisecond `adelay`.
- No cancellation/Ctrl-C handling; a stuck `delayRender` times out after 30 s.
- `compositions` starts an engine with `ApproxTextEngine`, so it reports metadata without Skia.
- Not tested on Linux/Windows; the code uses no macOS-only API except `videotoolbox` in nsh-media.

## Gates

```
cargo fmt --all -- --check                            -> clean
cargo clippy --workspace --all-targets -- -D warnings -> clean
cargo test --workspace                                -> 157 passed, 0 failed
```

Counts: nsh-media 34 unit + 12 integration; supermotion 8 unit + 29 driver + 12 render; nsh-render
2 unit + 17 painter + 6 text engine; nsh-scene 37 unit. `cargo build --release -p supermotion`
finished in 2 m 20 s cold (Skia, clap) and 40 s incremental. `cargo doc -p supermotion --no-deps`
has no warnings.

Sibling agents (`motion-scene`, `motion-render`, `motion-driver`) were editing their crates while
this ran; the numbers above are the final green run with their latest code. `git status` shows no
commits (the orchestrator commits).