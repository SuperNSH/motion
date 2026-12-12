//! The retained tree: mount items in, a display list out.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use nsh_core::{
    AttributedText, BackdropMaterial, BlendMode, BorderStyle as CoreBorderStyle, Borders, Bounds, ClipInset, ColorStop,
    Command, EdgeInsets, Filter, GlassEffect, Gradient, GradientKind, GradientSize, ImageOptions, ImageSource,
    InputConfig, LayoutAnimation, LayoutTransition, MountBatch, MountItem, Point, Points, PositionAxis, ROOT_ID,
    ResizeMode, ResolvedTextStyle, Size, StickyCell, TextLayout, TextSpan, TransformKind, ViewKind, ViewStyle,
    animation::{AnimValues, AnimationValue, Animator, Finished},
    canvas::Drawing,
    geometry::{Corners, DefiniteLength, REM_SIZE},
    shader::{ShaderInput, ShaderRole},
    shape::{self, Segment},
    transition::{self, Extra, Live},
};

use crate::display::{
    AxisOffset, AxisPosition, BorderStroke, BorderStyle as DisplayBorderStyle, CanvasItem, CanvasValue, ClipSegment,
    ClipShape, ConicGradient, DisplayItem, DisplayList, GradientStop, ImageFit, ImageItem, LayerBlend, LayerFilter,
    LinearGradient, Matrix, Paint, Point as DPoint, RadialGradient, Radii, Rect, Rgba, ShaderItem, Shadow,
    Size as DSize, TextItem,
};
use crate::shader::{MAX_FROM_LEVELS, ShaderNode};

/// Ids of nodes that left the tree start here, above the ids the core hands out: a reused id never meets a leaving node.
const FIRST_PRIVATE_ID: u32 = u32::MAX / 2 + 1;

/// How long a `ScrollTo` with `animated` takes, in milliseconds: the core's ease out over this.
const SCROLL_ANIMATION_MS: f32 = 300.0;

/// Counters a [`Scene`] keeps for debugging: how much it applied and what it left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneStats {
    /// Batches applied.
    pub batches: u64,
    /// Mount items seen.
    pub items: u64,
    /// Nodes created.
    pub created: u64,
    /// Nodes destroyed.
    pub deleted: u64,
    /// Items left out, by variant name: variants this scene does not apply, and items naming a
    /// node it does not know.
    pub ignored: BTreeMap<&'static str, u64>,
    /// Styles with something the display list cannot express yet, counted once per style: the native materials.
    pub unsupported_effects: u64,
    /// The distinct views left out, by kind: native pieces, navigation headers and unsupported style effects.
    views: BTreeMap<&'static str, BTreeSet<u32>>,
}

impl SceneStats {
    /// How many items were left out in total.
    pub fn ignored_total(&self) -> u64 {
        self.ignored.values().sum()
    }

    /// How many items of `variant` were left out.
    pub fn ignored_count(&self, variant: &str) -> u64 {
        self.ignored.get(variant).copied().unwrap_or(0)
    }

    /// How many distinct views were left out as `kind`: a native variant's name,
    /// `"Navigation header"`, or `"unsupported style effects"`.
    pub fn views_left_out(&self, kind: &str) -> usize {
        self.views.get(kind).map_or(0, BTreeSet::len)
    }

    /// Records that view `id` was left out as `kind`; a view counts once per kind.
    fn note_view(&mut self, kind: &'static str, id: u32) {
        self.views.entry(kind).or_default().insert(id);
    }
}

/// The offset a scroll view reports to the engine, with what it shows.
///
/// The engine answers `onScroll` with it and mounts the list cells that come into view.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct ScrollEvent {
    /// The scroll view.
    pub id: u32,
    /// The offset shown, in points.
    pub offset: Point<Points>,
    /// The size of the content, without its inset.
    pub content: Size<Points>,
    /// The size of the view.
    pub viewport: Size<Points>,
    /// Scroll requests applied so far (`ScrollBy` and `ScrollTo`).
    pub applied: u32,
}

/// A retained view tree and the animation graph that drives it.
///
/// Apply each harness [`MountBatch`] with [`Scene::apply`], advance the clock with
/// [`Scene::tick`], then build the frame with [`Scene::display_list`]. The scene keeps the tree
/// between frames; nothing is recreated per frame.
///
/// Children paint in `Insert` order (the core orders native insertion by `zIndex`, so that order
/// already is paint order). Frames are relative to the parent view, as the core defines them.
pub struct Scene {
    viewport: Size<Points>,
    pixel_ratio: f32,
    background: nsh_core::Color,
    nodes: HashMap<u32, Node>,
    roots: Vec<u32>,
    animator: Animator,
    animated: HashMap<u32, AnimValues>,
    canvas_values: HashMap<u32, Vec<CanvasValue>>,
    rtl: bool,
    stats: SceneStats,
    /// The nodes with a screen layer, in mount order: the last one draws over the whole surface.
    screens: Vec<u32>,
    /// The (node, source revision) of each fill or effect mounted since the last `take_new_shaders`.
    new_shaders: Vec<(u32, u64)>,
    /// The scene time of the last tick, in seconds.
    now: f64,
    /// The layout animation the batch being applied runs under.
    layout: Option<LayoutAnimation>,
    /// The nodes created by the batch being applied.
    created: HashSet<u32>,
    /// The id the next node that leaves the tree is re-keyed to.
    next_private: u32,
    /// The scroll views in the tree, by id: the only ones whose offsets are fed and reported.
    scroll_ids: BTreeSet<u32>,
    /// The scroll views whose content changed in the batch being applied.
    content_changed: Vec<u32>,
    /// GPU view changes since the last `take_gpu_changes`, in the order they were applied.
    gpu_changes: Vec<GpuChange>,
}

/// The prefix of the image key a GPU view's box is drawn under; the rest is the view's id. The render replaces
/// that picture with the frame the view shows.
pub const GPU_VIEW_PREFIX: &str = "asset:/.nsh-motion-gpu/";

pub const WEBGPU_VIEW_PREFIX: &str = "asset:/.nsh-motion-webgpu/";

pub const WEBGPU_CANVAS: &str = "webgpu.canvas";

/// A change to a GPU view's renderer, in the order the scene applied it. `id` names the view: the node id its
/// renderer was set on. A view that leaves the tree keeps that id until it is deleted.
#[derive(Clone, Debug, PartialEq)]
pub enum GpuChange {
    /// The view's renderer (`None`: none, so the view draws nothing).
    Set { id: u32, source: Option<nsh_core::gpu::GpuSource> },
    /// Props set, in order (`None` removes one).
    Props { id: u32, props: Vec<(Arc<str>, Option<nsh_core::JsonValue>)> },
    /// A prop bound to an animated number, moved to `value`.
    Number { id: u32, name: Arc<str>, value: f64 },
    /// A prop bound to an animated color, moved to `color`.
    Color { id: u32, name: Arc<str>, color: nsh_core::Rgba },
    /// The view is gone: its renderer goes.
    Remove { id: u32 },
}

/// A GPU view's renderer: the id it is keyed by, and its source while one is set.
struct GpuNode {
    key: u32,
    source: Option<nsh_core::gpu::GpuSource>,
}

/// An animated color (`0xAARRGGBB`) as the color of a GPU view's prop.
fn argb_color(argb: u32) -> nsh_core::Rgba {
    nsh_core::color::rgba(argb.rotate_left(8))
}

struct Node {
    parent: Option<u32>,
    children: Vec<u32>,
    frame: Bounds<Points>,
    style: Box<ViewStyle>,
    live: Option<Live>,
    text: Option<TextRecord>,
    image: Option<ImageRecord>,
    canvas: Option<Arc<Drawing>>,
    shader: Option<Box<ShaderNode>>,
    kind: ViewKind,
    /// Inserted at least once: a later insertion moves the view rather than making it appear.
    placed: bool,
    scroll: Option<Box<ScrollRecord>>,
    input: Option<Box<InputRecord>>,
    /// A screen shows a native header (its ScreenConfig's header_visible).
    header_visible: bool,
    /// The screen's ScreenConfig has a title.
    header_titled: bool,
    /// A GPU view's renderer, once the core has mounted its `GpuView`.
    gpu: Option<Box<GpuNode>>,
    webgpu: Option<WebGpuCanvas>,
}

#[derive(Clone, Copy, Default)]
struct WebGpuCanvas {
    context: Option<u32>,
}

#[derive(Clone)]
struct TextRecord {
    text: Arc<AttributedText>,
    layout: TextLayout,
    content: Bounds<Points>,
}

#[derive(Clone)]
struct ImageRecord {
    source: Option<ImageSource>,
    resize_mode: ResizeMode,
    options: ImageOptions,
    data: Option<Arc<[u8]>>,
}

/// A scroll view: the core's `ScrollState` offset and extent, what painting and the engine read.
#[derive(Default)]
struct ScrollRecord {
    /// The raw offset, as the core keeps it: it includes the content inset. `shown` keeps it within the content.
    offset: Point<Points>,
    content: Size<Points>,
    horizontal: bool,
    /// A right-to-left horizontal list: its children are placed mirrored.
    mirrored: bool,
    inset: EdgeInsets,
    sticky: Vec<StickyCell>,
    /// An eased move of the offset, from a `ScrollTo` with `animated`.
    moving: Option<Glide>,
    /// Scroll requests applied (`ScrollBy`, `ScrollTo`).
    applied: u32,
    /// What the engine was last told.
    told: Option<ScrollEvent>,
}

/// An eased move of a scroll offset, as the core's `Phase::Animate`: `from` moves to `to` by `ease_out` of
/// the time since its first step.
#[derive(Clone, Copy)]
struct Glide {
    from: Point<Points>,
    to: Point<Points>,
    start: Option<f64>,
}

fn shifted(p: Point<Points>, dx: f32, dy: f32) -> Point<Points> {
    Point::new(Points(p.x.0 + dx), Points(p.y.0 + dy))
}

impl ScrollRecord {
    /// The raw offset kept within the content: the main axis between 0 and the overflow, the other at 0.
    fn clamped(&self, at: Point<Points>, viewport: Size<Points>) -> Point<Points> {
        let inset = self.inset;
        let max_x = (self.content.width.0 + inset.left.0 + inset.right.0 - viewport.width.0).max(0.0);
        let max_y = (self.content.height.0 + inset.top.0 + inset.bottom.0 - viewport.height.0).max(0.0);
        if self.horizontal {
            Point::new(Points(at.x.0.clamp(0.0, max_x)), Points(0.0))
        } else {
            Point::new(Points(0.0), Points(at.y.0.clamp(0.0, max_y)))
        }
    }

    /// The raw offset the view shows.
    fn shown(&self, viewport: Size<Points>) -> Point<Points> {
        self.clamped(self.offset, viewport)
    }

    /// The offset the engine is told and the children are drawn at: UIKit's `contentOffset`, the shown offset
    /// less the content inset.
    fn reported(&self, viewport: Size<Points>) -> Point<Points> {
        let shown = self.shown(viewport);
        Point::new(Points(shown.x.0 - self.inset.left.0), Points(shown.y.0 - self.inset.top.0))
    }

    /// A `ScrollTo` to the reported offset `x` / `y`: at once, or eased from the offset shown now.
    fn scroll_to(&mut self, x: Points, y: Points, viewport: Size<Points>, animated: bool) {
        let target = if self.horizontal {
            Point::new(Points(x.0 + self.inset.left.0), Points(0.0))
        } else {
            Point::new(Points(0.0), Points(y.0 + self.inset.top.0))
        };
        let from = self.shown(viewport);
        let to = self.clamped(target, viewport);
        self.applied += 1;
        if animated && from != to {
            self.moving = Some(Glide { from, to, start: None });
            self.offset = from;
        } else {
            self.moving = None;
            self.offset = to;
        }
    }

    /// A `ScrollBy` along the main axis. Like the core's, it is not clamped, and a move in progress moves with it.
    fn scroll_by(&mut self, dx: Points, dy: Points) {
        let (dx, dy) = if self.horizontal { (dx.0, 0.0) } else { (0.0, dy.0) };
        self.applied += 1;
        if let Some(glide) = self.moving.as_mut() {
            glide.from = shifted(glide.from, dx, dy);
            glide.to = shifted(glide.to, dx, dy);
        }
        self.offset = shifted(self.offset, dx, dy);
    }

    /// Steps an eased move to `now` (ms); true when the offset changed.
    fn step(&mut self, now: f64) -> bool {
        let Some(glide) = self.moving.as_mut() else {
            return false;
        };
        let start = *glide.start.get_or_insert(now);
        let (from, to) = (glide.from, glide.to);
        let t = (now - start) / f64::from(SCROLL_ANIMATION_MS);
        let before = self.offset;
        if t >= 1.0 {
            self.offset = to;
            self.moving = None;
        } else {
            let e = nsh_core::scroll::ease_out(t);
            self.offset =
                Point::new(Points(from.x.0 + (to.x.0 - from.x.0) * e), Points(from.y.0 + (to.y.0 - from.y.0) * e));
        }
        self.offset != before
    }

    /// The offset a sticky cell moves to, along the main axis: it sticks `value` further from the start.
    fn sticky_shift(cell: &StickyCell, main: f32, value: f32) -> f32 {
        let travel = cell.end.0 - cell.start.0;
        (main + value - cell.start.0).clamp(travel.min(0.0), travel.max(0.0))
    }
}

/// A text input's configuration and what it shows.
#[derive(Default)]
struct InputRecord {
    config: Option<Box<InputConfig>>,
    text: String,
    content: Option<Bounds<Points>>,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            parent: None,
            children: Vec::new(),
            frame: Bounds::new(Point::new(Points(0.0), Points(0.0)), Size::new(Points(0.0), Points(0.0))),
            style: Box::default(),
            live: None,
            text: None,
            image: None,
            canvas: None,
            shader: None,
            kind: ViewKind::View,
            placed: false,
            scroll: None,
            input: None,
            header_visible: false,
            header_titled: false,
            gpu: None,
            webgpu: None,
        }
    }
}

impl Scene {
    /// A scene for `viewport` points at `pixel_ratio` device pixels per point.
    ///
    /// # Panics
    ///
    /// When `pixel_ratio` is not a positive, finite number.
    pub fn new(viewport: Size<Points>, pixel_ratio: f32) -> Self {
        assert!(pixel_ratio.is_finite() && pixel_ratio > 0.0, "pixel ratio takes a positive number");
        Self {
            viewport,
            pixel_ratio,
            background: nsh_core::Color::BLACK,
            nodes: HashMap::new(),
            roots: Vec::new(),
            animator: Animator::default(),
            animated: HashMap::new(),
            canvas_values: HashMap::new(),
            rtl: false,
            stats: SceneStats::default(),
            screens: Vec::new(),
            new_shaders: Vec::new(),
            now: 0.0,
            layout: None,
            created: HashSet::new(),
            next_private: FIRST_PRIVATE_ID,
            scroll_ids: BTreeSet::new(),
            content_changed: Vec::new(),
            gpu_changes: Vec::new(),
        }
    }

    /// The layout size in points.
    pub fn viewport(&self) -> Size<Points> {
        self.viewport
    }

    /// Device pixels per point.
    pub fn pixel_ratio(&self) -> f32 {
        self.pixel_ratio
    }

    /// The size of this scene's surface in whole device pixels.
    pub fn device_size(&self) -> (u32, u32) {
        (
            (self.viewport.width.0 * self.pixel_ratio).round() as u32,
            (self.viewport.height.0 * self.pixel_ratio).round() as u32,
        )
    }

    /// The clear color behind the roots.
    pub fn background(&self) -> nsh_core::Color {
        self.background
    }

    /// Replace the clear color.
    pub fn set_background(&mut self, background: nsh_core::Color) {
        self.background = background;
    }

    /// Apply one commit's mount items.
    ///
    /// A `LayoutAnimation` item covers the frames, insertions and removals after it in this batch.
    pub fn apply(&mut self, batch: &MountBatch) {
        self.stats.batches += 1;
        self.stats.items += batch.items.len() as u64;
        for item in &batch.items {
            self.animator.apply(item);
            self.apply_item(item);
        }
        self.layout = None;
        self.created.clear();
        self.pull_back_content();
    }

    /// Content that shrank past its offset pulls the offset back, once the batch that shrank it is applied.
    fn pull_back_content(&mut self) {
        for id in std::mem::take(&mut self.content_changed) {
            let Some(node) = self.nodes.get_mut(&id) else {
                continue;
            };
            let viewport = node.frame.size;
            if let Some(scroll) = node.scroll.as_deref_mut() {
                scroll.offset = scroll.shown(viewport);
            }
        }
    }

    /// Advance to `seconds` (from the scene's start) and return the animations that finished since
    /// the last tick.
    ///
    /// Each node's style transition, keyframe animation, layout move and leave is stepped through its
    /// [`Live`], which takes milliseconds, at `seconds * 1000`; then the animation graph ticks. A node
    /// that finished leaving is deleted here, with its subtree.
    pub fn tick(&mut self, seconds: f64) -> Vec<Finished> {
        self.now = seconds;
        for node in self.nodes.values_mut() {
            if let Some(shader) = node.shader.as_deref_mut() {
                shader.tick(seconds);
            }
        }
        let now = seconds * 1000.0;
        let mut removed = Vec::new();
        {
            let Scene { nodes, animator, scroll_ids, .. } = self;
            for (&id, node) in nodes.iter_mut() {
                if let Some(live) = node.live.as_mut() {
                    if live.step(now, &mut node.frame, &mut node.style).removed {
                        removed.push(id);
                    }
                    if live.idle() {
                        node.live = None;
                    }
                }
            }
            // The eased scroll offsets, in id order, so the animator's writes do not depend on the map's order.
            for &id in scroll_ids.iter() {
                let Some(node) = nodes.get_mut(&id) else {
                    continue;
                };
                let viewport = node.frame.size;
                if let Some(scroll) = node.scroll.as_deref_mut()
                    && scroll.step(now)
                {
                    animator.scrolled(id, scroll.reported(viewport));
                }
            }
        }
        self.animator.tick(seconds);
        self.write_component_props();
        removed.sort_unstable();
        for id in removed {
            if self.nodes.contains_key(&id) {
                self.delete(id);
            }
        }
        std::mem::take(&mut self.animator.finished)
    }

    /// True while a graph animation, style transition, keyframe animation, layout move or scroll runs.
    pub fn is_animating(&self) -> bool {
        self.animator.animating()
            || self.nodes.values().any(|node| {
                node.live.as_ref().is_some_and(|live| !live.idle())
                    || node.scroll.as_ref().is_some_and(|scroll| scroll.moving.is_some())
            })
    }

    /// The scroll views whose offset, content or applied requests changed since the last call, by id.
    ///
    /// Each one is reported once per change, for the engine to answer `onScroll` and mount the list
    /// cells that come into view.
    pub fn take_scroll_events(&mut self) -> Vec<ScrollEvent> {
        let mut out = Vec::new();
        for &id in &self.scroll_ids {
            let Some(node) = self.nodes.get_mut(&id) else {
                continue;
            };
            let viewport = node.frame.size;
            let Some(scroll) = node.scroll.as_deref_mut() else {
                continue;
            };
            let event = ScrollEvent {
                id,
                offset: scroll.reported(viewport),
                content: scroll.content,
                viewport,
                applied: scroll.applied,
            };
            if scroll.told != Some(event) {
                scroll.told = Some(event);
                out.push(event);
            }
        }
        out
    }

    /// The GPU view changes since the last call, in the order the scene applied them.
    pub fn take_gpu_changes(&mut self) -> Vec<GpuChange> {
        std::mem::take(&mut self.gpu_changes)
    }

    /// The GPU views with a renderer that are in the tree, by id: each one's box in points, and the pixels per point.
    /// A view that is leaving the tree is listed until it is deleted.
    pub fn gpu_views(&self) -> Vec<(u32, Size<Points>, f32)> {
        let mut views: Vec<_> = self
            .nodes
            .iter()
            .filter_map(|(id, node)| {
                let gpu = node.gpu.as_deref().filter(|gpu| gpu.source.is_some())?;
                self.attached(*id).then_some((gpu.key, node.frame.size, self.pixel_ratio))
            })
            .collect();
        views.sort_by_key(|(id, _, _)| *id);
        views
    }

    pub fn webgpu_views(&self) -> Vec<u32> {
        let mut contexts: Vec<u32> = self
            .nodes
            .iter()
            .filter(|(id, _)| self.attached(**id))
            .filter_map(|(_, node)| node.webgpu?.context)
            .collect();
        contexts.sort_unstable();
        contexts
    }

    fn component(&mut self, item: &MountItem, id: u32, name: &str) {
        match self.nodes.get_mut(&id) {
            Some(node) if name == WEBGPU_CANVAS => node.webgpu = Some(node.webgpu.unwrap_or_default()),
            _ => self.drop_item(item),
        }
    }

    /// Queues the removal of a node's GPU view, when it has a renderer.
    fn unregister_gpu(&mut self, node: &Node) {
        if let Some(gpu) = node.gpu.as_deref().filter(|gpu| gpu.source.is_some()) {
            self.gpu_changes.push(GpuChange::Remove { id: gpu.key });
        }
    }

    /// A GPU view's renderer (`MountItem::GpuView`). A renderer set on a node's id takes it from a view that is
    /// leaving the tree under a private id, which lets go of its renderer.
    fn gpu_view(&mut self, item: &MountItem, id: u32, source: Option<&nsh_core::gpu::GpuSource>) {
        if !self.nodes.contains_key(&id) {
            self.drop_item(item);
            return;
        }
        if source.is_some() {
            let leaving: Vec<u32> = self
                .nodes
                .iter()
                .filter(|(other, node)| {
                    **other != id && node.gpu.as_deref().is_some_and(|gpu| gpu.key == id && gpu.source.is_some())
                })
                .map(|(other, _)| *other)
                .collect();
            if !leaving.is_empty() {
                for other in leaving {
                    if let Some(gpu) = self.nodes.get_mut(&other).and_then(|node| node.gpu.as_deref_mut()) {
                        gpu.source = None;
                    }
                }
                self.gpu_changes.push(GpuChange::Remove { id });
            }
        }
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        let had_renderer = node.gpu.as_deref().is_some_and(|gpu| gpu.source.is_some());
        node.gpu = Some(Box::new(GpuNode { key: id, source: source.cloned() }));
        match source {
            Some(source) => self.gpu_changes.push(GpuChange::Set { id, source: Some(source.clone()) }),
            None => {
                if had_renderer {
                    self.gpu_changes.push(GpuChange::Remove { id });
                }
                self.drop_item(item);
            }
        }
    }

    /// Props of a node (`MountItem::ComponentProps`): a GPU view with a renderer gets them as a `GpuChange::Props`.
    /// The core sends a view's `GpuView` item before its props, and all of them again when its renderer changes.
    fn component_props(&mut self, item: &MountItem, id: u32, props: &[(Arc<str>, Option<nsh_core::JsonValue>)]) {
        if let Some(canvas) = self.nodes.get_mut(&id).and_then(|node| node.webgpu.as_mut()) {
            for (name, value) in props {
                if &**name == "contextId" {
                    canvas.context =
                        value.as_ref().and_then(|value| value.as_u64()).and_then(|id| u32::try_from(id).ok());
                }
            }
            return;
        }
        let renderer = self
            .nodes
            .get(&id)
            .and_then(|node| node.gpu.as_deref())
            .filter(|gpu| gpu.source.is_some())
            .map(|gpu| gpu.key);
        match renderer {
            Some(key) => self.gpu_changes.push(GpuChange::Props { id: key, props: props.to_vec() }),
            None => self.drop_item(item),
        }
    }

    /// The animated props that changed at this tick: a GPU view's become a `GpuChange::Number` or `Color`, once per
    /// change. Other nodes' are written and dropped.
    fn write_component_props(&mut self) {
        let Scene { nodes, animator, gpu_changes, .. } = self;
        animator.write_components(
            |id| nodes.contains_key(&id).then_some(id),
            |id, name, value| {
                let Some(gpu) = nodes.get(&id).and_then(|node| node.gpu.as_deref()).filter(|gpu| gpu.source.is_some())
                else {
                    return;
                };
                let change = match value {
                    nsh_core::animation::AnimatedPropValue::Number(value) => {
                        GpuChange::Number { id: gpu.key, name: name.into(), value }
                    }
                    nsh_core::animation::AnimatedPropValue::Color(argb) => {
                        GpuChange::Color { id: gpu.key, name: name.into(), color: argb_color(argb) }
                    }
                    _ => return,
                };
                gpu_changes.push(change);
            },
        );
    }

    /// Whether the surface lays out right to left.
    pub fn is_rtl(&self) -> bool {
        self.rtl
    }

    /// The debugging counters.
    pub fn stats(&self) -> &SceneStats {
        &self.stats
    }

    /// The number of live nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True when no node is mounted.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The tree's node ids in paint order, depth first (for debugging and tests).
    pub fn paint_order(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.nodes.len());
        for root in &self.roots {
            self.collect_order(*root, &mut out);
        }
        out
    }

    fn collect_order(&self, id: u32, out: &mut Vec<u32>) {
        if let Some(node) = self.nodes.get(&id) {
            out.push(id);
            for child in &node.children {
                self.collect_order(*child, out);
            }
        }
    }

    /// Build the frame for the current animation time.
    ///
    /// Evaluates every animation binding first, so the list reflects the last [`Scene::tick`].
    pub fn display_list(&mut self) -> DisplayList {
        let mut shader_writes = Vec::new();
        {
            let Scene { nodes, animated, animator, canvas_values, .. } = self;
            animator.write(
                |id| nodes.contains_key(&id).then_some(id),
                |id, values, canvas| {
                    animated.insert(id, values);
                    if let Some(drawing) = nodes.get(&id).and_then(|node| node.canvas.as_ref()) {
                        canvas_values.insert(id, canvas_slot_values(drawing.slots.len(), canvas));
                    }
                    if !canvas.is_empty() && nodes.get(&id).is_some_and(|node| node.shader.is_some()) {
                        shader_writes.push((id, canvas.to_vec()));
                    }
                },
            );
        }
        for (id, writes) in shader_writes {
            if let Some(shader) = self.nodes.get_mut(&id).and_then(|node| node.shader.as_deref_mut()) {
                shader.write(&writes);
            }
        }
        let size = DSize::new(self.viewport.width.0 * self.pixel_ratio, self.viewport.height.0 * self.pixel_ratio);
        let mut list = DisplayList::new(size, self.pixel_ratio, Rgba::from_color(self.background));
        match self.screen_item() {
            Some(item) => {
                if item.shader.inputs().contains(nsh_core::shader::ShaderInput::Backdrop) {
                    list.push(DisplayItem::ShaderBackdrop { item: without_from(&item) });
                }
                list.push(DisplayItem::SaveLayerShader { item });
                self.paint_roots(&mut list);
                list.push(DisplayItem::RestoreLayer);
            }
            None => self.paint_roots(&mut list),
        }
        list
    }

    /// The (node, source revision) of each fill or effect mounted since the last call, sorted by node id.
    pub fn take_new_shaders(&mut self) -> Vec<(u32, u64)> {
        let mut shaders = std::mem::take(&mut self.new_shaders);
        shaders.sort_by_key(|(id, _)| *id);
        shaders
    }

    /// The program of node `id`'s shader layer, if it has one.
    pub fn shader_program(&self, id: u32) -> Option<nsh_core::shader::Shader> {
        self.nodes.get(&id)?.shader.as_deref()?.program()
    }

    /// The roots, in paint order.
    fn paint_roots(&self, list: &mut DisplayList) {
        for root in &self.roots {
            self.paint_node(*root, list, None);
        }
    }

    /// The last screen mounted whose node is still in the tree, with its layer at this frame: it draws over the whole
    /// surface. An id a leave animation left behind does not hide the screen before it.
    fn screen_layer(&self) -> Option<(ShaderItem, u8)> {
        let id = *self.screens.iter().rev().find(|id| self.nodes.contains_key(id))?;
        let node = self.nodes.get(&id)?;
        // Points: the surface's size in the layout, as the box of a screen layer.
        let size = DSize::new(self.viewport.width.0, self.viewport.height.0);
        let (mut item, levels) = node.shader.as_deref()?.layer_item(self.now, size, self.pixel_ratio)?;
        item.clear = Rgba::from_color(self.background);
        Some((item, levels))
    }

    fn screen_item(&self) -> Option<ShaderItem> {
        self.screen_layer().map(|(item, _)| item)
    }

    /// The whole screen as a list, the picture a screen transition takes before its change: as it shows now,
    /// inside the screen's running transition when there is one.
    fn record_screen(&self) -> (Arc<DisplayList>, u8) {
        let size = DSize::new(self.viewport.width.0 * self.pixel_ratio, self.viewport.height.0 * self.pixel_ratio);
        let mut list = DisplayList::new(size, self.pixel_ratio, Rgba::from_color(self.background));
        let running = self.screen_layer().filter(|(item, levels)| item.from.is_some() && *levels < MAX_FROM_LEVELS);
        match running {
            Some((item, levels)) => {
                list.push(DisplayItem::SaveLayerShader { item });
                self.paint_roots(&mut list);
                list.push(DisplayItem::RestoreLayer);
                (Arc::new(list), levels + 1)
            }
            None => {
                self.paint_roots(&mut list);
                (Arc::new(list), 0)
            }
        }
    }

    /// A node's children in the node's own space, the picture a transition takes before its change: as they
    /// show now, inside the node's running transition when there is one.
    fn record_children(&self, id: u32) -> (Arc<DisplayList>, u8) {
        let size = DSize::new(self.viewport.width.0 * self.pixel_ratio, self.viewport.height.0 * self.pixel_ratio);
        let mut list = DisplayList::new(size, self.pixel_ratio, Rgba::TRANSPARENT);
        let Some(node) = self.nodes.get(&id) else {
            return (Arc::new(list), 0);
        };
        let frame = node.frame;
        let running = node
            .shader
            .as_deref()
            .and_then(|s| s.layer_item(self.now, DSize::new(frame.size.width.0, frame.size.height.0), self.pixel_ratio))
            .filter(|(item, levels)| item.from.is_some() && *levels < MAX_FROM_LEVELS);
        match running {
            Some((item, levels)) => {
                list.push(DisplayItem::SaveLayerShader { item });
                self.paint_children(node, frame, &mut list);
                list.push(DisplayItem::RestoreLayer);
                (Arc::new(list), levels + 1)
            }
            None => {
                self.paint_children(node, frame, &mut list);
                (Arc::new(list), 0)
            }
        }
    }

    fn apply_item(&mut self, item: &MountItem) {
        match item {
            MountItem::Create { id, kind } => {
                self.stats.created += 1;
                self.scroll_ids.remove(id);
                // A duplicate creation replaces the node; its children would otherwise be orphaned.
                if self.nodes.contains_key(id) {
                    self.detach(*id);
                    if let Some(old) = self.nodes.remove(id) {
                        self.unregister_gpu(&old);
                        self.animated.remove(id);
                        self.canvas_values.remove(id);
                        for child in old.children {
                            self.delete(child);
                        }
                    }
                }
                let mut node = Node { kind: *kind, ..Node::default() };
                match kind {
                    ViewKind::Scroll => {
                        node.scroll = Some(Box::default());
                        self.scroll_ids.insert(*id);
                    }
                    ViewKind::Input => node.input = Some(Box::default()),
                    _ => {}
                }
                self.nodes.insert(*id, node);
                self.created.insert(*id);
            }
            MountItem::Insert { parent, child, before } => {
                if !self.insert(*parent, *child, *before) {
                    self.drop_item(item);
                }
            }
            MountItem::Remove { id } => self.remove_node(*id),
            MountItem::Delete { id } => self.delete_node(*id),
            MountItem::Frame { id, frame } => {
                let navigated = self.is_navigated(*id);
                // A view made in this batch is placed where it is: its first frame does not move.
                let created = self.created.contains(id);
                let update = self.layout.and_then(|layout| layout.update).filter(|_| !navigated && !created);
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                // A move already heading to this frame goes on, with or without a transition in this batch: it is not
                // restarted (Windows returns here too).
                if node.live.as_ref().and_then(Live::frame_target) == Some(*frame) {
                    return;
                }
                match update {
                    // A view laid out before moves on from the frame it shows now, which may be part way
                    // through an earlier move.
                    Some(transition) if node.frame != Bounds::default() => {
                        node.live.get_or_insert_with(Live::default).move_frame(node.frame, *frame, transition);
                    }
                    _ => {
                        node.frame = *frame;
                        if let Some(live) = node.live.as_mut() {
                            live.stop_frame();
                        }
                    }
                }
            }
            MountItem::ViewStyle { id, style } => {
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                if unsupported_style(style) {
                    self.stats.unsupported_effects += 1;
                    self.stats.note_view("unsupported style effects", *id);
                }
                let mut next = style.clone();
                match transition::restyle(&node.style, &mut next, false) {
                    Some(restyle) => node.live.get_or_insert_with(Live::default).restyle(restyle),
                    None => {
                        if let Some(live) = node.live.as_mut() {
                            live.stop_style();
                        }
                    }
                }
                node.style = next;
            }
            MountItem::Text { id, text, layout, content } => {
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                if let Some(old) = &node.text {
                    let recolor = transition::recolor(&old.text, text, &node.style, false);
                    if recolor.starts() {
                        node.live.get_or_insert_with(Live::default).recolor(recolor);
                    } else if let Some(live) = node.live.as_mut() {
                        live.recolor(recolor);
                    }
                }
                node.text = Some(TextRecord { text: Arc::clone(text), layout: layout.clone(), content: *content });
            }
            MountItem::Image { id, source, resize_mode, options } => {
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                let data = source.as_ref().and_then(|s| s.data.as_ref()).map(|d| Arc::from(d.bytes()));
                // The bytes live in `data`; the source keeps only its key and size.
                let source = source.as_ref().map(|source| ImageSource { data: None, ..source.clone() });
                node.image = Some(ImageRecord { source, resize_mode: *resize_mode, options: options.clone(), data });
            }
            MountItem::LayoutDirection { rtl } => self.rtl = *rtl,
            MountItem::Canvas { id, drawing } => {
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                node.canvas = Some(Arc::clone(drawing));
            }
            MountItem::Shader { id, layer } => {
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                let fresh = node.shader.get_or_insert_with(Default::default).set_layer(layer.clone());
                if let Some(revision) = fresh {
                    self.new_shaders.push((*id, revision));
                }
                let screen =
                    layer.as_ref().is_some_and(|l| matches!(l.role, ShaderRole::Screen | ShaderRole::ScreenTransition));
                match (screen, self.screens.contains(id)) {
                    (true, false) => self.screens.push(*id),
                    (false, true) => self.screens.retain(|s| *s != *id),
                    _ => {}
                }
            }
            MountItem::ShaderTransition { id, duration } => {
                let role = self.nodes.get(id).and_then(|node| node.shader.as_deref()).and_then(ShaderNode::role);
                let Some(role) = role else {
                    self.drop_item(item);
                    return;
                };
                let (from, levels) = match role {
                    ShaderRole::ScreenTransition => self.record_screen(),
                    _ => self.record_children(*id),
                };
                if let Some(node) = self.nodes.get_mut(id) {
                    let shader = node.shader.get_or_insert_with(Default::default);
                    shader.queue_transition(from, duration.as_secs_f64(), levels);
                }
            }
            MountItem::LayoutAnimation(layout) => self.layout = Some(*layout),
            MountItem::ScrollConfig { id, horizontal, mirrored, .. } => {
                if !self.with_scroll(*id, |scroll, _| {
                    scroll.horizontal = *horizontal;
                    // Mirroring only applies to a horizontal list, as in the core.
                    scroll.mirrored = *mirrored && *horizontal;
                }) {
                    self.drop_item(item);
                }
            }
            MountItem::ScrollContent { id, size } => {
                if self.with_scroll(*id, |scroll, _| scroll.content = *size) {
                    // Content that shrank pulls its offset back once this batch is applied.
                    self.content_changed.push(*id);
                } else {
                    self.drop_item(item);
                }
            }
            MountItem::ScrollBehavior { id, behavior } => {
                if !self.with_scroll(*id, |scroll, _| scroll.inset = behavior.content_inset) {
                    self.drop_item(item);
                }
            }
            MountItem::ScrollBy { id, dx, dy } => {
                if !self.with_scroll(*id, |scroll, _| scroll.scroll_by(*dx, *dy)) {
                    self.drop_item(item);
                }
            }
            MountItem::StickyCells { id, cells } => {
                if !self.with_scroll(*id, |scroll, _| scroll.sticky = cells.clone()) {
                    self.drop_item(item);
                }
            }
            MountItem::Input { id, config } => {
                if !self.with_input(*id, |input| input.config = Some(config.clone())) {
                    self.drop_item(item);
                }
            }
            MountItem::InputValue { id, text, .. } => {
                if !self.with_input(*id, |input| input.text = text.clone()) {
                    self.drop_item(item);
                }
            }
            MountItem::InputContent { id, content } => {
                if !self.with_input(*id, |input| input.content = Some(*content)) {
                    self.drop_item(item);
                }
            }
            MountItem::Command { id, command } => match command {
                Command::ScrollTo { x, y, animated } => {
                    if !self.with_scroll(*id, |scroll, viewport| scroll.scroll_to(*x, *y, viewport, *animated)) {
                        self.drop_item(item);
                    }
                }
                // Nothing a video shows depends on these: the platform answers them, reads them back, or
                // the core resolves them into the scroll requests above before they are mounted.
                Command::Focus
                | Command::Blur
                | Command::ClearSelection
                | Command::SelectAll
                | Command::LayoutAnimation(_)
                | Command::ExitApp
                | Command::SetAppUrl(_)
                | Command::PushAppUrl(_)
                | Command::Back
                | Command::Reload
                | Command::GoBack
                | Command::GoForward
                | Command::StopLoading
                | Command::InjectJavaScript(_)
                | Command::Evaluate { .. }
                | Command::CancelEvaluate { .. }
                | Command::PostMessage { .. }
                | Command::SendInput { .. }
                | Command::Load { .. }
                | Command::Seek { .. }
                | Command::ScrollToIndex { .. }
                | Command::ZoomTo { .. }
                | Command::Reveal { .. }
                | Command::ScrollToEnd { .. }
                | Command::StatusBar { .. }
                | Command::Tokens { .. }
                | Command::TextLocale { .. }
                | Command::SetStatusBar { .. }
                | Command::Dialog { .. }
                | Command::CloseDialog { .. }
                | Command::SetJsResponder { .. }
                | Command::ClearJsResponder
                | Command::CancelPress
                | Command::SetSelection { .. }
                | Command::InsertText { .. }
                | Command::CommitComposition
                | Command::Announce { .. }
                | Command::PerfMonitor { .. }
                | Command::PerfMonitorMode { .. }
                | Command::ImageInfo { .. }
                | Command::AccessibilityFocus
                | Command::Measure { .. }
                | Command::MeasureScrollPosition { .. }
                | Command::SetClipboard { .. }
                | Command::SetClipboardItem { .. }
                | Command::ReadClipboard { .. }
                | Command::SetClipboardImage { .. }
                | Command::ReadClipboardImage { .. }
                | Command::ReadClipboardFiles { .. }
                | Command::PickImages { .. }
                | Command::PickFiles { .. }
                | Command::OpenUrl { .. }
                | Command::OpenAppSettings { .. }
                | Command::PickScreenColor { .. }
                | Command::RenderCanvas { .. }
                | Command::FileRequest { .. }
                | Command::Audio(_)
                | Command::Notification(_)
                | Command::Haptic { .. }
                | Command::Orientations { .. }
                | Command::Desktop(_)
                | Command::HostCall { .. }
                | Command::HostPost { .. }
                | Command::Native { .. }
                | Command::OpenEditMenu { .. }
                | Command::CloseEditMenu
                | Command::WebViewRequest { .. } => {}
            },
            // Animated by the animator, which the scene feeds with every batch item.
            MountItem::Animation(_) | MountItem::AnimationBindings { .. } => {}
            // A screen's header is the platform's: a video shows none, so it counts the headers it would have shown.
            MountItem::ScreenConfig { id, config } => {
                // content_background paints the window's own color under the page. A video's surface is already that
                // color (the clear color), so nothing is drawn for it.
                if let Some(node) = self.nodes.get_mut(id) {
                    node.header_visible = config.header_visible;
                    node.header_titled = config.title.is_some();
                }
                self.note_header(*id);
            }
            // Nothing a video shows depends on these.
            MountItem::TreeOrder(_)
            | MountItem::TrackStates { .. }
            | MountItem::ProjectStates { .. }
            | MountItem::Overflow { .. }
            | MountItem::Events { .. }
            | MountItem::Appearance { .. }
            | MountItem::Keymap(_)
            | MountItem::Refreshing { .. }
            | MountItem::Gestures { .. }
            | MountItem::ViewProps { .. }
            | MountItem::AccessibilityLabel { .. }
            | MountItem::ModalConfig { .. }
            | MountItem::NavShader { .. }
            | MountItem::ShaderInput { .. }
            | MountItem::ComponentPropSlots { .. } => {}
            MountItem::GpuView { id, source } => self.gpu_view(item, *id, source.as_ref()),
            MountItem::ComponentProps { id, props } => self.component_props(item, *id, props),
            // Native content a video cannot draw: counted, so the render can say so.
            MountItem::Component { id, name } => self.component(item, *id, name),
            MountItem::NativeProps { .. } => self.drop_item(item),
        }
    }

    fn drop_item(&mut self, item: &MountItem) {
        let kind = variant_name(item);
        *self.stats.ignored.entry(kind).or_default() += 1;
        if let Some(id) = native_view(item) {
            self.stats.note_view(kind, id);
        }
    }

    /// Applies `f` to the scroll record of `id` and feeds its offset to the animator; false when `id` is
    /// not a scroll view.
    fn with_scroll(&mut self, id: u32, f: impl FnOnce(&mut ScrollRecord, Size<Points>)) -> bool {
        let Some(node) = self.nodes.get_mut(&id) else {
            return false;
        };
        let viewport = node.frame.size;
        let Some(scroll) = node.scroll.as_deref_mut() else {
            return false;
        };
        f(scroll, viewport);
        self.animator.scrolled(id, scroll.reported(viewport));
        true
    }

    /// Applies `f` to the input record of `id`; false when `id` is not an input.
    fn with_input(&mut self, id: u32, f: impl FnOnce(&mut InputRecord)) -> bool {
        match self.nodes.get_mut(&id).and_then(|node| node.input.as_deref_mut()) {
            Some(input) => {
                f(input);
                true
            }
            None => false,
        }
    }

    /// Whether `id` is a screen, header item, input accessory or modal, or a child of a stack: the
    /// navigation the platform animates itself, so the layout transitions leave it alone.
    fn is_navigated(&self, id: u32) -> bool {
        let Some(node) = self.nodes.get(&id) else {
            return false;
        };
        matches!(
            node.kind,
            ViewKind::Stack | ViewKind::Screen | ViewKind::Modal | ViewKind::HeaderItem | ViewKind::InputAccessory
        ) || node.parent.and_then(|parent| self.nodes.get(&parent)).is_some_and(|parent| parent.kind == ViewKind::Stack)
    }

    /// True when `id` is in the tree: under a parent, or a root.
    fn attached(&self, id: u32) -> bool {
        self.nodes.get(&id).is_some_and(|node| node.parent.is_some()) || self.roots.contains(&id)
    }

    /// Inserts `child` under `parent`; false when the ids are unknown or that would build a cycle.
    fn insert(&mut self, parent: u32, child: u32, before: Option<u32>) -> bool {
        if parent == child || !self.nodes.contains_key(&child) {
            return false;
        }
        if parent != ROOT_ID && !self.nodes.contains_key(&parent) {
            return false;
        }
        // Inserting an ancestor under its descendant would make the tree cyclic.
        let mut cursor = Some(parent);
        while let Some(id) = cursor {
            if id == child {
                return false;
            }
            cursor = self.nodes.get(&id).and_then(|node| node.parent);
        }
        self.detach(child);
        if parent == ROOT_ID {
            let at = before.and_then(|b| self.roots.iter().position(|x| *x == b)).unwrap_or(self.roots.len());
            self.roots.insert(at, child);
            if let Some(node) = self.nodes.get_mut(&child) {
                node.parent = None;
            }
        } else {
            let node = self.nodes.get_mut(&parent).expect("checked above");
            let at = before.and_then(|b| node.children.iter().position(|x| *x == b)).unwrap_or(node.children.len());
            node.children.insert(at, child);
            if let Some(node) = self.nodes.get_mut(&child) {
                node.parent = Some(parent);
            }
        }
        // Only the root of a new subtree appears: its children arrive under a parent created in the same batch.
        let appear = if self.created.contains(&parent) || self.is_navigated(child) {
            None
        } else {
            self.layout.and_then(|layout| layout.create)
        };
        if let Some(node) = self.nodes.get_mut(&child) {
            if let Some(live) = node.live.as_mut().filter(|live| live.dying()) {
                live.revive();
            }
            let first = !std::mem::replace(&mut node.placed, true);
            if let Some(transition) = appear.filter(|_| first) {
                node.live.get_or_insert_with(Live::default).appear(transition);
            }
        }
        if self.nodes.get(&child).is_some_and(|n| n.kind == ViewKind::HeaderItem) {
            self.note_header(parent);
        }
        true
    }

    /// Counts screen `id` as showing a native header when it shows one with a title or with header items. A
    /// video draws no native header, so the render names the ones it left out.
    fn note_header(&mut self, id: u32) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let header_items =
            node.children.iter().any(|c| self.nodes.get(c).is_some_and(|n| n.kind == ViewKind::HeaderItem));
        if node.header_visible && (node.header_titled || header_items) {
            self.stats.note_view("Navigation header", id);
        }
    }

    fn detach(&mut self, id: u32) {
        let parent = self.nodes.get(&id).and_then(|n| n.parent);
        match parent {
            Some(parent) => {
                if let Some(node) = self.nodes.get_mut(&parent) {
                    node.children.retain(|c| *c != id);
                }
            }
            None => self.roots.retain(|c| *c != id),
        }
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = None;
        }
    }

    fn delete(&mut self, id: u32) {
        self.screens.retain(|s| *s != id);
        self.detach(id);
        self.scroll_ids.remove(&id);
        if let Some(node) = self.nodes.remove(&id) {
            self.stats.deleted += 1;
            self.animated.remove(&id);
            self.canvas_values.remove(&id);
            self.unregister_gpu(&node);
            for child in node.children {
                self.delete(child);
            }
        }
    }

    /// `Remove`: a view with a delete transition stays in the tree and animates out; any other leaves now.
    fn remove_node(&mut self, id: u32) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        if node.live.as_ref().is_some_and(Live::dying) {
            return;
        }
        match self.layout.and_then(|layout| layout.delete) {
            Some(transition) if self.attached(id) && !self.is_navigated(id) => self.disappear(id, transition),
            _ => self.detach(id),
        }
    }

    /// `Delete`: a view that is leaving keeps leaving under a private id, so its id is free; a view with a
    /// delete transition starts to leave that way; any other is deleted with its subtree.
    fn delete_node(&mut self, id: u32) {
        let mut leaving = self.nodes.get(&id).is_some_and(|node| node.live.as_ref().is_some_and(Live::dying));
        if !leaving
            && let Some(transition) = self.layout.and_then(|layout| layout.delete)
            && self.attached(id)
            && !self.is_navigated(id)
        {
            self.disappear(id, transition);
            leaving = true;
        }
        if leaving {
            self.leave(id);
        } else {
            self.delete(id);
        }
    }

    fn disappear(&mut self, id: u32, transition: LayoutTransition) {
        if let Some(node) = self.nodes.get_mut(&id) {
            node.live.get_or_insert_with(Live::default).disappear(transition);
        }
    }

    /// Re-keys the subtree of `id` where it stands, so it keeps painting until its root's animation ends.
    fn leave(&mut self, id: u32) {
        let parent = self.nodes.get(&id).and_then(|node| node.parent);
        let new = self.rekey(id, parent, false);
        match parent {
            Some(parent) => {
                if let Some(node) = self.nodes.get_mut(&parent) {
                    for child in node.children.iter_mut().filter(|child| **child == id) {
                        *child = new;
                    }
                }
            }
            None => {
                for root in self.roots.iter_mut().filter(|root| **root == id) {
                    *root = new;
                }
            }
        }
    }

    /// Moves `id` and its subtree under fresh private ids, with their animated values. A descendant that
    /// was only waiting to leave with its ancestor now does so with it.
    fn rekey(&mut self, id: u32, parent: Option<u32>, ancestor_leaves: bool) -> u32 {
        let new = self.next_private;
        self.next_private += 1;
        // A leaving view is no longer reported: its private id means nothing to the engine.
        self.scroll_ids.remove(&id);
        let mut node = self.nodes.remove(&id).expect("the caller checked the node");
        if let Some(values) = self.animated.remove(&id) {
            self.animated.insert(new, values);
        }
        if let Some(values) = self.canvas_values.remove(&id) {
            self.canvas_values.insert(new, values);
        }
        node.parent = parent;
        let children = std::mem::take(&mut node.children);
        let mut kept = Vec::with_capacity(children.len());
        for child in children {
            if self.nodes.contains_key(&child) {
                kept.push(self.rekey(child, Some(new), true));
            }
        }
        node.children = kept;
        if ancestor_leaves
            && let Some(live) = node.live.as_mut()
            && live.leaving()
        {
            live.leave_with_ancestor();
        }
        self.nodes.insert(new, node);
        new
    }

    /// The resolved slot values of canvas `id`: zero for a slot no binding has written yet.
    fn canvas_slots(&self, id: u32, count: usize) -> Vec<CanvasValue> {
        match self.canvas_values.get(&id) {
            Some(values) => values.clone(),
            None => vec![CanvasValue::Number(0.0); count],
        }
    }

    fn anim(&self, id: u32) -> Option<&AnimValues> {
        self.animated.get(&id).filter(|values| !values_are_default(values))
    }

    fn paint_node(&self, id: u32, list: &mut DisplayList, at: Option<Bounds<Points>>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        // Header items and input accessories are the platform's own views, not drawn here.
        if node.style.hidden || matches!(node.kind, ViewKind::HeaderItem | ViewKind::InputAccessory) {
            return;
        }
        let frame = at.unwrap_or(node.frame);
        let pr = self.pixel_ratio;
        let width = frame.size.width.0 * pr;
        let height = frame.size.height.0 * pr;
        if !width.is_finite() || !height.is_finite() {
            return;
        }
        // A GPU view draws under its children once it has pixels: the render fills the picture with its frame.
        let gpu = node
            .gpu
            .as_deref()
            .filter(|gpu| gpu.source.is_some() && width.round() >= 1.0 && height.round() >= 1.0)
            .map(|gpu| gpu.key);
        let webgpu =
            node.webgpu.and_then(|canvas| canvas.context).filter(|_| width.round() >= 1.0 && height.round() >= 1.0);
        let anim = self.anim(id);
        let live = node.live.as_ref();
        let opacity = (anim.and_then(|a| a.opacity).unwrap_or(node.style.opacity) * live.map_or(1.0, Live::opacity))
            .clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return;
        }
        let effects = node.style.effects.as_deref();
        let background = anim.and_then(|a| a.background).unwrap_or(node.style.background_color);
        let draws_box = !background.is_transparent()
            || effective_borders(&node.style, anim).is_visible()
            || node.style.outline.is_visible()
            || effects.is_some_and(|e| {
                !e.box_shadows.is_empty() || !e.background_images.is_empty() || !e.backdrop_filters.is_empty()
            });
        if !draws_box
            && !node.shader.as_deref().is_some_and(ShaderNode::draws)
            && node.text.is_none()
            && node.image.is_none()
            && node.canvas.is_none()
            && node.input.is_none()
            && node.children.is_empty()
            && gpu.is_none()
            && webgpu.is_none()
        {
            return;
        }

        let local = local_matrix(node, frame, anim, live.and_then(Live::extra), pr);
        if node.style.backface_hidden && faces_away(&local, width, height) {
            return;
        }
        let rect = Rect::new(0.0, 0.0, width, height);
        let radii = resolved_radii(&node.style, width, height, pr);
        // A scroll view clips its content as overflow: hidden does.
        let clips = node.style.overflow_hidden || node.scroll.is_some();

        list.push(DisplayItem::Save);
        let (x, y) = (frame.origin.x.0 * pr, frame.origin.y.0 * pr);
        if local.is_identity() {
            if x != 0.0 || y != 0.0 {
                list.push(DisplayItem::Translate { x, y });
            }
        } else {
            list.push(DisplayItem::Concat(local));
        }
        // Set before the layers, so their composites are cut by it; a blur still runs on the clipped content.
        if let Some(clip) = effects.and_then(|e| e.clip_path.as_ref()) {
            list.push(DisplayItem::ClipPath { shape: inset_shape(clip, width, height, pr) });
        }
        let masks: Vec<Paint> = effects
            .map(|e| e.mask_images.iter().filter_map(|gradient| gradient_paint(gradient, rect, pr)).collect())
            .unwrap_or_default();
        // The backdrop is what is behind the element, so it is drawn outside the opacity layer; the
        // element's opacity and masks apply to it inside its own layer.
        let backdrop = effects.map_or_else(Vec::new, |e| layer_filters(&e.backdrop_filters, pr));
        if !backdrop.is_empty() {
            list.push(DisplayItem::Save);
            push_clip(list, rect, radii, node.style.continuous_corners);
            list.push(DisplayItem::BackdropFilter { filters: backdrop, alpha: opacity });
            if !masks.is_empty() {
                push_mask(list, rect, masks.clone());
            }
            list.push(DisplayItem::Restore);
            list.push(DisplayItem::Restore);
        }
        // One layer carries the opacity, the blend mode and the mask, in CSS's order.
        let blend = node.style.blend_mode;
        let group = blend != BlendMode::Normal || !masks.is_empty();
        let alpha_layer = group || opacity < 1.0;
        if group {
            list.push(DisplayItem::SaveLayerBlend { alpha: opacity, blend: LayerBlend::Css(blend) });
        } else if alpha_layer {
            list.push(DisplayItem::SaveLayerAlpha { alpha: opacity });
        }
        let filters = effects.map_or_else(Vec::new, |e| layer_filters(&e.filters, pr));
        let filtered = !filters.is_empty();
        if filtered {
            list.push(DisplayItem::SaveLayerFilter { filters });
        }

        let shader = node
            .shader
            .as_deref()
            .and_then(|s| s.item(self.now, DSize::new(frame.size.width.0, frame.size.height.0), pr));
        // A program that reads what is behind its box takes that picture before the box draws.
        if let Some(item) = shader.as_ref().filter(|item| {
            matches!(item.role, ShaderRole::Fill | ShaderRole::Effect | ShaderRole::Transition)
                && item.shader.inputs().contains(ShaderInput::Backdrop)
        }) {
            list.push(DisplayItem::ShaderBackdrop { item: without_from(item) });
        }
        self.paint_box(node, anim, rect, radii, pr, list);
        let mut layer = None;
        match shader {
            Some(item) if item.role == ShaderRole::Fill => list.push(DisplayItem::ShaderFill { item, radii }),
            Some(item) if matches!(item.role, ShaderRole::Effect | ShaderRole::Transition) => layer = Some(item),
            _ => {}
        }
        let pictures = gpu
            .map(|key| format!("{GPU_VIEW_PREFIX}{key}"))
            .into_iter()
            .chain(webgpu.map(|context| format!("{WEBGPU_VIEW_PREFIX}{context}")));
        for key in pictures {
            list.push(DisplayItem::Image(ImageItem {
                rect,
                radii,
                key: Arc::from(key),
                data: None,
                fit: ImageFit::Stretch,
                natural_size: None,
                position_x: AxisPosition::CENTER,
                position_y: AxisPosition::CENTER,
                opacity: 1.0,
                tint: None,
                blur: 0.0,
                pixels: None,
            }));
        }
        let outline = outline_item(&node.style, rect, radii, pr);
        // With an outline or masks, the overflow clip closes before them, so they are not cut by it.
        let scoped = clips && (outline.is_some() || !masks.is_empty());
        if clips {
            if scoped {
                list.push(DisplayItem::Save);
            }
            // CSS clips the element's content, not its own background, border or shadow.
            push_clip(list, rect, radii, node.style.continuous_corners);
        }
        if let Some(text) = &node.text {
            let color = anim.and_then(|a| a.color).or_else(|| live.and_then(Live::text_color)).map(Rgba::from_color);
            list.push(DisplayItem::Text(TextItem {
                origin: DPoint::new(text.content.origin.x.0 * pr, text.content.origin.y.0 * pr),
                size: DSize::new(text.content.size.width.0 * pr, text.content.size.height.0 * pr),
                scale: pr,
                layout: text.layout.clone(),
                text: Arc::clone(&text.text),
                color,
                opacity: 1.0,
                center_y: false,
            }));
        }
        if let Some(input) = node.input.as_deref()
            && let Some((clip, item)) = input_text(input, frame.size, pr, anim.and_then(|a| a.color))
        {
            list.push(DisplayItem::Save);
            list.push(DisplayItem::ClipRect(clip));
            list.push(DisplayItem::Text(item));
            list.push(DisplayItem::Restore);
        }
        if let Some(image) = &node.image
            && let Some(source) = &image.source
        {
            let natural = source.size.map(|s| DSize::new(s.width.0 * pr, s.height.0 * pr));
            list.push(DisplayItem::Image(ImageItem {
                rect,
                radii,
                key: Arc::clone(&source.uri),
                data: image.data.clone(),
                fit: image_fit(image.resize_mode),
                natural_size: natural,
                position_x: axis_position(image.options.position.x, pr),
                position_y: axis_position(image.options.position.y, pr),
                opacity: 1.0,
                tint: node.style.tint_color.map(Rgba::from_color),
                blur: image.options.blur_radius.0 * pr,
                pixels: None,
            }));
        }
        if let Some(drawing) = &node.canvas {
            list.push(DisplayItem::Canvas(CanvasItem {
                size: DSize::new(width, height),
                pixel_ratio: pr,
                drawing: Arc::clone(drawing),
                slots: self.canvas_slots(id, drawing.slots.len()),
                rtl: self.rtl,
            }));
        }
        let layered = layer.is_some();
        if let Some(item) = layer {
            list.push(DisplayItem::SaveLayerShader { item });
        }
        self.paint_children(node, frame, list);
        if layered {
            list.push(DisplayItem::RestoreLayer);
        }
        if scoped {
            list.push(DisplayItem::Restore);
        }
        if let Some(outline) = outline {
            list.push(outline);
        }
        if filtered {
            list.push(DisplayItem::Restore);
        }
        if !masks.is_empty() {
            push_mask(list, rect, masks);
        }
        if alpha_layer {
            list.push(DisplayItem::Restore);
        }
        list.push(DisplayItem::Restore);
    }

    /// The children of `node`, placed at their frames less the scroll offset. A stack shows only its top screen, the
    /// one that is not leaving. In a scroll view the sticky cells paint after the others, as Windows moves them
    /// to the front, each shifted along the main axis; a mirrored list places each child at the mirror image
    /// of its frame.
    fn paint_children(&self, node: &Node, frame: Bounds<Points>, list: &mut DisplayList) {
        if node.kind == ViewKind::Stack {
            // The top screen is the last child that is no modal, header item or input accessory, and not leaving.
            // The modals paint over it, in their order.
            let screen = |id: u32| {
                !self.nodes.get(&id).is_some_and(|n| {
                    matches!(n.kind, ViewKind::Modal | ViewKind::HeaderItem | ViewKind::InputAccessory)
                })
            };
            if let Some(top) = node.children.iter().rev().find(|child| screen(**child) && !self.leaving(**child)) {
                self.paint_node(*top, list, None);
            }
            for child in &node.children {
                let modal = self.nodes.get(child).is_some_and(|n| n.kind == ViewKind::Modal);
                if modal && !self.leaving(*child) {
                    self.paint_node(*child, list, None);
                }
            }
            return;
        }
        let Some(scroll) = node.scroll.as_deref() else {
            for child in &node.children {
                self.paint_node(*child, list, None);
            }
            return;
        };
        let pr = self.pixel_ratio;
        let viewport = frame.size;
        let reported = scroll.reported(viewport);
        // Whole device pixels, so that the edges two cells share stay sharp while they scroll.
        // The offset in whole device pixels: the translations use these, so the cells stay on pixel edges.
        let (dx, dy) = ((reported.x.0 * pr).round(), (reported.y.0 * pr).round());
        let (ox, oy) = (dx / pr, dy / pr);
        let main = if scroll.horizontal { ox } else { oy };
        list.push(DisplayItem::Save);
        if scroll.mirrored {
            list.push(DisplayItem::Translate { x: 0.0, y: -dy });
        } else {
            list.push(DisplayItem::Translate { x: -dx, y: -dy });
        }
        // A right-to-left horizontal list runs its sticky cells the other way.
        let flip = if scroll.mirrored { -1.0 } else { 1.0 };
        // One pass without sticky cells; with them, the other children first, then the sticky cells.
        let passes = if scroll.sticky.is_empty() { 1 } else { 2 };
        for pass in 0..passes {
            for child in &node.children {
                let cell = scroll.sticky.iter().find(|cell| cell.cell == *child);
                if cell.is_some() != (pass == 1) {
                    continue;
                }
                let Some(child_node) = self.nodes.get(child) else {
                    continue;
                };
                let f = child_node.frame;
                let at = if scroll.mirrored {
                    Bounds::new(
                        Point::new(Points(viewport.width.0 - f.origin.x.0 - f.size.width.0 + ox), f.origin.y),
                        f.size,
                    )
                } else {
                    f
                };
                let shift = cell.map_or(0.0, |cell| {
                    let value = cell.offset.map_or(0.0, |anim_node| self.animator.value(anim_node));
                    ScrollRecord::sticky_shift(cell, main, value)
                });
                if shift != 0.0 {
                    let (x, y) = if scroll.horizontal { (shift * pr * flip, 0.0) } else { (0.0, shift * pr) };
                    list.push(DisplayItem::Save);
                    list.push(DisplayItem::Translate { x, y });
                    self.paint_node(*child, list, Some(at));
                    list.push(DisplayItem::Restore);
                } else {
                    self.paint_node(*child, list, Some(at));
                }
            }
        }
        list.push(DisplayItem::Restore);
    }

    /// Whether view `id` is leaving the tree (animating out).
    fn leaving(&self, id: u32) -> bool {
        self.nodes.get(&id).and_then(|node| node.live.as_ref()).is_some_and(Live::dying)
    }

    fn paint_box(
        &self,
        node: &Node,
        anim: Option<&AnimValues>,
        rect: Rect,
        radii: Radii,
        pr: f32,
        list: &mut DisplayList,
    ) {
        let effects = node.style.effects.as_deref();
        if let Some(effects) = effects {
            for shadow in effects.box_shadows.iter().rev().filter(|s| !s.inset) {
                if shadow.is_visible() {
                    list.push(DisplayItem::BoxShadow(shadow_item(shadow, rect, radii, pr)));
                }
            }
        }

        let background = anim.and_then(|a| a.background).unwrap_or(node.style.background_color);
        if !background.is_transparent() {
            push_fill(list, rect, radii, node.style.continuous_corners, Paint::solid(Rgba::from_color(background)));
        }
        if let Some(effects) = effects {
            for gradient in effects.background_images.iter().rev() {
                if let Some(paint) = gradient_paint(gradient, rect, pr) {
                    push_fill(list, rect, radii, node.style.continuous_corners, paint);
                }
            }
            for shadow in effects.box_shadows.iter().rev().filter(|s| s.inset) {
                if shadow.is_visible() {
                    list.push(DisplayItem::BoxShadow(shadow_item(shadow, rect, radii, pr)));
                }
            }
        }

        let borders = effective_borders(&node.style, anim);
        if borders.is_visible() {
            let widths = [
                borders.widths.top.0 * pr,
                borders.widths.right.0 * pr,
                borders.widths.bottom.0 * pr,
                borders.widths.left.0 * pr,
            ];
            let colors = borders.colors.map(Rgba::from_color);
            list.push(DisplayItem::StrokeRRect {
                rect,
                radii,
                stroke: BorderStroke { widths, colors, style: border_style(borders.style) },
            });
        }
    }
}

/// The slot values a canvas's animated bindings wrote this frame, by slot index. A slot no binding
/// wrote paints at zero, as the native backends paint it.
fn canvas_slot_values(count: usize, written: &[(u16, AnimationValue)]) -> Vec<CanvasValue> {
    let mut values = vec![CanvasValue::Number(0.0); count];
    for &(slot, value) in written {
        if let Some(out) = values.get_mut(usize::from(slot)) {
            *out = match value {
                AnimationValue::Color(color) => CanvasValue::Color(Rgba::from_color(nsh_core::Color(color))),
                other => CanvasValue::Number(other.number()),
            };
        }
    }
    values
}

/// The style's borders with an animated color applied to every side, as the native backends do.
fn effective_borders(style: &ViewStyle, anim: Option<&AnimValues>) -> Borders {
    let mut borders = style.borders;
    if let Some(color) = anim.and_then(|a| a.border_color) {
        borders.colors = [color; 4];
    }
    borders
}

/// What the display list cannot draw: the native materials, which exist only on their own platform.
fn unsupported_style(style: &ViewStyle) -> bool {
    style.glass_effect != GlassEffect::None
        || style.glass_tint_color.is_some()
        || style.backdrop_material != BackdropMaterial::default()
        || style.macos_backdrop.is_some()
        || style.windows_backdrop.is_some()
}

fn push_fill(list: &mut DisplayList, rect: Rect, radii: Radii, continuous: bool, paint: Paint) {
    if radii.is_zero() {
        list.push(DisplayItem::FillRect { rect, paint });
    } else if continuous {
        list.push(DisplayItem::FillPath { shape: rounded_shape(rect, radii, true), paint });
    } else {
        list.push(DisplayItem::FillRRect { rect, radii, paint });
    }
}

/// The overflow clip of a box: its rectangle, its rounded rectangle, or Apple's continuous corners.
fn push_clip(list: &mut DisplayList, rect: Rect, radii: Radii, continuous: bool) {
    if radii.is_zero() {
        list.push(DisplayItem::ClipRect(rect));
    } else if continuous {
        list.push(DisplayItem::ClipPath { shape: rounded_shape(rect, radii, true) });
    } else {
        list.push(DisplayItem::ClipRRect { rect, radii });
    }
}

/// Keeps what the layer holds only where the mask gradients are opaque. The gradients are drawn with
/// source-over into one mask layer, so overlapping masks add up as CSS's `mask-composite: add` does.
fn push_mask(list: &mut DisplayList, rect: Rect, masks: Vec<Paint>) {
    list.push(DisplayItem::SaveLayerBlend { alpha: 1.0, blend: LayerBlend::DestinationIn });
    for paint in masks {
        list.push(DisplayItem::FillRect { rect, paint });
    }
    list.push(DisplayItem::Restore);
}

/// A `clipPath: inset(...)` as a path of a `width` × `height` device-pixel box. The inset's offsets
/// and radii are in points, so they are scaled to device pixels first.
fn inset_shape(clip: &ClipInset, width: f32, height: f32, pr: f32) -> ClipShape {
    let mut scaled = *clip;
    for edge in
        [&mut scaled.offsets.top, &mut scaled.offsets.right, &mut scaled.offsets.bottom, &mut scaled.offsets.left]
    {
        edge.0 *= pr;
    }
    for radius in [
        &mut scaled.radii.top_left,
        &mut scaled.radii.top_right,
        &mut scaled.radii.bottom_right,
        &mut scaled.radii.bottom_left,
    ] {
        radius.0 *= pr;
    }
    let mut segments = Vec::new();
    scaled.outline(Size::new(Points(width), Points(height)), &mut |segment| segments.push(clip_segment(segment)));
    ClipShape { segments, even_odd: false, anti_alias: true }
}

/// The outline of a rounded box in device pixels: circular corners, or Apple's continuous ones.
fn rounded_shape(rect: Rect, radii: Radii, continuous: bool) -> ClipShape {
    let bounds =
        Bounds::new(Point::new(Points(rect.x), Points(rect.y)), Size::new(Points(rect.width), Points(rect.height)));
    let corner = |radius: f32| Size::new(Points(radius), Points(radius));
    let corners = Corners {
        top_left: corner(radii.top_left),
        top_right: corner(radii.top_right),
        bottom_right: corner(radii.bottom_right),
        bottom_left: corner(radii.bottom_left),
    };
    let mut segments = Vec::new();
    shape::rounded_rect(bounds, corners, continuous, false, &mut |segment| segments.push(clip_segment(segment)));
    ClipShape { segments, even_odd: false, anti_alias: true }
}

fn clip_segment(segment: Segment) -> ClipSegment {
    let point = |p: Point<Points>| DPoint::new(p.x.0, p.y.0);
    match segment {
        Segment::Move(p) => ClipSegment::Move(point(p)),
        Segment::Line(p) => ClipSegment::Line(point(p)),
        Segment::Cubic([a, b, c]) => ClipSegment::Cubic([point(a), point(b), point(c)]),
        Segment::Close => ClipSegment::Close,
    }
}

/// The outline as a stroke. Its band starts `offset` beyond the border box and is `width` wide, so
/// its corners grow by both; a square corner stays square.
fn outline_item(style: &ViewStyle, rect: Rect, radii: Radii, pr: f32) -> Option<DisplayItem> {
    let outline = style.outline;
    if !outline.is_visible() {
        return None;
    }
    let width = outline.width.0 * pr;
    // A stroke lies inside its rectangle, so the rectangle's edge is the band's outer edge.
    let reach = (outline.offset.0 + outline.width.0) * pr;
    let grow = |radius: f32| if radius > 0.0 { (radius + reach).max(0.0) } else { 0.0 };
    Some(DisplayItem::StrokeRRect {
        rect: rect.inset(-reach),
        radii: Radii {
            top_left: grow(radii.top_left),
            top_right: grow(radii.top_right),
            bottom_right: grow(radii.bottom_right),
            bottom_left: grow(radii.bottom_left),
        },
        stroke: BorderStroke {
            widths: [width; 4],
            colors: [Rgba::from_color(outline.color); 4],
            style: border_style(outline.style),
        },
    })
}

fn values_are_default(values: &AnimValues) -> bool {
    values.opacity.is_none()
        && values.background.is_none()
        && values.border_color.is_none()
        && values.color.is_none()
        && values.transform.iter().all(Option::is_none)
}

/// The node's local-to-parent matrix in device pixels: the frame origin, then the style's
/// transform (animated values by index) and a `Live`'s extra, about `transformOrigin`.
fn local_matrix(
    node: &Node,
    frame: Bounds<Points>,
    anim: Option<&AnimValues>,
    extra: Option<Extra>,
    pr: f32,
) -> Matrix {
    let transform = node.style.transform.resolve_fractions(frame.size);
    let animated_transform = anim.is_some_and(|a| a.transform.iter().any(Option::is_some));
    if transform.is_identity() && !animated_transform && extra.is_none() {
        return Matrix::IDENTITY;
    }
    let mut matrix = transform.matrix(|i| anim.and_then(|a| a.transform.get(i).copied().flatten()));
    if let Some(extra) = extra {
        matrix = extra_matrix(extra, frame.size.height.0).mul(&matrix);
    }
    let (offset, depth) = node.style.transform_origin.offset(frame.size);
    // `offset` is from the box's center; the matrix works from the box's top left.
    let origin = (
        f64::from(offset.x.0 + frame.size.width.0 / 2.0),
        f64::from(offset.y.0 + frame.size.height.0 / 2.0),
        f64::from(depth.0),
    );
    let from_origin = translation(-origin.0, -origin.1, -origin.2);
    let to_origin = translation(origin.0, origin.1, origin.2);
    let about = from_origin.mul(&matrix).mul(&to_origin);

    let mut out = Matrix::from_core(&about);
    // Convert the surrounding point space to device pixels (S⁻¹ · M · S) and add the frame
    // origin after the transform, both in device pixels. Depth and perspective scale with the
    // ratio too, so a 200 px width becomes 200 px of depth.
    out.0[3] /= pr;
    out.0[7] /= pr;
    out.0[11] /= pr;
    out.0[12] = ((about.0[12] + f64::from(frame.origin.x.0)) * f64::from(pr)) as f32;
    out.0[13] = ((about.0[13] + f64::from(frame.origin.y.0)) * f64::from(pr)) as f32;
    out.0[14] = (about.0[14] * f64::from(pr)) as f32;
    out
}

/// A `Live`'s extra transform (scale, then rotation, then vertical shift) for a view `height`
/// points tall, in points; the scene scales it to device pixels with the rest of the matrix.
fn extra_matrix(extra: Extra, height: f32) -> nsh_core::Matrix {
    let mut m = nsh_core::Matrix::IDENTITY;
    if extra.scale != 1.0 {
        m = m.mul(&nsh_core::Matrix::of(TransformKind::Scale, f64::from(extra.scale)));
    }
    if extra.rotate.0 != 0.0 {
        m = m.mul(&nsh_core::Matrix::of(TransformKind::Rotate, f64::from(extra.rotate.to_degrees())));
    }
    let shift = extra.shift_y.0 * height;
    if shift != 0.0 {
        m = m.mul(&nsh_core::Matrix::of(TransformKind::TranslateY, f64::from(shift)));
    }
    m
}

fn translation(x: f64, y: f64, z: f64) -> nsh_core::Matrix {
    let mut m = nsh_core::Matrix::IDENTITY.0;
    m[12] = x;
    m[13] = y;
    m[14] = z;
    nsh_core::Matrix(m)
}

/// True when the box's local transform turns its front face away from the viewer. The signed area of
/// its projected corners is positive facing front and negative past 90 degrees; a flip such as
/// `scaleX(-1)` turns it too, as CSS's normal does. An edge-on box (zero area) is still shown.
fn faces_away(matrix: &Matrix, width: f32, height: f32) -> bool {
    let v = &matrix.0;
    let project = |x: f32, y: f32| {
        let w = x * v[3] + y * v[7] + v[15];
        ((x * v[0] + y * v[4] + v[12]) / w, (x * v[1] + y * v[5] + v[13]) / w)
    };
    let (p0, p1, p2) = (project(0.0, 0.0), project(width, 0.0), project(0.0, height));
    let area = (p1.0 - p0.0) * (p2.1 - p0.1) - (p1.1 - p0.1) * (p2.0 - p0.0);
    area < -1e-6 * (width * height).max(1.0)
}

fn resolved_radii(style: &ViewStyle, width: f32, height: f32, pr: f32) -> Radii {
    let base = style.border_radius.0;
    let corner = |radius: Option<Points>| radius.map_or(base, |p| p.0) * pr;
    let r = [
        corner(style.corner_radius.top_left),
        corner(style.corner_radius.top_right),
        corner(style.corner_radius.bottom_right),
        corner(style.corner_radius.bottom_left),
    ];
    clamp_radii(r, width, height)
}

/// CSS's rule: when two radii on one side would overlap, scale every radius by the same factor.
fn clamp_radii(r: [f32; 4], width: f32, height: f32) -> Radii {
    let mut factor = 1.0f32;
    let sides = [(r[0] + r[1], width), (r[1] + r[2], height), (r[2] + r[3], width), (r[3] + r[0], height)];
    for (sum, side) in sides {
        if sum > side.max(0.0) && sum > 0.0 {
            factor = factor.min(side.max(0.0) / sum);
        }
    }
    Radii { top_left: r[0] * factor, top_right: r[1] * factor, bottom_right: r[2] * factor, bottom_left: r[3] * factor }
}

/// The filters of an effects list in device pixels. Blurs next to each other are one blur of the
/// root of the sum of their squares; a filter that changes nothing is left out.
fn layer_filters(filters: &[Filter], pr: f32) -> Vec<LayerFilter> {
    let mut out = Vec::new();
    let mut blur_sq = 0.0f32;
    for filter in filters {
        match *filter {
            Filter::Blur(radius) => {
                let sigma = radius.0 * pr;
                if sigma > 0.0 {
                    blur_sq += sigma * sigma;
                }
            }
            Filter::DropShadow { offset_x, offset_y, blur, color } => {
                push_blur(&mut out, &mut blur_sq);
                if !color.is_transparent() {
                    out.push(LayerFilter::DropShadow {
                        offset_x: offset_x.0 * pr,
                        offset_y: offset_y.0 * pr,
                        // CSS's blur radius is twice the standard deviation, as for box shadows.
                        sigma: blur.0.max(0.0) * pr / 2.0,
                        color: Rgba::from_color(color),
                    });
                }
            }
            other => {
                push_blur(&mut out, &mut blur_sq);
                if let Some(matrix) = other.color_matrix().filter(|m| !is_identity_matrix(m)) {
                    out.push(LayerFilter::ColorMatrix(matrix));
                }
            }
        }
    }
    push_blur(&mut out, &mut blur_sq);
    out
}

fn push_blur(out: &mut Vec<LayerFilter>, blur_sq: &mut f32) {
    if *blur_sq > 0.0 {
        out.push(LayerFilter::Blur { sigma: blur_sq.sqrt() });
        *blur_sq = 0.0;
    }
}

fn is_identity_matrix(matrix: &[f32; 20]) -> bool {
    matrix.iter().enumerate().all(|(i, v)| (v - if i % 5 == i / 5 { 1.0 } else { 0.0 }).abs() < 1e-6)
}

fn border_style(style: CoreBorderStyle) -> DisplayBorderStyle {
    match style {
        CoreBorderStyle::Solid => DisplayBorderStyle::Solid,
        CoreBorderStyle::Dashed => DisplayBorderStyle::Dashed,
        CoreBorderStyle::Dotted => DisplayBorderStyle::Dotted,
    }
}

fn shadow_item(shadow: &nsh_core::BoxShadow, rect: Rect, radii: Radii, pr: f32) -> Shadow {
    Shadow {
        rect,
        radii,
        offset_x: shadow.offset_x.0 * pr,
        offset_y: shadow.offset_y.0 * pr,
        blur: shadow.blur.0 * pr,
        spread: shadow.spread.0 * pr,
        color: Rgba::from_color(shadow.color),
        inset: shadow.inset,
    }
}

fn image_fit(mode: ResizeMode) -> ImageFit {
    match mode {
        ResizeMode::Cover => ImageFit::Cover,
        ResizeMode::Contain => ImageFit::Contain,
        ResizeMode::Stretch => ImageFit::Stretch,
        ResizeMode::Center => ImageFit::Center,
        ResizeMode::ScaleDown => ImageFit::ScaleDown,
    }
}

fn axis_position(axis: PositionAxis, pr: f32) -> AxisPosition {
    let offset = match axis.offset {
        DefiniteLength::Fraction(fraction) => AxisOffset::Fraction(fraction.0),
        DefiniteLength::Absolute(points) => AxisOffset::Points(points.to_points(REM_SIZE).0 * pr),
    };
    AxisPosition { from_end: axis.from_end, offset }
}

fn gradient_paint(gradient: &Gradient, rect: Rect, pr: f32) -> Option<Paint> {
    if gradient.stops.len() < 2 {
        return None;
    }
    let (width, height) = (rect.width, rect.height);
    // The core's geometry helpers only need ratios here; device pixels work as well as points.
    let box_size = Size::new(Points(width), Points(height));
    match gradient.kind {
        GradientKind::Linear { .. } | GradientKind::LinearCorner { .. } => {
            let angle = gradient.kind.linear_angle(box_size)?.0;
            let (sin, cos) = angle.sin_cos();
            let length = (width * sin.abs() + height * cos.abs()).max(f32::EPSILON);
            let (cx, cy) = (width / 2.0, height / 2.0);
            let (dx, dy) = (sin, -cos);
            let start = DPoint::new(cx - dx * length / 2.0, cy - dy * length / 2.0);
            let end = DPoint::new(cx + dx * length / 2.0, cy + dy * length / 2.0);
            let stops = resolve_stops(&gradient.stops, length, pr);
            let repeat = match repeat_span(gradient.repeating, &stops) {
                Ok(repeat) => repeat,
                Err(color) => return Some(Paint::solid(color)),
            };
            Some(Paint::Linear(LinearGradient { start, end, stops, repeat }))
        }
        GradientKind::Radial { circle, size, x, y } => {
            let (cx, cy) = (x.0 * width, y.0 * height);
            let (radius_x, radius_y) = radial_radii(circle, size, cx, cy, width, height);
            // nsh-core measures length stops along the ray to the right, like CSS.
            let line = radius_x.max(f32::EPSILON);
            let stops = resolve_stops(&gradient.stops, line, pr);
            let repeat = match repeat_span(gradient.repeating, &stops) {
                Ok(repeat) => repeat,
                Err(color) => return Some(Paint::solid(color)),
            };
            Some(Paint::Radial(RadialGradient { center: DPoint::new(cx, cy), radius_x, radius_y, stops, repeat }))
        }
        GradientKind::Conic { from, x, y } => {
            let stops = resolve_stops(&gradient.stops, 1.0, pr);
            let repeat = match repeat_span(gradient.repeating, &stops) {
                Ok(repeat) => repeat,
                Err(color) => return Some(Paint::solid(color)),
            };
            Some(Paint::Conic(ConicGradient {
                center: DPoint::new(x.0 * width, y.0 * height),
                start_angle: from.0,
                stops,
                repeat,
            }))
        }
    }
}

/// The first and last stop offsets a repeating gradient repeats, or `None` when it does not repeat.
/// A zero-length span is an `Err` with the average color of the stops: css-images-3 paints it as that solid color.
fn repeat_span(repeating: bool, stops: &[GradientStop]) -> Result<Option<(f32, f32)>, Rgba> {
    if !repeating {
        return Ok(None);
    }
    let (first, last) = (stops[0].offset, stops[stops.len() - 1].offset);
    if last - first <= 1e-4 {
        return Err(average_color(stops));
    }
    Ok(Some((first, last)))
}

/// The premultiplied average of the stops' colors, each stop weighted equally: with every stop at
/// one position there is no distance to weight them by.
fn average_color(stops: &[GradientStop]) -> Rgba {
    let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for stop in stops {
        let alpha = f32::from(stop.color.a) / 255.0;
        r += f32::from(stop.color.r) * alpha;
        g += f32::from(stop.color.g) * alpha;
        b += f32::from(stop.color.b) * alpha;
        a += alpha;
    }
    if a <= 0.0 {
        return Rgba::TRANSPARENT;
    }
    let channel = |sum: f32| (sum / a).round().clamp(0.0, 255.0) as u8;
    let alpha = (a / stops.len() as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgba::new(channel(r), channel(g), channel(b), alpha)
}

fn radial_radii(circle: bool, size: GradientSize, cx: f32, cy: f32, width: f32, height: f32) -> (f32, f32) {
    let near = (cx.min(width - cx).abs(), cy.min(height - cy).abs());
    let far = (cx.max(width - cx).abs(), cy.max(height - cy).abs());
    if circle {
        let r = match size {
            GradientSize::ClosestSide => near.0.min(near.1),
            GradientSize::FarthestSide => far.0.max(far.1),
            GradientSize::ClosestCorner => near.0.hypot(near.1),
            GradientSize::FarthestCorner => far.0.hypot(far.1),
        };
        return (r, r);
    }
    let s = std::f32::consts::SQRT_2;
    match size {
        GradientSize::ClosestSide => near,
        GradientSize::FarthestSide => far,
        GradientSize::ClosestCorner => (near.0 * s, near.1 * s),
        GradientSize::FarthestCorner => (far.0 * s, far.1 * s),
    }
}

/// Positions a gradient's stops: fractions as they are, lengths against `line` device pixels, and
/// missing positions spread evenly between their placed neighbors (CSS Images 3).
fn resolve_stops(stops: &[ColorStop], line: f32, pr: f32) -> Vec<GradientStop> {
    let mut offsets: Vec<Option<f32>> = stops
        .iter()
        .map(|stop| {
            stop.position.map(|position| match position {
                DefiniteLength::Fraction(fraction) => fraction.0,
                DefiniteLength::Absolute(points) => {
                    let px = points.to_points(REM_SIZE).0 * pr;
                    if line > 0.0 {
                        px / line
                    } else if px > 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                }
            })
        })
        .collect();
    if let Some(first) = offsets.first_mut() {
        first.get_or_insert(0.0);
    }
    if let Some(last) = offsets.last_mut() {
        last.get_or_insert(1.0);
    }
    let mut i = 0;
    while i < offsets.len() {
        if offsets[i].is_none() {
            let start = i - 1;
            let mut end = i;
            while offsets[end].is_none() {
                end += 1;
            }
            let a = offsets[start].unwrap_or(0.0);
            let b = offsets[end].unwrap_or(1.0);
            let span = (end - start) as f32;
            for (k, offset) in offsets.iter_mut().enumerate().take(end).skip(start + 1) {
                *offset = Some(a + (b - a) * ((k - start) as f32 / span));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    let mut previous = 0.0f32;
    stops
        .iter()
        .zip(offsets)
        .map(|(stop, offset)| {
            let offset = offset.unwrap_or(0.0).max(previous);
            previous = offset;
            GradientStop { offset, color: Rgba::from_color(stop.color) }
        })
        .collect()
}

/// A text input's text, as the scene draws it: the text in the input's style, bullets when it is
/// secure, or the placeholder in its color while the text is empty. The text goes into the content box
/// (the whole view when none was mounted), clipped to it; a single line sits centred in it.
fn input_text(
    input: &InputRecord,
    viewport: Size<Points>,
    pr: f32,
    animated: Option<nsh_core::Color>,
) -> Option<(Rect, TextItem)> {
    let config = input.config.as_deref()?;
    let content = input.content.unwrap_or_else(|| Bounds::new(Point::new(Points(0.0), Points(0.0)), viewport));
    // The animated text color, when a binding writes one, replaces the style's, as on Windows.
    let base = animated.unwrap_or(config.style.color);
    let (text, color) = if input.text.is_empty() {
        let tint = base.with_alpha(0.5);
        (config.placeholder.clone(), config.placeholder_color.unwrap_or(tint))
    } else if config.secure {
        ("\u{2022}".repeat(input.text.chars().count()), base)
    } else {
        (input.text.clone(), base)
    };
    if text.is_empty() {
        return None;
    }
    let spans = vec![TextSpan {
        start: 0,
        end: text.encode_utf16().count() as u32,
        style: ResolvedTextStyle { color, ..config.style },
    }];
    let attributed = AttributedText {
        text,
        spans,
        align: config.align,
        no_wrap: !config.multiline,
        rtl: config.rtl,
        ..Default::default()
    };
    let rect = Rect::new(
        content.origin.x.0 * pr,
        content.origin.y.0 * pr,
        content.size.width.0 * pr,
        content.size.height.0 * pr,
    );
    let item = TextItem {
        origin: DPoint::new(rect.x, rect.y),
        size: DSize::new(rect.width, rect.height),
        scale: pr,
        layout: TextLayout(Arc::new(())),
        text: Arc::new(attributed),
        color: None,
        opacity: 1.0,
        center_y: !config.multiline,
    };
    Some((rect, item))
}

/// The node a native piece names, for the views a render leaves out.
fn native_view(item: &MountItem) -> Option<u32> {
    match item {
        MountItem::Component { id, .. }
        | MountItem::ComponentProps { id, .. }
        | MountItem::NativeProps { id, .. }
        | MountItem::GpuView { id, .. }
        | MountItem::Shader { id, .. }
        | MountItem::ShaderTransition { id, .. } => Some(*id),
        _ => None,
    }
}

fn variant_name(item: &MountItem) -> &'static str {
    match item {
        MountItem::TreeOrder(_) => "TreeOrder",
        MountItem::Create { .. } => "Create",
        MountItem::TrackStates { .. } => "TrackStates",
        MountItem::ProjectStates { .. } => "ProjectStates",
        MountItem::Insert { .. } => "Insert",
        MountItem::Remove { .. } => "Remove",
        MountItem::Delete { .. } => "Delete",
        MountItem::Frame { .. } => "Frame",
        MountItem::Overflow { .. } => "Overflow",
        MountItem::ViewStyle { .. } => "ViewStyle",
        MountItem::Text { .. } => "Text",
        MountItem::Events { .. } => "Events",
        MountItem::Image { .. } => "Image",
        MountItem::ScrollConfig { .. } => "ScrollConfig",
        MountItem::ScrollContent { .. } => "ScrollContent",
        MountItem::ScrollBy { .. } => "ScrollBy",
        MountItem::LayoutDirection { .. } => "LayoutDirection",
        MountItem::Appearance { .. } => "Appearance",
        MountItem::Keymap(_) => "Keymap",
        MountItem::StickyCells { .. } => "StickyCells",
        MountItem::ScrollBehavior { .. } => "ScrollBehavior",
        MountItem::Refreshing { .. } => "Refreshing",
        MountItem::Canvas { .. } => "Canvas",
        MountItem::Shader { .. } => "Shader",
        MountItem::GpuView { .. } => "GpuView",
        MountItem::ShaderTransition { .. } => "ShaderTransition",
        MountItem::NavShader { .. } => "NavShader",
        MountItem::ShaderInput { .. } => "ShaderInput",
        MountItem::AnimationBindings { .. } => "AnimationBindings",
        MountItem::Gestures { .. } => "Gestures",
        MountItem::ViewProps { .. } => "ViewProps",
        MountItem::AccessibilityLabel { .. } => "AccessibilityLabel",
        MountItem::LayoutAnimation(_) => "LayoutAnimation",
        MountItem::Animation(_) => "Animation",
        MountItem::Input { .. } => "Input",
        MountItem::InputValue { .. } => "InputValue",
        MountItem::InputContent { .. } => "InputContent",
        MountItem::ScreenConfig { .. } => "ScreenConfig",
        MountItem::NativeProps { .. } => "NativeProps",
        MountItem::ModalConfig { .. } => "ModalConfig",
        MountItem::Component { .. } => "Component",
        MountItem::ComponentPropSlots { .. } => "ComponentPropSlots",
        MountItem::ComponentProps { .. } => "ComponentProps",
        MountItem::Command { .. } => "Command",
    }
}

/// The item a backdrop takes: the program's box, without the picture it reads before the change (the list
/// records that picture once, in the transition item).
fn without_from(item: &ShaderItem) -> ShaderItem {
    ShaderItem { from: None, ..item.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::{
        Color, Edges, Effects, ImageData, LayoutCurve, PositionAxis, ResolvedTextStyle, ScreenConfig, ScrollBehavior,
        ViewKind,
        animation::{AnimationOp, AnimationProp, Driver, Easing},
        geometry::px,
    };

    fn batch(items: Vec<MountItem>) -> MountBatch {
        MountBatch { items }
    }

    fn frame(x: f32, y: f32, width: f32, height: f32) -> Bounds<Points> {
        Bounds::new(Point::new(px(x), px(y)), Size::new(px(width), px(height)))
    }

    fn view_items(id: u32, x: f32, y: f32, width: f32, height: f32, color: Color) -> Vec<MountItem> {
        vec![
            MountItem::Create { id, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: id, before: None },
            MountItem::Frame { id, frame: frame(x, y, width, height) },
            MountItem::ViewStyle { id, style: Box::new(ViewStyle { background_color: color, ..Default::default() }) },
        ]
    }

    #[test]
    fn scene_and_display_list_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Scene>();
        assert_send::<DisplayList>();
    }

    #[test]
    fn a_view_paints_its_frame_in_device_pixels() {
        let mut scene = Scene::new(Size::new(px(100.0), px(50.0)), 2.0);
        scene.apply(&batch(view_items(2, 10.0, 20.0, 30.0, 10.0, Color::rgba(255, 0, 0, 255))));
        let list = scene.display_list();
        assert_eq!(list.size(), DSize::new(200.0, 100.0));
        assert_eq!(list.pixel_ratio(), 2.0);
        let items = list.items();
        assert!(matches!(items[0], DisplayItem::Save));
        assert!(matches!(items[1], DisplayItem::Translate { x: 20.0, y: 40.0 }));
        match &items[2] {
            DisplayItem::FillRect { rect, paint } => {
                assert_eq!(*rect, Rect::new(0.0, 0.0, 60.0, 20.0));
                assert_eq!(*paint, Paint::solid(Rgba::new(255, 0, 0, 255)));
            }
            other => panic!("expected a fill, got {other:?}"),
        }
        assert!(matches!(items[3], DisplayItem::Restore));
        assert_eq!(items.len(), 4);
    }

    #[test]
    fn child_frames_are_relative_to_the_parent() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut items = view_items(2, 10.0, 10.0, 80.0, 80.0, Color::TRANSPARENT);
        items.extend([
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(5.0, 6.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: Color::rgba(255, 255, 255, 255), ..Default::default() }),
            },
        ]);
        scene.apply(&batch(items));
        let list = scene.display_list();
        let translates: Vec<(f32, f32)> = list
            .items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::Translate { x, y } => Some((*x, *y)),
                _ => None,
            })
            .collect();
        assert_eq!(translates, vec![(10.0, 10.0), (5.0, 6.0)]);
        assert_eq!(scene.paint_order(), vec![2, 3]);
    }

    #[test]
    fn overflow_hidden_clips_rounded_children() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 50.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { overflow_hidden: true, border_radius: px(12.0), ..Default::default() }),
            },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 10.0, 10.0) },
        ]));
        let list = scene.display_list();
        assert!(
            list.items()
                .iter()
                .any(|item| matches!(item, DisplayItem::ClipRRect { radii, .. } if radii.top_left == 12.0))
        );
    }

    #[test]
    fn text_and_image_reach_the_list_with_their_content() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
        let text = Arc::new(AttributedText { text: "hello".into(), ..Default::default() });
        let layout = TextLayout(Arc::new(String::from("skip")));
        let source = ImageSource {
            uri: "data:image/png;nsh-key=abc".into(),
            size: Some(Size::new(px(10.0), px(20.0))),
            ..Default::default()
        };
        let data = ImageData::new(b"encoded".as_slice());
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Text },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 50.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { background_color: Color::rgba(255, 255, 255, 255), ..Default::default() }),
            },
            MountItem::Text {
                id: 2,
                text: Arc::clone(&text),
                layout: layout.clone(),
                content: Bounds::new(Point::new(px(2.0), px(3.0)), Size::new(px(40.0), px(20.0))),
            },
            MountItem::Create { id: 3, kind: ViewKind::Image },
            MountItem::Insert { parent: ROOT_ID, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(50.0, 50.0, 20.0, 20.0) },
            MountItem::Image {
                id: 3,
                source: Some(ImageSource { data: Some(data), ..source }),
                resize_mode: ResizeMode::Contain,
                options: ImageOptions::default(),
            },
        ]));
        let list = scene.display_list();
        let text_item = list.items().iter().find_map(|item| match item {
            DisplayItem::Text(text) => Some(text),
            _ => None,
        });
        let text_item = text_item.expect("text item");
        assert_eq!(text_item.origin, DPoint::new(4.0, 6.0));
        assert_eq!(text_item.size, DSize::new(80.0, 40.0));
        assert_eq!(text_item.scale, 2.0);
        assert!(Arc::ptr_eq(&text_item.text, &text));

        let image_item = list.items().iter().find_map(|item| match item {
            DisplayItem::Image(image) => Some(image),
            _ => None,
        });
        let image_item = image_item.expect("image item");
        assert_eq!(image_item.fit, ImageFit::Contain);
        assert_eq!(image_item.natural_size, Some(DSize::new(20.0, 40.0)));
        assert_eq!(image_item.data.as_deref(), Some(b"encoded".as_slice()));
    }

    #[test]
    fn equal_scenes_hash_equal_whatever_the_node_ids() {
        let build = |ids: [u32; 2]| {
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
            let mut items = view_items(ids[0], 0.0, 0.0, 100.0, 100.0, Color::rgba(10, 20, 30, 255));
            items.extend(view_items(ids[1], 10.0, 10.0, 20.0, 20.0, Color::rgba(255, 255, 255, 255)));
            scene.apply(&batch(items));
            scene.display_list().hash()
        };
        assert_eq!(build([2, 3]), build([20, 40]));
    }

    #[test]
    fn a_different_color_hashes_differently() {
        let build = |color: Color| {
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
            scene.apply(&batch(view_items(2, 0.0, 0.0, 100.0, 100.0, color)));
            scene.display_list().hash()
        };
        assert_ne!(build(Color::rgba(1, 2, 3, 255)), build(Color::rgba(1, 2, 4, 255)));
    }

    #[test]
    fn a_rotation_turns_into_a_concat_about_the_center() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut transform = nsh_core::Transform::IDENTITY;
        transform.push(nsh_core::TransformKind::Rotate, 90.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle {
                    transform,
                    background_color: Color::rgba(255, 255, 255, 255),
                    ..Default::default()
                }),
            },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::Concat(matrix)) = list.items().get(1) else {
            panic!("expected a concat");
        };
        let affine = matrix.affine().expect("2d");
        assert!(affine.scale_x.abs() < 1e-5, "{affine:?}");
        assert!((affine.skew_x + 1.0).abs() < 1e-5, "{affine:?}");
        assert!((affine.skew_y - 1.0).abs() < 1e-5, "{affine:?}");
        assert!(affine.scale_y.abs() < 1e-5, "{affine:?}");
        assert!((affine.trans_x - 100.0).abs() < 1e-4, "{affine:?}");
        assert!(affine.trans_y.abs() < 1e-4, "{affine:?}");
    }

    #[test]
    fn an_opacity_animation_is_a_layer_at_half_time() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { background_color: Color::rgba(255, 255, 255, 255), ..Default::default() }),
            },
            MountItem::Animation(AnimationOp::CreateValue { node: 100, value: 0.0 }),
            MountItem::Animation(AnimationOp::Start {
                node: 100,
                animation: 7,
                driver: Driver::Timing {
                    to: 1.0,
                    duration_ms: 1000.0,
                    easing: Easing::Linear,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            }),
            MountItem::AnimationBindings { id: 2, bindings: vec![(AnimationProp::Opacity, 100)] },
        ]));
        assert!(scene.tick(0.0).is_empty());
        assert!(scene.tick(0.5).is_empty());
        let list = scene.display_list();
        let alpha = list.items().iter().find_map(|item| match item {
            DisplayItem::SaveLayerAlpha { alpha } => Some(*alpha),
            _ => None,
        });
        assert_eq!(alpha, Some(0.5));

        let finished = scene.tick(1.0);
        assert_eq!(finished.len(), 1);
        assert!(finished[0].finished);
        let list = scene.display_list();
        assert!(!list.items().iter().any(|item| matches!(item, DisplayItem::SaveLayerAlpha { .. })));
    }

    #[test]
    fn ignored_variants_are_counted() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Component { id: 2, name: "com.example.map".into() },
            // Events change nothing in a video: they are applied as no-ops, not counted.
            MountItem::Events { id: 2, events: Default::default() },
        ]));
        assert_eq!(scene.stats().ignored_count("Component"), 1);
        assert_eq!(scene.stats().ignored_count("Events"), 0);
        assert_eq!(scene.stats().ignored_total(), 1);
    }

    #[test]
    fn delete_removes_the_subtree() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut items = view_items(2, 0.0, 0.0, 50.0, 50.0, Color::rgba(255, 255, 255, 255));
        items.extend(view_items(3, 0.0, 0.0, 10.0, 10.0, Color::rgba(255, 255, 255, 255)));
        items.push(MountItem::Insert { parent: 2, child: 3, before: None });
        scene.apply(&batch(items));
        assert_eq!(scene.len(), 2);
        scene.apply(&batch(vec![MountItem::Delete { id: 2 }]));
        assert_eq!(scene.len(), 0);
        assert!(scene.display_list().items().is_empty());
        assert_eq!(scene.stats().deleted, 2);
    }

    #[test]
    fn remove_keeps_the_node_for_a_later_insert() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 50.0, 50.0, Color::rgba(255, 255, 255, 255))));
        scene.apply(&batch(vec![MountItem::Remove { id: 2 }]));
        assert_eq!(scene.len(), 1);
        assert!(scene.display_list().items().is_empty());
        scene.apply(&batch(vec![MountItem::Insert { parent: ROOT_ID, child: 2, before: None }]));
        assert!(!scene.display_list().items().is_empty());
    }

    #[test]
    fn gradients_become_paints_with_resolved_stops() {
        let gradient = Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(90.0) },
            stops: vec![
                ColorStop { color: Color::rgba(255, 0, 0, 255), position: None },
                ColorStop { color: Color::rgba(0, 0, 255, 255), position: None },
            ],
            repeating: false,
        };
        let effects = Arc::new(Effects { background_images: vec![gradient], ..Default::default() });
        let mut scene = Scene::new(Size::new(px(100.0), px(50.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 50.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(ViewStyle { effects: Some(effects), ..Default::default() }) },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::FillRect { paint: Paint::Linear(gradient), .. }) =
            list.items().iter().find(|i| matches!(i, DisplayItem::FillRect { .. }))
        else {
            panic!("expected a linear gradient");
        };
        assert!(
            (gradient.start.x - 0.0).abs() < 1e-4 && (gradient.start.y - 25.0).abs() < 1e-4,
            "{:?}",
            gradient.start
        );
        assert!((gradient.end.x - 100.0).abs() < 1e-4 && (gradient.end.y - 25.0).abs() < 1e-4, "{:?}", gradient.end);
        assert_eq!(gradient.stops.len(), 2);
        assert_eq!(gradient.stops[0].offset, 0.0);
        assert_eq!(gradient.stops[1].offset, 1.0);
    }

    #[test]
    fn text_hash_is_stable_across_node_ids() {
        let build = |id: u32| {
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
            let text = Arc::new(AttributedText {
                text: "same".into(),
                spans: vec![nsh_core::TextSpan { start: 0, end: 4, style: ResolvedTextStyle::default() }],
                ..Default::default()
            });
            scene.apply(&batch(vec![
                MountItem::Create { id, kind: ViewKind::Text },
                MountItem::Insert { parent: ROOT_ID, child: id, before: None },
                MountItem::Frame { id, frame: frame(0.0, 0.0, 50.0, 20.0) },
                MountItem::Text {
                    id,
                    text,
                    layout: TextLayout(Arc::new(0u8)),
                    content: Bounds::new(Point::new(px(0.0), px(0.0)), Size::new(px(50.0), px(20.0))),
                },
            ]));
            scene.display_list().hash()
        };
        assert_eq!(build(2), build(30));
    }

    fn with_style(pairs: &[(&str, nsh_core::StyleValue<'_>)]) -> ViewStyle {
        let mut style = nsh_core::Style::default();
        for (key, value) in pairs {
            style.set(key, *value).expect("known property");
        }
        style.view
    }

    fn fill_color(list: &DisplayList) -> Rgba {
        list.items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::FillRect { paint: Paint::Solid(color), .. } => Some(*color),
                _ => None,
            })
            .expect("a solid fill")
    }

    #[test]
    fn a_clipped_box_paints_its_shadow_before_the_clip() {
        let effects = Arc::new(Effects {
            box_shadows: vec![nsh_core::BoxShadow {
                offset_x: px(0.0),
                offset_y: px(4.0),
                blur: px(12.0),
                spread: px(0.0),
                color: Color::rgba(0, 0, 0, 128),
                inset: false,
            }],
            ..Default::default()
        });
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 80.0, 60.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle {
                    background_color: Color::rgba(255, 255, 255, 255),
                    border_radius: px(8.0),
                    overflow_hidden: true,
                    effects: Some(effects),
                    ..Default::default()
                }),
            },
        ]));
        let list = scene.display_list();
        let shadow_at = list.items().iter().position(|item| matches!(item, DisplayItem::BoxShadow(_))).expect("shadow");
        let clip_at = list.items().iter().position(|item| matches!(item, DisplayItem::ClipRRect { .. })).expect("clip");
        assert!(shadow_at < clip_at, "the shadow at {shadow_at} is clipped by the clip at {clip_at}");
        let DisplayItem::BoxShadow(shadow) = &list.items()[shadow_at] else { unreachable!() };
        assert_eq!(shadow.offset_y, 4.0);
        assert_eq!(shadow.radii.top_left, 8.0);
    }

    #[test]
    fn an_animated_border_color_draws_over_a_transparent_static_border() {
        let borders = Borders {
            widths: Edges { top: px(2.0), right: px(2.0), bottom: px(2.0), left: px(2.0) },
            colors: [Color::TRANSPARENT; 4],
            style: CoreBorderStyle::Solid,
        };
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(ViewStyle { borders, ..Default::default() }) },
            MountItem::Animation(AnimationOp::CreateValue { node: 100, value: 0.0 }),
            MountItem::Animation(AnimationOp::CreateInterpolate {
                node: 101,
                input: 100,
                input_range: vec![0.0, 1.0],
                output: nsh_core::animation::Output::Colors(vec![0x0000_0000, 0xff0000ff]),
                extrapolate_left: nsh_core::animation::Extrapolate::Clamp,
                extrapolate_right: nsh_core::animation::Extrapolate::Clamp,
                easing: Easing::Linear,
            }),
            MountItem::Animation(AnimationOp::Start {
                node: 100,
                animation: 7,
                driver: Driver::Timing {
                    to: 1.0,
                    duration_ms: 1000.0,
                    easing: Easing::Linear,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            }),
            MountItem::AnimationBindings { id: 2, bindings: vec![(AnimationProp::BorderColor, 101)] },
        ]));
        scene.tick(0.0);
        assert!(!scene.display_list().items().iter().any(|item| matches!(item, DisplayItem::StrokeRRect { .. })));
        scene.tick(1.0);
        let list = scene.display_list();
        let Some(DisplayItem::StrokeRRect { stroke, .. }) =
            list.items().iter().find(|item| matches!(item, DisplayItem::StrokeRRect { .. }))
        else {
            panic!("expected a border once its animated color is visible");
        };
        assert_eq!(stroke.widths, [2.0; 4]);
        assert_eq!(stroke.colors[0], Rgba::new(255, 0, 0, 255));
    }

    fn transitioning_style() -> ViewStyle {
        with_style(&[
            ("transitionProperty", nsh_core::StyleValue::Str("all")),
            ("transitionDuration", nsh_core::StyleValue::Number(1000.0)),
            ("transitionTimingFunction", nsh_core::StyleValue::Str("linear")),
        ])
    }

    #[test]
    fn a_style_transition_interpolates_the_background() {
        let mut from = transitioning_style();
        from.background_color = Color::rgba(255, 0, 0, 255);
        let mut to = from.clone();
        to.background_color = Color::rgba(0, 0, 255, 255);
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(from) },
        ]));
        scene.tick(0.0);
        assert!(!scene.is_animating());
        scene.apply(&batch(vec![MountItem::ViewStyle { id: 2, style: Box::new(to) }]));
        scene.tick(0.0);
        assert!(scene.is_animating());
        assert_eq!(fill_color(&scene.display_list()), Rgba::new(255, 0, 0, 255));
        scene.tick(0.5);
        assert_eq!(fill_color(&scene.display_list()), Rgba::new(128, 0, 128, 255));
        scene.tick(1.0);
        assert_eq!(fill_color(&scene.display_list()), Rgba::new(0, 0, 255, 255));
        assert!(!scene.is_animating());
    }

    #[test]
    fn a_keyframe_animation_drives_opacity_until_it_ends() {
        let style = with_style(&[
            ("animationName", nsh_core::StyleValue::Str("pulse")),
            ("animationDuration", nsh_core::StyleValue::Number(1000.0)),
            ("animationIterationCount", nsh_core::StyleValue::Number(1.0)),
        ]);
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { background_color: Color::rgba(255, 255, 255, 255), ..style }),
            },
        ]));
        scene.tick(0.0);
        assert!(!scene.display_list().items().iter().any(|item| matches!(item, DisplayItem::SaveLayerAlpha { .. })));
        assert!(scene.is_animating());
        scene.tick(0.25);
        let alpha = scene.display_list().items().iter().find_map(|item| match item {
            DisplayItem::SaveLayerAlpha { alpha } => Some(*alpha),
            _ => None,
        });
        assert!(alpha.is_some_and(|alpha| (alpha - 0.75).abs() < 1e-4), "alpha {alpha:?}");
        scene.tick(1.0);
        assert!(!scene.display_list().items().iter().any(|item| matches!(item, DisplayItem::SaveLayerAlpha { .. })));
        assert!(!scene.is_animating());
    }

    fn text_in(color: Color) -> Arc<AttributedText> {
        Arc::new(AttributedText {
            text: "a".to_owned(),
            spans: vec![nsh_core::TextSpan {
                start: 0,
                end: 1,
                style: ResolvedTextStyle { color, ..Default::default() },
            }],
            ..Default::default()
        })
    }

    fn text_items(id: u32, text: Arc<AttributedText>) -> Vec<MountItem> {
        vec![MountItem::Text {
            id,
            text,
            layout: TextLayout(Arc::new(0u8)),
            content: Bounds::new(Point::new(px(0.0), px(0.0)), Size::new(px(50.0), px(20.0))),
        }]
    }

    #[test]
    fn a_text_color_transition_overrides_the_run_colors() {
        let mut style = with_style(&[
            ("transitionProperty", nsh_core::StyleValue::Str("colors")),
            ("transitionDuration", nsh_core::StyleValue::Number(1000.0)),
            ("transitionTimingFunction", nsh_core::StyleValue::Str("linear")),
        ]);
        style.background_color = Color::rgba(0, 0, 0, 255);
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Text },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 20.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(style) },
        ]));
        scene.apply(&batch(text_items(2, text_in(Color::rgba(255, 255, 255, 255)))));
        scene.tick(0.0);
        scene.apply(&batch(text_items(2, text_in(Color::rgba(255, 0, 0, 255)))));
        scene.tick(0.0);
        let color = |scene: &mut Scene| {
            scene.display_list().items().iter().find_map(|item| match item {
                DisplayItem::Text(text) => text.color,
                _ => None,
            })
        };
        assert_eq!(color(&mut scene), Some(Rgba::new(255, 255, 255, 255)));
        scene.tick(0.5);
        assert_eq!(color(&mut scene), Some(Rgba::new(255, 128, 128, 255)));
    }

    #[test]
    fn unsupported_style_fields_are_counted() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let style = |style: ViewStyle| {
            vec![
                MountItem::Create { id: 2, kind: ViewKind::View },
                MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
                MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
                MountItem::ViewStyle { id: 2, style: Box::new(style) },
            ]
        };
        scene.apply(&batch(style(ViewStyle::default())));
        assert_eq!(scene.stats().unsupported_effects, 0);
        let unsupported = [
            ViewStyle { glass_effect: GlassEffect::Regular, ..Default::default() },
            ViewStyle { backdrop_material: BackdropMaterial::Regular, ..Default::default() },
        ];
        for (count, style) in unsupported.into_iter().enumerate() {
            scene.apply(&batch(vec![MountItem::ViewStyle { id: 2, style: Box::new(style) }]));
            assert_eq!(scene.stats().unsupported_effects, count as u64 + 1);
        }
    }

    #[test]
    fn plus_darker_is_a_layer_with_its_own_blend_and_is_not_counted() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle {
                    background_color: Color::rgba(255, 255, 255, 255),
                    blend_mode: BlendMode::PlusDarker,
                    ..Default::default()
                }),
            },
        ]));
        let blends: Vec<LayerBlend> = scene
            .display_list()
            .items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::SaveLayerBlend { blend, .. } => Some(*blend),
                _ => None,
            })
            .collect();
        assert_eq!(blends, vec![LayerBlend::Css(BlendMode::PlusDarker)]);
        assert_eq!(scene.stats().unsupported_effects, 0);
    }

    #[test]
    fn the_effects_the_display_list_draws_are_not_counted() {
        let gradient = |repeating: bool| Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(90.0) },
            stops: vec![
                ColorStop { color: Color::rgba(255, 0, 0, 255), position: None },
                ColorStop { color: Color::rgba(0, 0, 255, 255), position: None },
            ],
            repeating,
        };
        let mut clip = ClipInset::new();
        clip.offsets.top = px(2.0);
        let styles = [
            ViewStyle { blend_mode: BlendMode::Multiply, ..Default::default() },
            ViewStyle {
                outline: nsh_core::Outline {
                    width: px(2.0),
                    color: Color::rgba(255, 255, 255, 255),
                    ..Default::default()
                },
                ..Default::default()
            },
            ViewStyle { elevation: px(4.0), ..Default::default() },
            ViewStyle { continuous_corners: true, ..Default::default() },
            ViewStyle { backface_hidden: true, ..Default::default() },
            ViewStyle {
                effects: Some(Arc::new(Effects {
                    filters: vec![Filter::DropShadow {
                        offset_x: px(1.0),
                        offset_y: px(1.0),
                        blur: px(2.0),
                        color: Color::BLACK,
                    }],
                    ..Default::default()
                })),
                ..Default::default()
            },
            ViewStyle {
                effects: Some(Arc::new(Effects { clip_path: Some(clip), ..Default::default() })),
                ..Default::default()
            },
            ViewStyle {
                effects: Some(Arc::new(Effects { mask_images: vec![gradient(false)], ..Default::default() })),
                ..Default::default()
            },
            ViewStyle {
                effects: Some(Arc::new(Effects {
                    backdrop_filters: vec![Filter::Blur(px(4.0))],
                    ..Default::default()
                })),
                ..Default::default()
            },
            ViewStyle {
                effects: Some(Arc::new(Effects { background_images: vec![gradient(true)], ..Default::default() })),
                ..Default::default()
            },
        ];
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
        ]));
        for style in styles {
            scene.apply(&batch(vec![MountItem::ViewStyle { id: 2, style: Box::new(style) }]));
        }
        assert_eq!(scene.stats().unsupported_effects, 0);
    }

    #[test]
    fn a_repeating_gradient_repeats_the_span_between_its_end_stops() {
        let gradient = Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(0.0) },
            stops: vec![
                ColorStop { color: Color::rgba(255, 0, 0, 255), position: None },
                ColorStop { color: Color::rgba(0, 0, 255, 255), position: None },
            ],
            repeating: true,
        };
        let effects = Arc::new(Effects { background_images: vec![gradient], ..Default::default() });
        let list = styled_list(ViewStyle { effects: Some(effects), ..Default::default() }, 1.0);
        let Some(DisplayItem::FillRect { paint: Paint::Linear(gradient), .. }) =
            list.items().iter().find(|i| matches!(i, DisplayItem::FillRect { .. }))
        else {
            panic!("expected a linear gradient");
        };
        assert_eq!(gradient.repeat, Some((0.0, 1.0)));
    }

    #[test]
    fn a_zero_length_repeating_gradient_paints_the_average_of_its_stops() {
        let stop = |color: Color| ColorStop {
            color,
            position: Some(DefiniteLength::Fraction(nsh_core::geometry::percentage(0.5))),
        };
        let gradient = Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(0.0) },
            stops: vec![stop(Color::rgba(255, 0, 0, 255)), stop(Color::rgba(0, 0, 255, 255))],
            repeating: true,
        };
        let effects = Arc::new(Effects { background_images: vec![gradient], ..Default::default() });
        let list = styled_list(ViewStyle { effects: Some(effects), ..Default::default() }, 1.0);
        // Red and blue, equally weighted: css-images-3 paints the average, not the last stop.
        assert_eq!(fill_color(&list), Rgba::new(128, 0, 128, 255));
    }

    fn styled_list(style: ViewStyle, pixel_ratio: f32) -> DisplayList {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), pixel_ratio);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(10.0, 10.0, 40.0, 20.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(style) },
        ]));
        scene.display_list()
    }

    fn filter_layer(list: &DisplayList) -> Option<&[LayerFilter]> {
        list.items().iter().find_map(|item| match item {
            DisplayItem::SaveLayerFilter { filters } => Some(filters.as_slice()),
            _ => None,
        })
    }

    #[test]
    fn blurs_next_to_each_other_are_one_blur_of_the_root_of_their_squares() {
        let effects =
            Arc::new(Effects { filters: vec![Filter::Blur(px(3.0)), Filter::Blur(px(4.0))], ..Default::default() });
        let list = styled_list(
            ViewStyle {
                background_color: Color::rgba(255, 255, 255, 255),
                effects: Some(effects),
                ..Default::default()
            },
            1.0,
        );
        assert_eq!(filter_layer(&list), Some(&[LayerFilter::Blur { sigma: 5.0 }][..]));
    }

    #[test]
    fn filters_keep_their_order_and_are_in_device_pixels() {
        let effects = Arc::new(Effects {
            filters: vec![
                Filter::Invert(1.0),
                Filter::DropShadow { offset_x: px(2.0), offset_y: px(3.0), blur: px(8.0), color: Color::BLACK },
                Filter::Blur(px(2.0)),
            ],
            ..Default::default()
        });
        let list = styled_list(
            ViewStyle {
                background_color: Color::rgba(255, 255, 255, 255),
                effects: Some(effects),
                ..Default::default()
            },
            2.0,
        );
        assert_eq!(
            filter_layer(&list),
            Some(
                &[
                    LayerFilter::ColorMatrix(Filter::Invert(1.0).color_matrix().unwrap()),
                    // CSS's blur radius is twice the standard deviation: 8 px at 2x is sigma 8.
                    LayerFilter::DropShadow { offset_x: 4.0, offset_y: 6.0, sigma: 8.0, color: Rgba::BLACK },
                    LayerFilter::Blur { sigma: 4.0 },
                ][..]
            )
        );
    }

    #[test]
    fn a_blend_mode_is_one_layer_that_also_carries_the_opacity() {
        let list = styled_list(
            ViewStyle {
                background_color: Color::rgba(255, 255, 255, 255),
                blend_mode: BlendMode::Multiply,
                opacity: 0.5,
                ..Default::default()
            },
            1.0,
        );
        let layers: Vec<_> = list
            .items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::SaveLayerBlend { alpha, blend } => Some((*alpha, *blend)),
                DisplayItem::SaveLayerAlpha { .. } => panic!("opacity must not add a second layer"),
                _ => None,
            })
            .collect();
        assert_eq!(layers, vec![(0.5, LayerBlend::Css(BlendMode::Multiply))]);
    }

    #[test]
    fn a_mask_is_applied_to_the_content_with_destination_in() {
        let gradient = Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(90.0) },
            stops: vec![
                ColorStop { color: Color::rgba(0, 0, 0, 255), position: None },
                ColorStop { color: Color::rgba(0, 0, 0, 0), position: None },
            ],
            repeating: false,
        };
        let effects = Arc::new(Effects { mask_images: vec![gradient], ..Default::default() });
        let list = styled_list(
            ViewStyle {
                background_color: Color::rgba(255, 255, 255, 255),
                effects: Some(effects),
                ..Default::default()
            },
            1.0,
        );
        let items = list.items();
        let content =
            items.iter().position(|i| matches!(i, DisplayItem::FillRect { paint: Paint::Solid(_), .. })).unwrap();
        let mask = items
            .iter()
            .position(|i| matches!(i, DisplayItem::SaveLayerBlend { blend: LayerBlend::DestinationIn, .. }))
            .expect("a destination-in layer");
        assert!(content < mask, "the mask is applied after the content is drawn");
        assert!(matches!(items[mask + 1], DisplayItem::FillRect { paint: Paint::Linear(_), .. }));
    }

    #[test]
    fn two_masks_are_drawn_into_one_mask_layer() {
        let gradient = Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(90.0) },
            stops: vec![
                ColorStop { color: Color::rgba(0, 0, 0, 255), position: None },
                ColorStop { color: Color::rgba(0, 0, 0, 0), position: None },
            ],
            repeating: false,
        };
        let effects = Arc::new(Effects { mask_images: vec![gradient.clone(), gradient], ..Default::default() });
        let list = styled_list(
            ViewStyle {
                background_color: Color::rgba(255, 255, 255, 255),
                effects: Some(effects),
                ..Default::default()
            },
            1.0,
        );
        let masks = list
            .items()
            .iter()
            .filter(|i| matches!(i, DisplayItem::SaveLayerBlend { blend: LayerBlend::DestinationIn, .. }))
            .count();
        assert_eq!(masks, 1, "both masks share one destination-in layer");
        let mask_gradients =
            list.items().iter().filter(|i| matches!(i, DisplayItem::FillRect { paint: Paint::Linear(_), .. })).count();
        assert_eq!(mask_gradients, 2);
    }

    #[test]
    fn a_backdrop_filter_on_a_box_with_nothing_else_is_painted() {
        let effects = Arc::new(Effects { backdrop_filters: vec![Filter::Blur(px(4.0))], ..Default::default() });
        let list = styled_list(ViewStyle { effects: Some(effects), ..Default::default() }, 1.0);
        assert!(list.items().iter().any(|i| matches!(i, DisplayItem::BackdropFilter { .. })));
    }

    #[test]
    fn an_outline_alone_is_painted() {
        let outline =
            nsh_core::Outline { width: px(2.0), color: Color::rgba(255, 255, 255, 255), ..Default::default() };
        let list = styled_list(ViewStyle { outline, ..Default::default() }, 1.0);
        assert!(list.items().iter().any(|i| matches!(i, DisplayItem::StrokeRRect { .. })));
    }

    #[test]
    fn a_backdrop_filter_carries_the_opacity_and_sits_outside_the_opacity_layer() {
        let effects = Arc::new(Effects { backdrop_filters: vec![Filter::Blur(px(4.0))], ..Default::default() });
        let list = styled_list(
            ViewStyle {
                opacity: 0.5,
                background_color: Color::rgba(255, 255, 255, 255),
                effects: Some(effects),
                ..Default::default()
            },
            1.0,
        );
        let backdrop_at =
            list.items().iter().position(|i| matches!(i, DisplayItem::BackdropFilter { .. })).expect("backdrop");
        let alpha_at =
            list.items().iter().position(|i| matches!(i, DisplayItem::SaveLayerAlpha { .. })).expect("opacity layer");
        assert!(backdrop_at < alpha_at);
        let DisplayItem::BackdropFilter { alpha, .. } = &list.items()[backdrop_at] else { unreachable!() };
        assert_eq!(*alpha, 0.5);
    }

    /// A view with effects chosen by the bits of `bits` (bit 0 opacity, 1 blend, 2 filters, 3 backdrop,
    /// 4 two masks, 5 clip path, 6 overflow, 7 outline, 8 radius, 9 box shadow), and a child.
    fn every_effect(bits: u32) -> DisplayList {
        let on = |bit: u32| bits & (1 << bit) != 0;
        let opaque_to_clear = Gradient {
            kind: GradientKind::Linear { angle: nsh_core::geometry::deg(90.0) },
            stops: vec![
                ColorStop { color: Color::rgba(0, 0, 0, 255), position: None },
                ColorStop { color: Color::rgba(0, 0, 0, 0), position: None },
            ],
            repeating: false,
        };
        let mut effects = Effects::default();
        if on(2) {
            effects.filters = vec![
                Filter::Blur(px(2.0)),
                Filter::DropShadow { offset_x: px(2.0), offset_y: px(2.0), blur: px(4.0), color: Color::BLACK },
            ];
        }
        if on(3) {
            effects.backdrop_filters = vec![Filter::Blur(px(3.0))];
        }
        if on(4) {
            effects.mask_images = vec![opaque_to_clear.clone(), opaque_to_clear];
        }
        if on(5) {
            let mut clip = ClipInset::new();
            clip.offsets.top = px(2.0);
            effects.clip_path = Some(clip);
        }
        if on(9) {
            effects.box_shadows = vec![nsh_core::BoxShadow {
                offset_x: px(2.0),
                offset_y: px(3.0),
                blur: px(4.0),
                spread: px(0.0),
                color: Color::BLACK,
                inset: false,
            }];
        }
        let style = ViewStyle {
            background_color: Color::rgba(255, 0, 0, 255),
            opacity: if on(0) { 0.5 } else { 1.0 },
            blend_mode: if on(1) { BlendMode::Multiply } else { BlendMode::Normal },
            overflow_hidden: on(6),
            outline: if on(7) {
                nsh_core::Outline { width: px(2.0), color: Color::rgba(255, 255, 255, 255), ..Default::default() }
            } else {
                nsh_core::Outline::NONE
            },
            border_radius: if on(8) { px(6.0) } else { px(0.0) },
            effects: Some(Arc::new(effects)),
            ..Default::default()
        };
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(10.0, 10.0, 60.0, 40.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(style) },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(5.0, 5.0, 20.0, 10.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: Color::rgba(0, 0, 255, 255), ..Default::default() }),
            },
        ]));
        scene.display_list()
    }

    #[test]
    fn every_combination_of_effects_pushes_and_restores_in_pairs() {
        for bits in 0..1024u32 {
            let list = every_effect(bits);
            let mut depth = 0i32;
            for item in list.items() {
                match item {
                    DisplayItem::Save
                    | DisplayItem::SaveLayerAlpha { .. }
                    | DisplayItem::SaveLayerBlend { .. }
                    | DisplayItem::SaveLayerFilter { .. }
                    | DisplayItem::BackdropFilter { .. } => depth += 1,
                    DisplayItem::Restore => {
                        depth -= 1;
                        assert!(depth >= 0, "effects {bits:#b}: a restore without a push");
                    }
                    _ => {}
                }
            }
            assert_eq!(depth, 0, "effects {bits:#b}: unbalanced layers");
        }
    }

    #[test]
    fn an_animated_rotation_past_ninety_degrees_hides_a_backface_hidden_view() {
        let mut transform = nsh_core::Transform::IDENTITY;
        transform.push(TransformKind::RotateY, 0.0);
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 40.0, 20.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { transform, backface_hidden: true, ..Default::default() }),
            },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: Color::rgba(255, 0, 0, 255), ..Default::default() }),
            },
            MountItem::Animation(AnimationOp::CreateValue { node: 100, value: 0.0 }),
            MountItem::Animation(AnimationOp::Start {
                node: 100,
                animation: 7,
                driver: Driver::Timing {
                    to: 180.0,
                    duration_ms: 1000.0,
                    easing: Easing::Linear,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            }),
            MountItem::AnimationBindings { id: 2, bindings: vec![(AnimationProp::Transform(0), 100)] },
        ]));
        let red_drawn = |scene: &mut Scene| {
            scene.display_list().items().iter().any(|item| {
                matches!(item, DisplayItem::FillRect { paint: Paint::Solid(c), .. } if *c == Rgba::new(255, 0, 0, 255))
            })
        };
        scene.tick(0.0);
        assert!(red_drawn(&mut scene), "at 0 degrees the front face shows");
        scene.tick(0.25);
        assert!(red_drawn(&mut scene), "at 45 degrees the front face still shows");
        scene.tick(0.75);
        assert!(!red_drawn(&mut scene), "at 135 degrees the back face is skipped");
    }

    #[test]
    fn an_outline_is_a_stroke_outside_the_box_over_the_children() {
        let outline = nsh_core::Outline {
            width: px(4.0),
            offset: px(2.0),
            color: Color::rgba(255, 255, 255, 255),
            ..Default::default()
        };
        let list = styled_list(ViewStyle { outline, border_radius: px(10.0), ..Default::default() }, 1.0);
        let Some(DisplayItem::StrokeRRect { rect, radii, stroke }) =
            list.items().iter().find(|i| matches!(i, DisplayItem::StrokeRRect { .. }))
        else {
            panic!("expected an outline stroke");
        };
        // The band runs from 2 px to 6 px beyond the 40 × 20 box: the stroke's rectangle is its outer edge.
        assert_eq!(*rect, Rect::new(-6.0, -6.0, 52.0, 32.0));
        assert_eq!(*radii, Radii::uniform(16.0));
        assert_eq!(stroke.widths, [4.0; 4]);
        assert_eq!(stroke.colors, [Rgba::WHITE; 4]);
    }

    #[test]
    fn a_square_outline_corner_stays_square() {
        let outline = nsh_core::Outline {
            width: px(4.0),
            offset: px(2.0),
            color: Color::rgba(255, 255, 255, 255),
            ..Default::default()
        };
        let list = styled_list(ViewStyle { outline, ..Default::default() }, 1.0);
        let radii = list.items().iter().find_map(|item| match item {
            DisplayItem::StrokeRRect { radii, .. } => Some(*radii),
            _ => None,
        });
        assert_eq!(radii, Some(Radii::default()));
    }

    #[test]
    fn a_clip_path_is_an_inset_path_set_before_the_box_is_painted() {
        let mut clip = ClipInset::new();
        clip.offsets.top = px(5.0);
        let effects = Arc::new(Effects { clip_path: Some(clip), ..Default::default() });
        let list = styled_list(
            ViewStyle {
                background_color: Color::rgba(255, 255, 255, 255),
                effects: Some(effects),
                ..Default::default()
            },
            1.0,
        );
        let clip_at = list.items().iter().position(|i| matches!(i, DisplayItem::ClipPath { .. })).expect("clip path");
        let fill_at = list.items().iter().position(|i| matches!(i, DisplayItem::FillRect { .. })).expect("fill");
        assert!(clip_at < fill_at);
        let DisplayItem::ClipPath { shape } = &list.items()[clip_at] else { unreachable!() };
        // The inset starts 5 px down the 40 × 20 box.
        assert_eq!(shape.segments[0], ClipSegment::Move(DPoint::new(0.0, 5.0)));
        assert!(!shape.even_odd && shape.anti_alias);
    }

    #[test]
    fn continuous_corners_fill_and_clip_with_a_smooth_outline() {
        let style = |continuous_corners: bool| ViewStyle {
            background_color: Color::rgba(255, 255, 255, 255),
            border_radius: px(10.0),
            overflow_hidden: true,
            continuous_corners,
            ..Default::default()
        };
        let smooth = styled_list(style(true), 1.0);
        assert!(smooth.items().iter().any(|i| matches!(i, DisplayItem::FillPath { .. })));
        assert!(smooth.items().iter().any(|i| matches!(i, DisplayItem::ClipPath { .. })));
        assert!(
            !smooth.items().iter().any(|i| matches!(i, DisplayItem::FillRRect { .. } | DisplayItem::ClipRRect { .. }))
        );
        let circular = styled_list(style(false), 1.0);
        assert!(circular.items().iter().any(|i| matches!(i, DisplayItem::FillRRect { .. })));
        assert!(circular.items().iter().any(|i| matches!(i, DisplayItem::ClipRRect { .. })));
    }

    #[test]
    fn backface_hidden_hides_a_view_turned_past_ninety_degrees() {
        for (angle, visible) in [(0.0, true), (89.0, true), (91.0, false), (180.0, false), (270.0, true)] {
            let mut transform = nsh_core::Transform::IDENTITY;
            transform.push(TransformKind::RotateY, angle);
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
            scene.apply(&batch(vec![
                MountItem::Create { id: 2, kind: ViewKind::View },
                MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
                MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 40.0, 20.0) },
                MountItem::ViewStyle {
                    id: 2,
                    style: Box::new(ViewStyle { transform, backface_hidden: true, ..Default::default() }),
                },
                MountItem::Create { id: 3, kind: ViewKind::View },
                MountItem::Insert { parent: 2, child: 3, before: None },
                MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 10.0, 10.0) },
                MountItem::ViewStyle {
                    id: 3,
                    style: Box::new(ViewStyle { background_color: Color::rgba(255, 0, 0, 255), ..Default::default() }),
                },
            ]));
            let drawn = scene.display_list().items().iter().any(|item| {
                matches!(item, DisplayItem::FillRect { paint: Paint::Solid(c), .. } if *c == Rgba::new(255, 0, 0, 255))
            });
            assert_eq!(drawn, visible, "rotateY({angle})");
        }
    }

    #[test]
    fn depth_and_perspective_scale_with_the_pixel_ratio() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
        let mut transform = nsh_core::Transform::IDENTITY;
        transform.push(TransformKind::RotateY, 90.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle {
                    transform,
                    background_color: Color::rgba(255, 255, 255, 255),
                    ..Default::default()
                }),
            },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::Concat(matrix)) = list.items().get(1) else {
            panic!("expected a concat");
        };
        let m = matrix.0;
        assert!((m[14] - 100.0).abs() < 1e-4, "depth {:?}", m[14]);
        // The top-right device-space corner (200, 0, 0) turns a quarter around the center.
        let x = 200.0 * m[0] + m[12];
        let z = 200.0 * m[2] + m[14];
        assert!((x - 100.0).abs() < 1e-4, "x {x}");
        assert!((z + 100.0).abs() < 1e-4, "z {z}");

        let mut perspective = nsh_core::Transform::IDENTITY;
        perspective.push(TransformKind::Perspective, 1000.0);
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle {
                    transform: perspective,
                    background_color: Color::rgba(255, 255, 255, 255),
                    ..Default::default()
                }),
            },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::Concat(matrix)) = list.items().get(1) else {
            panic!("expected a concat");
        };
        assert!((matrix.0[11] + 0.0005).abs() < 1e-9, "perspective {:?}", matrix.0[11]);
    }

    #[test]
    fn insert_before_places_a_child_below_that_sibling() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut items = vec![];
        for id in [2, 3, 4] {
            items.push(MountItem::Create { id, kind: ViewKind::View });
            items.push(MountItem::Frame { id, frame: frame(0.0, 0.0, 10.0, 10.0) });
        }
        items.push(MountItem::Insert { parent: ROOT_ID, child: 2, before: None });
        items.push(MountItem::Insert { parent: ROOT_ID, child: 4, before: None });
        items.push(MountItem::Insert { parent: ROOT_ID, child: 3, before: Some(4) });
        scene.apply(&batch(items));
        assert_eq!(scene.paint_order(), vec![2, 3, 4]);
    }

    #[test]
    fn borders_keep_their_side_widths_and_colors() {
        let colors = [
            Color::rgba(255, 0, 0, 255),
            Color::rgba(0, 255, 0, 255),
            Color::rgba(0, 0, 255, 255),
            Color::rgba(255, 255, 255, 255),
        ];
        let borders = Borders {
            widths: Edges { top: px(1.0), right: px(2.0), bottom: px(3.0), left: px(4.0) },
            colors,
            style: CoreBorderStyle::Solid,
        };
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(ViewStyle { borders, ..Default::default() }) },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::StrokeRRect { stroke, .. }) =
            list.items().iter().find(|item| matches!(item, DisplayItem::StrokeRRect { .. }))
        else {
            panic!("expected a border stroke");
        };
        assert_eq!(stroke.widths, [2.0, 4.0, 6.0, 8.0]);
        assert!(!stroke.is_uniform());
        assert_eq!(
            stroke.colors,
            [
                Rgba::new(255, 0, 0, 255),
                Rgba::new(0, 255, 0, 255),
                Rgba::new(0, 0, 255, 255),
                Rgba::new(255, 255, 255, 255)
            ]
        );
    }

    #[test]
    fn image_object_position_reaches_the_item() {
        let options = ImageOptions {
            position: nsh_core::ObjectPosition::new(
                PositionAxis::end(DefiniteLength::Fraction(nsh_core::geometry::percentage(0.25))),
                PositionAxis::start(DefiniteLength::Absolute(nsh_core::geometry::AbsoluteLength::Points(px(10.0)))),
            ),
            ..Default::default()
        };
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 3, kind: ViewKind::Image },
            MountItem::Insert { parent: ROOT_ID, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 40.0, 40.0) },
            MountItem::Image {
                id: 3,
                source: Some(ImageSource { uri: "asset:pic.png".into(), ..Default::default() }),
                resize_mode: ResizeMode::Cover,
                options,
            },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::Image(image)) = list.items().iter().find(|item| matches!(item, DisplayItem::Image(_)))
        else {
            panic!("expected an image");
        };
        assert_eq!(image.position_x, AxisPosition { from_end: true, offset: AxisOffset::Fraction(0.25) });
        assert_eq!(image.position_y, AxisPosition { from_end: false, offset: AxisOffset::Points(20.0) });
    }

    #[test]
    fn image_tint_is_the_style_tint_color_not_the_svg_current_color() {
        let build = |tint: Option<Color>| {
            let options = ImageOptions { current_color: Some(Color::rgba(0, 0, 255, 255)), ..Default::default() };
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
            scene.apply(&batch(vec![
                MountItem::Create { id: 3, kind: ViewKind::Image },
                MountItem::Insert { parent: ROOT_ID, child: 3, before: None },
                MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 40.0, 40.0) },
                MountItem::ViewStyle { id: 3, style: Box::new(ViewStyle { tint_color: tint, ..Default::default() }) },
                MountItem::Image {
                    id: 3,
                    source: Some(ImageSource { uri: "asset:icon.svg".into(), ..Default::default() }),
                    resize_mode: ResizeMode::Cover,
                    options,
                },
            ]));
            scene.display_list().items().iter().find_map(|item| match item {
                DisplayItem::Image(image) => image.tint,
                _ => None,
            })
        };
        assert_eq!(build(Some(Color::rgba(255, 0, 0, 255))), Some(Rgba::new(255, 0, 0, 255)));
        assert_eq!(build(None), None);
    }

    #[test]
    fn layout_direction_reaches_the_scene() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        assert!(!scene.is_rtl());
        scene.apply(&batch(vec![MountItem::LayoutDirection { rtl: true }]));
        assert!(scene.is_rtl());
    }

    #[test]
    fn a_bad_batch_cannot_build_a_cycle_or_an_orphan() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Insert { parent: 2, child: 3, before: None },
            // An ancestor under its descendant would build a cycle.
            MountItem::Insert { parent: 3, child: 2, before: None },
            MountItem::Frame { id: 99, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle { id: 99, style: Box::new(ViewStyle::default()) },
        ]));
        assert_eq!(scene.paint_order(), vec![2, 3]);
        assert_eq!(scene.len(), 2);
        assert_eq!(scene.stats().ignored_count("Insert"), 1);
        assert_eq!(scene.stats().ignored_count("Frame"), 1);
        assert_eq!(scene.stats().ignored_count("ViewStyle"), 1);

        // A second creation drops the old node and its children; the new one starts detached.
        scene.apply(&batch(vec![MountItem::Create { id: 2, kind: ViewKind::View }]));
        assert_eq!(scene.len(), 1);
        assert_eq!(scene.paint_order(), Vec::<u32>::new());
    }

    #[test]
    fn image_bytes_are_retained_once() {
        let source = ImageSource {
            uri: "data:image/png;nsh-key=abc".into(),
            data: Some(ImageData::new(b"encoded".as_slice())),
            ..Default::default()
        };
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 3, kind: ViewKind::Image },
            MountItem::Insert { parent: ROOT_ID, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 40.0, 40.0) },
            MountItem::Image {
                id: 3,
                source: Some(source),
                resize_mode: ResizeMode::Cover,
                options: ImageOptions::default(),
            },
        ]));
        assert!(scene.display_list().items().iter().any(|item| matches!(item, DisplayItem::Image(_))));
        let record = scene.nodes.get(&3).and_then(|node| node.image.as_ref()).expect("image record");
        assert_eq!(record.data.as_deref(), Some(b"encoded".as_slice()));
        assert!(record.source.as_ref().is_some_and(|source| source.data.is_none()));
    }

    #[test]
    fn radial_length_stops_use_the_horizontal_radius() {
        let gradient = Gradient {
            kind: GradientKind::Radial {
                circle: false,
                size: GradientSize::FarthestSide,
                x: nsh_core::geometry::percentage(0.5),
                y: nsh_core::geometry::percentage(0.5),
            },
            stops: vec![
                ColorStop {
                    color: Color::rgba(255, 0, 0, 255),
                    position: Some(DefiniteLength::Fraction(nsh_core::geometry::percentage(0.0))),
                },
                ColorStop {
                    color: Color::rgba(0, 255, 0, 255),
                    position: Some(DefiniteLength::Absolute(nsh_core::geometry::AbsoluteLength::Points(px(10.0)))),
                },
                ColorStop {
                    color: Color::rgba(0, 0, 255, 255),
                    position: Some(DefiniteLength::Fraction(nsh_core::geometry::percentage(1.0))),
                },
            ],
            repeating: false,
        };
        let effects = Arc::new(Effects { background_images: vec![gradient], ..Default::default() });
        let mut scene = Scene::new(Size::new(px(50.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 100.0) },
            MountItem::ViewStyle { id: 2, style: Box::new(ViewStyle { effects: Some(effects), ..Default::default() }) },
        ]));
        let list = scene.display_list();
        let Some(DisplayItem::FillRect { paint: Paint::Radial(gradient), .. }) =
            list.items().iter().find(|item| matches!(item, DisplayItem::FillRect { .. }))
        else {
            panic!("expected a radial gradient");
        };
        assert_eq!(gradient.radius_x, 25.0);
        assert_eq!(gradient.radius_y, 50.0);
        assert!((gradient.stops[1].offset - 0.4).abs() < 1e-5, "{:?}", gradient.stops[1].offset);
    }

    fn canvas_item(list: &DisplayList) -> &CanvasItem {
        list.items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::Canvas(canvas) => Some(canvas),
                _ => None,
            })
            .expect("a canvas item")
    }

    #[test]
    fn a_canvas_reaches_the_list_and_its_arguments_reach_the_hash() {
        use nsh_core::canvas::{CanvasOp, Drawing, Num};
        let drawing = |width: f32| Drawing {
            ops: vec![CanvasOp::FillRect([Num::Const(0.0), Num::Const(0.0), Num::Const(width), Num::Const(10.0)])],
            ..Default::default()
        };
        let list_of = |drawing: Drawing| {
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
            scene.apply(&batch(vec![
                MountItem::Create { id: 2, kind: ViewKind::View },
                MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
                MountItem::Frame { id: 2, frame: frame(10.0, 10.0, 40.0, 30.0) },
                MountItem::Canvas { id: 2, drawing: Arc::new(drawing) },
            ]));
            (scene.display_list(), scene.stats().ignored_count("Canvas"))
        };
        let (list, ignored) = list_of(drawing(20.0));
        assert_eq!(ignored, 0, "a canvas is applied, not ignored");
        let canvas = canvas_item(&list);
        assert_eq!((canvas.size.width, canvas.size.height), (80.0, 60.0), "device pixels");
        assert_eq!(canvas.pixel_ratio, 2.0);
        assert_eq!(canvas.drawing.ops.len(), 1);
        let (other, _) = list_of(drawing(21.0));
        assert_ne!(list.hash(), other.hash(), "a changed argument changes the frame hash");
    }

    #[test]
    fn an_animated_canvas_slot_reaches_the_list_each_tick() {
        use nsh_core::canvas::{CanvasOp, Drawing, Num};
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::Canvas {
                id: 2,
                drawing: Arc::new(Drawing {
                    ops: vec![CanvasOp::FillRect([Num::Const(0.0), Num::Const(0.0), Num::Slot(0), Num::Const(10.0)])],
                    slots: vec![100],
                    ..Default::default()
                }),
            },
            MountItem::Animation(AnimationOp::CreateValue { node: 100, value: 0.0 }),
            MountItem::Animation(AnimationOp::Start {
                node: 100,
                animation: 7,
                driver: Driver::Timing {
                    to: 40.0,
                    duration_ms: 1000.0,
                    easing: Easing::Linear,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            }),
            MountItem::AnimationBindings { id: 2, bindings: vec![(AnimationProp::CanvasArg(0), 100)] },
        ]));
        scene.tick(0.0);
        let first = scene.display_list();
        scene.tick(0.5);
        let second = scene.display_list();
        assert_eq!(canvas_item(&first).slots, vec![CanvasValue::Number(0.0)]);
        assert_eq!(canvas_item(&second).slots, vec![CanvasValue::Number(20.0)]);
        assert_ne!(first.hash(), second.hash(), "a slot that moved changes the frame hash");
    }

    fn layout_update(transition: LayoutTransition) -> MountItem {
        MountItem::LayoutAnimation(LayoutAnimation { update: Some(transition), ..Default::default() })
    }

    fn layout_create(transition: LayoutTransition) -> MountItem {
        MountItem::LayoutAnimation(LayoutAnimation { create: Some(transition), ..Default::default() })
    }

    fn layout_delete(transition: LayoutTransition) -> MountItem {
        MountItem::LayoutAnimation(LayoutAnimation { delete: Some(transition), ..Default::default() })
    }

    fn linear(ms: f32) -> LayoutTransition {
        LayoutTransition::new(LayoutCurve::Linear, ms)
    }

    fn origin_x(scene: &Scene, id: u32) -> f32 {
        scene.nodes[&id].frame.origin.x.0
    }

    /// The offset a scroll view shows, in points.
    fn scroll_offset(scene: &Scene, id: u32) -> (f32, f32) {
        let node = &scene.nodes[&id];
        let offset = node.scroll.as_deref().expect("a scroll view").shown(node.frame.size);
        (offset.x.0, offset.y.0)
    }

    /// The opacity of the one opacity layer a list holds, if any.
    fn alpha_layer(list: &DisplayList) -> Option<f32> {
        list.items().iter().find_map(|item| match item {
            DisplayItem::SaveLayerAlpha { alpha } => Some(*alpha),
            _ => None,
        })
    }

    /// The solid fills of a list, in paint order.
    fn solid_fills(list: &DisplayList) -> Vec<Rgba> {
        list.items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::FillRect { paint: Paint::Solid(color), .. } => Some(*color),
                _ => None,
            })
            .collect()
    }

    fn red() -> Color {
        Color::rgba(255, 0, 0, 255)
    }

    fn blue() -> Color {
        Color::rgba(0, 0, 255, 255)
    }

    #[test]
    fn a_layout_animation_moves_a_frame_over_its_transition() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(0.0);
        assert_eq!(origin_x(&scene, 2), 0.0, "the move starts where the frame was");
        scene.tick(0.5);
        assert!((origin_x(&scene, 2) - 5.0).abs() < 1e-4, "middle: {}", origin_x(&scene, 2));
        assert!(scene.is_animating());
        scene.tick(1.0);
        assert_eq!(origin_x(&scene, 2), 10.0, "the end is the new frame");
        assert!(!scene.is_animating());
    }

    #[test]
    fn a_retarget_starts_from_the_frame_on_screen() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(0.0);
        scene.tick(0.5);
        assert!((origin_x(&scene, 2) - 5.0).abs() < 1e-4);
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(0.5);
        assert!((origin_x(&scene, 2) - 5.0).abs() < 1e-4, "the new move starts at 5, not at 10");
        scene.tick(1.0);
        assert!((origin_x(&scene, 2) - 2.5).abs() < 1e-4, "half way back: {}", origin_x(&scene, 2));
        scene.tick(1.5);
        assert_eq!(origin_x(&scene, 2), 0.0);
    }

    #[test]
    fn without_a_layout_animation_a_frame_jumps() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(0.0);
        scene.tick(0.5);
        assert!((origin_x(&scene, 2) - 5.0).abs() < 1e-4, "the animation is running");
        // A frame without a transition is the new frame at once, and it stops the move.
        scene.apply(&batch(vec![MountItem::Frame { id: 2, frame: frame(20.0, 0.0, 10.0, 10.0) }]));
        assert_eq!(origin_x(&scene, 2), 20.0, "it jumps");
        scene.tick(0.75);
        assert_eq!(origin_x(&scene, 2), 20.0);
        assert!(!scene.is_animating());
    }

    #[test]
    fn a_layout_animation_does_not_outlive_its_batch() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(0.0);
        scene.tick(0.5);
        assert!((origin_x(&scene, 2) - 5.0).abs() < 1e-4, "the first batch's move runs");
        // The next batch carries no transition: its frame applies at once, and the old move does not carry on.
        scene.apply(&batch(vec![MountItem::Frame { id: 2, frame: frame(20.0, 0.0, 10.0, 10.0) }]));
        assert_eq!(origin_x(&scene, 2), 20.0);
        scene.tick(1.0);
        assert_eq!(origin_x(&scene, 2), 20.0, "the next batch has no animation of its own");
    }

    #[test]
    fn a_created_view_fades_in_and_only_the_root_of_a_new_subtree_appears() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            layout_create(linear(1000.0)),
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
        ]));
        assert!(scene.nodes[&2].live.is_some());
        assert!(scene.nodes[&3].live.is_none(), "a child of a new view comes with its parent");
        scene.tick(0.0);
        scene.tick(0.5);
        assert_eq!(alpha_layer(&scene.display_list()), Some(0.5));
        scene.tick(1.0);
        assert_eq!(alpha_layer(&scene.display_list()), None);
        assert!(!scene.is_animating());
    }

    #[test]
    fn a_moved_view_does_not_fade_in() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        // A new view appears in the same batch that moves the old one under it.
        scene.apply(&batch(vec![
            layout_create(linear(1000.0)),
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::Insert { parent: 3, child: 2, before: None },
        ]));
        assert!(scene.nodes[&2].live.is_none(), "the moved view has no transition of its own");
        assert!(scene.nodes[&3].live.is_some(), "the new view fades in");
        scene.tick(0.0);
        scene.tick(0.5);
        let list = scene.display_list();
        assert_eq!(alpha_layers(&list), 1, "only the new view is in an opacity layer");
        assert_eq!(solid_fills(&list), vec![Rgba::from_color(red())]);
    }

    #[test]
    fn a_removed_view_fades_out_and_is_then_gone() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 50.0, 50.0, red())));
        scene.apply(&batch(vec![layout_delete(linear(1000.0)), MountItem::Remove { id: 2 }]));
        assert_eq!(scene.len(), 1, "it stays while it leaves");
        assert_eq!(scene.paint_order(), vec![2]);
        scene.tick(0.0);
        scene.tick(0.5);
        assert_eq!(alpha_layer(&scene.display_list()), Some(0.5));
        assert!(scene.is_animating());
        scene.tick(1.0);
        assert_eq!(scene.len(), 0, "the tick deletes what finished leaving");
        assert_eq!(scene.stats().deleted, 1);
        assert!(scene.display_list().items().is_empty());
        assert!(!scene.is_animating());
    }

    #[test]
    fn an_id_is_reused_while_the_old_view_leaves() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 50.0, 50.0, red())));
        // The core removes and deletes the view in one batch, and may reuse its id at once.
        scene.apply(&batch(vec![
            layout_delete(linear(1000.0)),
            MountItem::Remove { id: 2 },
            MountItem::Delete { id: 2 },
        ]));
        scene.apply(&batch(view_items(2, 60.0, 0.0, 20.0, 20.0, blue())));
        assert_eq!(scene.len(), 2);
        assert_eq!(scene.paint_order().iter().filter(|id| **id != 2).count(), 1);
        scene.tick(0.0);
        scene.tick(0.5);
        let list = scene.display_list();
        assert_eq!(solid_fills(&list), vec![Rgba::new(255, 0, 0, 255), Rgba::new(0, 0, 255, 255)]);
        assert_eq!(alpha_layer(&list), Some(0.5), "the old view is still fading");
        scene.tick(1.0);
        assert_eq!(scene.paint_order(), vec![2]);
        assert_eq!(origin_x(&scene, 2), 60.0);
    }

    #[test]
    fn a_parent_deleted_while_a_child_leaves_takes_the_child_with_it() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut items = view_items(2, 0.0, 0.0, 50.0, 50.0, red());
        items.extend(view_items(3, 5.0, 5.0, 10.0, 10.0, blue()));
        items.push(MountItem::Insert { parent: 2, child: 3, before: None });
        scene.apply(&batch(items));
        scene.apply(&batch(vec![
            layout_delete(linear(1000.0)),
            MountItem::Remove { id: 3 },
            MountItem::Delete { id: 2 },
            MountItem::Delete { id: 3 },
        ]));
        assert_eq!(scene.len(), 2, "both stay while the parent leaves");
        scene.tick(0.0);
        scene.tick(0.5);
        let list = scene.display_list();
        assert_eq!(alpha_layer(&list), Some(0.5), "the parent fades; the child rides with it");
        assert_eq!(solid_fills(&list).len(), 2);
        scene.tick(1.0);
        assert_eq!(scene.len(), 0);
    }

    #[test]
    fn a_scroll_view_clips_its_children_and_moves_them_by_its_offset() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Scroll },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ScrollContent { id: 2, size: Size::new(px(50.0), px(200.0)) },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(5.0, 10.0, 20.0, 20.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: blue(), ..Default::default() }),
            },
            MountItem::ScrollBy { id: 2, dx: px(0.0), dy: px(30.0) },
        ]));
        let list = scene.display_list();
        assert!(
            list.items().iter().any(|i| matches!(i, DisplayItem::ClipRect(r) if *r == Rect::new(0.0, 0.0, 50.0, 50.0)))
        );
        // The child sits at (5, 10) in the content; scrolled down 30, it is drawn at y = -20.
        assert_eq!(drawn_at(&list, blue()), (5.0, -20.0));
        // Scrolling past the end stops at the content less the viewport.
        scene.apply(&batch(vec![MountItem::ScrollBy { id: 2, dx: px(0.0), dy: px(500.0) }]));
        assert_eq!(scroll_offset(&scene, 2), (0.0, 150.0));
        assert_eq!(drawn_at(&scene.display_list(), blue()), (5.0, -140.0));
    }

    #[test]
    fn a_scroll_to_is_clamped_and_reported_once_per_change() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Scroll },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ScrollContent { id: 2, size: Size::new(px(50.0), px(200.0)) },
        ]));
        let first = scene.take_scroll_events();
        assert_eq!(first.len(), 1, "a new scroll view reports its start once");
        assert_eq!((first[0].id, first[0].applied), (2, 0));
        assert!(scene.take_scroll_events().is_empty());
        let to =
            |y: f32| MountItem::Command { id: 2, command: Command::ScrollTo { x: px(0.0), y: px(y), animated: false } };
        scene.apply(&batch(vec![to(999.0)]));
        let events = scene.take_scroll_events();
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].offset.y.0, events[0].applied), (150.0, 1), "clamped to the end of the content");
        assert_eq!(events[0].content, Size::new(px(50.0), px(200.0)));
        assert_eq!(events[0].viewport, Size::new(px(50.0), px(50.0)));
        scene.apply(&batch(vec![to(40.0)]));
        let events = scene.take_scroll_events();
        assert_eq!((events[0].offset.y.0, events[0].applied), (40.0, 2));
    }

    #[test]
    fn an_animated_scroll_to_eases_out_over_300_ms() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Scroll },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
            MountItem::ScrollContent { id: 2, size: Size::new(px(50.0), px(200.0)) },
            MountItem::Command { id: 2, command: Command::ScrollTo { x: px(0.0), y: px(100.0), animated: true } },
        ]));
        scene.tick(0.0);
        assert_eq!(scroll_offset(&scene, 2), (0.0, 0.0));
        assert!(scene.is_animating());
        // The core's ease out: 1 - (1 - t)^3, so half way in time is 87.5 of the 100 points.
        scene.tick(0.15);
        assert!((scroll_offset(&scene, 2).1 - 87.5).abs() < 1e-3, "at half time: {:?}", scroll_offset(&scene, 2));
        scene.tick(0.3);
        assert_eq!(scroll_offset(&scene, 2), (0.0, 100.0));
        assert!(!scene.is_animating());
    }

    #[test]
    fn a_sticky_cell_holds_at_the_start_and_is_pushed_out_at_the_end() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut cell = StickyCell::default();
        cell.cell = 3;
        cell.start = px(0.0);
        cell.end = px(300.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Scroll },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 100.0) },
            MountItem::ScrollContent { id: 2, size: Size::new(px(50.0), px(500.0)) },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 50.0, 20.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: blue(), ..Default::default() }),
            },
            MountItem::StickyCells { id: 2, cells: vec![cell] },
        ]));
        // Offset, and the shift the cell gets on top of its scroll: none before it sticks, the offset past
        // its start while it sticks, and the travel once it is pushed out.
        for (offset, shift) in [(0.0, None), (50.0, Some(50.0)), (350.0, Some(300.0))] {
            scene.apply(&batch(vec![MountItem::Command {
                id: 2,
                command: Command::ScrollTo { x: px(0.0), y: px(offset), animated: false },
            }]));
            let list = scene.display_list();
            assert!(
                list.items().iter().any(|i| matches!(i, DisplayItem::Translate { x, y } if *x == 0.0 && *y == -offset)),
                "the list is scrolled by {offset}"
            );
            let sticky = list.items().iter().any(|i| match (i, shift) {
                (DisplayItem::Translate { x, y }, Some(shift)) => *x == 0.0 && *y == shift,
                _ => false,
            });
            assert_eq!(sticky, shift.is_some(), "the sticky shift at {offset}");
        }
    }

    fn input_text_item(list: &DisplayList) -> &TextItem {
        list.items()
            .iter()
            .find_map(|item| match item {
                DisplayItem::Text(text) => Some(text),
                _ => None,
            })
            .expect("a text item")
    }

    #[test]
    fn a_text_input_paints_its_text_or_placeholder_in_its_content_box() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 2.0);
        let config = InputConfig {
            placeholder: "Name".into(),
            style: ResolvedTextStyle { color: Color::rgba(0, 0, 0, 255), ..Default::default() },
            ..Default::default()
        };
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Input },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(10.0, 10.0, 80.0, 30.0) },
            MountItem::Input { id: 2, config: Box::new(config.clone()) },
            MountItem::InputContent {
                id: 2,
                content: Bounds::new(Point::new(px(4.0), px(2.0)), Size::new(px(70.0), px(26.0))),
            },
            MountItem::InputValue { id: 2, text: String::new(), count: 0 },
        ]));
        let list = scene.display_list();
        let placeholder = input_text_item(&list);
        assert_eq!(placeholder.text.text, "Name");
        assert_eq!(placeholder.text.spans[0].style.color, Color::rgba(0, 0, 0, 128), "half the text color");
        assert_eq!(placeholder.origin, DPoint::new(8.0, 4.0), "the content box, in device pixels");
        assert_eq!(placeholder.size, DSize::new(140.0, 52.0));
        assert!(placeholder.center_y && placeholder.text.no_wrap);
        assert!(
            list.items()
                .iter()
                .any(|i| matches!(i, DisplayItem::ClipRect(r) if *r == Rect::new(8.0, 4.0, 140.0, 52.0)))
        );

        scene.apply(&batch(vec![MountItem::InputValue { id: 2, text: "abc".into(), count: 1 }]));
        let typed = scene.display_list();
        assert_eq!(input_text_item(&typed).text.text, "abc");
        assert_eq!(input_text_item(&typed).text.spans[0].style.color, Color::rgba(0, 0, 0, 255));
        assert_ne!(typed.hash(), list.hash(), "the text changes the frame hash");

        let secure = InputConfig { secure: true, ..config.clone() };
        scene.apply(&batch(vec![MountItem::Input { id: 2, config: Box::new(secure) }]));
        assert_eq!(input_text_item(&scene.display_list()).text.text, "\u{2022}\u{2022}\u{2022}");

        let multiline = InputConfig { multiline: true, ..config };
        scene.apply(&batch(vec![MountItem::Input { id: 2, config: Box::new(multiline) }]));
        let list = scene.display_list();
        let item = input_text_item(&list);
        assert!(!item.center_y && !item.text.no_wrap, "several lines start at the top and wrap");
    }

    #[test]
    fn a_modal_paints_on_top_of_a_stacks_top_screen() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let style = |color: Color| MountItem::ViewStyle {
            id: 0,
            style: Box::new(ViewStyle { background_color: color, ..Default::default() }),
        };
        let fill = |id: u32, color: Color| match style(color) {
            MountItem::ViewStyle { style, .. } => MountItem::ViewStyle { id, style },
            _ => unreachable!(),
        };
        let yellow = Color::rgba(255, 255, 0, 255);
        let green = Color::rgba(0, 255, 0, 255);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Stack },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::Create { id: 3, kind: ViewKind::Screen },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 100.0, 100.0) },
            fill(3, red()),
            MountItem::Create { id: 4, kind: ViewKind::Screen },
            MountItem::Insert { parent: 2, child: 4, before: None },
            MountItem::Frame { id: 4, frame: frame(0.0, 0.0, 100.0, 100.0) },
            fill(4, blue()),
            MountItem::Create { id: 5, kind: ViewKind::HeaderItem },
            MountItem::Insert { parent: 4, child: 5, before: None },
            MountItem::Frame { id: 5, frame: frame(0.0, 0.0, 20.0, 20.0) },
            fill(5, yellow),
            MountItem::Create { id: 6, kind: ViewKind::Modal },
            MountItem::Insert { parent: ROOT_ID, child: 6, before: None },
            MountItem::Frame { id: 6, frame: frame(0.0, 0.0, 100.0, 100.0) },
            fill(6, green),
        ]));
        assert_eq!(scene.paint_order(), vec![2, 3, 4, 5, 6]);
        // Only the top screen of the stack shows; the header item is the platform's, and not drawn.
        assert_eq!(solid_fills(&scene.display_list()), vec![Rgba::new(0, 0, 255, 255), Rgba::new(0, 255, 0, 255)]);
    }

    #[test]
    fn native_pieces_a_video_cannot_draw_are_counted_and_the_rest_are_not() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Scroll },
            MountItem::Component { id: 2, name: "com.example.map".into() },
            MountItem::Shader { id: 3, layer: None },
            MountItem::GpuView { id: 4, source: None },
            MountItem::ShaderTransition { id: 5, duration: std::time::Duration::from_millis(0) },
            MountItem::ComponentProps { id: 2, props: Vec::new() },
            MountItem::Command { id: ROOT_ID, command: Command::Focus },
            MountItem::ScrollBehavior { id: 2, behavior: Box::default() },
            MountItem::Refreshing { id: 2, refreshing: false },
        ]));
        let stats = scene.stats();
        assert_eq!(stats.ignored_count("Component"), 1);
        assert_eq!(stats.ignored_count("Shader"), 1);
        assert_eq!(stats.ignored_count("GpuView"), 1);
        assert_eq!(stats.ignored_count("ShaderTransition"), 1);
        assert_eq!(stats.ignored_count("ComponentProps"), 1);
        assert_eq!(stats.ignored_count("Command"), 0);
        assert_eq!(stats.ignored_count("ScrollBehavior"), 0);
        assert_eq!(stats.ignored_count("Refreshing"), 0);
    }

    /// Where the first solid fill of `color` is drawn: its rectangle's origin moved by every translation
    /// the list applies around it.
    fn drawn_at(list: &DisplayList, color: Color) -> (f32, f32) {
        let want = Rgba::from_color(color);
        let mut stack = vec![(0.0f32, 0.0f32)];
        for item in list.items() {
            let (x, y) = *stack.last().expect("the base state");
            match item {
                DisplayItem::Save
                | DisplayItem::SaveLayerAlpha { .. }
                | DisplayItem::SaveLayerBlend { .. }
                | DisplayItem::SaveLayerFilter { .. }
                | DisplayItem::BackdropFilter { .. } => stack.push((x, y)),
                DisplayItem::Restore => {
                    stack.pop();
                }
                DisplayItem::Translate { x: dx, y: dy } => {
                    *stack.last_mut().expect("the base state") = (x + dx, y + dy);
                }
                DisplayItem::FillRect { rect, paint: Paint::Solid(c) } if *c == want => {
                    return (x + rect.x, y + rect.y);
                }
                _ => {}
            }
        }
        panic!("no fill of {color:?}")
    }

    /// How many opacity layers a list holds.
    fn alpha_layers(list: &DisplayList) -> usize {
        list.items().iter().filter(|item| matches!(item, DisplayItem::SaveLayerAlpha { .. })).count()
    }

    /// A scroll view of `size` points at the root, with content of `content` points.
    fn scroll_view_at(scene: &mut Scene, id: u32, size: (f32, f32), content: (f32, f32)) {
        scene.apply(&batch(vec![
            MountItem::Create { id, kind: ViewKind::Scroll },
            MountItem::Insert { parent: ROOT_ID, child: id, before: None },
            MountItem::Frame { id, frame: frame(0.0, 0.0, size.0, size.1) },
            MountItem::ScrollContent { id, size: Size::new(px(content.0), px(content.1)) },
        ]));
    }

    fn sticky_cell(cell: u32, start: f32, end: f32) -> StickyCell {
        let mut out = StickyCell::default();
        out.cell = cell;
        out.start = px(start);
        out.end = px(end);
        out
    }

    fn scroll_to(id: u32, x: f32, y: f32, animated: bool) -> MountItem {
        MountItem::Command { id, command: Command::ScrollTo { x: px(x), y: px(y), animated } }
    }

    #[test]
    fn sticky_cells_paint_after_the_cells_around_them() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 100.0), (50.0, 500.0));
        let mut items = view_items(3, 0.0, 0.0, 50.0, 20.0, blue());
        items.push(MountItem::Insert { parent: 2, child: 3, before: None });
        items.extend(view_items(4, 0.0, 40.0, 50.0, 20.0, red()));
        items.push(MountItem::Insert { parent: 2, child: 4, before: None });
        items.push(MountItem::StickyCells { id: 2, cells: vec![sticky_cell(3, 0.0, 300.0)] });
        items.push(scroll_to(2, 0.0, 50.0, false));
        scene.apply(&batch(items));
        // Row 4 comes later but is not pinned: it paints first, and the pinned row 3 covers it.
        assert_eq!(solid_fills(&scene.display_list()), vec![Rgba::from_color(red()), Rgba::from_color(blue())]);
    }

    #[test]
    fn the_offset_reported_to_the_engine_leaves_out_the_content_inset() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 100.0), (50.0, 500.0));
        let mut behavior = ScrollBehavior::default();
        behavior.content_inset.top = px(48.0);
        scene.apply(&batch(vec![MountItem::ScrollBehavior { id: 2, behavior: Box::new(behavior) }]));
        let first = scene.take_scroll_events();
        assert_eq!(first[0].offset.y.0, -48.0, "UIKit's contentOffset: the start of the content is -48");
        scene.apply(&batch(vec![scroll_to(2, 0.0, 0.0, false)]));
        let events = scene.take_scroll_events();
        assert_eq!(events[0].offset.y.0, 0.0);
        assert_eq!(
            scene.nodes[&2].scroll.as_deref().expect("a scroll view").offset.y.0,
            48.0,
            "the raw offset keeps the inset"
        );
    }

    #[test]
    fn a_scroll_by_during_an_animated_scroll_to_moves_it_along() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 50.0), (50.0, 200.0));
        scene.apply(&batch(vec![scroll_to(2, 0.0, 100.0, true)]));
        scene.tick(0.0);
        scene.apply(&batch(vec![MountItem::ScrollBy { id: 2, dx: px(0.0), dy: px(10.0) }]));
        scene.tick(0.15);
        // The move now runs from 10 to 110: half way in time is 10 + 100 * 0.875.
        assert!((scroll_offset(&scene, 2).1 - 97.5).abs() < 1e-3, "{:?}", scroll_offset(&scene, 2));
        scene.tick(0.3);
        assert_eq!(scroll_offset(&scene, 2), (0.0, 110.0));
    }

    #[test]
    fn a_scroll_to_without_animation_ends_an_animated_one() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 50.0), (50.0, 200.0));
        scene.apply(&batch(vec![scroll_to(2, 0.0, 100.0, true)]));
        scene.tick(0.0);
        scene.apply(&batch(vec![scroll_to(2, 0.0, 20.0, false)]));
        scene.tick(0.3);
        assert_eq!(scroll_offset(&scene, 2), (0.0, 20.0));
        assert!(!scene.is_animating());
    }

    #[test]
    fn content_that_shrinks_pulls_the_offset_back_once_the_batch_is_applied() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 50.0), (50.0, 200.0));
        scene.apply(&batch(vec![scroll_to(2, 0.0, 150.0, false)]));
        scene.apply(&batch(vec![MountItem::ScrollContent { id: 2, size: Size::new(px(50.0), px(100.0)) }]));
        assert_eq!(scene.nodes[&2].scroll.as_deref().expect("a scroll view").offset.y.0, 50.0);
    }

    #[test]
    fn mirroring_counts_only_for_a_horizontal_list() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 50.0), (50.0, 200.0));
        let config = |horizontal: bool| MountItem::ScrollConfig {
            id: 2,
            horizontal,
            scrollbar_visible: false,
            replaced: false,
            scroll_value: None,
            pull_value: None,
            keyboard_dismiss: Default::default(),
            mirrored: true,
        };
        scene.apply(&batch(vec![config(false)]));
        assert!(!scene.nodes[&2].scroll.as_deref().expect("a scroll view").mirrored);
        scene.apply(&batch(vec![config(true)]));
        assert!(scene.nodes[&2].scroll.as_deref().expect("a scroll view").mirrored);
    }

    fn horizontal_scroll(scene: &mut Scene, mirrored: bool) {
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Scroll },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 50.0) },
            MountItem::ScrollContent { id: 2, size: Size::new(px(200.0), px(50.0)) },
            MountItem::ScrollConfig {
                id: 2,
                horizontal: true,
                scrollbar_visible: false,
                replaced: false,
                scroll_value: None,
                pull_value: None,
                keyboard_dismiss: Default::default(),
                mirrored,
            },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 20.0, 20.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
        ]));
    }

    #[test]
    fn a_horizontal_list_offsets_its_children_along_x() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        horizontal_scroll(&mut scene, false);
        scene.apply(&batch(vec![MountItem::ScrollBy { id: 2, dx: px(10.0), dy: px(0.0) }]));
        assert_eq!(drawn_at(&scene.display_list(), red()), (-10.0, 0.0));
    }

    #[test]
    fn a_mirrored_horizontal_list_places_its_children_at_the_mirror_image() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        horizontal_scroll(&mut scene, true);
        assert_eq!(drawn_at(&scene.display_list(), red()), (80.0, 0.0), "the child at 0 of 100 points, mirrored");
        scene.apply(&batch(vec![MountItem::ScrollBy { id: 2, dx: px(10.0), dy: px(0.0) }]));
        assert_eq!(drawn_at(&scene.display_list(), red()), (90.0, 0.0), "scrolled forward, it moves right");
    }

    #[test]
    fn nested_scroll_views_offset_their_own_children() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (100.0, 100.0), (100.0, 400.0));
        scene.apply(&batch(vec![
            MountItem::Create { id: 3, kind: ViewKind::Scroll },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 50.0, 100.0, 100.0) },
            MountItem::ScrollContent { id: 3, size: Size::new(px(100.0), px(300.0)) },
            MountItem::Create { id: 4, kind: ViewKind::View },
            MountItem::Insert { parent: 3, child: 4, before: None },
            MountItem::Frame { id: 4, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 4,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
            MountItem::ScrollBy { id: 3, dx: px(0.0), dy: px(20.0) },
        ]));
        assert_eq!(scroll_offset(&scene, 3), (0.0, 20.0));
        assert_eq!(scroll_offset(&scene, 2), (0.0, 0.0), "the outer view did not move");
        assert_eq!(drawn_at(&scene.display_list(), red()), (0.0, 30.0), "50 down the outer, 20 up the inner");
    }

    #[test]
    fn a_sticky_cell_shifts_by_its_animated_offset() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scroll_view_at(&mut scene, 2, (50.0, 100.0), (50.0, 500.0));
        let mut items = view_items(3, 0.0, 0.0, 50.0, 20.0, blue());
        items.push(MountItem::Insert { parent: 2, child: 3, before: None });
        let mut cell = sticky_cell(3, 0.0, 300.0);
        cell.offset = Some(100);
        items.extend([
            MountItem::StickyCells { id: 2, cells: vec![cell] },
            MountItem::Animation(AnimationOp::CreateValue { node: 100, value: 0.0 }),
            MountItem::Animation(AnimationOp::Start {
                node: 100,
                animation: 7,
                driver: Driver::Timing {
                    to: 30.0,
                    duration_ms: 1000.0,
                    easing: Easing::Linear,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            }),
            scroll_to(2, 0.0, 50.0, false),
        ]);
        scene.apply(&batch(items));
        scene.tick(0.0);
        // The cell sticks 50 + the value (0) from its start: it is drawn at the start of the viewport.
        assert_eq!(drawn_at(&scene.display_list(), blue()), (0.0, 0.0));
        scene.tick(0.5);
        // The value is 15 now, so the cell sticks 15 further: drawn 15 down.
        assert_eq!(drawn_at(&scene.display_list(), blue()), (0.0, 15.0));
    }

    #[test]
    fn a_native_view_is_counted_once_however_often_it_is_updated() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Component { id: 2, name: "com.example.map".into() },
            MountItem::Component { id: 2, name: "com.example.map".into() },
        ]));
        assert_eq!(scene.stats().ignored_count("Component"), 2);
        assert_eq!(scene.stats().views_left_out("Component"), 1);
    }

    #[test]
    fn a_stack_paints_only_its_top_screen_and_counts_its_header() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Stack },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::Create { id: 3, kind: ViewKind::Screen },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
            MountItem::Create { id: 4, kind: ViewKind::Screen },
            MountItem::Insert { parent: 2, child: 4, before: None },
            MountItem::Frame { id: 4, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ScreenConfig {
                id: 4,
                config: Box::new(ScreenConfig {
                    header_visible: true,
                    title: Some("Home".into()),
                    ..Default::default()
                }),
            },
            MountItem::Create { id: 5, kind: ViewKind::View },
            MountItem::Insert { parent: 4, child: 5, before: None },
            MountItem::Frame { id: 5, frame: frame(0.0, 0.0, 20.0, 20.0) },
            MountItem::ViewStyle {
                id: 5,
                style: Box::new(ViewStyle { background_color: blue(), ..Default::default() }),
            },
        ]));
        // The top screen has no fill of its own: only its child is drawn, not the screen below.
        assert_eq!(solid_fills(&scene.display_list()), vec![Rgba::from_color(blue())]);
        assert_eq!(scene.stats().views_left_out("Navigation header"), 1);
    }

    #[test]
    fn a_view_inserted_under_another_parent_moves_without_a_transition() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut items = view_items(2, 0.0, 0.0, 10.0, 10.0, red());
        items.extend(view_items(3, 0.0, 0.0, 10.0, 10.0, blue()));
        scene.apply(&batch(items));
        scene.apply(&batch(vec![
            layout_create(linear(1000.0)),
            MountItem::Insert { parent: 3, child: 2, before: None },
        ]));
        assert_eq!(scene.paint_order(), vec![3, 2]);
        assert!(scene.nodes[&2].live.is_none());
    }

    #[test]
    fn an_insert_before_a_leaving_sibling_lands_before_it() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let mut items = view_items(2, 0.0, 0.0, 10.0, 10.0, red());
        items.extend(view_items(3, 0.0, 0.0, 10.0, 10.0, blue()));
        scene.apply(&batch(items));
        scene.apply(&batch(vec![layout_delete(linear(1000.0)), MountItem::Remove { id: 2 }]));
        let mut items = view_items(4, 0.0, 0.0, 10.0, 10.0, red());
        items[1] = MountItem::Insert { parent: ROOT_ID, child: 4, before: Some(2) };
        scene.apply(&batch(items));
        assert_eq!(scene.paint_order(), vec![4, 2, 3]);
    }

    #[test]
    fn a_view_removed_and_inserted_again_in_one_batch_does_not_fade() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        scene.apply(&batch(vec![
            layout_create(linear(1000.0)),
            MountItem::LayoutAnimation(LayoutAnimation {
                create: Some(linear(1000.0)),
                delete: Some(linear(1000.0)),
                update: None,
            }),
            MountItem::Remove { id: 2 },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
        ]));
        scene.tick(0.0);
        scene.tick(0.5);
        assert_eq!(scene.len(), 1);
        assert_eq!(alpha_layers(&scene.display_list()), 0, "it never left");
        assert_eq!(solid_fills(&scene.display_list()), vec![Rgba::from_color(red())]);
    }

    #[test]
    fn a_child_deleted_with_its_parent_leaves_with_it_in_either_order() {
        for child_first in [true, false] {
            let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
            let mut items = view_items(2, 0.0, 0.0, 50.0, 50.0, red());
            items.extend(view_items(3, 5.0, 5.0, 10.0, 10.0, blue()));
            items.push(MountItem::Insert { parent: 2, child: 3, before: None });
            scene.apply(&batch(items));
            let deletes = if child_first {
                vec![MountItem::Delete { id: 3 }, MountItem::Delete { id: 2 }]
            } else {
                vec![MountItem::Delete { id: 2 }, MountItem::Delete { id: 3 }]
            };
            let mut batch_items = vec![layout_delete(linear(1000.0))];
            batch_items.extend(deletes);
            scene.apply(&batch(batch_items));
            assert_eq!(scene.len(), 2, "both stay while the parent leaves (child first: {child_first})");
            scene.tick(0.0);
            scene.tick(0.5);
            let list = scene.display_list();
            assert_eq!(alpha_layers(&list), 1, "one fade, the parent's");
            assert_eq!(solid_fills(&list).len(), 2);
            scene.tick(1.0);
            assert_eq!(scene.len(), 0, "child first: {child_first}");
        }
    }

    #[test]
    fn a_zero_duration_appears_at_once_and_a_delay_holds_the_fade() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            layout_create(linear(0.0)),
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 2,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
        ]));
        scene.tick(0.0);
        assert_eq!(alpha_layers(&scene.display_list()), 0, "a zero duration is done at once");
        assert!(!scene.is_animating());

        let delayed = LayoutTransition { delay_ms: 500.0, ..linear(1000.0) };
        scene.apply(&batch(vec![
            layout_create(delayed),
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: blue(), ..Default::default() }),
            },
        ]));
        scene.tick(0.1);
        scene.tick(0.25);
        assert_eq!(alpha_layers(&scene.display_list()), 0, "still inside the delay");
        scene.tick(1.0);
        assert_eq!(alpha_layers(&scene.display_list()), 1, "half way through the 1000 ms after the 500 ms delay");
    }

    #[test]
    fn a_stack_paints_its_top_screen_under_its_modals() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Stack },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::Create { id: 3, kind: ViewKind::Screen },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
            MountItem::Create { id: 4, kind: ViewKind::Modal },
            MountItem::Insert { parent: 2, child: 4, before: None },
            MountItem::Frame { id: 4, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 4,
                style: Box::new(ViewStyle { background_color: blue(), ..Default::default() }),
            },
        ]));
        // The modal is not the top screen: the screen paints, and the modal over it.
        assert_eq!(solid_fills(&scene.display_list()), vec![Rgba::from_color(red()), Rgba::from_color(blue())]);
        // A screen pushed after the modal is the top screen; the modal still paints over it.
        scene.apply(&batch(vec![
            MountItem::Create { id: 5, kind: ViewKind::Screen },
            MountItem::Insert { parent: 2, child: 5, before: None },
            MountItem::Frame { id: 5, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ViewStyle {
                id: 5,
                style: Box::new(ViewStyle { background_color: Color::rgba(0, 255, 0, 255), ..Default::default() }),
            },
        ]));
        assert_eq!(solid_fills(&scene.display_list()), vec![Rgba::new(0, 255, 0, 255), Rgba::from_color(blue())]);
    }

    #[test]
    fn a_frame_equal_to_a_running_moves_target_does_not_restart_it() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(view_items(2, 0.0, 0.0, 10.0, 10.0, red())));
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(0.0);
        scene.tick(0.5);
        assert!((origin_x(&scene, 2) - 5.0).abs() < 1e-4);
        // Without a transition, the target does not jump the view: the move goes on to it.
        scene.apply(&batch(vec![MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) }]));
        assert_eq!(origin_x(&scene, 2), 5.0, "no jump");
        // With a transition in the batch, the same target does not restart the move (a restart would be at 5 now).
        scene.apply(&batch(vec![
            layout_update(linear(1000.0)),
            MountItem::Frame { id: 2, frame: frame(10.0, 0.0, 10.0, 10.0) },
        ]));
        scene.tick(1.0);
        assert_eq!(origin_x(&scene, 2), 10.0, "the move that was running finishes at its time");
    }

    #[test]
    fn a_scroll_offset_is_a_whole_device_pixel_at_any_pixel_ratio() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.5);
        scroll_view_at(&mut scene, 2, (50.0, 100.0), (50.0, 500.0));
        let mut items = view_items(3, 0.0, 0.0, 50.0, 20.0, red());
        items.push(MountItem::Insert { parent: 2, child: 3, before: None });
        items.push(scroll_to(2, 0.0, 10.4, false));
        scene.apply(&batch(items));
        // 10.4 points are 15.6 device pixels: the list is moved by 16, a whole pixel.
        assert_eq!(drawn_at(&scene.display_list(), red()), (0.0, -16.0));
    }

    #[test]
    fn a_visible_header_without_a_title_counts_when_it_has_header_items() {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::Screen },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 100.0, 100.0) },
            MountItem::ScreenConfig {
                id: 2,
                config: Box::new(ScreenConfig { header_visible: true, ..Default::default() }),
            },
        ]));
        assert_eq!(scene.stats().views_left_out("Navigation header"), 0, "no title and no header items");
        scene.apply(&batch(vec![
            MountItem::Create { id: 3, kind: ViewKind::HeaderItem },
            MountItem::Insert { parent: 2, child: 3, before: None },
        ]));
        assert_eq!(scene.stats().views_left_out("Navigation header"), 1, "its header items are its header");
    }

    fn gpu_source() -> nsh_core::gpu::GpuSource {
        nsh_core::gpu::GpuSource::new(1_u8)
    }

    /// A scene with one view, id 2, at 50 × 50 points.
    fn gpu_scene() -> Scene {
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 50.0, 50.0) },
        ]));
        scene
    }

    fn red_prop(value: f64) -> MountItem {
        MountItem::ComponentProps { id: 2, props: vec![(Arc::from("red"), Some(nsh_core::JsonValue::from(value)))] }
    }

    fn has_gpu_picture(scene: &mut Scene) -> bool {
        scene
            .display_list()
            .items()
            .iter()
            .any(|item| matches!(item, DisplayItem::Image(image) if image.key.starts_with(GPU_VIEW_PREFIX)))
    }

    #[test]
    fn a_gpu_view_queues_its_renderer_then_its_props_in_mount_order() {
        let mut scene = gpu_scene();
        scene.apply(&batch(vec![MountItem::GpuView { id: 2, source: Some(gpu_source()) }, red_prop(0.5)]));
        let changes = scene.take_gpu_changes();
        assert!(
            matches!(&changes[..], [GpuChange::Set { id: 2, source: Some(_) }, GpuChange::Props { id: 2, props }] if props.len() == 1)
        );
        assert!(scene.take_gpu_changes().is_empty(), "taking the changes empties the queue");
        assert_eq!(scene.stats().views_left_out("GpuView"), 0, "a view with a renderer is not left out");
        assert_eq!(scene.stats().ignored_count("ComponentProps"), 0, "its props are applied");
    }

    #[test]
    fn an_animated_gpu_color_is_argb() {
        let color = argb_color(0x80ff0000);
        assert_eq!((color.r, color.g, color.b), (1.0, 0.0, 0.0));
        assert!((color.a - 128.0 / 255.0).abs() < 1e-6, "{}", color.a);
    }

    #[test]
    fn a_deleted_gpu_view_queues_its_removal() {
        let mut scene = gpu_scene();
        scene.apply(&batch(vec![MountItem::GpuView { id: 2, source: Some(gpu_source()) }]));
        scene.take_gpu_changes();
        scene.apply(&batch(vec![MountItem::Delete { id: 2 }]));
        assert_eq!(scene.take_gpu_changes(), vec![GpuChange::Remove { id: 2 }]);
        assert!(scene.gpu_views().is_empty());
    }

    #[test]
    fn a_gpu_view_without_a_renderer_is_left_out_and_draws_nothing() {
        let mut scene = gpu_scene();
        scene.apply(&batch(vec![MountItem::GpuView { id: 2, source: None }]));
        assert_eq!(scene.stats().views_left_out("GpuView"), 1);
        assert!(scene.gpu_views().is_empty());
        assert!(scene.take_gpu_changes().is_empty());
        assert!(!has_gpu_picture(&mut scene));
    }

    #[test]
    fn an_animated_prop_of_a_gpu_view_is_queued_once_per_change() {
        let mut scene = gpu_scene();
        scene.apply(&batch(vec![
            MountItem::GpuView { id: 2, source: Some(gpu_source()) },
            MountItem::ComponentPropSlots { id: 2, names: vec![Arc::from("red")] },
            MountItem::Animation(AnimationOp::CreateValue { node: 100, value: 0.0 }),
            MountItem::Animation(AnimationOp::Start {
                node: 100,
                animation: 7,
                driver: Driver::Timing {
                    to: 40.0,
                    duration_ms: 1000.0,
                    easing: Easing::Linear,
                    delay_ms: 0.0,
                    frame_rate: None,
                },
            }),
            MountItem::AnimationBindings { id: 2, bindings: vec![(AnimationProp::ComponentSlot(0), 100)] },
        ]));
        scene.take_gpu_changes();
        scene.tick(0.0);
        scene.tick(0.5);
        scene.tick(0.5);
        let numbers: Vec<f64> = scene
            .take_gpu_changes()
            .into_iter()
            .filter_map(|change| match change {
                GpuChange::Number { id: 2, name, value } if &*name == "red" => Some(value),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, vec![0.0, 20.0], "a value is queued when it changes, not on every tick");
    }

    #[test]
    fn a_gpu_view_is_drawn_as_a_picture_of_its_box_under_its_children() {
        let mut scene = gpu_scene();
        scene.apply(&batch(vec![
            MountItem::GpuView { id: 2, source: Some(gpu_source()) },
            MountItem::Create { id: 3, kind: ViewKind::View },
            MountItem::Insert { parent: 2, child: 3, before: None },
            MountItem::Frame { id: 3, frame: frame(0.0, 0.0, 10.0, 10.0) },
            MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: red(), ..Default::default() }),
            },
        ]));
        assert_eq!(scene.gpu_views().len(), 1);
        let list = scene.display_list();
        let pictures: Vec<&str> = list
            .items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::Image(image) => Some(&*image.key),
                _ => None,
            })
            .collect();
        assert_eq!(pictures, vec![format!("{GPU_VIEW_PREFIX}2").as_str()]);
        assert!(solid_fills(&list).contains(&Rgba::from_color(red())), "the child is still painted");
    }

    fn webgpu_canvas(context: Option<u64>) -> Scene {
        let mut scene = gpu_scene();
        let mut items = vec![MountItem::Component { id: 2, name: "webgpu.canvas".into() }];
        if let Some(context) = context {
            items.push(MountItem::ComponentProps {
                id: 2,
                props: vec![
                    (Arc::from("androidOpaque"), Some(nsh_core::JsonValue::from(false))),
                    (Arc::from("contextId"), Some(nsh_core::JsonValue::from(context))),
                ],
            });
        }
        scene.apply(&batch(items));
        scene
    }

    fn picture_keys(list: &DisplayList) -> Vec<String> {
        list.items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::Image(image) => Some(image.key.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_webgpu_canvas_is_drawn_as_the_picture_of_its_context() {
        let mut scene = webgpu_canvas(Some(7));
        assert_eq!(picture_keys(&scene.display_list()), vec!["asset:/.nsh-motion-webgpu/7".to_owned()]);
        assert_eq!(scene.stats().ignored_count("Component"), 0, "the canvas is drawn, not left out");
        assert_eq!(scene.stats().ignored_count("ComponentProps"), 0, "its props are read");
        assert_eq!(scene.webgpu_views(), vec![7]);
    }

    #[test]
    fn a_webgpu_canvas_without_a_context_draws_nothing() {
        let mut scene = webgpu_canvas(None);
        assert!(picture_keys(&scene.display_list()).is_empty());
        assert!(scene.webgpu_views().is_empty());
    }

    #[test]
    fn a_gpu_view_with_no_pixels_is_listed_but_not_drawn() {
        let mut scene = gpu_scene();
        scene.apply(&batch(vec![
            MountItem::Frame { id: 2, frame: frame(0.0, 0.0, 0.0, 0.0) },
            MountItem::GpuView { id: 2, source: Some(gpu_source()) },
        ]));
        assert_eq!(scene.gpu_views().len(), 1);
        assert!(!has_gpu_picture(&mut scene));
    }

    #[test]
    fn a_screen_id_that_left_the_tree_does_not_hide_the_screen_before_it() {
        use nsh_core::shader::{Shader, ShaderLayer, ShaderRole};
        let mut scene = Scene::new(Size::new(px(100.0), px(100.0)), 1.0);
        let program = Shader::compile("fn shade(uv: vec2f) -> vec4f { return vec4f(1.0); }").expect("compiles");
        let layer = Arc::new(ShaderLayer::new(program.clone(), &[], &mut Vec::new()).with_role(ShaderRole::Screen));
        scene.apply(&batch(vec![
            MountItem::Create { id: 2, kind: ViewKind::View },
            MountItem::Insert { parent: ROOT_ID, child: 2, before: None },
            MountItem::Shader { id: 2, layer: Some(layer) },
        ]));
        // The id of a node a leave animation re-keyed: the screen list still names it.
        scene.screens.push(99);
        scene.tick(0.0);
        let list = scene.display_list();
        assert!(
            matches!(list.items().first(), Some(DisplayItem::SaveLayerShader { item }) if item.shader == program),
            "the screen before it draws"
        );
    }
}
