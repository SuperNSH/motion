use std::fmt;

use nsh_media::DecoderKill;
use nsh_render::{Gpu, ImageStore};

use crate::{
    AudioClip, CompositionMeta, DriverOptions, Error, FrameRange,
    bundle::{CompileOptions, compile_with},
    driver::TrackMeta,
    render::{FrameBound, FrameSpan, StepSetup, Stepper},
    review::Source,
};

pub const GRAMMAR: &str = "a frame (120), a time (3.2s, 500ms, 1:05.5), a percent (50%), start, end, a scene (Intro, #2, Intro[1]) or a scene offset (Intro@1.2s, Intro@50%, Intro@end)";

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub index: usize,
    pub name: Option<String>,
    pub start: u32,
    pub end: u32,
    pub depth: u32,
}

impl Scene {
    pub fn last(&self) -> u32 {
        self.end - 1
    }

    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| format!("#{}", self.index))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub fps: f64,
    pub frames: u32,
    pub scenes: Vec<Scene>,
}

impl Timeline {
    pub fn new(fps: f64, frames: u32, tracks: &[TrackMeta]) -> Self {
        let mut sequences: Vec<&TrackMeta> = tracks.iter().filter(|track| track.kind == "sequence").collect();
        sequences.sort_by(|a, b| a.from.total_cmp(&b.from).then(a.depth.cmp(&b.depth)));
        let scenes = sequences
            .into_iter()
            .filter_map(|track| {
                let start = track.from.max(0.0).round() as u32;
                let end = track.end.map_or(frames, |end| (end.max(0.0).round() as u32).min(frames));
                (start < end).then_some((track, start, end))
            })
            .enumerate()
            .map(|(position, (track, start, end))| Scene {
                index: position + 1,
                name: track.name.clone(),
                start,
                end,
                depth: track.depth,
            })
            .collect();
        Self { fps, frames, scenes }
    }

    fn last(&self) -> u32 {
        self.frames.saturating_sub(1)
    }

    fn scene(&self, reference: &SceneRef) -> Result<&Scene, Error> {
        let found = match reference {
            SceneRef::Index(index) => self.scenes.get(index.wrapping_sub(1)),
            SceneRef::Name(name, occurrence) => {
                self.scenes.iter().filter(|scene| scene.name.as_deref() == Some(name.as_str())).nth(*occurrence)
            }
        };
        found.ok_or_else(|| {
            let known: Vec<String> =
                self.scenes.iter().map(|scene| format!("#{} {}", scene.index, scene.label())).collect();
            let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
            Error::invalid(format!("no scene {reference} in the composition; its <Sequence> scenes are {known}"))
        })
    }

    fn frame_at(&self, offset: Offset) -> Result<u32, Error> {
        let frame = match offset {
            Offset::Frame(frame) => frame,
            Offset::Seconds(seconds) => seconds_to_frame(seconds, self.fps)?,
            Offset::Percent(percent) => percent_of(percent, self.last()),
            Offset::Start => 0,
            Offset::End => self.last(),
        };
        if frame >= self.frames {
            return Err(Error::invalid(format!("frame {frame} is past the composition's {} frames", self.frames)));
        }
        Ok(frame)
    }
}

fn seconds_to_frame(seconds: f64, fps: f64) -> Result<u32, Error> {
    let frame = (seconds * fps).round();
    if frame > f64::from(u32::MAX) {
        return Err(Error::invalid(format!("{seconds}s is past the end of any composition")));
    }
    Ok(frame as u32)
}

fn percent_of(percent: f64, last: u32) -> u32 {
    (percent / 100.0 * f64::from(last)).round() as u32
}

#[derive(Clone, Debug, PartialEq)]
pub enum SceneRef {
    Name(String, usize),
    Index(usize),
}

impl fmt::Display for SceneRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Index(index) => write!(formatter, "#{index}"),
            Self::Name(name, 0) => write!(formatter, "{name:?}"),
            Self::Name(name, occurrence) => write!(formatter, "{name:?}[{occurrence}]"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offset {
    Frame(u32),
    Seconds(f64),
    Percent(f64),
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimePoint {
    At(Offset),
    Scene(SceneRef, Option<Offset>),
}

impl TimePoint {
    pub fn resolve(&self, timeline: &Timeline) -> Result<u32, Error> {
        match self {
            Self::At(offset) => timeline.frame_at(*offset),
            Self::Scene(reference, offset) => {
                let scene = timeline.scene(reference)?;
                let frame = match offset.unwrap_or(Offset::Start) {
                    Offset::Frame(frame) => scene.start.saturating_add(frame),
                    Offset::Seconds(seconds) => scene.start.saturating_add(seconds_to_frame(seconds, timeline.fps)?),
                    Offset::Percent(percent) => scene.start + percent_of(percent, scene.last() - scene.start),
                    Offset::Start => scene.start,
                    Offset::End => scene.last(),
                };
                if frame >= scene.end {
                    return Err(Error::invalid(format!(
                        "frame {frame} is past the end of scene {reference}, frames {}-{}",
                        scene.start,
                        scene.last()
                    )));
                }
                Ok(frame)
            }
        }
    }

    fn uses_scenes(&self) -> bool {
        matches!(self, Self::Scene(..))
    }

    fn bound(&self) -> Option<FrameBound> {
        match self {
            Self::At(Offset::Frame(frame)) => Some(FrameBound::Frame(*frame)),
            Self::At(Offset::Seconds(seconds)) => Some(FrameBound::Seconds(*seconds)),
            Self::At(Offset::Percent(percent)) => Some(FrameBound::Percent(*percent)),
            Self::At(Offset::Start) => Some(FrameBound::Frame(0)),
            Self::At(Offset::End) => Some(FrameBound::End),
            Self::Scene(..) => None,
        }
    }
}

impl std::str::FromStr for TimePoint {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if let Some(offset) = parse_offset(text) {
            return Ok(Self::At(offset));
        }
        let (scene, offset) = match text.split_once('@') {
            Some((scene, offset)) => {
                let parsed = parse_offset(offset.trim())
                    .ok_or_else(|| format!("{offset:?} in {text:?} is not a scene offset like 1.2s, 50%, 12 or end"))?;
                (scene.trim(), Some(parsed))
            }
            None => (text, None),
        };
        if looks_numeric(scene) {
            return Err(format!("{text:?} is not a valid frame or time: use {GRAMMAR}"));
        }
        Ok(Self::Scene(parse_scene(scene).ok_or_else(|| format!("{text:?} is not {GRAMMAR}"))?, offset))
    }
}

fn looks_numeric(text: &str) -> bool {
    let stem = ["ms", "s", "%"].iter().find_map(|unit| text.strip_suffix(unit)).unwrap_or(text);
    text.starts_with(|character: char| character.is_ascii_digit() || matches!(character, '-' | '+' | '.'))
        || stem.parse::<f64>().is_ok()
}

fn parse_offset(text: &str) -> Option<Offset> {
    match text {
        "start" => return Some(Offset::Start),
        "end" => return Some(Offset::End),
        _ => {}
    }
    if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
        return text.parse().ok().map(Offset::Frame);
    }
    let seconds = if let Some(number) = text.strip_suffix("ms") {
        decimal(number).map(|value| value / 1000.0)
    } else if let Some(number) = text.strip_suffix('s') {
        decimal(number)
    } else if let Some(number) = text.strip_suffix('%') {
        return decimal(number).filter(|percent| *percent <= 100.0).map(Offset::Percent);
    } else if text.contains(':') {
        clock(text)
    } else {
        None
    };
    seconds.map(Offset::Seconds)
}

fn decimal(text: &str) -> Option<f64> {
    let valid = !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
        && text.bytes().filter(|&byte| byte == b'.').count() <= 1;
    valid.then(|| text.parse::<f64>().ok()).flatten().filter(|value| value.is_finite())
}

fn clock(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split(':').collect();
    let (seconds, whole) = parts.split_last()?;
    if whole.is_empty() || whole.len() > 2 {
        return None;
    }
    let seconds = decimal(seconds).filter(|value| *value < 60.0)?;
    let mut total = 0.0;
    for (position, part) in whole.iter().enumerate() {
        let value: u32 = part.parse().ok().filter(|_| part.bytes().all(|byte| byte.is_ascii_digit()))?;
        if position > 0 && value >= 60 {
            return None;
        }
        total = total * 60.0 + f64::from(value);
    }
    Some(total * 60.0 + seconds)
}

fn parse_scene(text: &str) -> Option<SceneRef> {
    if let Some(number) = text.strip_prefix('#') {
        return number.parse::<usize>().ok().filter(|index| *index >= 1).map(SceneRef::Index);
    }
    let (name, occurrence) = match text.strip_suffix(']').and_then(|rest| rest.rsplit_once('[')) {
        Some((name, occurrence)) => (name.trim(), occurrence.trim().parse::<usize>().ok()?),
        None => (text, 0),
    };
    let reserved = |character: char| matches!(character, '@' | ',' | '[' | ']' | '#' | '%');
    if name.is_empty() || name.contains("..") || name.chars().any(reserved) {
        return None;
    }
    Some(SceneRef::Name(name.to_owned(), occurrence))
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimeRange {
    Span(Option<TimePoint>, Option<TimePoint>),
    Only(TimePoint),
}

impl TimeRange {
    pub fn resolve(&self, timeline: &Timeline) -> Result<FrameRange, Error> {
        let (start, end) = match self {
            Self::Only(TimePoint::Scene(reference, None)) => {
                let scene = timeline.scene(reference)?;
                (scene.start, scene.last())
            }
            Self::Only(point) => {
                let frame = point.resolve(timeline)?;
                (frame, frame)
            }
            Self::Span(start, end) => {
                let start = start.as_ref().map_or(Ok(0), |point| point.resolve(timeline))?;
                let end = match end {
                    None => timeline.last(),
                    Some(TimePoint::Scene(reference, None)) => timeline.scene(reference)?.last(),
                    Some(point) => point.resolve(timeline)?,
                };
                (start, end)
            }
        };
        if timeline.frames == 0 {
            return Err(Error::invalid("the composition has no frames"));
        }
        FrameRange::new(start, end)
    }

    pub fn uses_scenes(&self) -> bool {
        match self {
            Self::Only(point) => point.uses_scenes(),
            Self::Span(start, end) => start.iter().chain(end).any(TimePoint::uses_scenes),
        }
    }

    pub fn span(&self) -> Option<FrameSpan> {
        let bound = |point: &Option<TimePoint>| match point {
            None => Some(None),
            Some(point) => point.bound().map(Some),
        };
        match self {
            Self::Only(point) => {
                let bound = point.bound()?;
                Some(FrameSpan { start: Some(bound), end: Some(bound) })
            }
            Self::Span(start, end) => Some(FrameSpan { start: bound(start)?, end: bound(end)? }),
        }
    }
}

impl std::str::FromStr for TimeRange {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err(format!("an empty range is not {GRAMMAR}"));
        }
        let point = |part: &str| -> Result<Option<TimePoint>, String> {
            let part = part.trim();
            if part.is_empty() { Ok(None) } else { part.parse().map(Some) }
        };
        if let Some((start, end)) = text.split_once("..") {
            let range = Self::Span(point(start)?, point(end)?);
            if let Self::Span(Some(TimePoint::At(Offset::Frame(first))), Some(TimePoint::At(Offset::Frame(last)))) =
                &range
                && last < first
            {
                return Err(format!("{text:?} ends before it starts"));
            }
            return Ok(range);
        }
        if let Some((start, end)) = text.split_once('-')
            && let (Ok(first), Ok(last)) = (start.trim().parse::<u32>(), end.trim().parse::<u32>())
        {
            if last < first {
                return Err(format!("{text:?} ends before it starts"));
            }
            return Ok(Self::Span(Some(TimePoint::At(Offset::Frame(first))), Some(TimePoint::At(Offset::Frame(last)))));
        }
        Ok(Self::Only(text.parse()?))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeList(pub Vec<TimePoint>);

impl TimeList {
    pub fn resolve(&self, timeline: &Timeline) -> Result<Vec<u32>, Error> {
        self.0.iter().map(|point| point.resolve(timeline)).collect()
    }

    pub fn uses_scenes(&self) -> bool {
        self.0.iter().any(TimePoint::uses_scenes)
    }
}

impl std::str::FromStr for TimeList {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let points = text.split(',').map(str::parse).collect::<Result<Vec<TimePoint>, String>>()?;
        Ok(Self(points))
    }
}

pub struct Loaded {
    pub meta: CompositionMeta,
    pub timeline: Timeline,
    pub tracks: Vec<TrackMeta>,
    pub audio: Vec<AudioClip>,
}

pub struct Loader {
    stepper: Stepper,
    stepped: u32,
}

impl Loader {
    pub fn open(source: &Source, fps: Option<f64>) -> Result<Self, Error> {
        let options =
            CompileOptions { extensions: source.extensions.clone(), studio: true, fps, ..CompileOptions::default() };
        let bundle = compile_with(&source.entry, &options)?;
        let stepper = Stepper::start(
            &bundle,
            StepSetup {
                scale: 1.0,
                props: source.props.as_ref(),
                composition: source.composition.as_deref(),
                motion_blur: None,
                system_fonts: false,
                decoders: DecoderKill::default(),
                gpu: Some(Gpu::lazy()),
                gpu_views: false,
                warnings: false,
                delay_timeout: DriverOptions::default().delay_timeout,
                images: ImageStore::default(),
            },
            || false,
        )?;
        let mut loader = Self { stepper, stepped: 0 };
        loader.step_to(1)?;
        Ok(loader)
    }

    fn step_to(&mut self, frames: u32) -> Result<(), Error> {
        let frames = frames.min(self.stepper.meta().duration_in_frames);
        while self.stepped < frames {
            self.stepper.step(self.stepped, false)?;
            self.stepped += 1;
        }
        Ok(())
    }

    pub fn step_all(&mut self) -> Result<(), Error> {
        self.step_to(u32::MAX)
    }

    pub fn loaded(&self) -> Loaded {
        let meta = self.stepper.meta().clone();
        let tracks = self.stepper.studio().tracks;
        let timeline = Timeline::new(meta.fps, meta.duration_in_frames, &tracks);
        Loaded { meta, timeline, tracks, audio: self.stepper.audio_clips() }
    }

    pub fn resolve<T>(&mut self, resolve: impl Fn(&Timeline) -> Result<T, Error>) -> Result<T, Error> {
        match resolve(&self.loaded().timeline) {
            Ok(value) => Ok(value),
            Err(first) => {
                if self.stepped >= self.stepper.meta().duration_in_frames {
                    return Err(first);
                }
                self.step_all()?;
                resolve(&self.loaded().timeline)
            }
        }
    }
}

pub fn timeline(source: &Source, fps: Option<f64>) -> Result<Loaded, Error> {
    let mut loader = Loader::open(source, fps)?;
    loader.step_all()?;
    Ok(loader.loaded())
}

pub fn resolve_range(source: &Source, fps: Option<f64>, range: &TimeRange) -> Result<FrameSpan, Error> {
    if let Some(span) = range.span() {
        return Ok(span);
    }
    let mut loader = Loader::open(source, fps)?;
    Ok(loader.resolve(|timeline| range.resolve(timeline))?.into())
}

pub fn resolve_list(source: &Source, fps: Option<f64>, list: &TimeList) -> Result<Vec<u32>, Error> {
    let mut loader = Loader::open(source, fps)?;
    loader.resolve(|timeline| list.resolve(timeline))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(name: Option<&str>, from: f64, end: Option<f64>, depth: u32) -> TrackMeta {
        TrackMeta { kind: "sequence".to_owned(), name: name.map(str::to_owned), from, end, depth, sound: false }
    }

    fn sample() -> Timeline {
        let tracks = [
            track(Some("Outro"), 60.0, None, 1),
            track(Some("Intro"), 0.0, Some(30.0), 1),
            track(None, 30.0, Some(60.0), 1),
            track(Some("Intro"), 70.0, Some(80.0), 2),
            TrackMeta {
                kind: "video".to_owned(),
                name: Some("clip.mp4".to_owned()),
                from: 0.0,
                end: None,
                depth: 1,
                sound: true,
            },
        ];
        Timeline::new(30.0, 90, &tracks)
    }

    fn point(text: &str) -> u32 {
        text.parse::<TimePoint>().expect(text).resolve(&sample()).expect(text)
    }

    fn range(text: &str) -> (u32, u32) {
        let range = text.parse::<TimeRange>().expect(text).resolve(&sample()).expect(text);
        (range.start, range.end)
    }

    #[test]
    fn scenes_are_the_sequences_in_start_order_numbered_from_one() {
        let scenes = sample().scenes;
        let labels: Vec<(usize, String, u32, u32)> =
            scenes.iter().map(|scene| (scene.index, scene.label(), scene.start, scene.end)).collect();
        assert_eq!(
            labels,
            vec![
                (1, "Intro".to_owned(), 0, 30),
                (2, "#2".to_owned(), 30, 60),
                (3, "Outro".to_owned(), 60, 90),
                (4, "Intro".to_owned(), 70, 80),
            ]
        );
    }

    #[test]
    fn absolute_points_read_frames_times_percents_and_the_ends() {
        assert_eq!(point("45"), 45);
        assert_eq!(point("1.5s"), 45);
        assert_eq!(point("500ms"), 15);
        assert_eq!(point("0:02.5"), 75);
        assert_eq!(point("50%"), 45);
        assert_eq!(point("start"), 0);
        assert_eq!(point("end"), 89);
    }

    #[test]
    fn a_clock_time_takes_minutes_and_hours() {
        assert_eq!(clock("1:05.5"), Some(65.5));
        assert_eq!(clock("1:00:00"), Some(3600.0));
        assert_eq!(clock("1:75"), None);
        assert_eq!(clock("1:2:3:4"), None);
    }

    #[test]
    fn scene_points_take_names_indexes_occurrences_and_offsets() {
        assert_eq!(point("Intro"), 0);
        assert_eq!(point("#2"), 30);
        assert_eq!(point("Intro[1]"), 70);
        assert_eq!(point("Outro@0.5s"), 75);
        assert_eq!(point("#2@50%"), 45);
        assert_eq!(point("Intro@end"), 29);
        assert_eq!(point("Intro[1]@end"), 79);
        assert_eq!(point("Outro@5"), 65);
    }

    #[test]
    fn an_offset_past_its_scene_or_an_unknown_scene_is_an_error() {
        let timeline = sample();
        let past = "Intro@2s".parse::<TimePoint>().expect("parses").resolve(&timeline);
        assert!(past.expect_err("past the scene").to_string().contains("past the end of scene"));
        let unknown = "Middle".parse::<TimePoint>().expect("parses").resolve(&timeline);
        assert!(unknown.expect_err("unknown").to_string().contains("#1 Intro"));
        assert!("#0".parse::<TimePoint>().is_err());
        assert!("Intro@soon".parse::<TimePoint>().is_err());
        assert!("120%".parse::<TimePoint>().is_err());
        assert!("95".parse::<TimePoint>().expect("parses").resolve(&timeline).is_err());
    }

    #[test]
    fn ranges_cover_spans_legacy_dashes_whole_scenes_and_scene_to_scene() {
        assert_eq!(range("30-59"), (30, 59));
        assert_eq!(range("1s..2s"), (30, 60));
        assert_eq!(range("..10"), (0, 10));
        assert_eq!(range("80.."), (80, 89));
        assert_eq!(range("Intro"), (0, 29));
        assert_eq!(range("Intro..#2"), (0, 59));
        assert_eq!(range("Intro@50%..Outro@start"), (15, 60));
        assert_eq!(range("12"), (12, 12));
        assert!("59-30".parse::<TimeRange>().is_err());
        assert!("Outro..Intro".parse::<TimeRange>().expect("parses").resolve(&sample()).is_err());
    }

    #[test]
    fn malformed_numbers_and_times_are_not_scene_names() {
        for text in ["-5", "-1.5s", "1:75", "NaNs", "infs", "+3", "1.2.3s", "5x"] {
            assert!(text.parse::<TimePoint>().is_err(), "{text} is refused");
        }
        assert_eq!("Act 1".parse::<TimePoint>(), Ok(TimePoint::Scene(SceneRef::Name("Act 1".to_owned(), 0), None)));
    }

    #[test]
    fn a_list_resolves_each_point_in_order() {
        let list: TimeList = "0s,Intro@50%,end".parse().expect("list");
        assert_eq!(list.resolve(&sample()).expect("frames"), vec![0, 15, 89]);
        assert!(list.uses_scenes());
        assert!(!"1,2s".parse::<TimeList>().expect("list").uses_scenes());
    }

    #[test]
    fn a_range_without_scenes_maps_to_a_frame_span() {
        let span = "1.5s..end".parse::<TimeRange>().expect("range").span().expect("span");
        assert_eq!(span, FrameSpan { start: Some(FrameBound::Seconds(1.5)), end: Some(FrameBound::End) });
        assert!("Intro".parse::<TimeRange>().expect("range").span().is_none());
    }

    #[test]
    fn the_timeline_of_a_composition_names_its_sequences() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entry = dir.path().join("scenes.tsx");
        std::fs::write(
            &entry,
            r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Sequence } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence name="Intro" durationInFrames={10} />
      <Sequence name="Outro" from={10} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="scenes" width={64} height={36} fps={10} durationInFrames={20} component={Scene} />);
"##,
        )
        .expect("entry");
        let source = Source::new(&entry);
        let loaded = timeline(&source, None).expect("timeline");
        let names: Vec<(String, u32, u32)> =
            loaded.timeline.scenes.iter().map(|scene| (scene.label(), scene.start, scene.end)).collect();
        assert_eq!(names, vec![("Intro".to_owned(), 0, 10), ("Outro".to_owned(), 10, 20)]);
        let span = resolve_range(&source, None, &"Outro".parse().expect("range")).expect("span");
        assert_eq!(span, FrameRange { start: 10, end: 19 }.into());
    }
}
