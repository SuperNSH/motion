use std::path::Path;
use std::sync::Arc;

use glam::Vec2;
use skrifa::{
    FontRef, GlyphId, MetadataProvider as _,
    instance::{LocationRef, Size},
    metrics::GlyphMetrics,
    outline::{DrawSettings, OutlinePen},
    raw::TableProvider as _,
    string::StringId,
};

use crate::error::{Error, Result};
use crate::extrude;
use crate::scene::Mesh;

const INTER_REGULAR: &[u8] = include_bytes!("../../nsh-render/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../nsh-render/fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../nsh-render/fonts/Inter-Bold.ttf");

const CURVE_STEPS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Text3DOptions {
    pub size: f32,
    pub depth: f32,
    pub line_height: f32,
    pub align: TextAlign,
    pub font_family: String,
    pub font_weight: u16,
}

impl Default for Text3DOptions {
    fn default() -> Self {
        Self {
            size: 1.0,
            depth: 0.2,
            line_height: 1.25,
            align: TextAlign::Center,
            font_family: "Inter".to_owned(),
            font_weight: 700,
        }
    }
}

#[derive(Clone)]
struct FontFaceEntry {
    families: Vec<String>,
    weight: u16,
    bytes: Arc<[u8]>,
}

#[derive(Clone, Default)]
pub struct FontBook {
    entries: Vec<FontFaceEntry>,
}

impl FontBook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_bytes(&mut self, bytes: impl Into<Arc<[u8]>>) -> Result<String> {
        let bytes: Arc<[u8]> = bytes.into();
        let (families, weight) = inspect_font(&bytes)?;
        let primary = families[0].clone();
        self.push_unique(families, weight, bytes);
        Ok(primary)
    }

    pub fn register_named(
        &mut self,
        family: impl Into<String>,
        weight: u16,
        bytes: impl Into<Arc<[u8]>>,
    ) -> Result<()> {
        if !(1..=1000).contains(&weight) {
            return Err(Error::new(format!("Text3D: fontWeight must be from 1 to 1000, got {weight}")));
        }
        let family = family.into();
        if family.trim().is_empty() {
            return Err(Error::new("Text3D: font family name cannot be empty"));
        }
        let bytes: Arc<[u8]> = bytes.into();
        let _ = inspect_font(&bytes)?;
        self.push_unique(vec![family], weight, bytes);
        Ok(())
    }

    pub fn load_file(&mut self, path: impl AsRef<Path>) -> Result<String> {
        let path = path.as_ref();
        let bytes = std::fs::read(path)
            .map_err(|error| Error::new(format!("Text3D: reading font {}: {error}", path.display())))?;
        self.register_bytes(bytes)
    }

    pub fn resolve(&self, family: &str, weight: u16) -> Result<&[u8]> {
        let matching = self
            .entries
            .iter()
            .filter(|entry| entry.families.iter().any(|candidate| candidate.eq_ignore_ascii_case(family)))
            .min_by_key(|entry| entry.weight.abs_diff(weight));
        if let Some(entry) = matching {
            return Ok(&entry.bytes);
        }
        if family.eq_ignore_ascii_case("Inter") {
            return Ok(match weight {
                0..600 => INTER_REGULAR,
                600..700 => INTER_SEMIBOLD,
                _ => INTER_BOLD,
            });
        }
        Err(Error::new(format!("Text3D: no font named {family}: register it, provide a font path, or use Inter")))
    }

    fn push_unique(&mut self, families: Vec<String>, weight: u16, bytes: Arc<[u8]>) {
        if let Some(existing) = self.entries.iter_mut().find(|entry| entry.bytes.as_ref() == bytes.as_ref()) {
            for family in families {
                if !existing.families.iter().any(|name| name.eq_ignore_ascii_case(&family)) {
                    existing.families.push(family);
                }
            }
            return;
        }
        self.entries.push(FontFaceEntry { families, weight, bytes });
    }
}

fn inspect_font(bytes: &[u8]) -> Result<(Vec<String>, u16)> {
    let font = FontRef::new(bytes)
        .map_err(|error| Error::new(format!("Text3D: font data is not a readable TTF/OTF: {error}")))?;
    let head = font.head().map_err(|_| Error::new("Text3D: font is missing its head table"))?;
    if head.units_per_em() == 0 {
        return Err(Error::new("Text3D: font has units_per_em equal to 0"));
    }
    let mut families = Vec::new();
    for id in [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME] {
        for text in font.localized_strings(id) {
            let name = text.to_string();
            let trimmed = name.trim();
            if !trimmed.is_empty() && !families.iter().any(|existing: &String| existing.eq_ignore_ascii_case(trimmed)) {
                families.push(trimmed.to_owned());
            }
        }
    }
    if families.is_empty() {
        return Err(Error::new("Text3D: font has no family name in its name table"));
    }
    let weight = font.os2().map_or(400, |os2| os2.us_weight_class()).clamp(1, 1000);
    Ok((families, weight))
}

pub fn text_contours(text: &str, options: &Text3DOptions, fonts: &FontBook) -> Result<Vec<Vec<Vec2>>> {
    if !(options.size.is_finite() && options.size > 0.0) {
        return Err(Error::new(format!("Text3D: size must be above 0, got {}", options.size)));
    }
    if !(options.line_height.is_finite() && options.line_height > 0.0) {
        return Err(Error::new(format!("Text3D: lineHeight must be above 0, got {}", options.line_height)));
    }
    if !(1..=1000).contains(&options.font_weight) {
        return Err(Error::new(format!("Text3D: fontWeight must be from 1 to 1000, got {}", options.font_weight)));
    }

    let font_bytes = fonts.resolve(&options.font_family, options.font_weight)?;
    let font = FontRef::new(font_bytes)
        .map_err(|error| Error::new(format!("Text3D: could not parse {}: {error}", options.font_family)))?;
    let units_per_em =
        f32::from(font.head().map_err(|_| Error::new("Text3D: font is missing its head table"))?.units_per_em());
    if units_per_em <= 0.0 {
        return Err(Error::new("Text3D: font has invalid units_per_em"));
    }

    let scale = options.size / units_per_em;
    let location = font.axes().location([("wght", f32::from(options.font_weight))]);
    let loc_ref = LocationRef::from(&location);
    let charmap = font.charmap();
    let outlines = font.outline_glyphs();
    let glyph_metrics = GlyphMetrics::new(&font, Size::unscaled(), loc_ref);

    type ShapedLine = (Vec<(Option<GlyphId>, f32)>, f32);
    let mut shaped_lines: Vec<ShapedLine> = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let mut glyphs = Vec::with_capacity(line.chars().count());
        let mut width = 0.0f32;
        for ch in line.chars() {
            let mapped = charmap.map(ch).filter(|id| *id != GlyphId::NOTDEF);
            let advance_units = match mapped {
                Some(glyph) => glyph_metrics.advance_width(glyph).unwrap_or(0.0),
                None if ch == ' ' => units_per_em * 0.25,
                None => {
                    return Err(Error::new(format!(
                        "Text3D: no glyph for {ch:?} in {}: the font must have every character",
                        options.font_family
                    )));
                }
            };
            let advance = advance_units * scale;
            glyphs.push((mapped, advance));
            width += advance;
        }
        shaped_lines.push((glyphs, width));
    }

    let line_step = options.size * options.line_height;
    let mut contours = Vec::new();
    for (line_index, (glyphs, line_width)) in shaped_lines.into_iter().enumerate() {
        let mut pen_x = match options.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -line_width * 0.5,
            TextAlign::Right => -line_width,
        };
        let baseline_y = -(line_index as f32) * line_step;
        for (glyph_id, advance) in glyphs {
            if let Some(glyph_id) = glyph_id
                && let Some(outline) = outlines.get(glyph_id)
            {
                let mut pen = ContourPen {
                    origin: Vec2::new(pen_x, baseline_y),
                    scale,
                    current: Vec::new(),
                    start: Vec2::ZERO,
                    last: Vec2::ZERO,
                    contours: &mut contours,
                };
                outline.draw(DrawSettings::unhinted(Size::unscaled(), loc_ref), &mut pen).map_err(|error| {
                    Error::new(format!("Text3D: could not trace glyph in {}: {error}", options.font_family))
                })?;
                pen.finish();
            }
            pen_x += advance;
        }
    }

    Ok(contours)
}

pub fn text_mesh(text: &str, options: &Text3DOptions, fonts: &FontBook) -> Result<Mesh> {
    if !(options.depth.is_finite() && options.depth > 0.0) {
        return Err(Error::new(format!("Text3D: depth must be above 0, got {}", options.depth)));
    }
    let contours = text_contours(text, options, fonts)?;
    if contours.is_empty() {
        return Err(Error::new("Text3D: text produced no visible glyph contours"));
    }
    extrude::extrusion(&contours, options.depth)
}

struct ContourPen<'a> {
    origin: Vec2,
    scale: f32,
    current: Vec<Vec2>,
    start: Vec2,
    last: Vec2,
    contours: &'a mut Vec<Vec<Vec2>>,
}

impl ContourPen<'_> {
    fn map(&self, x: f32, y: f32) -> Vec2 {
        self.origin + Vec2::new(x, y) * self.scale
    }

    fn finish(&mut self) {
        while self.current.len() > 1
            && self.current.first().zip(self.current.last()).is_some_and(|(a, b)| a.distance_squared(*b) <= 1e-10)
        {
            self.current.pop();
        }
        if self.current.len() >= 3 {
            self.contours.push(std::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }

    fn push_unique(&mut self, point: Vec2) {
        if self.current.last().is_none_or(|prev| prev.distance_squared(point) > 1e-10) {
            self.current.push(point);
        }
        self.last = point;
    }
}

impl OutlinePen for ContourPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        let pt = self.map(x, y);
        self.start = pt;
        self.last = pt;
        self.current.push(pt);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let pt = self.map(x, y);
        self.push_unique(pt);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let p0 = self.last;
        let p1 = self.map(cx, cy);
        let p2 = self.map(x, y);
        for step in 1..=CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            let pt = p0 * (u * u) + p1 * (2.0 * u * t) + p2 * (t * t);
            self.push_unique(pt);
        }
    }

    fn curve_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        let p0 = self.last;
        let p1 = self.map(c1x, c1y);
        let p2 = self.map(c2x, c2y);
        let p3 = self.map(x, y);
        for step in 1..=CURVE_STEPS {
            let t = step as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            let pt = p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t);
            self.push_unique(pt);
        }
    }

    fn close(&mut self) {
        self.finish();
        self.last = self.start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;
    use crate::scene::{Camera, Environment, Light, LightKind, Material, Object, Scene};
    use glam::{Mat4, Vec3, Vec4};

    const CUSTOM_FONT: &[u8] = include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf");

    fn bounds_of(mesh: &Mesh) -> (Vec3, Vec3) {
        mesh.positions
            .iter()
            .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }

    #[test]
    fn multiline_splits_lines_by_line_height_and_align() -> Result<()> {
        let fonts = FontBook::new();
        let single = text_contours("HI", &Text3DOptions::default(), &fonts)?;
        assert!(!single.is_empty());

        let compact_opts = Text3DOptions {
            size: 1.0,
            depth: 0.2,
            line_height: 1.0,
            align: TextAlign::Left,
            ..Text3DOptions::default()
        };
        let compact = text_mesh("II\nWWW", &compact_opts, &fonts)?;
        let spaced_opts = Text3DOptions {
            size: 1.0,
            depth: 0.2,
            line_height: 2.0,
            align: TextAlign::Left,
            ..Text3DOptions::default()
        };
        let spaced = text_mesh("II\nWWW", &spaced_opts, &fonts)?;
        let (min_compact, max_compact) = bounds_of(&compact);
        let (min_spaced, max_spaced) = bounds_of(&spaced);
        assert!(
            min_spaced.y < min_compact.y - 0.8,
            "larger line_height pushes second line lower: {min_compact:?} vs {min_spaced:?}"
        );
        assert!((max_compact.y - max_spaced.y).abs() < 1e-4, "top line keeps origin baseline");

        let right_opts = Text3DOptions {
            size: 1.0,
            depth: 0.2,
            line_height: 1.2,
            align: TextAlign::Right,
            ..Text3DOptions::default()
        };
        let right_aligned = text_mesh("II\nWWW", &right_opts, &fonts)?;
        let (min_right, max_right) = bounds_of(&right_aligned);
        assert!(
            min_compact.x >= -0.05 && max_compact.x > 1.5,
            "left aligned starts at x=0: {min_compact:?}..{max_compact:?}"
        );
        assert!(max_right.x <= 0.05 && min_right.x < -1.5, "right aligned ends at x=0: {min_right:?}..{max_right:?}");
        Ok(())
    }

    #[test]
    fn custom_font_registers_and_renders_with_newlines() -> Result<()> {
        let mut fonts = FontBook::new();
        let family = fonts.register_bytes(CUSTOM_FONT)?;
        let mesh = text_mesh(
            "Hello\nmotion",
            &Text3DOptions {
                size: 0.9,
                depth: 0.25,
                line_height: 1.3,
                align: TextAlign::Center,
                font_family: family,
                font_weight: 700,
            },
            &fonts,
        )?;

        let scene = Scene {
            camera: Camera {
                position: Vec3::new(0.0, -0.3, 4.5),
                target: Vec3::new(0.0, -0.3, 0.0),
                ..Camera::default()
            },
            environment: Environment::None,
            lights: vec![Light { kind: LightKind::Ambient, intensity: 1.0, ..Light::default() }],
            antialias: 1,
            objects: vec![Object::Mesh {
                mesh: Arc::new(mesh),
                matrix: Mat4::IDENTITY,
                material: Material { color: Vec4::new(1.0, 0.2, 0.1, 1.0), ..Material::default() },
            }],
            ..Scene::default()
        };

        let image = render::render(&scene, 128, 96, 1)?;
        let top_painted =
            (0..44).any(|y| (0..image.width).any(|x| image.rgba[((y * image.width + x) * 4 + 3) as usize] > 0));
        let bottom_painted =
            (48..96).any(|y| (0..image.width).any(|x| image.rgba[((y * image.width + x) * 4 + 3) as usize] > 0));
        assert!(top_painted && bottom_painted, "both lines render in top and bottom halves");
        Ok(())
    }

    #[test]
    fn unknown_font_and_missing_glyph_name_the_error() {
        let fonts = FontBook::new();
        let missing_opts = Text3DOptions { font_family: "Missing".to_owned(), ..Text3DOptions::default() };
        let missing_font = text_contours("A", &missing_opts, &fonts).expect_err("unknown font");
        assert!(missing_font.message().contains("Missing"), "{missing_font}");

        let mut custom_only = FontBook::new();
        let family = custom_only.register_bytes(CUSTOM_FONT).expect("registers");
        let custom_opts = Text3DOptions { font_family: family, ..Text3DOptions::default() };
        let missing_glyph =
            text_contours("☃", &custom_opts, &custom_only).expect_err("snowman glyph not in subset font");
        assert!(missing_glyph.message().contains("'☃'"), "{missing_glyph}");
    }
}
