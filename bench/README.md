# Benchmark suite

Reproducible wall-time, throughput, memory and determinism benchmarks for `nsh-motion`.

## Scenes

| Scene | Resolution | Frames | FPS | What it exercises |
|---|---|---|---|---|
| `scenes/simple.tsx` | 1920x1080 | 150 | 30 | Title card, spring entrance, rotating geometric shapes |
| `scenes/kinetic.tsx` | 1920x1080 | 150 | 30 | Kinetic typography, OKLab color interpolation, 20 shadowed spring cards |
| `scenes/hold.tsx` | 1920x1080 | 150 | 30 | Five-slide deck with 80% held frames exercising display-list dedupe |
| `scenes/blur16.tsx` | 1920x1080 | 90 | 30 | Layered CPU blurs, `dropShadow`, `<Layer>` clip/matte/outline/blend and 16-sample motion blur |
| `scenes/4k.tsx` | 3840x2160 | 60 | 30 | 4K layout, OKLCH color interpolation, gradients and pixel throughput |

## Running

Build the release binary first:

```sh
cargo build --release -p nsh-motion
```

Run the full suite (1 warmup + 3 measured runs per scene at default concurrency and `--concurrency 1`, plus a separate `--frame-hashes` determinism check):

```sh
python3 bench/run.py --out-json bench-report.json --out-md bench-report.md
```

Timed passes omit `--frame-hashes` so opaque 4:2:0 renders keep the NV12 fast path; determinism checks run in a dedicated `--frame-hashes` comparison pass comparing `--concurrency 1` against default concurrency.

Useful flags:

- `--bin PATH`: path to the `nsh-motion` executable (defaults to `NSH_MOTION_BIN`, `target/release/nsh-motion`, or `PATH`).
- `--scenes simple,kinetic`: run a subset of scenes.
- `--runs 5 --warmup 1`: override sample counts (median is reported).
- `--quick`: 0 warmup and 1 run per mode.
- `--hardware software`: force software encoding (useful for reproducible cross-run bitstreams).
- `--skip-determinism` / `--skip-competitors` / `--skip-null`: skip optional checks.
- `--competitor-dir DIR`: optional directory containing competitor fixtures (`remotion`, `fframes`, `hyperframes`, `mos`) when those CLIs are installed on `PATH`.

If the `nsh-motion` binary supports `--timings` or `--encoder null`, `bench/run.py` detects and runs those passes automatically.
