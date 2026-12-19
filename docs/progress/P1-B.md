# P1-B — crates/nsh-scene (R1)

Status: **done**. Date: 2026-12-10. Not committed (orchestrator commits).

## What was built

### `crates/nsh-scene/src/display.rs` — the public display list

Painter-facing, `Send`, painter-agnostic, all coordinates `f32` **device pixels**.

- `DisplayList::new(Size, pixel_ratio, background: Rgba)`; `size()`, `pixel_ratio()`,
  `background()`, `set_background()`, `items() -> &[DisplayItem]`, `push()`, `len()`,
  `is_empty()`, `hash() -> [u8; 32]`.
- Value types: `Rgba { r,g,b,a }`, `Size`, `Point`, `Rect`, `Radii` (per corner), `Matrix`
  (`CATransform3D` row-major, row vectors), `Affine` (Skia `SkMatrix` term order), `GradientStop`,
  `LinearGradient`, `RadialGradient`, `ConicGradient`, `Paint`, `BorderStroke`, `Shadow`,
  `AxisOffset`/`AxisPosition`, `ImageFit`, `TextItem`, `ImageItem`.
- Items (`DisplayItem`): `Save`, `Restore`, `Translate`, `Concat(Matrix)`, `ClipRect`,
  `ClipRRect { rect, radii }`, `SaveLayerAlpha { alpha }`, `SaveLayerBlur { sigma }`,
  `FillRect`, `FillRRect`, `StrokeRRect`, `BoxShadow`, `Text`, `Image`.
- `Paint`: `Solid | Linear | Radial | Conic`. `BorderStroke` carries four widths and four colors
  (top, right, bottom, left), a style, `is_uniform()`/`is_empty()`; the scene emits one per visible
  border and a painter may fall back to a uniform stroke when `is_uniform()`.
- `Shadow`: box, radii, offset, CSS blur radius (twice the Gaussian sigma), spread, color, inset.
- `TextItem`: `origin` (top-left of the layout box), `size` (resolved layout size), `scale`
  (pixel ratio to draw at), `layout: nsh_core::TextLayout`, `text: Arc<AttributedText>`,
  `color: Option<Rgba>` override, `opacity`.
- `ImageItem`: box `rect`, `radii`, `key: Arc<str>` (URI/cache key), `data: Option<Arc<[u8]>>`
  (encoded bytes when the core had them), `fit`, `natural_size`, `position_x/y`, `opacity`,
  `tint`, `blur` (sigma).
- `DisplayItem::Concat` carries the 4x4 matrix; `Matrix::affine()` returns the 2D mapping in Skia's
  `Matrix::new_all` parameter order, or `None` for depth/perspective (a painter can use
  `M44::col_major(&matrix.0)`).

Coordinates and stack semantics are documented at the top of `display.rs`: the scene emits each
node as `Save`, `Translate`/`Concat(local -> parent)`, optional clips/layers, the node's own
paint, its children, then `Restore`s. A painter only has to apply the items it sees; it never has
to accumulate transforms itself. Text is drawn at `TextItem::scale` because the engine lays text
out in points.

`hash()` is blake3 over a hand-written canonical encoding (versioned): item kind, geometry,
colors, gradient stops, text contents and resolved run styles, image keys and natural sizes. It
never encodes `NodeId`s, layout payload pointers, or image bytes (the key covers them). Text
hashing covers the string, spans (offsets plus color/size/weight/family name/italic/spacing/
line-height/decoration/variant/features/css smoothing/background), block alignment, wrapping,
ellipsis, rtl/writing direction, the locale, text shadow, paragraph strut and attachments. The
encoding is version 2 since the locale joined it.

### `crates/nsh-scene/src/tree.rs` — the retained tree and `Scene`

- `Scene::new(viewport: Size<Points>, pixel_ratio: f32)`, `viewport()`, `pixel_ratio()`,
  `device_size()`, `background()`/`set_background(Color)`, `apply(&MountBatch)`,
  `tick(seconds: f64) -> Vec<Finished>`, `display_list() -> DisplayList`, `is_animating()`,
  `is_rtl()`, `stats() -> &SceneStats`, `len()`, `is_empty()`, `paint_order()`.
- Tree: `Create/Insert/Remove/Delete` maintain `HashMap<NodeId, Node>` plus a root list.
  `Insert` moves (detaches first) and inserts below `before`, or appends; a node created but not
  inserted stays detached. `Remove` keeps the node for a later insert. `Delete` removes the
  subtree.
- `Frame` is relative to the parent (as `nsh_core::MountItem::Frame` documents); children paint in
  child order, which the core already sorts by `zIndex` before emitting `Insert`s.
- `ViewStyle`: background color, gradient backgrounds (top layer first drawn first), borders
  (per-side widths/colors/style), corner radii with CSS overlap clamping, opacity, static
  transform about `transformOrigin` (animated transform slots override ops by index), outer and
  inset box shadows, `blur` filters (combined as `sqrt(Σσ²)`), `overflow: hidden` clipping
  (rounded), `hidden` (skips the subtree, as the native backends hide the view).
- Animator: one `nsh_core::animation::Animator`; every mount item is applied to it. `tick(t)`
  drains `animator.finished` for the driver to report with `control.animations_finished`.
  `display_list()` calls `Animator::write` first, then applies `AnimValues` as overrides:
  `opacity` (a `SaveLayerAlpha`, multiplied by `Live::opacity`), `background`,
  `border_color` (all sides, including when the static colors are transparent), `color` (text
  override, falling back to a text color transition's `Live::text_color`) and `transform[i]`.
- Transitions and keyframes: a `ViewStyle` change feeds `nsh_core::transition::restyle` and a
  `Text` change feeds `recolor`; a node owns an `Option<Live>`, stepped each `tick` at
  `seconds * 1000` ms. `Live` writes the interpolated style into the node's style (colors,
  opacity, transform, radii and border widths, shadows, blur) and exposes `opacity`, `extra` and
  `text_color` for what it does not write: keyframe opacity and transform (spin, ping, pulse,
  bounce), and the text color a running color transition draws over the runs. An idle `Live` is
  dropped.
- Text: `TextItem.origin` is the `MountItem::Text` content origin inside the frame, converted to
  device pixels; `size` is the content size. Image: the source's URI is the key, the encoded
  bytes are copied once when the `Image` item arrives and the record keeps the source without
  its `data` (no second copy), natural size is scaled to device pixels, the frame is the box,
  radii clip it, `position` is converted to fractional/absolute axes, and `tint` is
  `tint_color` only (an SVG's `currentColor` is not a tint).
- Ignored (counted per variant in `SceneStats::ignored`, listed in the crate docs): `TreeOrder`,
  `TrackStates`, `ProjectStates`, `Overflow`, `Events`, `ScrollConfig`, `ScrollContent`,
  `ScrollBy`, `Appearance`, `Keymap`, `StickyCells`, `ScrollBehavior`, `Refreshing`, `Canvas`,
  `Shader`, `GpuView`, `ShaderTransition`, `NavShader`, `ShaderInput`, `AnimationBindings`,
  `Animation` (both still feed the animator), `Gestures`, `ViewProps`, `AccessibilityLabel`,
  `LayoutAnimation`, `Input`, `InputValue`, `InputContent`, `ScreenConfig`, `NativeProps`,
  `ModalConfig`, `Component`, `ComponentPropSlots`, `ComponentProps`, `Command`.
- Counted once per style in `SceneStats::unsupported_effects` and otherwise still applied:
  `maskImage`, `clipPath`, `backdropFilter`, filters other than `blur` (drop shadows, color
  matrices), repeating gradients (drawn as one pass of their stops), and the fields the display
  list cannot express: `blend_mode`, `outline`, `elevation`, `continuous_corners`,
  `backface_hidden`, `glass_effect`, `glass_tint_color`, `backdrop_material`,
  `macos_backdrop`, `windows_backdrop`. Conic gradients are emitted; painters may skip them.
- Bad input is contained at the input boundary: frames, styles, text and images for unknown ids
  are counted in `ignored` and dropped; an insert whose parent is unknown, or which would make
  the tree cyclic, is rejected the same way; a duplicate `Create` drops the old node's children.

## Tests (all hand-built `MountBatch`es, no engine dependency)

37 unit tests in `display.rs`/`tree.rs`:

- display hash: equal lists equal; a color change differs; text content differs; text hashes do
  not depend on the layout payload; a different locale hashes differently; `DisplayList: Send`;
  matrix affine mapping; perspective is rejected by `affine()`.
- tree: absolute frames (points x pixel ratio), nested frames relative to the parent, rounded
  clip for `overflow: hidden`, text/image content placement and scaling, hash equality with
  different node ids, hash inequality on a color change, 90° rotation about the center as a
  `Concat`, `tick(0.5)` of a 1 s linear opacity animation gives a 0.5 alpha layer and
  `tick(1.0)` reports the finish, `Scene` and `DisplayList` are `Send`, ignored variants
  counted, `Delete` removes the subtree, `Remove` keeps the node for a later insert, a 90°
  linear gradient becomes the expected paint with resolved stops, text hash stable across node
  ids.
- audit fixes: a shadowed `overflow: hidden` box paints its shadow before the clip; an animated
  border color draws over transparent static colors; a style transition interpolates the
  background at 0/0.5/1 s; a pulse keyframe drives `SaveLayerAlpha` to 0.75 at 0.25 s and ends
  at 1 s; a text color transition draws white then half red at 0.5 s; depth and perspective scale
  with a pixel ratio of 2; `Insert { before }` orders roots; a four-side border keeps its widths
  and colors; `objectPosition` reaches the image item; `LayoutDirection` reaches the scene; a
  cycle, an unknown id and a duplicate `Create` cannot corrupt the tree; image bytes are retained
  once; a radial length stop uses the horizontal radius; unsupported style fields and repeating
  gradients are counted; an image's `currentColor` is not a tint.

## Commands run

```
cargo fmt -p nsh-scene -- --check          -> exit 0
cargo clippy -p nsh-scene --all-targets -- -D warnings
  Finished dev profile; no warnings from nsh-scene. (The workspace emits one cargo warning
  that nsh-testing is an unused workspace dependency; that is the root manifest's entry for
  other crates, not a clippy failure.)
cargo test -p nsh-scene
  running 37 tests; test result: ok. 37 passed; 0 failed
RUSTDOCFLAGS='-D warnings' cargo doc -p nsh-scene --no-deps
  Generated target/doc/nsh_scene/index.html; no warnings from nsh-scene.
cargo build -p nsh-render -p supermotion
  exit 0.
cargo test -p nsh-render
  exit 0; 2 + 17 + 6 tests passed.
```

Warm build of the crate was ~1.5 s after nsh-core was compiled.

## Decisions

- **Device pixels, per-node space.** The scene multiplies points by the pixel ratio and emits each
  node's items in the node's own device space, bracketed by `Save`/`Concat`/`Restore`. This keeps
  numbers small, lets the painter use plain canvas ops, and makes the hash independent of point
  vs pixel conventions. Text keeps its point-sized paragraph and carries `scale`.
- **4x4 matrices, not 3x3.** The core's transform list can express 3D (`rotateX/Y`,
  `perspective`), so `Concat` carries the full `CATransform3D` layout and exposes a 2D `Affine` for
  the common case. Conversion to device pixels is `S⁻¹ · M · S` plus the frame origin, which
  scales the transform-origin, translation, depth and the perspective coefficient.
- **Text layout is opaque but hashed by content.** `TextLayout` is the painter's payload; the hash
  uses the attributed text plus origin/size, so equal text with different node ids hashes equal.
- **Images copy bytes once.** `ImageSource::data` is copied into an `Arc<[u8]>` when the `Image`
  item arrives, not per display list; the painter decodes and caches by `key`.
- **Borders inside the frame.** `StrokeRRect` gets the border box; widths are already device
  pixels. The painter strokes inside it (insets by the full width), so no part of the border is
  drawn outside the box.
- **Gradient geometry is resolved by the scene**: linear angle/length, radial ellipse radii by
  `GradientSize`, CSS stop placement and monotonic clamping; the painter gets concrete stops.
- **No font or image loading in nsh-scene.** It never touches the filesystem or Skia; a URI with
  no bytes is still a `key`, and the painter decides how to load it.
- **`nsh-scene` depends on `nsh-core` and `blake3` only.** No dev-dependencies; the tests hand
  build batches so the crate builds and tests without QuickJS/Skia.
- Hand-built batches were chosen over `nsh-testing` + `LocalEngine` in this crate: the engine
  integration is exercised end-to-end by `supermotion`, and keeping nsh-testing out of the dev
  graph avoids a QuickJS/rolldown build for a tree crate.

## Limits / not verified

- No painting: `nsh-render` consumes the list; visual output and painter correctness are that
  crate's tests. No pixel reference exists yet for the scene alone.
- Repeating gradients, `maskImage`, `clipPath`, `backdropFilter`, filter drop shadows and color
  matrices are skipped (documented and counted). `blend_mode`, `outline`, `elevation`,
  `continuous_corners`, `backface_hidden` and the native material fields are ignored and
  counted; they need a later display-list revision.
- Per-side border strokes are carried in `BorderStroke`; the painter may approximate them.
- Scroll offsets are not modeled (scroll items are ignored), so a composition that scrolls shows
  the unshifted tree.
- The hash covers text by attributed content, not the Skia paragraph's glyph positions; the layout
  is deterministic for a fixed text engine, so this is the intended contract.
- No commit, per the orchestrator's rule.

## Fixes after audit

`docs/audits/P1-B.md` (2026-12-10) found 14 issues; all are fixed below. Tests that existed before
are unchanged; every behavioural fix has a test that was seen to fail with the fix reverted.

1. **Outer shadow clipped by `overflow: hidden`.** The clip now comes after `paint_box`, so the
   node's own shadow, background and border paint unclipped and only its content is clipped.
   Test: `a_clipped_box_paints_its_shadow_before_the_clip`.
2. **3D depth and perspective not scaled.** `local_matrix` now divides the perspective
   coefficient (`m[11]`) by the pixel ratio and multiplies the z translation (`m[14]`) by it, so
   `rotateY`, `perspective` and origin depth match the device space. Test:
   `depth_and_perspective_scale_with_the_pixel_ratio` (a quarter turn at 2× maps the 200 px corner
   to 100 px of depth).
3. **Animated border colors hidden by transparent static colors.** Border visibility and the
   emitted colors come from `effective_borders` with `AnimValues::border_color` applied to all
   four sides, as the native backends do. Test:
   `an_animated_border_color_draws_over_a_transparent_static_border`.
4. **Transitions and keyframes never applied.** Each node owns an `Option<nsh_core::transition::Live>`:
   a `ViewStyle` change calls `restyle` and a `Text` change calls `recolor`, and `tick(seconds)`
   steps it at `seconds * 1000` ms. `Live` writes the interpolated style (colors, opacity,
   transform, radii/widths, shadows, blur); its `opacity`, `extra` (scale/rotate/shift) and
   `text_color` feed the display list, which covers spin/ping/pulse/bounce. `is_animating` includes
   them and idle `Live`s are dropped. Tests: `a_style_transition_interpolates_the_background`,
   `a_keyframe_animation_drives_opacity_until_it_ends`,
   `a_text_color_transition_overrides_the_run_colors`.
5. **Ignored style fields undocumented.** `lib.rs` and this file list `blend_mode`, `outline`,
   `elevation`, `continuous_corners`, `backface_hidden` and the native material fields, and
   `unsupported_style` counts a style that uses any of them in `unsupported_effects`. Test:
   `unsupported_style_fields_are_counted`.
6. **Locale not hashed.** `hash_attributed` hashes `Option<Locale>` as `as_str()`; `HASH_VERSION`
   is 2. Test: `text_hashes_its_locale`.
7. **SVG `currentColor` used as an image tint.** `ImageItem::tint` is `style.tint_color` only;
   `ImageOptions::current_color` is left for a future SVG item (no `ImageItem` field was added,
   so `nsh-render` is untouched). Test:
   `image_tint_is_the_style_tint_color_not_the_svg_current_color`.
8. **Repeating gradients claimed skipped.** They still draw as one pass, but
   `unsupported_effects` now counts them and the docs say so. Test:
   `a_repeating_gradient_draws_one_pass_and_is_counted`.
9. **Dead helpers.** Deleted `Rgba::from_color_with_opacity` (and the `Rgba::with_opacity` it
   alone used), `Size::scaled`, `Point::scaled`, `Rect::from_size`, `Rect::center_x`/
   `center_y`/`scaled`, `Radii::max`, `Matrix::translation`, `Affine::is_identity` and
   `Paint::is_transparent`; `local_matrix` now uses `Matrix::from_core`.
   `BorderStroke::uniform` stays: `nsh-render`'s tests call it.
10. **Broken intra-doc link and wrong painter note.** `lib.rs` links
    `nsh_core::animation::Animator`; the border note says the painter insets by the full width
    (as `nsh-render` does), not `width/2`.
11. **Missing tests.** Added the tests named above plus `insert_before_places_a_child_below_that_sibling`,
    `borders_keep_their_side_widths_and_colors`, `image_object_position_reaches_the_item`,
    `layout_direction_reaches_the_scene`, `a_bad_batch_cannot_build_a_cycle_or_an_orphan`,
    `image_bytes_are_retained_once` and `radial_length_stops_use_the_horizontal_radius`.
12. **Bad input trusted.** `Insert` rejects unknown parents/children and inserts that would make
    the tree cyclic (walking the parent chain); `Frame`/`ViewStyle`/`Text`/`Image` for unknown
    ids are dropped and counted in `ignored`; a duplicate `Create` deletes the old node's
    children. Test: `a_bad_batch_cannot_build_a_cycle_or_an_orphan` (seen to fail with the checks
    reverted: the cyclic tree lost its roots).
13. **Image bytes kept twice.** The `ImageRecord` copies the bytes into `Arc<[u8]>` and stores the
    source with `data: None`. Test: `image_bytes_are_retained_once`.
14. **Radial length stops used the longer radius.** The stop line is `radius_x` (nsh-core's
    `Gradient::line_length`). Test: `radial_length_stops_use_the_horizontal_radius` (10 px of a
    25 px horizontal radius is 0.4, not 0.2 of the vertical 50 px).