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

## nsh-webgpu from a git commit

Today `nsh-webgpu` comes from `SuperNSH/webgpu` at commit `0d21e254` by git (`Cargo.toml`), not from crates.io. The crates.io
release (0.2.0) requires nsh-core 0.9.0 and wgpu 29; that commit requires nsh-core 0.10.0 (which accepts 0.10.1), the
version line the NSH crates are pinned to (`=0.10.1`, crates.io), so `Cargo.lock` holds one copy of each NSH crate with
no `[patch.crates-io]`.

`nsh-webgpu`'s requirement picks its nsh-core: a `[patch.crates-io]` entry only applies where its version satisfies the
dependent's requirement, and cargo refuses one that points back at crates.io, so nothing in this repo can move
`nsh-webgpu` onto a nsh-core it does not ask for. The runner supermotion generates for an app's Rust crates
(`crates/supermotion/src/runner.rs`) still forwards every `longbridge/nsh` git pin of the checkout's `Cargo.toml` to those
crates; today there is none, so it patches nothing.

With wgpu 30 in nsh-gpu, GPU views draw on `SharedGpuContext`, the device Skia Ganesh, shaders, Scene3D and WebGPU
canvases use. The GPU painter borrows a view's texture, and only a CPU painter reads a frame back.

When a nsh-webgpu release on crates.io requires nsh-core 0.10.0:

1. Pin it to that version exactly (`=x.y.z`) in `[workspace.dependencies]` and drop the git rev.
2. Confirm `cargo tree -i nsh-core` shows one copy and `cargo tree -i wgpu@29` finds nothing.
