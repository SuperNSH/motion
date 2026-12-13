use nsh_scene::{
    DisplayItem, DisplayList,
    display::{ClipSegment, ClipShape, Paint, Rect, Rgba},
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Bounds {
    fn right(self) -> f32 {
        self.x + self.w
    }

    fn bottom(self) -> f32 {
        self.y + self.h
    }

    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self { x, y, w: self.right().max(other.right()) - x, h: self.bottom().max(other.bottom()) - y }
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (w, h) = (self.right().min(other.right()) - x, self.bottom().min(other.bottom()) - y);
        (w > 0.0 && h > 0.0).then_some(Self { x, y, w, h })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub(crate) id: usize,
    pub(crate) parent: Option<usize>,
    pub(crate) depth: usize,
    pub(crate) kind: &'static str,
    pub(crate) bounds: Option<Bounds>,
    pub(crate) text: Option<String>,
    pub(crate) color: Option<String>,
    pub(crate) opacity: f32,
}

impl Node {
    fn is_group(&self) -> bool {
        GROUP_KINDS.contains(&self.kind)
    }
}

const GROUP_KINDS: [&str; 6] = ["group", "layer", "filter", "blend", "backdrop", "shader-layer"];

#[derive(Clone, Copy)]
struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine {
    const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    fn then(self, next: Self) -> Self {
        Self {
            a: self.a * next.a + self.c * next.b,
            b: self.b * next.a + self.d * next.b,
            c: self.a * next.c + self.c * next.d,
            d: self.b * next.c + self.d * next.d,
            e: self.a * next.e + self.c * next.f + self.e,
            f: self.b * next.e + self.d * next.f + self.f,
        }
    }

    fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }

    fn map_points(self, points: impl IntoIterator<Item = (f32, f32)>) -> Option<Bounds> {
        let mut span: Option<(f32, f32, f32, f32)> = None;
        for (x, y) in points {
            let (x, y) = self.apply(x, y);
            span = Some(match span {
                None => (x, y, x, y),
                Some((left, top, right, bottom)) => (left.min(x), top.min(y), right.max(x), bottom.max(y)),
            });
        }
        let (left, top, right, bottom) = span?;
        let bounds = Bounds { x: left, y: top, w: right - left, h: bottom - top };
        (bounds.w.is_finite() && bounds.h.is_finite()).then_some(bounds)
    }

    fn map_rect(self, rect: Rect) -> Option<Bounds> {
        let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
        self.map_points([(rect.x, rect.y), (right, rect.y), (rect.x, bottom), (right, bottom)])
    }
}

#[derive(Clone, Copy)]
struct Level {
    matrix: Affine,
    opacity: f32,
    clip: Option<Bounds>,
    clipped_out: bool,
    group: Option<usize>,
}

struct Walk {
    nodes: Vec<Node>,
    levels: Vec<Level>,
    now: Level,
}

impl Walk {
    fn depth(&self) -> usize {
        self.now.group.map_or(0, |group| self.nodes[group].depth + 1)
    }

    fn open(&mut self, kind: &'static str, alpha: f32) {
        self.levels.push(self.now);
        let id = self.nodes.len();
        self.nodes.push(Node {
            id,
            parent: self.now.group,
            depth: self.depth(),
            kind,
            bounds: None,
            text: None,
            color: None,
            opacity: self.now.opacity,
        });
        self.now.group = Some(id);
        self.now.opacity *= alpha.clamp(0.0, 1.0);
    }

    fn close(&mut self) {
        if let Some(level) = self.levels.pop() {
            self.now = level;
        }
    }

    fn clip(&mut self, bounds: Option<Bounds>) {
        let Some(bounds) = bounds else { return };
        match self.now.clip {
            Some(clip) => match clip.intersect(bounds) {
                Some(inside) => self.now.clip = Some(inside),
                None => self.now.clipped_out = true,
            },
            None => self.now.clip = Some(bounds),
        }
    }

    fn leaf(
        &mut self,
        kind: &'static str,
        local: Option<Bounds>,
        color: Option<Rgba>,
        opacity: f32,
        text: Option<String>,
    ) {
        let bounds = match (local, self.now.clip) {
            _ if self.now.clipped_out => None,
            (Some(bounds), Some(clip)) => bounds.intersect(clip),
            (bounds, None) => bounds,
            (None, Some(_)) => None,
        };
        let id = self.nodes.len();
        self.nodes.push(Node {
            id,
            parent: self.now.group,
            depth: self.depth(),
            kind,
            bounds,
            text,
            color: color.map(hex),
            opacity: self.now.opacity * opacity.clamp(0.0, 1.0),
        });
    }

    fn item(&mut self, item: &DisplayItem) {
        let matrix = self.now.matrix;
        match item {
            DisplayItem::Save => self.open("group", 1.0),
            DisplayItem::SaveLayerAlpha { alpha } => self.open("layer", *alpha),
            DisplayItem::SaveLayerFilter { .. } => self.open("filter", 1.0),
            DisplayItem::SaveLayerBlend { alpha, .. } => self.open("blend", *alpha),
            DisplayItem::BackdropFilter { alpha, .. } => self.open("backdrop", *alpha),
            DisplayItem::SaveLayerShader { .. } => self.open("shader-layer", 1.0),
            DisplayItem::Restore | DisplayItem::RestoreLayer => self.close(),
            DisplayItem::Translate { x, y } => {
                self.now.matrix = matrix.then(Affine { e: *x, f: *y, ..Affine::IDENTITY });
            }
            DisplayItem::Concat(concat) => {
                if let Some(affine) = concat.affine() {
                    self.now.matrix = matrix.then(Affine {
                        a: affine.scale_x,
                        b: affine.skew_y,
                        c: affine.skew_x,
                        d: affine.scale_y,
                        e: affine.trans_x,
                        f: affine.trans_y,
                    });
                }
            }
            DisplayItem::ClipRect(rect) | DisplayItem::ClipRRect { rect, .. } => self.clip(matrix.map_rect(*rect)),
            DisplayItem::ClipPath { shape } => self.clip(matrix.map_points(shape_points(shape))),
            DisplayItem::FillRect { rect, paint } | DisplayItem::FillRRect { rect, paint, .. } => {
                self.leaf("rect", matrix.map_rect(*rect), solid(paint), 1.0, None);
            }
            DisplayItem::StrokeRRect { rect, stroke, .. } => {
                self.leaf("border", matrix.map_rect(*rect), Some(stroke.colors[0]), 1.0, None);
            }
            DisplayItem::BoxShadow(shadow) => {
                let rect =
                    Rect { x: shadow.rect.x + shadow.offset_x, y: shadow.rect.y + shadow.offset_y, ..shadow.rect };
                self.leaf("shadow", matrix.map_rect(rect), Some(shadow.color), 1.0, None);
            }
            DisplayItem::Text(text) => {
                let rect =
                    Rect { x: text.origin.x, y: text.origin.y, width: text.size.width, height: text.size.height };
                self.leaf("text", matrix.map_rect(rect), text.color, text.opacity, Some(text.text.text.to_string()));
            }
            DisplayItem::Image(image) => {
                self.leaf("image", matrix.map_rect(image.rect), image.tint, image.opacity, Some(image.key.to_string()));
            }
            DisplayItem::FillPath { shape, paint } => {
                self.leaf("path", matrix.map_points(shape_points(shape)), solid(paint), 1.0, None);
            }
            DisplayItem::Canvas(canvas) => {
                let rect = Rect { x: 0.0, y: 0.0, width: canvas.size.width, height: canvas.size.height };
                self.leaf("canvas", matrix.map_rect(rect), None, 1.0, None);
            }
            DisplayItem::ShaderFill { item, .. } | DisplayItem::ShaderBackdrop { item } => {
                let rect = Rect { x: 0.0, y: 0.0, width: item.size.width, height: item.size.height };
                self.leaf("shader", matrix.map_rect(rect), None, 1.0, None);
            }
        }
    }
}

fn shape_points(shape: &ClipShape) -> Vec<(f32, f32)> {
    shape
        .segments
        .iter()
        .flat_map(|segment| match segment {
            ClipSegment::Move(point) | ClipSegment::Line(point) => vec![(point.x, point.y)],
            ClipSegment::Cubic(points) => points.iter().map(|point| (point.x, point.y)).collect(),
            ClipSegment::Close => Vec::new(),
        })
        .collect()
}

fn solid(paint: &Paint) -> Option<Rgba> {
    match paint {
        Paint::Solid(color) => Some(*color),
        _ => None,
    }
}

fn hex(color: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", color.r, color.g, color.b, color.a)
}

pub(crate) fn layers(list: &DisplayList) -> Vec<Node> {
    let root = Level { matrix: Affine::IDENTITY, opacity: 1.0, clip: None, clipped_out: false, group: None };
    let mut walk = Walk { nodes: Vec::new(), levels: Vec::new(), now: root };
    for item in list.items() {
        walk.item(item);
    }
    let mut nodes = walk.nodes;
    let mut filled = vec![false; nodes.len()];
    for index in (0..nodes.len()).rev() {
        let used = !nodes[index].is_group() || filled[index];
        filled[index] = used;
        if let (true, Some(parent)) = (used, nodes[index].parent) {
            filled[parent] = true;
            if let Some(bounds) = nodes[index].bounds {
                nodes[parent].bounds = Some(nodes[parent].bounds.map_or(bounds, |span| span.union(bounds)));
            }
        }
    }
    let mut renumbered = vec![None; nodes.len()];
    let mut kept = Vec::new();
    for (index, mut node) in nodes.into_iter().enumerate() {
        if !filled[index] {
            continue;
        }
        node.id = kept.len();
        node.parent = node.parent.and_then(|parent| renumbered[parent]);
        renumbered[index] = Some(node.id);
        kept.push(node);
    }
    kept
}

pub(crate) fn hit(nodes: &[Node], x: f32, y: f32) -> Option<usize> {
    let under = |node: &&Node| node.bounds.is_some_and(|bounds| bounds.contains(x, y));
    let leaf = nodes.iter().filter(under).filter(|node| !node.is_group()).max_by_key(|node| node.id);
    leaf.or_else(|| nodes.iter().filter(under).max_by_key(|node| (node.depth, node.id))).map(|node| node.id)
}

pub(crate) fn nodes_json(nodes: &[Node]) -> Value {
    Value::Array(
        nodes
            .iter()
            .map(|node| {
                json!({
                    "id": node.id,
                    "parent": node.parent,
                    "depth": node.depth,
                    "kind": node.kind,
                    "bounds": node.bounds.map(|bounds| json!({ "x": bounds.x, "y": bounds.y, "w": bounds.w, "h": bounds.h })),
                    "text": node.text,
                    "color": node.color,
                    "opacity": node.opacity,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use nsh_scene::display::{Matrix, Paint, Radii, Rect, Size};

    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect { x, y, width, height }
    }

    fn fill(r: Rect, color: Rgba) -> DisplayItem {
        DisplayItem::FillRect { rect: r, paint: Paint::solid(color) }
    }

    fn scene() -> DisplayList {
        let mut list = DisplayList::new(Size { width: 320.0, height: 180.0 }, 1.0, Rgba::TRANSPARENT);
        let mut scale = Matrix::IDENTITY;
        scale.0[0] = 2.0;
        scale.0[5] = 2.0;
        for item in [
            fill(rect(0.0, 0.0, 320.0, 180.0), Rgba::new(255, 0, 0, 255)),
            DisplayItem::Save,
            DisplayItem::Translate { x: 10.0, y: 20.0 },
            DisplayItem::SaveLayerAlpha { alpha: 0.5 },
            DisplayItem::FillRRect {
                rect: rect(0.0, 0.0, 100.0, 50.0),
                radii: Radii::uniform(4.0),
                paint: Paint::solid(Rgba::new(0, 0, 255, 255)),
            },
            DisplayItem::Restore,
            DisplayItem::Restore,
            DisplayItem::Save,
            DisplayItem::ClipRect(rect(0.0, 0.0, 50.0, 50.0)),
            fill(rect(40.0, 40.0, 100.0, 100.0), Rgba::new(0, 255, 0, 255)),
            DisplayItem::Restore,
            DisplayItem::Save,
            DisplayItem::Concat(scale),
            fill(rect(100.0, 60.0, 10.0, 10.0), Rgba::new(255, 255, 255, 128)),
            DisplayItem::Restore,
            DisplayItem::Save,
            DisplayItem::Restore,
        ] {
            list.push(item);
        }
        list
    }

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Option<Bounds> {
        Some(Bounds { x, y, w, h })
    }

    #[test]
    fn the_tree_nests_groups_and_maps_bounds_through_translations_layers_clips_and_scales() {
        let nodes = layers(&scene());
        let shape: Vec<(&str, Option<usize>, usize)> =
            nodes.iter().map(|node| (node.kind, node.parent, node.depth)).collect();
        assert_eq!(
            shape,
            [
                ("rect", None, 0),
                ("group", None, 0),
                ("layer", Some(1), 1),
                ("rect", Some(2), 2),
                ("group", None, 0),
                ("rect", Some(4), 1),
                ("group", None, 0),
                ("rect", Some(6), 1),
            ],
            "the empty group is dropped"
        );
        assert_eq!(nodes[0].bounds, bounds(0.0, 0.0, 320.0, 180.0));
        assert_eq!(nodes[0].color.as_deref(), Some("#ff0000ff"));
        assert_eq!(nodes[3].bounds, bounds(10.0, 20.0, 100.0, 50.0));
        assert_eq!(nodes[3].opacity, 0.5);
        assert_eq!(nodes[3].color.as_deref(), Some("#0000ffff"));
        assert_eq!(nodes[1].bounds, bounds(10.0, 20.0, 100.0, 50.0), "a group spans its children");
        assert_eq!(nodes[5].bounds, bounds(40.0, 40.0, 10.0, 10.0), "a clip cuts the bounds");
        assert_eq!(nodes[7].bounds, bounds(200.0, 120.0, 20.0, 20.0), "a scale maps the bounds");
        assert_eq!(nodes.iter().map(|node| node.id).collect::<Vec<_>>(), (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn a_hit_is_the_last_painted_leaf_under_the_point() {
        let nodes = layers(&scene());
        assert_eq!(hit(&nodes, 25.0, 30.0), Some(3));
        assert_eq!(hit(&nodes, 300.0, 170.0), Some(0));
        assert_eq!(hit(&nodes, 45.0, 45.0), Some(5));
        assert_eq!(hit(&nodes, 60.0, 60.0), Some(3), "the clipped part of a rect is not hit");
        assert_eq!(hit(&nodes, 130.0, 100.0), Some(0));
        assert_eq!(hit(&nodes, 210.0, 130.0), Some(7));
        assert_eq!(hit(&nodes, 400.0, 400.0), None);
    }

    #[test]
    fn the_json_names_each_node_with_its_bounds() {
        let nodes = layers(&scene());
        let json = nodes_json(&nodes);
        assert_eq!(json[3]["kind"], "rect");
        assert_eq!(json[3]["parent"], 2);
        assert_eq!(json[3]["bounds"], serde_json::json!({ "x": 10.0, "y": 20.0, "w": 100.0, "h": 50.0 }));
        assert_eq!(json[3]["opacity"], 0.5);
        assert!(json[1]["color"].is_null());
    }
}
