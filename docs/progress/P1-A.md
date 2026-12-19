# P1-A — Workspace scaffold + nsh-media (A1/A2)

Status: **done**. Date: 2026-12-10. Repo: `/Users/hmziq/nsh/motion`, branch `master`, not committed.

## What was built

### Workspace scaffold (root)

- `Cargo.toml`: resolver 3, members `crates/*`, excludes `spikes` and `examples`; `[workspace.package]`
  edition 2024, rust-version 1.97, MIT, authors `hmziqrs`, repository `SuperNSH/supermotion`;
  `[workspace.dependencies]` pins `skia-safe = "=0.157.0"` (`textlayout`, `svg`, `webp`), the NSH crates
  that exist at 0.9.0 (`nsh-core`, `nsh-engine`, `nsh-testing`, `nsh-bundler`), plus `blake3`, `png`,
  `jpeg-encoder`, `serde_json`, `tempfile`.
- `rustfmt.toml` (`max_width = 120`, `use_small_heuristics = "Max"`), `.gitignore`, MIT `LICENSE`,
  `CHANGELOG.md` (Unreleased), `justfile` (`fmt`, `check`, `test`), `AGENTS.md`, short `README.md`
  (status "in development", planned `supermotion init` / `render`), `nsh.json`
  (`{"nsh": ">=0.9.0", "exports": {"supermotion": "tsx/index.tsx"}}`), `tsx/index.tsx` placeholder.
- `.github/workflows/ci.yml`: `format` job plus a `rust` matrix on `ubuntu-latest`/`macos-latest`.
  Clippy `--workspace --all-targets -- -D warnings`, `cargo test --workspace`, ffmpeg installed with
  `brew install ffmpeg` / `apt-get install ffmpeg`. Action SHAs and kache setup copied from
  `SuperNSH/skia`'s CI; toolchain 1.99.1.
- Four crates with workspace-inherited manifests: `nsh-scene`, `nsh-render`, `nsh-media`, `supermotion`.
  The first three lib.rs files are doc comments only; `supermotion` has a doc-only lib plus a
  `[[bin]] supermotion` that prints usage and exits 2. Other agents fill the stubs.

### `crates/nsh-media` (A1/A2)

Public API (all rustdoc'd):

- `Fps { num, den }` exact rational (`as_f64`, `as_arg` for ffmpeg `-r`, `duration_s`); `FrameSize`
  with byte-length helpers; `Frame`, straight unpremultiplied RGBA8 with length validation.
- `MediaError` with stable `code()` values: `ERR_MEDIA_FFMPEG_NOT_FOUND`, `ERR_MEDIA_FFMPEG_FAILED`,
  `ERR_MEDIA_FFPROBE_NOT_FOUND`, `ERR_MEDIA_FFPROBE_FAILED`, `ERR_MEDIA_INVALID_CONFIG`,
  `ERR_MEDIA_INVALID_FRAME`, `ERR_MEDIA_IO`, `ERR_MEDIA_WRITER`, `ERR_MEDIA_PNG`, `ERR_MEDIA_JPEG`.
  ffmpeg failures carry the last 4 KiB of stderr in the error and in `Display`.
- Stills: `write_png` (RGBA8, lossless), `write_jpeg(path, frame, quality)`, and `ImageSequence`
  (`png(dir)` / `jpeg(dir, quality)`) writing the required `frame-%05d.png` / `frame-%05d.jpg`
  pattern, creating the directory on first write. `png` + `jpeg-encoder` keep the crate skia-free.
- Encoder: `EncoderConfig { output, size, fps, frames, codec, crf, bitrate, hardware, pix_fmt, audio }`
  with `Codec::{H264, Hevc, ProRes422, ProRes4444, Vp9}`, `Container` inferred from `.mp4`/`.mov`/
  `.webm`, `Hardware::{Auto, Software, VideoToolbox}`, `PixelFormat`, and
  `AudioInput { path, start_s, trim_start_s, trim_end_s, volume }`.
  - Codec args: `libx264 -preset veryfast -crf 18`, `libx265 ... -tag:v hvc1`,
    `prores_ks -profile:v 3|4`, `libvpx-vp9 -row-mt 1 -crf 32 -b:v 0`; bitrate wins over CRF;
    VideoToolbox uses `h264_videotoolbox`/`hevc_videotoolbox -b:v` (default 12 Mbit/s) and is
    rejected outside macOS or for ProRes/VP9. `Auto` = VideoToolbox for H.264/HEVC on macOS.
  - Video chain is the G2 one: `-f rawvideo -pix_fmt rgba`, then
    `scale=out_color_matrix=bt709:out_range=tv,format=<pix_fmt>,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv`,
    output `-pix_fmt`, all four BT.709 tags, `-movflags +faststart` for mp4/mov. Alpha defaults:
    `yuva444p10le` (ProRes 4444), explicit `yuva420p` for VP9 alpha.
  - Audio: each input is a separate `-i`; per input
    `atrim=start=...[:end=...],asetpts=PTS-STARTPTS,aformat=sample_rates=48000:channel_layouts=stereo,volume=...,adelay=<ms>:all=1`,
    then `amix=inputs=N:normalize=0:dropout_transition=0`, mapped to AAC 192k (mp4/mov) or
    Opus 160k (webm). `-shortest` is never used; with audio, `-t` is set to `frames / fps` so short
    audio cannot truncate the video.
  - `FfmpegEncoder::spawn` / `write_frame` / `finish` (`EncodeSummary { output, frames, duration_s,
    bytes }`), stderr drained on its own thread, stdin closed on finish, typed `FfmpegFailed` with
    the stderr tail, `ERR_MEDIA_FFMPEG_NOT_FOUND` with an install hint, `FFMPEG` env override.
- `OrderedWriter::new(encoder, capacity)` + cloneable `FrameSender`; senders queue `(index, Frame)`,
  one writer thread reorders in a `BTreeMap` and writes strictly by index. Duplicate/out-of-range
  indices, missing frames and non-zero exits are typed errors. `FFPROBE` override for `probe`.
- `probe(path) -> ProbeInfo { codec, width, height, frames, fps, pix_fmt, duration, has_audio,
  color_space, color_primaries, color_transfer, color_range }` via `ffprobe -count_frames -of json`.

## Commands run and results

Local toolchain: rustc/cargo 1.100.1, ffmpeg/ffprobe 9.0.2 on PATH.

```
cargo fmt --all -- --check
  exit 0, no output.

cargo clippy --workspace --all-targets -- -D warnings
  Finished dev profile; no clippy errors. (Cargo 1.100 prints six
  "unused workspace dependency" warnings for the pinned skia/NSH/blake3 entries; they are
  intentional for upcoming crates and are cargo warnings, not clippy -D warnings.)

cargo test --workspace
  nsh-media unit tests:        24 passed
  nsh-media integration tests:  5 passed (0.43-0.48 s)
  supermotion/nsh-scene/nsh-render: 0 tests, pass.

just check   -> pass
just test    -> 24 + 5 tests pass
cargo run -q -p supermotion -> prints the usage text, exit 2 (placeholder by design).
```

Integration tests (in `crates/nsh-media/tests/ffmpeg_pipeline.rs`):

- `encodes_h264_mp4_in_frame_order_from_two_threads`: 30 synthetic 320x240 RGBA frames, two producer
  threads sending in descending order through an `OrderedWriter` (capacity 8); ffprobe reports
  `h264`, `320x240`, `nb_read_frames=30`, `yuv420p`, `30/1`, 1.0 s, no audio, and
  `color_space/primaries/transfer=bt709`, `range=tv`.
- `muxes_shorter_audio_without_truncating_the_video`: 0.5 s 440 Hz sine WAV generated by ffmpeg,
  muxed into a 1.0 s video; ffprobe `has_audio=true` and duration stays 1.0 s (proves `-t` instead
  of `-shortest`).
- `png_round_trip_is_lossless`: encode + decode through `png`, bytes identical.
- `jpeg_has_soi_and_eoi_markers`, `image_sequence_writes_zero_padded_files`.
- ffmpeg/ffprobe-dependent tests print a skip note when either binary is missing.

Manual smoke checks of the non-H.264 argument chains (real ffmpeg, 5 frames of random RGBA):

| output | ffprobe |
|---|---|
| `prores_ks -profile:v 4` + `yuva444p10le`, `.mov` | `prores`, 320x240, `yuva444p12le` (ProRes stores 12-bit) |
| `libvpx-vp9` + `yuva420p`, `.webm` | `vp9`, 320x240; `TAG:alpha_mode=1`, decoded frame is RGBA |
| `libx265 -crf 18 -tag:v hvc1`, `.mp4` | `hevc`, 320x240, `yuv420p`, `color_space=bt709` |

## Decisions and notes

- `png`/`jpeg-encoder` instead of Skia encoding: nsh-media stays free of Skia so it can compile and
  test anywhere.
- Audio is mixed with an `aformat` to 48 kHz stereo before `amix`; the test's mono sine would
  otherwise hit amix's channel-layout mismatch.
- Audio placement uses `adelay` in whole milliseconds (ffmpeg's own unit); sub-millisecond placement
  is not representable in v1. Trimming is filter-based, so ffmpeg decodes the source from its start.
- `-count_frames` in `probe` decodes the file; `frames` is the real decoded count, used by tests and
  the future `inspect` CLI.
- Workspace deps are pinned for crates the other agents will fill; Cargo 1.100 warns they are unused
  until then. No CI failure.
- The writer's reorder buffer can grow to a whole video if frame 0 is delayed; normal ascending
  claims keep it near the channel capacity. Documented on `OrderedWriter`.

## Limits / not verified

- VideoToolbox encoding is macOS-only. The argument builder is unit tested, and
  `auto_hardware_encodes_with_the_available_encoder` runs the real `h264_videotoolbox` path on this Mac
  (confirmed from the logged arguments) and software elsewhere; the Linux CI leg checks the rejection
  path.
- ffmpeg-not-found cannot be unit-tested without mutating PATH; the spawn error path maps
  `ErrorKind::NotFound` to `ERR_MEDIA_FFMPEG_NOT_FOUND` with the install hint.
- No commit, per the orchestrator's rule.

## Fixes after audit

Audit: `docs/audits/P1-A.md` (2026-12-10). Findings 1–8 are addressed; finding 8 is the wording fix
the audit allowed. Everything below was run on this machine (ffmpeg/ffprobe 9.0.2).

1. **Duplicate index after flush** — `OrderedWriter` rejects `index < next` before inserting into the
   reorder buffer, so a frame that already reached ffmpeg fails with
   `ERR_MEDIA_WRITER: frame index N was sent twice` instead of being silently dropped.
2. **stderr tail lost on non-UTF-8** — the reader drains ffmpeg's stderr with `read_to_end` and
   `String::from_utf8_lossy`, so one bad byte no longer erases the message. Same approach as
   `probe.rs`.
3. **`bytes: 0` on a failed stat** — `finish` returns `ERR_MEDIA_IO: stat <path>: ...` instead of a
   success summary with zero bytes.
4. **Even dimensions** — 4:2:0 (`yuv420p`, `yuva420p`) requires even width and height; 4:2:2
   (`yuv422p10le`) requires only an even width; 4:4:4 has no constraint. The error names the format,
   e.g. `yuv422p10le (4:2:2) needs an even width, got 319x240`. Checked directly with ffmpeg:
   320x241 `prores_ks -profile:v 3` encodes and ffprobe reports `prores`, `yuv422p10le`, 320x241,
   6 frames.
5. **`Codec::supports_alpha`** — deleted; it had no caller and was wrong for the default VP9 pixel
   format.
6. **Zero fps** — `Fps::try_new(num, den)` returns `ERR_MEDIA_INVALID_CONFIG` instead of panicking;
   `EncoderConfig::validate` also rejects a zero part. The validate test builds the invalid rate
   inside `time.rs`, the only module where the private fields allow it. `Fps::new` still panics by
   design for literals.
7. **Writer and stderr contract tests** — added: three frames through `OrderedWriter` (ffprobe sees
   3), a duplicate index after it was flushed, an out-of-range index, a missing frame, a frame past
   `config.frames`, a wrong-size frame, an 8 KiB `stderr_tail`, a multi-byte boundary and non-UTF-8
   stderr. The duplicate, odd-ProRes, 4:2:0 message and non-UTF-8 tests were run against the unfixed
   code and failed first: `Ok(EncodeSummary { frames: 2, .. })` for the duplicate,
   `InvalidConfig("yuv422p10le needs even width and height, got 320x241")`, the old 4:2:0 wording,
   and `""` for the stderr read.
8. **AGENTS.md** — the prebuilt-binary sentence is now qualified to Apple arm64 and says the Linux CI
   leg builds Skia from source unless a matching asset exists. The first CI run still has to show
   "DOWNLOAD AND INSTALL SUCCEEDED" on both legs.

### Hardware::Auto fallback

`Auto` probes `ffmpeg -hide_banner -encoders` once per process (`OnceLock`), caches the encoder
names, and picks VideoToolbox for H.264/HEVC on macOS only when `h264_videotoolbox` /
`hevc_videotoolbox` is listed; otherwise it uses `libx264` / `libx265`. Explicit
`Hardware::VideoToolbox` is unchanged: still rejected off macOS and for ProRes/VP9. Verified with a
wrapper `ffmpeg` that hides VideoToolbox from `-encoders` and delegates encoding to the real binary:
the logged argument list contains `-c:v libx264`, not `h264_videotoolbox`, and the test encode
succeeded. Against the real binary the same test logs `-c:v h264_videotoolbox` and also succeeds.

A listed VideoToolbox encoder that fails at runtime still reports ffmpeg's error. Frames are streamed,
so a retry would need the whole video buffered; the probe removes the common failure (an ffmpeg build
without the encoder).

### Commands run

```
cargo fmt -p nsh-media -- --check                        exit 0
cargo clippy -p nsh-media --all-targets -- -D warnings   exit 0
cargo test -p nsh-media                                  34 unit + 12 integration passed
cargo doc -p nsh-media --no-deps                         exit 0, no warnings
```

Not tested: the new `stat` error path (needs metadata to fail after ffmpeg succeeded). The
`FrameSize::is_even` helper was deleted with the old check; nothing else used it.
