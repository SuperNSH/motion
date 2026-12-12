# Upstream switches

Workarounds this repo carries until an upstream release lands. Each entry says what we do today, what we wait
for, and what to change when it ships.

## nsh-skia-safe back to skia-safe

Today the workspace depends on `skia-safe = { package = "nsh-skia-safe", version = "=0.158.0" }` (`Cargo.toml`),
a vendored rust-skia build, with `textlayout`, `svg` and `webp`. `crates/nsh-render/Cargo.toml` adds `ganesh` and
`metal` on macOS, and `ganesh` and `vulkan` on Linux and Windows.

It carries two changes that upstream has not released:

- [rust-skia/rust-skia#1405](https://github.com/rust-skia/rust-skia/pull/1405): callbacks on `FlushInfo`.
- [rust-skia/rust-skia#1406](https://github.com/rust-skia/rust-skia/pull/1406): renamed symbols for the libraries
  Skia bundles, so they do not collide with other copies linked into the same binary.

When a skia-safe release contains both:

1. Point the workspace dependency at that `skia-safe` version, with the same features, and drop the `package` rename.
2. Check that each platform's feature set has a published prebuilt binary; otherwise CI builds Skia from source.
3. Run `just check`, `just test` and `cargo clippy -p nsh-render --all-targets --target x86_64-unknown-linux-gnu`, which
   checks the Vulkan code from a Mac.

## NSH from a git commit

Today the NSH crates (`nsh-base`, `nsh-bundler`, `nsh-core`, `nsh-engine`, `nsh-gpu`, `nsh-js`) come from
`longbridge/nsh` at commit `797cd0d73` by git (`Cargo.toml`), not from crates.io. That commit has
[longbridge/nsh#5775](https://github.com/longbridge/nsh/pull/5775) (wgpu and naga 30) and
[longbridge/nsh#5772](https://github.com/longbridge/nsh/pull/5772) (Linux `requestAnimationFrame` on map and unmap). The
crates still say version 0.9.0, the same as the crates.io release, which is on wgpu 29.

The pin carries two workarounds:

- `nsh-webgpu` asks crates.io for `nsh-core` 0.9.0. The root `[patch.crates-io]` sends `nsh-core` and `nsh-macros` to the
  same commit, so `Cargo.lock` holds one copy of each NSH crate.
- An app's Rust crates ask crates.io for NSH crates too. The runner nsh-motion generates for them
  (`crates/nsh-motion/src/runner.rs`) patches crates.io's NSH crates to every git pin of the checkout's `Cargo.toml`.

With wgpu 30 in nsh-gpu, GPU views draw on `SharedGpuContext`, the device Skia Ganesh, shaders, Scene3D and WebGPU
canvases use. The GPU painter borrows a view's texture, and only a CPU painter reads a frame back. The wgpu 29 device
(`ViewsDevice`) and its readback on every shown frame are gone.

When an NSH release on crates.io has #5775:

1. Pin the NSH crates to that version exactly (`=x.y.z`) in `[workspace.dependencies]`, and update the version named in
   `AGENTS.md` and `README.md`.
2. Drop `[patch.crates-io]` if `nsh-webgpu`'s requirement accepts the release; the runner then patches nothing.
3. Restore the crates.io form of the patch step in `.github/workflows/nsh-main.yml` (`[patch.crates-io]` to the checkout's
   paths, with the pins rewritten to the checkout's version).
4. Confirm `cargo tree -i nsh-core` shows one copy and `cargo tree -i wgpu@29` finds nothing.
