//! Retained view tree for NSH Motion: mount batches in, display lists and a stable frame hash out.
//!
//! [`Scene`] applies the harness's [`MountBatch`](nsh_core::MountBatch)es to a retained tree, owns
//! the native animation graph ([`nsh_core::animation::Animator`]), and builds a painter-agnostic
//! [`DisplayList`] per frame. [`DisplayList::hash`] is a canonical blake3 digest that ignores node
//! ids, for determinism checks.
//!
//! # What the scene applies
//!
//! - `Create`, `Insert`, `Remove`, `Delete`: the tree. Children paint in `Insert` order, which the
//!   core already orders by `zIndex`; `Insert { before }` places a child below that sibling. An
//!   insert that would build a cycle, or that names an unknown node, is rejected; a duplicate
//!   `Create` replaces the node and drops its old children.
//! - `Frame`: each node's frame, relative to its parent.
//! - `LayoutAnimation`: the frames, insertions and removals after it in its batch. A frame moves from
//!   the frame on screen (a move that starts mid-way starts there); the root of a new subtree fades in;
//!   a removed or deleted view fades out, and is deleted with its subtree when it finishes. Its id is
//!   free at once: the view keeps painting under a private id until then. Stacks, screens, modals, header
//!   items and input accessories are not animated by it.
//! - `ViewStyle`: background color, gradient backgrounds, borders (widths, colors, style), corner
//!   radii, opacity, static transform (about `transformOrigin`), box shadows (outer and inset),
//!   `overflow: hidden` (clipping the node's content, not its own background, border or shadow),
//!   and the effects: `filter` (blur, drop shadow, color matrices), `backdropFilter`, `clipPath`
//!   (inset), `maskImage` (gradients), `mixBlendMode`, `outline`, repeating gradients,
//!   `borderCurve: "continuous"` (fills and overflow clips), and `backfaceVisibility: hidden`
//!   (a view turned past 90 degrees is skipped with its subtree). Also the animated overrides the `Animator` writes back (opacity,
//!   background, border color, text color, transform slots).
//! - `ViewStyle::transition` and `ViewStyle::animation`: stepped by a per-node
//!   [`nsh_core::transition::Live`] in [`Scene::tick`], which takes seconds and gives `Live`
//!   milliseconds. Transitions interpolate colors (background, border, text, tint), opacity,
//!   transform, radii and border widths, box shadows and a lone `blur()`; keyframes add spin's
//!   rotation, ping's scale and fade, pulse's fade and bounce's vertical shift through `Live`'s
//!   opacity and extra transform.
//! - `Text`: the layout into the node's content box, plus its attributed content and color.
//! - `Input`, `InputValue`, `InputContent`: the text in the content box, in the input's style (bullets
//!   when it is secure); the placeholder in its color while the text is empty. A single line is centred
//!   vertically. No caret and no selection.
//! - `Image`: source, bytes, fit, object position, tint and blur.
//! - `Canvas`: the recorded drawing, painted above the view's background and border and below its
//!   children, clipped to its box. Its animated slots are read from the animator when the list is
//!   built, so the list holds their values. An SVG image is a vector drawing too: text and `<image>`
//!   elements inside it are not drawn, and its `currentColor` is black.
//! - `Shader` (a fill, an effect, a screen layer) and `ShaderTransition`: the shader's program, its
//!   clock (`nsh.time`, kept while paused) and its animated uniforms, which the animator writes; a
//!   transition keeps the picture of its children (the whole surface, for a screen) from before its
//!   change. The painter draws them: [`DisplayItem::ShaderFill`], [`DisplayItem::SaveLayerShader`].
//! - `ScrollConfig`, `ScrollContent`, `ScrollBehavior` (the content inset), `ScrollBy`, `StickyCells` and
//!   `Command::ScrollTo`: a scroll view clips its children to its box and paints them at its offset,
//!   kept within the content. A sticky cell shifts as its `StickyCell` says. An animated `ScrollTo`
//!   eases out over 300 ms of the scene's clock, as the core's scroll does. There are no scroll bars.
//!   [`Scene::take_scroll_events`] reports each offset change to the engine, once.
//! - `GpuView`, `ComponentProps` and the animated component props: a GPU view with a renderer is drawn under its
//!   children, as a `DisplayItem::Image` keyed by [`GPU_VIEW_PREFIX`] that the render fills with the frame. Its
//!   renderer and props go out as [`GpuChange`]s in the order they were applied; [`Scene::gpu_views`] lists the views.
//! - `LayoutDirection`: the surface's right-to-left flag. A mirrored scroll view places its children
//!   mirrored.
//! - Stacks, screens and modals paint as the views they are: the children of a stack paint in order, so
//!   the top screen covers the ones below it, and a modal inserted under the root paints on top.
//!   `HeaderItem` and `InputAccessory` views are the platform's and are not painted.
//!
//! Items naming a node the scene does not know are ignored. Native content a video cannot draw is
//! ignored and counted in [`SceneStats::ignored`] (by variant name): `Component`, `NativeProps`, the props of a
//! node with no GPU renderer, and a `GpuView` without a source. Items that change nothing in a video are
//! applied as no-ops and not counted: `TreeOrder`, `TrackStates`, `ProjectStates`, `Overflow`, `Events`,
//! `Appearance`, `Keymap`, `Refreshing`, `Gestures`, `ViewProps`, `AccessibilityLabel`, `ScreenConfig`,
//! `ModalConfig`, `NavShader`, `ShaderInput`, `ComponentPropSlots`, and the commands other than
//! `ScrollTo`. `Animation` and `AnimationBindings` reach the animator.
//!
//! # What the display list cannot express
//!
//! A style with any of these is counted once in [`SceneStats::unsupported_effects`]; the rest of
//! the style still applies.
//!
//! - `mixBlendMode: plus-darker`: Skia has no linear burn, so the layer draws as normal.
//! - `glassEffect`, `glassTintColor`, `backdropMaterial`, `macOsBackdrop` and `windowsBackdrop`:
//!   operating system materials that do not exist offscreen.
//!
//! Not counted and not drawn: `elevation`, Android's material shadow. Windows, Linux, macOS, iOS
//!   and the web ignore it as well, so the display list does too.
//! `borderCurve: "continuous"` draws circular corners on borders, box shadows and image clips.
//!
//! A view's children blend with what is behind the view unless the view has an opacity, a filter, a
//! mask or a blend mode of its own: those make a layer that isolates them. A `clipPath` or a transform
//! makes no layer, so its children blend through it.

pub mod display;
mod shader;
mod tree;

pub use display::{DisplayItem, DisplayList};
pub use tree::{GPU_VIEW_PREFIX, GpuChange, Scene, SceneStats, ScrollEvent};
