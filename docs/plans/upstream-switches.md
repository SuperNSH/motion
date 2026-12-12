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

## nsh-gpu on wgpu 30

Today `nsh-gpu = "=0.9.0"` depends on wgpu 29, while the rest of the workspace is on wgpu 30. GPU views
(`crates/nsh-render/src/gpu_view.rs`) draw on their own wgpu 29 device (`ViewsDevice`), and a shown frame is read
back to CPU pixels before the painter draws it. The binary links both wgpu versions.

We wait for [longbridge/nsh#5775](https://github.com/longbridge/nsh/pull/5775) to ship in an nsh-gpu release. Then:

1. Move the NSH pins to that release together, and update the version named in `AGENTS.md`.
2. Open GPU views on `SharedGpuContext`, delete `ViewsDevice` and its readback, and let the GPU painter borrow the
   views' textures the way it borrows Scene3D textures.
3. Confirm `cargo tree -i wgpu@29` finds nothing.

## Merged upstream

- [longbridge/nsh#5772](https://github.com/longbridge/nsh/pull/5772) (Linux `requestAnimationFrame` on map and unmap) is
  merged. No change in this repo depends on it.
