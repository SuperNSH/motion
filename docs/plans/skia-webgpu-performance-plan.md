# Unified Skia + WebGPU Performance & Architecture Plan

**Status:** Implementation-ready engineering plan  
**Date:** 2026-12-11  
**Target Repositories (verified on `master`):**
- `SuperNSH/skia` (`/Users/hmziq/nsh/skia` @ `527e789`) — `nsh-skia` v0.2.0, vendored `nsh-skia-safe` `=0.158.0` (Skia m158.4)
- `SuperNSH/webgpu` (`/Users/hmziq/nsh/webgpu` @ `29d021d`) — `nsh-webgpu` v0.2.0, `wgpu` `29.0.4`
- `SuperNSH/supermotion` (`/Users/hmziq/nsh/motion` @ `484c195`) — `supermotion` v0.1.0, `skia-safe` `=0.157.0`, `wgpu` `29.0.4`, `nsh-gpu` `=0.9.0`

---

## 1. Executive Summary & Measured Baselines

### 1.1 Current Verified M3 Max Baselines

On Apple M3 Max (16 cores: 12P+4E, 128 GB RAM, macOS), `supermotion` currently renders all 2D compositions with CPU Skia across `min(8, cores)` painter threads (`crates/nsh-render/src/painter.rs`), runs WGSL shaders and `nsh-gpu` views on isolated `wgpu` devices with full synchronous CPU readbacks (`crates/nsh-render/src/gpu.rs`, `gpu_view.rs`), software-rasterizes 3D scenes on CPU (`crates/supermotion-3d/src/render.rs`), and drops `<Canvas>` from `nsh-webgpu` (`crates/nsh-scene/src/tree.rs:1097`).

#### `bench/run.py` Scene Baselines (M3 Max)

| Scene (`bench/scenes/`) | Resolution & Frames | Current M3 Max | Current Wall Time | Bottleneck Root Cause |
|---|---|---:|---:|---|
| `simple.tsx` | 1920×1080, 150f @ 30fps | **215.7 FPS** | ~0.70 s | Already encoder/readback-bound on CPU (`libx264`/VT + unpremul/NV12 copy) |
| `kinetic.tsx` | 1920×1080, 150f @ 30fps | **181.7 FPS** | ~0.83 s | 20 shadowed spring cards + kinetic typography; CPU raster + rotated text glyph masks |
| `hold.tsx` | 1920×1080, 150f @ 30fps | **315.7 FPS** | ~0.48 s | 80% held frames hit `DisplayList::hash()` dedupe; encoder-bound (`G2.md`: 286–319 fps ceiling) |
| `blur16.tsx` | 1920×1080, 90f @ 30fps | **1.5 FPS** | **60.98 s** | 16 sub-frame samples × (`SaveLayerFilter` CPU Gaussian blurs σ=54/64 + `<Layer>` `clip`/`matte`/`dropShadow` + linear-light `accumulate` on CPU) |
| `4k.tsx` | 3840×2160, 60f @ 30fps | **80.6 FPS** | ~0.74 s | 8.29 MP per frame (33.2 MB RGBA / 12.4 MB NV12); CPU raster + NEON swizzle + memory bandwidth |

#### Historical & Spike Reference Baselines (Verified in Repo Docs)

- **600-frame 1080p30 comparison (`README.md:38-44`):**
  - Moving boxes + title: `supermotion` **1.1 s** vs Remotion 4 **11.8 s** (10.7× faster).
  - Kinetic type: `supermotion` **2.2 s** vs Remotion 4 **7.1 s** (3.2× faster).
  - 3D scene with shadows (`supermotion-3d` CPU rasterizer): **~50 FPS**.
- **Engine & Painter Spike Baselines (`docs/spikes/G1.md`, `docs/spikes/G2.md`):**
  - `LocalEngine` + `Animator` (`G1.md:449-450`): **0.008 ms/frame** (native `Animated`), **0.218 ms/frame** (20-card JS frame signal).
  - CPU Skia 1080p 20-card raster (`G2.md:115-120`): **10.7–11.2 ms** p50 paint + **1.37 ms** unpremul readback (**12.5–12.9 ms** total).
  - Ganesh Metal 1080p offscreen + sync readback (`G2.md:277-281`): **1.06–1.19 ms** paint + **2.84–3.07 ms** flush+sync + **0.74–0.78 ms** readback = **4.68–5.04 ms/frame** (~2.5× faster even *with* synchronous readback; **~1.1 ms** GPU time without readback).
  - Encoder-only ceiling (`G2.md:202`): `libx264` **306–319 fps**, `h264_videotoolbox` **286–287 fps**; native `AppleEncoder` held **343 fps** (`ROADMAP-v2.md:110`).
- **Competitor Context:**
  - **Remotion 4 / HyperFrames:** Headless Chromium + DOM/Canvas2D + IPC/screenshot readback; high startup & per-frame compositing overhead (7–12 s for 600f 1080p scenes; `blur16`-class CSS filter + motion blur compositions drop well below 1 FPS).
  - **`fframes`:** Rust + Skia CPU + ffmpeg; lacks NSH reactive signals, shared WebGPU+Skia device, and zero-copy `CVPixelBuffer` hardware encoding.
  - **MyGo / Go-based renderers:** Bound by Go-to-CGO/ffmpeg pipe marshaling without unified GPU compositing.

### 1.2 Target Post-Plan Baselines

| Workload / Capability | Baseline (Current) | Post-Plan Target | Primary Mechanism |
|---|---:|---:|---|
| `blur16` (1080p, 90f × 16 samples) | **60.98 s (1.5 FPS)** | **< 2.5 s (> 35 FPS)** | Skia Ganesh GPU `SaveLayerFilter` blurs + GPU sub-frame accumulation shader |
| `4k` (3840×2160, 60f) | **80.6 FPS** | **180+ FPS** | Skia Ganesh Metal directly into `IOSurface`-backed `CVPixelBuffer` → `AVAssetWriter` (zero CPU readback/swizzle) |
| `simple` / `kinetic` / `hold` | 215.7 / 181.7 / 315.7 FPS | **≥ baseline** (auto stays CPU where optimal; zero regression) | `--renderer auto` heuristic keeps lightweight 2D/text scenes on CPU or zero-copy VT |
| `<Scene3D>` (`supermotion-3d`) | ~50 FPS (CPU software raster) | **100+ FPS** (1080p MSAA 4× + shadows) | `wgpu 30` PBR + shadow-map backend + zero-copy `BackendTexture` handoff to Skia Ganesh |
| `nsh-webgpu` draw loops | 3× `BTreeMap` locks + JSON parse/call + per-frame `thread::spawn` + staging alloc | **Zero-overhead draw loops** (< 5% Rust FFI overhead over raw `wgpu`) | Typed slot tables, direct `JsonValue` visitors, pooled staging buffers, synchronous `PollType::Wait` |
| `nsh-skia` GPU Views | macOS Metal + Linux GL only; iOS/Android/Windows fall back to CPU `read_pixels` | **GPU views on all 5 OSes** (macOS/iOS Metal, Linux GL/Vulkan, Android/Windows Vulkan) | Dedicated `ios.rs`/`android.rs`/`windows.rs` views + Linux `OnceLock` GL + Metal `framebufferOnly` & merged CB |
| `nsh-webgpu` `<Canvas>` in `supermotion` | Silently dropped (`MountItem::Component` → `drop_item`) | **Full headless WebGPU compositing** (zero-copy in `--renderer gpu`) | `MountItem::Component { name: "webgpu.canvas" }` wired into `Stepper::step` |

---

## 2. Unified Ecosystem Architecture: Dual Skia + WebGPU Hybrid Rendering

### 2.1 Single Native GPU Device Per Platform

Today, `supermotion` opens **two separate `wgpu` devices** (`crates/nsh-render/src/gpu.rs:224` `OnceLock` for `<Shader>`, `crates/nsh-render/src/gpu_view.rs:48` `ViewsDevice` for `nsh-gpu`), **zero** GPU contexts for Skia (`Painter` uses `raster_n32_premul`), **zero** GPU contexts for `supermotion-3d`, and cannot import `nsh-webgpu` textures.

In the target architecture, **one shared native GPU device and command queue** is initialized per render job (or per runtime host) and shared across `wgpu 30`, Skia Ganesh (`DirectContext`), `nsh-webgpu`, `supermotion-3d`, and the hardware video encoder:

| Platform | Native GPU API | Shared Handles (`wgpu` 30 HAL ↔ Skia Ganesh) | Zero-Copy Video Surface / Interop |
|---|---|---|---|
| **macOS / iOS** | **Metal** | `wgpu::hal::api::Metal` (`Device::raw_device()` → `MTLDevice`, `Queue::as_raw()` → `MTLCommandQueue`) ↔ `skia_safe::gpu::mtl::BackendContext::new(mtl_device, mtl_queue)` | `IOSurfaceRef` ↔ `CVPixelBuffer` (`kCVPixelBufferMetalCompatibilityKey`) ↔ `MTLTexture` (`BGRA8Unorm`) ↔ `AVAssetWriterInputPixelBufferAdaptor` |
| **Linux** | **Vulkan** (compute/headless) / **GL** (GTK4 `GLArea`) | `wgpu::hal::api::Vulkan` (`raw_instance()`, `raw_physical_device()`, `raw_device()`, `raw_queue()`, `queue_family_index()`) ↔ `skia_safe::gpu::vk::BackendContext::new(...)` | `VK_KHR_external_memory_fd` (DMA-BUF `OwnedFd`) ↔ `gdk::DmabufTextureBuilder` (GTK4 UI) & GStreamer `vaapipostproc`/`dmabuf` |
| **Windows** | **DX12** (`wgpu`) + **Vulkan** (Skia Ganesh) or **DX12** (Skia D3D) | Primary: shared DXGI adapter LUID + NT `HANDLE` (`VK_KHR_external_memory_win32` ↔ `ID3D12Device::CreateSharedHandle`), or unified **Vulkan** backend (`wgpu` Vulkan ↔ Skia Vulkan) | `ID3D12Resource` shared `HANDLE` ↔ `ID3D11Texture2D` (`ID3D11Device5::OpenSharedResource1`) ↔ `MFCreateDXGISurfaceBuffer` → Media Foundation `IMFSinkWriter` |
| **Android** | **Vulkan** (GLES fallback) | `wgpu::hal::api::Vulkan` ↔ `skia_safe::gpu::vk::BackendContext` (or `AHardwareBuffer` import) | `AHardwareBuffer` (`VK_ANDROID_external_memory_android_hardware_buffer`) ↔ `ANativeWindow` / `Surface` |

#### Why Skia Ganesh + `wgpu 30` Now (vs Graphite + Dawn Evaluation)

1. **Prebuilt Binaries & Symbol Isolation (`SuperNSH/skia`):** `vendor/skia-safe` + `vendor/skia-bindings` (`=0.158.0`, Skia m158.4) already ships `ganesh` + `metal` (macOS/iOS) and `ganesh` + `vulkan` (Linux/Windows/Android) in rust-skia's prebuilt binary cache (`G2.md:69`, `nsh-render/Cargo.toml:25-26`), avoiding 6.5-minute source builds. Furthermore, `vendor/skia-bindings/build_support/private_symbols.rs` renames HarfBuzz/libwebp symbols on Linux to prevent symbol collisions with NSH's system HarfBuzz (`skia/docs/architecture.md:23`), and Cargo enforces `links = "skia"` (one `skia-bindings` per dependency graph).
2. **`skia-wgpu` Constraint:** As noted in `vendor/skia-safe/Cargo.toml:163`, rust-skia's `skia-wgpu` crate targets `crates.io`'s `skia-bindings` and Graphite+Dawn. While Graphite+Dawn will eventually unify Skia onto `wgpu` directly, Ganesh Metal and Ganesh Vulkan are production-hardened in m158.4, support all 29+2 blend modes, `SkParagraph`, `SkSvg`, `RuntimeEffect`, and `BackendTexture` wrapping natively, and achieve **1.06 ms** paint times at 1080p (`G2.md:278`).
3. **Evaluation Path for Graphite+Dawn:** Phase 1 keeps Graphite (`feature = "graphite"`) optional behind a feature flag for spike evaluation only, while shipping the shared-device Ganesh + `wgpu 30` hybrid for production.

### 2.2 Zero-Copy Hybrid Dataflow Diagram

```mermaid
flowchart LR
    subgraph Authoring["TSX Authoring (QuickJS)"]
        M["supermotion<br/>(Composition, Layer, Scene3D)"]
        W["nsh-webgpu<br/>(Canvas, GPUDevice, WGSL)"]
        S["nsh-skia<br/>(Canvas, Picture, RuntimeEffect)"]
    end

    subgraph Engine["Engine Thread (Deterministic Clock k/fps)"]
        DRV["supermotion::Driver<br/>LocalEngine + SkiaTextEngine"]
        STP["Stepper::step(frame)<br/>Scene::apply → tick → display_list"]
        RES["Resolvers:<br/>VideoFrames · ThreeScenes · WebGpuFrames · GpuFrames"]
    end

    subgraph SharedGPU["Shared Native GPU Device (1 per Job)"]
        WGPU["wgpu 30 Device + Queue<br/>(Shaders · nsh-webgpu · Scene3D)"]
        SKIA["Skia Ganesh DirectContext<br/>(MTLCommandQueue / VkQueue)"]
        INTEROP["Zero-Copy Texture Bridge<br/>wgpu::Texture ↔ Skia BackendTexture"]
    end

    subgraph Output["Zero-Copy Frame Output & Encode"]
        CPU_FB["CPU Fallback / --frame-hashes<br/>Pooled RGBA / SIMD NV12"]
        MAC_ZC["macOS: IOSurface → CVPixelBuffer<br/>→ AVAssetWriter (VideoToolbox)"]
        LIN_ZC["Linux: DMA-BUF FD → GStreamer<br/>VAAPI / x264enc"]
        WIN_ZC["Windows: DX12 Shared HANDLE →<br/>Media Foundation IMFSinkWriter"]
    end

    M & W & S --> DRV --> STP --> RES
    RES -->|"--renderer gpu / auto"| WGPU
    WGPU -->|"Zero-copy HAL Texture"| INTEROP
    INTEROP -->|"Ganesh render_target"| SKIA
    RES -->|"--renderer cpu (or fallback)"| CPU_FB
    SKIA -->|"macOS Metal"| MAC_ZC
    SKIA -->|"Linux Vulkan"| LIN_ZC
    SKIA -->|"Windows DX12/VK"| WIN_ZC
    SKIA -->|"only if --frame-hashes / ffmpeg"| CPU_FB
```

### 2.3 Intra-Frame Shared Device Synchronization Flow

```mermaid
sequenceDiagram
    participant Stepper as Engine Thread (Stepper)
    participant WGPU as wgpu 30 Queue
    participant Bridge as HAL Texture Bridge
    participant Skia as Skia Ganesh DirectContext
    participant Media as AppleEncoder (CVPixelBuffer)

    Stepper->>WGPU: 1. Submit WebGPU / Scene3D / Shader passes
    WGPU-->>Stepper: Returns wgpu::SubmissionIndex + wgpu::Texture
    Note over Stepper,WGPU: On Metal: wgpu & Skia share ONE MTLCommandQueue.<br/>Queue FIFO ordering guarantees Metal visibility.<br/>On Vulkan: acquire semaphore / queueSubmit barrier.
    Stepper->>Bridge: 2. Wrap wgpu::Texture as GrBackendTexture (no copy)
    Bridge->>Skia: 3. Skia draws DisplayList + BackendTexture + Backdrop/Blur
    Stepper->>Media: 4. Checkout IOSurface-backed CVPixelBuffer from pool
    Media-->>Skia: Wrap CVPixelBuffer IOSurface as Metal render_target
    Skia->>Skia: 5. context.flush_and_submit() into CVPixelBuffer MTLTexture
    Skia-->>Media: CommandBuffer completed / waitUntilCompleted
    Media->>Media: 6. appendPixelBuffer_withPresentationTime (Zero CPU copy!)
```

### 2.4 Determinism & CI Invariants

1. **CPU Bit-Identity Preserved:** `--renderer cpu` remains completely bit-identical across `--concurrency 1..N` and across all OSes/CPUs (`blake3` frame hashes match byte-for-byte).
2. **GPU Same-Hardware Determinism:** Under `--renderer gpu`, a single `DirectContext` + `wgpu` queue paints frames in deterministic order (or synchronized worker slots where each frame index produces the exact same command sequence). On the same GPU hardware and driver, `--concurrency 1` vs `--concurrency 4` and repeated runs produce **identical `blake3` frame hashes**. Cross-GPU/cross-vendor differences (8-bit shader/MSAA rounding, `G2.md` / `docs/architecture.md:112`) are gated in CI via **SSIM ≥ 0.995 / PSNR ≥ 40 dB** against CPU golden baselines (`ROADMAP-v2.md:54`), while same-machine concurrency checks enforce exact `blake3` identity.
3. **Readback-Only When `--frame-hashes` Is Passed:** During normal `--renderer gpu` video encoding on macOS (`--encoder native` / default when zero-copy VT is active), **no CPU `read_pixels` is executed**. Passing `--frame-hashes <PATH>` transparently enables a synchronized staging readback (`MapMode::Read` / `read_pixels`) into straight RGBA solely to compute `blake3` hashes without altering normal encode throughput (`bench/README.md:29`).
4. **Explicit CPU Fallback:** Headless environments without a hardware GPU adapter (e.g., certain Linux CI runners without Mesa lavapipe/llvmpipe or Windows headless runners) cleanly fall back to CPU raster when `--renderer auto` is set, and fail with a structured error (`NO_ADAPTER`) only when `--renderer gpu` is explicitly demanded.

---

## 3. Phase 1 — Dependency & Crate Alignment (`wgpu 30.0`, `skia-safe 0.158.0`, Headless Features)

### 3.1 Upgrading `wgpu` 29 → 30.0 Across `nsh-webgpu` and `supermotion`

#### 3.1.1 Exact Breaking Changes in `SuperNSH/webgpu` (`nsh-webgpu`)

| File & Location | Current (`wgpu 29.0.4`) | Required Change for `wgpu 30.0` |
|---|---|---|
| `webgpu/Cargo.toml:32` | `wgpu = { version = "29", default-features = false, features = ["serde", "std", "parking_lot", "wgsl", "dx12", "metal", "vulkan", "gles"] }` | Bump `version = "30"`. **Remove `"parking_lot"`** feature (removed/unneeded in `wgpu 30`). |
| `webgpu/src/api/render_pipeline.rs:24-56, 130-131, 325, 339, 370-384, 420` | `VertexSlots` struct compacts `buffers` with 0 attributes because `wgpu-core 29` (#9351) shifted slots down. `VertexState::buffers` takes `&[wgpu::VertexBufferLayout]`. | **Delete `VertexSlots` entirely** (`render_pipeline.rs:27-56`). In `wgpu 30`, `wgpu::VertexState::buffers` takes `&[Option<wgpu::VertexBufferLayout<'_>>]`, preserving sparse slot indices natively! Remove `slots: VertexSlots` from `RenderPipelineEntry` and `Prepared`. |
| `webgpu/src/api/render_pass_encoder.rs:12, 21, 47-81, 375` | `VertexBuffers<'a>` tracks `VertexSlots` and remaps `slot` on `SetPipeline` and `SetVertexBuffer`. | Remove `VertexSlots` and `VertexBuffers` remapping; call `pass.set_vertex_buffer(*slot, ...)` directly (and handle `None` for unbinding a slot directly via `wgpu 30` `set_vertex_buffer(slot, None)` if supported, or shared empty slice). |
| `webgpu/src/api/buffer.rs:293-328` | `WgpuBuffer::get_mapped_range` calls `mapped.slice(offset..offset + size).get_mapped_range()` regardless of `MapMode::Write` vs `MapMode::Read` (`write` bool is ignored on read!). | **Strict `MapMode::Write` semantics in `wgpu 30`:** `get_mapped_range()` panics/errors if the buffer is mapped for `MapMode::Write`. Update `get_mapped_range` (`buffer.rs:300-308`) to check `write`: when `write == true`, either return a zero-initialized staging vec (written back via `write_mapped`) or use `get_mapped_range_mut()` in a unified helper so `get_mapped_range` never invokes read-only `get_mapped_range()` on a `MapMode::Write` mapping. |
| `webgpu/src/api/limits.rs:58-113` | 31 limits in `limits!` + 5 in `DERIVED` (`maxBindGroupsPlusVertexBuffers` + 4 storage buffer/texture stage limits). | Move the 4 storage stage limits (`maxStorageBuffersInVertexStage`, `maxStorageBuffersInFragmentStage`, `maxStorageTexturesInVertexStage`, `maxStorageTexturesInFragmentStage`) **out of `DERIVED`** and into `limits!` mapping directly to `wgpu::Limits::{max_storage_buffers_in_vertex_stage, max_storage_buffers_in_fragment_stage, max_storage_textures_in_vertex_stage, max_storage_textures_in_fragment_stage}`. Keep only `"maxBindGroupsPlusVertexBuffers"` in `DERIVED` (`derived()` returns 1 item; update `every_spec_limit_has_a_value` test count). |
| `webgpu/src/instance.rs:54-59` | `RequestAdapterOptions { power_preference, force_fallback_adapter, compatible_surface: None }` | Add `apply_limit_buckets: false` (or `..Default::default()`) as required by `wgpu 30`'s `RequestAdapterOptions` struct. Verify `InstanceDescriptor` constructors (`new_without_display_handle_from_env` / `new_without_display_handle`). |
| `webgpu/src/api/features.rs:31-42, 76-88` | `wgpu_feature` parses `SPEC_NAMES` against `wgpu::Features::all_webgpu_mask()`. Test `every_webgpu_feature_of_wgpu_has_a_spec_name` asserts 1:1 mapping (skipping `IMMEDIATES`). | Audit `wgpu 30`'s `Features::all_webgpu_mask()` additions (e.g., `TEXTURE_COMPRESSION_BC_SLICED_3D`, `TEXTURE_COMPRESSION_ASTC_SLICED_3D`, `FLOAT32_BLENDABLE`, `DUAL_SOURCE_BLENDING`, `CLIP_DISTANCES`, `PRIMITIVE_INDEX`, `SUBGROUP`, `TEXTURE_FORMAT_16BIT_NORM`, etc.) so `wgpu_feature` and `SPEC_NAMES` stay 100% synchronized. Also audit Naga `@interpolate(flat)` / `@interpolate(flat, either)` WGSL test shaders in `webgpu/tests/`. |

#### 3.1.2 Coordinating `nsh-gpu =0.9.0` (Pins `wgpu 29`) in `SuperNSH/supermotion`

`motion/Cargo.toml:21` pins `nsh-gpu = "=0.9.0"`, which in `motion/Cargo.lock:2826-2834` depends on `wgpu 29`. Meanwhile `nsh-render/src/gpu.rs`, `nsh-webgpu`, and the new `supermotion-3d` GPU backend will use `wgpu 30`.

- **Option 1 (Recommended — Upstream / Patch Bump `nsh-gpu` to `wgpu 30`):**
  - Bump `nsh-gpu` to `wgpu = "30"` in `SuperNSH/nsh` (releasing `nsh-gpu 0.9.1` or `0.10.0`, or using `[patch.crates-io]` during local integration).
  - **Pros:** Enables **one unified `wgpu::Device` & `wgpu::Queue`** shared across `Gpu` (shaders), `ViewsDevice` (`nsh-gpu`), `nsh-webgpu`, `supermotion-3d`, and Skia Ganesh (`gpu_context.rs`), allowing zero-copy `wgpu::Texture` → Skia `BackendTexture` for `<GpuView>` as well as `<Shader>` and `<WebGPUCanvas>`. Eliminates duplicate `wgpu-core`/`naga` binary size (~6 MB savings).
  - **Cons:** Requires bumping the `nsh-gpu` crate version in `SuperNSH/nsh` (only `nsh-gpu` itself; `nsh-core`/`nsh-engine`/`nsh-js` do not re-export `wgpu`).
- **Option 2 (Short-Term Fallback — Isolate `gpu_view.rs` onto `nsh_gpu::wgpu`):**
  - Keep `nsh-gpu = "=0.9.0"` untouched; rename `nsh-render`'s `wgpu` dependency to `wgpu = { version = "30", ... }` and import `use nsh_gpu::wgpu as wgpu29;` inside `crates/nsh-render/src/gpu_view.rs` only. Note `nsh-render/src/gpu_view.rs:18` currently calls `crate::gpu::open_device`, so `gpu_view.rs` would keep a minimal 40-line `open_device_v29` helper until `nsh-gpu` bumps.
  - **Pros:** Zero external repo changes needed to unblock `motion` Phase 1/4 immediately.
  - **Cons:** `GpuViews` continues CPU readback (`gpu_view.rs:281-325`) instead of sharing the `wgpu 30` device, and binary links both `wgpu 29` and `wgpu 30`.
- **Decision:** Implement **Option 2 as a 1-day transitional bridge** if `nsh-gpu` 0.9.1 is not yet published, then flip to **Option 1** so all GPU modules share the single `wgpu 30` device.

### 3.2 Aligning `supermotion` onto `nsh-skia-safe 0.158.0`

- **Current State:** `motion/Cargo.toml:15` pins `skia-safe = { version = "=0.157.0", features = ["textlayout", "svg", "webp"] }`, plus `crates/nsh-render/Cargo.toml:25-26` adds `features = ["ganesh", "vulkan"]` on Linux/Windows because rust-skia publishes no CPU-only prebuilt for those targets.
- **Upgrade Plan:**
  1. Align `motion/Cargo.toml` to `skia-safe = { package = "nsh-skia-safe", version = "=0.158.0", features = ["ganesh", "textlayout", "svg", "webp"] }` (or `skia-safe = "=0.158.0"` if `nsh-skia-safe` is published to crates.io / path-overridden, matching `skia/Cargo.toml:39-46`).
  2. Platform features in `crates/nsh-render/Cargo.toml`:
     - `macos` / `ios`: `features = ["ganesh", "metal"]` (verified prebuilt key in `G2.md:69`: `ganesh-jpegd-jpege-metal-pdf-svg-textlayout-webpd-webpe` downloads in ~19–36 s!).
     - `linux` / `windows`: `features = ["ganesh", "vulkan"]` (verified prebuilt key in `nsh-render/Cargo.toml:23-26`).
  3. **Linux HarfBuzz / libwebp Symbol Collision Guard:** Using `nsh-skia-safe` (`vendor/skia-bindings/build_support/private_symbols.rs` from `SuperNSH/skia`) guarantees that if `supermotion` or an NSH runner app links both `nsh-skia` and `nsh-render` alongside `nsh-platform-linux`, there is only **one** `links = "skia"` crate and HarfBuzz symbols (`hb_ot_metrics_get_position`, etc.) do not collide (`skia/docs/architecture.md:23`).
  4. **Graphite + Dawn (`skia-wgpu`) Evaluation:** Keep `graphite` disabled in production for Phase 1–4. Add an isolated spike/feature gate in `nsh-skia` (`graphite-eval`) to benchmark Graphite+Metal vs Ganesh+Metal on `blur16` once m158 Graphite stability is verified.

### 3.3 Headless Feature Gating in `nsh-webgpu`

Currently, `webgpu/Cargo.toml:66-86` unconditionally pulls in `nsh-platform-{macos,ios,linux,windows,android}`, `objc2-app-kit`, `objc2-ui-kit`, and `windows` `Win32_Graphics_DirectComposition` on every build. Linking `nsh-webgpu` into headless `supermotion` today would pull GTK4, AppKit, UIKit, and DirectComposition into a CLI video renderer.

- **Cargo Feature Design (`webgpu/Cargo.toml`):**
  ```toml
  [features]
  default = ["surfaces"]
  surfaces = [
    "dep:nsh-platform-macos",
    "dep:nsh-platform-ios",
    "dep:nsh-platform-linux",
    "dep:nsh-platform-windows",
    "dep:nsh-platform-android",
    "dep:objc2-app-kit",
    "dep:objc2-ui-kit",
    "dep:windows",
    "dep:windows-numerics",
  ]
  static-dxc = ["wgpu/static-dxc"]
  ```
  *(Using target-qualified optional dependencies or a platform-agnostic `surfaces` feature flag with `#[cfg(feature = "surfaces")]`.)*
- **Source Gating in `SuperNSH/webgpu`:**
  1. `src/surface/mod.rs:4-18`: Gate `android`, `apple`, `ios`, `linux`, `macos`, `windows` modules behind `#[cfg(feature = "surfaces")]`. Keep `offscreen`, `views`, `entries`, and `web` (on `wasm32`) always compiled.
  2. `src/surface/entries.rs:1-12`: Gate platform re-exports behind `#[cfg(feature = "surfaces")]`.
  3. `src/api/canvas_context.rs:429-430`: Wrap `#[cfg(all(windows, feature = "surfaces"))] crate::surface::windows::buffer_size(...)`.
  4. `src/lib.rs`: `#[native_module("nsh-webgpu/native")]` continues registering `WgpuCanvasContext` and `WgpuOffscreenCanvas`; when `surfaces` is off, `views::get(context)` always returns `None`, so `canvas_context::current_texture` routes directly to `Source::Offscreen` (`canvas_context.rs:907-916`) with zero window-system dependencies!
- **Consumer in `SuperNSH/supermotion`:** `crates/supermotion/Cargo.toml` & `crates/nsh-render/Cargo.toml` depend on `nsh-webgpu = { version = "0.2.0", default-features = false }`.

---

## 4. Phase 2 — `SuperNSH/skia` (`nsh-skia`) Deep Performance & Platform Optimization

### 4.1 Linux GL Fixes (`src/view/linux.rs`)

1. **Eliminate Per-Frame `dlopen` Leak (`src/view/linux.rs:39-72`):**
   - **Bug:** `load(name)` calls `dlopen(c"libEGL.so.1", 1)` and `dlopen(c"libGL.so.1", 1)` **on every `gl_int(GL_DRAW_FRAMEBUFFER_BINDING)` call on every frame** without `dlclose`, incrementing dynamic linker refcounts and scanning symbol tables per frame.
   - **Fix:** Cache the resolved library handle and `eglGetProcAddress` / `glXGetProcAddressARB` function pointer and `glGetIntegerv` pointer in `static GL_PROCS: OnceLock<GlProcs> = OnceLock::new()`.
2. **Stop Redundant `context.reset(None)` & Per-Frame Surface Recreation (`src/view/linux.rs:85-101`):**
   - **Bug:** `draw()` calls `context.reset(None)` unconditionally and reconstructs `backend_render_targets::make_gl(...)` + `gpu::surfaces::wrap_backend_render_target(...)` on every single `GLArea::render` callback, flushing Skia's internal program/state caches every frame.
   - **Fix:**
     - Maintain a `CachedSurface { fboid: u32, size: (i32, i32), surface: Surface }` inside `CanvasComponent`'s state alongside `DirectContext`.
     - Only recreate `BackendRenderTarget` + `Surface` when `(fboid, width * scale, height * scale)` changes.
     - Replace `context.reset(None)` with `context.reset(Some(gl::ResetContext::all()))` **only** on realize/resize/external context switch, or `context.reset(Some(gl::ResetContext::RENDER_TARGET | gl::ResetContext::VIEW))` so Skia's shader/texture caches stay warm across frames.

### 4.2 macOS Metal Optimizations (`src/view/macos.rs`)

1. **Enable `setFramebufferOnly(true)` (`src/view/macos.rs:201`):**
   - Currently `layer.setFramebufferOnly(false)` disables Apple Silicon TBDR lossless framebuffer compression and forces GPU memory layout compatibility for shader sampling, even though `NshSkiaCanvasView` never reads back or samples the swapchain drawable.
   - Set `layer.setFramebufferOnly(true)` by default (or add a `framebufferOnly?: boolean` prop defaulting to `true`, switching to `false` only if `makeImageSnapshot` from live drawable is requested — note `Canvas.tsx:62` snapshots `root.native.snapshot(...)` offscreen, not the `CAMetalLayer` drawable!).
2. **Merge Skia Flush + `presentDrawable` Into One Command Buffer (`src/view/macos.rs:128-132`):**
   - Currently `Gpu::draw` calls `self.context.flush_and_submit()` (creating and committing CommandBuffer #1), drops `surface`, then allocates CommandBuffer #2 (`self.queue.commandBuffer()?`), calls `commands.presentDrawable(...)`, and calls `commands.commit()`.
   - **Fix:** Use `self.context.flush_and_submit()` with `SyncCpu::No` followed by `presentDrawable` — or even better, check `skia_safe::gpu::DirectContext::flush_with_info` / `submit` or `MTLDrawable::present()` via `presentDrawable` on a single command buffer when Skia exposes `submit_info`, or eliminate the redundant empty command buffer overhead by using `drawable.present()` / `layer.presentsWithTransaction()` only when needed, and keeping `flush()` + single `commandBuffer` submission where `mtl::BackendContext` lets us inspect/reuse. *(Verify exact `skia-safe 0.158` `mtl` submission APIs: `context.flush(None); context.submit(None);` + `commands.presentDrawable` or `MTLCommandBuffer` completion).*
3. **Eliminate Global `"nsh-skia"` Thread Stall When One Window Is Occluded (`src/view/macos.rs:60-84, 108`):**
   - **Bug:** A single background thread `"nsh-skia"` renders all canvases (`work().dirty`). `layer.nextDrawable()` (`src/view/macos.rs:108`) blocks for up to **1.0 second** when a window is minimized, hidden behind another Space, or occluded before `NSWindowDidChangeOcclusionStateNotification` fires (`skia/docs/architecture.md:29`), freezing **every other visible `<Canvas>`** in the process.
   - **Fix:**
     - Set `layer.setAllowsNextDrawableTimeout(false)` or check `CAMetalLayer` / window visibility + track per-layer `in_flight` drawables.
     - Better yet: dispatch draws on a small bounded per-window or 2-thread Metal worker pool (or separate `CAMetalLayer` `nextDrawable` acquisition onto a per-canvas `DispatchQueue` / non-blocking `MTLCommandBuffer` `addCompletedHandler` semaphore of 3 frames in flight), so an occluded layer never blocks other canvases!
4. **Cache `Surface` / Reduce Per-Frame Wrappers (`src/view/macos.rs:114-123`):**
   - Cache a small ring (size 3, matching `CAMetalLayer.maximumDrawableCount`) of `(MTLTexture_ptr, width, height, Surface)` on the `Layer` entry so `wrap_backend_render_target` is skipped when the `CAMetalLayer` recycles the same 3 drawable `MTLTexture`s! Invalidate on `drawableSize` change.

### 4.3 GPU Views on iOS, Android, and Windows (`src/view/mod.rs`)

Currently `src/view/mod.rs:46-48` restricts `has_gpu_view()` to `macos | linux`, forcing iOS, Android, and Windows onto `SkiaImage` (`src/view/mod.rs:66-83`), which allocates a CPU raster surface, rasterizes the entire picture on CPU, calls `read_pixels`, wraps in `Arc<Vec<u8>>`, and uploads it back to NSH's UI compositor every frame — despite `skia/Cargo.toml:39,46` already linking `ganesh` + `metal` on iOS and `ganesh` + `vulkan` on Android and Windows!

- **New Modules in `SuperNSH/skia/src/view/`:**
  1. `src/view/ios.rs` (`#[cfg(target_os = "ios")]`): Share the Metal `CAMetalLayer` pattern from `macos.rs` via a shared `src/view/apple.rs` helper (`CanvasLayer` + `Gpu` Metal renderer), hooked into `UIView` (`layerClass` returning `CAMetalLayer`, `layoutSubviews`, `didMoveToWindow`, `contentScaleFactor`) via `nsh-platform-ios`.
  2. `src/view/android.rs` (`#[cfg(target_os = "android")]`): Register `"skia.canvas"` via `#[native_components(android)]` backed by `SurfaceView` / `TextureView` (`ANativeWindow`), creating a Vulkan `VkSurfaceKHR` + swapchain (using `skia_safe::gpu::vk::BackendContext` + `ash` or `wgpu`/Vulkan swapchain helper) and drawing directly via `DirectContext::new_vulkan`.
  3. `src/view/windows.rs` (`#[cfg(windows)]`): Register `"skia.canvas"` via `#[native_components(windows)]` backed by a DirectComposition visual / `HWND` child surface with Vulkan `VK_KHR_win32_surface` swapchain (or D3D12/Vulkan interop), drawing `Picture` directly on GPU with `DirectContext::new_vulkan`.
- Update `SkiaHost::has_gpu_view()` (`src/view/mod.rs:46-48`) to `cfg!(any(target_os = "macos", target_os = "ios", target_os = "linux", target_os = "android", target_os = "windows"))`, retaining `SkiaImage` solely for headless/test environments or unsupported fallback cases.

### 4.4 JS-FFI, Scene & Allocation Hot-Path Fixes

| File & Lines | Current Bottleneck | Optimization |
|---|---|---|
| `skia/tsx/Canvas.tsx:50, 102-106` | `present()` unconditionally calls `frame.update((n) => n + 1)` every frame, even when `SkiaHost.hasGpuView()` is `true` and `<SkiaImage>` is not mounted — causing reactive graph churn on every animation tick. | Gate `if (!hasGpuView) frame.update((n) => n + 1);` (`const hasGpuView = SkiaHost.hasGpuView();` hoisted once per `<Canvas>`). |
| `skia/tsx/Canvas.tsx:58-70` | `makeImageSnapshot(rect)` snapshots the entire `width × height` surface into an `SkImage`, then allocates two new `SceneNode`s (`Group` + `Image`), copies props across FFI, and renders a second `snapshot(rect.width, rect.height, scale)`. | Add `SkNode::snapshot_rect(width, height, scale, rect)` in `src/scene.rs`: record picture once, create a `raster(rect.w * scale, rect.h * scale)` surface, `canvas.translate((-rect.x * scale, -rect.y * scale))`, `canvas.scale((scale, scale))`, `canvas.draw_picture(&picture, None, None)` — **single pass, zero extra FFI nodes**. |
| `skia/src/scene.rs:75-80, 127-135, 170-172` | `Node::props` is `Vec<(String, Value)>` scanned linearly (`iter().find`) on every `node.get("x")`, `node.num("opacity")`, etc., per node per frame. | Replace `String` keys with an interned `PropKey` enum (~65 known Skia prop names + `PropKey::Custom(Arc<str>)` fallback) and store common scalar/enum props in a compact `SmallVec<[(PropKey, Value); 8]>` or bitset-indexed inline struct for `x/y/width/height/opacity/color/zIndex`, turning `node.get(...)` into O(1) bit-check + direct access. |
| `skia/src/scene.rs:856-868` | `Ctx::children` unconditionally allocates `Vec<(f32, &NodeRc)>` and borrows every child node to read `zIndex` on every container on every frame, even when zero children use `zIndex`. | Track `has_z_index: bool` on parent `Node` (updated in `set` / `set_children`). When `!parent_has_z_index`, iterate `nodes` directly with **zero heap allocation and zero extra `borrow()`**. |
| `skia/src/value.rs:126-139` | `instance(v: JsIn)` runs up to **11 sequential `get::<T>(v)` FFI type checks** (`Path`, `Image`, `Font`, `Paint`, `Matrix`, `Effect`, `Picture`, `Blob`, `Paragraph`, `SvgDom`, `ImageFilter`). | Query `v.host().instance(v.raw())` once (or match `TypeId` / class tag returned by `nsh-core`'s instance metadata if exposed; else reorder by frequency: `Paint`, `Path`, `Font`, `Image`, `Matrix`, `Effect`, `Paragraph`, `ImageFilter`, `Picture`, `Blob`, `SvgDom`, and cache `TypeId` dispatch via a static `HashMap<TypeId, fn(JsIn<'_>) -> Option<Value>>` / `match`!). |
| `skia/src/animated.rs:36-37` | `decode_frame` writes pixels into `self.pixels: Vec<u8>`, then calls `Data::new_copy(pixels)` — copying the entire frame buffer on every `decode_next_frame()`. | Double-buffer `pixels: [Vec<u8>; 2]` (or hand ownership via `Arc<Vec<u8>>` + `Data::new_with_owner(SharedBytes(arc))` when `prior` is not needed, or `std::mem::take` + pooled `Vec` swap). Wait: when `prior_frame` is needed (`over == true`), keep a read-only `Arc` snapshot and copy-on-write only when `Arc::strong_count > 1`, or copy-into-owned-`Data` once without intermediate `Vec` resize churn. |
| `skia/src/objects.rs:1304-1320` | `uniform_data` allocates `vec![false; floats.len()]` + `Vec::with_capacity(size)` + `Data::new_copy(&bytes)` on every `make_shader` / `Shader` uniform update. | Precompute an integer-slot bitmask `u64` (or `SmallVec<[bool; 16]>`) on `SkRuntimeEffect` at `SkRuntimeEffect::make()` time (`objects.rs:1324`), and write directly into a thread-local scratch buffer / `Data::new_uninitialized(size)` (`unsafe { data.as_bytes_mut() }`), eliminating 2 heap allocations and 1 memcpy per call! |

### 4.5 Exposing Skia GPU Interop APIs (`docs/parity.md` Gaps)

Close the remaining parity gaps documented in `skia/docs/parity.md:26-32`:

| API (`Skia.*`) | Design & Implementation |
|---|---|
| `Skia.getNativeDevice()` | Returns an opaque `SkNativeDevice` handle wrapping the shared `DirectContext` (and underlying `MTLDevice`/`VkDevice` pointer metadata for `nsh-webgpu` `importDevice`). |
| `Skia.MakeFromGPUTexture(tex)` / `SkImage.makeTextureImage()` | Accepts an `nsh-webgpu` `GPUTexture` id (resolved via `nsh-webgpu` HAL interop) or `SkNativeTexture`, wraps it as `skia_safe::gpu::BackendTexture` via `images::borrow_texture_from` / `texture_from_image`, with zero CPU pixel copy. |
| `Skia.MakeGPUTextureFromImage(image)` | Uploads or borrows a Ganesh-backed `SkImage` via `get_backend_texture` and exposes it as a `wgpu::Texture` registered in `nsh-webgpu` (`create_texture_from_hal`). |
| `Skia.Surface.MakeOffscreen(w, h)` (GPU-backed) | Extend `SkSurface::make_offscreen(w, h)` (`src/canvas.rs:421`) to allocate via `gpu::surfaces::render_target(&mut direct_context, Budgeted::Yes, &info, ...)` when GPU context is active, with `flush()` submitting GPU work and `flush_async()` awaiting completion. |
| `Skottie` (optional `"skottie"` Cargo feature) | Add `skottie = ["skia-safe/skottie"]` feature in `skia/Cargo.toml` (already enabled on Linux `Cargo.toml:42`). Expose `SkSkottie` (`Skia.Skottie.Make(json, assets)`) + `<Skottie>` TSX component on platforms with Skottie support, with graceful feature-gated diagnostics where binaries omit it. |

```ts
// tsx/Skia.ts additions
export interface SkNativeDevice {
  backend: "metal" | "vulkan";
  dispose(): void;
}
// On Skia namespace:
getNativeDevice(): SkNativeDevice | null;
MakeFromGPUTexture(texture: GPUTexture): SkImage;
MakeGPUTextureFromImage(image: SkImage, device: GPUDevice): GPUTexture;
// On SkImage:
makeTextureImage(): SkImage;
```

---

## 5. Phase 3 — `SuperNSH/webgpu` (`nsh-webgpu`) Deep Performance & Interop Optimization

### 5.1 Eliminate Per-Call `serde_json::from_value` Overhead

**Problem:** Every descriptor or enum argument in `nsh-webgpu` passes through `convert::parse` (`src/convert.rs:5-21`), which constructs serde deserializers over `nsh_core::JsonValue` (`serde_json::Value`) — allocating intermediate `String`s, `Vec`s, and `BTreeMap`s on hot draw-loop paths:
- `src/surface/offscreen.rs:198-204`: `current_texture` constructs `serde_json::json!({ "label": ..., "size": [...], ... })` only for `WgpuTexture::create` to immediately call `parse::<TextureDescriptor>(...)`!
- `src/api/render_pass_encoder.rs:292`: `set_index_buffer` wraps `format: String` into `JsonValue::String(format)` just to run `serde_json::from_value::<wgpu::IndexFormat>`.
- `src/api/command_encoder.rs:496, 512, 572-634`, `src/api/bind_group.rs:134`: `begin_render_pass`, `copy_texture_to_buffer`, and `createBindGroup` run full serde reflection on every frame.

**Solution:**
1. **Direct `JsonValue` Visitors (`src/convert.rs`):** Replace `serde_json::from_value` on hot-path structs (`Extent3d`, `Origin3d`, `Color`, `TexelCopyBufferLayout`, `TexelCopyBufferInfo`, `TexelCopyTextureInfo`, `RenderPassDescriptor`, `BindGroupDescriptor`) with zero-alloc `&JsonValue` extractors (`fn extent3d(v: &JsonValue) -> Result<wgpu::Extent3d, NativeError>`, etc.) and fast `match str` enum parsers (`index_format(s: &str)`).
2. **Typed Internal Constructors:** Split `WgpuTexture::create` into `create_internal(device: Id, desc: TextureDesc<'_>)` so `offscreen::current_texture` passes a stack struct directly with zero `json!()` heap allocation.
3. **Numeric Fast Path in TSX Wire (`tsx/internal/wire.ts`):** Pass pre-packed enums (`GPUIndexFormat` `"uint16"`/`"uint32"` → `u32` or direct string match) and avoid cloning objects in JS before FFI.

### 5.2 Replace Global `Mutex<BTreeMap<Id, Box<dyn Any>>>` (`src/registry.rs`)

**Problem (`src/registry.rs:14-106`):**
- Every `Buffer`, `Texture`, `TextureView`, `BindGroup`, `RenderPipeline`, `CommandEncoder`, and `RenderPass` lives in **one global `Mutex<BTreeMap<Id, Box<dyn Any + Send>>>`**.
- `WgpuRenderPassEncoder::set_vertex_buffer` (`render_pass_encoder.rs:390-401`) acquires the global `OBJECTS` mutex **3–4 times per draw call**:
  1. `registry::with_mut::<RenderPassEntry, _>(pass, |p| p.device)` (`:397`)
  2. `DeviceEntry::get(device)` (`:259` if dummy needed)
  3. `registry::get::<BufferEntry>(id)` (`:272`)
  4. `registry::with_mut::<RenderPassEntry, _>(pass, ...)` inside `record()` (`:186`)
- `texture_view::expire_frames` (`texture_view.rs:59, 82`) and `DeviceEntry::every_device` (`device.rs:87`) perform **`O(N)` full-map scans** over every object in the process under the global lock!

**Solution (`src/registry.rs` Redesign):**
1. **Typed Generational Slot Tables (`SlotMap` / Chunked Slab per Type):**
   - Encode the 32-bit `Id` (or use `u32` packed as `[tag: 5 bits | generation: 7 bits | index: 20 bits]` — 1M live objects per type, 32 distinct types, O(1) lookup, zero `Any` boxing!).
   - Give each hot type (`BufferEntry`, `TextureEntry`, `TextureViewEntry`, `SamplerEntry`, `BindGroupEntry`, `RenderPipelineEntry`, `ComputePipelineEntry`, `CommandEncoderEntry`, `RenderPassEntry`, `ComputePassEntry`, `DeviceEntry`) its own `RwLock<Slab<Slot<T>>>` (or sharded table).
   - **Result:**
     - **Zero `Box<dyn Any>` heap allocation** per object insert.
     - **O(1) array indexing** (`slots[index]`) instead of `O(log N)` `BTreeMap` pointer chasing.
     - **Zero cross-type lock contention:** reading a `BufferEntry` or `BindGroupEntry` takes a shared `RwLock::read()` on its own slab, never blocking `RenderPassEntry` mutation or `TextureView` creation.
     - **`expire_frames` & `every_device` become O(D) or O(F):** Store a per-context `Vec<Id>` of live frame textures/views and a dedicated `DEVICES` slab (`Vec<DeviceEntry>`), eliminating full-registry scans completely.
   ```rust
   // nsh-webgpu/src/registry.rs
   // Packed Id: [tag: 5 bits | gen: 7 bits | index: 20 bits]
   struct Slab<T> {
       entries: Vec<Slot<T>>,
       free: Vec<u32>,
   }
   pub(crate) trait Registered: Sized + Send + 'static {
       const TAG: u8;
       fn table() -> &'static RwLock<Slab<Self>>;
   }
   ```
2. **Single-Lock `set_vertex_buffer` / `draw`:** Combine the `RenderPassEntry` device read + `RenderCommand` push into one `pass` write lock after resolving `BufferEntry` via `RwLock::read()`, cutting lock acquisitions from **4 → 2** (and **1** for `draw`/`drawIndexed`).

### 5.3 Eliminate Poll Latency & Thread-Per-Frame Spawning (`src/pump.rs`, `src/surface/offscreen.rs`, `src/api/queue.rs`)

1. **Stop Registering Idle Submits in `pump::STATE` (`src/api/queue.rs:188`, `src/pump.rs:181-189`):**
   - Currently every `WgpuQueue::submit` calls `pump::submitted(&entry.device)`, which locks `STATE`, clones/tracks the device, spawns the `"nsh-webgpu pump"` thread, and schedules 8 idle wakeup polls (`100ms, 200ms, 400ms, 800ms, 1600ms...`) even when **no `mapAsync`, `onSubmittedWorkDone`, or offscreen readback is awaiting anything**!
   - **Fix:** Remove `pump::submitted(...)` from `queue.rs:188` (or make `pump` strictly `watch`-driven: only wake `"nsh-webgpu pump"` when `entry.awaited` is non-empty or explicit `purge_gpu_resources` is called).
2. **Eliminate Per-Frame `std::thread::spawn` in `offscreen::deliver` (`src/surface/offscreen.rs:273-274`):**
   - Currently every offscreen presented frame (including Linux `<Canvas>`!) spawns a brand-new OS thread (`std::thread::spawn(run)`), which calls `pump::watch` (100 µs–4 ms polling backoff in `pump.rs:13-19`!).
   - **Fix:**
     - Keep a single persistent bounded readback worker thread per `offscreen` context (or a global 2-thread readback pool) instead of `std::thread::spawn` per frame.
     - Use **`device.poll(wgpu::PollType::Wait { submission_index: Some(sub), timeout: None })`** directly on the readback worker (or in synchronous headless `supermotion` mode, `read_texture_sync` directly on the caller thread!), **eliminating the 100µs–4ms `pump` polling latency** completely while keeping `pump::watch` only for async JS `mapAsync` / `onSubmittedWorkDone` calls!

### 5.4 Zero-Allocation Staging Buffers, Readbacks & Shared Dummy Buffer

| File & Lines | Current Allocation / Copy | Fix |
|---|---|---|
| `webgpu/src/surface/offscreen.rs:310-315` | `Readback::start` calls `device.device.create_buffer(...)` on every single readback frame. | Add a per-`DeviceEntry` (or per-`offscreen::Target`) `StagingPool` caching up to 4 `MAP_READ \| COPY_DST` buffers rounded to next size bucket (reused once `unmap()` completes). |
| `webgpu/src/surface/offscreen.rs:31-45, 374-390` | `unpad` allocates a new `Vec<u8>` and copies row-by-row even when `row == padded_row` (e.g. width is multiple of 64 pixels at 4 bpp, such as `1920` = 7680 B = `30 * 256` and `3840` = 15360 B = `60 * 256`!). Then `Frame::to_rgba8` clones `self.data` again! | 1. Add `read_texture_into(texture_id, &mut dst: Vec<u8>) -> Result<(u32, u32, wgpu::TextureFormat), NativeError>`.<br>2. When `row == padded_row`, do a **single `dst.extend_from_slice(&mapped[..row * height])`** (or `dst[..].copy_from_slice(...)` into pooled buffer).<br>3. Add `Frame::into_rgba8(self) -> Option<Vec<u8>>` consuming `self.data` with **zero clone** when format is already `Rgba8Unorm`/`Rgba8UnormSrgb`, and in-place BGRA↔RGBA SIMD/chunk swap when `Bgra8Unorm`. |
| `webgpu/src/api/render_pass_encoder.rs:258-268` | `set_vertex_buffer(..., None, ...)` allocates a **brand-new 4-byte GPU `wgpu::Buffer`** on every `setVertexBuffer(slot, null)` call! | Store one `empty_vertex_buffer: wgpu::Buffer` (4 bytes, `VERTEX`, created lazily or at `DeviceEntry::register`) on `DeviceEntry` and reuse it! (And in `wgpu 30`, use `set_vertex_buffer(slot, None)` where supported). |
| `webgpu/tsx/Offscreen.ts:47-55` | `getImageData()` copies `Uint8Array(buffer.getMappedRange())` into a JS `number[]` using a nested `for y / for x` byte-by-byte loop! | Return a `Uint8ClampedArray` / `Uint8Array` directly (via `subarray` or single `set()` copy when `paddedBytesPerRow !== bytesPerRow`), eliminating millions of JS boxed-array element writes per frame. |

### 5.5 Rust HAL Interop API (`DeviceEntry`, `TextureEntry`) & Linux GTK4 DMA-BUF Upgrade

Expose a clean Rust-only `pub mod interop` (gated `#[cfg(not(target_arch = "wasm32"))]`) in `nsh-webgpu` so `supermotion` and `nsh-skia` can share devices and import/export GPU textures without CPU copies:

```rust
// nsh-webgpu/src/interop.rs (proposed public Rust API)
pub struct HalDeviceInfo {
    pub backend: wgpu::Backend,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: Option<wgpu::Adapter>,
}

/// Register an externally created (e.g. shared nsh-render/Skia) wgpu::Device+Queue into nsh-webgpu's registry.
pub fn register_external_device(device: wgpu::Device, queue: wgpu::Queue, adapter: Option<wgpu::Adapter>) -> Id;

/// Access the underlying wgpu::Device + wgpu::Queue + HAL handles for an existing nsh-webgpu Device Id.
pub fn device_info(device_id: Id) -> Result<HalDeviceInfo, NativeError>;

/// Inspect an nsh-webgpu Texture Id (used by supermotion & nsh-skia to wrap into Skia GrBackendTexture).
pub fn texture_handle(texture_id: Id) -> Result<(Id, wgpu::Texture), NativeError>;

/// Wrap a platform-native GPU texture (IOSurface on macOS, DMA-BUF fd on Linux, DX12 shared HANDLE on Windows)
/// as a wgpu::Texture registered in nsh-webgpu.
#[cfg(target_vendor = "apple")]
pub fn import_iosurface(device_id: Id, iosurface: *mut core::ffi::c_void, desc: &wgpu::TextureDescriptor<'_>) -> Result<Id, NativeError>;

#[cfg(target_os = "linux")]
pub fn import_dmabuf(device_id: Id, fd: std::os::fd::BorrowedFd<'_>, stride: u32, modifier: u64, desc: &wgpu::TextureDescriptor<'_>) -> Result<Id, NativeError>;

#[cfg(windows)]
pub fn import_dx12_shared_handle(device_id: Id, handle: isize, desc: &wgpu::TextureDescriptor<'_>) -> Result<Id, NativeError>;
```

- **Bonus Linux GTK4 Upgrade (`webgpu/src/surface/linux.rs:144-167`):** Currently Linux `<Canvas>` copies every WebGPU frame back to CPU via `offscreen::deliver` and constructs `gdk::MemoryTexture::new(...)`. When `surfaces` is enabled on Linux and the `wgpu` device runs on Vulkan with `VK_KHR_external_memory_fd` / `VK_EXT_external_memory_dma_buf`, export the offscreen `VkImage` as a DMA-BUF `OwnedFd` and hand it to **`gdk::DmabufTextureBuilder`** (available in GTK 4.14+ / `nsh-platform-linux`), keeping `gdk::MemoryTexture` as fallback when DMA-BUF is unavailable!

---

## 6. Phase 4 — `SuperNSH/supermotion` GPU Painter (`--renderer gpu`), Zero-Copy Encoding & Shared Skia+WebGPU Compositing

### 6.1 Shared GPU Device Context (`crates/nsh-render/src/gpu_context.rs`)

Create a new `SharedGpuContext` in `crates/nsh-render/src/gpu_context.rs` that opens **at most one GPU device per render job** (lazily on first shader, GPU view, WebGPU canvas, 3D scene, or `--renderer gpu` paint):

```rust
pub struct SharedGpuContext {
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    backend: GpuBackendKind, // Metal | Vulkan | Dx12 | Gl
    /// Serializes/coordinates Skia DirectContext creation & command submission on the shared queue.
    skia_lock: Mutex<()>,
    /// Native handles retained for Skia Ganesh DirectContext construction on worker/GPU lane.
    native: NativeHandles,
}
```

- **Device Sharing Per OS:**
  1. **macOS (`wgpu::hal::api::Metal`):**
     - Open `wgpu::Instance` preferring `Backends::METAL`, `PowerPreference::HighPerformance`.
     - Extract raw `MTLDevice` and `MTLCommandQueue` via `device.as_hal::<wgpu::hal::api::Metal>()` and `queue.as_hal::<wgpu::hal::api::Metal>()` (retaining them safely via `objc2::rc::Retained`).
     - Construct `skia_safe::gpu::mtl::BackendContext::new(mtl_device_ptr, mtl_queue_ptr)` and `direct_contexts::make_metal(&backend, None)`.
     - **Key Invariant:** Because `wgpu` and Skia Ganesh share the **exact same `MTLDevice` and `MTLCommandQueue`**, Metal executes all `wgpu` command buffers (WebGPU `<Canvas>`, `<Shader>`, `Scene3D`) and Skia command buffers in strict FIFO order on the same queue — **zero inter-queue semaphores, zero copies, zero CPU readbacks**.
  2. **Linux (`wgpu::hal::api::Vulkan`):**
     - Open `wgpu` with `Backends::VULKAN` (falling back to GL/CPU if no Vulkan adapter exists).
     - Extract `VkInstance`, `VkPhysicalDevice`, `VkDevice`, `VkQueue`, `queue_family_index` + `get_proc` via `wgpu::hal::api::Vulkan` (`as_hal`).
     - Construct `skia_safe::gpu::vk::BackendContext::new(...)` and `direct_contexts::make_vulkan(&backend, None)`.
     - **Mutex Invariant:** Vulkan `VkQueue` requires external host synchronization (`vkQueueSubmit` cannot be called concurrently from two threads on the same `VkQueue`). Guard `wgpu::Queue::submit` / `DirectContext::flush_and_submit` through `SharedGpuContext::queue_lock` or execute all GPU rendering on a dedicated **GPU Lane thread** (Section 6.2).
  3. **Windows (`DX12` + `Vulkan` External Memory Bridge, or `Vulkan`-first when available):**
     - On Windows, `wgpu` defaults to DX12 (`gpu.rs:285`), while `skia-safe` prebuilt binaries ship `ganesh + vulkan` (`nsh-render/Cargo.toml:26`).
     - **Primary Path:** Probe Vulkan first when `--renderer gpu` is active (NVIDIA/AMD/Intel drivers all expose Vulkan 1.2+ on Windows) so `wgpu` Vulkan and Skia Vulkan share one `VkDevice`/`VkQueue` directly.
     - **Fallback DX12 ↔ Vulkan Bridge:** When `wgpu` opens DX12 (e.g. WARP / DX12-only driver), match the adapter LUID (`DXGI_ADAPTER_DESC1::AdapterLuid` == `VkPhysicalDeviceIDProperties::deviceLUID`), export `wgpu::Texture` as an `ID3D12Resource` shared NT `HANDLE`, and import into Skia Vulkan via `VK_KHR_external_memory_win32` (`VkImportMemoryWin32HandleInfoKHR`), or fall back to staging readback if external memory is unsupported.

### 6.2 Skia Ganesh GPU Painter (`--renderer cpu|gpu|auto`, `crates/nsh-render/src/gpu_lane.rs` + `painter.rs`)

#### CLI & Config Additions
- `crates/supermotion/src/cli.rs`: Add `--renderer <auto|cpu|gpu>` (`RendererMode` enum, default `Auto`) to `RenderArgs`, `StillArgs`, `FramesArgs`, `StripArgs`, `BenchArgs`, and `PreviewArgs` (`--exact`).
- `crates/supermotion/src/render.rs`: Resolve `RendererMode::Auto` right after `Stepper::start` inspects the initial display list / composition metadata (and upgrade dynamically if a later frame mounts a trigger item before the first frame paints, or inspect `bundle` + `meta` statically).

#### `--renderer auto` Selection Heuristic

CPU Skia on 8 threads already runs **182–316 FPS** for `simple`, `kinetic`, and `hold` with zero GPU setup latency. GPU Ganesh shines when per-pixel shader/blur/resolution cost dominates CPU cores:

```rust
fn should_use_gpu(
    meta: &CompositionMeta,
    scale: f32,
    samples: u32,
    bundle: &Bundle,
    initial_list: &DisplayList,
    gpu_available: bool,
) -> bool {
    if !gpu_available { return false; }
    let pixels = (meta.width as f32 * scale) * (meta.height as f32 * scale);
    let is_4k_or_larger = pixels >= (3840.0 * 2160.0) * 0.9;
    let heavy_motion_blur = samples >= 4;
    let has_gpu_bundle_module = bundle.code().contains("webgpu.canvas")
        || bundle.code().contains("supermotion-3d")
        || bundle.code().contains("supermotion-gpu");
    is_4k_or_larger || heavy_motion_blur || has_gpu_bundle_module || list_has_gpu_triggers(initial_list)
}
```
*(Exact `list_has_gpu_triggers` check inspects `DisplayList` items recursively for `DisplayItem::SaveLayerFilter`, `DisplayItem::BackdropFilter`, `DisplayItem::SaveLayerShader`, `DisplayItem::ShaderFill`, `BoxShadow` with `blur > 8.0`, or image keys prefixed with `asset:/.supermotion-3d/`, `asset:/.supermotion-webgpu/`, or `asset:/.supermotion-gpu/`.)*

#### Architecture of `GpuPainter` & `gpu_lane.rs`

1. **Single Dedicated GPU Painter Thread (or Bounded 2-Context Pool on Metal) vs N CPU Threads:**
   - Because Skia's `DirectContext` is `!Send` and GPU command execution is already massively parallel on GPU shaders/TMUs (M3 Max has 40 GPU cores!), **1–2 GPU painter threads** saturate the GPU without `VkQueue` contention or duplicating 512 MB of VRAM textures across 8 `DirectContext`s.
   - `G2.md:278` measured **1.06 ms** paint time on 1 Metal `DirectContext` (equivalent to **~940 FPS** GPU throughput when readback is eliminated!).
2. **All Intermediate Surfaces Stay on GPU (Zero Mid-Frame Readbacks):**
   - `Painter::picture` (`painter.rs:607-630`): Instead of `raster_n32_premul` + `surface.read_pixels`, allocate a GPU `skia_safe::gpu::surfaces::render_target(&mut ctx, Budgeted::Yes, &info, ...)` and call `surface.image_snapshot()` → returns a GPU-resident `SkImage` (`TextureImage`), **never touching CPU RAM**.
   - `Painter::shadow_mask_image` (`painter.rs:976-992`): Render blurred shadow masks into GPU render targets (or upload once from `ImageStore` into a per-`DirectContext` GPU texture cache `HashMap<Key, skia_safe::Image>`).
   - `Painter::snapshot` (`ShaderBackdrop` in `painter.rs:635-662`): Instead of `canvas.read_pixels` into a CPU `Vec<u8>`, call `surface.image_snapshot()` / `make_temporary_surface` on GPU and copy/crop the `SkImage` rectangle directly on GPU → wrap its underlying `BackendTexture` for `wgpu` `<Shader>` input!
   - `Painter::prefix_cache` (`PrefixSnapshot` in `painter.rs:66, 338`): On a GPU `render_target` surface, `surface.image_snapshot()` is a **VRAM texture snapshot**; restoring via `canvas.draw_image(&cached.image, (0.0, 0.0), BlendMode::Src)` executes a single GPU textured quad blit!
3. **GPU Motion-Blur Sub-Frame Accumulation (`blur16` Fix: 60.98 s → < 2.5 s):**
   - **Current Bottleneck (`crates/supermotion/src/render.rs:2121-2204`):** `blend()` paints 16 sub-frames on CPU (`painter.paint`), reads back 16 × 8.29 MB buffers, and loops over every pixel on CPU (`accumulate_opaque` / `accumulate_general` using `SRGB_TO_LINEAR` LUTs + `resolve` with `LINEAR_TO_SRGB`). For `blur16.tsx`, 90 frames × 16 sub-frames = **1,440 full 1080p CPU blur passes + 1,440 linear-light pixel loops = 60.98 s**.
   - **GPU Solution:**
     - Allocate an **`RGBA16F`** (`ColorType::RGBAF16`) linear-light accumulation `render_target` surface on GPU (`DirectContext`).
     - Paint each distinct sub-frame `(list, weight)` into a GPU `RGBA8888` (or sRGB-decoded) `render_target` once.
     - Accumulate onto the `RGBA16F` target using a tiny Skia `RuntimeEffect` (or `wgpu` compute/render pass) with additive blending scaled by `weight as f32 / total as f32` in linear light.
     - Tone-encode/unpremultiply to the output `BGRA8Unorm` surface in one fullscreen GPU pass.
     - **Result:** All 16 sub-frames + all `SaveLayerFilter` Gaussian blurs (`blur(54px)`, `blur(64px)`, `dropShadow`) execute on GPU tensor/shader cores with **zero CPU readback between sub-frames**. Expected `blur16` time drops from **60.98 s (1.5 FPS)** to **< 2.5 s (> 35 FPS)**.
4. **Zero-Copy `<Shader>` / `<WebGPUCanvas>` / `<Scene3D>` / `<GpuView>` into Skia Ganesh:**
   - Replace `gpu::Picture { width, height, pixels: Vec<u8> }` in `crates/nsh-render/src/gpu.rs` with an enum:
     ```rust
     pub enum RenderedFrame {
         Cpu(Picture),
         GpuTexture { texture: wgpu::Texture, width: u32, height: u32, premultiplied: bool },
     }
     ```
   - When `GpuPainter` receives `RenderedFrame::GpuTexture`, wrap the `wgpu::Texture`'s raw `MTLTexture` / `VkImage` into a `skia_safe::gpu::BackendTexture` via `skia_safe::gpu::images::borrow_texture_from(...)` (`skia-safe` `0.158` `gpu::images::texture_from_image` / `borrow_texture_from`), draw it directly onto the Ganesh canvas, and keep the `wgpu::Texture` alive until `DirectContext::flush_and_submit()` completes. **Zero CPU readback, zero `blake3` pixel hashing unless `--frame-hashes` is passed.**
5. **Per-`DirectContext` Texture Upload Cache (`ImageStore` Bridge):**
   - `ImageStore` (`crates/nsh-render/src/images.rs`) remains the shared CPU-side decoded image & SVG LRU cache (512 MB).
   - Each `DirectContext` holds a `GpuImageCache` (256 MB VRAM LRU keyed by `images::Key`) that uploads `Asset::Raster` to a GPU `SkImage` via `image.to_texture_image(&mut direct_context, Mipmapped::Yes)` **once**, rather than re-uploading decoded PNGs/JPEGs on every frame.

### 6.3 Zero-Copy macOS Metal → `CVPixelBuffer` → `AVAssetWriter` (`crates/nsh-media`)

Currently, `crates/nsh-media/src/apple.rs:422-439` checks out an `IOSurface`-backed `CVPixelBuffer` from `adaptor.pixelBufferPool()`, locks its CPU base address (`CVPixelBufferLockBaseAddress`), runs `simd_neon::fill` to swizzle RGBA→BGRA (`apple.rs:732-794`), unlocks it, and appends it to `AVAssetWriterInputPixelBufferAdaptor`.

With `--renderer gpu` on macOS:

1. **Add `kCVPixelBufferMetalCompatibilityKey` to `pixel_attributes()` (`crates/nsh-media/src/apple.rs:596-619`):**
   - Enable `CVMetalTextureCache` / `IOSurface` Metal compatibility on `AVAssetWriterInputPixelBufferAdaptor`'s pool (`kCVPixelBufferMetalCompatibilityKey: true`, `kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_32BGRA`, `kCVPixelBufferIOSurfacePropertiesKey: {}`).
2. **Extend `nsh-media::Frame` (`crates/nsh-media/src/frame.rs`):**
   - Keep `Frame` backwards-compatible for CPU callers (`Frame::new`, `Frame::nv12`, `Frame::pooled`), and add an Apple GPU variant (gated `#[cfg(target_os = "macos")]`):
     ```rust
     pub enum FrameBacking {
         Cpu(Arc<Pixels>),
         #[cfg(target_os = "macos")]
         ApplePixelBuffer(AppleGpuBuffer), // wraps Retained/CFRetained<CVPixelBuffer> + width/height
     }
     ```
   - `AppleEncoder::write_frame` (`apple.rs:225`) checks `FrameBacking::ApplePixelBuffer(cv_buf)`: if present, calls `attach_tags(&cv_buf, self.alpha)` and **`self.adaptor.appendPixelBuffer_withPresentationTime(&cv_buf, time)` directly — skipping `CVPixelBufferLockBaseAddress`, skipping `simd_neon::fill`, and skipping `new_pixel_buffer` copy!**
   - **Held Frames (`FrameKind::Duplicate`):** Because `AppleGpuBuffer` holds a `CFRetained<CVPixelBuffer>` (refcounted), `OrderedWriter` / `drain_ordered_frames` (`render.rs:2799-2812`) simply clones the `CFRetained` pointer and re-appends the exact same `IOSurface`-backed `CVPixelBuffer` at the held presentation timestamp — zero GPU re-render and zero memory copy!
   - **Pool Back-Pressure:** `AppleEncoder` exposes a `PixelBufferCheckout` handle (wrapping `CVPixelBufferPool`) so the GPU painter thread checks out a `CVPixelBuffer` directly from `adaptor.pixelBufferPool()`, wraps `CVPixelBufferGetIOSurface(cv_buf)` as `MTLTexture` (`MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(BGRA8Unorm, w, h, false)` + `device.newTextureWithDescriptor_iosurface_plane(&desc, iosurface, 0)`), wraps that `MTLTexture` as Skia `mtl::TextureInfo` → `backend_render_targets::make_mtl` → `gpu::surfaces::wrap_backend_render_target(..., SurfaceOrigin::TopLeft, ColorType::BGRA8888, ...)`, renders Skia Ganesh directly into it, calls `flush_and_submit()` + waits for command buffer completion (`sync_cpu: true` or `MTLSharedEvent` / `waitUntilCompleted` on the frame's command buffer), and sends `Frame::apple_pixel_buffer(cv_buf)` to `OrderedWriter`!
   - **`--frame-hashes` & Premultiplied/Alpha Rules:**
     - For opaque compositions (`H264` / `HEVC` / `ProRes422`), Skia Ganesh renders `BGRA8888 / Premul` over opaque black/background directly — matching `Alpha::Opaque` (`apple.rs:513`).
     - For `HevcAlpha`, `BGRA8888 / Premul` matches `Alpha::Premultiplied` (`apple.rs:517`) directly.
     - For `ProRes4444` (`Alpha::Straight`), unpremultiply in a tiny final shader pass or use `CPU` readback.
     - When `--frame-hashes` is passed, `write_frame` (or GPU painter) locks the `CVPixelBuffer` read-only once, converts BGRA→straight RGBA in a scratch buffer, and computes `blake3` without affecting default timed renders.
3. **Linux & Windows Zero-Copy Follow-Ups:**
   - **Linux (`crates/nsh-media/src/gstreamer.rs`):** Add a GStreamer `appsrc` / `fdsrc` DMA-BUF path or `vaapipostproc` pipeline (`video/x-raw(memory:DMABuf),format=RGBA` → `vaapih264enc` / `vah264enc`) using `VK_KHR_external_memory_fd` exported from the Skia/wgpu Vulkan render target.
   - **Windows (`crates/nsh-media/src/windows.rs`):** Enable `MF_SINK_WRITER_D3D_MANAGER` (`IMFDXGIDeviceManager` bound to `ID3D11Device`), open the shared DX12/Vulkan `HANDLE` via `ID3D11Device1::OpenSharedResource1`, and wrap with `MFCreateDXGISurfaceBuffer` → `IMFSample` so Media Foundation's hardware MFT encodes directly from VRAM (`NV12` conversion on GPU via `ID3D11VideoProcessor`!).

### 6.4 Headless `nsh-webgpu` `<Canvas>` in `supermotion`

1. **`nsh-scene` (`crates/nsh-scene/src/tree.rs:1094-1097` & `display.rs`):**
   - Today `MountItem::Component { id, name }` calls `self.drop_item(item)` (`tree.rs:1097`).
   - Recognize `name == "webgpu.canvas"` in `Scene::apply`:
     - Track `WebGpuView { context_id: Option<u32>, bounds }` on the node (`MountItem::ComponentProps` reads `"contextId"`).
     - In `Scene::display_list()`, emit a `DisplayItem::Image(ImageItem { key: format!("asset:/.supermotion-webgpu/{context_id}"), rect, radii, fit: ImageFit::Stretch, ... })` (just like `GPU_VIEW_PREFIX` in `tree.rs` and `CARRIER` in `three.rs`) and record `(id, context_id, size, scale)` in `scene.webgpu_views()`.
2. **Headless `nsh-webgpu` Integration (`crates/supermotion` + `crates/nsh-render`):**
   - Link `nsh-webgpu = { version = "0.2.0", default-features = false }` in `supermotion` and `nsh-render`.
   - Add a `webgpu_bootstrap` prelude / module alias in `compile_with` (`crates/supermotion/src/bundle.rs`) so `import { Canvas } from "nsh-webgpu"` inside any video composition resolves `navigator.gpu` to `nsh-webgpu` using the **shared `SharedGpuContext` device** (`nsh_webgpu::interop::register_external_device`), ensuring zero duplicate GPU adapters and deterministic device availability.
   - Add `crates/supermotion/src/webgpu_views.rs` (parallel to `gpu_views.rs`):
     - In `Stepper::step` (`crates/supermotion/src/render.rs:2414`), after `driver.step_at` runs the composition's `requestAnimationFrame` / WebGPU commands (`context.present()`), resolve every `asset:/.supermotion-webgpu/<context_id>` item **synchronously before `list.hash()`**:
       - Query `nsh_webgpu::surface::offscreen::presented_texture(context_id)` (or `read_texture_into`).
       - In `--renderer gpu` mode: attach the `wgpu::Texture` directly (`ImageItem::gpu_texture` / zero-copy `BackendTexture`) + compute a fast GPU/command-stream or readback key when `--frame-hashes` is requested.
       - In `--renderer cpu` mode: synchronously call `nsh_webgpu::surface::offscreen::read_texture_into` (using `PollType::Wait`, no thread spawn!) into `Pixels { width, height, rgba, premultiplied: true }`.

### 6.5 `wgpu 30` 3D Renderer in `crates/supermotion-3d`

Upgrade `crates/supermotion-3d` (`Cargo.toml` + new `src/gpu/` module) with a hardware `wgpu 30` PBR backend alongside the existing CPU rasterizer (`raster.rs` / `shade.rs` / `shadow.rs`):

1. **Feature & Architecture (`crates/supermotion-3d/Cargo.toml`):**
   - Add `wgpu = { workspace = true, optional = true }` behind `gpu = ["dep:wgpu"]` (enabled by default in `supermotion`).
   - Add `pub fn render_gpu(device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene, width: u32, height: u32) -> Result<GpuImage>` returning a `wgpu::Texture` (`Rgba8Unorm` or `Bgra8Unorm`), plus `render_with_backend(..., BackendChoice::Auto | Cpu | Gpu)`.
2. **Render Pipeline Parity (`crates/supermotion-3d/src/gpu/`):**
   - **Mesh & Text3D Upload Cache:** Keyed by mesh geometry hash + texture hash in `ThreeScenes` (`crates/supermotion/src/three.rs`), keeping vertex/index buffers (`WVertex`: `position`, `normal`, `uv`, `color`) and `glTF` textures (`PNG`/`JPEG`/`WebP`, `TextureWrap`, `TextureFilter`, `AlphaMode`) resident in VRAM across frames.
   - **Directional PCF Shadow Map Pass:** `Depth32Float` 2048×2048 orthographic shadow pass matching `shadow.rs` light bounds, sampled with `sampler_comparison` (3×3 PCF).
   - **Forward PBR Pass (`wgsl`):** Exact port of `shade.rs:77-119` (GGX NDF, Smith GGX geometry, Schlick Fresnel, 9-band SH environment irradiance + sky reflection, directional/point/spot lights, `AlphaMode::{Opaque, Mask, Blend}` sorted back-to-front, wireframe & double-sided variants).
   - **MSAA `1 | 2 | 4` + ACES Tone-Mapping + sRGB Encode:** Render into `Rgba16Float` multisampled target (`sample_count = scene.antialias`), resolve, and run fullscreen ACES filmic tone-map (`tone_map` in `render.rs:319-322`) + background composite + linear-to-sRGB pass into `Rgba8Unorm` (premultiplied or straight matching Skia target).
3. **Zero-Copy Handoff into Skia Ganesh:**
   - In `ThreeScenes::resolve_image` (`crates/supermotion/src/three.rs:82-102`), when `--renderer gpu` is active, resolve `asset:/.supermotion-3d/<hash>/<w>x<h>` to a lazy `wgpu::Texture` rendered on `SharedGpuContext` (cached in `MAX_RENDERED` VRAM LRU) and wrapped directly into Skia Ganesh without CPU readback (`100+ FPS` vs current `~50 FPS` CPU raster). Keep CPU rasterizer intact as deterministic `--renderer cpu` / no-GPU fallback.

---

## 7. Phase 5 — Verification, Benchmarking, Rollout Order & Parallel Worker Breakdown

### 7.1 Cross-Repo Dependency & PR Landing Order

```mermaid
flowchart TD
    A["PR 1 (SuperNSH/skia):<br/>Linux GL OnceLock/surface cache,<br/>macOS framebufferOnly + merged CB + stall fix,<br/>iOS/Android/Windows GPU views,<br/>TSX/scene/value/animated/uniforms hot paths,<br/>GPU interop & Skottie APIs"]
    B["PR 1 (SuperNSH/webgpu):<br/>wgpu 29 → 30 upgrade,<br/>default=['surfaces'] headless gating,<br/>typed slab registry, direct JsonValue parsers,<br/>staging/dummy buffer pools, pump/sync readback,<br/>Rust HAL interop + Linux DMA-BUF"]
    C["PR (SuperNSH/nsh):<br/>Bump nsh-gpu 0.9.0 → wgpu 30<br/>(or temporary Option 2 isolation in motion)"]
    D["PR 1 (SuperNSH/supermotion):<br/>Align wgpu 30 + nsh-skia-safe 0.158,<br/>link nsh-webgpu default-features=false"]
    E["PR 2 (SuperNSH/supermotion):<br/>SharedGpuContext + --renderer gpu|auto<br/>Ganesh GPU painter + GPU blur16 accumulation"]
    F["PR 3 (SuperNSH/supermotion):<br/>Zero-copy macOS IOSurface CVPixelBuffer<br/>into AVAssetWriter + frame hash gate"]
    G["PR 4 (SuperNSH/supermotion):<br/>Headless nsh-webgpu Canvas in nsh-scene/Stepper<br/>+ wgpu 30 3D backend in supermotion-3d"]
    H["PR 5 (SuperNSH/supermotion):<br/>bench/scenes/{webgpu,three3d}.tsx +<br/>CI parity/determinism/perf verification"]

    A --> D
    B --> D
    C --> D
    D --> E
    E --> F
    E --> G
    F --> H
    G --> H
```

### 7.2 Verification Matrix & New Benchmarks

1. **Workspace & Lint Gates (All 3 Repos):**
   - `SuperNSH/skia`: `cargo test`, `cargo clippy --all-targets -- -D warnings`, platform checks on macOS (`examples/demo`), Linux (`GLArea` gallery), iOS/Android/Windows cross-check; `examples/parity/parity.test.tsx`.
   - `SuperNSH/webgpu`: `cargo test` (with and without `--no-default-features`), `cargo clippy --all-targets -- -D warnings`, `cargo clippy --no-default-features -- -D warnings`.
   - `SuperNSH/supermotion`: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo +nightly fmt --all -- --check`.
2. **Determinism & Visual Parity Verification (`supermotion`):**
   - Every existing benchmark scene (`simple`, `kinetic`, `hold`, `blur16`, `4k`) + new scenes:
     - `--renderer cpu --concurrency 1 --frame-hashes cpu1.txt` == `--renderer cpu --concurrency 4 --frame-hashes cpu4.txt` (exact `blake3` byte match).
     - `--renderer gpu --concurrency 1 --frame-hashes gpu1.txt` == `--renderer gpu --concurrency 4 --frame-hashes gpu4.txt` (exact `blake3` byte match on same hardware).
     - Two independent `--renderer gpu` runs produce identical `blake3` hashes and identical `ffmpeg -f framemd5` decoded video streams.
     - `supermotion diff gpu.mp4 cpu.mp4` enforces **PSNR ≥ 40 dB** and **SSIM ≥ 0.995** across all scenes (`ROADMAP-v2.md:54`).
     - Zero-copy `AppleEncoder` verification: `ffprobe` confirms `h264` / `hevc` / `hevc-alpha`, `bt709` color primaries/transfer/matrix, exact frame count & duration, and visual diff vs `--encoder ffmpeg` passes `PSNR ≥ 38 dB`.
3. **New Benchmark Scenes (`bench/scenes/` & `bench/run.py`):**
   - `bench/scenes/webgpu.tsx`: 1920×1080, 150 frames @ 30fps rendering an instanced WGSL compute/render particle + procedural shader `<Canvas>` from `nsh-webgpu` composited under kinetic `<Text>` overlays. Target: **120+ FPS**.
   - `bench/scenes/three3d.tsx`: 1920×1080, 120 frames @ 30fps rendering `<Scene3D>` with PBR glTF mesh, directional PCF shadow map, MSAA 4×, and extruded `<Text3D>`. Target: **100+ FPS** (up from ~50 FPS CPU).
   - Extend `bench/run.py` with `--renderer auto|cpu|gpu` flag so CI and local M3 Max runs report side-by-side CPU vs GPU wall time, FPS, `--encoder null` ceiling, max RSS, and determinism status.

### 7.3 Risk Matrix & Mitigations

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| **`nsh-gpu 0.9.0` pins `wgpu 29`, blocking single-device sharing** | High (if `SuperNSH/nsh` release lags) | Medium | Use Option 2 (`wgpu29` alias scoped strictly inside `nsh-render/src/gpu_view.rs`) as a non-blocking bridge until `nsh-gpu` bumps to `wgpu 30`, while keeping `gpu.rs`, `nsh-webgpu`, and `supermotion-3d` on `wgpu 30`. |
| **Linux HarfBuzz / libwebp symbol collision with `skia-safe` prebuilts** | High on Linux | High (crash at text layout) | Depend on `nsh-skia-safe =0.158.0` (which runs `vendor/skia-bindings/build_support/private_symbols.rs`) instead of raw crates.io `skia-safe` on Linux (`skia/docs/architecture.md:23`). |
| **Windows `wgpu` DX12 vs Skia Ganesh Vulkan interop mismatch** | Medium | Medium | Prefer Vulkan adapter in `SharedGpuContext` when `--renderer gpu` is requested on Windows; fall back cleanly to `DX12` shared NT `HANDLE` → `VK_KHR_external_memory_win32`, or CPU raster with `--renderer auto`. |
| **`CAMetalLayer.nextDrawable` or `IOSurface` lifetime hazard during `AVAssetWriter` async encode** | Medium | High (corrupted frame / use-after-free) | Wait on Metal command buffer completion before calling `appendPixelBuffer_withPresentationTime` (`AVAssetWriter` retains the `CVPixelBuffer` and its `IOSurface` until encoding finishes), and only recycle via `CVPixelBufferPool`. |
| **`wgpu 30` headless Linux CI runner lacks GPU adapter** | High in container CI | Low (if handled) | `--renderer auto` probes `SharedGpuContext::available()` once and cleanly selects `--renderer cpu` when no hardware adapter exists; unit tests for `wgpu` / `gpu_lane` run under macOS/Vulkan CI legs or Mesa `llvmpipe` (`WGPU_ADAPTER_NAME=llvmpipe`). |
| **`nsh-skia` `Node::props` / `Value::from_js` refactor breaks JS edge cases** | Low | Medium | Keep `PropKey::Custom(Arc<str>)` fallback for unknown props and validate against existing `examples/parity/parity.test.tsx` + `examples/tsx-app/skia.test.tsx`. |

### 7.4 Parallel Worker Breakdown (File-Disjoint Workstreams)

Each workstream owns disjoint files and can be dispatched immediately to parallel coding agents:

| Stream | Repo | Target Files | Model Tier | Summary of Work | Dependencies |
|---|---|---|---|---|---|
| **WS-A1: `nsh-webgpu` `wgpu 30` & Headless Gating** | `SuperNSH/webgpu` | `Cargo.toml`, `src/instance.rs`, `src/api/{render_pipeline.rs,render_pass_encoder.rs,buffer.rs,limits.rs,features.rs,canvas_context.rs}`, `src/surface/{mod.rs,entries.rs}` | Pro | Upgrade `wgpu` 29→30 (remove `parking_lot`, remove `VertexSlots`, fix `MapMode::Write`, update `limits!` & `features.rs`), add `default = ["surfaces"]` feature gating. | None |
| **WS-A2: `nsh-webgpu` Zero-Overhead Registry, Parsing & Readback** | `SuperNSH/webgpu` | `src/registry.rs`, `src/convert.rs`, `src/pump.rs`, `src/api/{device.rs,queue.rs,command_encoder.rs,bind_group.rs,texture_view.rs}`, `src/surface/offscreen.rs`, `tsx/Offscreen.ts` | Pro | Replace `Mutex<BTreeMap<Id, Box<dyn Any>>>` with typed generational slabs; direct `JsonValue` visitors; pool staging & dummy vertex buffers; stop idle `pump` registrations & per-frame `thread::spawn`; direct typed-array `Offscreen.ts`. | After WS-A1 (or coordinate on `render_pass_encoder.rs`) |
| **WS-A3: `nsh-webgpu` Rust HAL Interop & Linux DMA-BUF** | `SuperNSH/webgpu` | `src/interop.rs` (new), `src/lib.rs`, `src/surface/linux.rs` | Pro | Expose `register_external_device`, `device_info`, `texture_handle`, `import_iosurface`, `import_dmabuf`, `import_dx12_shared_handle`; upgrade Linux GTK4 `<Canvas>` to `gdk::DmabufTextureBuilder`. | After WS-A1 |
| **WS-B1: `nsh-skia` Platform GPU Views (macOS/Linux/iOS/Android/Win)** | `SuperNSH/skia` | `Cargo.toml`, `src/view/{mod.rs,macos.rs,linux.rs,apple.rs,ios.rs,android.rs,windows.rs}` | Pro | Fix Linux `dlopen` leak & `context.reset` / surface rebuild; macOS `framebufferOnly(true)`, merged CB, occlusion stall fix, surface cache; add iOS/Android/Windows GPU views & set `has_gpu_view() = true`. | None |
| **WS-B2: `nsh-skia` Hot-Path FFI/Scene Optimization & GPU Interop** | `SuperNSH/skia` | `tsx/Canvas.tsx`, `src/scene.rs`, `src/value.rs`, `src/animated.rs`, `src/objects.rs`, `src/canvas.rs` | Pro / Flash | Remove GPU `frame` signal churn; single-pass `snapshot_rect`; `PropKey` map + `zIndex` fast path; fast `value::instance` dispatch; zero-copy `animated.rs` + pooled `uniform_data`; expose `MakeFromGPUTexture` / `MakeOffscreen` GPU / `Skottie`. | None (disjoint from `src/view/`) |
| **WS-C1: `supermotion` Crate & `wgpu 30` / `skia 0.158` Alignment** | `SuperNSH/supermotion` | `Cargo.toml`, `crates/nsh-render/Cargo.toml`, `crates/nsh-render/src/{gpu.rs,gpu_view.rs,gpu_context.rs}` | Pro | Align `wgpu 30`, `nsh-skia-safe 0.158`, `nsh-webgpu` (`default-features = false`), coordinate `nsh-gpu`, build `SharedGpuContext` (single Metal/Vulkan device). | After WS-A1, WS-B1 |
| **WS-C2: `supermotion` Ganesh GPU Painter & `blur16` GPU Accumulation** | `SuperNSH/supermotion` | `crates/nsh-render/src/{painter.rs,gpu_lane.rs,lib.rs}`, `crates/supermotion/src/{cli.rs,render.rs}` | Pro | Implement `--renderer cpu|gpu|auto`, `GpuPainter` with GPU `render_target`s, GPU `prefix_cache`, GPU `ShaderBackdrop`, GPU `RGBA16F` sub-frame motion-blur accumulation, and `GpuImageCache`. | After WS-C1 |
| **WS-C3: `supermotion` Zero-Copy macOS `CVPixelBuffer` → `AVAssetWriter`** | `SuperNSH/supermotion` | `crates/nsh-media/src/{apple.rs,frame.rs,encoder.rs,lib.rs}` | Pro | Add `kCVPixelBufferMetalCompatibilityKey`, `FrameBacking::ApplePixelBuffer`, `CVPixelBufferPool` checkout + `IOSurface`→`MTLTexture` wrapper, zero-copy `appendPixelBuffer_withPresentationTime`, held-frame refcount reuse. | After WS-C1 |
| **WS-C4: `supermotion` Headless `nsh-webgpu` `<Canvas>`** | `SuperNSH/supermotion` | `crates/nsh-scene/src/{tree.rs,display.rs}`, `crates/supermotion/src/{webgpu_views.rs,bundle.rs,render.rs}` | Flash / Pro | Recognize `webgpu.canvas` in `nsh-scene`, wire `nsh-webgpu` into `Stepper::step`, resolve presented textures synchronously (zero-copy in GPU mode, `read_texture_into` in CPU mode). | After WS-A3, WS-C1 |
| **WS-C5: `supermotion-3d` `wgpu 30` PBR + Shadow Backend** | `SuperNSH/supermotion` | `crates/supermotion-3d/Cargo.toml`, `crates/supermotion-3d/src/{lib.rs,render.rs,gpu/*}`, `crates/supermotion/src/three.rs` | Pro | Implement `wgpu 30` PBR + PCF shadows + MSAA `1|2|4` + ACES tone-map backend in `supermotion-3d` and wire zero-copy `wgpu::Texture` into `ThreeScenes` / Skia Ganesh. | After WS-C1 |
| **WS-D: Benchmarks, Determinism & Parity Verification** | `SuperNSH/supermotion` | `bench/run.py`, `bench/scenes/{webgpu.tsx,three3d.tsx}`, `crates/supermotion/tests/*` | Flash | Add `webgpu.tsx` and `three3d.tsx` scenes, `--renderer` support in `bench/run.py`, run full M3 Max benchmarks, verify `1T == NT` `blake3` determinism & `PSNR ≥ 40 dB` / `SSIM ≥ 0.995` parity. | After WS-C2..C5 |
