# CI fix: Linux Skia binary and packages

## Problem

The ubuntu-latest leg never reached clippy. skia-bindings 0.157.0 computes a
binary key from the enabled features and asks skia-binaries for that exact
asset. Our workspace enabled `textlayout,svg,webp` plus the crate defaults
(`binary-cache,embed-icudtl,pdf,jpeg`), which names

    x86_64-unknown-linux-gnu-jpegd-jpege-pdf-svg-textlayout-webpd-webpe

No such asset is published. The 404 fell back to a Skia source build, which
failed at `ft2build.h` because no FreeType headers were installed.

macOS was healthy: `aarch64-apple-darwin-jpegd-jpege-pdf-svg-textlayout-webpd-webpe`
is published, and the local target directory showed that archive was the one
used.

## Fix

Published `x86_64-unknown-linux-gnu` assets that combine textlayout, svg and
webp also carry ganesh and vulkan. The smallest one is

    ganesh-jpegd-jpege-pdf-svg-textlayout-vulkan-webpd-webpe

so `crates/nsh-render/Cargo.toml` now adds `ganesh` and `vulkan` under
`cfg(target_os = "linux")` only. Feature resolution stays identical on macOS;
`cargo tree -e features --target aarch64-apple-darwin` and the rebuilt
skia-bindings key.txt both still name the same apple-darwin key.

The CI rust job installs the packages a prebuilt link and a source build need:
clang/llvm/libclang for bindgen, pkg-config, fontconfig and FreeType (Skia
always links them on Linux), the GL/EGL/GLES/Wayland/X11/Vulkan dev packages,
fonts-dejavu and ffmpeg. The job timeout is 180 minutes.

## Verification

Local (macOS arm64):

- `cargo fmt --all -- --check` passes.
- `cargo clippy --workspace --all-targets -- -D warnings` passes.
- `cargo test --workspace` passes (34 + 12 + 10 + 4 + 30 + 16 + 2 + 17 + 6 + 37 tests).
- A release rebuild of `nsh-render` downloaded
  `skia-binaries-...-aarch64-apple-darwin-jpegd-jpege-pdf-svg-textlayout-webpd-webpe.tar.gz`
  rather than building Skia; key.txt confirmed the same key.

One local failure, `render::tests::a_painter_treats_a_stopped_pump_as_a_consequence`,
came from a stale test binary under `target/debug/build/supermotion/`;
recompiling the crate made it pass and the full suite is green.

CI (run [48425061154](https://github.com/SuperNSH/supermotion/actions/runs/48425061154), master `b071672`): green.
format, rust (ubuntu-latest) and rust (macos-latest) all succeeded.
The Ubuntu log shows `Compiling skia-bindings v0.157.0` finishing in seconds,
so the prebuilt archive was installed rather than built; clippy took 21 s and
every test binary passed (34, 12, 10, 4, 30, 16, 2, 17, 6 and 37 tests).
