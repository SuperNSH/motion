use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use nsh_media::{DecoderKill, Decoders, Frame, FrameSize, VideoSource, media_info, write_png};
use nsh_render::{FontRegistry, Gpu, ImageStore, ViewsDevice};
use nsh_scene::display::{Affine, DisplayItem, DisplayList, Rect, Rgba, TextItem};
use serde_json::Value;

use crate::{
    AudioClip, Cancel, DriverOptions, Error, Extensions, FrameRange,
    assets::AssetResolver,
    bundle::{CompileOptions, compile_with},
    driver::CompositionMeta,
    render::{
        FramePainter, MAX_CONCURRENCY, RenderJob, RenderSummary, Renderer, StepSetup, Stepper, render as render_video,
        resolve_media,
    },
};

pub const DEFAULT_SCALE: f32 = 0.25;
pub const DEFAULT_THRESHOLD: f64 = 0.98;
pub const DEFAULT_STRIP_COUNT: u32 = 12;

const MAX_STRIP_FRAMES: u32 = 256;
const MAX_COLUMNS: u32 = 16;
const MAX_SHEET_PIXELS: u64 = 50_000_000;

const BLANK_SECONDS: f64 = 1.0;
const FROZEN_SECONDS: f64 = 2.0;
const POP_RATIO: f64 = 6.0;
const POP_FLOOR: f64 = 0.01;
const SMALL_TEXT_SHARE: f32 = 0.02;
const MIN_CONTRAST: f64 = 3.0;
const VISIBLE_OPACITY: f32 = 0.05;
const OPAQUE_TEXT: f32 = 0.99;
const BLACK_LEVEL: u8 = 16;
const BLACK_SHARE: f64 = 0.01;
const BLANK_TOLERANCE: u8 = 2;
const DOMINANT_SHARE: f64 = 0.6;
const EDGE_EPSILON: f32 = 0.5;
const NODE_CHARS: usize = 40;
const BLANK_PIXEL_RATIO: usize = 10_000;
const BINS: usize = 4096;

const E_CLIPPED: &str = "MOTION_E001";
const E_AUDIO_PAST_END: &str = "MOTION_E002";
const W_BLANK: &str = "MOTION_W001";
const W_FROZEN: &str = "MOTION_W002";
const W_POP: &str = "MOTION_W003";
const W_BLACK: &str = "MOTION_W004";
const W_SMALL: &str = "MOTION_W005";
const W_CONTRAST: &str = "MOTION_W006";
const W_GLYPH: &str = "MOTION_W007";
const W_AUDIO_SHORT: &str = "MOTION_W008";
const W_CLIPPED: &str = "MOTION_W009";
const W_AUDIO_CUT: &str = "MOTION_W010";

const SHEET_BACKGROUND: [u8; 3] = [11, 15, 20];
const SHEET_MARGIN: u32 = 8;
const SHEET_GAP: u32 = 8;
const LABEL_SCALE: u32 = 2;
const LABEL_PAD: u32 = 6;
const GLYPH_WIDTH: u32 = 5;
const GLYPH_HEIGHT: u32 = 7;
const LABEL_HEIGHT: u32 = GLYPH_HEIGHT * LABEL_SCALE + 2 * LABEL_PAD;
const LABEL_BACKGROUND: [u8; 3] = [24, 31, 42];
const LABEL_COLOR: [u8; 3] = [203, 213, 225];

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Source {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub props: Option<Value>,
    pub scale: f32,
    pub extensions: Extensions,
    pub renderer: Renderer,
}

impl Source {
    pub fn new(entry: impl Into<PathBuf>) -> Self {
        Self {
            entry: entry.into(),
            composition: None,
            props: None,
            scale: DEFAULT_SCALE,
            extensions: Extensions::default(),
            renderer: Renderer::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Sampling {
    Count(u32),
    Every(f64),
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct StripJob {
    pub source: Source,
    pub output: PathBuf,
    pub sampling: Sampling,
    pub columns: u32,
}

impl StripJob {
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            source: Source::new(entry),
            output: output.into(),
            sampling: Sampling::Count(DEFAULT_STRIP_COUNT),
            columns: 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StripOptions {
    pub onion: bool,
}

impl StripOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_onion(mut self, onion: bool) -> Self {
        self.onion = onion;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct StripSummary {
    pub frames: Vec<u32>,
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
}

pub fn strip(job: &StripJob) -> Result<StripSummary, Error> {
    strip_with(job, &StripOptions::default())
}

pub fn strip_with(job: &StripJob, options: &StripOptions) -> Result<StripSummary, Error> {
    if !(1..=MAX_COLUMNS).contains(&job.columns) {
        return Err(Error::invalid(format!("strip --cols takes 1 to {MAX_COLUMNS}, got {}", job.columns)));
    }
    if !is_png(&job.output) {
        return Err(Error::invalid(format!("a contact sheet is written as .png; got {}", job.output.display())));
    }
    let mut session = Session::open(&job.source)?;
    let frames = strip_frames(job.sampling, session.total(), session.fps())?;
    let Some(&last) = frames.last() else {
        return Err(Error::engine("strip has no frame to show"));
    };
    let mut thumbnails = Vec::with_capacity(frames.len());
    for index in 0..=last {
        if frames.binary_search(&index).is_ok() {
            let image = session.capture(index)?.image;
            let size = image.size();
            let (sheet_width, sheet_height) =
                sheet_dimensions(frames.len() as u32, job.columns, size.width, size.height);
            if u64::from(sheet_width) * u64::from(sheet_height) > MAX_SHEET_PIXELS {
                return Err(Error::invalid(format!(
                    "the contact sheet would be {sheet_width}x{sheet_height}; lower --count, --cols or --scale"
                )));
            }
            thumbnails.push((index, image));
        } else {
            session.skip(index)?;
        }
    }
    let thumbnails = if options.onion { apply_onion_skin(&thumbnails)? } else { thumbnails };
    let sheet = contact_sheet(&thumbnails, job.columns, session.fps())?;
    write_output(&job.output, &sheet)?;
    Ok(StripSummary { frames, output: job.output.clone(), width: sheet.size().width, height: sheet.size().height })
}

fn strip_frames(sampling: Sampling, total: u32, fps: f64) -> Result<Vec<u32>, Error> {
    if total == 0 {
        return Err(Error::invalid("the composition has no frames to show"));
    }
    let mut frames = match sampling {
        Sampling::Count(count) => {
            if !(1..=MAX_STRIP_FRAMES).contains(&count) {
                return Err(Error::invalid(format!("strip --count takes 1 to {MAX_STRIP_FRAMES} frames, got {count}")));
            }
            spread(count, total)
        }
        Sampling::Every(seconds) => {
            if !(seconds.is_finite() && seconds > 0.0) {
                return Err(Error::invalid(format!("strip --every takes a positive time, got {seconds}")));
            }
            let step = seconds * fps;
            let mut frames = Vec::new();
            let mut at = 0.0;
            while at < f64::from(total) {
                if frames.len() == MAX_STRIP_FRAMES as usize {
                    return Err(Error::invalid(format!(
                        "strip --every {seconds}s would make more than {MAX_STRIP_FRAMES} thumbnails"
                    )));
                }
                frames.push(at.round() as u32);
                at += step;
            }
            frames
        }
    };
    frames.dedup();
    Ok(frames)
}

fn spread(count: u32, total: u32) -> Vec<u32> {
    if count == 1 {
        return vec![0];
    }
    let last = u64::from(total - 1);
    let steps = u64::from(count - 1);
    (0..u64::from(count)).map(|index| ((2 * index * last + steps) / (2 * steps)) as u32).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub frames: Option<FrameRange>,
    pub node: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CheckReport {
    pub composition: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: f64,
    pub findings: Vec<Finding>,
}

impl CheckReport {
    pub fn errors(&self) -> usize {
        self.count(Severity::Error)
    }

    pub fn warnings(&self) -> usize {
        self.count(Severity::Warning)
    }

    fn count(&self, severity: Severity) -> usize {
        self.findings.iter().filter(|finding| finding.severity == severity).count()
    }
}

pub fn check(source: &Source) -> Result<CheckReport, Error> {
    let mut session = Session::open(source)?;
    let total = session.total();
    if total == 0 {
        return Err(Error::invalid("the composition has no frames to check"));
    }
    let fps = session.fps();
    let mut ledger = Ledger::default();
    let mut text = TextChecker::new(session.fonts.clone());
    let mut blank = Vec::with_capacity(total as usize);
    let mut hashes = Vec::with_capacity(total as usize);
    let mut changes = Vec::with_capacity(total as usize);
    let mut previous: Option<Frame> = None;
    let mut first_black = false;
    for index in 0..total {
        let captured = session.capture(index)?;
        let image = captured.image;
        if index == 0 {
            first_black = is_black(&image);
        }
        blank.push(is_blank(&image));
        hashes.push(*blake3::hash(image.data()).as_bytes());
        changes.push(previous.as_ref().map_or(0.0, |prior| mean_change(prior.data(), image.data())));
        check_text(&captured.list, &image, &mut text, &mut ledger, index);
        previous = Some(image);
    }
    let mut findings = ledger.findings;
    for finding in &mut findings {
        if finding.code == W_CLIPPED && finding.frames.is_some_and(|range| range.end + 1 == total) {
            finding.code = E_CLIPPED;
            finding.severity = Severity::Error;
        }
    }
    if first_black {
        findings.push(Finding {
            code: W_BLACK,
            severity: Severity::Warning,
            frames: Some(FrameRange { start: 0, end: 0 }),
            node: None,
            message: "the first frame is black, so a thumbnail or poster of it would be blank".to_owned(),
        });
    }
    frame_spans(&blank, &hashes, &changes, fps, &mut findings);
    audio_findings(
        &session.stepper.audio_clips(),
        &session.stepper.assets(),
        f64::from(total) / fps,
        1.0 / fps,
        &mut findings,
    )?;
    findings.sort_by_key(|finding| (finding.frames.map_or(0, |range| range.start), finding.code));
    Ok(CheckReport {
        composition: session.meta.id.clone(),
        width: session.meta.width,
        height: session.meta.height,
        frames: total,
        fps,
        findings,
    })
}

fn frame_spans(blank: &[bool], hashes: &[[u8; 32]], changes: &[f64], fps: f64, findings: &mut Vec<Finding>) {
    let min_blank = (BLANK_SECONDS * fps).round().max(1.0) as usize;
    for (start, end) in runs(blank) {
        let length = end - start + 1;
        if length >= min_blank {
            findings.push(Finding {
                code: W_BLANK,
                severity: Severity::Warning,
                frames: Some(FrameRange { start: start as u32, end: end as u32 }),
                node: None,
                message: format!("nothing is drawn but the background for {:.1}s", length as f64 / fps),
            });
        }
    }
    let same: Vec<bool> = (0..hashes.len())
        .map(|index| index > 0 && hashes[index] == hashes[index - 1] && !blank[index] && !blank[index - 1])
        .collect();
    let min_frozen = (FROZEN_SECONDS * fps).round().max(2.0) as usize;
    for (start, end) in runs(&same) {
        let first = start - 1;
        let length = end - first + 1;
        if length >= min_frozen {
            findings.push(Finding {
                code: W_FROZEN,
                severity: Severity::Warning,
                frames: Some(FrameRange { start: first as u32, end: end as u32 }),
                node: None,
                message: format!("the picture does not change for {:.1}s", length as f64 / fps),
            });
        }
    }
    let radius = (fps / 2.0).round().max(2.0) as usize;
    for index in 1..changes.len().saturating_sub(1) {
        let change = changes[index];
        if change < POP_FLOOR {
            continue;
        }
        let beside = changes[index - 1].max(changes[index + 1]);
        let last = (index + radius).min(changes.len() - 1);
        let mut neighbours: Vec<f64> = (index.saturating_sub(radius).max(1)..=last)
            .filter(|&other| other != index)
            .map(|other| changes[other])
            .collect();
        neighbours.sort_by(f64::total_cmp);
        let median = neighbours.get(neighbours.len() / 2).copied().unwrap_or(0.0);
        if change > POP_RATIO * median && change > POP_RATIO * beside {
            let message = if median > 0.0 {
                format!(
                    "one frame changes {:.1}% of the picture, {:.0}x the local median: a hard cut or a pop",
                    change * 100.0,
                    change / median
                )
            } else {
                format!(
                    "one frame changes {:.1}% of the picture after a still span: a hard cut or a pop",
                    change * 100.0
                )
            };
            findings.push(Finding {
                code: W_POP,
                severity: Severity::Warning,
                frames: Some(FrameRange { start: index as u32, end: index as u32 }),
                node: None,
                message,
            });
        }
    }
}

fn runs(flags: &[bool]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = None;
    for (index, &flag) in flags.iter().enumerate() {
        match (flag, start) {
            (true, None) => start = Some(index),
            (false, Some(first)) => {
                found.push((first, index - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = start {
        found.push((first, flags.len() - 1));
    }
    found
}

fn audio_findings(
    clips: &[AudioClip],
    assets: &AssetResolver,
    duration: f64,
    tolerance: f64,
    findings: &mut Vec<Finding>,
) -> Result<(), Error> {
    let mut latest: Option<f64> = None;
    let mut any_looped = false;
    for clip in clips {
        if clip.looped {
            any_looped = true;
            continue;
        }
        let path = resolve_media(&clip.src, assets, "an audio clip")?;
        let info = media_info(&path)?;
        if clip.from_video && !info.has_audio {
            continue;
        }
        let source_end = clip.trim_end_s.unwrap_or(info.duration);
        let mut end = clip.start_s + (source_end - clip.trim_start_s).max(0.0);
        if let Some(sequence_end) = clip.end_s {
            end = end.min(sequence_end);
        }
        if end > duration + tolerance {
            let bounded = clip.end_s.is_some() || clip.trim_end_s.is_some();
            let (code, severity) =
                if bounded { (E_AUDIO_PAST_END, Severity::Error) } else { (W_AUDIO_CUT, Severity::Warning) };
            findings.push(Finding {
                code,
                severity,
                frames: None,
                node: Some(clip.src.clone()),
                message: format!(
                    "the audio runs {:.2}s past the end of the video ({duration:.2}s), so the render cuts it",
                    end - duration
                ),
            });
        }
        latest = Some(latest.map_or(end, |value| value.max(end)));
    }
    if let Some(end) = latest
        && !any_looped
        && end < duration - tolerance
    {
        findings.push(Finding {
            code: W_AUDIO_SHORT,
            severity: Severity::Warning,
            frames: None,
            node: None,
            message: format!("the audio ends {:.2}s before the video ends ({duration:.2}s)", duration - end),
        });
    }
    Ok(())
}

#[derive(Default)]
struct Ledger {
    findings: Vec<Finding>,
    open: HashMap<(&'static str, Option<String>, String), usize>,
}

impl Ledger {
    fn note(
        &mut self,
        code: &'static str,
        severity: Severity,
        node: Option<String>,
        detail: String,
        frame: u32,
        message: String,
    ) {
        let key = (code, node.clone(), detail);
        if let Some(&index) = self.open.get(&key) {
            let finding = &mut self.findings[index];
            if let Some(range) = finding.frames.as_mut()
                && range.end + 1 == frame
            {
                range.end = frame;
                return;
            }
        }
        self.open.insert(key, self.findings.len());
        self.findings.push(Finding {
            code,
            severity,
            frames: Some(FrameRange { start: frame, end: frame }),
            node,
            message,
        });
    }
}

struct TextChecker {
    fonts: Arc<FontRegistry>,
    drawn: HashMap<char, bool>,
}

impl TextChecker {
    fn new(fonts: Arc<FontRegistry>) -> Self {
        Self { fonts, drawn: HashMap::new() }
    }

    fn draws(&mut self, character: char) -> bool {
        if let Some(&known) = self.drawn.get(&character) {
            return known;
        }
        let known = self.fonts.draws(character);
        self.drawn.insert(character, known);
        known
    }

    fn missing(&mut self, text: &str) -> Vec<char> {
        let mut missing: Vec<char> = Vec::new();
        for character in text.chars() {
            if !character.is_whitespace() && !missing.contains(&character) && !self.draws(character) {
                missing.push(character);
            }
        }
        missing
    }
}

fn check_text(list: &DisplayList, image: &Frame, text: &mut TextChecker, ledger: &mut Ledger, frame: u32) {
    let canvas = list.size();
    let pixels = image.size();
    let scale = (pixels.width as f32 / canvas.width, pixels.height as f32 / canvas.height);
    for place in text_places(list) {
        if place.opacity < VISIBLE_OPACITY || place.text.trim().is_empty() {
            continue;
        }
        let node = node_name(&place.text);
        if place.size < SMALL_TEXT_SHARE * canvas.height {
            ledger.note(
                W_SMALL,
                Severity::Warning,
                Some(node.clone()),
                String::new(),
                frame,
                format!(
                    "text is {:.1}px, under {:.0}% of the {:.0}px frame height",
                    place.size,
                    SMALL_TEXT_SHARE * 100.0,
                    canvas.height
                ),
            );
        }
        let missing = text.missing(&place.text);
        if !missing.is_empty() {
            let codes = missing
                .iter()
                .map(|character| format!("U+{:04X} ({character})", *character as u32))
                .collect::<Vec<_>>()
                .join(", ");
            ledger.note(
                W_GLYPH,
                Severity::Warning,
                Some(node.clone()),
                codes.clone(),
                frame,
                format!("no registered or bundled font draws {codes}"),
            );
        }
        let Some(bounds) = place.bounds else {
            continue;
        };
        let sides = clipped_sides(bounds, place.clip, canvas.width, canvas.height);
        if !sides.is_empty() {
            let detail = sides.iter().map(|(side, _)| *side).collect::<Vec<_>>().join(",");
            let described =
                sides.iter().map(|(side, by)| format!("{side} by {by:.0}px")).collect::<Vec<_>>().join(", ");
            ledger.note(
                W_CLIPPED,
                Severity::Warning,
                Some(node.clone()),
                detail,
                frame,
                format!("text is clipped by the frame edge ({described})"),
            );
        }
        if place.opacity >= OPAQUE_TEXT
            && let Some(color) = place.color
            && color.a == 255
        {
            let visible = place.clip.map_or(bounds, |clip| bounds.intersect(clip));
            if let Some(ratio) = contrast_over(image, visible, scale, color)
                && ratio < MIN_CONTRAST
            {
                ledger.note(
                    W_CONTRAST,
                    Severity::Warning,
                    Some(node),
                    "contrast".to_owned(),
                    frame,
                    format!("text contrast is {ratio:.1}:1 against its background, under {MIN_CONTRAST}:1"),
                );
            }
        }
    }
}

fn clipped_sides(bounds: Edges, clip: Option<Edges>, width: f32, height: f32) -> Vec<(&'static str, f32)> {
    let mut sides = Vec::new();
    if bounds.left < -EDGE_EPSILON && !clip.is_some_and(|clip| clip.left > EDGE_EPSILON) {
        sides.push(("left", -bounds.left));
    }
    if bounds.right > width + EDGE_EPSILON && !clip.is_some_and(|clip| clip.right < width - EDGE_EPSILON) {
        sides.push(("right", bounds.right - width));
    }
    if bounds.top < -EDGE_EPSILON && !clip.is_some_and(|clip| clip.top > EDGE_EPSILON) {
        sides.push(("top", -bounds.top));
    }
    if bounds.bottom > height + EDGE_EPSILON && !clip.is_some_and(|clip| clip.bottom < height - EDGE_EPSILON) {
        sides.push(("bottom", bounds.bottom - height));
    }
    sides
}

fn contrast_over(image: &Frame, area: Edges, scale: (f32, f32), text: Rgba) -> Option<f64> {
    let FrameSize { width, height } = image.size();
    let x0 = ((area.left * scale.0).floor().max(0.0) as u32).min(width);
    let x1 = ((area.right * scale.0).ceil().max(0.0) as u32).min(width);
    let y0 = ((area.top * scale.1).floor().max(0.0) as u32).min(height);
    let y1 = ((area.bottom * scale.1).ceil().max(0.0) as u32).min(height);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let data = image.data();
    let pixels = (y0..y1).flat_map(|row| {
        (x0..x1).map(move |column| {
            let at = (row as usize * width as usize + column as usize) * 4;
            [data[at], data[at + 1], data[at + 2]]
        })
    });
    let dominant = dominant_colour(pixels)?;
    let text_rgb = [text.r, text.g, text.b];
    if dominant.share < DOMINANT_SHARE || bin_of(dominant.rgb) == bin_of(text_rgb) {
        return None;
    }
    Some(contrast(luminance(text_rgb), luminance(dominant.rgb)))
}

struct Dominant {
    rgb: [u8; 3],
    share: f64,
}

fn dominant_colour(pixels: impl Iterator<Item = [u8; 3]>) -> Option<Dominant> {
    let mut bins = vec![(0u32, [0u32; 3]); BINS];
    let mut total = 0u32;
    for pixel in pixels {
        let bin = &mut bins[bin_of(pixel)];
        bin.0 += 1;
        for (sum, value) in bin.1.iter_mut().zip(pixel) {
            *sum += u32::from(value);
        }
        total += 1;
    }
    if total == 0 {
        return None;
    }
    let (_, (count, sums)) = bins.iter().enumerate().max_by_key(|(_, (count, _))| *count)?;
    let rgb = [0, 1, 2].map(|channel| (f64::from(sums[channel]) / f64::from(*count)).round() as u8);
    Some(Dominant { rgb, share: f64::from(*count) / f64::from(total) })
}

fn bin_of(pixel: [u8; 3]) -> usize {
    (usize::from(pixel[0] >> 4) << 8) | (usize::from(pixel[1] >> 4) << 4) | usize::from(pixel[2] >> 4)
}

fn luminance(rgb: [u8; 3]) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

fn contrast(first: f64, second: f64) -> f64 {
    let (lighter, darker) = if first > second { (first, second) } else { (second, first) };
    (lighter + 0.05) / (darker + 0.05)
}

fn node_name(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let mut name: String = line.chars().take(NODE_CHARS).collect();
    if line.chars().count() > NODE_CHARS {
        name.push('…');
    }
    name
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Xf {
    pub(crate) a: f32,
    pub(crate) b: f32,
    pub(crate) c: f32,
    pub(crate) d: f32,
    pub(crate) e: f32,
    pub(crate) f: f32,
}

impl Xf {
    pub(crate) const IDENTITY: Xf = Xf { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub(crate) fn translate(x: f32, y: f32) -> Self {
        Self { e: x, f: y, ..Self::IDENTITY }
    }

    pub(crate) fn from_affine(affine: Affine) -> Self {
        Self {
            a: affine.scale_x,
            b: affine.skew_y,
            c: affine.skew_x,
            d: affine.scale_y,
            e: affine.trans_x,
            f: affine.trans_y,
        }
    }

    pub(crate) fn compose(self, inner: Xf) -> Xf {
        Xf {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    fn vertical_scale(self) -> f32 {
        (self.b * self.b + self.d * self.d).sqrt()
    }

    pub(crate) fn edges(self, rect: Rect) -> Edges {
        let corners = [
            (rect.x, rect.y),
            (rect.x + rect.width, rect.y),
            (rect.x, rect.y + rect.height),
            (rect.x + rect.width, rect.y + rect.height),
        ]
        .map(|(x, y)| (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f));
        let xs = corners.map(|point| point.0);
        let ys = corners.map(|point| point.1);
        Edges {
            left: xs.into_iter().fold(f32::INFINITY, f32::min),
            top: ys.into_iter().fold(f32::INFINITY, f32::min),
            right: xs.into_iter().fold(f32::NEG_INFINITY, f32::max),
            bottom: ys.into_iter().fold(f32::NEG_INFINITY, f32::max),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Edges {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

impl Edges {
    pub(crate) fn intersect(self, other: Edges) -> Edges {
        Edges {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
}

#[derive(Clone, Copy)]
struct Pose {
    xf: Xf,
    clip: Option<Edges>,
    exact: bool,
}

impl Pose {
    const ROOT: Pose = Pose { xf: Xf::IDENTITY, clip: None, exact: true };

    fn clip_to(&mut self, edges: Edges) {
        self.clip = Some(self.clip.map_or(edges, |clip| clip.intersect(edges)));
    }
}

struct TextPlace {
    text: String,
    color: Option<Rgba>,
    opacity: f32,
    size: f32,
    bounds: Option<Edges>,
    clip: Option<Edges>,
}

impl TextPlace {
    fn new(item: &TextItem, pose: Pose) -> Self {
        let color = text_color(item);
        let bounds = pose
            .exact
            .then(|| pose.xf.edges(Rect::new(item.origin.x, item.origin.y, item.size.width, item.size.height)));
        let font_size = text_font_size(item);
        Self {
            text: item.text.text.clone(),
            color,
            opacity: item.opacity,
            size: font_size * pose.xf.vertical_scale(),
            bounds,
            clip: pose.clip,
        }
    }
}

pub(crate) fn text_color(item: &TextItem) -> Option<Rgba> {
    item.color.or_else(|| {
        let mut colors = item.text.spans.iter().map(|span| span.style.color.0);
        let first = colors.next()?;
        colors.all(|value| value == first).then(|| Rgba::from_color(nsh_core::Color(first)))
    })
}

pub(crate) fn text_font_size(item: &TextItem) -> f32 {
    item.text.spans.iter().map(|span| span.style.font_size.0).fold(0.0, f32::max)
}

fn text_places(list: &DisplayList) -> Vec<TextPlace> {
    let mut places = Vec::new();
    let mut saved: Vec<Pose> = Vec::new();
    let mut pose = Pose::ROOT;
    for item in list.items() {
        match item {
            DisplayItem::Save
            | DisplayItem::SaveLayerAlpha { .. }
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerBlend { .. }
            | DisplayItem::BackdropFilter { .. } => saved.push(pose),
            DisplayItem::Restore => pose = saved.pop().unwrap_or(pose),
            DisplayItem::Translate { x, y } => pose.xf = pose.xf.compose(Xf::translate(*x, *y)),
            DisplayItem::Concat(matrix) => match matrix.affine() {
                Some(affine) => pose.xf = pose.xf.compose(Xf::from_affine(affine)),
                None => pose.exact = false,
            },
            DisplayItem::ClipRect(rect) => pose.clip_to(pose.xf.edges(*rect)),
            DisplayItem::ClipRRect { rect, .. } => pose.clip_to(pose.xf.edges(*rect)),
            DisplayItem::ClipPath { .. } => pose.exact = false,
            DisplayItem::Text(text) => places.push(TextPlace::new(text, pose)),
            _ => {}
        }
    }
    places
}

fn is_blank(image: &Frame) -> bool {
    let pixels = image.data().as_chunks::<4>().0;
    let Some(background) = dominant_colour(pixels.iter().map(|pixel| [pixel[0], pixel[1], pixel[2]])) else {
        return true;
    };
    let differing = pixels
        .iter()
        .filter(|pixel| (0..3).any(|channel| pixel[channel].abs_diff(background.rgb[channel]) > BLANK_TOLERANCE))
        .count();
    differing * BLANK_PIXEL_RATIO < pixels.len()
}

fn is_black(image: &Frame) -> bool {
    let pixels = image.data().as_chunks::<4>().0;
    let lit =
        pixels.iter().filter(|pixel| pixel[3] >= 128 && pixel[..3].iter().any(|&value| value > BLACK_LEVEL)).count();
    (lit as f64) < BLACK_SHARE * pixels.len() as f64
}

fn mean_change(previous: &[u8], current: &[u8]) -> f64 {
    let total: u64 = previous.iter().zip(current).map(|(before, after)| u64::from(before.abs_diff(*after))).sum();
    total as f64 / (255.0 * current.len() as f64)
}

struct Captured {
    image: Frame,
    list: DisplayList,
}

struct Session {
    stepper: Stepper,
    painter: FramePainter,
    fonts: Arc<FontRegistry>,
    meta: CompositionMeta,
}

impl Session {
    fn open(source: &Source) -> Result<Self, Error> {
        if !(source.scale.is_finite() && source.scale > 0.0) {
            return Err(Error::invalid(format!("scale must be positive, got {}", source.scale)));
        }
        let options = CompileOptions { extensions: source.extensions.clone(), ..CompileOptions::default() };
        let bundle = compile_with(&source.entry, &options)?;
        let gpu = Gpu::lazy();
        let images = ImageStore::default();
        let stepper = Stepper::start(
            &bundle,
            StepSetup {
                scale: source.scale,
                props: source.props.as_ref(),
                composition: source.composition.as_deref(),
                motion_blur: None,
                system_fonts: false,
                decoders: DecoderKill::default(),
                gpu: Some(gpu.clone()),
                views: Some(ViewsDevice::lazy()),
                warnings: false,
                delay_timeout: DriverOptions::default().delay_timeout,
                images: images.clone(),
            },
            || false,
        )?;
        let meta = stepper.meta().clone();
        let fonts = stepper.fonts();
        let painter = FramePainter::new(&stepper.assets(), fonts.clone(), gpu, images, source.renderer);
        Ok(Self { stepper, painter, fonts, meta })
    }

    fn total(&self) -> u32 {
        self.meta.duration_in_frames
    }

    fn fps(&self) -> f64 {
        self.meta.fps
    }

    fn skip(&mut self, index: u32) -> Result<(), Error> {
        self.stepper.step(index, false)?;
        Ok(())
    }

    fn capture(&mut self, index: u32) -> Result<Captured, Error> {
        let Some(stepped) = self.stepper.step(index, true)? else {
            return Err(Error::engine(format!("frame {index} was stepped without a display list")));
        };
        let image = self.painter.paint(&stepped)?;
        let Some((list, _)) = stepped.parts.into_iter().next() else {
            return Err(Error::engine(format!("frame {index} has no display list")));
        };
        Ok(Captured { image, list })
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DiffJob {
    pub a: PathBuf,
    pub b: PathBuf,
    pub threshold: f64,
    pub output: PathBuf,
}

impl DiffJob {
    pub fn new(a: impl Into<PathBuf>, b: impl Into<PathBuf>) -> Self {
        Self { a: a.into(), b: b.into(), threshold: DEFAULT_THRESHOLD, output: PathBuf::from("diff.png") }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DiffReport {
    pub frames_a: u32,
    pub frames_b: u32,
    pub similarities: Vec<f64>,
    pub below_threshold: u32,
    pub unmatched: u32,
    pub worst: Option<(u32, f64)>,
    pub image: Option<PathBuf>,
}

impl DiffReport {
    pub fn passed(&self) -> bool {
        self.below_threshold == 0 && self.unmatched == 0
    }
}

pub fn diff(job: &DiffJob) -> Result<DiffReport, Error> {
    if !(job.threshold > 0.0 && job.threshold <= 1.0) {
        return Err(Error::invalid(format!("diff --threshold takes a similarity from 0 to 1, got {}", job.threshold)));
    }
    let mut first = Reader::open(&job.a)?;
    let mut second = Reader::open(&job.b)?;
    if first.is_images() != second.is_images() {
        return Err(Error::invalid(
            "diff compares two videos, two PNG directories, or two PNG files — not a video with PNG images",
        ));
    }
    let (numbers_a, numbers_b) = (first.numbers(), second.numbers());
    let shared: Vec<u32> = numbers_a.iter().copied().filter(|number| numbers_b.binary_search(number).is_ok()).collect();
    let unmatched = (numbers_a.len() + numbers_b.len() - 2 * shared.len()) as u32;
    let mut similarities = Vec::with_capacity(shared.len());
    let mut worst: Option<Worst> = None;
    for &number in &shared {
        let a = first.bitmap(number)?;
        let b = second.bitmap(number)?;
        if (a.width, a.height) != (b.width, b.height) {
            return Err(Error::invalid(format!(
                "frame {number} is {}x{} in {} and {}x{} in {}; diff needs equal sizes",
                a.width,
                a.height,
                job.a.display(),
                b.width,
                b.height,
                job.b.display()
            )));
        }
        let similarity = similarity(&a.rgba, &b.rgba);
        similarities.push(similarity);
        if worst.as_ref().is_none_or(|current| similarity < current.similarity) {
            worst = Some(Worst { number, similarity, a, b });
        }
    }
    let below_threshold = similarities.iter().filter(|&&value| value < job.threshold).count() as u32;
    let (worst, image) = match worst {
        Some(pair) if pair.similarity < 1.0 => {
            write_output(&job.output, &diff_image(&pair.a, &pair.b)?)?;
            (Some((pair.number, pair.similarity)), Some(job.output.clone()))
        }
        Some(pair) => (Some((pair.number, pair.similarity)), None),
        None => (None, None),
    };
    Ok(DiffReport {
        frames_a: numbers_a.len() as u32,
        frames_b: numbers_b.len() as u32,
        similarities,
        below_threshold,
        unmatched,
        worst,
        image,
    })
}

struct Worst {
    number: u32,
    similarity: f64,
    a: Bitmap,
    b: Bitmap,
}

#[derive(Clone)]
struct Bitmap {
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

enum Reader {
    Images(Vec<(u32, PathBuf)>),
    Video { source: VideoSource, decoders: Decoders, frames: u32 },
}

impl Reader {
    fn open(path: &Path) -> Result<Self, Error> {
        if path.is_dir() {
            let listing =
                std::fs::read_dir(path).map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
            let mut frames = Vec::new();
            for entry in listing {
                let file = entry.map_err(|error| Error::io(format!("reading {}", path.display()), error))?.path();
                if let Some(number) = frame_number(&file)
                    && is_png(&file)
                {
                    frames.push((number, file));
                }
            }
            if frames.is_empty() {
                return Err(Error::invalid(format!("{} holds no PNG frames named by frame number", path.display())));
            }
            frames.sort_by_key(|(number, _)| *number);
            if let Some(pair) = frames.windows(2).find(|pair| pair[0].0 == pair[1].0) {
                return Err(Error::invalid(format!("{} holds two frames numbered {}", path.display(), pair[0].0)));
            }
            Ok(Self::Images(frames))
        } else if is_png(path) {
            let metadata =
                std::fs::metadata(path).map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
            if !metadata.is_file() {
                return Err(Error::invalid(format!("{} is not a PNG file", path.display())));
            }
            Ok(Self::Images(vec![(0, path.to_path_buf())]))
        } else {
            let killer = DecoderKill::default();
            let source = VideoSource::open(path, &killer)?;
            let frames = source.info().frames() as u32;
            Ok(Self::Video { source, decoders: Decoders::new(killer, 2), frames })
        }
    }

    fn is_images(&self) -> bool {
        matches!(self, Self::Images(_))
    }

    fn numbers(&self) -> Vec<u32> {
        match self {
            Self::Images(files) => files.iter().map(|(number, _)| *number).collect(),
            Self::Video { frames, .. } => (0..*frames).collect(),
        }
    }

    fn bitmap(&mut self, number: u32) -> Result<Bitmap, Error> {
        match self {
            Self::Images(files) => {
                let position = files
                    .binary_search_by_key(&number, |(known, _)| *known)
                    .map_err(|_| Error::engine(format!("no frame {number}")))?;
                read_png(&files[position].1)
            }
            Self::Video { source, decoders, .. } => {
                let picture = decoders.frame(source, number as usize)?;
                Ok(Bitmap { width: picture.width(), height: picture.height(), rgba: picture.rgba().clone() })
            }
        }
    }
}

fn frame_number(path: &Path) -> Option<u32> {
    let stem = path.file_stem()?.to_str()?;
    let digits = stem.len() - stem.trim_end_matches(|character: char| character.is_ascii_digit()).len();
    stem[stem.len() - digits..].parse().ok()
}

fn read_png(path: &Path) -> Result<Bitmap, Error> {
    let file = File::open(path).map_err(|error| Error::io(format!("opening {}", path.display()), error))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader =
        decoder.read_info().map_err(|error| Error::invalid(format!("{} is not a PNG: {error}", path.display())))?;
    let (width, height) = reader.info().size();
    let (color, _) = reader.output_color_type();
    let size = reader.output_buffer_size().ok_or_else(|| Error::invalid(format!("{} has no size", path.display())))?;
    let mut buffer = vec![0; size];
    reader
        .next_frame(&mut buffer)
        .map_err(|error| Error::invalid(format!("{} could not be read: {error}", path.display())))?;
    let rgba = match color {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => {
            buffer.as_chunks::<3>().0.iter().flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255]).collect()
        }
        png::ColorType::GrayscaleAlpha => {
            buffer.as_chunks::<2>().0.iter().flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]]).collect()
        }
        png::ColorType::Grayscale => buffer.iter().flat_map(|&gray| [gray, gray, gray, 255]).collect(),
        png::ColorType::Indexed => {
            return Err(Error::invalid(format!("{} could not be expanded to RGBA", path.display())));
        }
    };
    Ok(Bitmap { width, height, rgba: Arc::new(rgba) })
}

fn similarity(a: &[u8], b: &[u8]) -> f64 {
    let (total, count) =
        a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).fold((0u64, 0u64), |(total, count), (left, right)| {
            let delta: u64 = (0..3).map(|channel| u64::from(left[channel].abs_diff(right[channel]))).sum();
            (total + delta, count + 3)
        });
    1.0 - total as f64 / (255.0 * count.max(1) as f64)
}

fn diff_image(a: &Bitmap, b: &Bitmap) -> Result<Frame, Error> {
    let (width, height) = (a.width, a.height);
    let mut difference = Vec::with_capacity(a.rgba.len());
    for (left, right) in a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0) {
        let delta = (0..3).map(|channel| left[channel].abs_diff(right[channel])).max().unwrap_or(0);
        if delta == 0 {
            let gray = ((u32::from(left[0]) + u32::from(left[1]) + u32::from(left[2])) / 3 * 90 / 255) as u8;
            difference.extend_from_slice(&[gray, gray, gray, 255]);
        } else {
            let shade = 255 - delta;
            difference.extend_from_slice(&[255, shade, shade, 255]);
        }
    }
    let mut canvas = Canvas::new(3 * width + 2 * SHEET_GAP, height, SHEET_BACKGROUND);
    canvas.blit(0, 0, width, height, &a.rgba);
    canvas.blit(width + SHEET_GAP, 0, width, height, &b.rgba);
    canvas.blit(2 * (width + SHEET_GAP), 0, width, height, &difference);
    canvas.into_frame()
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct BenchRow {
    pub concurrency: usize,
    pub elapsed: Duration,
    pub frames: u32,
    pub fps: f64,
    pub painted: u32,
    pub deduped: u32,
}

pub fn bench(source: &Source, levels: &[usize], cancel: &Cancel) -> Result<Vec<BenchRow>, Error> {
    let Some(&first) = levels.first() else {
        return Err(Error::invalid("bench needs at least one --concurrency value"));
    };
    if let Some(&level) = levels.iter().find(|&&level| !(1..=MAX_CONCURRENCY).contains(&level)) {
        return Err(Error::invalid(format!("bench --concurrency takes 1 to {MAX_CONCURRENCY}, got {level}")));
    }
    let dir = tempfile::tempdir().map_err(|error| Error::io("creating a temp dir", error))?;
    bench_run(source, dir.path(), first, cancel)?;
    let mut rows = Vec::with_capacity(levels.len());
    for &level in levels {
        let summary = bench_run(source, dir.path(), level, cancel)?;
        rows.push(BenchRow {
            concurrency: level,
            elapsed: summary.elapsed,
            frames: summary.frames,
            fps: summary.fps,
            painted: summary.painted,
            deduped: summary.deduped,
        });
    }
    Ok(rows)
}

fn bench_run(source: &Source, dir: &Path, level: usize, cancel: &Cancel) -> Result<RenderSummary, Error> {
    let output = dir.join(format!("bench-{level}.mp4"));
    let mut job = RenderJob::new(source.entry.clone(), output.clone());
    job.composition = source.composition.clone();
    job.props = source.props.clone();
    job.scale = source.scale;
    job.concurrency = Some(level);
    job.renderer = source.renderer;
    job.extensions = source.extensions.clone();
    job.cancel = cancel.clone();
    let summary = render_video(&job, |_| {})?;
    let _ = std::fs::remove_file(&output);
    Ok(summary)
}

pub(crate) fn is_png(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
}

const ONION_WEIGHTS: [u8; 3] = [77, 46, 26];

fn apply_onion_skin(thumbnails: &[(u32, Frame)]) -> Result<Vec<(u32, Frame)>, Error> {
    let mut out = Vec::with_capacity(thumbnails.len());
    for (position, (index, current)) in thumbnails.iter().enumerate() {
        let start = position.saturating_sub(ONION_WEIGHTS.len());
        let priors: Vec<&Frame> = thumbnails[start..position].iter().map(|(_, frame)| frame).collect();
        out.push((*index, onion_composite(current, &priors)?));
    }
    Ok(out)
}

fn onion_composite(current: &Frame, priors: &[&Frame]) -> Result<Frame, Error> {
    let size = current.size();
    let mut data = current.data().to_vec();
    let trail: Vec<(&Frame, u8)> = priors.iter().rev().copied().zip(ONION_WEIGHTS).collect();
    for (prior, weight) in trail.into_iter().rev() {
        if prior.size() != size {
            return Err(Error::invalid(format!(
                "onion-skin frames differ in size: {}x{} vs {}x{}",
                size.width,
                size.height,
                prior.size().width,
                prior.size().height
            )));
        }
        blend_over_straight(&mut data, prior.data(), weight);
    }
    Ok(Frame::new(size, data)?)
}

fn blend_over_straight(dst: &mut [u8], src: &[u8], weight: u8) {
    let weight = u32::from(weight);
    for (target, source) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
        let sa = (u32::from(source[3]) * weight + 127) / 255;
        if sa == 0 {
            continue;
        }
        if sa == 255 {
            *target = [source[0], source[1], source[2], 255];
            continue;
        }
        let da = u32::from(target[3]);
        let inv_sa = 255 - sa;
        let out_a_scaled = sa * 255 + da * inv_sa;
        if out_a_scaled == 0 {
            *target = [0, 0, 0, 0];
            continue;
        }
        for channel in 0..3 {
            let numer = u32::from(source[channel]) * sa * 255 + u32::from(target[channel]) * da * inv_sa;
            target[channel] = ((numer + out_a_scaled / 2) / out_a_scaled) as u8;
        }
        target[3] = ((out_a_scaled + 127) / 255) as u8;
    }
}

fn write_output(path: &Path, frame: &Frame) -> Result<(), Error> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    write_png(path, frame)?;
    Ok(())
}

fn contact_sheet(thumbnails: &[(u32, Frame)], columns: u32, fps: f64) -> Result<Frame, Error> {
    let Some((_, first)) = thumbnails.first() else {
        return Err(Error::engine("a contact sheet has no frames"));
    };
    let FrameSize { width, height } = first.size();
    let columns = columns.min(thumbnails.len() as u32).max(1);
    let (sheet_width, sheet_height) = sheet_dimensions(thumbnails.len() as u32, columns, width, height);
    let cell_height = height + LABEL_HEIGHT;
    let mut canvas = Canvas::new(sheet_width, sheet_height, SHEET_BACKGROUND);
    for (slot, (index, image)) in thumbnails.iter().enumerate() {
        let slot = slot as u32;
        let x = SHEET_MARGIN + (slot % columns) * (width + SHEET_GAP);
        let y = SHEET_MARGIN + (slot / columns) * (cell_height + SHEET_GAP);
        let size = image.size();
        canvas.blit(x, y, size.width, size.height, image.data());
        canvas.fill(x, y + height, width, LABEL_HEIGHT, LABEL_BACKGROUND);
        let text = label(*index, fps);
        let scale = if label_width(&text, LABEL_SCALE) + 2 * LABEL_PAD <= width { LABEL_SCALE } else { 1 };
        canvas.text(x + LABEL_PAD, y + height + LABEL_PAD, &text, scale, x + width, LABEL_COLOR);
    }
    canvas.into_frame()
}

fn sheet_dimensions(count: u32, columns: u32, width: u32, height: u32) -> (u32, u32) {
    let columns = columns.min(count).max(1);
    let rows = count.div_ceil(columns).max(1);
    let cell_height = height + LABEL_HEIGHT;
    (
        2 * SHEET_MARGIN + columns * width + (columns - 1) * SHEET_GAP,
        2 * SHEET_MARGIN + rows * cell_height + (rows - 1) * SHEET_GAP,
    )
}

fn label_width(text: &str, scale: u32) -> u32 {
    text.chars().count() as u32 * (GLYPH_WIDTH + 1) * scale
}

fn label(index: u32, fps: f64) -> String {
    format!("f{index}  {:.2}s", f64::from(index) / fps)
}

struct Canvas {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Canvas {
    fn new(width: u32, height: u32, rgb: [u8; 3]) -> Self {
        let pixel = [rgb[0], rgb[1], rgb[2], 255];
        let data = pixel.iter().copied().cycle().take(width as usize * height as usize * 4).collect();
        Self { width, height, data }
    }

    fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    fn fill(&mut self, x: u32, y: u32, width: u32, height: u32, rgb: [u8; 3]) {
        for row in y..(y + height).min(self.height) {
            for column in x..(x + width).min(self.width) {
                let at = self.offset(column, row);
                self.data[at..at + 3].copy_from_slice(&rgb);
            }
        }
    }

    fn blit(&mut self, x: u32, y: u32, width: u32, height: u32, rgba: &[u8]) {
        for row in 0..height.min(self.height.saturating_sub(y)) {
            for column in 0..width.min(self.width.saturating_sub(x)) {
                let source = (row as usize * width as usize + column as usize) * 4;
                let target = self.offset(x + column, y + row);
                let alpha = u32::from(rgba[source + 3]);
                for channel in 0..3 {
                    let over = u32::from(rgba[source + channel]) * alpha;
                    let under = u32::from(self.data[target + channel]) * (255 - alpha);
                    self.data[target + channel] = ((over + under + 127) / 255) as u8;
                }
            }
        }
    }

    fn text(&mut self, mut x: u32, y: u32, text: &str, scale: u32, limit: u32, rgb: [u8; 3]) {
        for character in text.chars() {
            if x + GLYPH_WIDTH * scale > limit {
                break;
            }
            for (row, pattern) in glyph(character).iter().enumerate() {
                for (column, cell) in pattern.bytes().enumerate() {
                    if cell == b'#' {
                        self.fill(x + column as u32 * scale, y + row as u32 * scale, scale, scale, rgb);
                    }
                }
            }
            x += (GLYPH_WIDTH + 1) * scale;
        }
    }

    fn into_frame(self) -> Result<Frame, Error> {
        Ok(Frame::new(FrameSize::new(self.width, self.height), self.data)?)
    }
}

const BLANK_GLYPH: [&str; 7] = ["     "; 7];

const GLYPHS: &[(char, [&str; 7])] = &[
    ('0', [" ### ", "#   #", "#  ##", "# # #", "##  #", "#   #", " ### "]),
    ('1', ["  #  ", " ##  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### "]),
    ('2', [" ### ", "#   #", "    #", "   # ", "  #  ", " #   ", "#####"]),
    ('3', ["#####", "   # ", "  #  ", "   # ", "    #", "#   #", " ### "]),
    ('4', ["   # ", "  ## ", " # # ", "#  # ", "#####", "   # ", "   # "]),
    ('5', ["#####", "#    ", "#### ", "    #", "    #", "#   #", " ### "]),
    ('6', ["  ## ", " #   ", "#    ", "#### ", "#   #", "#   #", " ### "]),
    ('7', ["#####", "    #", "   # ", "  #  ", " #   ", " #   ", " #   "]),
    ('8', [" ### ", "#   #", "#   #", " ### ", "#   #", "#   #", " ### "]),
    ('9', [" ### ", "#   #", "#   #", " ####", "    #", "   # ", " ##  "]),
    ('.', ["     ", "     ", "     ", "     ", "     ", " ##  ", " ##  "]),
    ('f', ["  ## ", " #  #", " #   ", "###  ", " #   ", " #   ", " #   "]),
    ('s', ["     ", "     ", " ####", "#    ", " ### ", "    #", "#### "]),
];

fn glyph(character: char) -> [&'static str; 7] {
    GLYPHS.iter().find(|(known, _)| *known == character).map_or(BLANK_GLYPH, |(_, rows)| *rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counted_frames_are_spread_from_the_first_to_the_last() {
        assert_eq!(strip_frames(Sampling::Count(3), 11, 30.0).expect("frames"), vec![0, 5, 10]);
        assert_eq!(strip_frames(Sampling::Count(1), 5, 30.0).expect("frames"), vec![0]);
    }

    #[test]
    fn timed_frames_start_at_zero_and_step_by_the_interval() {
        assert_eq!(strip_frames(Sampling::Every(1.0), 90, 30.0).expect("frames"), vec![0, 30, 60]);
        assert!(strip_frames(Sampling::Every(0.0), 90, 30.0).is_err());
    }

    #[test]
    fn runs_are_the_inclusive_spans_of_true_flags() {
        assert_eq!(runs(&[false, true, true, false, true]), vec![(1, 2), (4, 4)]);
    }

    #[test]
    fn black_on_white_is_twenty_one_to_one() {
        let ratio = contrast(luminance([0, 0, 0]), luminance([255, 255, 255]));
        assert!((ratio - 21.0).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn a_translate_then_a_scale_places_points_in_root_space() {
        let scale = Xf { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 };
        let placed = Xf::translate(10.0, 0.0).compose(scale).edges(Rect::new(1.0, 1.0, 0.0, 0.0));
        assert_eq!((placed.left, placed.top), (12.0, 2.0));
    }

    #[test]
    fn an_edge_outside_the_frame_is_clipped_unless_a_clip_inside_the_frame_cuts_it() {
        let bounds = Edges { left: -5.0, top: 0.0, right: 100.0, bottom: 50.0 };
        let sides = clipped_sides(bounds, None, 80.0, 60.0);
        assert_eq!(sides.iter().map(|(side, _)| *side).collect::<Vec<_>>(), vec!["left", "right"]);
        let inner = Edges { left: 2.0, top: 0.0, right: 80.0, bottom: 60.0 };
        let cut = clipped_sides(bounds, Some(inner), 80.0, 60.0);
        assert!(cut.iter().all(|(side, _)| *side != "left"));
    }

    #[test]
    fn a_strip_label_draws_only_known_glyphs() {
        assert_eq!(label(120, 30.0), "f120  4.00s");
        assert_eq!(glyph('x'), BLANK_GLYPH);
    }

    #[test]
    fn a_frame_is_named_by_the_digits_at_the_end_of_its_file_name() {
        assert_eq!(frame_number(Path::new("frame-00030.png")), Some(30));
        assert_eq!(frame_number(Path::new("diff.png")), None);
    }

    #[test]
    fn a_contact_sheet_leaves_room_for_its_margins_gaps_and_labels() {
        assert_eq!(sheet_dimensions(4, 2, 320, 180), (664, 436));
        assert_eq!(label_width("f120  4.00s", LABEL_SCALE), 132);
    }

    fn pixel_frame(width: u32, height: u32, fill: [u8; 4], box_at: Option<(u32, u32, [u8; 4])>) -> Frame {
        let mut data = vec![0u8; width as usize * height as usize * 4];
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&fill);
        }
        if let Some((bx, by, color)) = box_at {
            let idx = (by as usize * width as usize + bx as usize) * 4;
            data[idx..idx + 4].copy_from_slice(&color);
        }
        Frame::new(FrameSize::new(width, height), data).expect("valid frame")
    }

    fn pixel_at(frame: &Frame, x: u32, y: u32) -> [u8; 4] {
        let idx = (y as usize * frame.size().width as usize + x as usize) * 4;
        frame.data()[idx..idx + 4].try_into().expect("pixel")
    }

    #[test]
    fn onion_composite_blends_prior_frames_with_decaying_alpha_and_is_deterministic() {
        let black = [0, 0, 0, 255];
        let red = [255, 0, 0, 255];
        let f0 = pixel_frame(5, 1, black, Some((0, 0, red)));
        let f1 = pixel_frame(5, 1, black, Some((1, 0, red)));
        let f2 = pixel_frame(5, 1, black, Some((2, 0, red)));
        let f3 = pixel_frame(5, 1, black, Some((3, 0, red)));

        let out_a = onion_composite(&f3, &[&f0, &f1, &f2]).expect("composites");
        let out_b = onion_composite(&f3, &[&f0, &f1, &f2]).expect("determinism");
        assert_eq!(out_a.data(), out_b.data());

        let r_curr = pixel_at(&out_a, 3, 0)[0];
        let r_prev1 = pixel_at(&out_a, 2, 0)[0];
        let r_prev2 = pixel_at(&out_a, 1, 0)[0];
        let r_prev3 = pixel_at(&out_a, 0, 0)[0];
        let bg = pixel_at(&out_a, 4, 0);
        assert_eq!(bg, black);
        assert!(r_curr > r_prev1 && r_prev1 > r_prev2 && r_prev2 > r_prev3 && r_prev3 > 0, "{out_a:?}");
    }

    #[test]
    fn onion_composite_handles_transparent_backgrounds_and_mismatched_sizes() {
        let clear = [0, 0, 0, 0];
        let blue = [0, 128, 255, 255];
        let prior = pixel_frame(3, 1, clear, Some((0, 0, blue)));
        let curr = pixel_frame(3, 1, clear, Some((2, 0, blue)));
        let out = onion_composite(&curr, &[&prior]).expect("transparent onion");
        assert_eq!(pixel_at(&out, 0, 0), [0, 128, 255, ONION_WEIGHTS[0]]);
        assert_eq!(pixel_at(&out, 2, 0), blue);
        assert_eq!(pixel_at(&out, 1, 0), clear);

        let wrong_size = pixel_frame(4, 1, clear, None);
        assert!(onion_composite(&curr, &[&wrong_size]).is_err());
    }

    #[test]
    fn onion_strip_renders_ghost_trails_into_sheet() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = dir.path().join("moving.tsx");
        std::fs::write(
            &entry,
            r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: frame() * 20, top: 20, width: 20, height: 20, backgroundColor: "#ff0000" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="moving" width={120} height={60} fps={30} durationInFrames={4} component={Scene} />);
"##,
        )
        .expect("entry");
        let plain_path = dir.path().join("plain.png");
        let onion_a_path = dir.path().join("onion-a.png");
        let onion_b_path = dir.path().join("onion-b.png");

        let mut plain_job = StripJob::new(&entry, &plain_path);
        plain_job.source.scale = 1.0;
        plain_job.sampling = Sampling::Count(4);
        plain_job.columns = 4;
        let plain_summary = strip(&plain_job).expect("plain strip");

        let mut onion_job_a = StripJob::new(&entry, &onion_a_path);
        onion_job_a.source = plain_job.source.clone();
        onion_job_a.sampling = Sampling::Count(4);
        onion_job_a.columns = 4;
        let onion_summary = strip_with(&onion_job_a, &StripOptions::new().with_onion(true)).expect("onion strip");

        let mut onion_job_b = onion_job_a.clone();
        onion_job_b.output = onion_b_path.clone();
        strip_with(&onion_job_b, &StripOptions::new().with_onion(true)).expect("second onion strip");

        assert_eq!((plain_summary.width, plain_summary.height), (onion_summary.width, onion_summary.height));
        assert_eq!(plain_summary.frames, onion_summary.frames);
        let plain_bytes = std::fs::read(&plain_path).expect("plain bytes");
        let onion_a_bytes = std::fs::read(&onion_a_path).expect("onion a bytes");
        let onion_b_bytes = std::fs::read(&onion_b_path).expect("onion b bytes");
        assert_ne!(plain_bytes, onion_a_bytes);
        assert_eq!(onion_a_bytes, onion_b_bytes);
    }

    #[test]
    fn diff_compares_two_single_png_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        let c = dir.path().join("c.png");
        let out = dir.path().join("diff.png");
        write_png(&a, &pixel_frame(8, 6, [10, 20, 30, 255], None)).expect("a");
        write_png(&b, &pixel_frame(8, 6, [10, 20, 30, 255], None)).expect("b");
        write_png(&c, &pixel_frame(8, 6, [250, 20, 30, 255], None)).expect("c");

        let same = diff(&DiffJob { a: a.clone(), b, threshold: DEFAULT_THRESHOLD, output: out.clone() }).expect("same");
        assert!(same.passed());
        assert_eq!(same.similarities, vec![1.0]);
        assert!(same.image.is_none());

        let changed = diff(&DiffJob { a, b: c, threshold: DEFAULT_THRESHOLD, output: out.clone() }).expect("changed");
        assert!(!changed.passed());
        assert_eq!(changed.worst.map(|(frame, _)| frame), Some(0));
        assert!(out.is_file());
    }
}
