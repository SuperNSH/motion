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

## nsh-webgpu from a git commit (done)

Switched to `nsh-webgpu = "=0.3.0"` from crates.io in `[workspace.dependencies]`, which requires `nsh-core ^0.10.1`
and `wgpu ^30`. `cargo tree -i nsh-core` shows one copy (`0.10.1`) and `cargo tree -i wgpu@29` finds nothing.
