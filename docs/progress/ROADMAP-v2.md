# Super Motion v2 roadmap

> **Historical snapshot (2026-12-11):** Superseded by subsequent merges including PR #12 (`feat/nsh-0.10.1-studio-3d-suite`) and PR #13 (`feat/rename-supermotion`). The GPU painter, `supermotion-3d` GPU path, and `nsh-webgpu` crates.io switch (`=0.3.0`) have landed; current benchmark numbers live in [bench/README.md](../../bench/README.md). Remaining open items are verifying the Windows and Linux native-encoder CI legs once CI clippy passes, and switching `nsh-skia-safe` back to `skia-safe` when upstream releases rust-skia#1405 and #1406.

Proposed 2026-12-11. Master is `df58c4e`; it does not contain PR #1 (`git merge-base --is-ancestor
origin/feat/complete-plan master` exits 1). PR #1 (head `576c86a`) is open and unmerged: 149 files,
+34,982/−954. Its claims (791 tests, 262–266 fps, native encoders, Windows/Linux CI) are unverified.

Latest completed CI run, 48624411579 (head 2687a72), failed clippy on ubuntu-latest and windows-latest
on unused imports (`Backend` at `tests/render.rs:13`; `Duration`, `Instant`, `thread`, `Cancel` in
`tests/video.rs`), so Test and Render never ran there; macOS passed in 20m20s and format passed.
Head 576c86a gates those imports; its run 48637186857 got past clippy on ubuntu but failed Test (exit 101), with Windows and macOS not finished.

Sizes: S = days, M = 1–3 weeks, L = 3–8 weeks, as in `motion-plan/PLAN.md`. Numbers are measured on
the M3 Max unless marked "target to measure".

## 1. Land PR #1
**Status:** implemented in PR #1, unmerged. **Size:** M.
**Why:** master has 168 tests (`docs/audits/MINOR-recheck.md`) and none of the 149-file, +34,982/−954
diff. The latest completed run fails clippy on Ubuntu and Windows before tests; macOS and format pass.
The PR body claims 791 tests and 262–266 fps on macOS; neither is independently verified.
**Scope:** land the two lint-gating commits, get all three OS legs through clippy, tests and the
scaffold render, audit the diff, merge.
**Acceptance:**
- `gh pr checks 1 -R SuperNSH/supermotion` → format and rust (ubuntu, macOS, windows) all pass; CI green on
  all OS legs, including item 2's native-encoder jobs.
- On merged master, `cargo test --workspace` → 0 failed; the 168 v1 tests still pass and the total reaches the claimed 791 (verify).
- `render --hardware software --concurrency 1/8 --frame-hashes` → `cmp` identical hashes and identical
  `ffmpeg -f framemd5` output.
- Independent read-only audit of `git diff master origin/feat/complete-plan` → no blockers or majors.
## 2. Prove the native Windows and Linux encoders
**Status:** implemented in PR #1, unmerged. **Size:** M.
**Why:** `PLAN.md` records the Windows Media Foundation and Linux GStreamer encoders as "written, not
run"; the PR README says the Windows leg "has not had a green run yet". CI installs ffmpeg on every
leg, so the scaffold render never uses `--encoder native`: no green run on Windows or Linux is recorded.
**Scope:** add CI renders with `FFMPEG`/`FFPROBE` pointed at missing paths and `--encoder native`,
validate the files with a separate ffprobe, and compare decoded frames to the ffmpeg path.
**Acceptance:**
- Ubuntu and Windows CI: `FFMPEG=/nonexistent FFPROBE=/nonexistent supermotion render video.tsx -o
  native.mp4 --encoder native --quiet` → exit 0; `inspect` in a normal shell → h264, 150 frames, 5.000 s.
- `ffmpeg -i native.mp4 -i ffmpeg.mp4 -lavfi psnr -f null -` → average PSNR ≥ 35 dB (target to measure).
- Linux native VP9/WebM render → `ffprobe` reports vp9, yuv420p, 30 frames.
- `pgrep -fl 'ffmpeg|ffprobe|gst-launch'` after each render → empty.
## 3. Put the main painter on the GPU
**Status:** not started. **Size:** L.
**Why:** G2's Metal section measured 4.7–5.0 ms/frame (paint 1.1, flush+sync 2.9–3.1, readback
0.7–0.8) against 12.5–12.9 ms for CPU paint plus straight readback (11.15–11.57 + 1.37), a 2.3–2.5×
gain even with a synchronous readback. PR #1's GPU work covers shaders and GPU views only; its README
still says "Painting is CPU Skia".
**Scope:** add a macOS Metal backend behind `--renderer metal` that consumes the same display list and
reads back asynchronously into pooled buffers; keep CPU as the default.
**Acceptance:**
- `render --renderer metal --hardware software --frame-hashes` at 1080p30 → exit 0; 1 vs 4 painters
  `cmp` identical.
- Two metal runs with the same input → identical hashes.
- Metal vs CPU frames 0, 37, 74, 111, 149 → PSNR ≥ 40 dB and SSIM ≥ 0.995 (target to measure).
- 150-frame 1080p30 median of 3 → ≥ 280 fps (target to measure; CPU measured 245–248).
## 4. Close the CPU pipeline gap
**Status:** not started. **Size:** M.
**Why:** verification Step 9 measured 245.0–248.4 fps for 150 frames at 1080p30 with the software
encoder, while G2's encoder-only ceiling is 306–319 fps. The 20–25% gap is in the
engine→paint→pump→writer path, not the encoder.
**Scope:** profile that path, pool frame buffers instead of `vec![0; w*h*4]` per paint (P2-A's
decision), and remove avoidable copies and locks while keeping strict index order.
**Acceptance:**
- `examples/hello` 150 frames, `--hardware software`, 3 runs → median ≥ 280 fps (target to measure).
- 1 vs 8 painters → hashes and `framemd5` identical.
- 8-painter peak RSS ≤ 1.2× the 1-painter run (target to measure).
- Frame-copy counter → at most one copy after paint per frame (instrumented test).
## 5. Share decoded images across painters
**Status:** not started. **Size:** S.
**Why:** P2-A's limits record that each painter decodes and caches its own images ("8 MiB-ish cache"),
so N painters decode the same file N times; 20 images at 8 painters is 160 decodes. No wall-time
measurement exists, so the gain is a target to measure.
**Scope:** one process-wide decoded-image store keyed by asset key and scale, handing out `Arc` pixel
buffers, with eviction when a scene no longer references the key.
**Acceptance:**
- A new test renders 20 distinct 512×512 PNGs at `--concurrency 8` → decode counter is 20, not 160+.
- Frame hashes with `--concurrency 1` → `cmp` identical.
- 8-painter peak RSS ≤ 1.2× the 1-painter run (target to measure).
## 6. Render 4K
**Status:** not started. **Size:** M.
**Why:** G2 measured 11.15–11.57 ms CPU paint at 1920×1080; 4K is 4× the pixels, so a painter costs
~44.6 ms/frame (extrapolated, target to measure). The current 8.29 MB RGBA frame becomes 33.2 MB at
4K, and P2-A allocates a new buffer per paint, so an 8-painter 4K render is a memory risk.
**Scope:** validate 3840×2160 end to end, pool the larger frame buffers, and add a 4K smoke fixture to
CI on one OS.
**Acceptance:**
- 300-frame 3840×2160/30 fps render, `--hardware software --concurrency 4` → `ffprobe` 3840×2160,
  300 frames, 10.000 s.
- 1 vs 4 painters → frame hashes identical.
- Wall time ≤ 15 s (target to measure).
- Peak RSS at 8 painters ≤ 2 GB (target to measure).
## 7. Preview seeking without replay
**Status:** not started. **Size:** L.
**Why:** the PR README says exact preview steps forward only, so scrubbing back in a 10-minute 30 fps
composition takes 18,000 steps; at G1 §8.1's measured 0.218 ms/frame that is ~3.9 s of engine work
before paint (estimate). G1 §9 also found warm starts and interleaved frames are not byte-identical
(45/45 mismatches for the frame composition), so a naive checkpoint breaks exactness.
**Scope:** cache verified frames or display lists at keyframes and serve seek requests from them;
every served frame must match replay-from-0 before it is shown.
**Acceptance:**
- `preview --exact` on a 600 s/30 fps composition: request frame 17,999 after frame 0 → response < 2 s
  (target to measure).
- 20 random seek frames → hashes equal the replay-from-0 hashes.
- Server RSS for that composition ≤ 1 GB (target to measure).
- 300 sequential frames at 30 fps → median response ≤ 33 ms (target to measure).
## Not in v2
- Parallel engines or chunked replay workers: G1 §8.4 measured 46.1 ms on the slowest worker against
  30.6–39.2 ms single for 180 frames; G1 §9 measured 45/45 mismatches for a warm frame composition.
  One engine, N painters stays.
- Zero-copy GPU-to-encoder: `PLAN.md` measured the native encoder holding 343 fps at 4, 6 and 8 painters,
  so the encoder, not the copies, is the limit.
- Segment-parallel encoding: `PLAN.md` measured 401 fps for two concurrent renders against 339 for one,
  at most 18% before joining segments.
- Web export, Vello, or a custom text engine: `PLAN.md` §1 defers them; `skia-safe` is native-only and
  the painter is Skia Paragraph throughout, with no measured target.
- `<Video>` decode at display size: the PR README says a 4K clip in a small box pays full decode cost,
  but no decode throughput has been measured; revisit when a measured workload exists.
- Native content (`<WebView>`, NSH's own `Video`, registered native components) and OS backdrop
  materials: PR #1's limits say they are counted and not painted; they need platform widgets, not
  offscreen Skia.
