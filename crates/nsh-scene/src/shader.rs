//! Shader views in the scene: a node's layer, the clock of `nsh.time`, the values of its animated
//! uniforms and the transition a `ShaderTransition` runs. The painter draws what [`ShaderNode::item`]
//! gives at a frame, so it needs no state of its own.

use std::sync::Arc;

use nsh_core::{
    animation::AnimationValue,
    shader::{PROGRESS_WORD, Shader, ShaderLayer, ShaderRole, SlotKind},
};

use crate::display::{DisplayList, Rgba, ShaderItem, Size};

/// How many nested "from" pictures a recorded list may hold. A transition that starts while another runs
/// records the running one around its children; past this many levels the children alone are recorded.
pub(crate) const MAX_FROM_LEVELS: u8 = 4;

/// A transition running on a node: its picture before the change, when it started (scene seconds), and the
/// levels of `from` nesting that picture holds.
struct Transition {
    from: Arc<DisplayList>,
    start: f64,
    duration: f64,
    levels: u8,
}

/// The shader state of one node.
#[derive(Default)]
pub(crate) struct ShaderNode {
    layer: Option<Arc<ShaderLayer>>,
    /// The uniform words, with the animated slots' values written in.
    words: Arc<[u32]>,
    /// `nsh.progress`, unless an animated value moves it.
    progress: f32,
    /// Since when the clock runs (`None` while paused or without a layer), and the time it kept when it stopped.
    since: Option<f64>,
    kept: f64,
    /// A transition `ShaderTransition` queued, with its levels; the next tick starts it, so it starts at the
    /// batch's time.
    queued: Option<(Arc<DisplayList>, f64, u8)>,
    transition: Option<Transition>,
    /// The source revision of the last fill or effect shown.
    revision: u64,
}

impl ShaderNode {
    /// Shows `layer` (`None`: nothing). The animated values stay while the program does, as
    /// `ShaderView::set_layer` keeps them. Returns the source revision when it is a fill's or an effect's
    /// one not shown before.
    pub(crate) fn set_layer(&mut self, layer: Option<Arc<ShaderLayer>>) -> Option<u64> {
        let same = match (&self.layer, &layer) {
            (Some(a), Some(b)) => a.shader == b.shader && a.slots == b.slots,
            _ => false,
        };
        if let Some(next) = &layer {
            let mut words = next.uniforms.to_vec();
            if same {
                for slot in &next.slots {
                    let at = slot.word as usize;
                    let n = slot_len(slot.kind);
                    if let (Some(dst), Some(src)) = (words.get_mut(at..at + n), self.words.get(at..at + n)) {
                        dst.copy_from_slice(src);
                    }
                }
            }
            self.words = words.into();
            if next.progress_slot().is_none() {
                self.progress = next.progress.0;
            }
        }
        let fresh = match &layer {
            Some(next)
                if matches!(next.role, ShaderRole::Fill | ShaderRole::Effect)
                    && next.source_revision != 0
                    && next.source_revision != self.revision =>
            {
                self.revision = next.source_revision;
                Some(next.source_revision)
            }
            _ => None,
        };
        self.layer = layer;
        fresh
    }

    /// The layer's role, if it has one.
    pub(crate) fn role(&self) -> Option<ShaderRole> {
        self.layer.as_ref().map(|layer| layer.role)
    }

    /// The layer's program, if it has one.
    pub(crate) fn program(&self) -> Option<Shader> {
        self.layer.as_ref().map(|layer| layer.shader.clone())
    }

    /// Whether the layer draws over a box of its own (a fill) or its children (an effect).
    pub(crate) fn draws(&self) -> bool {
        self.layer.as_ref().is_some_and(|l| matches!(l.role, ShaderRole::Fill | ShaderRole::Effect))
    }

    /// Advances the clock and the transition to scene time `now` (seconds), as `Scene::tick` does.
    pub(crate) fn tick(&mut self, now: f64) {
        let running = self.layer.as_ref().is_some_and(|l| !l.paused);
        match (running, self.since) {
            (false, Some(since)) => {
                self.kept += (now - since).max(0.0);
                self.since = None;
            }
            (true, None) => self.since = Some(now),
            _ => {}
        }
        if let Some((from, duration, levels)) = self.queued.take() {
            self.transition = Some(Transition { from, start: now, duration, levels });
        }
        if self.transition.as_ref().is_some_and(|t| now - t.start >= t.duration) {
            self.transition = None;
        }
    }

    /// Queues a transition from `from` (holding `levels` nested pictures) for `duration` seconds; the next tick
    /// starts it.
    pub(crate) fn queue_transition(&mut self, from: Arc<DisplayList>, duration: f64, levels: u8) {
        self.queued = Some((from, duration, levels));
    }

    /// Writes animated slot values (the animator's canvas arguments of this node).
    pub(crate) fn write(&mut self, writes: &[(u16, AnimationValue)]) {
        let Some(layer) = self.layer.clone() else {
            return;
        };
        let mut words = self.words.to_vec();
        for &(slot, value) in writes {
            match layer.slots.get(usize::from(slot)) {
                Some(s) if s.word == PROGRESS_WORD => self.progress = value.number(),
                Some(_) => layer.write_slot(&mut words, slot, value),
                None => {}
            }
        }
        self.words = words.into();
    }

    /// The program at scene time `now`, if it draws then: a fill, an effect, a screen layer, or a
    /// transition while it runs. `size` is in points, `scale` in device pixels per point.
    pub(crate) fn item(&self, now: f64, size: Size, scale: f32) -> Option<ShaderItem> {
        self.layer_item(now, size, scale).map(|(item, _)| item)
    }

    /// The same as [`ShaderNode::item`], with the levels of `from` nesting the picture holds (0 for none).
    pub(crate) fn layer_item(&self, now: f64, size: Size, scale: f32) -> Option<(ShaderItem, u8)> {
        let layer = self.layer.as_ref()?;
        let (progress, from, levels) = match layer.role {
            ShaderRole::Transition | ShaderRole::ScreenTransition => {
                let t = self.transition.as_ref()?;
                let share = ((now - t.start) / t.duration).clamp(0.0, 1.0);
                (share as f32, Some(Arc::clone(&t.from)), t.levels)
            }
            _ => (self.progress, None, 0),
        };
        let item = ShaderItem {
            shader: layer.shader.clone(),
            words: Arc::clone(&self.words),
            size,
            scale,
            time_s: self.time(now) as f32,
            progress,
            overflow: layer.overflow.0,
            render_scale: layer.render_scale,
            role: layer.role,
            from,
            clear: Rgba::TRANSPARENT,
        };
        Some((item, levels))
    }

    /// `nsh.time` at scene time `now`: the kept time plus the running share.
    fn time(&self, now: f64) -> f64 {
        self.kept + self.since.map_or(0.0, |since| (now - since).max(0.0))
    }
}

/// How many words a slot of `kind` writes.
fn slot_len(kind: SlotKind) -> usize {
    match kind {
        SlotKind::F32 | SlotKind::I32 | SlotKind::U32 => 1,
        SlotKind::Rgb => 3,
        SlotKind::Rgba => 4,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use nsh_core::{
        Color, MountBatch, MountItem, ROOT_ID, ViewKind, ViewStyle,
        geometry::{Bounds, Percentage, Point, Size as CoreSize, px},
        shader::{Shader, ShaderLayer, ShaderRole, UniformValue},
    };

    use crate::{
        Scene,
        display::{DisplayItem, DisplayList, Paint, Rgba, ShaderItem, Size as DSize},
    };

    use super::*;

    const SOLID: &str = "fn shade(uv: vec2f) -> vec4f { return vec4f(0.5, 0.5, 0.5, 1.0); }";
    const ANIMATED: &str = "fn shade(uv: vec2f) -> vec4f { return vec4f(uv, fract(nsh.time), 1.0); }";
    const TINTED: &str = "struct Uniforms { color: vec4f }\nfn shade(uv: vec2f) -> vec4f { return uniforms.color; }";
    const CROSSFADE: &str =
        "fn shade(uv: vec2f) -> vec4f { return mix(sample_from(uv), sample_to(uv), nsh.progress); }";

    fn batch(items: Vec<MountItem>) -> MountBatch {
        MountBatch { items }
    }

    fn scene() -> Scene {
        Scene::new(CoreSize::new(px(100.0), px(100.0)), 1.0)
    }

    fn view(id: u32, x: f32, y: f32, width: f32, height: f32, color: Color) -> Vec<MountItem> {
        view_in(ROOT_ID, id, x, y, width, height, color)
    }

    fn view_in(parent: u32, id: u32, x: f32, y: f32, width: f32, height: f32, color: Color) -> Vec<MountItem> {
        vec![
            MountItem::Create { id, kind: ViewKind::View },
            MountItem::Insert { parent, child: id, before: None },
            MountItem::Frame { id, frame: Bounds::new(Point::new(px(x), px(y)), CoreSize::new(px(width), px(height))) },
            MountItem::ViewStyle { id, style: Box::new(ViewStyle { background_color: color, ..Default::default() }) },
        ]
    }

    fn layer(source: &str, uniforms: &[(&str, UniformValue)], role: ShaderRole) -> Arc<ShaderLayer> {
        let shader = Shader::compile(source).expect("the shader compiles");
        let values: Vec<(Arc<str>, UniformValue)> = uniforms.iter().map(|(n, v)| ((*n).into(), v.clone())).collect();
        let mut warnings = Vec::new();
        Arc::new(ShaderLayer::new(shader, &values, &mut warnings).with_role(role))
    }

    /// The shader items of a list, in paint order: fills and layers.
    fn shaders(list: &DisplayList) -> Vec<&ShaderItem> {
        list.items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::ShaderFill { item, .. } | DisplayItem::SaveLayerShader { item } => Some(&**item),
                _ => None,
            })
            .collect()
    }

    fn fill_colors(list: &DisplayList) -> Vec<Rgba> {
        list.items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::FillRect { paint: Paint::Solid(color), .. } => Some(*color),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_fill_draws_over_its_box_before_its_children() {
        let mut scene = scene();
        let mut items = view(2, 10.0, 20.0, 30.0, 10.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(SOLID, &[], ShaderRole::Fill)) });
        items.extend(view_in(2, 3, 0.0, 0.0, 5.0, 5.0, Color::rgba(255, 0, 0, 255)));
        scene.apply(&batch(items));
        scene.tick(0.0);
        let list = scene.display_list();
        let fill =
            list.items().iter().position(|item| matches!(item, DisplayItem::ShaderFill { .. })).expect("a fill item");
        let child = list
            .items()
            .iter()
            .position(|item| matches!(item, DisplayItem::FillRect { .. }))
            .expect("the child's background");
        assert!(fill < child, "the fill is under the children");
        match &list.items()[fill] {
            DisplayItem::ShaderFill { item, radii } => {
                assert_eq!(item.size, DSize::new(30.0, 10.0));
                assert!(radii.is_zero());
                assert_eq!(item.role, ShaderRole::Fill);
            }
            other => panic!("expected a fill, got {other:?}"),
        }
    }

    #[test]
    fn an_effect_wraps_its_children_and_draws_no_fill() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 50.0, 50.0, Color::rgba(255, 255, 255, 255));
        items.push(MountItem::Shader { id: 2, layer: Some(layer(SOLID, &[], ShaderRole::Effect)) });
        items.extend(view_in(2, 3, 0.0, 0.0, 5.0, 5.0, Color::rgba(255, 0, 0, 255)));
        scene.apply(&batch(items));
        scene.tick(0.0);
        let list = scene.display_list();
        assert!(!list.items().iter().any(|item| matches!(item, DisplayItem::ShaderFill { .. })));
        let open = list
            .items()
            .iter()
            .position(|item| matches!(item, DisplayItem::SaveLayerShader { .. }))
            .expect("the layer opens");
        let close =
            list.items().iter().position(|item| matches!(item, DisplayItem::RestoreLayer)).expect("the layer closes");
        assert_eq!(fill_colors(&list), [Rgba::new(255, 255, 255, 255), Rgba::new(255, 0, 0, 255)]);
        let child_at =
            list.items().iter().rposition(|item| matches!(item, DisplayItem::FillRect { .. })).expect("the child");
        assert!(open < child_at && child_at < close, "the child is inside the layer, the box is not");
    }

    #[test]
    fn a_uniform_changes_the_hash() {
        let hash = |color: u32| {
            let mut scene = scene();
            let uniforms = [("color", UniformValue::Color(Color(color)))];
            let mut items = view(2, 0.0, 0.0, 10.0, 10.0, Color::TRANSPARENT);
            items.push(MountItem::Shader { id: 2, layer: Some(layer(TINTED, &uniforms, ShaderRole::Fill)) });
            scene.apply(&batch(items));
            scene.tick(0.0);
            scene.display_list().hash()
        };
        assert_eq!(hash(0xff0000ff), hash(0xff0000ff));
        assert_ne!(hash(0xff0000ff), hash(0x0000ffff));
    }

    #[test]
    fn time_changes_the_hash_only_for_an_animated_program() {
        let hash_at = |source: &str, seconds: f64| {
            let mut scene = scene();
            let mut items = view(2, 0.0, 0.0, 10.0, 10.0, Color::TRANSPARENT);
            items.push(MountItem::Shader { id: 2, layer: Some(layer(source, &[], ShaderRole::Fill)) });
            scene.apply(&batch(items));
            scene.tick(0.0);
            scene.tick(seconds);
            scene.display_list().hash()
        };
        assert_ne!(hash_at(ANIMATED, 0.0), hash_at(ANIMATED, 0.5));
        assert_eq!(hash_at(SOLID, 0.0), hash_at(SOLID, 0.5));
    }

    #[test]
    fn progress_changes_the_hash() {
        let hash = |progress: f32| {
            let mut scene = scene();
            let shader = Shader::compile(CROSSFADE).expect("compiles");
            let mut warnings = Vec::new();
            let layer = ShaderLayer::new(shader, &[], &mut warnings)
                .with_role(ShaderRole::Effect)
                .with_progress(Percentage(progress), None);
            let mut items = view(2, 0.0, 0.0, 10.0, 10.0, Color::TRANSPARENT);
            items.push(MountItem::Shader { id: 2, layer: Some(Arc::new(layer)) });
            scene.apply(&batch(items));
            scene.tick(0.0);
            scene.display_list().hash()
        };
        assert_ne!(hash(0.25), hash(0.75));
    }

    #[test]
    fn the_clock_starts_when_the_shader_mounts() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 10.0, 10.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(ANIMATED, &[], ShaderRole::Fill)) });
        scene.tick(1.0);
        scene.apply(&batch(items));
        scene.tick(1.0);
        assert_eq!(shaders(&scene.display_list())[0].time_s, 0.0);
        scene.tick(1.5);
        assert_eq!(shaders(&scene.display_list())[0].time_s, 0.5);
    }

    #[test]
    fn a_paused_clock_keeps_its_time_until_it_runs_again() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 10.0, 10.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(ANIMATED, &[], ShaderRole::Fill)) });
        scene.apply(&batch(items));
        scene.tick(0.0);
        let paused =
            ShaderLayer::new(Shader::compile(ANIMATED).expect("compiles"), &[], &mut Vec::new()).with_paused(true);
        scene.apply(&batch(vec![MountItem::Shader { id: 2, layer: Some(Arc::new(paused)) }]));
        scene.tick(1.0);
        scene.tick(2.0);
        assert_eq!(shaders(&scene.display_list())[0].time_s, 1.0);
        scene.apply(&batch(vec![MountItem::Shader { id: 2, layer: Some(layer(ANIMATED, &[], ShaderRole::Fill)) }]));
        scene.tick(3.0);
        scene.tick(3.5);
        assert_eq!(shaders(&scene.display_list())[0].time_s, 1.5);
    }

    #[test]
    fn a_transition_runs_from_its_start_to_its_end() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 50.0, 50.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(CROSSFADE, &[], ShaderRole::Transition)) });
        items.extend(view_in(2, 3, 0.0, 0.0, 5.0, 5.0, Color::rgba(255, 0, 0, 255)));
        scene.apply(&batch(items));
        scene.tick(0.0);
        scene.apply(&batch(vec![MountItem::ShaderTransition { id: 2, duration: Duration::from_millis(300) }]));
        // The child changes in the same batch: the transition's picture before it is the red child.
        scene.apply(&batch(vec![MountItem::ViewStyle {
            id: 3,
            style: Box::new(ViewStyle { background_color: Color::rgba(0, 0, 255, 255), ..Default::default() }),
        }]));
        scene.tick(1.0);
        let start = scene.display_list();
        let layer_item = shaders(&start)[0].clone();
        assert_eq!(layer_item.progress, 0.0);
        let from = layer_item.from.as_ref().expect("the picture before the change");
        assert_eq!(fill_colors(from), [Rgba::new(255, 0, 0, 255)]);
        assert_eq!(fill_colors(&start), [Rgba::new(0, 0, 255, 255)], "the children to show now, as sample_to");

        scene.tick(1.15);
        let middle = shaders(&scene.display_list())[0].progress;
        assert!((middle - 0.5).abs() < 1e-4, "progress {middle}");

        scene.tick(1.3);
        assert!(shaders(&scene.display_list()).is_empty(), "the children show as they are once it ends");
    }

    #[test]
    fn a_transition_picture_is_part_of_the_hash() {
        let hash = |before: Color| {
            let mut scene = scene();
            let mut items = view(2, 0.0, 0.0, 50.0, 50.0, Color::TRANSPARENT);
            items.push(MountItem::Shader { id: 2, layer: Some(layer(CROSSFADE, &[], ShaderRole::Transition)) });
            items.extend(view_in(2, 3, 0.0, 0.0, 5.0, 5.0, before));
            scene.apply(&batch(items));
            scene.tick(0.0);
            scene.apply(&batch(vec![MountItem::ShaderTransition { id: 2, duration: Duration::from_millis(300) }]));
            scene.apply(&batch(vec![MountItem::ViewStyle {
                id: 3,
                style: Box::new(ViewStyle { background_color: Color::rgba(0, 255, 0, 255), ..Default::default() }),
            }]));
            scene.tick(0.1);
            scene.display_list().hash()
        };
        assert_ne!(hash(Color::rgba(255, 0, 0, 255)), hash(Color::rgba(0, 0, 255, 255)));
    }

    #[test]
    fn a_screen_layer_wraps_the_whole_frame_until_its_node_goes() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 0.0, 0.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(SOLID, &[], ShaderRole::Screen)) });
        items.extend(view(3, 0.0, 0.0, 10.0, 10.0, Color::rgba(255, 0, 0, 255)));
        scene.apply(&batch(items));
        scene.tick(0.0);
        let list = scene.display_list();
        assert!(matches!(list.items().first(), Some(DisplayItem::SaveLayerShader { .. })));
        assert!(matches!(list.items().last(), Some(DisplayItem::RestoreLayer)));
        assert_eq!(fill_colors(&list), [Rgba::new(255, 0, 0, 255)]);

        scene.apply(&batch(vec![MountItem::Delete { id: 2 }]));
        scene.tick(0.1);
        let list = scene.display_list();
        assert!(shaders(&list).is_empty(), "the screen layer leaves with its node");
    }

    /// The nesting of `from` pictures in `list`: 0 for none, otherwise one plus the deepest one inside.
    fn from_levels(list: &DisplayList) -> usize {
        list.items()
            .iter()
            .filter_map(|item| match item {
                DisplayItem::SaveLayerShader { item } => item.from.as_deref().map(|from| 1 + from_levels(from)),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    fn revisioned(revision: u64) -> Arc<ShaderLayer> {
        let mut layer = ShaderLayer::new(Shader::compile(SOLID).expect("compiles"), &[], &mut Vec::new())
            .with_role(ShaderRole::Fill);
        layer.source_revision = revision;
        Arc::new(layer)
    }

    #[test]
    fn a_new_source_revision_is_reported_once_for_the_engine() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 10.0, 10.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(revisioned(7)) });
        scene.apply(&batch(items));
        scene.tick(0.0);
        assert_eq!(scene.take_new_shaders(), [(2, 7)]);
        // The same source with new uniforms keeps its revision.
        scene.apply(&batch(vec![MountItem::Shader { id: 2, layer: Some(revisioned(7)) }]));
        assert!(scene.take_new_shaders().is_empty());
        scene.apply(&batch(vec![MountItem::Shader { id: 2, layer: Some(revisioned(8)) }]));
        assert_eq!(scene.take_new_shaders(), [(2, 8)]);
    }

    #[test]
    fn a_transition_that_starts_while_one_runs_nests_it_up_to_four_levels() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 50.0, 50.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(CROSSFADE, &[], ShaderRole::Transition)) });
        items.extend(view_in(2, 3, 0.0, 0.0, 5.0, 5.0, Color::rgba(255, 0, 0, 255)));
        scene.apply(&batch(items));
        scene.tick(0.0);
        let mut levels = Vec::new();
        for step in 1..=6 {
            let now = f64::from(step);
            // Each transition starts while the previous one still runs (0.3 s long, ticked 0.1 s apart).
            scene.apply(&batch(vec![MountItem::ShaderTransition { id: 2, duration: Duration::from_millis(300) }]));
            scene.tick(now);
            let list = scene.display_list();
            let from = shaders(&list)[0].from.clone().expect("the transition's picture");
            levels.push(from_levels(&from));
            scene.tick(now + 0.1);
        }
        assert_eq!(levels, [0, 1, 2, 3, 4, 0], "four levels, then the children alone");
    }

    #[test]
    fn the_last_screen_layer_draws_until_it_goes_and_the_one_before_draws_again() {
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 0.0, 0.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(SOLID, &[], ShaderRole::Screen)) });
        items.extend(view(3, 0.0, 0.0, 0.0, 0.0, Color::TRANSPARENT));
        items.push(MountItem::Shader { id: 3, layer: Some(layer(ANIMATED, &[], ShaderRole::Screen)) });
        scene.apply(&batch(items));
        scene.tick(0.0);
        let program = |scene: &mut Scene| -> Shader {
            let list = scene.display_list();
            shaders(&list)[0].shader.clone()
        };
        assert_eq!(program(&mut scene), Shader::compile(ANIMATED).expect("compiles"));
        scene.apply(&batch(vec![MountItem::Delete { id: 3 }]));
        scene.tick(0.1);
        assert_eq!(program(&mut scene), Shader::compile(SOLID).expect("compiles"));
    }

    #[test]
    fn a_screen_layer_starts_from_the_scene_background() {
        let mut scene = scene();
        scene.set_background(Color::rgba(255, 255, 255, 255));
        let mut items = view(2, 0.0, 0.0, 0.0, 0.0, Color::TRANSPARENT);
        items.push(MountItem::Shader { id: 2, layer: Some(layer(SOLID, &[], ShaderRole::Screen)) });
        scene.apply(&batch(items));
        scene.tick(0.0);
        let list = scene.display_list();
        assert_eq!(shaders(&list)[0].clear, Rgba::new(255, 255, 255, 255));
    }

    #[test]
    fn a_transition_that_reads_the_backdrop_takes_it_before_its_box_draws() {
        const BACKDROP_CROSSFADE: &str = "fn shade(uv: vec2f) -> vec4f { return mix(sample_from(uv), sample_to(uv) + 0.0 * sample_backdrop(uv), nsh.progress); }";
        let mut scene = scene();
        let mut items = view(2, 0.0, 0.0, 50.0, 50.0, Color::rgba(255, 0, 0, 255));
        items.push(MountItem::Shader { id: 2, layer: Some(layer(BACKDROP_CROSSFADE, &[], ShaderRole::Transition)) });
        items.extend(view_in(2, 3, 0.0, 0.0, 5.0, 5.0, Color::rgba(0, 0, 255, 255)));
        scene.apply(&batch(items));
        scene.tick(0.0);
        scene.apply(&batch(vec![MountItem::ShaderTransition { id: 2, duration: Duration::from_millis(300) }]));
        scene.tick(0.1);
        let list = scene.display_list();
        let backdrop = list
            .items()
            .iter()
            .position(|item| matches!(item, DisplayItem::ShaderBackdrop { .. }))
            .expect("the backdrop of the running transition");
        let layer_at = list
            .items()
            .iter()
            .position(|item| matches!(item, DisplayItem::SaveLayerShader { .. }))
            .expect("the transition's layer");
        assert!(backdrop < layer_at, "the backdrop is taken before the box draws");
        let DisplayItem::ShaderBackdrop { item } = &list.items()[backdrop] else { unreachable!() };
        assert!(item.from.is_none(), "the backdrop carries no copy of the picture before the change");
        // Once the transition ends it takes no backdrop.
        scene.tick(0.5);
        assert!(!scene.display_list().items().iter().any(|item| matches!(item, DisplayItem::ShaderBackdrop { .. })));
    }
}
