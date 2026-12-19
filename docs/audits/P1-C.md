VERDICT: CHANGES NEEDED

# P1-C audit — crates/nsh-render (Skia text engine + painter)

Read-only audit on 2026-12-10, 00:57–01:30 PKT. Scope: `crates/nsh-render` (src, fonts, Cargo.toml),
`docs/progress/P1-C.md`, `docs/evidence/render-basic.png`. `master` has no commits and every file is
untracked, so "changed" means the working tree. The nsh-render sources were last written 00:42–00:59, before
I read them; sha256 prefixes are at the end. Other agents were still editing sibling crates while I ran
(supermotion's driver suite grew from 13 to 15 tests between my first and last workspace run), so the
workspace numbers are a snapshot; the scoped nsh-render gates are the ones this task is about.

## Gates

| command | result |
|---|---|
| `cargo fmt --all -- --check` | exit 0, no output |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0; one Cargo manifest warning: `unused workspace dependency nsh-testing` (root `Cargo.toml:18`, the staged dependency P1-A noted; it is a cargo warning, not a rustc lint, so `-D warnings` does not fail) |
| `cargo test --workspace` | exit 0: nsh-media 34 unit + 12 integration, supermotion 2 unit + 15 integration, nsh-render 1 unit + 8 painter + 4 text_engine, nsh-scene 20 unit, 0 doctests — **96 passed, 0 failed** (the 01:01 run had supermotion 13, i.e. 94 passed) |
| `cargo fmt -p nsh-render -- --check` | exit 0 |
| `cargo clippy -p nsh-render --all-targets -- -D warnings` | exit 0 (same cargo manifest warning) |
| `cargo test -p nsh-render` | exit 0: 13 passed, 0 failed |
| `cargo doc -p nsh-render --no-deps` | exit 0, no rustdoc warnings |

Toolchain: rustc/cargo 1.100.1 (the 1.97 MSRV is not machine-checked, same as P1-A). `skia-safe` resolves
to 0.157.0. `/Users/hmziq/frameworks/nsh` `git status --short` is empty (HEAD `340f32387`),
`/Users/hmziq/nsh/skia` is empty too. Nothing outside this repo changed (the probe crate and logs live
under `/private/tmp/.../audit-P1-C/`); inside it, the only writes are this report, `target/` and the
evidence PNG that the test regenerates.

Evidence:

- `docs/evidence/render-basic.png` is 320×240 and shows exactly what P1-C.md says: `#121216` background,
  red rectangle, green rounded rectangle with a 4 px white inside border, red→blue gradient, light rounded
  card with a shadow, mid-gray 50 % square, white "Hello, motion" in Inter, magenta rounded image square.
  It is overwritten by `writes_the_evidence_still` on every `cargo test`; two runs produced the same
  sha256 (`5a8a816b…`), so the gate runs did not change its content. It is a reproducible demo rather
  than a pinned fixture.
- Fonts: `Inter-Regular.ttf`, `Inter-SemiBold.ttf`, `Inter-Bold.ttf` are Inter 4.001 (the 4.1 release's
  version string), `include_bytes!`-ed; `Inter-OFL.txt` is the full SIL OFL 1.1 (Copyright 2016 The Inter
  Project Authors); `NOTICE.md` names the three files, Inter 4.1 and the license. The provider registers
  all three under `"Inter"` so the SemiBold name-table family ("Inter SemiBold") does not break weight 600.

## Findings

1. **major** — `crates/nsh-render/src/painter.rs:571-582`: the radial gradient's local matrix is the wrong
   direction, so every radial gradient paints its last stop. Skia's shader local matrix maps the shader's
   unit space into canvas space; the code passes device→unit (`1/rx, -cx/rx`), which puts the unit circle at
   `(-cx/rx, -cy/ry)`, off-canvas. Reproduced through `Painter::paint` with a 400×240 list and a 20,20→180,140
   fill, `RadialGradient { center: (100, 80), radius_x: 60, radius_y: 40, red→blue }`: every sample —
   centre, (150,80), (50,80), (100,45), (25,25) — is `[0, 0, 255, 255]`. Passing
   `SkMatrix::new_all(rx, 0, cx, 0, ry, cy, 0, 0, 1)` gives centre `[251,0,4]`, right `[40,0,215]`,
   left `[45,0,210]`, top `[35,0,220]` (measured with a direct skia-safe probe for the inverse matrix).
   Fix: invert the matrix (unit→device), and add a test that samples the centre and an edge of a radial
   fill (the gradient tests cover only the linear kind).

2. **major** — `crates/nsh-render/src/painter.rs:591-597`: conic-gradient angles are passed in radians to
   `shaders::sweep_gradient`, whose start/end are **degrees**. skia-safe documents "draws between 0 and 360
   degrees" (`skia-safe-0.157.0/src/effects/gradient.rs:285-299`), and NSH's own Skia host passes
   `(0.0, 360.0)` (`/Users/hmziq/nsh/skia/src/scene.rs:577`). A full turn here becomes a ~6.28° wedge, so
   everything outside it clamps to the last stop. Reproduced with a red→blue conic at (200,120), start 0:
   up, down and left are `[0,0,255]`, right is `[172,0,83]`. The same sweep built with degrees
   `(-90, 270)` gives right `[191,0,64]`, down `[128,0,127]`, left `[64,0,191]` — the expected 25/50/75 %.
   Fix: `let start = (gradient.start_angle - FRAC_PI_2).to_degrees(); (start, start + 360.0)`; add a
   quadrant test (sample away from the seam at start/end).

3. **major** — `crates/nsh-render/src/text.rs:130-140` with `crates/nsh-render/src/painter.rs:202-224`:
   `no_wrap` text with center/right alignment (or `Auto` in an RTL block) is typeset and drawn at the 1e7
   "natural" width, so SkParagraph aligns the line inside 10,000,000 pt rather than the item's box. The
   painter only translates to `origin`, so the glyphs land outside any normal frame, and
   `SkiaTextLayout::lines()[0].x` (which the core reports as `onTextLayout` x) is wrong too.
   Reproduced with a 300 pt box at (20,40) and 24 pt "CENTER" in a 400×240 frame: Left → ink x 21..114;
   Center → no ink; Right → no ink; "RTL" with `rtl = true`, `Auto` → no ink. Wrapped centre/right/RTL draw
   in place (ink 123..216 / 248..318 / 277..319). The engine reports `wrap=10000000, line0.x=4999952.5`
   (centre) and `9999905.0` (right and RTL Auto); left reports 0. `whitespace-nowrap` / `text-nowrap` sets
   `no_wrap` (nsh-core `tailwind/utilities.rs:1987`), and alignment is independent, so this is reachable
   from real apps (a centered nowrap heading is enough). Fix: for `no_wrap`, typeset with `Start` alignment
   (keeping the 1e7 layout width so lines cannot wrap), have `layout()` subtract the alignment offset from
   each reported line x, and have the painter translate by `(box_points - text_width) * f` where `f` is
   0 for left/start-LTR, 0.5 for center, 1 for right/start-RTL. Add a layout-line test and a painted-ink
   test for centre and RTL nowrap.

4. **major** — `crates/nsh-render/src/text.rs:493-503`: the paragraph strut's height is never enabled.
   Skia reads `StrutStyle::height` only under `fHeightOverride` (`skia-bindings-0.157.0/skia/modules/
   skparagraph/src/ParagraphImpl.cpp:726`), and `strut_style` sets only `set_height`. The core sends
   `paragraph_strut` for **every mounted text** (nsh-core `core/mod.rs:12114`, asserted in its
   `tests.rs:47602`), so this is the normal path: the strut's natural metrics, not its line height, decide
   line spacing. Reproduced through `SkiaTextEngine`: 20 pt text, three lines, `line_height = 16`,
   `paragraph_strut = Some(root)` measures 72 pt with lines at y 6.37, 30.37 and 54.37 and a reported line
   height of 16; without the strut the same text is 48 pt at y 0, 16, 32, and the same Skia paragraph with
   `set_height_override(true)` is 48 pt with 16 pt lines. So a line height below the font's natural 24.2 pt
   (`line-height: 1` at 20 pt is 20 pt) leaves dead space between lines and a block 50 % taller than CSS;
   a nested span whose own line height is below the root's is overridden the same way (root 20/40 with a
   10 pt/10 span on its own line measures 64 pt instead of 80). Fix: `style.set_height_override(true)` when
   a height is set; test a compact line height and a nested span with its own line height.

5. **minor** — `crates/nsh-render/src/painter.rs:218-220`: the text opacity layer is bounded by the item's
   layout box, and `saveLayer` bounds clip ink that falls outside them. Reproduced: ten 24 pt lines in a
   120×40 box at opacity 1 paint to y=208; at opacity 0.5 the ink stops at y=79 (the box bottom). A text
   shadow offset below the box loses the same outer band at 0.5. Currently latent: nsh-scene always emits
   `TextItem.opacity = 1.0` (`crates/nsh-scene/src/tree.rs:395`) and handles node opacity with an
   unbounded `SaveLayerAlpha`; but the painter's public `DisplayItem::Text` contract carries the field.
   Fix: `save_layer_alpha_f(None, opacity)` (as `SaveLayerAlpha` already does) or expand the bounds by the
   shadow extent; test an overflowing/clipped text at 0.5.

6. **minor** — `crates/nsh-render/src/painter.rs:318-327`: images without in-memory bytes are read with
   `std::fs::read(key)`, but the scene's key is `ImageSource.uri` and the documented bundled form is
   `asset:/…` (nsh-core `ops.rs:1590-1594`), which is not a filesystem path. Any bundled image therefore
   fails `preload` (the driver's ready gate) and is skipped; `file://` and `http(s)` keys cannot work
   either (a `blob:` works only while its bytes are in `data`). The claim in
   `docs/progress/P1-C.md:67-68` ("reads the key as a file path") holds only for a bare path, and no test
   loads an image from disk at all. Fix: give `Painter` a resolver/asset root (e.g. `with_asset_root` or a
   bytes callback) fed from `Bundle::asset_root`, or have the driver inline bytes and document that
   requirement on `ImageItem`/`preload`; add one path-loading test.

7. **minor** — `crates/nsh-render/src/text.rs:420-500` (and `RunStyle::from_resolved`, `text.rs:293`):
   three drawing-only `ResolvedTextStyle` fields are silently dropped — `background` (a nested `<Text>`'s
   `backgroundColor`, nsh-core `text.rs:62,77`), `underline_offset` (nsh-core `text.rs:52`) and
   `font_smoothing` (nsh-core `text.rs:60`). SkParagraph has no span background, so a nested text
   background is a no-op (the core's `BackgroundBox::join` exists for the platform to draw these). P1-C.md's approximation list mentions attachments but none of these. Fix:
   draw line boxes with `Paragraph::get_rects_for_range` (or the core's `BackgroundBox::join`) before the
   glyphs and map the decoration offset, or list all three as v1 gaps; add a test if implemented.

8. **minor** — `crates/nsh-render/src/painter.rs:604-606` and `531-540`/`176-186`: two gradient
   edge cases and a counter semantic. `last_stop` filters out a fully transparent last stop, so a
   zero-length linear or zero-radius radial gradient whose last stop is transparent paints an earlier
   colour, where CSS paints nothing (the `?` on an empty stop list already handles the empty case).
   Separately, a transparent solid fill makes `fill_paint` return `None` and increments `skipped`, but
   `skipped()` is documented as "undecodable images and empty gradients" (`painter.rs:73`), so a driver
   that treats `skipped > 0` as a frame error would fail on a harmless no-op. Fix: return the last stop
   unconditionally; skip transparent solid fills without counting them (or document them).

9. **minor** — `crates/nsh-render/src/painter.rs:96` and `113-118`: `width as usize * height as usize * 4`
   is unchecked, so an absurd (but finite) list size panics on overflow in debug builds before the
   `FrameSize` check; and a failed `read_pixels` is reported as `RenderError::Surface`, whose Display says
   "cannot create a WxH raster surface" (`error.rs:59`) when the surface was created and the readback
   failed. Both are theoretical for video-sized frames. Fix: `checked_mul` into `FrameSize`/an explicit
   error, and a distinct readback message or variant.

10. **minor** — dead surface: `crates/nsh-render/Cargo.toml:21` lists `tempfile` as a dev-dependency but no
    nsh-render test uses it; `SkiaTextLayout::box_size`/`text_width`/`exceeded_max_lines`
    (`text.rs:369-395`) have no caller in the workspace, and `layout_hash` is called only by a test. The repo
    rule is "dead code is deleted", so remove `tempfile` and the unused accessors (or use the hash in the
    display-list digest; note the scene deliberately hashes text content, not the layout payload).

11. **minor** — missing coverage that let findings 1–5 through: `tests/painter.rs` exercises solid and linear
    fills only, plus one rrect, one shadow, one image fit and text. There is no test for radial/conic fills,
    inset shadows, `SaveLayerBlur`, dashed/dotted/non-uniform borders, image Center/ScaleDown/object-position,
    text shadow, line height/strut, nowrap/alignment/max_lines, `register_font`, `FrameSize`/`Surface`
    errors, or a size change between frames. Fix: add one radial sample, one conic quadrant sample, a
    line-height/nested-strut measurement, a nowrap-centre ink test and a shadow-at-0.5 test; the rest can
    follow.

12. **minor** — `docs/progress/P1-C.md:55-57,66-68` claims that are not true as written: "radial (elliptical
    via a local matrix)" and "conic (CSS angle = Skia sweep start − π/2)" describe the intent but not what
    the code does (findings 1 and 2); "reads the key as a file path when the core had no bytes" overstates
    the URI support (finding 6); "an alpha layer for opacity" omits the clipping bounds (finding 5); and the
    approximations list omits text backgrounds/underline offset/smoothing (finding 7). The "every
    DisplayItem is implemented" statement is true. Fix: after the code fixes, restate only what the verified
    output shows and add the missing approximations.

## Verified working (checked independently, not findings)

- **Text engine contract**: `measure` and `layout` both go through the same `build_paragraph`; the painter
  rebuilds the same spec from `AttributedText` and lays it out at the payload's `wrap_width`, so measure,
  layout payload and painted glyphs agree. For 32 widths from 40 to 254 pt, laying out at the measured width
  produced the same line count and height as laying out at the requested width, so `breaks_lines_greedily`
  holds (worst difference 0). `no_wrap` measures/returns the natural width; `no_wrap` + left aligns at 0.
- **Line height mapping, without a strut**: fixed `line_height` works (20 pt font, 30 pt line → 30 pt
  lines; 10 pt → 10 pt compressed lines; multiple 2.0 → 40 pt), and 0 pt leaves the natural 24.2 pt.
  `line_height_multiple` follows the core's resolution. With the strut the core always sends, compact
  line heights are wrong (finding 4).
- **max_lines/ellipsis**: max_lines 1 + Tail draws the "…" (ink to x=118 in a 120 pt box), Clip stops at
  x=96 with no ellipsis, one line only; Head/Middle degrade to tail as documented.
- **Alignment**: Center, Right and RTL-Auto land where the box says when the text wraps (ink 123..216 /
  248..318 / 277..319 in a 20..320 box), and nowrap Left starts at the box's left (21..114); RTL uses
  the correct paragraph direction. Only nowrap with a non-left alignment is broken (finding 3).
- **Painter geometry**: solid/rrect fills, uniform and four-side borders, dashed/dotted strokes, outer
  and inset shadows, 50 % layers, image Cover/Contain fitting, tint (SrcIn) and rounded clips with
  anti-aliasing are pixel-verified by the suite and my probes; image Stretch/Center/ScaleDown, object-
  position and blur (sigma) were reviewed against the display-list contract, and only CENTER is exercised.
  Transform replay matches the scene by construction: affine terms are handed to `SkMatrix::new_all` in its
  own order, and the non-affine path transposes the row-vector matrix with `M44::col_major`, which is right
  for Skia's column-vector matrix.
- **Save/restore balance**: every early return happens before a save; `draw_text`, `draw_image`,
  `stroke_rrect` and `draw_inset_shadow` restore exactly what they save; `SaveLayerAlpha` at alpha 1
  degenerates to a plain save so the list's `Restore` still balances.
- **Determinism**: no `HashMap` iteration affects draw order; the paragraph cache key covers spec + wrap +
  colour override, the mask key covers size/radii/sigma (pad is derived from sigma), the image key covers
  bytes by URI; the SkParagraph cache is off; two painters on two threads and a repainted painter produce
  byte-identical frames (tests). No threads, channels or ffmpeg in this crate, so no shutdown/deadlock
  surface.
- **Text engine details**: spans are converted to UTF-16 runs with gaps defaulted, out-of-range/overlapping
  spans clamp without panicking; `utf16_slice` handles surrogate pairs; Skia line indices are UTF-16 and
  line text/start/end round-trip (`"😀\nab😀cd"` → `(0,2)` and `(3,9)`); font weight/italic/features/
  locale/decoration/shadow are mapped; `draws_colors_from_text() == false` matches the baked-run design;
  `register_font` rebuilds the collection and clears the painter's paragraph cache.
- **Images**: decode failures are typed `ERR_RENDER_IMAGE_DECODE`, remembered, reported by `preload` and
  skipped by `paint` with `skipped` raised; a wrong frame length is `ERR_RENDER_FRAME_SIZE`; the
  paragraph/image/mask caches are bounded (they clear rather than leak; the failed-image table is not
  bounded but only grows with distinct failing keys).
- **Fonts/license** and the evidence still are as described above.

## Notes

- **No emoji/CJK/Arabic fallback**: the collection has only the three Inter faces (system fonts off by
  design), so any codepoint outside Inter — emoji, CJK, Arabic — paints .notdef boxes. This is the price of
  host-independent determinism, but it is worth stating in P1-C.md/README before users hit it.
- **Attachments** (U+FFFC placeholders) are shaped as missing glyphs, not skipped, because the core leaves
  the placeholder in the string; that is more visible than "not placed".
- `ImageItem.natural_size` is optional; when it is `None` the painter uses the decoded bitmap's pixel size
  as device pixels (`painter.rs:267`). At the pixel ratio the driver should use for video (1.0) that is
  right; at a fractional ratio the scene must always fill `natural_size` or Center/ScaleDown images draw at
  the wrong physical size. Worth pinning in the `ImageItem` docs.
- `Painter::paint` keeps the surface between frames but relies on the display list's save/restore being
  balanced; an unbalanced external list leaks canvas state into the next frame. The scene always balances,
  so this is only a caller contract; documenting it on `paint` would close it.
- The only unverified toolchain claim is MSRV 1.97 (1.100.1 is installed), same as P1-A.
- The skipped/error wording nits (findings 8 and 9) are cheap to fix while the gradient and text fixes are
  being made.

## Audited bytes (sha256 prefix)

`Cargo.toml 8545597696c715b4`, `src/error.rs f9830d35dd7a4033`, `src/fonts.rs 6dedd218d741fa92`,
`src/hash.rs 8e519a677bfba702`, `src/lib.rs 12c309278b46a596`, `src/painter.rs b221166c71965ee8`,
`src/text.rs f2e2dde46a5345a0`, `tests/painter.rs becfcda42dc0a7f7`, `tests/text_engine.rs e7eae9ada0db08aa`,
`docs/progress/P1-C.md ab4fb7b85915519e`, `docs/evidence/render-basic.png 5a8a816b477a1bf0`.
