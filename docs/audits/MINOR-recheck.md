VERDICT: PASS

# MINOR-recheck audit — R1–R4 of the uncommitted working tree

Read-only audit of `git diff HEAD` in `/Users/hmziq/nsh/motion` (HEAD `7a702ac`), 2026-12-10,
03:05–03:20 PKT. Machine: Apple M3 Max, macOS 27.2, rustc/cargo 1.100.1, ffmpeg/ffprobe 9.0.2.
Scope: the 5 modified files and the four residual minors in `docs/audits/FINAL-recheck.md`. I
edited no source file; scratch artifacts are under
`/private/tmp/claude-501/s/007079158294/scratchpad/audit-MINOR-recheck/`.

## Gates (independently run)

```
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
CHAIN_EXIT=0
```

* fmt: exit 0, no output.
* clippy: exit 0, no lint warnings. The only diagnostic is the known benign linker note
  (`__eh_frame section too large`) emitted when the test binaries link, not a clippy warning.
* test: **168 passed, 0 failed, 0 ignored** — nsh-media unit 34, nsh-media `ffmpeg_pipeline` 12,
  supermotion unit 10, supermotion `main` 0, `cli` 4, `driver` 30, `render` 16, nsh-render unit 2,
  `painter` 17, `text_engine` 6, nsh-scene unit 37, doc-tests 0. Matches `FINAL-fix.md`.
* `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps`: exit 0.

## R1–R4

| # | status | evidence |
|---|---|---|
| R1 | fixed | `tsx/index.tsx:178` no longer advertises data-URI audio; `resolve_audio` still rejects `data:` and README:219/docs/api match. No stale "data URI" clause in any user-facing file. |
| R2 | fixed | `WRITER_STOPPED` is a documented `pub const` in `crates/nsh-media/src/writer.rs:12-13`, used by `FrameSender::send` and re-exported; `render.rs` compares it and the local `PAINTERS_STOPPED`/`PUMP_STOPPED` constants. No remaining literal comparisons in `crates/*/src`. |
| R3 | fixed | `paint` (`render.rs:629-633`) returns `Ok` for the pump-stopped sentinel instead of recording the consequence; the pump wrapper records before its thread ends (`render.rs:493-496`) and `run` joins the pump before taking the first-wins slot (`render.rs:586-591`), so the encoder error is deterministic. Verified with the new test and real ffmpeg failures below. |
| R4 | fixed | `Sink::duplicate` (`render.rs:377-386`) only accepts `Sink::Pump` and guards the still case with `unreachable!` + comment. Held frames are dispatched only when `video` is true (`render.rs:563-566`) and every video render builds `Sink::Pump` (`render.rs:469-504`), so the guard is unreachable; a panic would still become `ERR_MOTION_ENGINE: a paint thread panicked` (`render.rs:581-584`). |

**New test is non-vacuous.** In a scratch copy of this tree with only the `paint` body restored to
HEAD, `a_painter_treats_a_stopped_pump_as_a_consequence` fails with
`Err(Media(Writer("the frame pump stopped")))`; in the audited tree it passes. This matches the
claim in `FINAL-fix.md`.

## Release binary checks

`supermotion init` in a fresh directory then `render video.tsx -o out.mp4`:

```
main 1920x1080 30 fps 150 frames 5.00s
out.mp4 - 150 frames (150 painted, 0 held)
ffprobe: h264 1920x1080 yuv420p 30/1 nb_read_frames=150
         color_space=bt709 color_primaries=bt709 color_transfer=bt709 duration=5.000000
```

Determinism, `--hardware software`:

```
concurrency 1 vs 8: 150 hash lines each, identical file sha256 d6d9ad91...
framemd5: 160 lines each, diff empty; c1.mp4 == c8.mp4 (sha256 54e20c56...)
a third concurrency-1 run is byte-identical too; pgrep ffmpeg -> none
```

The same project rendered with the binary built from HEAD `7a702ac` produces the same frame hashes
and the same MP4 bytes, so this diff changes no painted pixel or encoder input.

Error paths with the release binary (5 s watchdog, fresh `init` project, no zombies left):

```
missing output parent x5 -> exit 1, ERR_MEDIA_FFMPEG_FAILED (ffmpeg status 254), ~0.3 s
fake ffmpeg exit-1 x5     -> exit 1, ERR_MEDIA_FFMPEG_FAILED (status 1), ~0.2 s
fake ffmpeg drain+exit-1 x3 -> exit 1, ERR_MEDIA_FFMPEG_FAILED, ~0.6 s
frames output path is a file -> exit 1, ERR_MEDIA_IO: create outfile: File exists, 0.2 s
```

The race tests were repeated: the new unit test 10x, `a_missing_output_parent...` 5x and the CLI
suite 5x; all passed. `pgrep -fl ffmpeg` was empty after every batch.

## Repository state

`git status --short` shows the five files in `diff HEAD` (`crates/nsh-media/src/{lib,writer}.rs`,
`crates/supermotion/src/render.rs`, `docs/progress/FINAL-fix.md`, `tsx/index.tsx`) plus this report,
untracked. No other working-tree changes were made.
`git -C /Users/hmziq/frameworks/nsh status --short` is empty (HEAD `340f32387`);
`/Users/hmziq/nsh/skia` is clean too. Nothing committed.

## Findings

1. **minor** — `crates/supermotion/src/render.rs:35`: the new doc comment says "The engine error a
   painter sees when no paint worker is left to take tasks", but the error is created by the
   stepping thread when `work_sender.send` fails (line 573); no painter ever sees it. Behaviour is
   correct. Fix: reword to e.g. "The stepping thread's error when no paint worker is left to take
   tasks", or delete the comment.

No blockers or majors; the residual minors are fixed and no regression was found.
