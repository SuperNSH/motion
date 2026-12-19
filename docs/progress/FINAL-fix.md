# FINAL-fix — the whole-repo audit findings

Status: **done**. Date: 2026-12-10. Repo `/Users/hmziq/nsh/motion`, branch `master` at `f905de2`,
working tree not committed. Owner: orchestrator `t17y` / FINAL-fix.

Audit source: `docs/audits/FINAL-code.md` (findings 1-9) and `docs/verification.md` (defects).
Every finding below is fixed, and the regression test named for it was seen to fail on the pre-fix
source before being seen to pass on the fixed source.

## Fixes

### 1. BLOCKER — render pipeline deadlock (`src/render.rs`)

- After spawning the painters, `run` drops its `Arc<Mutex<Receiver<Task>>>`. The painters now own the
  only receiver, so when the last one exits `work_sender.send` returns `Disconnected` instead of
  blocking forever on a full queue.
- A paint or pump thread records its first real failure in a shared slot. The engine's generic
  `"the paint workers stopped"` is treated as a consequence: if the slot holds a failure when the
  engine stops, that failure is returned instead. A real engine error (app error, gate timeout)
  still wins.
- `pump_frames` now always calls `OrderedWriter::finish`, including after its own error, so a dead
  ffmpeg surfaces its real `ERR_MEDIA_FFMPEG_FAILED` stderr instead of the writer's generic
  "channel stopped" error.
- Tests: `tests/render.rs::a_missing_output_parent_returns_a_typed_error_instead_of_hanging`
  (library, 10 s `recv_timeout`) and `tests/cli.rs::an_ffmpeg_that_exits_immediately_fails_the_render`,
  `tests/cli.rs::a_missing_output_parent_fails_instead_of_hanging` (subprocess, 10 s hard timeout).
  Pre-fix: all three hung and were killed at the timeout. Post-fix: exit 1 with
  `ERR_MEDIA_FFMPEG_FAILED` in 0.2-0.9 s.

### 2. BLOCKER — static PNG sequences (`src/render.rs`)

- Held-frame dedupe is now `video && last_painted == hash`; PNG stills and sequences always dispatch
  `Task::Paint` and never update `last_painted`.
- Test: `tests/render.rs::a_static_png_sequence_writes_every_frame` renders `static.tsx --frames 0-2`
  with two painters and asserts three files exist and all three decode to identical pixels.
  Pre-fix: failed with `Invalid("a still sequence cannot repeat a held frame")` after one file.

### 3. MAJOR — audio muxed at the wrong offset for `--frames` (`src/render.rs`)

- `audio_inputs` now takes the range start and output duration. It subtracts the range start from
  each clip's timeline position, advances `trim_start_s` when a clip began before the range, caps
  source trims by the enclosing sequence's end, and drops clips whose mapped end is `<= 0` or whose
  start is at/past the output end.
- Tests: `tests/render.rs::a_frame_range_muxes_the_audio_inside_it` renders a 60-frame composition
  with a 1 s 440 Hz tone at frame 30; `--frames 30-59` is asserted non-silent with ffmpeg
  `volumedetect` (`max_volume > -40 dB`). Pre-fix: `max_volume: -91 dB` (digital silence).
  Post-fix measured `mean -26.0 dB, max -22.8 dB`.
  `src/render.rs::tests::audio_clips_map_into_the_rendered_range` pins the mapping arithmetic
  (clip before the range shifts its trim; inside the range shifts its start; outside is dropped).

### 4. MAJOR (docs) — `<Sequence>` rebasing (`README.md`, `docs/api.md`, `tsx/index.tsx`, template README)

- All surfaces now state the same rule: components inside `<Sequence>` see the rebased frame when
  they call `useCurrentFrame()` in their own body; inline JSX expressions are evaluated in the
  parent's scope and keep the parent frame (same as Remotion).
- `docs/api.md` and `README.md` each carry a two-form example. `<Audio>`'s base directory is fixed
  with it (finding 7): the app directory, the entry's nearest `nsh.json`.
- Test/fixture: `tests/fixtures/sequence-inline.tsx` and
  `tests/driver.rs::a_sequence_rebases_component_children_but_not_inline_expressions` step a
  `<Sequence from={20}>` and assert `child frame-20` alongside `inline <composition frame>`.
  The behaviour was already correct, so this test passes pre- and post-fix; it pins the documented
  contract.
- Checked `examples/hello`, `examples/showcase` and `templates/video.tsx`: all sequence content is a
  component (`<SecondScene />`, `<LowerThird />`), so no frame math changed. The scaffold README
  wording was unified; its text is not a behaviour dependency.

### 5. MINOR — progress accounting (`src/cli.rs`, `src/render.rs`)

- The non-terminal progress line prints only when `done() > 0`, so a 10-frame render prints ten
  lines, not eleven.
- `write_frame` now sends the frame to the ordered writer first and emits `Wrote`/`Hash` only after
  `FrameSender::send` succeeds; a failed write can no longer inflate the count.
- Test: `tests/cli.rs::progress_prints_one_line_per_written_frame` renders `--frames 0-2` and asserts
  stderr is exactly `frame 1/3`, `frame 2/3`, `frame 3/3`. Pre-fix it also printed `frame 0/3`.

### 6. MINOR — unused workspace dependency

- Removed `nsh-testing = "0.9.0"` from the root `[workspace.dependencies]`. No crate used it; the
  Cargo warning is gone from build/clippy output. `spikes` is excluded from the workspace and keeps
  its own explicit dependency.

### 7. MINOR — `<Audio>` base directory

- `docs/api.md` and `README.md` now say a relative `src` resolves against the app directory (the
  entry's nearest `nsh.json`), matching `Bundle::asset_root`; `tsx/index.tsx`'s `AudioProps.src`
  comment says the same. `docs/architecture.md` already had it right.

### 8. MINOR — regression coverage

- New tests: 2 for finding 1 (library + CLI), 1 for finding 2, 2 for finding 3 (ffmpeg level and
  mapping arithmetic), 1 for finding 4, 1 for finding 5, 1 for finding 9. The pre-fix runs are
  recorded under "Regression proof" below.

### 9. MINOR — unbounded `--concurrency` (`src/render.rs`)

- `run` validates `concurrency` against `1..=256` before compiling or spawning anything and returns
  `ERR_MOTION_INVALID`; `0` is rejected instead of silently becoming 1, and `usize::MAX` no longer
  reaches `Vec::with_capacity`. The clap help and the README table say 1-256.
- Tests: `tests/render.rs::out_of_range_concurrency_is_rejected` (`0`, `257`, `usize::MAX`) and
  `tests/cli.rs::an_out_of_range_concurrency_is_rejected` (same values through clap). Pre-fix, `0`
  rendered successfully and `usize::MAX` panicked on the engine thread.

## Regression proof (pre-fix source, new tests kept)

`git stash push -- crates/supermotion/src/render.rs crates/supermotion/src/cli.rs`, then:

| test | pre-fix result |
|---|---|
| `render::a_static_png_sequence_writes_every_frame` | FAILED 0.18 s: `a still sequence cannot repeat a held frame` |
| `render::a_missing_output_parent_returns_a_typed_error_instead_of_hanging` | FAILED 10.14 s: timeout, then `ERR_MEDIA_WRITER` on a shorter variant |
| `render::a_frame_range_muxes_the_audio_inside_it` | FAILED: `max_volume: -91 dB` |
| `render::out_of_range_concurrency_is_rejected` | FAILED: `0` rendered 20 frames instead of erroring |
| `cli::an_ffmpeg_that_exits_immediately_fails_the_render` | FAILED 10.02 s: process killed by the test timeout |
| `cli::a_missing_output_parent_fails_instead_of_hanging` | FAILED 10.02 s: process killed by the test timeout |
| `cli::an_out_of_range_concurrency_is_rejected` | FAILED: exit 0, expected 1 |
| `cli::progress_prints_one_line_per_written_frame` | FAILED: extra `frame 0/3` line |
| `driver::a_sequence_rebases_component_children_but_not_inline_expressions` | PASS (pins correct existing behaviour; the docs were wrong) |

The stash was popped afterwards; the fixed tree is what the gates below ran on.

## Gates (final tree)

```
cargo fmt --all -- --check                            -> exit 0
cargo clippy --workspace --all-targets -- -D warnings -> exit 0, no warnings
cargo test --workspace                                -> 167 passed, 0 failed, 0 ignored
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps -> exit 0
```

Test targets: nsh-media unit 34, nsh-media `ffmpeg_pipeline` 12, supermotion unit 9,
supermotion `cli` 4 (new), supermotion `driver` 30, supermotion `render` 16, nsh-render unit 2,
nsh-render `painter` 17, nsh-render `text_engine` 6, nsh-scene unit 37; doc-tests 0.
157 tests before this task, 167 after.

## Release-binary CLI checks (final `target/release/supermotion`)

Each case ran in a fresh `init` project under
`/private/var/folders/3m/n_lrz2md0bnbfxwbm99rc9d80000gn/T/opencode/finalfix-release` through a Perl
fork/exec harness with a 5 s acceptance limit and a 10 s kill timeout. A fake ffmpeg either exits
immediately or reads 200 KB then exits 1 (both by absolute path in `FFMPEG`).

| case | exit | wall | code |
|---|---|---|---|
| missing entry | 1 | 1.26 s (first run) | `ERR_MOTION_IO` |
| unknown `--composition` | 1 | 0.07 s | `ERR_MOTION_COMPOSITION` |
| `--frames 50-10` | 2 | 0.01 s | clap usage (`ERR_MOTION_INVALID` text) |
| `--frames xx` | 2 | 0.01 s | clap usage |
| `--frames 0-999` | 1 | 0.09 s | `ERR_MOTION_INVALID` |
| `FFMPEG=/nonexistent/ffmpeg` | 1 | 0.10 s | `ERR_MEDIA_FFMPEG_NOT_FOUND` |
| `--scale 0` | 1 | 0.01 s | `ERR_MOTION_INVALID` |
| bad `--props` | 1 | 0.01 s | `ERR_MOTION_INVALID` |
| bad `--bitrate` | 1 | 0.01 s | `ERR_MOTION_INVALID` |
| codec/container mismatch | 1 | 0.10 s | `ERR_MEDIA_INVALID_CONFIG` |
| `inspect` missing file | 1 | 0.09 s | `ERR_MEDIA_FFPROBE_FAILED` |
| output path is a directory | 1 | 0.09 s | `ERR_MEDIA_INVALID_CONFIG` |
| output parent missing | 1 | 0.19 s | `ERR_MEDIA_FFMPEG_FAILED` |
| ffmpeg exits at startup | 1 | 0.19 s | `ERR_MEDIA_FFMPEG_FAILED` |
| ffmpeg eats 200 KB then exits | 1 | 0.18 s | `ERR_MEDIA_FFMPEG_FAILED` |

`pgrep -fl ffmpeg` was empty after the table. No fake output file was created.

## Positive release checks

- `init` template render: `150 frames (150 painted, 0 held)`, `inspect` reports 1920x1080 h264
  yuv420p 30/1, bt709/bt709/bt709/tv, 5.000 s.
- static composition: `frames --frames 0-2` wrote `frame-00000.png` through `frame-00002.png`
  with progress lines `frame 1/3`, `frame 2/3`, `frame 3/3`.
- tone at frame 30: `render --frames 30-59` produced 30 video frames plus an AAC track, 1.000 s;
  `volumedetect` gives `mean -26.0 dB, max -22.8 dB` (non-silent).

## Notes and decisions

- The audit's suggested `drop(work)` is necessary but not sufficient to report ffmpeg's error: the
  engine error would otherwise mask the pump's. The shared failure slot and the pump's
  finish-on-error are what make the dead-encoder case return `ERR_MEDIA_FFMPEG_FAILED`.
- A clip wholly outside the rendered range is dropped rather than muxed silently; if no clips
  remain, the encoder is configured with no audio and ffmpeg writes a video-only file.
- `--concurrency` above 256 is rejected rather than clamped so a typo is visible; the default
  `min(8, cores)` is unchanged.
- No files outside `/Users/hmziq/nsh/motion` were modified. The audit's untracked
  `docs/audits/FINAL-code.md`, `docs/verification.md` and `docs/evidence/e2e-*.png` were left
  untouched. Nothing was committed.

## Residual minors (R1-R4) — recheck findings

Status: **done**. Date: 2026-12-10. Working tree on `7a702ac`, not committed. Source:
`docs/audits/FINAL-recheck.md` findings R1-R4.

### R1 — audio comment advertised data URIs

`tsx/index.tsx`'s `AudioProps.src` no longer says "or a data URI". The renderer rejects
data-URI audio with `ERR_MOTION_INVALID` (already stated in `README.md` and `docs/api.md`), so
the comment now matches. Docs-only change, no test.

### R2 — cross-crate error classification by literal message

- `nsh-media` exports `WRITER_STOPPED` from `writer.rs` (used by `FrameSender::send` and
  re-exported at the crate root); `render.rs` matches the constant instead of the literal.
- The renderer's own repeated messages are now `PAINTERS_STOPPED` (the `work_sender.send` error
  and the `stepped` comparison) and `PUMP_STOPPED` (both sink sends).
- `stopped_writer` became `writer_stopped(&error, message)`, so the pump and painter checks share
  one matcher. No behaviour change; the ffmpeg failure tests still assert `ERR_MEDIA_FFMPEG_FAILED`.

### R3 — pump failure could lose to the painters' consequence error

- A painter whose sink send fails because the pump is gone (`Writer("the frame pump stopped")`)
  now exits cleanly instead of recording that consequence in the first-wins failure slot. The
  pump thread records its own encoder/writer error before the render reads the slot, so the
  reported code no longer depends on which thread reaches the slot first.
- Test: `crates/supermotion/src/render.rs::tests::a_painter_treats_a_stopped_pump_as_a_consequence`
  runs `paint` with a closed pump channel. Pre-fix it failed with
  `Err(Media(Writer("the frame pump stopped")))`; post-fix it passes.
- `tests/render.rs::a_missing_output_parent_returns_a_typed_error_instead_of_hanging` and
  `tests/cli.rs::an_ffmpeg_that_exits_immediately_fails_the_render` still assert
  `ERR_MEDIA_FFMPEG_FAILED`; run 3 and 5 extra times after the change, all passed.

### R4 — unreachable still-mode duplicate arm

`Sink::duplicate` now accepts only `Sink::Pump`; the still case is an `unreachable!` invariant
guard with a comment (held frames are dispatched only for video renders, which always pump)
instead of an error arm that could never run. If the guard ever fires, `run` still turns the
painter panic into `ERR_MOTION_ENGINE: a paint thread panicked`.

### Gates

```
cargo fmt --all -- --check                            -> exit 0
cargo clippy --workspace --all-targets -- -D warnings -> exit 0, no warnings
cargo test --workspace                                -> 168 passed, 0 failed, 0 ignored
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps -> exit 0
```

Test targets: nsh-media unit 34, nsh-media `ffmpeg_pipeline` 12, supermotion unit 10 (one new),
supermotion `src/main.rs` 0, supermotion `cli` 4, supermotion `driver` 30, supermotion `render` 16,
nsh-render unit 2, nsh-render `painter` 17, nsh-render `text_engine` 6, nsh-scene unit 37,
doc-tests 0. 167 before this round, 168 after.

Changed files: `crates/nsh-media/src/{lib,writer}.rs`, `crates/supermotion/src/render.rs`,
`tsx/index.tsx`, this section. Nothing committed.
