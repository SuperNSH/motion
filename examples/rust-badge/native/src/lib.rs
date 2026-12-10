//! A native component for a motion composition (`examples/rust-badge`): `video.tsx` imports `Badge` from
//! `motion-badge/native`, and the runner nsh-motion builds for the app links this crate's UI set in.

use nsh_base::theme;
use nsh_core::prelude::*;

/// The badge's props.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BadgeProps {
    /// The text the badge shows.
    pub label: Prop<SharedString>,
}

/// A rounded label in the theme's primary colors.
#[component]
pub fn Badge(props: BadgeProps) -> impl IntoElement {
    view()
        .px_5()
        .py_3()
        .rounded(px(10.0))
        .bg(move || theme().primary)
        .child(text(move || props.label.get()).text_size(px(28.0)).text_color(move || theme().primary_foreground))
}

/// The crate's UI set: what the composition imports from `motion-badge/native`.
#[native_module("motion-badge/native")]
fn native(registry: &mut Registry) {
    registry.register::<Badge>();
}
