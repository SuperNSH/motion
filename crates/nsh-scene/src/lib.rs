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
//! - `ViewStyle`: background color, gradient backgrounds, borders (widths, colors, style), corner
//!   radii, opacity, static transform (about `transformOrigin`), box shadows (outer and inset),
//!   `blur` filters, `overflow: hidden` (clipping the node's content, not its own background,
//!   border or shadow), and the animated overrides the `Animator` writes back (opacity,
//!   background, border color, text color, transform slots).
//! - `ViewStyle::transition` and `ViewStyle::animation`: stepped by a per-node
//!   [`nsh_core::transition::Live`] in [`Scene::tick`], which takes seconds and gives `Live`
//!   milliseconds. Transitions interpolate colors (background, border, text, tint), opacity,
//!   transform, radii and border widths, box shadows and a lone `blur()`; keyframes add spin's
//!   rotation, ping's scale and fade, pulse's fade and bounce's vertical shift through `Live`'s
//!   opacity and extra transform.
//! - `Text`: the layout into the node's content box, plus its attributed content and color.
//! - `Image`: source, bytes, fit, object position, tint and blur.
//! - `Canvas`: the recorded drawing, painted above the view's background and border and below its
//!   children, clipped to its box. Its animated slots are read from the animator when the list is
//!   built, so the list holds their values. An SVG image is a vector drawing too: text and `<image>`
//!   elements inside it are not drawn, and its `currentColor` is black.
//! - `LayoutDirection`: the surface's right-to-left flag.
//!
//! Items naming a node the scene does not know are ignored. Everything else is ignored and counted
//! in [`SceneStats::ignored`] (by variant name): `TreeOrder`, `TrackStates`, `ProjectStates`,
//! `Overflow`, `Events`, `ScrollConfig`, `ScrollContent`, `ScrollBy`, `Appearance`, `Keymap`,
//! `StickyCells`, `ScrollBehavior`, `Refreshing`, `Shader`, `GpuView`,
//! `ShaderTransition`, `NavShader`, `ShaderInput`, `AnimationBindings` and `Animation` (both still
//! reach the animator), `Gestures`, `ViewProps`, `AccessibilityLabel`, `LayoutAnimation`,
//! `Input`, `InputValue`, `InputContent`, `ScreenConfig`, `NativeProps`, `ModalConfig`,
//! `Component`, `ComponentPropSlots`, `ComponentProps`, `Command`.
//!
//! # What the display list cannot express
//!
//! A style with any of these is counted once in [`SceneStats::unsupported_effects`]; the rest of
//! the style still applies.
//!
//! - Effects: `maskImage`, `clipPath`, `backdropFilter`, filters other than `blur` (drop shadows
//!   and color matrices), and repeating gradients, which draw as one pass of their stops.
//! - Style fields: `blend_mode`, `outline`, `elevation`, `continuous_corners`,
//!   `backface_hidden`, `glass_effect`, `glass_tint_color`, `backdrop_material`,
//!   `macos_backdrop` and `windows_backdrop`.

pub mod display;
mod tree;

pub use display::{DisplayItem, DisplayList};
pub use tree::{Scene, SceneStats};
