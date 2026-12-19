VERDICT: CHANGES NEEDED

# P1-B audit — crates/nsh-scene

Read-only audit on 2026-12-10. Scope: `crates/nsh-scene` (`display.rs`, `tree.rs`, `lib.rs`,
`Cargo.toml`) and `docs/progress/P1-B.md`. The repo still has no commits; every file is untracked, so
"changed" means the working tree. I did not edit any source file; scratch code lives under
`/private/tmp/claude-501/s/007079158294/scratchpad/audit-P1-B/`.

The two findings that block a clean verdict are 1 (outer box shadows are clipped away by
`overflow: hidden`) and 2 (3D transforms/perspective are converted to device pixels incorrectly). Both
are reproduced below. Findings 3–14 are minor, but 3 and 6 should be fixed in the same pass.

## Gates

### Workspace, as requested

```
cd /Users/hmziq/nsh/motion
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

| step | result |
|---|---|
| fmt | exit 0 |
| clippy | exit 0; one Cargo manifest warning: unused workspace dependency `nsh-testing` at `Cargo.toml:18` (pre-existing, not nsh-scene) |
| test | **exit 101**. nsh-media 34 unit + 12 integration passed; supermotion 2 unit passed; supermotion `tests/driver.rs` 11 passed, 1 failed: `math_helpers_are_pure_functions_of_the_frame` at `crates/supermotion/tests/driver.rs:139` — "overshoot clamping", left `0.9998708160694085`, right `1.0`. The failing binary aborted the run before the nsh-scene and nsh-render test binaries ran. Out of scope (P1-D); the scoped runs below cover nsh-scene, and `cargo test -p nsh-render` passes (8 integration + 4 text-engine tests). |

### Scoped to nsh-scene

```
cargo fmt -p nsh-scene -- --check                 -> exit 0
cargo clippy -p nsh-scene --all-targets -- -D warnings
                                                  -> exit 0, no nsh-scene diagnostics
cargo test -p nsh-scene                           -> 20 passed, 0 failed; doc-tests 0
```

`RUSTDOCFLAGS='-D warnings' cargo doc -p nsh-scene --no-deps` **fails**: broken intra-doc link at
`lib.rs:4` (see finding 10).

### Upstream and tree checks

- `cd /Users/hmziq/frameworks/nsh && git status --short` is **empty** (branch `main`, HEAD `340f32387`).
  I did not change it.
- Nothing in this audit touched any repo outside `/Users/hmziq/nsh/motion`.
- Determinism check: the display list is built only from `roots`/`children` `Vec`s; `nodes` and
  `animated` are lookup-only maps, never iterated; `SceneStats::ignored` is a `BTreeMap`; the
  `Animator::write` iteration order changes only which per-view value is stored, not any cross-view
  result. The hash writer is fixed-endian and hashes `f32` bits. I found no HashMap-order leak into
  the list.

## Findings

1. **major** — `crates/nsh-scene/src/tree.rs:367-373` (clip) and `:385`, `:436-441` (`paint_box`).
   The overflow clip is emitted before `paint_box`, and `paint_box`'s first step is the outer
   `BoxShadow` items. The clip is the border-box rrect, so the shadow outside the box is cut away and
   the part inside is covered by the fill: a rounded card with `overflow: hidden` loses its shadow.
   Reproduced with a scratch `Scene` (pr = 1, shadow offset y = 4, blur = 12): the item order is
   `Save, Translate, ClipRRect, BoxShadow, FillRRect, Restore`. CSS clips the element's content, not its
   own background/border/shadow; the backend reference (iOS `masksToBounds`, Android elevation) also
   keeps the view's own shadow. Fix: move the `overflow_hidden` block to just after
   `self.paint_box(...)` and before the `Text`/`Image`/children items, so the shadow and the box paint
   unclipped and only content is clipped. Add a test asserting `BoxShadow` precedes `ClipRRect` for a
   shadowed clipped node.

2. **major** — `crates/nsh-scene/src/tree.rs:529-536`.
   `local_matrix` claims to apply `S⁻¹ · M · S` for device pixels but only divides `m[3]`/`m[7]` by
   `pr` and multiplies `m[12]`/`m[13]` by `pr`. It misses `m[11] /= pr` and `m[14] *= pr`.
   `m[14]` is the z translation (including the transform-origin depth); `m[11]` is the perspective
   coefficient. Reproduced: `rotateY(90°)` on a 100×100 node at `pixel_ratio = 2` produces
   `m[14] = 50` and maps the top-right device-space corner `(200, 0, 0)` to `z = -150`; the correct
   device-space z is `-100` (a 200 px width becomes 200 px of depth). `perspective(d)` is `pr` times
   too strong and `translateZ`/origin depth is `pr` times too small. Fix: add
   `out[11] /= pr;` and `out[14] = (about.0[14] * f64::from(pr)) as f32;` (the upper-left 3×3 and
   `m[15]` stay as they are). Add a rotateY-at-pr-2 or perspective test; the task explicitly requires
   4×4 2D/3D transforms. P1-B's 4×4 decision (`docs/progress/P1-B.md:124-126`) also claims the
   conversion scales the transform origin and translation correctly; at `pr != 1` it does not.

3. **minor** — `crates/nsh-scene/src/tree.rs:347-349` and `:460-469`.
   `draws_box` and `paint_box` decide border visibility with `node.style.borders.is_visible()`, which
   reads the static colors. When an `AnimationProp::BorderColor` animates a border from transparent to
   an opaque color, the static border is "invisible", so no `StrokeRRect` is emitted even though
   `border_color` is applied at `:469`. Reproduced: 2 px border, static colors transparent, color
   interpolation at t = 0.5 → no `StrokeRRect`. Native backends compute side visibility from the
   animated color. Fix: compute `border_color = anim.and_then(|a| a.border_color)` first and test
   `any(width > 0 && effective_color.opaque)` in both places (a small helper); add the color
   interpolation test.

4. **minor** — `crates/nsh-scene/src/tree.rs:168-171`.
   `Scene::tick` ticks only `Animator`; `ViewStyle::transition` and `ViewStyle::animation` (keyframes)
   are never read, so CSS transitions and `spin`/`pulse` keyframes snap. The P1-B task brief did not
   require them, but `PLAN.md` R1 says "step animations ... via `Animator::tick` ... and
   `transition::Live::step`", and neither `lib.rs` nor `docs/progress/P1-B.md` records the
   deferral. Fix: either own a per-node `nsh_core::transition::Live` and step it in `tick` (apply
   `opacity`, `extra` transform and restyled text color), or document transitions/keyframes as
   unsupported in `lib.rs` and P1-B's Limits. Decide explicitly rather than leaving it silent.

5. **minor** — `crates/nsh-scene/src/lib.rs:10-31` and `tree.rs:354-477`.
   `ViewStyle` fields that affect pixels are silently ignored and are not in the crate's account of
   what it applies: `blend_mode`, `outline` (P1-B Limits mentions it, `lib.rs` does not),
   `elevation`, `continuous_corners`, `backface_hidden`, and the material fields
   (`glass_effect`, `glass_tint_color`, `backdrop_material`, `macos_backdrop`,
   `windows_backdrop`). A reader of the crate docs cannot tell these are dropped. `PLAN.md` R2 also
   expects the painter to paint outlines and blend modes, which needs display-list support. Fix: list
   them in `lib.rs` and P1-B's Limits, and add a counter (or extend `unsupported_effects`) so they are
   observable; implement outline/blend mode in a later display-list revision.

6. **minor** — `crates/nsh-scene/src/display.rs:986-1034` (`hash_attributed`) and `:44`
   (`HASH_VERSION`).
   The hash omits `AttributedText.locale`, but the painter sets the SkParagraph locale from it
   (`crates/nsh-render/src/text.rs:480`) and the locale changes glyph selection (CJK Han variants).
   Two frames that differ only in locale hash equal, so held-frame dedupe can reuse the previous
   frame's pixels. Fix: hash `Option<Locale>` with `locale.as_str()` (the same format the painter
   uses), bump `HASH_VERSION` to 2, and add a test that two locales hash differently. Image bytes are
   intentionally covered by the key and `TextItem` attachment alignment lives in the opaque layout, so
   those are documented limitations, not part of this finding.

7. **minor** — `crates/nsh-scene/src/tree.rs:412`.
   `tint: node.style.tint_color.or(image.options.current_color)` treats the SVG `currentColor`
   substitution color as an image tint. `ImageOptions::current_color` is only for an SVG's
   `currentColor` (the element's text color), not `tintColor`; the painter applies `tint` as
   `SrcIn` over the whole decoded image (`nsh-render/src/painter.rs:293`), so an SVG with
   `currentColor` would become a solid silhouette. Fix: keep `tint` = `style.tint_color` only; add a
   separate `current_color` field to `ImageItem` (coordinate the API change with nsh-render) or leave
   it out until SVG painting exists.

8. **minor** — `crates/nsh-scene/src/tree.rs:479-487` and `docs/progress/P1-B.md:145-146`.
   P1-B says repeating gradients are "skipped (documented and counted)", but `has_unsupported_effects`
   never looks at `Gradient::repeating`; the scene draws one pass of the stops and
   `SceneStats::unsupported_effects` stays 0. Fix: either count a style with a repeating gradient (or
   add a dedicated counter) or change the progress doc to "drawn as one pass, not counted".

9. **minor** — `crates/nsh-scene/src/display.rs`.
   Public helpers with no callers anywhere in the workspace: `Rgba::from_color_with_opacity` (:79),
   `Size::scaled` (:111), `Point::scaled` (:132), `Rect::from_size` (:157),
   `Rect::center_x`/`center_y`/`scaled` (:182/:187/:197), `Radii::max` (:248),
   `Matrix::translation` (:268), `Matrix::from_core` (:276), `Affine::is_identity` (:339),
   `Paint::is_transparent` (:416), `BorderStroke::uniform` (:446). The repo rule is "Dead code is
   deleted. No speculative abstractions." Fix: delete the unused ones, or use the natural ones
   (`Matrix::from_core` in `local_matrix`); keep the painter-facing helpers (`Rect::translated`,
   `inset`, `inset_edges`, `Radii::is_zero`, `BorderStroke::is_uniform`/`is_empty`).

10. **minor** — docs.
    `crates/nsh-scene/src/lib.rs:4` links `nsh_core::Animator`; the item is
    `nsh_core::animation::Animator`, so `RUSTDOCFLAGS='-D warnings' cargo doc -p nsh-scene` fails.
    Also `docs/progress/P1-B.md:130` says a painter "should inset by `width/2` for a centered
    stroke"; `nsh-render` insets by the full width and the item is the border box, so the advice would
    draw half the border outside the box. Fix the link and the painter note.

11. **minor** — tests.
    The crate claims `Insert { before }` ordering, per-side borders, box shadows, image
    `objectPosition`, `LayoutDirection`, and `unsupported_effects`, but has no tests for them; the
    missing shadow-order and animated-border tests are exactly why findings 1 and 3 survived. The repo
    rule is "a behaviour change needs a test." Fix: add focused `MountBatch` tests (one each) in the
    existing modules; the shadow and border-color ones should be part of the fixes above.

12. **minor** — `crates/nsh-scene/src/tree.rs:239-242`, `:276-278`, `:279-295`, `:207-214`,
    `:312-321`, `:327` (recursion).
    The crate trusts every batch: `Insert` only rejects `parent == child`, so inserting an ancestor
    into its descendant builds a cycle and `paint_node`/`delete`/`paint_order` recurse until the
    stack overflows. `Frame`/`ViewStyle`/`Text`/`Image` on an unknown id auto-create an orphan
    through `node_mut`, and a duplicate `Create` replaces a node and drops its old children from the
    tree. The core will not emit these, but this crate is the input boundary and the audit checklist
    asks about bad input. Fix: reject an insert whose parent is the child or a descendant (walk the
    parent chain), ignore items for unknown ids (or return an error), and detach/delete children on a
    duplicate Create; a depth cap or visited set in the recursion is optional.

13. **minor** — `crates/nsh-scene/src/tree.rs:259-266`.
    `ImageItem` bytes are retained twice: `Arc::from(d.bytes())` copies the encoded bytes and the
    record also keeps `source.clone()`, whose `data` holds the same bytes. Not a leak (both drop with
    the node), but doubles memory per image and forces a PNG encode for `ImageData::rgba` sources. Fix:
    after copying, store the source with `data: None` (the fields are public), or keep the
    `ImageData` and expose its bytes from the item.

14. **minor** — `crates/nsh-scene/src/tree.rs:648`.
    Radial-gradient length stops use `max(radius_x, radius_y)` as the line, while nsh-core's
    `Gradient::line_length` uses `radius_x` (`nsh-core/src/effects.rs:537-552`). An elliptical radial
    gradient with a length-valued stop (e.g. `10px`) therefore places the stop differently from the
    native backends. Fix: use `radius_x.max(f32::EPSILON)` to match the core (conic gradients have the
    same absolute-length oddity, but CSS does not allow lengths there), and add a radial-stop test.

## Notes for other crates (not blockers for P1-B)

- The painter's outer box shadow draws the full silhouette, so with a transparent background the part
  under the border box shows through; CSS clips an outer `box-shadow` to the outside of the border
  box (`crates/nsh-render/src/painter.rs:352-377`). The scene's item has the border-box rect and an
  `inset` flag, so the painter can cut the hole.
- `nsh-render`'s border stroke is inside the border box, which matches the display-list item; P1-B's
  "inset by width/2" note is the odd one out (finding 10).
- The supermotion driver test failure above is in P1-D's crate; I did not change it.
