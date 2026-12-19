VERDICT: PASS

# FINAL-recheck audit — fix round for `docs/audits/FINAL-code.md` and `docs/verification.md`

Read-only audit of the uncommitted working tree of `/Users/hmziq/nsh/motion` on top of
`f905de28721322a781b6736298c58005db2670f7` (branch `master`), 2026-12-10, 02:45-03:20 PKT.
Machine: Apple M3 Max, macOS 27.2, rustc/cargo 1.100.1, ffmpeg/ffprobe 9.0.2.
Scope: `git diff HEAD` (9 modified files, 2 new test files) against findings 1-9 of
`docs/audits/FINAL-code.md` and the defects in `docs/verification.md`.
I edited no source file, manifest, template or test. The only repository file I wrote is this
report. Scratch projects, fake ffmpeg binaries, logs and the pre-fix verification copy are under
`/private/tmp/claude-501/s/007079158294/scratchpad/audit-FINAL-recheck/`.

## Gates (independently run)

```
cd /Users/hmziq/nsh/motion
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
CHAIN_EXIT=0
```

* `cargo fmt --all -- --check`: exit 0, no output.
* `cargo clippy --workspace --all-targets -- -D warnings`: exit 0, no warnings. The former
  "unused workspace dependency `nsh-testing`" Cargo warning is gone (finding 6).
* `cargo test --workspace`: exit 0, **167 passed, 0 failed, 0 ignored**:

| target | passed |
|---|---|
| nsh-media unit | 34 |
| nsh-media `tests/ffmpeg_pipeline.rs` | 12 |
| supermotion unit | 9 |
| supermotion `src/main.rs` | 0 |
| supermotion `tests/cli.rs` | 4 |
| supermotion `tests/driver.rs` | 30 |
| supermotion `tests/render.rs` | 16 |
| nsh-render unit | 2 |
| nsh-render `tests/painter.rs` | 17 |
| nsh-render `tests/text_engine.rs` | 6 |
| nsh-scene unit | 37 |
| doc-tests (4 crates) | 0 |
| **total** | **167** |

* `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps`: exit 0.
* `cargo build --release`: exit 0.
* Only diagnostics: the known benign linker note (`__eh_frame section too large`). The full log is
  `.../audit-FINAL-recheck/gates-final.log`.

## Findings 1-9: each one is fixed

| # | severity | status | evidence |
|---|---|---|---|
| 1 | blocker | **fixed** | Hangs are gone; every encoder-failure path exits 1 with a typed code in <= 3 s; 50 repeated failure runs, no zombies. Tests fail pre-fix (10 s timeouts) and pass post-fix. |
| 2 | blocker | **fixed** | `frames static.tsx --frames 0-19` writes 20 files and exits 0; 20 identical pixel sets. Pre-fix test fails with `Invalid("a still sequence cannot repeat a held frame")`. |
| 3 | major | **fixed** | `--frames 30-59` of the frame-30 tone gives `max_volume -22.8 dB`; the tone starts at output 0. Pre-fix test fails at `-91 dB`. Trim advancement verified with a 440/880 Hz source. |
| 4 | major (docs) | **fixed** | README, `docs/api.md`, `tsx/index.tsx` and the scaffold README all state the component/inline rule; fixture + test pin both forms. |
| 5 | minor | **fixed** | 30 progress lines for a 30-frame range, 20 for 20 PNGs, first line `frame 1/N`. CLI test asserts exactly `1/3, 2/3, 3/3`; pre-fix it printed `frame 0/3` first. |
| 6 | minor | **fixed** | `nsh-testing` removed from `[workspace.dependencies]`; no Cargo warning in build/clippy; `spikes/g1-engine` keeps its own direct dependency. |
| 7 | minor | **fixed** | README/api/`AudioProps` now say "app directory (the entry's nearest `nsh.json`)". One stale clause remains in the TSX comment, see R1. |
| 8 | minor | **fixed** | New tests: 2 for finding 1 (library + CLI), 1 for finding 2, 2 for finding 3, 1 for finding 4, 1 for finding 5, 1 for finding 9. All are non-vacuous (verified below). |
| 9 | minor | **fixed** | `run` rejects `concurrency` outside `1..=256` before compiling/spawning (`render.rs:429`). `0`, `257`, `usize::MAX` -> `ERR_MOTION_INVALID`, exit 1, 0 s; help and README say 1-256. |

### 1. BLOCKER — render pipeline deadlock: fixed

`crates/supermotion/src/render.rs:520` drops the engine's `Arc<Mutex<Receiver<Task>>>` after the
painters are spawned, so a failed sink or panic ends the painters and `work_sender.send` returns
`Disconnected` (`:565`) instead of blocking forever. A first-wins `FailureSlot` (`:315-324`) records
a paint/pump failure, `run` prefers it over the consequent "the paint workers stopped" (`:583-592`),
and `pump_frames` always calls `OrderedWriter::finish` even after its own error (`:678-684`), so a
dead encoder surfaces ffmpeg's stderr.

Acceptance table on the release binary (5 s limit, nothing left behind):

```
CASE missing-parent      exit=1 wall=1s  ERR_MEDIA_FFMPEG_FAILED: ffmpeg failed (exit status: 1)
CASE fake-start          exit=1 wall=0s  ERR_MEDIA_FFMPEG_FAILED: ffmpeg failed (exit status: 1)
CASE fake-drain          exit=1 wall=1s  ERR_MEDIA_FFMPEG_FAILED: ffmpeg failed (exit status: 1)
CASE static-png          exit=0 wall=0s  frame 1/20 ... frame 20/20, 20 files
pgrep -fl ffmpeg -> (none)
```

Repeat probes for error-code stability: 30 x fake-ffmpeg-exit-1 => 30/30 exit 1
`ERR_MEDIA_FFMPEG_FAILED`; 20 x missing output parent => 20/20 exit 1 `ERR_MEDIA_FFMPEG_FAILED`.
Also tested: a fake ffmpeg that exits 0 at once (`ERR_MEDIA_IO: write to ffmpeg's stdin: Broken
pipe`, 0 s), a fake that drains all frames then exits 1 (`ERR_MEDIA_FFMPEG_FAILED`, 1-3 s), and
`--concurrency 1` / `256` with a dead encoder (exit 1 in 1 s / 3 s).

Non-video failures also terminate: `frames` writing to a path that is a file -> `ERR_MEDIA_IO:
create d/file: File exists`, exit 1, 0 s; a read-only output directory -> `ERR_MEDIA_IO ... Permission
denied`, exit 1, 0 s. Pre-fix, both had the same `work`-receiver deadlock shape (the earlier audit reproduced it for
`frames static.tsx --frames 0-19`).

### 2. BLOCKER — static PNG sequences: fixed

Held-frame dedupe is now `video && ...` (`render.rs:556`) and `last_painted` is updated only for
video (`:560`). PNG stills and sequences always dispatch `Task::Paint`.

```
$ supermotion frames static.tsx -o static-out --frames 0-19
frame 1/20 ... frame 20/20
static_png_files=20           (frame-00000.png ... frame-00019.png)
```

`tests/render.rs::a_static_png_sequence_writes_every_frame` (concurrency 2) checks three files and
three pixel-identical decodes. Pre-fix run of the same test in a copy: `panicked ... renders:
Invalid("a still sequence cannot repeat a held frame")` after one file.

### 3. MAJOR — audio segment for `--frames`: fixed

`audio_inputs` now takes `range_start_s` and `range_duration_s` (`render.rs:472-474`, `:729-762`).
It drops clips whose sequence ends at/before the range start or that start at/after the output end,
subtracts the range start from each clip's timeline position, advances `trim_start_s` by the
overshoot when a clip began before the range, caps the source trim at the sequence end, and drops
clips whose source range is exhausted. ffmpeg still receives validated `atrim`/`adelay` values
(`start_s` finite and non-negative, `trim_end_s > trim_start_s`).

60-frame 30 fps composition, `<Audio src="clip.wav" from={30} volume={0.8}>`:

```
$ supermotion render video.tsx -o part.mp4 --frames 30-59 --hardware software --quiet
part.mp4 - 30 frames (30 painted, 0 held)
ffprobe: nb_read_frames=30, index=1 aac, duration=1.000000
volumedetect whole file:  mean -26.0 dB, max -22.8 dB
volumedetect first 0.1 s: mean -26.1 dB, max -22.8 dB
$ supermotion render video.tsx -o full.mp4 --hardware software --quiet
volumedetect full:        mean -29.0 dB, max -23.0 dB
```

The tone is present from the first sample of the partial file, not offset by one second.
`tests/render.rs::a_frame_range_muxes_the_audio_inside_it` asserts `max_volume > -40`; pre-fix it
failed with `the tone at frame 30 plays from the start of the range, peak -91 dB`.

Trim advancement was additionally checked with a source that is 1 s of 440 Hz then 1 s of 880 Hz,
`<Audio trimStart={0.5} from={0}>`, `--frames 30-59` (range starts at 1.0 s, so output 0 must be
source 1.5 s = 880 Hz): high-pass 700 Hz `max -21.7 dB` versus low-pass 600 Hz `max -26.1 dB`,
the reverse of the 440 Hz control (low-pass `-19.2 dB`, high-pass `-26.8 dB`). The trim moved with
the range; filter leakage keeps the numbers close, the unit test pins the exact arithmetic.

### 4. MAJOR (docs) — `<Sequence>` rebasing: fixed

The rule is now the same in all user surfaces: `README.md:125-150`, `docs/api.md:37,60,63-80`,
`tsx/index.tsx:107-112,146-150`, `crates/supermotion/templates/README.md:29-33`. Components inside a
`<Sequence>` see the rebased frame when they call `useCurrentFrame()` in their own body; inline JSX
expressions are evaluated in the parent scope (same as Remotion). The docs no longer contradict
`tsx/index.tsx`, and `docs/architecture.md`'s dedupe claim now matches behaviour.

`tests/fixtures/sequence-inline.tsx` + `tests/driver.rs::a_sequence_rebases_component_children_but_not_inline_expressions`
step 0..29 and expect `child frame-20` and `inline <composition frame>` at frames 20-29. Pre-fix this
test passed (the behaviour was already right; the docs were wrong), which the fix report states
honestly.

### 5. MINOR — progress accounting: fixed

`cli.rs:461-466` prints only when `done() > 0`; `write_frame` (`render.rs:693-707`) sends the frame
to the ordered writer first and emits `Wrote`/`Hash` only after `FrameSender::send` succeeds.

```
render --frames 30-59: 30 "frame " lines, frame 1/30 ... frame 30/30
frames --frames 0-19:  20 "frame " lines, frame 1/20 ... frame 20/20
```

`tests/cli.rs::progress_prints_one_line_per_written_frame` asserts exactly three lines for three
frames. Pre-fix: `["frame 0/3", "frame 1/3", "frame 2/3", "frame 3/3"]`.

### 6. MINOR — unused workspace dependency: fixed

`Cargo.toml` no longer lists `nsh-testing`; clippy and build emit no warning. `grep -r nsh-testing`
finds only `spikes/g1-engine/Cargo.toml:18`, which is outside the workspace and has its own version.

### 7. MINOR — `<Audio>` base directory: fixed (one residual doc clause, R1)

`README.md:150`, `docs/api.md:39` and `tsx/index.tsx:178` now say the app directory (the entry's
nearest `nsh.json`), matching `Bundle::asset_root` used by `resolve_audio` (`render.rs:768-788`) and
by `asset:/…` images. The TSX comment still advertises data URIs, which the renderer rejects; see R1.

### 8. MINOR — regression coverage: fixed, and genuinely pre-fix-failing

I copied the working tree to `.../audit-FINAL-recheck/prefix`, restored only
`crates/supermotion/src/{render,cli}.rs` from HEAD (keeping every new test), and ran the new tests:

| test | pre-fix result | post-fix (final tree) |
|---|---|---|
| `render::a_static_png_sequence_writes_every_frame` | FAILED 0.21 s: `Invalid("a still sequence cannot repeat a held frame")` | pass |
| `render::a_missing_output_parent_returns_a_typed_error_instead_of_hanging` | FAILED 10.83 s: `the render hung on a missing output directory` | pass |
| `render::a_frame_range_muxes_the_audio_inside_it` | FAILED: `peak -91 dB` | pass |
| `render::out_of_range_concurrency_is_rejected` | FAILED: `0` rendered instead of erroring | pass |
| `cli::an_ffmpeg_that_exits_immediately_fails_the_render` | FAILED 10.02 s: CLI killed at the test timeout | pass |
| `cli::a_missing_output_parent_fails_instead_of_hanging` | FAILED 10.01 s: CLI killed at the test timeout | pass |
| `cli::progress_prints_one_line_per_written_frame` | FAILED: extra `frame 0/3` line | pass |
| `cli::an_out_of_range_concurrency_is_rejected` | FAILED: exit 0, expected 1 | pass |
| `driver::a_sequence_rebases_component_children_but_not_inline_expressions` | PASS (pins existing behaviour) | pass |

This reproduces `docs/progress/FINAL-fix.md`'s regression table exactly.

### 9. MINOR — unbounded `--concurrency`: fixed

`render.rs:427-431` checks `1..=MAX_CONCURRENCY` (256) at the top of `run`, before `compile`,
audio collection or any thread spawn. `--concurrency 0`, `257` and `18446744073709551615` all exit 1
with `ERR_MOTION_INVALID: concurrency must be between 1 and 256, got N` in 0 s; `--concurrency 256`
still works (PNG sequence: 20 files, 4 s). Help text (`cli.rs:82,133`) and `README.md:57` document
1-256.

## `docs/verification.md` defects

| defect | status |
|---|---|
| 1 MEDIUM `<Sequence>` docs trap | fixed with finding 4 |
| 2 LOW unused `nsh-testing` | fixed with finding 6 |
| 3 COSMETIC extra progress line | fixed with finding 5 |
| 4 INFO VideoToolbox bytes differ across concurrency | unchanged, expected and documented in README |
| 5 INFO README speed numbers conservative | unchanged, no action required |

## Extra checks requested by the task

### (a) Hang table on the release binary

All under `/private/tmp/claude-501/s/007079158294/scratchpad/audit-FINAL-recheck/hang`, 5 s timeout,
fresh `init` project, `static.tsx` is a 20-frame static composition:

```
CASE missing-parent exit=1 wall=1s
[out#0/mp4 @ ...] Error opening output missing-dir/out.mp4: No such file or directory
Error opening output file missing-dir/out.mp4.
Error opening output files: No such file or directory
pgrep ffmpeg: (none)

CASE fake-start exit=1 wall=0s
supermotion: ERR_MEDIA_FFMPEG_FAILED: ffmpeg failed (exit status: 1)
pgrep ffmpeg: (none)

CASE fake-drain exit=1 wall=1s
supermotion: ERR_MEDIA_FFMPEG_FAILED: ffmpeg failed (exit status: 1)
pgrep ffmpeg: (none)

CASE static-png exit=0 wall=0s
frame 18/20
frame 19/20
frame 20/20
static_png_files=20  (frame-00000.png ... frame-00019.png)
pgrep ffmpeg: (none)

pgrep -fl ffmpeg after all cases: (none)
```

Fast-fail message on the missing-parent case is ffmpeg's own stderr, as intended by the fix.

### (b) Fresh project: `init` then render

```
$ supermotion init
scaffolded video.tsx, nsh.json, README.md, .gitignore in .
$ supermotion compositions video.tsx
video.tsx:
  main             1920x1080  30 fps  150 frames  5.00s
$ supermotion render video.tsx -o out.mp4
out.mp4 - 150 frames (150 painted, 0 held) in 0.84s (179.6 fps)
$ ffprobe -v error -count_frames -show_entries stream=...,color_space,color_primaries,color_transfer:format=duration,format_name out.mp4
index=0 codec_name=h264 codec_type=video width=1920 height=1080 pix_fmt=yuv420p
r_frame_rate=30/1 nb_read_frames=150 color_space=bt709 color_transfer=bt709 color_primaries=bt709
format_name=mov,mp4,m4a,3gp,3g2,mj2 duration=5.000000
```

`nb_read_frames` (150) equals the composition's `durationInFrames`.

### (c) Determinism, software, 1 vs 8 painters

```
$ supermotion render video.tsx -o c1.mp4 --hardware software --concurrency 1 --frame-hashes h1.txt --quiet
$ supermotion render video.tsx -o c8.mp4 --hardware software --concurrency 8 --frame-hashes h8.txt --quiet
150 h1.txt / 150 h8.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  h1.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  h8.txt
diff h1.txt h8.txt -> (empty)   HASHES_IDENTICAL
$ ffmpeg -v error -i c1.mp4 -f framemd5 md5-1.txt ; same for c8
160 md5-1.txt / 160 md5-8.txt
diff md5-1.txt md5-8.txt -> (empty)   FRAMEMD5_IDENTICAL
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  c1.mp4
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  c8.mp4
cmp c1.mp4 c8.mp4 -> (empty)   MP4_IDENTICAL
```

### (d) `--frames 30-59` with an `<Audio>` starting at frame 30

```
$ supermotion render video.tsx -o part.mp4 --frames 30-59 --hardware software --quiet
part.mp4 - 30 frames (30 painted, 0 held) in 0.14s (207.9 fps)
index=0 h264 320x180 yuv420p 30/1 nb_read_frames=30
index=1 aac 48000 Hz 2 ch
duration=1.000000
mean_volume: -26.0 dB
max_volume: -22.8 dB
```

`max_volume > -60 dB` holds with a 37 dB margin; it also holds for the first 0.1 s of the file.

## Regression review (nothing found that breaks a contract)

* **Determinism**: identical per-frame RGBA hashes, decoded `framemd5` and MP4 bytes at 1 and 8
  painters; repeated runs identical. The diff touches neither the scene, the painter nor the engine
  stepping.
* **Held frames (video)**: `static.tsx` 20 frames -> `1 painted, 19 held`, 20 decoded frames, 20
  hash lines all the same digest. `--frames 30-59 --frame-hashes` writes 30 lines `00030..00059`
  that equal lines 31-60 of the full render.
* **Wrong ffmpeg args**: no argument string changed. The new audio values are still validated by
  `EncoderConfig::validate` (`start_s` finite/non-negative, `trim_end_s > trim_start_s`, volume
  finite/in range), and `-t` still caps the mux at `range.count()/fps`.
* **Panics / overflow**: `concurrency` is bounded before `Vec::with_capacity` and the channel
  capacities; `u64::from(index - first)` cannot underflow because only frames >= `range.start` are
  dispatched. `Error` cannot be poisoned away: both mutexes use `poisoned.into_inner()`.
* **Unhandled errors**: every painter/pump failure is recorded and returned; a successful
  `stepped` still fails the render if a worker recorded an error (so a failed PNG write cannot be
  reported as success).
* **Zombie ffmpeg**: `pgrep -fl ffmpeg` empty after every case above; the missing-parent,
  early-exit-0, early-exit-1, drain-then-exit-1, concurrency 1/256 and 50 repeat runs.
* **Showcase**: 180 frames, h264 1920x1080 yuv420p 30/1, AAC stereo, 6.000 s, `mean -30.7 dB /
  max -27.1 dB` and `encoder=Lavc63.1.102 h264_videotoolbox` - the same numbers as the earlier
  verification, so the audio mux at `from=0` is unchanged.
* **Error contract**: all 15 audit cases still return typed errors with the documented exit codes
  (1 for runtime errors, 2 for clap value errors), each in 0-1 s: missing entry, unknown
  composition, reversed/bad/out-of-range `--frames`, missing ffmpeg, `--scale 0`, bad props, bad
  bitrate, ProRes into `.mp4` (`ERR_MEDIA_INVALID_CONFIG`), `inspect` on a missing file, output path
  that is a directory, and the three concurrency values.
* **No new dead code in production paths**; only the arm discussed in R4 is unreachable.
* **No changes outside the repo**: `git -C /Users/hmziq/frameworks/nsh status --short` is empty
  (HEAD `340f32387`), `git -C /Users/hmziq/nsh/skia status --short` is empty, and no file outside
  `/Users/hmziq/nsh/motion` was written by the fix (the new files are the two test files, this
  report, the audit/verification artifacts and `docs/progress/FINAL-fix.md`).

## Findings

### R1. minor — `tsx/index.tsx:178` advertises data-URI audio that the renderer rejects

`AudioProps.src` now says "a path relative to the app directory (nearest `nsh.json`), `asset:/…`,
or a data URI". `resolve_audio` (`crates/supermotion/src/render.rs:772-774`) rejects data URIs with
`ERR_MOTION_INVALID: audio data URIs are not supported yet`, `docs/api.md:39` does not mention data
URIs, and `README.md:219` says data audio is rejected. Reproduced:

```
$ supermotion render data-audio.tsx -o data.mp4 --quiet
supermotion: ERR_MOTION_INVALID: audio data URIs are not supported yet: use a file path or an asset import
```

The clause predates this fix, but the line was rewritten here, so it is worth correcting now.
Fix: drop "or a data URI" from the comment (or implement data-URI audio; not for v1).

### R2. minor — cross-crate error classification by literal message

`render.rs:686-691` decides that the pump's last error is "only a consequence" by comparing the
string `"the encoder writer has stopped"`, which is defined in
`crates/nsh-media/src/writer.rs:22`. `render.rs:586` similarly compares `"the paint workers
stopped"` with the literal at `:565`. If either message is reworded, the fallback
silently changes: the render still exits 1 with a typed error, but a dead encoder would be reported
as `ERR_MEDIA_WRITER: the frame pump stopped` instead of `ERR_MEDIA_FFMPEG_FAILED` (and the new
tests would fail). Fix: export a `pub const WRITER_STOPPED: &str` from `nsh-media` and use a local
`const PAINTERS_STOPPED: &str = "the paint workers stopped"` in `render.rs`; or match on a typed
`MediaError::Stopped` variant.

### R3. minor — the pump's real error can be beaten by the painters' consequence error (race)

`render.rs:486-488` records the pump failure only after `pump_frames` returns. Returning drops the
`jobs` receiver, which wakes painters blocked in `Sink::store`; they record
`ERR_MEDIA_WRITER: the frame pump stopped` into the same first-wins slot (`:319-324`). The pump
thread usually wins (it is already running), and 50 repeated failure runs plus the suite never
produced the other code, but the precedence (and the `assert_eq!(code, "ERR_MEDIA_FFMPEG_FAILED")`
in the new tests) rests on scheduling. Fix: call `record_failure` inside `pump_frames` before it
returns (e.g. wrap the body and record before dropping locals), or in `run` treat "the frame pump
stopped" as a consequence the same way as "the paint workers stopped", keeping the slot's error.

### R4. minor — unreachable `Sink::duplicate` arm for still modes

`render.rs:371-377`: the `_ => Err("a still sequence cannot repeat a held frame")` arm is now
unreachable, because duplicates are dispatched only when `video` is true (`:556`) and video renders
always use `Sink::Pump`. Not a bug; it is an invariant guard. Fix if you want to satisfy the "no
dead code" rule: either delete the arm (and let the impossible state be a debug assertion) or keep
it with a comment stating it is unreachable by construction. No action is required for correctness.

## Repository state

```
$ git status --short
 M Cargo.toml
 M README.md
 M crates/supermotion/src/cli.rs
 M crates/supermotion/src/render.rs
 M crates/supermotion/templates/README.md
 M crates/supermotion/tests/driver.rs
 M crates/supermotion/tests/render.rs
 M docs/api.md
 M tsx/index.tsx
?? crates/supermotion/tests/cli.rs
?? crates/supermotion/tests/fixtures/sequence-inline.tsx
?? docs/audits/FINAL-code.md
?? docs/audits/FINAL-recheck.md   (this report)
?? docs/evidence/e2e-*.png        (9 files, from the earlier verification)
?? docs/progress/FINAL-fix.md
?? docs/verification.md
```

`git diff HEAD --stat`: 9 files, +399 / -85 (excluding the new test files). HEAD is `f905de2`; I
made no commit. The two new test files and the untracked audit artifacts are the only additions in
the working tree.

## Limits of this audit

* `preview`/`--watch` was not run here or by the earlier verification; the diff does not touch it
  (`cli.rs`'s only change is the progress predicate and the concurrency help text).
* Codecs other than H.264 were not re-rendered (the diff changes no codec argument); the ProRes
  container mismatch was exercised as an error path only.
* VideoToolbox byte-instability across concurrency is unchanged and still documented; the `auto`
  path was exercised through the init and showcase renders (`h264_videotoolbox` tag confirmed).
* The Linux CI leg (Skia from source) was not run here.
