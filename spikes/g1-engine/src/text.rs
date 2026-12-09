//! A deterministic text stack: characters are 0.6×fontSize wide and lines
//! 1.2×fontSize tall. `StubLayout` is hashed to notice different layouts.

use nsh_core::{AttachmentAlignments, AttributedText, Points, Size, TextEngine, TextLayout, TextLine, TextOptions};

#[derive(Debug, Clone)]
pub struct StubPrepared {
    text: String,
    font: f32,
    line_height: f32,
    max_lines: u32,
    no_wrap: bool,
    chars: usize,
}

/// What `TextLayout` carries for this engine; `Send + Sync` as the trait
/// requires of the layout it returns.
#[derive(Debug, Clone, PartialEq)]
pub struct StubLayout {
    pub text: String,
    pub font: f32,
    pub line_height: f32,
    pub width: f32,
    pub height: f32,
    pub lines: u32,
    pub max_width: Option<f32>,
    pub line: TextLine,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct StubTextEngine;

impl TextEngine for StubTextEngine {
    type Prepared = StubPrepared;

    fn prepare(&self, text: &AttributedText) -> Self::Prepared {
        self.prepare_aligned(text, &AttachmentAlignments::default())
    }

    fn prepare_aligned(&self, text: &AttributedText, _alignments: &AttachmentAlignments) -> Self::Prepared {
        let font = text.spans.iter().map(|s| s.style.font_size.0).fold(0.0_f32, f32::max).max(1.0);
        let line_height = text
            .spans
            .iter()
            .map(|s| match s.style.line_height.0 > 0.0 {
                true => s.style.line_height.0,
                false => font * 1.2,
            })
            .fold(0.0_f32, f32::max)
            .max(font * 1.2);
        StubPrepared {
            text: text.text.clone(),
            font,
            line_height,
            max_lines: text.max_lines,
            no_wrap: text.no_wrap,
            chars: text.text.chars().count(),
        }
    }

    fn prepare_with(
        &self,
        text: &AttributedText,
        alignments: &AttachmentAlignments,
        _options: &TextOptions,
    ) -> Self::Prepared {
        self.prepare_aligned(text, alignments)
    }

    fn measure(&self, prepared: &StubPrepared, max_width: Option<Points>) -> Size<Points> {
        let natural = prepared.chars as f32 * 0.6 * prepared.font;
        let lines = match max_width {
            Some(max) if max.0 > 0.0 && !prepared.no_wrap && natural > max.0 => (natural / max.0).ceil().max(1.0),
            _ => 1.0,
        };
        let lines = match prepared.max_lines {
            0 => lines,
            cap => lines.min(cap as f32).max(1.0),
        };
        let width = match max_width {
            Some(max) if max.0 > 0.0 && natural > max.0 && !prepared.no_wrap => max.0,
            _ => natural,
        };
        Size::new(Points(width), Points(prepared.line_height * lines))
    }

    fn first_baseline(&self, prepared: &StubPrepared, _width: Points) -> Option<Points> {
        Some(Points(prepared.line_height * 0.8))
    }

    fn breaks_lines_greedily(&self) -> bool {
        true
    }

    fn layout(&self, prepared: &StubPrepared, size: Size<Points>) -> TextLayout {
        let natural = prepared.chars as f32 * 0.6 * prepared.font;
        let lines = match size.width.0 > 0.0 && natural > size.width.0 && !prepared.no_wrap {
            true => (natural / size.width.0).ceil().max(1.0),
            false => 1.0,
        };
        let lines = match prepared.max_lines {
            0 => lines,
            cap => lines.min(cap as f32).max(1.0),
        };
        let line = TextLine {
            text: prepared.text.clone(),
            start: 0,
            end: u32::try_from(prepared.chars).unwrap_or(u32::MAX),
            x: Points::ZERO,
            y: Points::ZERO,
            width: size.width,
            height: Points(prepared.line_height),
            ascender: Points(prepared.line_height * 0.8),
            descender: Points(prepared.line_height * 0.2),
            cap_height: Points(prepared.font * 0.7),
            x_height: Points(prepared.font * 0.5),
        };
        TextLayout(std::sync::Arc::new(StubLayout {
            text: prepared.text.clone(),
            font: prepared.font,
            line_height: prepared.line_height,
            width: size.width.0,
            height: size.height.0,
            lines: lines as u32,
            max_width: Some(size.width.0),
            line,
        }))
    }

    fn lines(&self, layout: &TextLayout) -> Vec<TextLine> {
        let Some(layout) = layout.downcast::<StubLayout>() else {
            return Vec::new();
        };
        (0..layout.lines.max(1))
            .map(|i| TextLine {
                text: layout.text.clone(),
                start: 0,
                end: u32::try_from(layout.text.chars().count()).unwrap_or(u32::MAX),
                x: Points::ZERO,
                y: Points(i as f32 * layout.line_height),
                width: Points(layout.width),
                height: Points(layout.line_height),
                ascender: Points(layout.line_height * 0.8),
                descender: Points(layout.line_height * 0.2),
                cap_height: Points(layout.font * 0.7),
                x_height: Points(layout.font * 0.5),
            })
            .collect()
    }

    fn register_font(&self, _data: &[u8]) -> Result<(), String> {
        Err("the spike's stub text engine has no fonts".into())
    }
}
