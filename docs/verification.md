VERIFICATION: PASS

# Independent end-to-end verification

Date: 2026-12-10. Repository: /Users/hmziq/nsh/motion at f905de28721322a781b6736298c58005db2670f7
(branch master, clean at start). Machine: Apple M3 Max, 16 cores, macOS 27.2, rustc 1.100.1,
ffmpeg 9.0.2. Binary under test: target/release/nsh-motion (96 MB, built from this commit).
Scratch directory: /private/tmp/claude-501/s/007079158294/scratchpad/e2e.
This verifier changed no repository source: the only additions are this report and
docs/evidence/e2e-*.png.

## Verdict

All required behaviours worked. One documentation claim is false for a common usage (inline
`useCurrentFrame()` inside `<Sequence>` is not rebased; only component children are), plus a
cosmetic progress-counter issue and one unused workspace dependency. Details under Defects.

## Step 1 - build, format, clippy, tests

```
$ git status --short
(no output)
$ cargo build --release -p nsh-motion
   Compiling nsh-motion v0.1.0 (/Users/hmziq/nsh/motion/crates/nsh-motion)
    Finished `release` profile [optimized] target(s) in 40.43s
```

The build emits one cargo metadata warning (not a rustc lint):

```
warning: unused workspace dependency `nsh-testing`
  --> Cargo.toml:18:1
```

```
$ cargo fmt --all -- --check
EXIT=0
$ cargo clippy --workspace --all-targets -- -D warnings
EXIT=0        (only the same unused-workspace-dependency warning)
```

```
$ cargo test --workspace
EXIT=0
nsh-media    unittests                 34 passed
nsh-media    tests/ffmpeg_pipeline.rs  12 passed
nsh-motion   unittests                  8 passed
nsh-motion   src/main.rs                0 passed
nsh-motion   tests/driver.rs           29 passed
nsh-motion   tests/render.rs           12 passed
nsh-render   unittests                  2 passed
nsh-render   tests/painter.rs          17 passed
nsh-render   tests/text_engine.rs       6 passed
nsh-scene    unittests                 37 passed
Doc-tests (4 crates)                    0 passed, 0 failed
Total: 157 passed, 0 failed, 0 ignored.
```

## Step 2 - init project, compositions, first render

```
$ mkdir -p .../e2e/proj && cd .../e2e/proj
$ nsh-motion init
scaffolded video.tsx, nsh.json, README.md, .gitignore in .
$ ls
.gitignore  nsh.json  README.md  video.tsx
$ nsh-motion compositions video.tsx
video.tsx:
  main             1920x1080  30 fps  150 frames  5.00s
$ time nsh-motion render video.tsx -o out.mp4
...
out.mp4 - 150 frames (150 painted, 0 held) in 0.81s (184.3 fps)
real 0.824s
```

Default encoder selection is `auto`, so this render used VideoToolbox (confirmed below).

```
$ ffprobe -v error -count_frames -show_entries \
    stream=index,codec_name,codec_type,width,height,pix_fmt,r_frame_rate,nb_read_frames,color_space,color_primaries,color_transfer:format=duration,format_name out.mp4
[STREAM]
index=0
codec_name=h264
codec_type=video
width=1920
height=1080
pix_fmt=yuv420p
color_space=bt709
color_transfer=bt709
color_primaries=bt709
r_frame_rate=30/1
nb_read_frames=150
[/STREAM]
[FORMAT]
format_name=mov,mp4,m4a,3gp,3g2,mj2
duration=5.000000
[/FORMAT]
```

Expected properties hold: 1920x1080, h264, yuv420p, BT.709 in all three tags, and
nb_read_frames (150) equals the composition's durationInFrames (150) at 30/1 fps.
Output size 3,554,007 bytes (3.4 MiB), matching the README's 3.4 MB.

Frames 0, 75 and 149 were extracted with
`ffmpeg -i out.mp4 -vf "select=eq(n\,$f)" -vframes 1 docs/evidence/e2e-init-f$f.png`:

- e2e-init-f0.png: dark navy background, small "NATIVE SHELL · MOTION" label, the line
  "One TSX file. One engine. Deterministic pixels.", counter "000 / 150", progress 0%, no cards.
- e2e-init-f75.png: large "Headless video." headline, six accent-coloured cards each with a
  square swatch, title and "card N of 6", counter "075 / 150", progress 51%.
- e2e-init-f149.png: same layout at "149 / 150", progress 100%, full-width blue bar.

Text shaping, letter spacing, rounded corners, shadows and the accent palette all paint correctly.
The progress numbers match the composition's Easing.inOut(Easing.cubic) mapping
(60/149 -> 26%, 75/149 -> 51%), so the still/frame content is frame-pure rather than a stale frame.

## Step 3 - determinism, software encoder, 1/4/8 painters

```
$ nsh-motion render video.tsx -o out1.mp4 --hardware software --concurrency 1 --frame-hashes h1.txt
$ nsh-motion render video.tsx -o out4.mp4 --hardware software --concurrency 4 --frame-hashes h4.txt
$ nsh-motion render video.tsx -o out8.mp4 --hardware software --concurrency 8 --frame-hashes h8.txt
/usr/bin/time -p wall: 1.64 s, 0.80 s, 0.86 s respectively (150 frames)
$ wc -l h1.txt h4.txt h8.txt
150 h1.txt / 150 h4.txt / 150 h8.txt
$ shasum h1.txt h4.txt h8.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  h1.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  h4.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  h8.txt
$ diff h1.txt h4.txt && diff h1.txt h8.txt
(no output; exit 0)  -> HASHES_IDENTICAL
```

```
$ for n in 1 4 8; do ffmpeg -v error -i out$n.mp4 -f framemd5 md5-$n.txt; done
$ diff md5-1.txt md5-4.txt && diff md5-1.txt md5-8.txt
(no output; exit 0)  -> FRAMEMD5_IDENTICAL   (160 lines each: header + 150 frames)
$ shasum -a 256 out1.mp4 out4.mp4 out8.mp4
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  out1.mp4
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  out4.mp4
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  out8.mp4
```

Same-concurrency repeat:

```
$ nsh-motion render video.tsx -o out4b.mp4 --hardware software --concurrency 4 --frame-hashes h4b.txt --quiet
out4b.mp4 - 150 frames (150 painted, 0 held) in 0.79s (190.0 fps)
$ shasum -a 256 out4.mp4 out4b.mp4
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  out4.mp4
09c05c7dddb8d34b658d75bbcdae9ac2b6c0c1afc01c5171989ab16d7cd03595  out4b.mp4
$ cmp out4.mp4 out4b.mp4
(no output; exit 0)  -> SAME_CONCURRENCY_BYTES_IDENTICAL
```

Software encoder: per-frame RGBA hashes, decoded framemd5 and full MP4 bytes are all identical at
1, 4 and 8 painters and across repeated runs. Determinism contract holds.

## Step 4 - determinism, auto encoder (VideoToolbox)

```
$ nsh-motion render video.tsx -o auto1.mp4 --hardware auto --concurrency 1 --frame-hashes hauto1.txt
auto1.mp4 - 150 frames in 1.78s (84.4 fps)
$ nsh-motion render video.tsx -o auto4.mp4 --hardware auto --concurrency 4 --frame-hashes hauto4.txt
auto4.mp4 - 150 frames in 0.98s (153.3 fps)
$ nsh-motion render video.tsx -o auto8.mp4 --hardware auto --concurrency 8 --frame-hashes hauto8.txt
auto8.mp4 - 150 frames in 1.02s (147.4 fps)
$ shasum hauto1.txt hauto4.txt hauto8.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  hauto1.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  hauto4.txt
d6d9ad9122f1f02a2798ec1c9b5b798033035713  hauto8.txt
$ diff hauto1.txt hauto4.txt && diff hauto1.txt hauto8.txt
(no output; exit 0)  -> AUTO_FRAMEHASHES_IDENTICAL
$ for n in 1 4 8; do ffmpeg -v error -i auto$n.mp4 -f framemd5 amd5-$n.txt; done
$ diff amd5-1.txt amd5-4.txt && diff amd5-1.txt amd5-8.txt
(no output; exit 0)  -> AUTO_FRAMEMD5_IDENTICAL
$ shasum -a 256 auto1.mp4 auto4.mp4 auto8.mp4
cfd6aacbb726f416dded4125d3e4374bfb2abf3a178dbfa52565f5a2284bf40a  auto1.mp4
60de25405d8e46ea4c0c53e6014651a2ce7494853a3246deca4d2efe9a25c368  auto4.mp4
c56b4df7f8e053be6a9991ddd4987b523a536df46ed38c95e5800c7f2a6f6aff  auto8.mp4
```

VideoToolbox pixel output is identical at every painter count (same hashes as the software run:
d6d9ad91...). Encoded MP4 bytes differ between concurrency levels, as expected for a hardware
media engine; README already says to use `--hardware software` for byte-identical files.

Encoders actually used, from ffprobe:

```
auto4.mp4: TAG:encoder=Lavc63.1.102 h264_videotoolbox
out4.mp4:  TAG:encoder=Lavc63.1.102 libx264
```

Both outputs carry bt709 / bt709 / bt709, yuv420p. Note that software-vs-VideoToolbox *decoded*
framemd5 differs (different RGB->YUV conversion and quantisation), even though the source RGBA frame
hashes are identical; that is expected and is why the determinism claim is scoped to RGBA hashes.

## Step 5 - showcase example

```
$ nsh-motion render examples/showcase/video.tsx -o .../e2e/showcase.mp4
showcase.mp4 - 180 frames (180 painted, 0 held) in 1.11s (161.9 fps)
$ ffprobe -v error -count_frames -show_entries stream=...:format=duration showcase.mp4
index=0  codec_name=h264  codec_type=video  1920x1080  yuv420p  r_frame_rate=30/1  nb_read_frames=180
         color_space=bt709  color_transfer=bt709  color_primaries=bt709
index=1  codec_name=aac   codec_type=audio  sample_rate=48000  channels=2  nb_read_frames=141
duration=6.000000
$ ffmpeg -i showcase.mp4 -map 0:a -af volumedetect -f null -
mean_volume: -30.7 dB / max_volume: -27.1 dB   (audio is present and non-silent)
```

docs/evidence/e2e-showcase-f60.png (frame 60): "Deterministic video, in TSX." headline in two
lines, gray paragraph, a rotated rounded gradient orb with "orb.png · 512×512" caption, and three
stat chips ("0.2 ms engine work per frame", "11 ms Skia raster per 1080p frame", "4 painter threads,
any count is identical"). Image asset decode, rotation, shadows and text all render.

## Step 6 - still, frames, inspect, range render, scale

```
$ nsh-motion still video.tsx -o s.png --frame 60
s.png - frame 60, 1920x1080, in 0.11s
$ file s.png
PNG image data, 1920 x 1080, 8-bit/color RGBA, non-interlaced

$ nsh-motion frames video.tsx -o frames/ --frames 0-9
frames/ - 10 PNG frames in 0.17s
$ ls frames | wc -l
10        (frame-00000.png ... frame-00009.png, zero-padded)

$ nsh-motion inspect out.mp4
out.mp4
  video: h264, 1920x1080, yuv420p, 30/1 fps, 150 frames, 5.000s
  color: bt709 / bt709 / bt709 / tv
  audio: no

$ nsh-motion render --frames 30-59 -o part.mp4 video.tsx
part.mp4 - 30 frames (30 painted, 0 held) in 0.50s (60.3 fps)
$ ffprobe ... part.mp4
r_frame_rate=30/1  nb_read_frames=30  duration=1.000000

$ nsh-motion render video.tsx -o half.mp4 --scale 0.5 --quiet
half.mp4 - 150 frames (150 painted, 0 held) in 0.53s (285.1 fps)
$ ffprobe ... half.mp4
width=960  height=540
```

The partial range is aligned to composition frames, not restarted at 0: rendering 30-59 with
`--frame-hashes` produced 30 hashes identical to lines 31-60 of the full render's h4.txt:

```
$ diff hpart.txt hrange.txt
(no output; exit 0)  -> RANGE_HASHES_MATCH_FRAMES_30_59
```

The still's content was inspected too: it shows frame 60 with counter "060 / 150" and 26% progress,
consistent with the composition's easing.

## Step 7 - independently authored composition

Written from docs/api.md and README only, at .../e2e/mine/video.tsx: 1280x720, 30 fps, 90 frames.
It uses `Composition`, `Sequence`, `useCurrentFrame`, `interpolate`, `spring`, `random` and a
frame counter. Two badges read `random(seed)` for position and display the value, the counter shows
the frame, a bar interpolates width 160 -> 1000 px, and a 30-frame Sequence starting at frame 30
carries a label rendered by a child component.

```
$ nsh-motion compositions video.tsx
video.tsx:
  main             1280x720  30 fps  90 frames  3.00s
$ nsh-motion render video.tsx -o mine.mp4 --quiet
mine.mp4 - 90 frames (90 painted, 0 held) in 0.50s (179.8 fps)
$ ffprobe ... mine.mp4
codec_name=h264  width=1280  height=720  pix_fmt=yuv420p  r_frame_rate=30/1
nb_read_frames=90  duration=3.000000
```

Observed frames (docs/evidence/e2e-mine-f*.png):

- f0: black background, "frame 0", short blue bar; badges invisible because spring opacity is 0.
- f15: badges visible at their random positions with stable values "alpha · 0.500" and "beta · 0.384";
  bar longer; Sequence not mounted yet.
- f45: "frame 45", label "sequence frame 15" inside the purple Sequence view (correct rebasing),
  badges unchanged.
- f80: "frame 80", Sequence gone after composition frame 59, bar near full width.
- f89: last frame, full bar, badges unchanged.

The values from `random("alpha")` (0.500) and `random("beta")` (0.384) are the same in every
render, so the helper is deterministic as documented.

Documentation gap found (see Defects): with the natural inline form
``<Sequence from={20}><Text>{`x ${frame()}`}</Text></Sequence>``, `frame()` returns the composition
frame, not the sequence-relative frame. Only a component child that calls `useCurrentFrame()` inside
its own body is rebased. Minimal reproduction (mine/seqtest.tsx, Sequence from=20), dev output:

```
frame 20 texts: ["inline 20", "child 0",  "root 20"]
frame 25 texts: ["child 5",   "inline 25", "root 25"]
```

The final mine/video.tsx therefore wraps the label in a `SequenceLabel` component, which renders
"sequence frame 15" at composition frame 45.

## Step 8 - upstream NSH untouched

```
$ cd /Users/hmziq/frameworks/nsh && git status --short
(no output)
$ git log --oneline -1
340f32387 toast: Let apps override Toast's accessibility role (#5231)
```

Working tree clean; no edits, builds or commits in the upstream checkout.

## Step 9 - measured render speed, init video at 1080p30 (150 frames)

Default concurrency (4 painters), three runs each, after other work on the machine finished:

| encoder | wall time | summary fps |
|---|---|---|
| software (libx264, crf 18, veryfast) | 0.62 s / 0.61 s / 0.61 s | 245.0 / 246.6 / 248.4 |
| auto (h264_videotoolbox) | 0.80 s / 0.80 s / 0.80 s | 188.7 / 188.7 / 187.9 |

With one painter (software): 1.64 s wall for 150 frames, about 91 fps, matching the README's
1.62 s / 92.5 fps. Earlier runs while other agents were loading the machine gave 0.80-0.86 s
(174-190 fps) software and 0.98-1.02 s (147-153 fps) VideoToolbox, so the README's
0.82-1.01 s / 148-184 fps is a conservative, load-dependent figure rather than a stale claim.

On this machine and content the software encoder is consistently faster than VideoToolbox, because
the frame pipe is raw RGBA and veryfast x264 is cheap at 1080p. VideoToolbox also produces a much
larger file at its default bitrate: out.mp4 3,554,007 bytes vs out4.mp4 521,912 bytes for the same
source frames.

## Step 10 - `nsh check`, the type-check gate

Measured 2026-12-18 on `feat/native-studio-final` with nsh 0.10.0. `nsh check` type-checks one app (its
modules and whatever they import) with TypeScript 7's `tsc`; it says nothing about this repository on its own.
A scratch app inside the repo root (`nsh init`'s shape, the root `nsh.json`'s `resolve.alias`, an `App.tsx`
importing `nsh-motion`, `tests/fixtures/studio/export-parity.tsx` and every `tsx/native-studio-*` module)
reported 120 errors: 0 in `tsx/native-studio-*` and the app, 118 in the library's own `tsx/` (15 files:
`layer.tsx` 61, `effects.tsx` 12, `text.tsx` 7, `path.ts` 6, `blocks.tsx` 5, `captions.tsx` 5, `morph.tsx` 5,
`animate.tsx` 3, `glossy.tsx` 3, `index.tsx` 3, `three.tsx` 3, `video.tsx` 2, `camera.tsx` 1, `noise.ts` 1,
`player.tsx` 1), which no gate covers: nsh-motion's compiler bundles that `tsx/` without type-checking, `just
check` is fmt and clippy, and `nsh test` bundles; and 2 in `export-parity.tsx`, the Copy TSX output, whose
`lineHeight` is the multiplier string the Rust export writes where nsh's `TextStyle` type declares a number.
An app that aliases `nsh-motion` to this tree's `tsx/` needs a `tsconfig.json` `compilerOptions.paths` entry
for it (`"nsh-motion": ["../tsx/index.tsx"]`, beside the `nsh` paths of `.nsh/tsconfig.json`, which it replaces):
on 0.10.0 `nsh check` does not feed `nsh.json`'s `resolve.alias` to `tsc`, which then fails with `TS2307 Cannot
find module 'nsh-motion'`.

## Defects and observations

1. MEDIUM (documentation/API trap): docs/api.md:37 says `<Sequence>` "Gives its children a rebased
   frame", and docs/api.md:60 says `useCurrentFrame()` is "the frame relative to the enclosing
   <Sequence>". Inline expressions inside `<Sequence>` are evaluated in the parent's context and are
   not rebased; only child components that call the hook themselves are. README.md:128 repeats the
   unqualified claim. The fixtures and examples all use component children, so they hide this.
   Evidence: .../e2e/mine/seqtest.tsx (inline 25 vs child 5 at composition frame 25).
   Fix: document that sequence content needing the local frame must be a component, or let
   `<Sequence>` accept and invoke a render-function child.
2. LOW: `cargo build` and `cargo clippy` print "unused workspace dependency `nsh-testing`"
   (Cargo.toml:18). Harmless to `-D warnings` because it is a cargo metadata warning, but it makes
   the build output non-clean. Remove the entry or use it.
3. COSMETIC: progress output for bounded ranges prints one line more than the frame count, e.g.
   `nsh-motion frames --frames 0-9` prints `frame 0/10` ... `frame 10/10` for 10 PNGs, and
   `render --frames 30-59` prints `0/30` ... `30/30`. The output files are correct; the counter
   label looks like an index but reports completions.
4. INFO: VideoToolbox output is not byte-stable across concurrency (expected, documented) and is
   slower than software here; users comparing file sizes will see 3.55 MB vs 0.52 MB.
5. INFO: README speed numbers are conservative versus today's unloaded measurement (0.61 s / 245 fps
   vs documented 0.82-1.01 s / 148-184 fps); no action needed.

## Evidence files

All under docs/evidence/:

| file | content |
|---|---|
| e2e-init-f0.png | init video frame 0 |
| e2e-init-f75.png | init video frame 75 |
| e2e-init-f149.png | init video frame 149 |
| e2e-showcase-f60.png | showcase frame 60 (image, audio video) |
| e2e-mine-f0.png | authored composition frame 0 |
| e2e-mine-f15.png | authored composition frame 15 |
| e2e-mine-f45.png | authored composition frame 45 (Sequence rebased) |
| e2e-mine-f80.png | authored composition frame 80 |
| e2e-mine-f89.png | authored composition frame 89 |

Not exercised because out of scope for this task: `preview`/`--watch`, hevc/vp9/prores codecs,
error paths, and held-frame dedupe.