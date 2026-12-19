# Benchmark suite

Reproducible wall-time, throughput, memory and determinism benchmarks for `supermotion`.

## Scenes

| Scene | Resolution | Frames | FPS | What it exercises |
|---|---|---|---|---|
| `scenes/simple.tsx` | 1920x1080 | 150 | 30 | Title card, spring entrance, rotating geometric shapes |
| `scenes/kinetic.tsx` | 1920x1080 | 150 | 30 | Kinetic typography, OKLab color interpolation, 20 shadowed spring cards |
| `scenes/hold.tsx` | 1920x1080 | 150 | 30 | Five-slide deck with 80% held frames exercising display-list dedupe |
| `scenes/blur16.tsx` | 1920x1080 | 90 | 30 | Layered CPU blurs, `dropShadow`, `<Layer>` clip/matte/outline/blend and 16-sample motion blur |
| `scenes/4k.tsx` | 3840x2160 | 60 | 30 | 4K layout, OKLCH color interpolation, gradients and pixel throughput |
| `scenes/webgpu.tsx` | 1920x1080 | 150 | 30 | An nsh-webgpu `<Canvas>`: 4096 instanced WGSL quads with additive blending under kinetic `<Text>` |
| `scenes/three3d.tsx` | 1920x1080 | 120 | 30 | `<Scene3D>` with PBR meshes, a directional PCF shadow map, 4x MSAA (`antialias={2}`) and extruded `<Text3D>` |

## Running

Build the release binary first:

```sh
cargo build --release -p supermotion
```

Run the full suite (1 warmup + 3 measured runs per scene at default concurrency and `--concurrency 1`, plus a separate `--frame-hashes` determinism check that compares `--concurrency 1`, `--concurrency 4` and the default):

```sh
python3 bench/run.py --out-json bench-report.json --out-md bench-report.md
```

Timed passes omit `--frame-hashes` so opaque 4:2:0 renders keep the NV12 fast path; determinism checks run in a dedicated `--frame-hashes` comparison pass comparing `--concurrency 1` against default concurrency.

Useful flags:

- `--bin PATH`: path to the `supermotion` executable (defaults to `SUPERMOTION_BIN`, `target/release/supermotion`, or `PATH`).
- `--scenes simple,kinetic`: run a subset of scenes.
- `--renderer cpu,auto,gpu`: run each painter in turn (default `auto`) and add a side-by-side table. With both `cpu` and `gpu`
  the harness also renders every 1/8th frame as PNG on each and compares them with ffmpeg's `psnr` and `ssim` filters; a frame
  under 40 dB or SSIM 0.995 fails the run. `--skip-parity` skips that pass.
- `--runs 5 --warmup 1`: override sample counts (median is reported).
- `--quick`: 0 warmup and 1 run per mode.
- `--hardware software`: force software encoding (useful for reproducible cross-run bitstreams).
- `--skip-determinism` / `--skip-competitors` / `--skip-null`: skip optional checks.
- `--competitor-dir DIR`: optional directory containing competitor fixtures (`remotion`, `fframes`, `hyperframes`, `mos`) when those CLIs are installed on `PATH`.

If the `supermotion` binary supports `--timings` or `--encoder null`, `bench/run.py` detects and runs those passes automatically.

## Results: Apple M3 Max

Measured on 2026-12-12 with `python3 bench/run.py --renderer cpu,auto,gpu --skip-competitors` (1 warmup, 3 runs, median
wall time) on an Apple M3 Max (16 cores, 128 GB), macOS, release build, ffmpeg 9.0.2, `--hardware auto`. Default
concurrency is 8 painters. Times include bundling, encoding and process start.

| Scene | CPU (s) | CPU FPS | Auto (s) | Auto FPS | GPU (s) | GPU FPS | GPU vs CPU |
|---|---:|---:|---:|---:|---:|---:|---:|
| `simple` | 0.51 | 295.0 | 0.42 | 353.3 | 0.42 | 359.9 | 1.22x |
| `kinetic` | 0.61 | 244.5 | 0.57 | 262.8 | 0.56 | 268.9 | 1.10x |
| `hold` | 0.51 | 295.0 | 0.35 | 425.5 | 0.36 | 419.7 | 1.42x |
| `blur16` | 47.97 | 1.9 | 2.27 | 39.6 | 2.32 | 38.9 | 20.71x |
| `4k` | 0.61 | 98.8 | 0.51 | 116.7 | 0.53 | 113.5 | 1.15x |
| `webgpu` | 0.44 | 342.4 | 0.42 | 357.3 | 0.43 | 350.6 | 1.02x |
| `three3d` | 2.68 | 44.8 | 0.58 | 208.0 | 0.58 | 207.2 | 4.62x |

Frame hashes at `--concurrency 1`, `4` and the default matched on every scene with every renderer (21 of 21).

GPU against CPU, every 1/8th frame:

| Scene | Frames | Min PSNR (dB) | Min SSIM |
|---|---:|---:|---:|
| `simple` | 9 | 56.93 | 0.99969 |
| `kinetic` | 9 | 49.91 | 0.99748 |
| `hold` | 9 | 64.57 | 0.99994 |
| `blur16` | 9 | 54.29 | 0.99799 |
| `4k` | 9 | 44.25 | 0.99901 |
| `webgpu` | 9 | 62.12 | 0.99989 |
| `three3d` | 8 | 43.28 | 0.99850 |

`webgpu` gains little from the GPU painter: the WGSL pass runs on the GPU under either renderer, and on Apple's unified
memory the CPU painter's one readback per frame is cheap. `three3d` and `blur16` are where the GPU painter pays off: the
CPU path rasterizes the 3D scene and runs 16 blurred sub-frames on the CPU.

Since commit `229f9bc` (2026-12-14), Ganesh draws glyphs at or above `128px` as vector paths with distance-field paths
disabled so warm and cold GPU contexts match byte-for-byte. On a quick run after that change, `4k` (whose title is
`184px`) measured 37.43 dB min PSNR / 0.99757 min SSIM against CPU, while the other six scenes stayed above 45 dB and
0.997 SSIM and all 21 determinism checks passed.
