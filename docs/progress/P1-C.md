# P1-C — crates/nsh-render (Skia text engine + painter)

Status: **done**. Date: 2026-12-10. Crate: `crates/nsh-render`. Not committed.

## What was built

### SkiaTextEngine (`src/text.rs`, `src/fonts.rs`)

`SkiaTextEngine` implements `nsh_core::TextEngine` with SkParagraph:

- One `TypefaceFontProvider` per engine holding the bundled Inter 4.1 faces (Regular 400,
  SemiBold 600, Bold 700, `include_bytes!` from `crates/nsh-render/fonts/`), set as the
  `FontCollection`'s only manager with default family `"Inter"`. System fonts are off.
  `FontCollection::disable_font_fallback` is **not** called (G2 gotcha: it hides every face).
- SkParagraph's paragraph cache is turned off; `SkiaPrepared` caches the last measure width
  instead, so a measure at a repeated width is one comparison.
- `measure` lays the paragraph out at the max width (or a 1e7 pt natural width when no max),
  returns `min(max_intrinsic_width, max_width) × height`. `no_wrap` lays out at natural width
  and returns the natural width. `breaks_lines_greedily() == true` (SkParagraph wraps greedily).
- `layout` lays out at the box width and returns `SkiaTextLayout` in a `nsh_core::TextLayout`:
  the wrap width, paragraph width/height, first baseline and `TextLine`s. It is `Send + Sync`;
  the painter downcasts it.
- `first_baseline` and `lines()` are implemented; `draws_colors_from_text() == false` (colors are
  baked into the runs, which is how the core hands hidden runs transparent colors).
- `register_font` registers an extra face with the provider and rebuilds the collection.
- Style mapping: `ResolvedTextStyle` color/font_size/weight/italic/family/letter_spacing
  (CSS spec spacing)/line_height or line_height_multiple/decoration (type, style, color,
  thickness)/`fontVariant` + `fontFeatureSettings` (via `effective()`)/shadow (CSS radius → sigma
  = radius/2); `AttributedText` align, max_lines, ellipsize, no_wrap, writing direction, locale,
  paragraph strut. Italic uses Skia's synthetic slant because the bundle has no italic face.

### Painter (`src/painter.rs`, `src/error.rs`)

```rust
pub struct Painter;                       // one per thread
Painter::new()
Painter::set_asset_root(Option<PathBuf>)
Painter::preload(&DisplayList) -> Vec<RenderError>
Painter::paint(&DisplayList, &mut [u8]) -> Result<(), RenderError>   // straight RGBA8
Painter::skipped() -> usize
Painter::register_font(&[u8]) -> Result<(), String>
```

- Owns a CPU raster surface (N32 premul), a FontCollection over the same three Inter faces, a
  paragraph cache, decoded-image cache, blurred-shadow mask cache and failed-image table.
  `paint` clears to `list.background()`, replays the save/restore stack, and reads back
  `RGBA8888 / Unpremul` into the caller's buffer (`w*h*4`, surface size = `list.size()` rounded).
- Every `DisplayItem` is implemented:
  - transforms: `Translate`, `Concat` (affine fast path, `M44::col_major` for 3D);
  - clips: `ClipRect`, `ClipRRect` (anti-aliased; zero radii become a rect clip);
  - layers: `SaveLayerAlpha` (a plain save at alpha 1), `SaveLayerBlur` (layer paint with a
    Gaussian image filter);
  - fills: `FillRect`, `FillRRect` with solid, linear, radial (a unit shader circle mapped to
    the `radius_x` × `radius_y` ellipse by its local matrix) and conic (CSS radians from 12
    o'clock → Skia sweep degrees from 3 o'clock) gradients, non-decreasing stop offsets; a
    zero-length linear gradient or zero-radius radial gradient draws its last stop (CSS); a
    transparent solid fill draws nothing and is not a skip;
  - `StrokeRRect`: uniform borders as an inside stroke (rect inset by w/2, radii shrunk), dashed
    and dotted via `DashPathEffect`; non-uniform sides as four fills clipped to the border band
    (outer rrect minus the inner rect), which splits corners by draw order;
  - `BoxShadow`: outer shadows rasterize once per (size, radii, sigma) into a white-coverage
    mask Image (cached), tinted per draw with a `SrcIn` color filter; inset shadows draw a
    blurred even-odd path (box minus the offset/spread hole) clipped to the box;
  - `Text`: rebuilds the paragraph from `AttributedText` (same spec the engine measured), lays it
    out at `SkiaTextLayout::wrap_width`, draws at `origin` scaled by `scale`, supports a whole-block
    color override and an unbounded alpha layer for opacity, fills nested-span backgrounds from
    `Paragraph::get_rects_for_range` before the glyphs, and positions `no_wrap` blocks by
    left/center/right (start/end for `auto` and RTL) in the item box; paragraphs are cached by
    (spec, wrap, color);
  - `Image`: decodes `ImageSource` bytes with `Image::from_encoded` (or resolves the key when the
    core had no bytes: `asset:/…` and relative keys under `set_asset_root`, `file://` URIs and
    absolute paths as paths; http(s) and other schemes are a typed error), caches by key, fits
    Cover/Contain/Stretch/Center/ScaleDown, resolves `object-position`, clips to the box's radii,
    and applies opacity, tint (`SrcIn`), and blur.
- `preload` walks the list, decodes every image and returns one `RenderError` per undecodable
  image (`ERR_RENDER_IMAGE_DECODE`); failures are remembered so later frames do not retry them.
  `paint` still succeeds with broken images by skipping them and raising `skipped`.
- `paint` reports `ERR_RENDER_FRAME_SIZE` for a buffer of the wrong length, a distinct
  `ERR_RENDER_FRAME_TOO_LARGE` when the size cannot fit `usize` bytes, `ERR_RENDER_SURFACE` when
  Skia cannot create the surface and `ERR_RENDER_READBACK` when it cannot copy it out. All sizes
  are computed with checked 64-bit arithmetic.
- Unknown/undrawable items cannot occur: `DisplayItem` is exhaustive here and all arms draw.

## Decisions and approximations (documented, not hidden)

- **AttributedText, not the layout payload, is the painter's typesetting input.** The scene passes
  both; the painter rebuilds the paragraph from the same `AttributedText` the engine measured and
  takes only the wrap width (and, for no-wrap alignment, the text width) from `SkiaTextLayout`.
  Measurement and painting therefore run the same `build_paragraph` code over identical style
  values.
- **Ellipsis**: SkParagraph truncates at the tail; `Head` and `Middle` degrade to tail, `Clip`
  draws no ellipsis. MAX lines only apply when `max_lines > 0`.
- **Attachments** (inline views/images inside text) are not placed: they would need placeholder
  runs; `attachments()`/`hit_test()`/`caret_rect()`/`range_rects()` keep the core defaults (empty).
  `text-indent` from `TextOptions` is ignored (SkParagraph has no first-line indent primitive).
- **`underline_offset` and `font_smoothing`** are v1 gaps: SkParagraph's `TextStyle` has no
  underline-offset field (decoration type/style/color/thickness are mapped) and a raster surface has
  no per-run smoothing switch, so both stay at Skia's defaults.
- **Nested-text backgrounds** are drawn per run with `RectHeightStyle::Tight` plus the span's
  top/bottom padding and a uniform corner radius. Adjacent runs of one span paint as separate
  boxes (equal backgrounds may show a 1 px seam from anti-aliasing), and `box-decoration-break`
  is always `clone`.
- **`no_wrap` alignment** positions the whole text block in the item box; explicit newlines in a
  centered no-wrap block are not each centered individually (CSS would center each line).
- **No emoji, CJK or Arabic fallback**: the collection holds only the three Inter faces and system
  fonts are off by design, so codepoints outside Inter paint .notdef boxes. This is what buys
  host-independent determinism.
- **Line quality**: `cap_height`/`x_height` in `TextLine` are 0 (SkParagraph's line metrics do not
  expose them), so the core's fallback baseline estimation uses ascent/descent only.
- **Border corners** for non-uniform sides are split by draw order (top, right, bottom, left), not
  CSS miters; uniform borders are exact.
- **Dashed/dotted borders** apply to uniform borders only; non-uniform sides draw solid.
- **Text shadows** are added to every run rather than to the paragraph, matching how SkParagraph
  applies them; overlapping runs can darken a shadow.
- `Painter` is deliberately **not `Send`** (it owns Skia objects): create one inside each painter
  thread. `SkiaTextEngine` is likewise engine-thread local; create it on the thread that starts
  the `LocalEngine` (nsh-engine's threaded `Engine::start` closure is where it belongs).
- Output is straight (unpremultiplied) RGBA because that is what ffmpeg's rawvideo input expects
  (G2: 1.37 ms readback vs 0.12 ms premul, but premul would need an unpremultiply pass).

## Verification (commands actually run)

```
cargo test -p nsh-render
  unit:   2 passed  (UTF-16 slicing, one error code per variant)
  tests/text_engine.rs: 6 passed
    measure_grows_with_text_length
    wrapping_at_max_width_produces_more_lines
    two_engines_on_two_threads_measure_and_lay_out_identically
    layout_payload_is_send_and_sync
    nowrap_lines_report_box_relative_x
    paragraph_strut_keeps_the_root_line_height
  tests/painter.rs: 17 passed
    paints_expected_pixels
    text_color_override_and_opacity
    image_contain_letterboxes_and_tint_recolors
    two_painters_on_two_threads_are_bit_identical
    repainting_the_same_painter_is_bit_identical
    preload_reports_undecodable_images
    writes_the_evidence_still
    text_layout_payload_is_our_own
    radial_gradient_paints_its_center_and_edge
    conic_gradient_paints_a_full_turn
    nowrap_center_and_rtl_text_stay_inside_the_item
    text_opacity_layer_does_not_clip_overflowing_glyphs
    transparent_fills_and_closed_gradients_are_not_skipped
    frame_too_large_is_a_frame_size_error_not_an_overflow
    images_load_from_the_asset_root_and_file_uris
    nested_text_background_is_painted_behind_the_glyphs
    writes_the_gradients_evidence
  doc-tests: 0

cargo fmt -p nsh-render -- --check   -> clean
cargo clippy -p nsh-render --all-targets -- -D warnings
  -> clean (the only warning printed is cargo's "unused workspace dependency nsh-testing" for the
     root manifest, which this task is not allowed to edit; earlier runs were blocked by transient
     errors in sibling crates while they were mid-edit).
```

The pixel test asserts exact RGBA for the background, a solid fill, a rounded fill, a 4 px white
border, the image centre and its rounded clip; gradient direction, a darkened shadow pixel, a 50%
opacity layer (within ±3) and a bright text pixel are asserted by inequality. Two more tests cover
the all-run text color override plus text opacity (dimmed by the alpha layer) and image Contain
letterboxing with a SrcIn tint turning the magenta source red. Two painters on two separate threads
produce byte-identical 320×240 frames, as does repainting the same painter.

Evidence stills, written by tests through `nsh_media::write_png`:

- `docs/evidence/render-basic.png` (320×240): near-black background; a red rectangle; a green
  rounded rectangle with a crisp 4 px white inside border; a red-to-blue gradient rectangle; a light
  rounded card with a soft dark shadow beneath it; a 50%-opacity white square over the background
  (mid gray); white "Hello, motion" text in Inter; and a magenta rounded image square on the right,
  clipped to its 8 px corner radius. Glyph edges are clean, the border sits inside the shape, and
  the shadow is visible but not clipped.
- `docs/evidence/render-gradients.png` (480×240): an elliptical radial gradient centred in its rect
  (red core → magenta → blue edge), a full-turn conic gradient (red at 0/up, green at 25%, blue at
  50%, yellow at 75%) and a white centered `no_wrap` heading, all inside their boxes.

## Notes for the driver

- Ready gate: `Painter::preload(&list)` after the scene produces the first display list; an empty
  `Vec` means every image decoded.
- Asset root: call `painter.set_asset_root(Some(bundle.asset_root().to_path_buf()))` on the preload
  painter and on every worker painter before their first frame. Without it, `asset:/…` keys are
  reported as undecodable and relative keys resolve against the working directory.
- Frame buffer: `Vec<u8>` of `w*h*4` straight RGBA, then `nsh_media::Frame::new(size, vec)`.
- Give each worker its own `Painter::new()`; worker count never affects pixels.


## Fixes after audit (2026-12-10)

All twelve findings from `docs/audits/P1-C.md` are fixed or, for two fields Skia cannot map,
documented as v1 gaps. Every behavioural fix has a test; the nine tests for findings 1–8 were run
once against the pre-fix code and failed (the pixel/measurement assertions are below). The
frame-size test for finding 9 covers the 64-bit path, where the old arithmetic did not overflow.

1. **Radial direction (major).** The shader's local matrix now maps the unit circle into canvas
   space (`rx, 0, cx; 0, ry, cy`) instead of the inverse, so a 60×40 ellipse centred at (100,80)
   paints red at the centre, a blend at (130,80) and blue at (155,80); the pre-fix build painted
   the last stop everywhere.
2. **Conic angles (major).** `start_angle` (radians from 12 o'clock) is converted with
   `(a − π/2).to_degrees()` and the sweep spans 360°, so right/down/left sample 25/50/75 %; the
   pre-fix build drew a 6.28° wedge and clamped the rest.
3. **`no_wrap` alignment (major).** A no-wrap paragraph is typeset flush left at the 1e7 natural
   width, so `TextLine.x` is box-relative (0 before, 4 999 952.5 for centered), and the painter
   offsets the block by `(box − text_width) × (0 | 0.5 | 1)` for left/center/right (auto follows
   RTL). A centered and an RTL nowrap item now paint inside their 300 pt box, centered and
   right-aligned.
4. **Strut height (minor).** `StrutStyle::set_height_override(true)` is set with the height, so a
   20 pt/40 pt root with a 10 pt/10 pt nested span measures 80 pt with 40 pt baseline gaps; before,
   the nested line compressed the paragraph to 64 pt.
5. **Text opacity bounds (minor).** The opacity layer is unbounded, so overflow and a text shadow
   beyond the item box still paint at 0.5; the bounded layer stopped the ink at the box bottom.
6. **Image keys (minor).** `Painter::set_asset_root` resolves `asset:/…` and relative keys under
   the entry's root, `file://` URIs and absolute paths as paths; http(s), data:, blob: and other
   schemes without bytes are a typed `ERR_RENDER_IMAGE_DECODE` naming the reason. Tests load a PNG
   through `asset:`, a relative key and a `file://` URI, and assert the http(s) message.
7. **Text span fields (minor).** Nested `Text` backgrounds are painted from
   `Paragraph::get_rects_for_range` (tight line boxes plus the span's top/bottom padding, uniform
   radius) before the glyphs; a 40 pt green-background run paints >200 background pixels with the
   white glyphs on top. `underline_offset` and `font_smoothing` have no SkParagraph field and are
   listed above as v1 gaps.
8. **Gradient edges and skip semantics (minor).** `last_stop` returns the last stop even when it is
   transparent (a degenerate gradient with a transparent end paints nothing, as CSS), and a
   transparent solid fill returns before `skipped` is touched. A list of two transparent fills and
   one zero-length transparent-ended gradient paints nothing and leaves `skipped == 0` (was 3).
9. **Sizes and readback (minor).** Expected bytes use checked 64-bit arithmetic: the test's
   100 000² list returns `ERR_RENDER_FRAME_SIZE` with `expected: 40_000_000_000`; on a 32-bit
   target the same size yields the new `ERR_RENDER_FRAME_TOO_LARGE` instead of overflowing, and a
   failed readback is the new `ERR_RENDER_READBACK` instead of a misleading "cannot create a
   surface".
10. **Dead surface removed.** `tempfile` (no nsh-render test used it), `SkiaTextLayout::box_size`,
    `text_width()`, `exceeded_max_lines()`, `layout_hash()` and the fields only they read are
    gone. The determinism test hashes the line records itself.
11. **Coverage.** The new painter tests cover radial and conic sampling, nowrap center/RTL ink,
    overflow-at-0.5, transparent no-ops, the frame-size error, `asset:`/relative/`file://` loading,
    span backgrounds and the gradients still; the text tests cover nowrap line x and the strut.
12. **Claims corrected.** The radial/conic, image-key, text-opacity and approximation passages
    above now describe the verified behaviour, and the approximation list includes
    underline offset, font smoothing, background seams, per-line nowrap centering and the missing
    emoji/CJK/Arabic fallback.

Gates after the fixes: `cargo fmt -p nsh-render -- --check` clean,
`cargo clippy -p nsh-render --all-targets -- -D warnings` clean, `cargo test -p nsh-render`
25 passed (2 unit + 6 text_engine + 17 painter).
