VERDICT: CHANGES NEEDED

# FINAL-code audit — whole repo at `f905de2`

Read-only audit of `/Users/hmziq/nsh/motion` at commit `f905de28721322a781b6736298c58005db2670f7`
(branch `master`) on 2026-12-10, 01:45–02:25 PKT. Machine: Apple M3 Max, macOS 27.2, rustc/cargo
1.100.1, ffmpeg/ffprobe 9.0.2. I did not edit any source file, manifest, template or test; the only
repository file I wrote is this report. Scratch projects and fake ffmpeg binaries live under
`/private/var/folders/3m/n_lrz2md0bnbfxwbm99rc9d80000gn/T/opencode/audit-*`.

Scope: every file at HEAD — the four crates (`nsh-media`, `nsh-scene`, `nsh-render`, `supermotion`
including `render.rs`/`cli.rs`/`main.rs`), `tsx/`, `examples/`, `README.md`, `docs/*.md`,
`AGENTS.md`, the CI workflow, and the P1-A..P1-D blocker/major claims. Special attention went to the
previously unaudited render pipeline and CLI.

## Gates

```
cd /Users/hmziq/nsh/motion
cargo fmt --all -- --check                            -> exit 0, no output
cargo clippy --workspace --all-targets -- -D warnings -> exit 0
cargo test --workspace                                -> exit 0
cargo build --release                                 -> exit 0
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps -> exit 0
```

Test counts (all pass, 0 failed, 0 ignored):

| target | passed |
|---|---|
| nsh-media unit | 34 |
| nsh-media `tests/ffmpeg_pipeline.rs` | 12 |
| supermotion unit | 8 |
| supermotion `src/main.rs` | 0 |
| supermotion `tests/driver.rs` | 29 |
| supermotion `tests/render.rs` | 12 |
| nsh-render unit | 2 |
| nsh-render `tests/painter.rs` | 17 |
| nsh-render `tests/text_engine.rs` | 6 |
| nsh-scene unit | 37 |
| doc-tests (4 crates) | 0 |
| **total** | **157** |

Warnings seen: Cargo reports `unused workspace dependency nsh-testing` (`Cargo.toml:18`), and the
linker prints a benign `__eh_frame section too large` note while linking tests. Neither fails
`-D warnings`, because both are Cargo/linker diagnostics rather than rustc lints.

Release-binary CLI checks (each run in a scratch directory, exact wall time via `/usr/bin/time`):

| case | result |
|---|---|
| missing entry | `ERR_MOTION_IO` exit 1, 0.00 s |
| unknown `--composition` | `ERR_MOTION_COMPOSITION` exit 1, 0.04 s |
| `--frames 50-10` / `--frames xx` | clap usage error exit 2, 0.00 s |
| `--frames 0-999` of 60 | `ERR_MOTION_INVALID` exit 1, 0.06 s |
| `FFMPEG=/nonexistent/ffmpeg` | `ERR_MEDIA_FFMPEG_NOT_FOUND` exit 1, 0.06 s |
| `--scale 0`, bad `--props`, bad `--bitrate` | typed `ERR_MOTION_INVALID` exit 1 |
| codec/container mismatch | `ERR_MEDIA_INVALID_CONFIG` exit 1 |
| `inspect` missing file | `ERR_MEDIA_FFPROBE_FAILED` exit 1 with stderr tail |
| output path is an existing directory | `ERR_MEDIA_INVALID_CONFIG` exit 1 (no extension) |
| **output parent does not exist** | **HANGS (killed after 6 s; see finding 1)** |
| **ffmpeg exits non-zero at startup** | **HANGS (killed after 6 s; see finding 1)** |
| **ffmpeg consumes bytes then exits non-zero** | **HANGS (killed after 6 s; see finding 1)** |

No ffmpeg process was left behind in any of these runs (`pgrep` empty; the fake binaries had already
exited).

Normal path on the release binary: `init` → render of the 150-frame 1080p30 template gave
`150 frames, 5.000 s, h264/yuv420p/30-1, bt709/bt709/bt709/tv`, 3,554,007 bytes with the default
`--hardware auto`, 0.83 s (180 fps); with `--hardware software` 521,912 bytes, 0.62 s (243 fps).
`--concurrency 1` vs `8` with the software encoder produced identical 150-line frame-hash files and
identical decoded `framemd5` files. `still --frame 75` produced a 1920x1080 RGBA PNG; `--scale 0.5`
produced 960x540; the showcase render with `assets/tone.wav` reports `audio: yes`.

## Findings

### 1. BLOCKER — the render pipeline deadlocks instead of reporting an encoder/painter failure

`crates/supermotion/src/render.rs:472-534` (`run`), especially `:473` (`let work = Arc::new(Mutex::new(work))`),
`:476-486` (painters get `work.clone()`), `:528` (`work_sender.send(task)?`) and `:534`
(`drop(work_sender)`).

The engine keeps its own `Arc<Mutex<Receiver<Task>>>` alive for the whole frame loop. When every
painter exits (all failed on `sink.store` because the writer/ffmpeg is gone, or all panicked), the
receiver is still alive through `run`'s `work`, so the channel is not disconnected. The engine
fills the bounded queue and blocks forever in `work_sender.send`; the caller blocks forever in
`spawn`'s `received.recv()`; the pump blocks forever on its jobs channel because `run` never reaches
`drop(sink)`. No error is printed and the process never exits.

Reproduced three ways on the release binary (each killed after 6 s; a `sample` showed the engine
thread parked in `mpsc::Sender::send` and no paint/pump/writer threads):

```
supermotion render basic.tsx -o /nonexistent-dir/out.mp4 --quiet      -> HANG
FFMPEG=<script that exits 1> supermotion render basic.tsx -o fake.mp4 -> HANG
FFMPEG=<script that drains 200 KB then exits 1> ... -o fake2.mp4      -> HANG
```

This contradicts the required clean-error behaviour for an unwritable output directory and for
ffmpeg dying mid-render. It also makes any real encoder crash or VideoToolbox session failure look
like a freeze.

Fix: after spawning the painters in `run`, drop the engine thread's receiver handle:

```rust
for index in 0..concurrency { /* spawn */ }
drop(work); // the painters must own the only Receiver; then send() returns Disconnected
```

That makes `work_sender.send` fail as soon as the last painter exits, which sets `stepped` to
`ERR_MOTION_ENGINE` ("the paint workers stopped"), then the existing join/drop sequence reaches the
pump and `OrderedWriter::finish`, which reports ffmpeg's real error. Add regression tests with a fake
ffmpeg that exits immediately and with an output path whose parent is missing; both must return a
typed error, exit 1, and leave no process behind.

### 2. BLOCKER — `supermotion frames` fails (and, with more frames, hangs) on any repeated frame

`crates/supermotion/src/render.rs:356-362` (`Sink::duplicate`), `:519-524` (the dedupe decision is
made for every mode), `:579` (dispatch to the sink). Documentation contradicted:
`docs/architecture.md:68` and `README.md:196` both say PNG stills/sequences always paint and that
held-frame dedupe applies to video only.

Held-frame dedupe is computed unconditionally. For a PNG sequence the second identical frame becomes
`Task::Duplicate`, and `Sink::duplicate` has no PNG branch, so it returns
`ERR_MOTION_INVALID: a still sequence cannot repeat a held frame` after writing only the first file.
Reproduced with the static 20-frame fixture:

```
supermotion frames static.tsx -o out --frames 0-2   -> frame-00000.png written, then exit 1
supermotion frames static.tsx -o out4 --frames 0-19 -> still running after 6 s, one file written
```

The 0-19 case is finding 1 as well: the duplicates make all painters fail, the engine then blocks on
the full work queue. Even when the channel is large enough, the command is simply broken for static
compositions.

Fix: only consider duplicates when `video` is true, e.g. `let duplicate = video && last_painted...`;
for `Mode::Png` and `Mode::PngSequence` always dispatch `Task::Paint` and do not update
`last_painted`. Add a test that renders `static.tsx --frames 0-2` to a PNG directory and checks three
files plus three pixel-equal images.

### 3. MAJOR — `--frames` with audio muxes the wrong segment of every clip

`crates/supermotion/src/render.rs:453` (`encoder.audio = audio_inputs(&audio, ...)`),
`:671-694` (`audio_inputs`), with `:436-462` resolving `range` and `:658-668` collecting clips
over the full composition.

`AudioClip::start_s`/`end_s` are composition-relative seconds, but the encoder's output starts at
`range.start`. `audio_inputs` never subtracts `range.start / fps`, never advances `trim_start_s`
for a clip that began before the range, and never drops clips wholly outside it. The audio is
therefore offset by the range start; a clip that starts exactly at the range start is delayed past
the output and the file is silent.

Reproduced with a 60-frame 30 fps composition carrying a 1 s 440 Hz tone at frame 30 (t = 1 s):

```
render video.tsx -o full.mp4                  -> 2.000 s file; 1-2 s segment: mean -27.1 dB, max -21.0 dB
render video.tsx -o part.mp4 --frames 30-59   -> 1.000 s file; whole file:      mean -91.0 dB, max -91.0 dB
```

The partial file has an AAC track but it is digital silence. A clip starting before the range plays
from its source offset 0 instead of the offset corresponding to `range.start`.

Fix: map clips into output time before building `AudioInput` (pass `range.start as f64 / meta.fps`
and the output duration to `audio_inputs`): subtract the offset from `start_s` and `end_s`; for a
negative start, set `start_s = 0` and advance `trim_start_s` by the overshoot (capped by
`trim_end_s`); drop clips whose mapped end is `<= 0` or whose start is past the output. Add a test
that renders `--frames 30-59` of the tone composition and asserts non-silent audio with
`volumedetect` (or inspects the generated `adelay`/`atrim` arguments).

### 4. MAJOR (documentation) — `<Sequence>` does not rebase inline JSX children, contrary to README/api

`tsx/index.tsx:111-121` (`Sequence`), `docs/api.md:37`, `README.md:128`. (The same trap is recorded
in the working tree's untracked `docs/verification.md`; I reproduced it independently.)

`Sequence` provides a new `FrameContext` around `props.children`, but JSX children are evaluated in
the parent component's render scope before the provider exists. An inline expression therefore reads
the parent/composition frame; only a child component that calls `useCurrentFrame()` in its own body
is rebased. Reproduced with `supermotion dev` on `<Sequence from={20} durationInFrames={5}>` containing
`<Text>{`inline ${frame()}`}</Text>` and a `Child` component:

```
frame 20: ["inline 20", "child 0",  "root 20"]
frame 21: ["child 1",   "inline 21", "root 21"]
```

The code is consistent with React/NSH's untracked-component model; the docs are not. Fix: say
"components inside `<Sequence>` see a rebased frame when they call `useCurrentFrame()`; inline
expressions are evaluated in the parent's context", update the README/api examples, and add a
fixture/test that pins both behaviours.

### 5. MINOR — progress accounting prints one line too many and overcounts frames on failure

`crates/supermotion/src/cli.rs:441-468` and `crates/supermotion/src/render.rs:636-652`.

The non-terminal progress callback prints on every event whose `done()` reaches the next threshold,
including the first `Stepped` event (`done() == 0`), so a 10-frame render prints
`frame 0/10` through `frame 10/10` — 11 lines. The label reports completions, not an index.
Separately, `write_frame` sends `Event::Wrote` and `Event::Hash` before `sender.send` accepts the
frame, so when the writer fails the progress counts can claim frames that were never written
(observed as `frame 3/60` before the hang). On success the counts are correct.

Fix: print only when `done() > 0` (or print `frames done/total`) and send `Wrote`/`Hash` after
`sender.send` succeeds. This is cosmetic for successful renders.

### 6. MINOR — unused workspace dependency keeps build output non-clean

`Cargo.toml:18`. `nsh-testing = "0.9.0"` is not used by any crate; Cargo prints
`warning: unused workspace dependency nsh-testing` on fmt/clippy/test/build. Remove it (or use it).

### 7. MINOR — `<Audio>` path documentation names the wrong base directory

`docs/api.md:39` and `README.md:129` say a relative `src` is relative to "the entry's directory".
`Bundle::asset_root` is the app directory (the nearest directory with `nsh.json`); verified with an
app whose entry is `app/src/video.tsx`: `dev` reports
`"assetRoot": ".../app"`, and `<Audio src="assets/tone.wav">` resolves to `app/assets/tone.wav` and
renders with audio. Fix the two docs to say "the app directory (the entry's nearest `nsh.json`
directory)", which is also what `asset:/…` images use.

### 8. MINOR — no regression tests for the three failure modes above

`crates/supermotion/tests/render.rs`: `renders_every_frame...` (:59), `audio_clips_are_muxed` (:170),
`frames_write_a_png_sequence` (:248) and `a_range_of_held_frames...` (:334) cover only the happy
paths (animated PNGs, audio starting at frame 0 with no `--frames`, ranges on a static *video*).
There is no test for an ffmpeg failure/unwritable output, a static PNG sequence, or audio with a
non-zero range start. The three new findings are exactly what such tests would catch; add them with
the fixes.

### 9. MINOR — `--concurrency` is unbounded and aborts the engine thread

`crates/supermotion/src/render.rs:473-486`, `cli.rs:84`. `--concurrency 18446744073709551615`
reaches `Vec::with_capacity` and panics with `capacity overflow` on the engine thread; the process
still reports `ERR_MOTION_ENGINE: the render thread panicked` and exits 1, so it is not a hang, but
it is a panic on a CLI value and `0` silently becomes 1. Validate/clamp the flag (e.g. 1..=256) and
return `ERR_MOTION_INVALID` for out-of-range values.

## P1-A..P1-D blocker/major re-check

All previously reported blockers/majors are fixed; the tests named below pass in the full run.

| audit/finding | status | evidence |
|---|---|---|
| P1-A blocker/major | none | P1-A had only minors. Spot-checked fixed: duplicate-index rejection (`nsh-media/src/writer.rs:66-72`, test `ordered_writer_rejects_a_duplicate_index_after_it_was_flushed`), lossy stderr (`ffmpeg.rs:636-641`, test `stderr_keeps_the_message_after_invalid_utf8`), stat error (`ffmpeg.rs:593-595`), 4:2:2 even-width-only (`ffmpeg.rs:130-137`, test `prores_422_needs_only_an_even_width`), `supports_alpha` gone, `Fps::try_new` used by `fps_from_f64`, error-contract tests added. |
| P1-B #1 shadow clipped by `overflow:hidden` | fixed | `nsh-scene/src/tree.rs:449-457` paints the box/shadow before the clip; test `a_clipped_box_paints_its_shadow_before_the_clip`. |
| P1-B #2 device-space 3D/perspective conversion | fixed | `tree.rs:619-631` divides `m[3]`, `m[7]`, `m[11]` by `pr` and scales `m[14]`; test `depth_and_perspective_scale_with_the_pixel_ratio` checks `m[14]=100` and `m[11]=-0.0005` at ratio 2. |
| P1-C #1 radial gradient matrix | fixed | `nsh-render/src/painter.rs:654-665` builds the unit→device matrix; test `radial_gradient_paints_its_center_and_edge`. |
| P1-C #2 conic angles in degrees | fixed | `painter.rs:666-668` converts from radians; test `conic_gradient_paints_a_full_turn`. |
| P1-C #3 nowrap center/right/RTL alignment | fixed | `painter.rs:245-253` plus left typesetting in `text.rs:401`; test `nowrap_center_and_rtl_text_stay_inside_the_item`. |
| P1-C #4 strut height never enabled | fixed | `text.rs:477-481` sets `height_override(true)`; test `paragraph_strut_keeps_the_root_line_height`. |
| P1-D #1 gate clock not re-anchored | fixed | `driver.rs:427-470` re-anchors after every gate wait; test `a_delay_render_gate_shifts_the_clock_once_and_frames_stay_even` asserts frames 1/2 at 1033.333/1066.667 ms after a 1 s gate. |
| P1-D #2 ready hook spun the clock | fixed | `driver.rs:454-460` advances only while a `delayRender` handle holds; hook-only waits sleep 1 ms of real time; test `the_ready_hook_waits_in_real_time_without_moving_the_clock` (frame 0 stays at 0.000). |
| P1-D #3 aliases/theme/locales did not survive | fixed | `bundle.rs:238-262` absolutizes alias/theme paths, `:264-286` copies `locales`, `:288-317` absolutizes `nsh.lock` package paths; test `an_app_directory_resolves_its_entry_and_keeps_its_capabilities` checks the alias, theme and translation. |
| P1-D minor #8 source map shifted by prelude | fixed | `bundle.rs:138` + `:331-339`; test `a_throwing_component_reports_its_app_source_line` sees `throw.tsx:5:`. |
| P1-C minor #7 text backgrounds/underline offset/smoothing | partial | Span backgrounds are now drawn (`painter.rs:763-789`); `underline_offset` and `font_smoothing` are still dropped. Not a blocker/major; document or implement. |
| P1-B/P1-C/P1-D progress docs | historical | `docs/progress/*.md` still contain the pre-fix wording (e.g. P1-D's "aliases survive"); those are dated work records, not user docs. The user-facing README/api were checked separately. |

## README / docs claims checked

Backed by this run: init render 150 frames/5.000 s, H.264 yuv420p, BT.709 tags, 3.4 MiB default /
0.52 MB software, 148–248 fps depending on encoder and load; determinism 1 vs 8 painters (hash files
and decoded framemd5 identical); still PNG 1920x1080; half-scale 960x540; showcase image + audio
(`audio: yes`); `inspect` output; `--frames` rebasing of hashes/file names; error codes for the
paths in the table above. Contradicted: the PNG-sequence dedupe claim (finding 2), the unqualified
`<Sequence>` rebase claim (finding 4), the audio path base (finding 7), and the progress line count
(finding 5). README "errors ... exit 1" is true for runtime errors; clap value/usage errors exit 2
(also stated correctly in `docs/progress/P2-A.md`).

## Repository state

- HEAD is `f905de2`; `git status --short` was clean at the start. During the audit another agent
  added untracked files to the working tree (`docs/verification.md` and nine
  `docs/evidence/e2e-*.png`); I did not create, edit or remove them, and they are not part of HEAD.
- `git -C /Users/hmziq/frameworks/nsh status --short` is empty (HEAD `340f32387`), and
  `/Users/hmziq/nsh/skia` is empty. No file outside `/Users/hmziq/nsh/motion` was changed by this
  audit.
- Cargo tree: all NSH crates resolve to 0.9.0; `skia-safe` is 0.157.0.

## What works (independently exercised, not findings)

- One engine + N painters produce byte-identical RGBA at 1 and 8 painters; the pump reorders and
  repeats held frames correctly for video (20-frame static clip: 1 painted, 19 held, 20 frames in
  the file).
- `--frames` steps the engine from 0 and keeps composition frame numbers in hashes and PNG names;
  the range is renumbered only for the encoder.
- Video error paths for missing entries, bad ids, bad ranges, missing ffmpeg, bad scale/props/bitrate
  and codec/container mismatches are typed, fast and leave no ffmpeg processes.
- Stills and half-scale renders have the expected dimensions and pixels; the showcase's bundled
  image and audio resolve through the bundle's asset root.
- P1-C's nowrap/strut/radial/conic fixes are pixel- and layout-tested; P1-B's shadow, border-color,
  cycle/duplicate-Create and locale-hash fixes are covered by tests; P1-D's gate, hook, props,
  source-map and finish-chain fixes are covered by tests.
