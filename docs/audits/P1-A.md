VERDICT: PASS

# P1-A audit — workspace scaffold + nsh-media

Read-only audit on 2026-12-10, 00:33–00:52 PKT. Scope: the root scaffold (`Cargo.toml`, `justfile`,
`rustfmt.toml`, `.gitignore`, `LICENSE`, `CHANGELOG.md`, `AGENTS.md`, `README.md`, `nsh.json`,
`.github/workflows/ci.yml`), the four crate manifests, and `crates/nsh-media` in full.

The repo has no commits yet (`git log` fails) and every file is untracked, so "changed" means the current
working tree. The tree moved during the audit: other agents added `crates/nsh-render` (00:40–00:43) and
`crates/nsh-scene` (00:44). The audited P1-A files were last written 00:24–00:32 and did not change; the
"Gates" section separates the P1-A-only result from the current mixed-tree result. SHA-256 prefixes of the
audited bytes are at the end.

## Gates

### 00:35, P1-A-only tree (the state this audit is about)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

| step | result |
|---|---|
| fmt | exit 0, no output |
| clippy | exit 0; six Cargo manifest warnings (`unused workspace dependency` for skia-safe, nsh-core, nsh-engine, nsh-testing, nsh-bundler, blake3 — the deps staged for P1-B..E) |
| test | exit 0: nsh-media 24 unit + 5 integration passed; supermotion/nsh-scene/nsh-render 0 tests; doc-tests 0 |

`just check` exit 0, `just test` exit 0, `cargo run -q -p supermotion` prints the usage text and exits 2, all
as `docs/progress/P1-A.md` says.

### 00:50, current mixed tree (other agents' crates included)

| step | result |
|---|---|
| fmt | **exit 1**: diffs in `crates/nsh-render/src/fonts.rs`, `text.rs` (P1-D, in progress) |
| clippy | **exit 101**: `dead_code` on `new_collection` and `paragraph_from_spec` in `nsh-render` |
| test | exit 0: 24 (nsh-media unit) + 5 (nsh-media integration) + 1 (nsh-scene) + 6 (nsh-render) passed |

The failure is not in P1-A. Scoped to the audited crate at 00:46:

`cargo fmt -p nsh-media -- --check`, `cargo clippy -p nsh-media --all-targets -- -D warnings`,
`cargo test -p nsh-media` — all exit 0, 24 + 5 tests passed in 0.47 s.

## Findings

1. **minor** — `crates/nsh-media/src/writer.rs:68`
   `write_in_order` detects a duplicate only while the first copy is still in `pending`. A second send of
   an index that was already written (`index < next`) is inserted into `pending`, never flushed, and
   dropped at end-of-stream; `finish()` then succeeds when the total count happens to match. Reproduced:
   `frames = 1`, send 0, wait 150 ms, send 0 again → `send` returns `Ok`, `finish()` returns `Ok(1)`.
   `docs/progress/P1-A.md` says duplicate indices are typed errors; that holds only before the first copy
   is flushed. Fix: reject `index < next` before `pending.insert` with the existing "frame index {index}
   was sent twice" error, and add the test from finding 7.

2. **minor** — `crates/nsh-media/src/ffmpeg.rs:460`
   The stderr reader does `read_to_string` and ignores the error. `read_to_string` rolls the string back
   on invalid UTF-8, so one non-UTF-8 byte in ffmpeg's message (a path, typically) can erase the whole
   tail. Reproduced with a fake ffmpeg that writes `\xff` before `boom`: the error is
   `ERR_MEDIA_FFMPEG_FAILED: ffmpeg failed (exit status: 1)` with no tail, contradicting the crate docs
   and the progress report ("carry the last 4 KiB of stderr"). `probe.rs` already uses
   `String::from_utf8_lossy` for the same job. Fix: `read_to_end` into a `Vec<u8>`, then
   `String::from_utf8_lossy`.

3. **minor** — `crates/nsh-media/src/ffmpeg.rs:515`
   `std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0)` reports `bytes: 0` on a successful summary
   when the stat fails, so a caller cannot distinguish "empty output" from "output missing". Fix:
   `map_err(|error| MediaError::io(format!("stat {}", self.config.output.display()), error))?`.

4. **minor** — `crates/nsh-media/src/ffmpeg.rs:99-101, 256-260`
   `requires_even_dimensions` includes `Yuv422p10le`, so `validate()` rejects an odd height for ProRes 422
   with "needs even width and height". 4:2:2 subsamples horizontally only: ffmpeg encodes 320x241
   `yuv422p10le` without complaint (verified directly; ffprobe reports 320x241). The check is stricter than
   the format and the message is wrong for it. Fix: require width and height even for 4:2:0, width only for
   4:2:2, and word the error per format.

5. **minor** — `crates/nsh-media/src/ffmpeg.rs:31-33`
   `Codec::supports_alpha` has no caller and is wrong as a predicate: it returns true for VP9 even when
   the resolved pixel format is `yuv420p` (the default), which carries no alpha — only
   `pix_fmt = Yuva420p` does. ProRes 422 is false correctly. Fix: delete it (repo rule: dead code is
   deleted), or make it take the config and consult `resolved_pix_fmt`.

6. **minor** — `crates/nsh-media/src/time.rs:17-19`
   `Fps::new` panics when a part is zero. It is documented, but this is the constructor the CLI will feed
   parsed `--fps` input, so a bad flag becomes a panic instead of a typed `ERR_MEDIA_INVALID_CONFIG`. Fix
   when the CLI lands: add `Fps::try_new` (or take `NonZeroU32`) and have `EncoderConfig::validate` reject
   zero.

7. **minor** — `crates/nsh-media/src/writer.rs:60-78`, `ffmpeg.rs:478-498`, `util.rs:7-18`
   The documented error contract is untested: duplicate, out-of-range and missing indices, a frame past
   `config.frames`, a wrong-size frame, and `stderr_tail` truncation have no test; the integration tests
   exercise only the happy path. Findings 1 and 2 are exactly what such tests would catch. Fix: one unit
   test that encodes three frames (ffmpeg is already available to tests) plus pure tests for `stderr_tail`
   (an 8 KiB tail and a multi-byte boundary).

8. **minor** — `AGENTS.md:26-27` with `Cargo.toml:15`
   "`webp` selects a published prebuilt binary; without it skia-bindings builds Skia from source" is only
   true for the combination G2 measured on aarch64-apple-darwin. The download key is the whole sorted
   feature set (`...-jpegd-jpege-pdf-svg-textlayout-webpd-webpe-...`). In the rust-skia/skia-binaries
   0.157.0 release that key exists for `aarch64-apple-darwin` and `x86_64-apple-darwin`, but **not** for
   `x86_64-unknown-linux-gnu`: every Linux asset with webp also carries ganesh/gl/vulkan, and the plain
   Linux assets lack svg/webp. `nsh-render` already links skia-safe, so the `ubuntu-latest` leg will fall
   back to a full Skia source build (6 m 34 s on this Mac; likely longer on a runner). Fix: qualify the
   sentence with "on Apple arm64" and either accept the Linux source build explicitly or choose a Linux
   feature set that matches a published asset; confirm the first CI run prints "DOWNLOAD AND INSTALL
   SUCCEEDED" on both legs.

No blocker or major finding: the verdict is PASS.

## Verified end to end through the public API

A scratch crate outside the repo (`.../audit-P1-A/medcheck`, path dependency on `crates/nsh-media`)
produced real files with ffmpeg/ffprobe 9.0.2 on this machine:

| check | result |
|---|---|
| H.264 MP4, two producer threads, 30 frames 320x240 30/1 | codec h264, yuv420p, `nb_read_frames=30`, 1.000 s, `bt709/bt709/bt709/tv` |
| BT.709 matrix (solid red 255,0,0, decode raw YUV) | Y=63 U=102 V=240 — limited-range BT.709; BT.601 would be Y=81, full range Y=54 |
| Audio: 0.5 s tone into 1.0 s video, `-t` | `has_audio=true`, duration stays 1.0 s, frames exact |
| Audio placement/trim/mix: two inputs, start 0.25/0.5 s, trim 0.1–0.6 s, volume 0.5 | `atrim/asetpts/aformat/volume/adelay/amix` accepted by ffmpeg; 30 frames, audio, 1.0 s |
| WebM VP9 + Opus, 2 s audio on a 0.2 s video | streams `vp9|opus`, 6 frames, 0.208 s (the `-t` cut works) |
| ProRes 422 MOV | prores yuv422p10le, 6 frames, bt709/tv |
| ProRes 4444 alpha (RGBA 255,0,0,128) | decoded alpha plane 128 = source 128 |
| VP9 alpha, `alpha_mode=1` | decoded alpha 129 with `-c:v libvpx-vp9`; the default native decoder returns 255 (see Notes) |
| `Hardware::Auto` on this Mac (VideoToolbox) H.264 and HEVC | 12 frames each, exact counts, bt709/tv |
| ffmpeg refuses the output (path is a directory) | `ERR_MEDIA_FFMPEG_FAILED` in 75–175 ms, with ffmpeg's stderr; no hang |
| fake ffmpeg printing "Unknown encoder 'libx264'" and exiting 1 | `ERR_MEDIA_FFMPEG_FAILED` in 0.36 s, message preserved |
| `FFMPEG=/nonexistent/...` | `ERR_MEDIA_FFMPEG_NOT_FOUND` in ~0.2 ms with the install hint |
| duplicate/out-of-range/missing indices, extra frame, wrong-size frame | typed `ERR_MEDIA_WRITER` / `ERR_MEDIA_INVALID_FRAME` (duplicate hole in finding 1) |
| zombie processes after all runs | `pgrep ffmpeg` empty |

Scaffold checks:

- CI YAML parses with PyYAML 6.0.4 (`yaml.safe_load`, installed into a scratch `--target` because PyYAML was
  not on the system Python); jobs are `format` and `rust`.
- The three `uses:` SHAs in `ci.yml` are byte-identical to `SuperNSH/skia`'s
  (`actions/checkout@3d3c42e5…`, `dtolnay/rust-toolchain@683b588c…`, `kunobi-ninja/kache-action@ad731754…`);
  skia has two extra artifact actions in its publish job, which motion does not need.
- `Cargo.lock` is current (`cargo metadata --locked` succeeds).
- `spikes/` is out of the workspace: `cargo metadata` members are exactly the four crates, and each spike
  has its own `[workspace]`.
- `/Users/hmziq/frameworks/nsh` `git status --short` is empty before and after the audit; nothing under
  `SuperNSH/skia` was touched.
- `LICENSE` is byte-identical to skia's MIT text; `nsh.json`, `rustfmt.toml`, `README.md`, `CHANGELOG.md`
  and the progress report's claims (toolchain 1.100.1, ffmpeg 9.0.2, 24+5 tests, `just` gates, ProRes
  4444 → `yuva444p12le`, VP9 `alpha_mode=1`) all match what was run.

## Notes

- **VP9 alpha needs the libvpx decoder.** The alpha plane is encoded correctly (129 for a 128 source), but
  ffmpeg's default native VP9 decoder ignores it and yields 255. `docs/progress/P1-A.md:106` says "decoded
  frame is RGBA", which is true but does not show alpha; name the decoder if that line is used as evidence.
- **`Hardware::Auto` has no libx264 fallback.** VideoToolbox is tried first on macOS as G2 recommended, but
  if the encoder session fails the job fails; the fallback G2 mentioned is not implemented. It works on this
  Mac (both codecs), and CI sets `Software` explicitly, so nothing is red today.
- **Cargo manifest warnings** (`nsh-testing` unused at 00:50) come from the staged workspace dependencies;
  they disappear as P1-B..E consume them and do not affect the `-D warnings` exit code.
- **MSRV 1.97 is not machine-checked**: only 1.96.1, 1.98.1 and stable 1.100.1 are installed. Every API used
  (let-chains, `as_chunks_mut`, `u32::is_multiple_of`, `io::Error::other`) is stable well before 1.97, so the
  claim is plausible but unverified.
- The full-workspace gate result is time-dependent while P1-B..E write into the same tree; the P1-A-only run
  at 00:35 and the nsh-media-scoped run at 00:46 are the ones that describe this task.

## Audited bytes (sha256 prefix)

`Cargo.toml 2ad5339482543f35`, `justfile e43dd6d184b4a23b`, `nsh.json 4b6e1bd7ae779533`,
`rustfmt.toml 93ed1668bb2ca659`, `.gitignore e984541609a57cc8`, `AGENTS.md a31c12a82ded8c11`,
`README.md ebc65d029d2a66f4`, `CHANGELOG.md a180c623781e2695`, `LICENSE 210bbb617333f817`,
`.github/workflows/ci.yml 37dac8b82b6a0625`, `crates/nsh-media/Cargo.toml 726d888c67475d8e`,
`error.rs ebc25ab1a3ed1c29`, `ffmpeg.rs 9a8469597a3b0b14`, `frame.rs 221ede3dceb3a2d0`,
`lib.rs 70823d64a1c08acf`, `probe.rs 8fcdbe7210c91d18`, `still.rs 9807b430af39845a`,
`time.rs f22105470db1cd2a`, `util.rs 75639460396f4b39`, `writer.rs 7683d96640bb1f83`,
`tests/ffmpeg_pipeline.rs 5291427d90c773f5`.