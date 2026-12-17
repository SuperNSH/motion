# AGENTS.md

Hard rules for humans and coding agents in this repo.

Goal: headless video creation for Native Shell (NSH) apps, authored in TSX. A TSX composition runs on an NSH
engine with a pinned clock; `nsh-scene` turns mount batches into a display list; `nsh-render` paints it with
Skia; `nsh-media` encodes the frames with ffmpeg, or with the platform's own encoder under `--encoder native`
(AVFoundation on macOS, Media Foundation on Windows, GStreamer on Linux).

- The main branch is `master`.
- Never change `longbridge/nsh`. NSH crates come from crates.io, pinned exactly at 0.10.0; `nsh-webgpu` comes from
  `SuperNSH/webgpu` by git because its crates.io release is on nsh-core 0.9.0
  ([docs/plans/upstream-switches.md](docs/plans/upstream-switches.md)); there are no upstream patches.
- Local builds, tests and ffmpeg runs are allowed on a developer's machine because the output has to be
  verified locally. Do not run Docker, emulators or simulators.
- Determinism is a contract: the same input must produce bit-identical frames for any worker count. A change
  that breaks it is a bug, not a tuning trade-off.
- Comments are 1-2 lines and state a non-obvious constraint. Never narrate the next line.
- Docs read like a competent human wrote them: direct, concrete, no marketing filler.
- Dead code is deleted. No speculative abstractions.
- A behaviour change needs a test. A test is seen to fail once before it counts.
- Status claims in README and docs must match what was actually run.
- Commit small changes, each with a short conventional message and no attribution lines. Agents leave
  committing to the orchestrator.

## Toolchain

- Edition 2024, `rust-version` 1.97. CI pins 1.99.1.
- `skia-safe` is the vendored `nsh-skia-safe = "=0.158.0"` with `textlayout`, `svg` and `webp`; `nsh-render`
  adds `ganesh` and `metal` on macOS, and `ganesh` and `vulkan` on Linux and Windows. It stays vendored until
  the upstream fixes it carries are released ([docs/plans/upstream-switches.md](docs/plans/upstream-switches.md)).
  The Windows leg has not had a green run yet.
- NSH crates are pinned to `=0.10.0` from crates.io in the root `[workspace.dependencies]`, with no `[patch.crates-io]`:
  `cargo tree -i nsh-core` shows one copy and `cargo tree -i wgpu@29` finds nothing. `.github/workflows/nsh-main.yml`
  rewrites the pins to a checkout of `longbridge/nsh` main nightly and patches crates.io to it; it is not a required check.
- `ffmpeg` and `ffprobe` are runtime dependencies of `nsh-media`, never linked. Override the binaries with
  the `FFMPEG` and `FFPROBE` environment variables.
- Gates: `just check`, `just test`.
