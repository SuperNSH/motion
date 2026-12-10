//! The retained tree: mount items in, a display list out.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use nsh_core::{
    AttributedText, BackdropMaterial, BlendMode, BorderStyle as CoreBorderStyle, Borders, Bounds, ClipInset, ColorStop,
    Filter, GlassEffect, Gradient, GradientKind, GradientSize, ImageOptions, ImageSource, MountBatch, MountItem, Point,
    Points, PositionAxis, ROOT_ID, ResizeMode, Size, TextLayout, TransformKind, ViewStyle,
    animation::{AnimValues, AnimationValue, Animator, Finished},
    canvas::Drawing,
    geometry::{Corners, DefiniteLength, REM_SIZE},
    shader::ShaderRole,
    shape::{self, Segment},
    transition::{self, Extra, Live},
};

use crate::display::{
    AxisOffset, AxisPosition, BorderStroke, BorderStyle as DisplayBorderStyle, CanvasItem, CanvasValue, ClipSegment,
    ClipShape, ConicGradient, DisplayItem, DisplayList, GradientStop, ImageFit, ImageItem, LayerBlend, LayerFilter,
    LinearGradient, Matrix, Paint, Point as DPoint, RadialGradient, Radii, Rect, Rgba, ShaderItem, Shadow,
    Size as DSize, TextItem,
};
use crate::shader::ShaderNode;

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
    /// Styles with something the display list cannot express yet, counted once per style: the
    /// `plus-darker` blend mode (no Skia blend mode) and the native materials.
    pub unsupported_effects: u64,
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
    /// The node of the screen effect or transition that draws over the whole surface.
    screen: Option<u32>,
    /// The scene time of the last tick, in seconds.
    now: f64,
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
            screen: None,
            now: 0.0,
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
    pub fn apply(&mut self, batch: &MountBatch) {
        self.stats.batches += 1;
        self.stats.items += batch.items.len() as u64;
        for item in &batch.items {
            self.animator.apply(item);
            self.apply_item(item);
        }
    }

    /// Advance to `seconds` (from the scene's start) and return the animations that finished since
    /// the last tick.
    ///
    /// Each node's style transition and keyframe animation is stepped through its
    /// [`Live`], which takes milliseconds, at `seconds * 1000`; then the animation graph ticks.
    pub fn tick(&mut self, seconds: f64) -> Vec<Finished> {
        self.now = seconds;
        for node in self.nodes.values_mut() {
            if let Some(shader) = node.shader.as_deref_mut() {
                shader.tick(seconds);
            }
        }
        let now = seconds * 1000.0;
        for node in self.nodes.values_mut() {
            let Some(live) = node.live.as_mut() else {
                continue;
            };
            live.step(now, &mut node.frame, &mut node.style);
            if live.idle() {
                node.live = None;
            }
        }
        self.animator.tick(seconds);
        std::mem::take(&mut self.animator.finished)
    }

    /// True while a graph animation, style transition or keyframe animation runs.
    pub fn is_animating(&self) -> bool {
        self.animator.animating() || self.nodes.values().any(|node| node.live.as_ref().is_some_and(|live| !live.idle()))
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
                list.push(DisplayItem::SaveLayerShader { item });
                self.paint_roots(&mut list);
                list.push(DisplayItem::RestoreLayer);
            }
            None => self.paint_roots(&mut list),
        }
        list
    }

    /// The roots, in paint order.
    fn paint_roots(&self, list: &mut DisplayList) {
        for root in &self.roots {
            self.paint_node(*root, list);
        }
    }

    /// The screen layer at this frame: the whole surface is its input, and it draws over all of it.
    fn screen_item(&self) -> Option<ShaderItem> {
        let node = self.nodes.get(&self.screen?)?;
        // Points: the surface's size in the layout, as the box of a screen layer.
        let size = DSize::new(self.viewport.width.0, self.viewport.height.0);
        node.shader.as_deref()?.item(self.now, size, self.pixel_ratio)
    }

    /// The whole screen as a list, the picture a screen transition takes before its change.
    fn record_screen(&self) -> Arc<DisplayList> {
        let size = DSize::new(self.viewport.width.0 * self.pixel_ratio, self.viewport.height.0 * self.pixel_ratio);
        let mut list = DisplayList::new(size, self.pixel_ratio, Rgba::TRANSPARENT);
        self.paint_roots(&mut list);
        Arc::new(list)
    }

    /// A node's children as a list in the node's own space: the picture a transition takes before its change.
    fn record_children(&self, id: u32) -> Arc<DisplayList> {
        let size = DSize::new(self.viewport.width.0 * self.pixel_ratio, self.viewport.height.0 * self.pixel_ratio);
        let mut list = DisplayList::new(size, self.pixel_ratio, Rgba::TRANSPARENT);
        if let Some(node) = self.nodes.get(&id) {
            for child in &node.children {
                self.paint_node(*child, &mut list);
            }
        }
        Arc::new(list)
    }

    fn apply_item(&mut self, item: &MountItem) {
        match item {
            MountItem::Create { id, .. } => {
                self.stats.created += 1;
                // A duplicate creation replaces the node; its children would otherwise be orphaned.
                if let Some(old) = self.nodes.remove(id) {
                    self.animated.remove(id);
                    self.canvas_values.remove(id);
                    for child in old.children {
                        self.delete(child);
                    }
                }
                self.nodes.insert(*id, Node::default());
            }
            MountItem::Insert { parent, child, before } => {
                if !self.insert(*parent, *child, *before) {
                    self.drop_item(item);
                }
            }
            MountItem::Remove { id } => self.detach(*id),
            MountItem::Delete { id } => self.delete(*id),
            MountItem::Frame { id, frame } => match self.nodes.get_mut(id) {
                Some(node) => node.frame = *frame,
                None => self.drop_item(item),
            },
            MountItem::ViewStyle { id, style } => {
                let Some(node) = self.nodes.get_mut(id) else {
                    self.drop_item(item);
                    return;
                };
                if unsupported_style(style) {
                    self.stats.unsupported_effects += 1;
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
                node.shader.get_or_insert_with(Default::default).set_layer(layer.clone());
                let screen =
                    layer.as_ref().is_some_and(|l| matches!(l.role, ShaderRole::Screen | ShaderRole::ScreenTransition));
                if screen {
                    self.screen = Some(*id);
                } else if self.screen == Some(*id) {
                    self.screen = None;
                }
            }
            MountItem::ShaderTransition { id, duration } => {
                let role = self.nodes.get(id).and_then(|node| node.shader.as_deref()).and_then(ShaderNode::role);
                let Some(role) = role else {
                    self.drop_item(item);
                    return;
                };
                let from = match role {
                    ShaderRole::ScreenTransition => self.record_screen(),
                    _ => self.record_children(*id),
                };
                if let Some(node) = self.nodes.get_mut(id) {
                    let shader = node.shader.get_or_insert_with(Default::default);
                    shader.queue_transition(from, duration.as_secs_f64());
                }
            }
            other => self.drop_item(other),
        }
    }

    fn drop_item(&mut self, item: &MountItem) {
        *self.stats.ignored.entry(variant_name(item)).or_default() += 1;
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
        true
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
        if self.screen == Some(id) {
            self.screen = None;
        }
        self.detach(id);
        if let Some(node) = self.nodes.remove(&id) {
            self.stats.deleted += 1;
            self.animated.remove(&id);
            self.canvas_values.remove(&id);
            for child in node.children {
                self.delete(child);
            }
        }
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

    fn paint_node(&self, id: u32, list: &mut DisplayList) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        if node.style.hidden {
            return;
        }
        let pr = self.pixel_ratio;
        let width = node.frame.size.width.0 * pr;
        let height = node.frame.size.height.0 * pr;
        if !width.is_finite() || !height.is_finite() {
            return;
        }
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
            && node.children.is_empty()
        {
            return;
        }

        let local = local_matrix(node, anim, live.and_then(Live::extra), pr);
        if node.style.backface_hidden && faces_away(&local, width, height) {
            return;
        }
        let rect = Rect::new(0.0, 0.0, width, height);
        let radii = resolved_radii(&node.style, width, height, pr);

        list.push(DisplayItem::Save);
        let (x, y) = (node.frame.origin.x.0 * pr, node.frame.origin.y.0 * pr);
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
        // Not a Skia blend mode: drawn as normal, and counted as unsupported.
        let blend = match node.style.blend_mode {
            BlendMode::PlusDarker => BlendMode::Normal,
            mode => mode,
        };
        // One layer carries the opacity, the blend mode and the mask, in CSS's order.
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

        self.paint_box(node, anim, rect, radii, pr, list);
        let shader = node
            .shader
            .as_deref()
            .and_then(|s| s.item(self.now, DSize::new(node.frame.size.width.0, node.frame.size.height.0), pr));
        let mut layer = None;
        match shader {
            Some(item) if item.role == ShaderRole::Fill => list.push(DisplayItem::ShaderFill { item, radii }),
            Some(item) if matches!(item.role, ShaderRole::Effect | ShaderRole::Transition) => layer = Some(item),
            _ => {}
        }
        let outline = outline_item(&node.style, rect, radii, pr);
        // With an outline or masks, the overflow clip closes before them, so they are not cut by it.
        let scoped = node.style.overflow_hidden && (outline.is_some() || !masks.is_empty());
        if node.style.overflow_hidden {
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
            }));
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
        for child in &node.children {
            self.paint_node(*child, list);
        }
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

/// What the display list cannot draw: the `plus-darker` blend mode, which Skia has no blend mode for,
/// and the native materials, which exist only on their own platform.
fn unsupported_style(style: &ViewStyle) -> bool {
    style.blend_mode == BlendMode::PlusDarker
        || style.glass_effect != GlassEffect::None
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
fn local_matrix(node: &Node, anim: Option<&AnimValues>, extra: Option<Extra>, pr: f32) -> Matrix {
    let frame = node.frame;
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
/// A zero-length span is an `Err` with the last stop's color: CSS paints the average of the stops
/// there, and a degenerate gradient gets the last stop instead.
fn repeat_span(repeating: bool, stops: &[GradientStop]) -> Result<Option<(f32, f32)>, Rgba> {
    if !repeating {
        return Ok(None);
    }
    let (first, last) = (stops[0].offset, stops[stops.len() - 1].offset);
    if last - first <= 1e-4 {
        return Err(stops[stops.len() - 1].color);
    }
    Ok(Some((first, last)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::{
        Color, Edges, Effects, ImageData, PositionAxis, ResolvedTextStyle, ViewKind,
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
        scene.apply(&batch(vec![MountItem::Events { id: 2, events: Default::default() }]));
        assert_eq!(scene.stats().ignored_count("Events"), 1);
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
            ViewStyle { blend_mode: BlendMode::PlusDarker, ..Default::default() },
            ViewStyle { glass_effect: GlassEffect::Regular, ..Default::default() },
            ViewStyle { backdrop_material: BackdropMaterial::Regular, ..Default::default() },
        ];
        for (count, style) in unsupported.into_iter().enumerate() {
            scene.apply(&batch(vec![MountItem::ViewStyle { id: 2, style: Box::new(style) }]));
            assert_eq!(scene.stats().unsupported_effects, count as u64 + 1);
        }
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
    fn a_zero_length_repeating_gradient_paints_its_last_stop() {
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
        assert_eq!(fill_color(&list), Rgba::new(0, 0, 255, 255));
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

        // A second creation replaces the node and drops its old children.
        scene.apply(&batch(vec![MountItem::Create { id: 2, kind: ViewKind::View }]));
        assert_eq!(scene.len(), 1);
        assert_eq!(scene.paint_order(), vec![2]);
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
}
