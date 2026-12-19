//! Skia Paragraph text: the engine the core measures with and the Send layout summary the painter redraws.
//!
//! A layout is typeset on the engine thread. The painter cannot keep the Paragraph (it is not Send), so
//! [`SkiaTextLayout`] carries every input of typesetting, and the painter rebuilds the Paragraph from it
//! with the same FontCollection configuration. Both paths go through [`build_paragraph`], which is what
//! keeps measurement and painting in agreement.

use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use nsh_core::{
    AttachmentAlignments, AttributedText, DecorationStyle, EllipsizeMode, Points, ResolvedTextStyle, Size, TextAlign,
    TextEngine, TextLayout, TextLine, TextOptions, geometry::px, platform::Locale,
};
use skia_safe::{
    Color, FontArguments, FontStyle, Paint as SkPaint, PaintStyle, Point,
    font_arguments::{VariationPosition, variation_position},
    font_style::{Slant, Weight, Width},
    textlayout::{
        Paragraph, ParagraphBuilder, ParagraphStyle, PlaceholderAlignment, PlaceholderStyle, RectHeightStyle,
        RectWidthStyle, StrutStyle, TextAlign as SkTextAlign, TextBaseline, TextDecoration as SkTextDecoration,
        TextDecorationStyle, TextDirection, TextShadow as SkTextShadow, TextStyle,
    },
};

use crate::{
    fonts::{FontRegistry, FontSet, WGHT},
    hash::Fnv,
};

/// A width wide enough that no line wraps: Skia wants a finite layout width.
const NATURAL_WIDTH: f32 = 1.0e7;

static FALLBACK_WARNED: AtomicBool = AtomicBool::new(false);

/// Typesetting state for one text, reused at every width the layout engine measures.
pub struct SkiaPrepared {
    spec: Arc<ParagraphSpec>,
    paragraph: RefCell<Paragraph>,
    measured: Cell<Option<(f32, f32, f32)>>,
}

impl std::fmt::Debug for SkiaPrepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkiaPrepared").field("text", &self.spec.text).field("runs", &self.spec.runs.len()).finish()
    }
}

/// The Skia text engine. It lays text out with the bundled Inter faces and the fonts in its
/// [`FontRegistry`]; Skia's paragraph cache is off.
pub struct SkiaTextEngine {
    registry: Arc<FontRegistry>,
    fonts: RefCell<FontSet>,
    warn: bool,
    /// The families warned about, so each one is reported once.
    warned: RefCell<Vec<String>>,
}

impl Default for SkiaTextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SkiaTextEngine {
    /// An engine over the bundled Inter faces, with no registered fonts and no system fonts.
    pub fn new() -> Self {
        Self::with_fonts(Arc::new(FontRegistry::new(false)))
    }

    /// An engine that registers into `registry`. Painters that paint its text share the registry, so
    /// they must be given the same one.
    pub fn with_fonts(registry: Arc<FontRegistry>) -> Self {
        let fonts = FontSet::new(registry.system_fonts());
        Self { registry, fonts: RefCell::new(fonts), warn: true, warned: RefCell::new(Vec::new()) }
    }

    /// Whether unknown font families are reported on stderr (on by default). Off for an engine whose
    /// text is never shown.
    pub fn warnings(mut self, enabled: bool) -> Self {
        self.warn = enabled;
        self
    }

    /// Brings the typefaces up to the registry's current fonts; another engine may have registered some.
    fn sync_fonts(&self) {
        self.fonts.borrow_mut().sync(&self.registry, self.registry.version());
    }

    /// Warns once per unknown family that a run's font list names.
    fn warn_unknown(&self, spec: &ParagraphSpec, fonts: &FontSet) {
        if !self.warn {
            return;
        }
        for run in &spec.runs {
            for name in &fonts.resolved(run.style.family.as_deref()).unknown {
                let mut warned = self.warned.borrow_mut();
                if warned.iter().any(|seen| seen.eq_ignore_ascii_case(name)) {
                    continue;
                }
                eprintln!("warning: font family \"{name}\" is not registered; using Inter");
                warned.push(name.to_string());
            }
        }
    }

    fn warn_fallback(&self, spec: &ParagraphSpec, fonts: &FontSet) {
        if !self.warn || FALLBACK_WARNED.load(Ordering::Relaxed) {
            return;
        }
        let Some(first) = fonts.uncovered_char(&spec.text) else {
            return;
        };
        if let Some(line) = fallback_warning(self.warn, &FALLBACK_WARNED, first, || fonts.system_draws(first)) {
            eprintln!("{line}");
        }
    }
}

impl TextEngine for SkiaTextEngine {
    type Prepared = SkiaPrepared;

    fn prepare(&self, text: &AttributedText) -> SkiaPrepared {
        self.prepare_with(text, &AttachmentAlignments::default(), &TextOptions::default())
    }

    fn prepare_with(
        &self,
        text: &AttributedText,
        _alignments: &AttachmentAlignments,
        _options: &TextOptions,
    ) -> SkiaPrepared {
        self.sync_fonts();
        let fonts = self.fonts.borrow();
        let spec = Arc::new(ParagraphSpec::from_attributed(text));
        self.warn_unknown(&spec, &fonts);
        self.warn_fallback(&spec, &fonts);
        let paragraph = build_paragraph(&fonts, &spec);
        SkiaPrepared { spec, paragraph: RefCell::new(paragraph), measured: Cell::new(None) }
    }

    fn measure(&self, prepared: &SkiaPrepared, max_width: Option<Points>) -> Size<Points> {
        let wrap = match max_width {
            Some(width) if !prepared.spec.no_wrap => width.0.max(1.0),
            _ => NATURAL_WIDTH,
        };
        if let Some((cached, width, height)) = prepared.measured.get()
            && cached == wrap
        {
            return Size::new(Points(width), Points(height));
        }
        let mut paragraph = prepared.paragraph.borrow_mut();
        paragraph.layout(wrap);
        let width = if prepared.spec.no_wrap {
            paragraph.max_intrinsic_width()
        } else {
            paragraph.max_intrinsic_width().min(wrap)
        };
        let height = paragraph.height();
        prepared.measured.set(Some((wrap, width, height)));
        Size::new(Points(width), Points(height))
    }

    fn first_baseline(&self, prepared: &SkiaPrepared, width: Points) -> Option<Points> {
        let wrap = if prepared.spec.no_wrap { NATURAL_WIDTH } else { width.0.max(1.0) };
        let mut paragraph = prepared.paragraph.borrow_mut();
        paragraph.layout(wrap);
        Some(Points(paragraph.alphabetic_baseline()))
    }

    // SkParagraph breaks lines greedily, so a width between the measured width and its maximum wraps
    // at the same places without another typesetting pass.
    fn breaks_lines_greedily(&self) -> bool {
        true
    }

    // Colors are baked into the prepared runs and the layout; see ParagraphSpec.
    fn draws_colors_from_text(&self) -> bool {
        false
    }

    fn layout(&self, prepared: &SkiaPrepared, size: Size<Points>) -> TextLayout {
        let spec = prepared.spec.clone();
        let mut paragraph = prepared.paragraph.borrow_mut();
        let wrap = if spec.no_wrap { NATURAL_WIDTH } else { size.width.0.max(1.0) };
        paragraph.layout(wrap);
        let lines = collect_lines(&spec.text, &paragraph);
        // The painter aligns a no-wrap paragraph in its box; the attachments move with the text.
        let shift = if spec.no_wrap {
            let text_width = paragraph.max_intrinsic_width();
            (size.width.0 - text_width).max(0.0) * align_fraction(spec.align, spec.rtl)
        } else {
            0.0
        };
        let text_width =
            if spec.no_wrap { paragraph.max_intrinsic_width() } else { paragraph.max_intrinsic_width().min(wrap) };
        let layout = SkiaTextLayout {
            wrap_width: wrap,
            text_width,
            text_height: paragraph.height(),
            baseline: paragraph.alphabetic_baseline(),
            lines,
            attachments: placeholder_points(&paragraph, &spec.placeholders, shift),
        };
        TextLayout(Arc::new(layout))
    }

    fn lines(&self, layout: &TextLayout) -> Vec<TextLine> {
        layout.downcast::<SkiaTextLayout>().map(|layout| layout.lines.clone()).unwrap_or_default()
    }

    fn attachments(&self, layout: &TextLayout) -> Vec<Option<nsh_core::geometry::Point<Points>>> {
        layout.downcast::<SkiaTextLayout>().map(|layout| layout.attachments.clone()).unwrap_or_default()
    }

    fn register_font(&self, data: &[u8]) -> Result<(), String> {
        self.registry.register(data)?;
        self.sync_fonts();
        Ok(())
    }
}

/// An inline attachment's placeholder: its UTF-16 index and size, placed on the baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placeholder {
    pub(crate) index: u32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// Everything typesetting depends on, in Send form: text, styled runs and block options.
#[derive(Clone, Debug)]
pub(crate) struct ParagraphSpec {
    pub(crate) text: String,
    pub(crate) runs: Vec<TextRun>,
    pub(crate) align: TextAlign,
    pub(crate) max_lines: u32,
    pub(crate) ellipsize: EllipsizeMode,
    pub(crate) no_wrap: bool,
    pub(crate) rtl: bool,
    pub(crate) locale: Option<Locale>,
    pub(crate) shadow: Option<ShadowSpec>,
    pub(crate) strut: Option<RunStyle>,
    /// Outlines the glyphs instead of filling them (canvas `strokeText`).
    pub(crate) stroke: Option<TextStroke>,
    /// The inline attachments, in text order.
    pub(crate) placeholders: Vec<Placeholder>,
}

/// A glyph outline's stroke: its width in points and its color (`0xRRGGBBAA`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextStroke {
    pub(crate) width: f32,
    pub(crate) color: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct TextRun {
    pub(crate) start: u32,
    pub(crate) end: u32,
    pub(crate) style: RunStyle,
}

/// A resolved character style with the OpenType features already expanded from `fontVariant`.
#[derive(Clone, Debug)]
pub(crate) struct RunStyle {
    pub(crate) color: u32,
    pub(crate) font_size: f32,
    pub(crate) font_weight: u16,
    pub(crate) family: Option<Arc<str>>,
    pub(crate) italic: bool,
    pub(crate) letter_spacing: f32,
    pub(crate) line_height: f32,
    pub(crate) line_height_multiple: f32,
    pub(crate) underline: bool,
    pub(crate) line_through: bool,
    pub(crate) decoration_color: Option<u32>,
    pub(crate) decoration_style: DecorationStyle,
    pub(crate) decoration_thickness: Option<f32>,
    pub(crate) features: Vec<([u8; 4], u32)>,
    pub(crate) background: Option<BackgroundSpec>,
}

/// A nested span's background: SkParagraph paints no span boxes, so the painter draws them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BackgroundSpec {
    pub(crate) color: u32,
    pub(crate) radius: f32,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ShadowSpec {
    pub(crate) color: u32,
    pub(crate) offset_x: f32,
    pub(crate) offset_y: f32,
    pub(crate) sigma: f32,
}

impl ParagraphSpec {
    pub(crate) fn from_attributed(text: &AttributedText) -> Self {
        let total = utf16_len(&text.text);
        let mut runs = Vec::with_capacity(text.spans.len());
        let mut at = 0;
        for span in &text.spans {
            let end = span.end.min(total);
            let start = span.start.min(end).max(at);
            if start > at {
                push_default_run(&mut runs, at, start);
            }
            if end > start {
                runs.push(TextRun { start, end, style: RunStyle::from_resolved(&span.style) });
            }
            at = end.max(at);
        }
        if at < total {
            push_default_run(&mut runs, at, total);
        }
        Self {
            placeholders: placeholders_of(text),
            text: text.text.clone(),
            runs,
            align: text.align,
            max_lines: text.max_lines,
            ellipsize: text.ellipsize,
            no_wrap: text.no_wrap,
            rtl: text.rtl || text.writing_direction == Some(true),
            locale: text.locale,
            shadow: text.shadow.map(|shadow| ShadowSpec {
                color: shadow.color.0,
                offset_x: shadow.offset_x.0,
                offset_y: shadow.offset_y.0,
                // CSS blur radius is two standard deviations; Skia's text shadow takes sigma.
                sigma: shadow.radius.0 * 0.5,
            }),
            strut: text.paragraph_strut.as_ref().map(RunStyle::from_resolved),
            stroke: None,
        }
    }

    pub(crate) fn hash_into(&self, hash: &mut Fnv) {
        hash.str(&self.text);
        hash.u32(self.runs.len() as u32);
        for run in &self.runs {
            hash.u32(run.start);
            hash.u32(run.end);
            run.style.hash_into(hash);
        }
        hash.u8(self.align as u8);
        hash.u32(self.max_lines);
        hash.u8(self.ellipsize as u8);
        hash.u8(u8::from(self.no_wrap));
        hash.u8(u8::from(self.rtl));
        hash.u32(self.placeholders.len() as u32);
        for placeholder in &self.placeholders {
            hash.u32(placeholder.index);
            hash.f32(placeholder.width);
            hash.f32(placeholder.height);
        }
        match self.locale {
            Some(locale) => hash.str(locale.as_str()),
            None => hash.str(""),
        }
        match &self.shadow {
            Some(shadow) => {
                hash.u8(1);
                hash.u32(shadow.color);
                hash.f32(shadow.offset_x);
                hash.f32(shadow.offset_y);
                hash.f32(shadow.sigma);
            }
            None => hash.u8(0),
        }
        match &self.strut {
            Some(strut) => {
                hash.u8(1);
                strut.hash_into(hash);
            }
            None => hash.u8(0),
        }
        match self.stroke {
            Some(stroke) => {
                hash.u8(1);
                hash.f32(stroke.width);
                hash.u32(stroke.color);
            }
            None => hash.u8(0),
        }
    }
}

impl RunStyle {
    pub(crate) fn from_resolved(style: &ResolvedTextStyle) -> Self {
        let features = style.font_feature_settings.effective(style.font_variant).collect();
        Self {
            color: style.color.0,
            font_size: style.font_size.0,
            font_weight: style.font_weight,
            family: style.font_family.map(|family| family.name()),
            italic: style.italic,
            letter_spacing: style.letter_spacing.0,
            line_height: style.line_height.0,
            line_height_multiple: style.line_height_multiple,
            underline: style.decoration.underline,
            line_through: style.decoration.line_through,
            decoration_color: style.decoration_color.map(|color| color.0),
            decoration_style: style.decoration_style,
            decoration_thickness: style.decoration_thickness.map(|points| points.0),
            features,
            background: style.background.map(|background| BackgroundSpec {
                color: background.color.0,
                radius: background.radius.0,
                top: background.top.0,
                bottom: background.bottom.0,
            }),
        }
    }

    fn hash_into(&self, hash: &mut Fnv) {
        hash.u32(self.color);
        hash.f32(self.font_size);
        hash.u16(self.font_weight);
        match &self.family {
            Some(family) => hash.str(family),
            None => hash.str(""),
        }
        hash.u8(u8::from(self.italic));
        hash.f32(self.letter_spacing);
        hash.f32(self.line_height);
        hash.f32(self.line_height_multiple);
        hash.u8(u8::from(self.underline));
        hash.u8(u8::from(self.line_through));
        match self.decoration_color {
            Some(color) => {
                hash.u8(1);
                hash.u32(color);
            }
            None => hash.u8(0),
        }
        hash.u8(self.decoration_style as u8);
        match self.decoration_thickness {
            Some(thickness) => {
                hash.u8(1);
                hash.f32(thickness);
            }
            None => hash.u8(0),
        }
        for (tag, value) in &self.features {
            hash.bytes(tag);
            hash.u32(*value);
        }
    }
}

/// The Send form of one final layout: the painter downcasts [`TextLayout`] to this and redraws it.
#[derive(Clone, Debug)]
pub struct SkiaTextLayout {
    pub(crate) wrap_width: f32,
    pub(crate) text_width: f32,
    pub(crate) text_height: f32,
    pub(crate) baseline: f32,
    pub(crate) lines: Vec<TextLine>,
    /// Where each placeholder's box is, in order; `None` where Skia shows no box.
    pub(crate) attachments: Vec<Option<nsh_core::geometry::Point<Points>>>,
}

impl SkiaTextLayout {
    /// The width the paragraph was laid out at: the box width, or the natural width when no wrap.
    pub fn wrap_width(&self) -> f32 {
        self.wrap_width
    }

    /// The paragraph's height, which can exceed the box when the text overflows.
    pub fn text_height(&self) -> f32 {
        self.text_height
    }

    /// The first line's baseline, from the top of the paragraph.
    pub fn baseline(&self) -> f32 {
        self.baseline
    }

    pub fn lines(&self) -> &[TextLine] {
        &self.lines
    }
}

/// Rebuilds the Paragraph from a layout summary. The engine's prepare and the painter both call this.
pub(crate) fn paragraph_from_spec(fonts: &FontSet, spec: &ParagraphSpec) -> Paragraph {
    build_paragraph(fonts, spec)
}

fn fallback_warning(
    enabled: bool,
    once: &AtomicBool,
    first: char,
    system_draws: impl FnOnce() -> bool,
) -> Option<String> {
    if !enabled || once.swap(true, Ordering::Relaxed) {
        return None;
    }
    let line = if system_draws() {
        format!(
            "warning: some text uses characters no registered font has (first: \"{first}\"); drawing them with this machine's fonts. Register a font to get the same result on every machine."
        )
    } else {
        format!(
            "warning: no font on this machine has the character \"{first}\" (U+{:04X}); it is drawn as a box. Register a font that has it.",
            u32::from(first)
        )
    };
    Some(line)
}

fn build_paragraph(fonts: &FontSet, spec: &ParagraphSpec) -> Paragraph {
    let mut style = ParagraphStyle::new();
    // Without this Skia lays out at the width rounded down, and text in a box as wide as it measured wraps.
    style.set_apply_rounding_hack(false);
    // A no-wrap layout is 1e7 pt wide; aligning inside that would put lines off the box, so the
    // paragraph is laid out flush left and the painter aligns the block to the item.
    style.set_text_align(if spec.no_wrap { SkTextAlign::Left } else { skia_align(spec.align) });
    style.set_text_direction(if spec.rtl { TextDirection::RTL } else { TextDirection::LTR });
    // The bundled family has real weights but no italic face; let Skia slant it rather than drop it.
    style.set_fake_missing_font_styles(true);
    // NSH's letter spacing is CSS's, which keeps no trailing space past the last glyph.
    style.set_letter_spacing_by_css_spec(true);
    if spec.max_lines > 0 {
        style.set_max_lines(spec.max_lines as usize);
        // SkParagraph truncates at the tail only; head/middle ellipsis degrade to it here.
        if !matches!(spec.ellipsize, EllipsizeMode::Clip) {
            style.set_ellipsis("\u{2026}");
        }
    }
    if let Some(strut) = &spec.strut {
        let resolved = fonts.resolved(strut.family.as_deref());
        style.set_strut_style(strut_style(strut, &resolved.families));
    }
    let collection =
        if fonts.uncovered_char(&spec.text).is_some() { fonts.fallback_collection() } else { fonts.collection() };
    let mut builder = ParagraphBuilder::new(&style, collection.clone());
    let mut placeholders = spec.placeholders.iter().peekable();
    for run in &spec.runs {
        let resolved = fonts.resolved(run.style.family.as_deref());
        let mut text_style = run_text_style(&run.style, spec, &resolved.families);
        if let Some(face) = fonts.variable_face_weight(&resolved.families) {
            // The wght axis carries the run's weight. The face is matched at its own weight, so Skia's rule (a wanted
            // weight of 600 or more, 200 above the face, is emboldened) never applies; the slant stays synthesised.
            let coordinates = [variation_position::Coordinate { axis: WGHT, value: f32::from(run.style.font_weight) }];
            let arguments =
                FontArguments::new().set_variation_design_position(VariationPosition { coordinates: &coordinates });
            text_style.set_font_arguments(&arguments);
            let slant = if run.style.italic { Slant::Italic } else { Slant::Upright };
            text_style.set_font_style(FontStyle::new(face, Width::NORMAL, slant));
        }
        builder.push_style(&text_style);
        // A placeholder takes the place of its U+FFFC character, which is not text for the paragraph.
        let mut at = run.start;
        while let Some(placeholder) = placeholders.next_if(|p| p.index < run.end) {
            builder.add_text(utf16_slice(&spec.text, at, placeholder.index));
            builder.add_placeholder(&placeholder_style(placeholder));
            at = placeholder.index + 1;
        }
        builder.add_text(utf16_slice(&spec.text, at, run.end));
    }
    builder.build()
}

/// The placeholders of `text`'s attachments. They all sit on the baseline: `verticalAlign` and a view's own
/// baseline are not hashed by the display list, so they cannot change the layout.
fn placeholders_of(text: &AttributedText) -> Vec<Placeholder> {
    text.attachments.iter().map(|a| Placeholder { index: a.index, width: a.width.0, height: a.height.0 }).collect()
}

fn placeholder_style(placeholder: &Placeholder) -> PlaceholderStyle {
    // The bottom edge rests on the baseline (AboveBaseline) and the baseline offset is the height, as SkParagraph reads it.
    PlaceholderStyle::new(
        placeholder.width,
        placeholder.height,
        PlaceholderAlignment::AboveBaseline,
        TextBaseline::Alphabetic,
        placeholder.height,
    )
}

/// The top left of each placeholder's box, in order, moved right by `shift`. Skia lists the boxes of the placeholders
/// it shows, in text order; the last line's end says which those are.
fn placeholder_points(
    paragraph: &Paragraph,
    placeholders: &[Placeholder],
    shift: f32,
) -> Vec<Option<nsh_core::geometry::Point<Points>>> {
    let to_point = |b: &skia_safe::textlayout::TextBox| {
        Some(nsh_core::geometry::Point::new(Points(b.rect.left + shift), Points(b.rect.top)))
    };
    let boxes = paragraph.get_rects_for_placeholders();
    if boxes.len() == placeholders.len() {
        return boxes.iter().map(to_point).collect();
    }
    // Lines past max_lines are cut off, so the last line's text ends where the visible placeholders do.
    let visible_end = paragraph.get_line_metrics().last().map_or(0, |line| line.end_index);
    let mut boxes = boxes.iter();
    placeholders
        .iter()
        .map(
            |placeholder| {
                if (placeholder.index as usize) < visible_end { boxes.next().and_then(to_point) } else { None }
            },
        )
        .collect()
}

/// Where a no-wrap paragraph starts in its item box: 0 start, 0.5 center, 1 end.
pub(crate) fn align_fraction(align: TextAlign, rtl: bool) -> f32 {
    match align {
        TextAlign::Left => 0.0,
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.0,
        TextAlign::Auto | TextAlign::Justify => {
            if rtl {
                1.0
            } else {
                0.0
            }
        }
    }
}

fn run_text_style(run: &RunStyle, spec: &ParagraphSpec, families: &[Arc<str>]) -> TextStyle {
    let mut style = TextStyle::new();
    style.set_color(argb(run.color));
    if let Some(stroke) = spec.stroke {
        let mut paint = SkPaint::default();
        paint.set_anti_alias(true);
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_width(stroke.width);
        paint.set_color(argb(stroke.color));
        style.set_foreground_paint(&paint);
    }
    style.set_font_size(run.font_size.max(0.0));
    style.set_font_style(font_style(run.font_weight, run.italic));
    style.set_font_families(&family_names(families));
    if run.letter_spacing != 0.0 {
        style.set_letter_spacing(run.letter_spacing);
    }
    if let Some(height) = line_height(run) {
        style.set_height(height);
        style.set_height_override(true);
    }
    let decoration = decoration_type(run);
    if !decoration.is_empty() {
        style.set_decoration_type(decoration);
        style.set_decoration_style(skia_decoration_style(run.decoration_style));
        style.set_decoration_color(argb(run.decoration_color.unwrap_or(run.color)));
        if let Some(thickness) = run.decoration_thickness
            && run.font_size > 0.0
        {
            style.set_decoration_thickness_multiplier(thickness / run.font_size);
        }
    }
    for (tag, value) in &run.features {
        if let Ok(tag) = std::str::from_utf8(tag) {
            style.add_font_feature(tag, i32::try_from(*value).unwrap_or(i32::MAX));
        }
    }
    if let Some(locale) = spec.locale {
        style.set_locale(locale.as_str());
    }
    if let Some(shadow) = spec.shadow {
        style.add_shadow(SkTextShadow::new(
            argb(shadow.color),
            Point::new(shadow.offset_x, shadow.offset_y),
            f64::from(shadow.sigma),
        ));
    }
    style
}

fn family_names(families: &[Arc<str>]) -> Vec<&str> {
    families.iter().map(|name| &**name).collect()
}

fn strut_style(run: &RunStyle, families: &[Arc<str>]) -> StrutStyle {
    let mut style = StrutStyle::new();
    style.set_strut_enabled(true);
    style.set_font_style(font_style(run.font_weight, run.italic));
    style.set_font_size(run.font_size.max(0.0));
    style.set_font_families(&family_names(families));
    if let Some(height) = line_height(run) {
        style.set_height(height);
        // Skia reads a strut height only under fHeightOverride.
        style.set_height_override(true);
    }
    style
}

fn line_height(run: &RunStyle) -> Option<f32> {
    if run.line_height > 0.0 && run.font_size > 0.0 {
        Some(run.line_height / run.font_size)
    } else if run.line_height_multiple > 0.0 {
        Some(run.line_height_multiple)
    } else {
        None
    }
}

fn font_style(weight: u16, italic: bool) -> FontStyle {
    let weight = Weight::from(i32::from(weight.clamp(1, 1000)));
    let slant = if italic { Slant::Italic } else { Slant::Upright };
    FontStyle::new(weight, Width::NORMAL, slant)
}

fn argb(color: u32) -> Color {
    Color::from_argb(
        (color & 0xff) as u8,
        ((color >> 24) & 0xff) as u8,
        ((color >> 16) & 0xff) as u8,
        ((color >> 8) & 0xff) as u8,
    )
}

fn skia_align(align: TextAlign) -> SkTextAlign {
    match align {
        TextAlign::Auto => SkTextAlign::Start,
        TextAlign::Left => SkTextAlign::Left,
        TextAlign::Center => SkTextAlign::Center,
        TextAlign::Right => SkTextAlign::Right,
        TextAlign::Justify => SkTextAlign::Justify,
    }
}

fn decoration_type(run: &RunStyle) -> SkTextDecoration {
    let mut decoration = SkTextDecoration::NO_DECORATION;
    if run.underline {
        decoration |= SkTextDecoration::UNDERLINE;
    }
    if run.line_through {
        decoration |= SkTextDecoration::LINE_THROUGH;
    }
    decoration
}

fn skia_decoration_style(style: DecorationStyle) -> TextDecorationStyle {
    match style {
        DecorationStyle::Solid => TextDecorationStyle::Solid,
        DecorationStyle::Double => TextDecorationStyle::Double,
        DecorationStyle::Dotted => TextDecorationStyle::Dotted,
        DecorationStyle::Dashed => TextDecorationStyle::Dashed,
        DecorationStyle::Wavy => TextDecorationStyle::Wavy,
    }
}

fn collect_lines(text: &str, paragraph: &Paragraph) -> Vec<TextLine> {
    paragraph
        .get_line_metrics()
        .into_iter()
        .map(|line| {
            let start = u32::try_from(line.start_index).unwrap_or(u32::MAX);
            let end = u32::try_from(line.end_index).unwrap_or(u32::MAX);
            let ascent = line.ascent as f32;
            let descent = line.descent as f32;
            TextLine {
                text: utf16_slice(text, start, end).to_owned(),
                start,
                end,
                x: px(line.left as f32),
                y: px(line.baseline as f32 - ascent),
                width: px(line.width as f32),
                height: px(ascent + descent),
                ascender: px(ascent),
                descender: px(descent),
                cap_height: Points::ZERO,
                x_height: Points::ZERO,
            }
        })
        .collect()
}

fn push_default_run(runs: &mut Vec<TextRun>, start: u32, end: u32) {
    runs.push(TextRun { start, end, style: RunStyle::from_resolved(&ResolvedTextStyle::default()) });
}

pub(crate) fn utf16_len(text: &str) -> u32 {
    if text.is_ascii() {
        return text.len() as u32;
    }
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

/// The UTF-8 slice at UTF-16 offsets `start..end`; offsets past the text clamp to its ends.
pub(crate) fn utf16_slice(text: &str, start: u32, end: u32) -> &str {
    let start = byte_at(text, start);
    let end = byte_at(text, end).max(start);
    &text[start..end]
}

fn byte_at(text: &str, offset: u32) -> usize {
    let mut utf16 = 0;
    for (byte, character) in text.char_indices() {
        if utf16 >= offset {
            return byte;
        }
        utf16 += character.len_utf16() as u32;
    }
    text.len()
}

#[derive(Clone, Debug)]
pub struct TextShape {
    pub text: String,
    pub family: Option<String>,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    pub letter_spacing: f32,
    pub line_height: f32,
    pub align: TextAlign,
    pub max_width: Option<f32>,
    pub max_lines: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapedLine {
    pub text: String,
    pub start: u32,
    pub end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapedBox {
    pub range: usize,
    pub text: String,
    pub line: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapedText {
    pub width: f32,
    pub height: f32,
    pub ascent: f32,
    pub descent: f32,
    pub lines: Vec<ShapedLine>,
    pub boxes: Vec<ShapedBox>,
}

pub struct TextShaper<'a> {
    registry: &'a FontRegistry,
    fonts: FontSet,
}

impl<'a> TextShaper<'a> {
    pub fn new(registry: &'a FontRegistry) -> Self {
        Self { registry, fonts: FontSet::new(registry.system_fonts()) }
    }
}

impl TextShaper<'_> {
    pub fn shape(&mut self, shape: &TextShape, ranges: &[(u32, u32)]) -> ShapedText {
        self.fonts.sync(self.registry, self.registry.version());
        let spec = shape.spec();
        let wrap = shape.max_width.map_or(NATURAL_WIDTH, |width| width.max(1.0));
        let mut paragraph = build_paragraph(&self.fonts, &spec);
        paragraph.layout(wrap);
        let width =
            if spec.no_wrap { paragraph.max_intrinsic_width() } else { paragraph.max_intrinsic_width().min(wrap) };
        if !matches!(spec.align, TextAlign::Left) {
            let aligned = ParagraphSpec { no_wrap: false, ..spec.clone() };
            paragraph = build_paragraph(&self.fonts, &aligned);
            paragraph.layout(width.max(1.0));
        }
        let height = paragraph.height();
        let ascent = paragraph.alphabetic_baseline();
        let lines: Vec<ShapedLine> = collect_lines(&spec.text, &paragraph)
            .into_iter()
            .map(|line| ShapedLine {
                text: line.text,
                start: line.start,
                end: line.end,
                x: line.x.0,
                y: line.y.0,
                width: line.width.0,
                height: line.height.0,
            })
            .collect();
        let mut boxes = Vec::new();
        for (range, &(start, end)) in ranges.iter().enumerate() {
            for (line_index, line) in lines.iter().enumerate() {
                let from = start.max(line.start);
                let to = end.min(line.end);
                if from >= to {
                    continue;
                }
                let text = utf16_slice(&spec.text, from, to).to_owned();
                let rects = paragraph.get_rects_for_range(
                    from as usize..to as usize,
                    RectHeightStyle::Max,
                    RectWidthStyle::Tight,
                );
                for text_box in rects {
                    boxes.push(ShapedBox {
                        range,
                        text: text.clone(),
                        line: line_index,
                        x: text_box.rect.left,
                        y: text_box.rect.top,
                        width: text_box.rect.width(),
                        height: text_box.rect.height(),
                    });
                }
            }
        }
        ShapedText { width, height, ascent, descent: height - ascent, lines, boxes }
    }
}

impl TextShape {
    fn spec(&self) -> ParagraphSpec {
        let style = RunStyle {
            color: 0xffff_ffff,
            font_size: self.font_size,
            font_weight: self.font_weight,
            family: self.family.as_deref().map(Arc::<str>::from),
            italic: self.italic,
            letter_spacing: self.letter_spacing,
            line_height: self.line_height,
            line_height_multiple: 0.0,
            underline: false,
            line_through: false,
            decoration_color: None,
            decoration_style: DecorationStyle::Solid,
            decoration_thickness: None,
            features: Vec::new(),
            background: None,
        };
        ParagraphSpec {
            text: self.text.clone(),
            runs: vec![TextRun { start: 0, end: utf16_len(&self.text), style }],
            align: self.align,
            max_lines: self.max_lines,
            ellipsize: EllipsizeMode::Clip,
            no_wrap: self.max_width.is_none(),
            rtl: false,
            locale: None,
            shadow: None,
            strut: None,
            stroke: None,
            placeholders: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_family_is_warned_about_once() {
        use nsh_core::{FontFamily, TextSpan};
        let style = ResolvedTextStyle { font_family: Some(FontFamily::new("Nope")), ..Default::default() };
        let text = AttributedText {
            text: "a".to_owned(),
            spans: vec![TextSpan { start: 0, end: 1, style }],
            ..Default::default()
        };
        let engine = SkiaTextEngine::new();
        engine.prepare(&text);
        engine.prepare(&text);
        assert_eq!(engine.warned.borrow().len(), 1);
    }

    /// How many families warned about when a text names `family` (Custom is registered).
    fn warnings_for(family: &str) -> usize {
        use nsh_core::{FontFamily, TextSpan};
        let registry = Arc::new(FontRegistry::new(false));
        registry
            .register(include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf"))
            .expect("Custom is a font");
        let engine = SkiaTextEngine::with_fonts(registry);
        let style = ResolvedTextStyle { font_family: Some(FontFamily::new(family)), ..Default::default() };
        let text = AttributedText {
            text: "M".to_owned(),
            spans: vec![TextSpan { start: 0, end: 1, style }],
            ..Default::default()
        };
        engine.prepare(&text);
        engine.warned.borrow().len()
    }

    #[test]
    fn a_font_list_with_an_entry_that_resolves_warns_about_nothing() {
        assert_eq!(warnings_for("Nope, Custom"), 0);
        assert_eq!(warnings_for("'Nope, Inc', Custom"), 0);
        assert_eq!(warnings_for("sans-serif, Nope"), 0);
    }

    #[test]
    fn a_font_list_where_nothing_resolves_warns_about_each_name() {
        assert_eq!(warnings_for("Nope, Nada"), 2);
    }

    #[test]
    fn utf16_slicing_handles_surrogate_pairs() {
        let text = "a\u{1F600}b";
        assert_eq!(utf16_slice(text, 0, 1), "a");
        assert_eq!(utf16_slice(text, 1, 3), "\u{1F600}");
        assert_eq!(utf16_slice(text, 3, 4), "b");
        assert_eq!(utf16_slice(text, 3, 99), "b");
    }

    fn shape(text: &str, size: f32, max_width: Option<f32>) -> TextShape {
        TextShape {
            text: text.to_owned(),
            family: None,
            font_size: size,
            font_weight: 400,
            italic: false,
            letter_spacing: 0.0,
            line_height: 0.0,
            align: TextAlign::Left,
            max_width,
            max_lines: 0,
        }
    }

    #[test]
    fn shaped_width_is_the_width_the_engine_that_paints_measures() {
        let registry = FontRegistry::new(false);
        let text = "中文 text";
        let shaped = TextShaper::new(&registry).shape(&shape(text, 20.0, None), &[]);
        let engine = SkiaTextEngine::new();
        let measured = engine.measure(&engine.prepare(&plain_text(text)), None).width.0;
        assert!((shaped.width - measured).abs() < 0.01, "shaped {} measured {measured}", shaped.width);
    }

    #[test]
    fn a_centred_paragraph_lays_each_line_out_inside_its_measured_width() {
        let registry = FontRegistry::new(false);
        let text = "ab\nabcd";
        let centred = TextShape { align: TextAlign::Center, ..shape(text, 20.0, None) };
        let shaped = TextShaper::new(&registry).shape(&centred, &[(0, utf16_len(text))]);
        assert_eq!(shaped.lines.len(), 2, "{:?}", shaped.lines);
        assert!(shaped.lines[0].x > 0.0, "the short line is centred: {:?}", shaped.lines[0]);
        assert!(shaped.lines[1].x.abs() < 0.5, "the widest line starts at the edge: {:?}", shaped.lines[1]);
        assert!(shaped.boxes[0].x > 0.0, "its unit sits where its line does: {:?}", shaped.boxes[0]);
    }

    #[test]
    fn a_centred_line_is_centred_on_the_measured_width_not_the_wrap_width() {
        let registry = FontRegistry::new(false);
        let text = "Hi";
        let centred = TextShape { align: TextAlign::Center, ..shape(text, 20.0, Some(1200.0)) };
        let shaped = TextShaper::new(&registry).shape(&centred, &[(0, utf16_len(text))]);
        assert!(shaped.width < 1200.0, "the text is measured at its own width: {}", shaped.width);
        let only = &shaped.boxes[0];
        assert!(only.x.abs() < 0.5, "the box starts at the measured edge: {only:?}");
        assert!((only.x + only.width - shaped.width).abs() < 0.5, "{only:?} in {}", shaped.width);
    }

    #[test]
    fn a_range_gets_one_box_per_line_it_crosses() {
        let registry = FontRegistry::new(false);
        let text = "alpha beta gamma delta";
        let range = (0, utf16_len(text));
        let shaped = TextShaper::new(&registry).shape(&shape(text, 20.0, Some(80.0)), &[range]);
        assert!(shaped.lines.len() >= 2, "{:?}", shaped.lines);
        assert_eq!(shaped.boxes.len(), shaped.lines.len(), "{:?}", shaped.boxes);
        for (index, line) in shaped.lines.iter().enumerate() {
            assert_eq!(shaped.boxes[index].line, index);
            assert!((shaped.boxes[index].y - line.y).abs() < 0.5, "box {:?} line {:?}", shaped.boxes[index], line);
        }
    }

    fn plain_text(content: &str) -> AttributedText {
        use nsh_core::TextSpan;
        let style = ResolvedTextStyle { font_size: px(20.0), ..Default::default() };
        AttributedText {
            text: content.to_owned(),
            spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
            ..Default::default()
        }
    }

    #[test]
    fn the_fallback_warning_is_printed_once_and_never_by_a_silenced_engine() {
        let once = AtomicBool::new(false);
        assert!(fallback_warning(false, &once, '漢', || true).is_none());
        assert!(!once.load(Ordering::Relaxed), "a silenced engine leaves the line to the next engine");
        let line = fallback_warning(true, &once, '漢', || true).expect("the first line is printed");
        assert!(line.contains("drawing them with this machine's fonts"), "{line}");
        assert!(fallback_warning(true, &once, '\u{1F600}', || true).is_none(), "one line per process");
    }

    #[test]
    fn the_fallback_warning_says_when_no_font_on_this_machine_has_the_character() {
        let line = fallback_warning(true, &AtomicBool::new(false), '\u{10FFFE}', || false).expect("a line");
        assert!(line.starts_with("warning: no font on this machine has the character"), "{line}");
        assert!(line.contains("U+10FFFE"), "{line}");
    }

    #[test]
    fn a_fallback_paragraph_measures_at_the_width_a_painter_draws_it() {
        let engine = SkiaTextEngine::new();
        let text = plain_text("中文 text");
        let measured = engine.measure(&engine.prepare(&text), None).width.0;
        let mut paragraph = paragraph_from_spec(&FontSet::new(false), &ParagraphSpec::from_attributed(&text));
        paragraph.layout(NATURAL_WIDTH);
        assert_eq!(paragraph.max_intrinsic_width(), measured);
    }
}
