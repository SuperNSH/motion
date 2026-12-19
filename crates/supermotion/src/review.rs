use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsStr,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use nsh_core::TextAlign;
use nsh_media::{DecoderKill, Decoders, Frame, FrameSize, VideoSource, decode_mono, media_info, write_png};
use nsh_render::{FontRegistry, Gpu, ImageStore, SkiaTextEngine, SkiaTextLayout};
use nsh_scene::display::{Affine, DisplayItem, DisplayList, Rect, Rgba, Size, TextItem};
use serde_json::Value;

use crate::{
    AudioClip, Cancel, Crop, DriverOptions, Error, Extensions, FrameRange,
    assets::AssetResolver,
    bundle::{CompileOptions, compile_with},
    driver::CompositionMeta,
    render::{
        FramePainter, MAX_CONCURRENCY, RenderJob, RenderSummary, Renderer, StepSetup, Stepper, left_out,
        render as render_video, resolve_media,
    },
    studio_edits::{self, EditDocument, ImageCache},
    timespec::{Loader, TimeList, TimeRange, Timeline},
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
const GRID: usize = 8;
const CELLS: usize = GRID * GRID;
const CELL_FLOOR: f64 = 0.02;
const CUT_SHARE: f64 = 0.75;
const OVERLAP_SHARE: f32 = 0.2;
const OVERLAP_MIN_PX: f32 = 1.25;
const OVERLAP_OPACITY: f32 = 0.5;
const HELD_OVERLAP_SECONDS: f64 = 0.25;
const SAFE_MARGIN: f32 = 0.05;
pub const DEFAULT_CAPTION_ZONE: f32 = 0.2;
const SHORT_READ_SECONDS: f64 = 0.4;
const SILENCE_RATE: u32 = 8000;
const SILENT_PEAK: f32 = 1e-4;
const SNAPSHOT_PAD: f32 = 24.0;
const ID_COLORS: [[u8; 3]; 4] = [[255, 64, 129], [0, 230, 118], [41, 182, 246], [255, 214, 0]];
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
const E_OVERLAP: &str = "MOTION_E003";
const E_NOT_FINITE: &str = "MOTION_E004";
const E_AUDIO_UNREADABLE: &str = "MOTION_E005";
const E_LEFT_OUT: &str = "MOTION_E006";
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
const W_OVERLAP: &str = "MOTION_W011";
const W_READING: &str = "MOTION_W012";
const W_SAFE_AREA: &str = "MOTION_W013";
const W_CAPTION_ZONE: &str = "MOTION_W014";
const W_AUDIO_SILENT: &str = "MOTION_W015";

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
const ID_PAD: u32 = 3;
const ID_STROKE: u32 = 2;

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Source {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub props: Option<Value>,
    pub scale: f32,
    pub extensions: Extensions,
    pub renderer: Renderer,
    pub system_fonts: bool,
    pub delay_timeout: Duration,
    pub fps: Option<f64>,
    pub studio: Option<(String, EditDocument)>,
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
            system_fonts: false,
            delay_timeout: DriverOptions::default().delay_timeout,
            fps: None,
            studio: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Sampling {
    Count(u32),
    Every(f64),
    At(TimeList),
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct StripJob {
    pub source: Source,
    pub output: PathBuf,
    pub sampling: Sampling,
    pub columns: u32,
    pub frames: Option<TimeRange>,
    pub crop: Option<Crop>,
}

impl StripJob {
    pub fn new(entry: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Self {
            source: Source::new(entry),
            output: output.into(),
            sampling: Sampling::Count(DEFAULT_STRIP_COUNT),
            columns: 4,
            frames: None,
            crop: None,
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
    if let Some(crop) = job.crop {
        let (width, height) = (session.meta.width, session.meta.height);
        if crop.x.saturating_add(crop.width) > width || crop.y.saturating_add(crop.height) > height {
            return Err(Error::invalid(format!(
                "strip --crop {},{},{},{} does not fit in the {width}x{height} composition",
                crop.x, crop.y, crop.width, crop.height
            )));
        }
    }
    let frames = match &job.sampling {
        Sampling::At(list) => at_frames(&job.source, list, session.total(), session.fps())?,
        sampling => {
            let range = focus(&job.source, job.frames.as_ref(), session.total(), session.fps())?;
            strip_frames(sampling, range, session.fps())?
        }
    };
    let Some(&last) = frames.last() else {
        return Err(Error::engine("strip has no frame to show"));
    };
    let mut thumbnails = Vec::with_capacity(frames.len());
    for index in 0..=last {
        if frames.binary_search(&index).is_ok() {
            let image = session.capture(index)?.image;
            let image = match job.crop {
                Some(crop) => crop_frame(&image, crop_edges(crop), job.source.scale)?,
                None => image,
            };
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

fn focus(source: &Source, frames: Option<&TimeRange>, total: u32, fps: f64) -> Result<FrameRange, Error> {
    if total == 0 {
        return Err(Error::invalid("the composition has no frames to show"));
    }
    match frames {
        None => Ok(FrameRange { start: 0, end: total - 1 }),
        Some(range) => match range.span() {
            Some(span) => span.resolve(total, fps),
            None => Loader::open(source, None)?.resolve(|timeline| range.resolve(timeline)),
        },
    }
}

fn at_frames(source: &Source, list: &TimeList, total: u32, fps: f64) -> Result<Vec<u32>, Error> {
    let mut frames = if list.uses_scenes() {
        Loader::open(source, None)?.resolve(|timeline| list.resolve(timeline))?
    } else {
        list.resolve(&Timeline::new(fps, total, &[]))?
    };
    if frames.len() > MAX_STRIP_FRAMES as usize {
        return Err(Error::invalid(format!("strip --at takes at most {MAX_STRIP_FRAMES} times")));
    }
    frames.sort_unstable();
    frames.dedup();
    Ok(frames)
}

fn strip_frames(sampling: &Sampling, range: FrameRange, fps: f64) -> Result<Vec<u32>, Error> {
    let mut frames = match *sampling {
        Sampling::Count(count) => {
            if !(1..=MAX_STRIP_FRAMES).contains(&count) {
                return Err(Error::invalid(format!("strip --count takes 1 to {MAX_STRIP_FRAMES} frames, got {count}")));
            }
            spread(count, range.count()).into_iter().map(|offset| range.start + offset).collect()
        }
        Sampling::At(_) => return Err(Error::invalid("strip --at names its own frames")),
        Sampling::Every(seconds) => {
            if !(seconds.is_finite() && seconds > 0.0) {
                return Err(Error::invalid(format!("strip --every takes a positive time, got {seconds}")));
            }
            let step = seconds * fps;
            let mut frames = Vec::new();
            let mut at = f64::from(range.start);
            while at.round() <= f64::from(range.end) {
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
    pub region: Option<Crop>,
    pub suggested_color: Option<String>,
    pub snapshot: Option<PathBuf>,
    pub fix: Option<String>,
}

impl Finding {
    fn new(code: &'static str, severity: Severity, frames: Option<FrameRange>, message: String) -> Self {
        Self {
            code,
            severity,
            frames,
            node: None,
            message,
            region: None,
            suggested_color: None,
            snapshot: None,
            fix: None,
        }
    }

    fn with_node(mut self, node: impl Into<String>) -> Self {
        self.node = Some(node.into());
        self
    }

    fn with_region(mut self, region: Option<Crop>) -> Self {
        self.region = region;
        self
    }

    fn with_fix(mut self, fix: String) -> Self {
        self.fix = Some(fix);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Every {
    Frames(u32),
    Seconds(f64),
}

impl Every {
    fn step(self, fps: f64) -> u32 {
        match self {
            Self::Frames(frames) => frames.max(1),
            Self::Seconds(seconds) => (seconds * fps).round().max(1.0) as u32,
        }
    }
}

impl std::str::FromStr for Every {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let invalid =
            || format!("{text:?} is not a step: use a frame count such as 5, or a time such as 0.5s or 250ms");
        if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
            return text.parse::<u32>().ok().filter(|frames| *frames >= 1).map(Self::Frames).ok_or_else(invalid);
        }
        let (number, unit) = match text.strip_suffix("ms") {
            Some(number) => (number, 0.001),
            None => (text.strip_suffix('s').ok_or_else(invalid)?, 1.0),
        };
        number
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(|value| Self::Seconds(value * unit))
            .ok_or_else(invalid)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct CheckOptions {
    pub frames: Option<TimeRange>,
    pub every: Option<Every>,
    pub safe_area: bool,
    pub caption_zone: Option<f32>,
    pub snapshots: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CheckReport {
    pub composition: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: f64,
    pub checked: FrameRange,
    pub step: u32,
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
    check_with(source, &CheckOptions::default())
}

pub fn check_with(source: &Source, options: &CheckOptions) -> Result<CheckReport, Error> {
    let mut session = Session::open(source)?;
    let total = session.total();
    if total == 0 {
        return Err(Error::invalid("the composition has no frames to check"));
    }
    let fps = session.fps();
    let checked = focus(source, options.frames.as_ref(), total, fps)?;
    let step = options.every.map_or(1, |every| every.step(fps));
    let mut sampled: Vec<u32> = (checked.start..=checked.end).step_by(step as usize).collect();
    if sampled.last() != Some(&checked.end) {
        sampled.push(checked.end);
    }
    let zones = Zones { safe_area: options.safe_area, caption_zone: options.caption_zone };
    let mut ledger = Ledger::new(step, checked.end);
    let mut text = TextChecker::new(session.fonts.clone());
    let mut reading = Reading::default();
    let mut blank = Vec::with_capacity(sampled.len());
    let mut hashes = Vec::with_capacity(sampled.len());
    let mut blocks = Vec::with_capacity(sampled.len());
    let mut previous: Option<Frame> = None;
    let mut first_black = false;
    let mut grid = (GRID, GRID);
    let meta_width = session.meta.width as f32;
    for index in 0..=checked.end {
        if sampled.binary_search(&index).is_err() {
            session.skip(index)?;
            continue;
        }
        let captured = session.capture(index)?;
        let image = captured.image;
        if index == 0 {
            first_black = is_black(&image);
        }
        grid = grid_of(image.size());
        blank.push(is_blank(&image));
        hashes.push(*blake3::hash(image.data()).as_bytes());
        blocks.push(previous.as_ref().map_or([0.0; CELLS], |prior| block_changes(prior, &image)));
        if let Some(what) = not_finite(&captured.list) {
            let message = format!(
                "{what} in the display list holds a NaN or infinite value; a layout or an animation divided by zero"
            );
            ledger.note(index, Note::error(E_NOT_FINITE, message).detail(what.to_owned()));
        }
        let unit = meta_width / captured.list.size().width;
        let visible =
            check_text(captured.places, captured.list.size(), &image, &mut text, &mut ledger, index, zones, unit);
        overlap_findings(&visible, &mut ledger, index);
        reading.see(index, &visible);
        previous = Some(image);
    }
    let mut findings = ledger.findings;
    let last_sampled = sampled.last().copied().unwrap_or(checked.end);
    let held = (HELD_OVERLAP_SECONDS * fps).round().max(2.0) as u32;
    for finding in &mut findings {
        let Some(range) = finding.frames else {
            continue;
        };
        if finding.code == W_CLIPPED && range.end == last_sampled && last_sampled + 1 == total {
            finding.code = E_CLIPPED;
            finding.severity = Severity::Error;
        }
        if finding.code == W_OVERLAP && range.end > range.start && range.end - range.start + step >= held {
            finding.code = E_OVERLAP;
            finding.severity = Severity::Error;
            finding.message =
                format!("{} for {:.2}s", finding.message, f64::from(range.end - range.start + step) / fps);
        }
    }
    if first_black {
        findings.push(Finding::new(
            W_BLACK,
            Severity::Warning,
            Some(FrameRange { start: 0, end: 0 }),
            "the first frame is black, so a thumbnail or poster of it would be blank".to_owned(),
        ));
    }
    findings.extend(reading.findings(step, fps, checked, total));
    frame_spans(&blank, &hashes, &sampled, step, fps, &mut findings);
    let meta = session.meta.clone();
    let geometry = Geometry { width: meta.width, height: meta.height, columns: grid.0, rows: grid.1 };
    pops(&blocks, &hashes, &sampled, step, fps / f64::from(step), geometry, &mut findings);
    audio_findings(
        &session.stepper.audio_clips(),
        &session.stepper.assets(),
        f64::from(total) / fps,
        fps,
        &mut findings,
    );
    findings.extend(left_out_findings(|kind| session.stepper.views_left_out(kind)));
    drop(session);
    for finding in &mut findings {
        if finding.fix.is_none() {
            finding.fix = fix_for(finding);
        }
    }
    findings.sort_by_key(|finding| (finding.frames.map_or(0, |range| range.start), finding.code));
    if let Some(dir) = &options.snapshots {
        write_snapshots(source, dir, geometry, &mut findings)?;
    }
    Ok(CheckReport {
        composition: meta.id,
        width: meta.width,
        height: meta.height,
        frames: total,
        fps,
        checked,
        step,
        findings,
    })
}

fn frame_spans(blank: &[bool], hashes: &[[u8; 32]], frames: &[u32], step: u32, fps: f64, findings: &mut Vec<Finding>) {
    let per_sample = f64::from(step) / fps;
    let span = |start: usize, end: usize| FrameRange { start: frames[start], end: frames[end] };
    let min_blank = (BLANK_SECONDS / per_sample).round().max(1.0) as usize;
    for (start, end) in runs(blank) {
        let length = end - start + 1;
        if length >= min_blank {
            findings.push(Finding::new(
                W_BLANK,
                Severity::Warning,
                Some(span(start, end)),
                format!("nothing is drawn but the background for {:.1}s", length as f64 * per_sample),
            ));
        }
    }
    let same: Vec<bool> = (0..hashes.len())
        .map(|index| index > 0 && hashes[index] == hashes[index - 1] && !blank[index] && !blank[index - 1])
        .collect();
    let min_frozen = (FROZEN_SECONDS / per_sample).round().max(2.0) as usize;
    for (start, end) in runs(&same) {
        let first = start - 1;
        let length = end - first + 1;
        if length >= min_frozen {
            findings.push(Finding::new(
                W_FROZEN,
                Severity::Warning,
                Some(span(first, end)),
                format!("the picture does not change for {:.1}s", length as f64 * per_sample),
            ));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    width: u32,
    height: u32,
    columns: usize,
    rows: usize,
}

impl Geometry {
    fn cells(self, cells: &[usize]) -> Option<Crop> {
        let columns = cells.iter().map(|cell| cell % GRID);
        let rows = cells.iter().map(|cell| cell / GRID);
        let (left, right) = (columns.clone().min()?, columns.max()?);
        let (top, bottom) = (rows.clone().min()?, rows.max()?);
        let along = |size: u32, cell: usize, cells: usize| (size as usize * cell / cells) as u32;
        let x = along(self.width, left, self.columns).min(self.width.saturating_sub(1));
        let y = along(self.height, top, self.rows).min(self.height.saturating_sub(1));
        let x1 = along(self.width, right + 1, self.columns).clamp(x + 1, self.width.max(x + 1));
        let y1 = along(self.height, bottom + 1, self.rows).clamp(y + 1, self.height.max(y + 1));
        Some(Crop::new(x, y, x1 - x, y1 - y))
    }
}

fn pops(
    blocks: &[[f64; CELLS]],
    hashes: &[[u8; 32]],
    frames: &[u32],
    step: u32,
    samples_per_second: f64,
    geometry: Geometry,
    findings: &mut Vec<Finding>,
) {
    let radius = (samples_per_second / 2.0).round().max(2.0) as usize;
    let active = geometry.columns * geometry.rows;
    for index in 1..blocks.len().saturating_sub(1) {
        let changed: Vec<usize> = (0..CELLS).filter(|&cell| blocks[index][cell] >= CELL_FLOOR).collect();
        let full = changed.len() as f64 >= CUT_SHARE * active as f64;
        let before = frames[index - 1];
        let glitch = hashes[index - 1] == hashes[index + 1] && hashes[index] != hashes[index - 1];
        let frame = frames[index];
        let at = Some(FrameRange { start: frame, end: frame });
        if glitch {
            let region = geometry.cells(&changed).or(Some(Crop::new(0, 0, geometry.width, geometry.height)));
            let sides = if step > 1 { "the samples" } else { "the frames" };
            let message = format!(
                "frame {frame} differs from {sides} on both sides, which match each other: a one-frame glitch{}",
                crop_hint(region)
            );
            findings.push(Finding::new(W_POP, Severity::Warning, at, message).with_region(region));
            continue;
        }
        if full {
            continue;
        }
        let first = index.saturating_sub(radius).max(1);
        let last = (index + radius).min(blocks.len() - 1);
        let spiking: Vec<usize> = changed
            .iter()
            .copied()
            .filter(|&cell| {
                let change = blocks[index][cell];
                let beside = blocks[index - 1][cell].max(blocks[index + 1][cell]);
                let mut neighbours: Vec<f64> =
                    (first..=last).filter(|&other| other != index).map(|other| blocks[other][cell]).collect();
                neighbours.sort_by(f64::total_cmp);
                let median = neighbours.get(neighbours.len() / 2).copied().unwrap_or(0.0);
                change > POP_RATIO * beside && change > POP_RATIO * median
            })
            .collect();
        let Some(region) = geometry.cells(&spiking) else {
            continue;
        };
        let peak = spiking.iter().map(|&cell| blocks[index][cell]).fold(0.0, f64::max);
        let when = if step > 1 { format!("between frames {before} and {frame}") } else { "in one frame".to_owned() };
        let message = format!(
            "a {}x{} area changes {:.0}% {when} while the rest of the picture holds: a pop{}",
            region.width,
            region.height,
            peak * 100.0,
            crop_hint(Some(region))
        );
        findings.push(Finding::new(W_POP, Severity::Warning, at, message).with_region(Some(region)));
    }
}

fn crop_hint(region: Option<Crop>) -> String {
    region.map_or_else(String::new, |crop| {
        format!(" (look with --crop {},{},{},{})", crop.x, crop.y, crop.width, crop.height)
    })
}

fn grid_of(size: FrameSize) -> (usize, usize) {
    (GRID.min(size.width.max(1) as usize), GRID.min(size.height.max(1) as usize))
}

fn block_changes(previous: &Frame, current: &Frame) -> [f64; CELLS] {
    let FrameSize { width, height } = current.size();
    let mut sums = [0u64; CELLS];
    let mut counts = [0u64; CELLS];
    if previous.size() != current.size() || width == 0 || height == 0 {
        return [1.0; CELLS];
    }
    let (columns, rows) = grid_of(current.size());
    let (before, after) = (previous.data(), current.data());
    for row in 0..height {
        let band = (row as usize * rows) / height as usize * GRID;
        for column in 0..width {
            let cell = band + (column as usize * columns) / width as usize;
            let at = (row as usize * width as usize + column as usize) * 4;
            let delta: u64 = (0..4).map(|channel| u64::from(before[at + channel].abs_diff(after[at + channel]))).sum();
            sums[cell] += delta;
            counts[cell] += 4;
        }
    }
    std::array::from_fn(|cell| if counts[cell] == 0 { 0.0 } else { sums[cell] as f64 / (255.0 * counts[cell] as f64) })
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

fn audio_findings(clips: &[AudioClip], assets: &AssetResolver, duration: f64, fps: f64, findings: &mut Vec<Finding>) {
    let tolerance = 1.0 / fps;
    let mut latest: Option<f64> = None;
    let mut any_looped = false;
    for clip in clips {
        let unreadable = |error: Error| {
            Finding::new(
                E_AUDIO_UNREADABLE,
                Severity::Error,
                None,
                format!("the audio cannot be read, so the render would fail or drop it: {error}"),
            )
            .with_node(clip.src.clone())
        };
        let (path, info) =
            match resolve_media(&clip.src, assets, "an audio clip").and_then(|path| Ok((media_info(&path)?, path))) {
                Ok((info, path)) => (path, info),
                Err(error) => {
                    findings.push(unreadable(error));
                    continue;
                }
            };
        if !info.has_audio {
            if !clip.from_video {
                findings.push(unreadable(Error::invalid(format!("{} has no audio stream", path.display()))));
            }
            continue;
        }
        let source_end = clip.trim_end_s.unwrap_or(info.duration);
        let muted =
            clip.volume <= 0.0 || (!clip.envelope.is_empty() && clip.envelope.iter().all(|(_, gain)| *gain <= 0.0));
        if muted {
            findings.push(
                Finding::new(
                    W_AUDIO_SILENT,
                    Severity::Warning,
                    None,
                    "the clip's volume is 0 throughout, so it adds nothing".to_owned(),
                )
                .with_node(clip.src.clone()),
            );
        }
        match decode_mono(&path, SILENCE_RATE) {
            Ok(pcm) => {
                let rate = f64::from(pcm.sample_rate);
                let first = ((clip.trim_start_s * rate) as usize).min(pcm.samples.len());
                let last = ((source_end * rate).ceil() as usize).clamp(first, pcm.samples.len());
                let peak = pcm.samples[first..last].iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
                if peak < SILENT_PEAK && !muted {
                    findings.push(
                        Finding::new(
                            W_AUDIO_SILENT,
                            Severity::Warning,
                            None,
                            format!(
                                "the audio is silent from {:.2}s to {source_end:.2}s of its source, so the clip adds nothing",
                                clip.trim_start_s
                            ),
                        )
                        .with_node(clip.src.clone()),
                    );
                }
            }
            Err(error) => {
                findings.push(unreadable(error.into()));
                continue;
            }
        }
        if clip.looped {
            any_looped = true;
            continue;
        }
        let mut end = clip.start_s + (source_end - clip.trim_start_s).max(0.0) / playback_rate(clip);
        if let Some(sequence_end) = clip.end_s {
            end = end.min(sequence_end);
        }
        if end > duration + tolerance {
            let bounded = clip.end_s.is_some() || clip.trim_end_s.is_some();
            let (code, severity) =
                if bounded { (E_AUDIO_PAST_END, Severity::Error) } else { (W_AUDIO_CUT, Severity::Warning) };
            findings.push(
                Finding::new(
                    code,
                    severity,
                    None,
                    format!(
                        "the audio runs {:.2}s past the end of the video ({duration:.2}s), so the render cuts it",
                        end - duration
                    ),
                )
                .with_node(clip.src.clone())
                .with_fix(past_end_fix(clip, duration, end, fps)),
            );
        }
        latest = Some(latest.map_or(end, |value| value.max(end)));
    }
    if let Some(end) = latest
        && !any_looped
        && end < duration - tolerance
    {
        findings.push(
            Finding::new(
                W_AUDIO_SHORT,
                Severity::Warning,
                None,
                format!("the audio ends {:.2}s before the video ends ({duration:.2}s)", duration - end),
            )
            .with_fix(short_fix(end, fps)),
        );
    }
}

fn playback_rate(clip: &AudioClip) -> f64 {
    if clip.playback_rate.is_finite() && clip.playback_rate > 0.0 { clip.playback_rate } else { 1.0 }
}

fn past_end_fix(clip: &AudioClip, duration: f64, end: f64, fps: f64) -> String {
    if clip.start_s >= duration {
        return format!("move the clip to start before {duration:.2}s, or remove it");
    }
    let trim_end = clip.trim_start_s + (duration - clip.start_s).max(0.0) * playback_rate(clip);
    format!("set trimEnd={trim_end:.2} on the clip, or raise durationInFrames to {}", (end * fps).ceil() as u64)
}

fn short_fix(end: f64, fps: f64) -> String {
    format!(
        "add loop to the <Audio>, lengthen the audio, or lower durationInFrames to {}",
        ((end * fps).ceil() as u64).max(1)
    )
}

fn left_out_findings(views: impl Fn(&str) -> usize) -> Vec<Finding> {
    let mut native = 0;
    let mut findings = Vec::new();
    for (kind, count) in left_out(views) {
        let (node, fix) = match kind.as_str() {
            "unsupported style effects" => continue,
            // why: a native component's props arrive under the same view id, so its kinds count it more than once.
            "Component" | "ComponentProps" | "NativeProps" => {
                native = native.max(count);
                continue;
            }
            "GpuView" => (kind, "register a renderer for the gpuView, or draw it with a <Shader>"),
            _ => (kind, "hide the navigation header and draw its title as <Text> inside the screen"),
        };
        findings.push(left_out_finding(node, count, fix));
    }
    if native > 0 {
        let fix = "use supermotion's <Video> or <Img>, which are painted, in place of nsh's <WebView>, <Video> or a native component";
        findings.insert(0, left_out_finding("native view".to_owned(), native, fix));
    }
    findings
}

fn left_out_finding(node: String, count: u64, fix: &str) -> Finding {
    let message = format!(
        "{count} {node}{} not painted, so the video shows nothing there",
        if count == 1 { " is" } else { "s are" }
    );
    Finding::new(E_LEFT_OUT, Severity::Error, None, message).with_node(node).with_fix(fix.to_owned())
}

fn fix_for(finding: &Finding) -> Option<String> {
    let fix = match finding.code {
        E_CLIPPED | W_CLIPPED => {
            "shrink the fontSize, give the text a maxWidth so it wraps, or move it in from the edge"
        }
        E_AUDIO_PAST_END => "lower trimEnd, or end the clip's <Sequence> with the composition",
        E_OVERLAP => "move one text box, or fade one out before the other comes in",
        E_NOT_FINITE => "guard divisions by a zero width, height or range in layout math and interpolate() inputs",
        E_AUDIO_UNREADABLE => "point src at an audio file ffprobe reads, relative to the entry or under public/",
        W_BLACK => "draw the first scene's background or title on frame 0 so its thumbnail is not black",
        W_CONTRAST => {
            return Some(finding.suggested_color.as_ref().map_or_else(
                || format!("change the text or background color to reach {MIN_CONTRAST}:1"),
                |color| format!("set the text color to {color}"),
            ));
        }
        W_GLYPH => {
            "add a font that draws these characters with `supermotion fonts add` and registerFont, or replace them"
        }
        W_AUDIO_SILENT => "raise the volume, move trimStart onto the sound, or remove the clip",
        _ => return None,
    };
    Some(fix.to_owned())
}

struct Note {
    code: &'static str,
    severity: Severity,
    node: Option<String>,
    detail: String,
    message: String,
    region: Option<Edges>,
    fix: Option<String>,
}

impl Note {
    fn warning(code: &'static str, message: String) -> Self {
        Self { code, severity: Severity::Warning, node: None, detail: String::new(), message, region: None, fix: None }
    }

    fn error(code: &'static str, message: String) -> Self {
        Self { severity: Severity::Error, ..Self::warning(code, message) }
    }

    fn node(mut self, node: String) -> Self {
        self.node = Some(node);
        self
    }

    fn detail(mut self, detail: String) -> Self {
        self.detail = detail;
        self
    }

    fn region(mut self, region: Option<Edges>) -> Self {
        self.region = region;
        self
    }

    fn fix(mut self, fix: String) -> Self {
        self.fix = Some(fix);
        self
    }
}

struct Ledger {
    findings: Vec<Finding>,
    open: HashMap<(&'static str, Option<String>, String), usize>,
    step: u32,
    last: u32,
}

impl Ledger {
    fn new(step: u32, last: u32) -> Self {
        Self { findings: Vec::new(), open: HashMap::new(), step, last }
    }

    fn note(&mut self, frame: u32, note: Note) -> usize {
        let Note { code, severity, node, detail, message, region, fix } = note;
        let key = (code, node.clone(), detail);
        if let Some(&index) = self.open.get(&key) {
            let finding = &mut self.findings[index];
            if let Some(range) = finding.frames.as_mut()
                && (range.end + self.step).min(self.last) == frame
                && range.end < frame
            {
                range.end = frame;
                if let (Some(known), Some(more)) = (finding.region, region) {
                    finding.region = Some(edges_crop(crop_edges(known).union(more)));
                }
                return index;
            }
        }
        self.open.insert(key, self.findings.len());
        let mut finding = Finding::new(code, severity, Some(FrameRange { start: frame, end: frame }), message);
        finding.node = node;
        finding.region = region.map(edges_crop);
        finding.fix = fix;
        self.findings.push(finding);
        self.findings.len() - 1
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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Zones {
    safe_area: bool,
    caption_zone: Option<f32>,
}

struct Visible {
    text: String,
    node: Option<String>,
    opacity: f32,
    bounds: Option<Edges>,
}

impl Visible {
    fn node(&self) -> String {
        self.node.clone().unwrap_or_else(|| node_name(&self.text))
    }
}

fn check_text(
    places: Vec<TextPlace>,
    canvas: Size,
    image: &Frame,
    text: &mut TextChecker,
    ledger: &mut Ledger,
    frame: u32,
    zones: Zones,
    unit: f32,
) -> Vec<Visible> {
    let pixels = image.size();
    let scale = (pixels.width as f32 / canvas.width, pixels.height as f32 / canvas.height);
    let mut visible = Vec::new();
    for place in places {
        if place.opacity < VISIBLE_OPACITY || place.text.trim().is_empty() {
            continue;
        }
        let node = place.node();
        let frame_edges = Edges { left: 0.0, top: 0.0, right: canvas.width, bottom: canvas.height };
        let on_canvas = place.bounds.map(|bounds| place.clip.map_or(bounds, |clip| bounds.intersect(clip)));
        let in_frame = on_canvas.is_none_or(|edges| edges.intersect(frame_edges).area() > 0.0);
        let shown = on_canvas.map(|edges| edges.scaled(unit));
        let shown_ink = place
            .ink_bounds
            .map(|bounds| place.clip.map_or(bounds, |clip| bounds.intersect(clip)))
            .map(|edges| edges.scaled(unit));
        if in_frame {
            visible.push(Visible {
                text: place.text.clone(),
                node: place.node.clone(),
                opacity: place.opacity,
                bounds: shown_ink.or(shown),
            });
        }
        if place.size < SMALL_TEXT_SHARE * canvas.height {
            let message = format!(
                "text is {:.1}px, under {:.0}% of the {:.0}px frame height",
                place.size,
                SMALL_TEXT_SHARE * 100.0,
                canvas.height
            );
            let fix =
                format!("raise the fontSize to at least {:.0}px", (SMALL_TEXT_SHARE * canvas.height * unit).ceil());
            ledger.note(frame, Note::warning(W_SMALL, message).node(node.clone()).region(shown).fix(fix));
        }
        let missing = text.missing(&place.text);
        if !missing.is_empty() {
            let codes = missing
                .iter()
                .map(|character| format!("U+{:04X} ({character})", *character as u32))
                .collect::<Vec<_>>()
                .join(", ");
            let message = format!("no registered or bundled font draws {codes}");
            ledger.note(frame, Note::warning(W_GLYPH, message).node(node.clone()).detail(codes).region(shown));
        }
        let (Some(bounds), Some(visible_area)) = (place.bounds, on_canvas) else {
            continue;
        };
        let sides = clipped_sides(bounds, place.clip, canvas.width, canvas.height);
        if !sides.is_empty() {
            let detail = sides.iter().map(|(side, _)| *side).collect::<Vec<_>>().join(",");
            let described =
                sides.iter().map(|(side, by)| format!("{side} by {by:.0}px")).collect::<Vec<_>>().join(", ");
            let message = format!("text is clipped by the frame edge ({described})");
            ledger.note(frame, Note::warning(W_CLIPPED, message).node(node.clone()).detail(detail).region(shown));
        }
        if !in_frame {
            continue;
        }
        if zones.safe_area {
            let sides = unsafe_sides(visible_area, canvas.width, canvas.height);
            if !sides.is_empty() {
                let message = format!(
                    "text leaves the {:.0}% title-safe area on the {} side",
                    (1.0 - 2.0 * SAFE_MARGIN) * 100.0,
                    sides.join(", ")
                );
                let fix = format!(
                    "keep the text {:.0}px in from the {} edge",
                    (SAFE_MARGIN * canvas.width.min(canvas.height) * unit).ceil(),
                    sides.join(" and ")
                );
                ledger.note(
                    frame,
                    Note::warning(W_SAFE_AREA, message)
                        .node(node.clone())
                        .detail(sides.join(","))
                        .region(shown)
                        .fix(fix),
                );
            }
        }
        if let Some(zone) = zones.caption_zone
            && in_caption_zone(visible_area, canvas.height, zone)
        {
            let message = format!("text sits in the bottom {:.0}% kept clear for captions", zone * 100.0);
            let fix = format!(
                "move the text so its bottom edge sits above y={:.0}",
                (canvas.height * (1.0 - zone) * unit).floor()
            );
            ledger.note(frame, Note::warning(W_CAPTION_ZONE, message).node(node.clone()).region(shown).fix(fix));
        }
        if place.opacity >= OPAQUE_TEXT
            && let Some(color) = place.color
            && color.a == 255
            && let Some((ratio, background)) = contrast_over(image, visible_area, scale, color)
            && ratio < MIN_CONTRAST
        {
            let text_rgb = [color.r, color.g, color.b];
            let suggestion = suggest_color(text_rgb, background, MIN_CONTRAST).map(hex);
            let hint = suggestion.as_ref().map_or_else(String::new, |color| format!("; {color} passes"));
            let message = format!(
                "text contrast is {ratio:.1}:1 against its background {}, under {MIN_CONTRAST}:1{hint}",
                hex(background)
            );
            let index = ledger
                .note(frame, Note::warning(W_CONTRAST, message).node(node).detail("contrast".to_owned()).region(shown));
            if ledger.findings[index].suggested_color.is_none() {
                ledger.findings[index].suggested_color = suggestion;
            }
        }
    }
    visible
}

fn unsafe_sides(bounds: Edges, width: f32, height: f32) -> Vec<&'static str> {
    let (x, y) = (width * SAFE_MARGIN, height * SAFE_MARGIN);
    let mut sides = Vec::new();
    if bounds.left < x - EDGE_EPSILON {
        sides.push("left");
    }
    if bounds.right > width - x + EDGE_EPSILON {
        sides.push("right");
    }
    if bounds.top < y - EDGE_EPSILON {
        sides.push("top");
    }
    if bounds.bottom > height - y + EDGE_EPSILON {
        sides.push("bottom");
    }
    sides
}

fn in_caption_zone(bounds: Edges, height: f32, zone: f32) -> bool {
    bounds.bottom > height * (1.0 - zone) + EDGE_EPSILON && bounds.top < height && bounds.bottom > bounds.top
}

fn overlaps(visible: &[Visible]) -> Vec<(usize, usize, Edges)> {
    let mut found = Vec::new();
    for (first, a) in visible.iter().enumerate() {
        for (offset, b) in visible[first + 1..].iter().enumerate() {
            let (Some(ab), Some(bb)) = (a.bounds, b.bounds) else {
                continue;
            };
            if a.text == b.text || a.opacity < OVERLAP_OPACITY || b.opacity < OVERLAP_OPACITY {
                continue;
            }
            let shared = ab.intersect(bb);
            let smaller = ab.area().min(bb.area());
            if smaller > 0.0
                && shared.right - shared.left > OVERLAP_MIN_PX
                && shared.bottom - shared.top > OVERLAP_MIN_PX
                && shared.area() >= OVERLAP_SHARE * smaller
            {
                found.push((first, first + 1 + offset, shared));
            }
        }
    }
    found
}

fn overlap_findings(visible: &[Visible], ledger: &mut Ledger, frame: u32) {
    for (first, second, shared) in overlaps(visible) {
        let mut names = [visible[first].node(), visible[second].node()];
        names.sort();
        let message = format!("text {:?} overlaps text {:?}", names[0], names[1]);
        ledger.note(frame, Note::warning(W_OVERLAP, message).node(names.join(" / ")).region(Some(shared)));
    }
}

fn not_finite(list: &DisplayList) -> Option<&'static str> {
    let rect = |rect: &Rect| ![rect.x, rect.y, rect.width, rect.height].iter().all(|value| value.is_finite());
    list.items().iter().find_map(|item| match item {
        DisplayItem::Translate { x, y } => (!(x.is_finite() && y.is_finite())).then_some("a translate"),
        DisplayItem::Concat(matrix) => (!matrix.0.iter().all(|value| value.is_finite())).then_some("a transform"),
        DisplayItem::ClipRect(bounds) | DisplayItem::ClipRRect { rect: bounds, .. } => rect(bounds).then_some("a clip"),
        DisplayItem::FillRect { rect: bounds, .. }
        | DisplayItem::FillRRect { rect: bounds, .. }
        | DisplayItem::StrokeRRect { rect: bounds, .. } => rect(bounds).then_some("a box"),
        DisplayItem::BoxShadow(shadow) => rect(&shadow.rect).then_some("a shadow"),
        DisplayItem::Image(image) => rect(&image.rect).then_some("an image"),
        DisplayItem::Text(text) => {
            rect(&Rect::new(text.origin.x, text.origin.y, text.size.width, text.size.height)).then_some("a text box")
        }
        DisplayItem::SaveLayerAlpha { alpha } => (!alpha.is_finite()).then_some("an opacity"),
        _ => None,
    })
}

#[derive(Default)]
struct Reading {
    open: BTreeMap<String, Shown>,
    closed: Vec<(String, Shown)>,
}

#[derive(Clone)]
struct Shown {
    start: u32,
    end: u32,
    bounds: Option<Edges>,
    node: Option<String>,
}

impl Reading {
    fn see(&mut self, frame: u32, visible: &[Visible]) {
        let gone: Vec<String> =
            self.open.keys().filter(|text| !visible.iter().any(|seen| &seen.text == *text)).cloned().collect();
        for text in gone {
            if let Some(shown) = self.open.remove(&text) {
                self.closed.push((text, shown));
            }
        }
        for seen in visible {
            self.open.entry(seen.text.clone()).and_modify(|shown| shown.end = frame).or_insert(Shown {
                start: frame,
                end: frame,
                bounds: seen.bounds,
                node: seen.node.clone(),
            });
        }
    }

    fn findings(self, step: u32, fps: f64, checked: FrameRange, total: u32) -> Vec<Finding> {
        if total <= 1 {
            return Vec::new();
        }
        let (cut_start, cut_end) = (checked.start > 0, checked.end + 1 < total);
        let following = |frame: u32| (frame + step).min(checked.end + 1);
        let mut spans: Vec<(String, Shown, bool)> =
            self.closed.into_iter().map(|(text, shown)| (text, shown, false)).collect();
        spans.extend(self.open.into_iter().map(|(text, shown)| (text, shown, true)));
        let mut findings = Vec::new();
        for (text, shown, open) in &spans {
            let words = word_count(text);
            if words == 0 || (*open && cut_end) || (cut_start && shown.start == checked.start) {
                continue;
            }
            let continued = spans.iter().any(|(next, after, _)| {
                after.start == following(shown.end).min(checked.end)
                    && next != text
                    && (next.starts_with(text.as_str()) || skeleton(next) == skeleton(text))
            });
            if continued {
                continue;
            }
            let seconds = f64::from(following(shown.end) - shown.start) / fps;
            let floor = reading_floor(words);
            if seconds < floor {
                let message = format!(
                    "{words} word{} on screen for {seconds:.2}s; give {} at least {floor:.2}s to be read",
                    if words == 1 { " is" } else { "s are" },
                    if words == 1 { "it" } else { "them" }
                );
                findings.push(
                    Finding::new(
                        W_READING,
                        Severity::Warning,
                        Some(FrameRange { start: shown.start, end: shown.end }),
                        message,
                    )
                    .with_node(shown.node.clone().unwrap_or_else(|| node_name(text)))
                    .with_region(shown.bounds.map(edges_crop))
                    .with_fix(format!(
                        "keep it on screen for at least {} frames, or cut it to fewer words",
                        (floor * fps).ceil() as u64
                    )),
                );
            }
        }
        findings
    }
}

fn word_count(text: &str) -> usize {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphabetic)).count()
}

fn skeleton(text: &str) -> String {
    text.chars().filter(|character| !character.is_ascii_digit()).collect()
}

fn reading_floor(words: usize) -> f64 {
    if words <= 2 { SHORT_READ_SECONDS } else { 0.75 * (0.5 + 0.3 * words as f64) }
}

fn suggest_color(text: [u8; 3], background: [u8; 3], target: f64) -> Option<[u8; 3]> {
    let (hue, saturation, lightness) = to_hsl(text);
    let backdrop = luminance(background);
    let passes = |level: f64| contrast(luminance(from_hsl(hue, saturation, level)), backdrop) >= target;
    let lighter = luminance(text) >= backdrop;
    for towards in [if lighter { 1.0 } else { 0.0 }, if lighter { 0.0 } else { 1.0 }] {
        if !passes(towards) {
            continue;
        }
        let (mut failing, mut passing) = (lightness, towards);
        for _ in 0..32 {
            let middle = (failing + passing) / 2.0;
            if passes(middle) { passing = middle } else { failing = middle }
        }
        return Some(from_hsl(hue, saturation, passing));
    }
    None
}

fn to_hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = rgb.map(|channel| f64::from(channel) / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (high + low) / 2.0;
    let chroma = high - low;
    if chroma == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = chroma / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if high == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if high == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    (hue * 60.0, saturation, lightness)
}

fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let base = lightness - chroma / 2.0;
    [r, g, b].map(|channel| ((channel + base) * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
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

fn contrast_over(image: &Frame, area: Edges, scale: (f32, f32), text: Rgba) -> Option<(f64, [u8; 3])> {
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
    Some((contrast(luminance(text_rgb), luminance(dominant.rgb)), dominant.rgb))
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

    fn union(self, other: Edges) -> Edges {
        Edges {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn scaled(self, factor: f32) -> Edges {
        Edges {
            left: self.left * factor,
            top: self.top * factor,
            right: self.right * factor,
            bottom: self.bottom * factor,
        }
    }

    fn area(self) -> f32 {
        (self.right - self.left).max(0.0) * (self.bottom - self.top).max(0.0)
    }
}

fn crop_edges(crop: Crop) -> Edges {
    Edges {
        left: crop.x as f32,
        top: crop.y as f32,
        right: (crop.x + crop.width) as f32,
        bottom: (crop.y + crop.height) as f32,
    }
}

fn edges_crop(edges: Edges) -> Crop {
    let left = edges.left.max(0.0).floor();
    let top = edges.top.max(0.0).floor();
    let right = edges.right.max(left + 1.0).ceil();
    let bottom = edges.bottom.max(top + 1.0).ceil();
    Crop::new(left as u32, top as u32, (right - left) as u32, (bottom - top) as u32)
}

fn crop_frame(image: &Frame, area: Edges, ratio: f32) -> Result<Frame, Error> {
    let FrameSize { width, height } = image.size();
    let x0 = ((area.left * ratio).floor().max(0.0) as u32).min(width.saturating_sub(1));
    let y0 = ((area.top * ratio).floor().max(0.0) as u32).min(height.saturating_sub(1));
    let x1 = ((area.right * ratio).ceil().max(0.0) as u32).clamp(x0 + 1, width);
    let y1 = ((area.bottom * ratio).ceil().max(0.0) as u32).clamp(y0 + 1, height);
    Ok(nsh_media::crop(image, x0, y0, x1 - x0, y1 - y0)?)
}

#[derive(Clone, Copy)]
struct Pose {
    xf: Xf,
    clip: Option<Edges>,
    exact: bool,
    alpha: f32,
}

impl Pose {
    const ROOT: Pose = Pose { xf: Xf::IDENTITY, clip: None, exact: true, alpha: 1.0 };

    fn clip_to(&mut self, edges: Edges) {
        self.clip = Some(self.clip.map_or(edges, |clip| clip.intersect(edges)));
    }
}

struct TextPlace {
    text: String,
    node: Option<String>,
    color: Option<Rgba>,
    opacity: f32,
    size: f32,
    bounds: Option<Edges>,
    ink_bounds: Option<Edges>,
    clip: Option<Edges>,
}

impl TextPlace {
    fn node(&self) -> String {
        self.node.clone().unwrap_or_else(|| node_name(&self.text))
    }

    fn new(item: &TextItem, pose: Pose, node: Option<String>) -> Self {
        let color = text_color(item);
        let bounds = pose
            .exact
            .then(|| pose.xf.edges(Rect::new(item.origin.x, item.origin.y, item.size.width, item.size.height)));
        let ink_bounds = pose.exact.then(|| pose.xf.edges(text_ink_rect(item)));
        let font_size = text_font_size(item);
        Self {
            text: item.text.text.clone(),
            node,
            color,
            opacity: item.opacity * pose.alpha,
            size: font_size * pose.xf.vertical_scale(),
            bounds,
            ink_bounds,
            clip: pose.clip,
        }
    }
}

fn text_ink_rect(item: &TextItem) -> Rect {
    let fallback = Rect::new(item.origin.x, item.origin.y, item.size.width, item.size.height);
    let Some(layout) = item.layout.downcast::<SkiaTextLayout>() else {
        return fallback;
    };
    let lines = layout.lines();
    if lines.is_empty() {
        return fallback;
    }
    let scale = if item.scale > 0.0 { item.scale } else { 1.0 };
    let y_off = if item.center_y { ((item.size.height / scale - layout.text_height()).max(0.0)) * 0.5 } else { 0.0 };
    let x_off = if item.text.no_wrap {
        let factor = match (item.text.align, item.text.rtl) {
            (TextAlign::Center, _) => 0.5,
            (TextAlign::Right, _) | (TextAlign::Auto, true) => 1.0,
            _ => 0.0,
        };
        if factor > 0.0 {
            let max_line = lines.iter().map(|line| line.width.0).fold(0.0f32, f32::max);
            (item.size.width / scale - max_line).max(0.0) * factor
        } else {
            0.0
        }
    } else {
        0.0
    };
    let mut left = f32::INFINITY;
    let mut top = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for line in lines {
        left = left.min(line.x.0 + x_off);
        top = top.min(line.y.0 + y_off);
        right = right.max(line.x.0 + x_off + line.width.0);
        bottom = bottom.max(line.y.0 + y_off + line.height.0);
    }
    if !left.is_finite() || right <= left || bottom <= top {
        return fallback;
    }
    Rect::new(item.origin.x + left * scale, item.origin.y + top * scale, (right - left) * scale, (bottom - top) * scale)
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

fn text_places(list: &DisplayList, node: Option<&str>) -> Vec<TextPlace> {
    let mut places = Vec::new();
    placed(list, |item, pose| {
        if let DisplayItem::Text(text) = item {
            places.push(TextPlace::new(text, pose, node.map(str::to_owned)));
        }
    });
    places
}

fn placed(list: &DisplayList, mut visit: impl FnMut(&DisplayItem, Pose)) {
    let mut saved: Vec<Pose> = Vec::new();
    let mut pose = Pose::ROOT;
    for item in list.items() {
        match item {
            DisplayItem::SaveLayerAlpha { alpha } | DisplayItem::SaveLayerBlend { alpha, .. } => {
                saved.push(pose);
                pose.alpha *= alpha.clamp(0.0, 1.0);
            }
            DisplayItem::Save
            | DisplayItem::SaveLayerFilter { .. }
            | DisplayItem::SaveLayerShader { .. }
            | DisplayItem::BackdropFilter { .. } => saved.push(pose),
            DisplayItem::Restore | DisplayItem::RestoreLayer => pose = saved.pop().unwrap_or(pose),
            DisplayItem::Translate { x, y } => pose.xf = pose.xf.compose(Xf::translate(*x, *y)),
            DisplayItem::Concat(matrix) => match matrix.affine() {
                Some(affine) => pose.xf = pose.xf.compose(Xf::from_affine(affine)),
                None => pose.exact = false,
            },
            DisplayItem::ClipRect(rect) => pose.clip_to(pose.xf.edges(*rect)),
            DisplayItem::ClipRRect { rect, .. } => pose.clip_to(pose.xf.edges(*rect)),
            DisplayItem::ClipPath { .. } => pose.exact = false,
            other => visit(other, pose),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ElementId {
    pub number: usize,
    pub kind: &'static str,
    pub label: String,
    pub region: Crop,
}

pub(crate) fn element_boxes(list: &DisplayList) -> Vec<(&'static str, String, Edges)> {
    let mut boxes = Vec::new();
    placed(list, |item, pose| {
        let (kind, label, rect, opacity) = match item {
            DisplayItem::Text(text) => (
                "text",
                node_name(&text.text.text),
                Rect::new(text.origin.x, text.origin.y, text.size.width, text.size.height),
                text.opacity,
            ),
            DisplayItem::Image(image) => {
                let name = image.key.rsplit(['/', '\\']).next().unwrap_or(&image.key).to_owned();
                ("image", name, image.rect, image.opacity)
            }
            _ => return,
        };
        if !pose.exact || opacity * pose.alpha < VISIBLE_OPACITY || label.trim().is_empty() {
            return;
        }
        let bounds = pose.xf.edges(rect);
        let shown = pose.clip.map_or(bounds, |clip| bounds.intersect(clip));
        if shown.area() > 0.0 {
            boxes.push((kind, label, shown));
        }
    });
    boxes
}

pub fn overlay_ids(
    source: &Source,
    frame: u32,
    image: &Path,
    crop: Option<Crop>,
    ratio: f32,
) -> Result<Vec<ElementId>, Error> {
    if !is_png(image) {
        return Err(Error::invalid(format!("--ids draws on a .png still; got {}", image.display())));
    }
    let mut session = Session::open(source)?;
    let list = session.display_list(frame)?;
    let unit = session.meta.width as f32 / list.size().width;
    let view = crop.map_or(
        Edges { left: 0.0, top: 0.0, right: session.meta.width as f32, bottom: session.meta.height as f32 },
        crop_edges,
    );
    let bitmap = read_png(image)?;
    let mut canvas = Canvas { width: bitmap.width, height: bitmap.height, data: bitmap.rgba.to_vec() };
    let mut ids = Vec::new();
    for (kind, label, bounds) in element_boxes(&list) {
        let bounds = bounds.scaled(unit);
        let shown = bounds.intersect(view);
        if shown.area() <= 0.0 {
            continue;
        }
        let number = ids.len() + 1;
        let color = ID_COLORS[(number - 1) % ID_COLORS.len()];
        let to_pixels = |value: f32, origin: f32| ((value - origin) * ratio).round().max(0.0) as u32;
        let (x0, y0) = (to_pixels(shown.left, view.left), to_pixels(shown.top, view.top));
        let (x1, y1) = (to_pixels(shown.right, view.left).max(x0 + 1), to_pixels(shown.bottom, view.top).max(y0 + 1));
        canvas.outline(x0, y0, x1 - x0, y1 - y0, color);
        let tag = number.to_string();
        let tag_width = label_width(&tag, LABEL_SCALE) + 2 * ID_PAD;
        canvas.fill(x0, y0, tag_width, GLYPH_HEIGHT * LABEL_SCALE + 2 * ID_PAD, color);
        canvas.text(x0 + ID_PAD, y0 + ID_PAD, &tag, LABEL_SCALE, canvas.width, SHEET_BACKGROUND);
        ids.push(ElementId { number, kind, label, region: edges_crop(bounds) });
    }
    write_output(image, &canvas.into_frame()?)?;
    Ok(ids)
}

fn write_snapshots(source: &Source, dir: &Path, geometry: Geometry, findings: &mut [Finding]) -> Result<(), Error> {
    let mut wanted: Vec<(u32, usize)> = findings
        .iter()
        .enumerate()
        .filter_map(|(position, finding)| finding.frames.map(|range| (range.start, position)))
        .collect();
    let Some(&(last, _)) = wanted.iter().max() else {
        return Ok(());
    };
    wanted.sort_unstable();
    std::fs::create_dir_all(dir).map_err(|error| Error::io(format!("creating {}", dir.display()), error))?;
    let mut sharp = source.clone();
    sharp.scale = sharp.scale.max(1.0);
    let mut session = Session::open(&sharp)?;
    let whole = Edges { left: 0.0, top: 0.0, right: geometry.width as f32, bottom: geometry.height as f32 };
    let mut next = 0;
    for index in 0..=last {
        if wanted[next].0 != index {
            session.skip(index)?;
            continue;
        }
        let image = session.capture(index)?.image;
        let ratio = image.size().width as f32 / geometry.width as f32;
        while let Some(&(frame, position)) = wanted.get(next)
            && frame == index
        {
            let finding = &mut findings[position];
            let area = finding.region.map_or(whole, |crop| {
                let edges = crop_edges(crop);
                Edges {
                    left: edges.left - SNAPSHOT_PAD,
                    top: edges.top - SNAPSHOT_PAD,
                    right: edges.right + SNAPSHOT_PAD,
                    bottom: edges.bottom + SNAPSHOT_PAD,
                }
                .intersect(whole)
            });
            let path = dir.join(format!("finding-{:02}-{}.png", position + 1, finding.code));
            write_output(&path, &crop_frame(&image, area, ratio)?)?;
            finding.snapshot = Some(path);
            next += 1;
        }
    }
    Ok(())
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

struct Captured {
    image: Frame,
    list: DisplayList,
    places: Vec<TextPlace>,
}

struct StudioLayers {
    document: EditDocument,
    engine: SkiaTextEngine,
    images: ImageCache,
}

struct Session {
    stepper: Stepper,
    painter: FramePainter,
    fonts: Arc<FontRegistry>,
    meta: CompositionMeta,
    scale: f32,
    studio: Option<StudioLayers>,
}

impl Session {
    fn open(source: &Source) -> Result<Self, Error> {
        if !(source.scale.is_finite() && source.scale > 0.0) {
            return Err(Error::invalid(format!("scale must be positive, got {}", source.scale)));
        }
        let options =
            CompileOptions { extensions: source.extensions.clone(), fps: source.fps, ..CompileOptions::default() };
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
                system_fonts: source.system_fonts,
                decoders: DecoderKill::default(),
                gpu: Some(gpu.clone()),
                gpu_views: true,
                warnings: false,
                delay_timeout: source.delay_timeout,
                images: images.clone(),
            },
            || false,
        )?;
        let meta = stepper.meta().clone();
        let fonts = stepper.fonts();
        let painter = FramePainter::new(&stepper.assets(), fonts.clone(), gpu, images, source.renderer);
        let studio = match &source.studio {
            Some((id, document)) if id == &meta.id => {
                let root = studio_edits::project_root(&source.entry);
                studio_edits::check_images(document, &root)
                    .map_err(|message| Error::invalid(format!("the studio document of {id}: {message}")))?;
                Some(StudioLayers {
                    document: document.clone(),
                    engine: SkiaTextEngine::with_fonts(fonts.clone()).warnings(false),
                    images: ImageCache::new(root),
                })
            }
            Some((id, _)) => {
                return Err(Error::invalid(format!(
                    "the studio document belongs to composition {id:?}, but {} is checked",
                    meta.id
                )));
            }
            None => None,
        };
        Ok(Self { stepper, painter, fonts, meta, scale: source.scale, studio })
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

    fn display_list(&mut self, frame: u32) -> Result<DisplayList, Error> {
        if frame >= self.total() {
            return Err(Error::invalid(format!(
                "frame {frame} is outside the {} frames of {}",
                self.total(),
                self.meta.id
            )));
        }
        for index in 0..frame {
            self.skip(index)?;
        }
        let Some(stepped) = self.stepper.step(frame, true)? else {
            return Err(Error::engine(format!("frame {frame} was stepped without a display list")));
        };
        stepped
            .parts
            .into_iter()
            .next()
            .map(|(list, _)| list)
            .ok_or_else(|| Error::engine(format!("frame {frame} has no display list")))
    }

    fn overlay(&self, frame: u32, canvas: Size, places: &mut Vec<TextPlace>) -> Result<DisplayList, Error> {
        let mut overlay = DisplayList::new(canvas, self.scale, Rgba::TRANSPARENT);
        let Some(studio) = &self.studio else {
            return Ok(overlay);
        };
        studio_edits::overlay_each(
            &studio.document,
            frame,
            self.meta.width as f32,
            self.meta.height as f32,
            self.scale,
            &studio.engine,
            &studio.images,
            &[],
            |name, part| {
                places.extend(text_places(&part, Some(name)));
                for item in part.items() {
                    overlay.push(item.clone());
                }
            },
        )
        .map_err(Error::invalid)?;
        Ok(overlay)
    }

    fn capture(&mut self, index: u32) -> Result<Captured, Error> {
        let Some(stepped) = self.stepper.step(index, true)? else {
            return Err(Error::engine(format!("frame {index} was stepped without a display list")));
        };
        let Some((list, _)) = stepped.parts.first() else {
            return Err(Error::engine(format!("frame {index} has no display list")));
        };
        let mut places = text_places(list, None);
        let overlay = self.overlay(index, list.size(), &mut places)?;
        let stepped = if overlay.is_empty() { stepped } else { studio_edits::stepped_with(&stepped, &overlay) };
        let image = self.painter.paint(&stepped)?;
        let Some((list, _)) = stepped.parts.into_iter().next() else {
            return Err(Error::engine(format!("frame {index} has no display list")));
        };
        Ok(Captured { image, list, places })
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

    fn outline(&mut self, x: u32, y: u32, width: u32, height: u32, rgb: [u8; 3]) {
        let stroke = ID_STROKE.min(width).min(height);
        self.fill(x, y, width, stroke, rgb);
        self.fill(x, (y + height).saturating_sub(stroke), width, stroke, rgb);
        self.fill(x, y, stroke, height, rgb);
        self.fill((x + width).saturating_sub(stroke), y, stroke, height, rgb);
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
        let whole = |total: u32| FrameRange { start: 0, end: total - 1 };
        assert_eq!(strip_frames(&Sampling::Count(3), whole(11), 30.0).expect("frames"), vec![0, 5, 10]);
        assert_eq!(strip_frames(&Sampling::Count(1), whole(5), 30.0).expect("frames"), vec![0]);
    }

    #[test]
    fn timed_frames_start_at_zero_and_step_by_the_interval() {
        let whole = FrameRange { start: 0, end: 89 };
        assert_eq!(strip_frames(&Sampling::Every(1.0), whole, 30.0).expect("frames"), vec![0, 30, 60]);
        assert!(strip_frames(&Sampling::Every(0.0), whole, 30.0).is_err());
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
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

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

    fn shown(text: &str, opacity: f32, left: f32, top: f32, right: f32, bottom: f32) -> Visible {
        Visible { text: text.to_owned(), node: None, opacity, bounds: Some(Edges { left, top, right, bottom }) }
    }

    #[test]
    fn a_change_held_to_a_few_cells_is_a_pop_with_a_crop_and_a_full_frame_change_is_a_cut() {
        let geometry = Geometry { width: 800, height: 800, columns: GRID, rows: GRID };
        let quiet = [0.0; CELLS];
        let mut pop = [0.0; CELLS];
        pop[GRID + 1] = 0.5;
        pop[GRID + 2] = 0.4;
        let cut = [0.5; CELLS];
        let hashes: Vec<[u8; 32]> = (0..5u8).map(|index| [index; 32]).collect();
        let frames = [0, 1, 2, 3, 4];
        let mut findings = Vec::new();
        pops(&[quiet, quiet, pop, quiet, quiet], &hashes, &frames, 1, 30.0, geometry, &mut findings);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].code, W_POP);
        assert_eq!(findings[0].region, Some(Crop::new(100, 100, 200, 100)));
        assert!(findings[0].message.contains("--crop 100,100,200,100"), "{}", findings[0].message);
        findings.clear();
        pops(&[quiet, quiet, cut, quiet, quiet], &hashes, &frames, 1, 30.0, geometry, &mut findings);
        assert!(findings.is_empty(), "a hard cut is intended: {findings:?}");
    }

    #[test]
    fn a_frame_between_two_matching_frames_is_a_glitch() {
        let geometry = Geometry { width: 800, height: 800, columns: GRID, rows: GRID };
        let quiet = [0.0; CELLS];
        let cut = [0.5; CELLS];
        let hashes = [[1; 32], [1; 32], [2; 32], [1; 32], [1; 32]];
        let mut findings = Vec::new();
        pops(&[quiet, quiet, cut, cut, quiet], &hashes, &[0, 2, 4, 6, 8], 2, 15.0, geometry, &mut findings);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].frames, Some(FrameRange { start: 4, end: 4 }));
        assert!(findings[0].message.contains("glitch"));
        assert_eq!(findings[0].region, Some(Crop::new(0, 0, 800, 800)));
    }

    #[test]
    fn block_changes_measure_each_cell_of_an_eight_by_eight_grid() {
        let before = pixel_frame(16, 16, [0, 0, 0, 255], None);
        let after = pixel_frame(16, 16, [0, 0, 0, 255], Some((15, 15, [255, 255, 255, 255])));
        let cells = block_changes(&before, &after);
        assert!((cells[CELLS - 1] - 0.1875).abs() < 1e-9, "{}", cells[CELLS - 1]);
        assert!(cells[..CELLS - 1].iter().all(|change| *change == 0.0));
    }

    #[test]
    fn text_boxes_that_share_a_fifth_of_the_smaller_one_overlap() {
        let found = overlaps(&[
            shown("Title", 1.0, 0.0, 0.0, 100.0, 40.0),
            shown("Subtitle", 1.0, 50.0, 20.0, 150.0, 60.0),
            shown("Far", 1.0, 0.0, 100.0, 100.0, 140.0),
            shown("Title", 1.0, 0.0, 0.0, 100.0, 40.0),
            shown("Faded", 0.3, 0.0, 0.0, 100.0, 40.0),
        ]);
        let pairs: Vec<(usize, usize)> = found.iter().map(|(first, second, _)| (*first, *second)).collect();
        assert_eq!(pairs, vec![(0, 1), (1, 3)]);
        assert_eq!(found[0].2, Edges { left: 50.0, top: 20.0, right: 100.0, bottom: 40.0 });
    }

    #[test]
    fn a_held_overlap_is_noted_once_across_sampled_frames() {
        let mut ledger = Ledger::new(2, 4);
        let pair = [shown("A b", 1.0, 0.0, 0.0, 10.0, 10.0), shown("C d", 1.0, 5.0, 0.0, 15.0, 10.0)];
        for frame in [0, 2, 4] {
            overlap_findings(&pair, &mut ledger, frame);
        }
        assert_eq!(ledger.findings.len(), 1);
        assert_eq!(ledger.findings[0].frames, Some(FrameRange { start: 0, end: 4 }));
        assert_eq!(ledger.findings[0].code, W_OVERLAP);
        assert_eq!(ledger.findings[0].region, Some(Crop::new(5, 0, 5, 10)));
    }

    #[test]
    fn title_safe_and_caption_zones_are_measured_from_the_frame() {
        let edges = |left, top, right, bottom| Edges { left, top, right, bottom };
        assert_eq!(unsafe_sides(edges(2.0, 10.0, 50.0, 20.0), 100.0, 100.0), vec!["left"]);
        assert_eq!(unsafe_sides(edges(10.0, 10.0, 99.0, 99.0), 100.0, 100.0), vec!["right", "bottom"]);
        assert!(unsafe_sides(edges(5.0, 5.0, 95.0, 95.0), 100.0, 100.0).is_empty());
        assert!(in_caption_zone(edges(0.0, 70.0, 50.0, 85.0), 100.0, 0.2));
        assert!(!in_caption_zone(edges(0.0, 40.0, 50.0, 79.0), 100.0, 0.2));
    }

    #[test]
    fn a_nan_or_infinite_value_in_the_display_list_is_named() {
        let size = nsh_scene::display::Size { width: 10.0, height: 10.0 };
        let mut list = DisplayList::new(size, 1.0, Rgba::BLACK);
        list.push(DisplayItem::Translate { x: 1.0, y: 2.0 });
        assert_eq!(not_finite(&list), None);
        list.push(DisplayItem::FillRect {
            rect: Rect::new(0.0, f32::INFINITY, 1.0, 1.0),
            paint: nsh_scene::display::Paint::Solid(Rgba::BLACK),
        });
        assert_eq!(not_finite(&list), Some("a box"));
        let mut moved = DisplayList::new(size, 1.0, Rgba::BLACK);
        moved.push(DisplayItem::Translate { x: f32::NAN, y: 0.0 });
        assert_eq!(not_finite(&moved), Some("a translate"));
    }

    #[test]
    fn reading_time_grows_with_the_word_count() {
        assert_eq!(word_count("Ship faster in 2026 — now"), 4);
        assert_eq!(word_count("42 %"), 0);
        assert!((reading_floor(2) - 0.4).abs() < 1e-9);
        assert!((reading_floor(4) - 1.275).abs() < 1e-9);
    }

    #[test]
    fn text_shown_too_briefly_to_read_is_flagged_but_a_typewriter_is_not() {
        let whole = FrameRange { start: 0, end: 59 };
        let mut brief = Reading::default();
        for frame in 0..3 {
            brief.see(frame, &[shown("Hello brave new world", 1.0, 0.0, 0.0, 10.0, 10.0)]);
        }
        brief.see(3, &[]);
        let findings = brief.findings(1, 30.0, whole, 60);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].code, W_READING);
        assert_eq!(findings[0].frames, Some(FrameRange { start: 0, end: 2 }));
        let mut typed = Reading::default();
        typed.see(0, &[shown("Hel", 1.0, 0.0, 0.0, 10.0, 10.0)]);
        typed.see(1, &[shown("Hello", 1.0, 0.0, 0.0, 10.0, 10.0)]);
        for frame in 2..60 {
            typed.see(frame, &[shown("Hello world", 1.0, 0.0, 0.0, 10.0, 10.0)]);
        }
        assert!(typed.findings(1, 30.0, whole, 60).is_empty());
    }

    #[test]
    fn a_suggested_color_passes_and_keeps_the_hue_direction() {
        let white = [255, 255, 255];
        let grey = suggest_color([150, 150, 150], white, MIN_CONTRAST).expect("grey");
        assert!(contrast(luminance(grey), luminance(white)) >= MIN_CONTRAST);
        assert!(grey[0] < 150 && grey[0] == grey[1] && grey[1] == grey[2], "{grey:?}");
        let orange = suggest_color([255, 170, 0], white, MIN_CONTRAST).expect("orange");
        assert!(contrast(luminance(orange), luminance(white)) >= MIN_CONTRAST);
        assert!(orange[0] > orange[1] && orange[1] > orange[2], "{orange:?}");
        let lifted = suggest_color([40, 40, 40], [0, 0, 0], MIN_CONTRAST).expect("lifted");
        assert!(lifted[0] > 40, "{lifted:?}");
        assert_eq!(hex([255, 102, 0]), "#ff6600");
    }

    #[test]
    fn a_check_step_is_a_frame_count_or_a_time() {
        assert_eq!("5".parse::<Every>(), Ok(Every::Frames(5)));
        assert_eq!("0.5s".parse::<Every>(), Ok(Every::Seconds(0.5)));
        assert_eq!("250ms".parse::<Every>(), Ok(Every::Seconds(0.25)));
        assert!("0".parse::<Every>().is_err());
        assert!("soon".parse::<Every>().is_err());
        assert_eq!(Every::Seconds(0.5).step(30.0), 15);
    }

    #[test]
    fn sampling_stays_inside_a_focused_range() {
        let range = FrameRange { start: 10, end: 20 };
        assert_eq!(strip_frames(&Sampling::Count(3), range, 30.0).expect("count"), vec![10, 15, 20]);
        let range = FrameRange { start: 10, end: 25 };
        assert_eq!(strip_frames(&Sampling::Every(0.5), range, 10.0).expect("every"), vec![10, 15, 20, 25]);
    }

    fn tone_clip(start_s: f64, playback_rate: f64) -> AudioClip {
        AudioClip {
            src: "tone.wav".to_owned(),
            start_s,
            end_s: None,
            trim_start_s: 0.0,
            trim_end_s: Some(2.0),
            volume: 1.0,
            envelope: Vec::new(),
            looped: false,
            from_video: false,
            pan: 0.0,
            playback_rate,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        }
    }

    #[test]
    fn a_rate_that_is_not_positive_and_finite_plays_at_normal_speed() {
        for rate in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(playback_rate(&tone_clip(0.0, rate)), 1.0, "{rate}");
        }
        assert_eq!(playback_rate(&tone_clip(0.0, 2.0)), 2.0);
        assert_eq!(
            past_end_fix(&tone_clip(0.0, 0.0), 1.0, 2.0, 30.0),
            "set trimEnd=1.00 on the clip, or raise durationInFrames to 60"
        );
    }

    #[test]
    fn a_clip_that_starts_after_the_video_is_moved_rather_than_trimmed() {
        let fix = past_end_fix(&tone_clip(1.5, 1.0), 1.0, 3.5, 30.0);
        assert!(!fix.contains("trimEnd"), "{fix}");
        assert!(fix.contains("before 1.00s") && fix.contains("remove"), "{fix}");
        assert_eq!(short_fix(0.0, 30.0), "add loop to the <Audio>, lengthen the audio, or lower durationInFrames to 1");
    }

    #[test]
    fn a_native_component_and_its_props_are_one_unpainted_finding() {
        let findings = left_out_findings(|kind| match kind {
            "Component" | "ComponentProps" => 1,
            "GpuView" => 2,
            _ => 0,
        });
        let nodes: Vec<Option<&str>> = findings.iter().map(|finding| finding.node.as_deref()).collect();
        assert_eq!(nodes, [Some("native view"), Some("GpuView")]);
        assert!(findings[0].message.starts_with("1 native view is not painted"), "{}", findings[0].message);
        assert!(findings.iter().all(|finding| finding.code == E_LEFT_OUT));
    }

    #[test]
    fn unreadable_audio_is_an_error_instead_of_failing_the_check() {
        let dir = tempfile::tempdir().expect("temp dir");
        let assets = AssetResolver::new(dir.path(), &[]).expect("assets");
        let clip = AudioClip {
            src: "missing.wav".to_owned(),
            start_s: 0.0,
            end_s: None,
            trim_start_s: 0.0,
            trim_end_s: None,
            volume: 1.0,
            envelope: Vec::new(),
            looped: false,
            from_video: false,
            pan: 0.0,
            playback_rate: 1.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        };
        let mut findings = Vec::new();
        audio_findings(std::slice::from_ref(&clip), &assets, 1.0, 10.0, &mut findings);
        assert_eq!(findings.iter().map(|finding| finding.code).collect::<Vec<_>>(), vec![E_AUDIO_UNREADABLE]);
        let has_ffmpeg = std::process::Command::new(nsh_media::ffprobe_binary())
            .arg("-version")
            .output()
            .is_ok_and(|out| out.status.success());
        if !has_ffmpeg {
            return;
        }
        let rate = 8000u32;
        let samples = rate as usize;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + 2 * samples as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(2 * samples as u32).to_le_bytes());
        wav.extend(std::iter::repeat_n(0u8, 2 * samples));
        std::fs::write(dir.path().join("silence.wav"), wav).expect("wav");
        let silent = AudioClip { src: "silence.wav".to_owned(), ..clip };
        findings.clear();
        audio_findings(&[silent], &assets, 1.0, 10.0, &mut findings);
        assert_eq!(findings.iter().map(|finding| finding.code).collect::<Vec<_>>(), vec![W_AUDIO_SILENT]);
    }

    fn write_overlap_scene(dir: &Path) -> PathBuf {
        let entry = dir.join("overlap.tsx");
        std::fs::write(
            &entry,
            r##"import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 2, top: 20, fontSize: 24, color: "#ffffff" }}>Launch day</Text>
      <Text style={{ position: "absolute", left: 10, top: 26, fontSize: 24, color: "#ffffff" }}>Coming soon</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="overlap" width={200} height={100} fps={10} durationInFrames={8} component={Scene} />);
"##,
        )
        .expect("entry");
        entry
    }

    #[test]
    fn a_focused_check_flags_held_overlap_and_unsafe_text_and_writes_snapshots() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = write_overlap_scene(dir.path());
        let snapshots = dir.path().join("snaps");
        let options = CheckOptions {
            frames: Some("1..6".parse().expect("range")),
            every: Some(Every::Frames(1)),
            safe_area: true,
            snapshots: Some(snapshots.clone()),
            ..CheckOptions::default()
        };
        let report = check_with(&Source::new(&entry), &options).expect("check");
        assert_eq!(report.checked, FrameRange { start: 1, end: 6 });
        let codes: Vec<&str> = report.findings.iter().map(|finding| finding.code).collect();
        assert!(codes.contains(&E_OVERLAP), "{codes:?}");
        assert!(codes.contains(&W_SAFE_AREA), "{codes:?}");
        let overlap = report.findings.iter().find(|finding| finding.code == E_OVERLAP).expect("overlap");
        assert_eq!(overlap.severity, Severity::Error);
        assert_eq!(overlap.frames, Some(FrameRange { start: 1, end: 6 }));
        assert!(overlap.region.is_some());
        let snapshot = overlap.snapshot.as_ref().expect("snapshot");
        assert!(snapshot.is_file() && snapshot.starts_with(&snapshots), "{snapshot:?}");
        assert!(snapshot.file_name().expect("name").to_string_lossy().ends_with("-MOTION_E003.png"));
        let mut sharp = Source::new(&entry);
        sharp.scale = 1.0;
        let full = check_with(&sharp, &CheckOptions::default()).expect("full scale");
        let held = full.findings.iter().find(|finding| finding.code == E_OVERLAP).expect("overlap");
        let (a, b) = (held.region.expect("region"), overlap.region.expect("region"));
        let near = |x: u32, y: u32| x.abs_diff(y) <= 4;
        assert!(
            near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height),
            "{a:?} vs {b:?}"
        );
    }

    #[test]
    fn numbered_boxes_are_drawn_over_each_text() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = write_overlap_scene(dir.path());
        let still = dir.path().join("still.png");
        write_png(&still, &pixel_frame(200, 100, [0, 0, 0, 255], None)).expect("still");
        let ids = overlay_ids(&Source::new(&entry), 0, &still, None, 1.0).expect("ids");
        let labels: Vec<&str> = ids.iter().map(|id| id.label.as_str()).collect();
        assert_eq!(labels, vec!["Launch day", "Coming soon"]);
        assert!(ids.iter().all(|id| id.kind == "text"));
        let drawn = read_png(&still).expect("drawn");
        let first = ids[0].region;
        let at = (first.y as usize * 200 + first.x as usize) * 4;
        assert_eq!(&drawn.rgba[at..at + 3], &ID_COLORS[0]);
    }

    #[test]
    fn a_strip_at_given_times_crops_each_thumbnail() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = write_overlap_scene(dir.path());
        let output = dir.path().join("strip.png");
        let mut job = StripJob::new(&entry, &output);
        job.source.scale = 1.0;
        job.sampling = Sampling::At("0,end,0.1s".parse().expect("times"));
        job.columns = 3;
        job.crop = Some(Crop::new(0, 0, 60, 30));
        let summary = strip(&job).expect("strip");
        assert_eq!(summary.frames, vec![0, 1, 7]);
        assert_eq!((summary.width, summary.height), sheet_dimensions(3, 3, 60, 30));
    }

    #[test]
    fn a_still_has_no_reading_time() {
        let mut still = Reading::default();
        still.see(0, &[shown("A poster headline", 1.0, 0.0, 0.0, 10.0, 10.0)]);
        assert!(still.findings(1, 30.0, FrameRange { start: 0, end: 0 }, 1).is_empty());
    }

    #[test]
    fn a_frame_under_eight_pixels_wide_uses_one_cell_per_pixel_so_a_full_change_is_a_cut() {
        let size = FrameSize::new(4, 3);
        assert_eq!(grid_of(size), (4, 3));
        let before = Frame::filled(size, [0, 0, 0, 255]);
        let after = Frame::filled(size, [255, 255, 255, 255]);
        let cut = block_changes(&before, &after);
        let quiet = [0.0; CELLS];
        let geometry = Geometry { width: 4, height: 3, columns: 4, rows: 3 };
        let hashes: Vec<[u8; 32]> = (0..5u8).map(|index| [index; 32]).collect();
        let mut findings = Vec::new();
        pops(&[quiet, quiet, cut, quiet, quiet], &hashes, &[0, 1, 2, 3, 4], 1, 30.0, geometry, &mut findings);
        assert!(findings.is_empty(), "a change of every pixel is a cut: {findings:?}");
    }

    #[test]
    fn a_crop_around_cells_is_never_empty() {
        let geometry = Geometry { width: 4, height: 4, columns: GRID, rows: GRID };
        let crop = geometry.cells(&[0]).expect("a crop");
        assert!(crop.width >= 1 && crop.height >= 1, "{crop:?}");
        let corner = geometry.cells(&[CELLS - 1]).expect("a crop");
        assert!(corner.x + corner.width <= 4 && corner.y + corner.height <= 4, "{corner:?}");
    }

    #[test]
    fn a_pop_between_samples_is_not_called_one_frame() {
        let geometry = Geometry { width: 800, height: 800, columns: GRID, rows: GRID };
        let quiet = [0.0; CELLS];
        let mut pop = [0.0; CELLS];
        pop[GRID + 1] = 0.5;
        let hashes: Vec<[u8; 32]> = (0..5u8).map(|index| [index; 32]).collect();
        let mut findings = Vec::new();
        pops(&[quiet, quiet, pop, quiet, quiet], &hashes, &[0, 5, 10, 15, 20], 5, 6.0, geometry, &mut findings);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].message.contains("between frames 5 and 10"), "{}", findings[0].message);
        assert!(!findings[0].message.contains("in one frame"), "{}", findings[0].message);
    }

    fn sine_wav(path: &Path) {
        let rate = 8000u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + 2 * rate).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for value in [16u32.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec(), 1u16.to_le_bytes().to_vec()] {
            wav.extend_from_slice(&value);
        }
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(2 * rate).to_le_bytes());
        for index in 0..rate {
            let phase = 2.0 * std::f64::consts::PI * 440.0 * f64::from(index) / f64::from(rate);
            wav.extend_from_slice(&((phase.sin() * 8000.0) as i16).to_le_bytes());
        }
        std::fs::write(path, wav).expect("wav");
    }

    #[test]
    fn a_clip_at_zero_volume_is_silent_audio() {
        let has_ffmpeg = std::process::Command::new(nsh_media::ffprobe_binary())
            .arg("-version")
            .output()
            .is_ok_and(|out| out.status.success());
        if !has_ffmpeg {
            return;
        }
        let dir = tempfile::tempdir().expect("temp dir");
        sine_wav(&dir.path().join("tone.wav"));
        let assets = AssetResolver::new(dir.path(), &[]).expect("assets");
        let clip = AudioClip {
            src: "tone.wav".to_owned(),
            start_s: 0.0,
            end_s: None,
            trim_start_s: 0.0,
            trim_end_s: None,
            volume: 0.0,
            envelope: Vec::new(),
            looped: false,
            from_video: false,
            pan: 0.0,
            playback_rate: 1.0,
            pitch_semitones: 0.0,
            lowpass_hz: None,
            highpass_hz: None,
        };
        let mut findings = Vec::new();
        audio_findings(std::slice::from_ref(&clip), &assets, 1.0, 10.0, &mut findings);
        assert_eq!(findings.iter().map(|finding| finding.code).collect::<Vec<_>>(), vec![W_AUDIO_SILENT]);
        let audible = AudioClip { volume: 1.0, ..clip };
        findings.clear();
        audio_findings(&[audible], &assets, 1.0, 10.0, &mut findings);
        assert!(findings.is_empty(), "{findings:?}");
    }

    fn write_scene(dir: &Path, name: &str, body: &str) -> PathBuf {
        let entry = dir.join(name);
        std::fs::write(
            &entry,
            format!(
                r##"import {{ mount, Text }} from "nsh";
import {{ AbsoluteFill, Composition }} from "supermotion";

function Scene() {{
  return (
    <AbsoluteFill style={{{{ backgroundColor: "#000000" }}}}>
      {body}
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="scene" width={{200}} height={{100}} fps={{10}} durationInFrames={{8}} component={{Scene}} />);
"##
            ),
        )
        .expect("entry");
        entry
    }

    #[test]
    fn faded_text_is_neither_checked_nor_boxed() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = write_scene(
            dir.path(),
            "faded.tsx",
            r##"<Text style={{ position: "absolute", left: 20, top: 20, fontSize: 24, color: "#ffffff" }}>Launch day</Text>
      <Text style={{ position: "absolute", left: 28, top: 26, fontSize: 24, color: "#ffffff", opacity: 0.02 }}>Coming soon</Text>"##,
        );
        let report = check(&Source::new(&entry)).expect("check");
        let codes: Vec<&str> = report.findings.iter().map(|finding| finding.code).collect();
        assert!(!codes.contains(&E_OVERLAP) && !codes.contains(&W_OVERLAP), "{:?}", report.findings);
        let list = Session::open(&Source::new(&entry)).expect("session").display_list(0).expect("list");
        let labels: Vec<String> = element_boxes(&list).into_iter().map(|(_, label, _)| label).collect();
        assert_eq!(labels, vec!["Launch day".to_owned()]);
    }

    #[test]
    fn text_entirely_off_the_frame_is_not_visible() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = write_scene(
            dir.path(),
            "offscreen.tsx",
            r##"<Text style={{ position: "absolute", left: 20, top: 30, fontSize: 24, color: "#ffffff" }}>On screen</Text>
      <Text style={{ position: "absolute", left: -1000, top: 30, fontSize: 24, color: "#ffffff" }}>Waiting in the wings</Text>"##,
        );
        let options = CheckOptions { safe_area: true, caption_zone: Some(0.2), ..CheckOptions::default() };
        let report = check_with(&Source::new(&entry), &options).expect("check");
        let offscreen: Vec<&Finding> = report
            .findings
            .iter()
            .filter(|finding| finding.node.as_deref().is_some_and(|node| node.contains("Waiting")))
            .filter(|finding| finding.code != W_CLIPPED && finding.code != E_CLIPPED)
            .collect();
        assert!(offscreen.is_empty(), "{offscreen:?}");
    }

    #[test]
    fn a_sparse_check_keeps_the_last_frame_and_needs_two_samples_to_hold_an_overlap() {
        let dir = tempfile::tempdir().expect("temp dir");
        let clipped = write_scene(
            dir.path(),
            "clipped.tsx",
            r##"<Text style={{ position: "absolute", left: -20, top: 30, fontSize: 24, color: "#ffffff" }}>Cut off</Text>"##,
        );
        let every = CheckOptions { every: Some(Every::Frames(3)), ..CheckOptions::default() };
        let report = check_with(&Source::new(&clipped), &every).expect("check");
        assert_eq!(report.checked, FrameRange { start: 0, end: 7 });
        let edge: Vec<&Finding> =
            report.findings.iter().filter(|finding| finding.node.as_deref() == Some("Cut off")).collect();
        assert_eq!(edge.len(), 1, "{edge:?}");
        assert_eq!(edge[0].code, E_CLIPPED);
        assert_eq!(edge[0].frames, Some(FrameRange { start: 0, end: 7 }));
        let overlap = write_overlap_scene(dir.path());
        let one = CheckOptions {
            frames: Some("3..3".parse().expect("range")),
            every: Some(Every::Frames(5)),
            ..CheckOptions::default()
        };
        let report = check_with(&Source::new(&overlap), &one).expect("check");
        let codes: Vec<&str> = report.findings.iter().map(|finding| finding.code).collect();
        assert!(codes.contains(&W_OVERLAP) && !codes.contains(&E_OVERLAP), "{codes:?}");
    }

    #[test]
    fn a_strip_crop_outside_the_composition_is_an_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = write_overlap_scene(dir.path());
        let mut job = StripJob::new(&entry, dir.path().join("strip.png"));
        job.crop = Some(Crop::new(150, 0, 100, 50));
        let error = strip(&job).expect_err("the crop leaves the frame");
        assert!(error.to_string().contains("150,0,100,50"), "{error}");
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

    #[test]
    fn a_subpixel_hinting_sliver_between_adjacent_code_tokens_is_not_an_overlap() {
        let visible = vec![
            Visible {
                text: "98".to_owned(),
                node: None,
                bounds: Some(Edges { left: 100.0, top: 40.0, right: 107.9, bottom: 50.0 }),
                opacity: 1.0,
            },
            Visible {
                text: "]".to_owned(),
                node: None,
                bounds: Some(Edges { left: 107.0, top: 40.0, right: 110.45, bottom: 50.0 }),
                opacity: 1.0,
            },
        ];
        assert!(overlaps(&visible).is_empty(), "a 0.9px hinting sliver on a 1-char token is not a text collision");
    }
}
