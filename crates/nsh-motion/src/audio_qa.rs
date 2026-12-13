use std::{
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};

use crate::{
    Cancel, Error, Extensions, FrameSpan,
    render::{MixPlan, MixRequest, mix_plan},
};

pub(crate) const RATE: u32 = 48_000;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Loudness {
    pub(crate) seconds: f64,
    pub(crate) integrated_lufs: Option<f64>,
    pub(crate) range_lu: f64,
    pub(crate) momentary_max_lufs: Option<f64>,
    pub(crate) short_term_max_lufs: Option<f64>,
    pub(crate) sample_peak_dbfs: Option<f64>,
    pub(crate) true_peak_dbtp: Option<f64>,
    pub(crate) clipped_samples: u64,
    pub(crate) silent_ranges: Vec<(f64, f64)>,
    pub(crate) momentary: Vec<Option<f64>>,
}

const BLOCK_FRAMES: usize = RATE as usize * 4 / 10;
const STEP_FRAMES: usize = RATE as usize / 10;
const SHORT_TERM_FRAMES: usize = RATE as usize * 3;
const ABSOLUTE_GATE_LUFS: f64 = -70.0;
const RELATIVE_GATE_LU: f64 = -10.0;
const RANGE_GATE_LU: f64 = -20.0;
const SILENCE_LUFS: f64 = -60.0;
const SILENCE_MIN_S: f64 = 1.0;
const CLIP_LEVEL: f32 = 0.9999;
const OVERSAMPLE: usize = 4;
const INTERPOLATION_HALF_TAPS: usize = 12;
// why: ITU-R BS.1770-4 gives these 48 kHz K-weighting stages: a high shelf, then a high-pass.
const SHELF: ([f64; 3], [f64; 2]) = (
    [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85],
    [-1.690_659_293_182_41, 0.732_480_774_215_85],
);
const HIGH_PASS: ([f64; 3], [f64; 2]) = ([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]);

#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn new((b, a): ([f64; 3], [f64; 2])) -> Self {
        Self { b, a, ..Self::default() }
    }

    fn run(&mut self, input: f64) -> f64 {
        let output = self.b[0] * input + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [input, self.x[0]];
        self.y = [output, self.y[0]];
        output
    }
}

fn weighted_energy(stereo: &[f32]) -> Vec<f64> {
    let mut filters = [[Biquad::new(SHELF), Biquad::new(HIGH_PASS)]; 2];
    let mut prefix = Vec::with_capacity(stereo.len() / 2 + 1);
    let mut total = 0.0;
    prefix.push(total);
    for frame in stereo.as_chunks::<2>().0 {
        for (sample, [shelf, high_pass]) in frame.iter().zip(filters.iter_mut()) {
            let weighted = high_pass.run(shelf.run(f64::from(*sample)));
            total += weighted * weighted;
        }
        prefix.push(total);
    }
    prefix
}

fn lufs(energy: f64) -> Option<f64> {
    (energy > 0.0).then(|| -0.691 + 10.0 * energy.log10())
}

fn block_energies(prefix: &[f64], length: usize) -> Vec<f64> {
    let frames = prefix.len() - 1;
    (0..)
        .map(|block| block * STEP_FRAMES)
        .take_while(|start| start + length <= frames)
        .map(|start| ((prefix[start + length] - prefix[start]) / length as f64).max(0.0))
        .collect()
}

fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

fn gated_mean(energies: &[f64], relative_lu: f64) -> Option<(f64, Vec<f64>)> {
    let above: Vec<f64> = energies
        .iter()
        .copied()
        .filter(|&energy| lufs(energy).is_some_and(|level| level > ABSOLUTE_GATE_LUFS))
        .collect();
    let gate = lufs(mean(&above)?)? + relative_lu;
    let kept: Vec<f64> = above.into_iter().filter(|&energy| lufs(energy).is_some_and(|level| level > gate)).collect();
    Some((mean(&kept)?, kept))
}

fn loudness_range(short_term: &[f64]) -> f64 {
    let Some((_, kept)) = gated_mean(short_term, RANGE_GATE_LU) else {
        return 0.0;
    };
    let mut levels: Vec<f64> = kept.into_iter().filter_map(lufs).collect();
    if levels.len() < 2 {
        return 0.0;
    }
    levels.sort_by(f64::total_cmp);
    let at = |share: f64| levels[((levels.len() - 1) as f64 * share).round() as usize];
    at(0.95) - at(0.10)
}

fn decibels(level: f64) -> Option<f64> {
    (level > 0.0).then(|| 20.0 * level.log10())
}

fn interpolation_taps() -> Vec<Vec<f64>> {
    let half = INTERPOLATION_HALF_TAPS as f64;
    (1..OVERSAMPLE)
        .map(|phase| {
            let offset = phase as f64 / OVERSAMPLE as f64;
            let raw: Vec<f64> = (0..2 * INTERPOLATION_HALF_TAPS)
                .map(|tap| {
                    let distance = offset + half - 1.0 - tap as f64;
                    let sinc = if distance == 0.0 {
                        1.0
                    } else {
                        (std::f64::consts::PI * distance).sin() / (std::f64::consts::PI * distance)
                    };
                    let window = 0.5 + 0.5 * (std::f64::consts::PI * distance / half).cos();
                    sinc * window
                })
                .collect();
            let sum: f64 = raw.iter().sum();
            raw.into_iter().map(|tap| tap / sum).collect()
        })
        .collect()
}

fn true_peak(stereo: &[f32]) -> f64 {
    let taps = interpolation_taps();
    let frames = stereo.len() / 2;
    let mut peak = 0.0f64;
    for channel in 0..2 {
        let at = |index: i64| -> f64 {
            if index < 0 || index >= frames as i64 { 0.0 } else { f64::from(stereo[index as usize * 2 + channel]) }
        };
        for frame in 0..frames as i64 {
            peak = peak.max(at(frame).abs());
            for phase in &taps {
                let first = frame - INTERPOLATION_HALF_TAPS as i64 + 1;
                let value: f64 = phase.iter().enumerate().map(|(tap, weight)| weight * at(first + tap as i64)).sum();
                peak = peak.max(value.abs());
            }
        }
    }
    peak
}

fn silent_ranges(momentary: &[Option<f64>], seconds: f64) -> Vec<(f64, f64)> {
    let start_of = |block: usize| (block * STEP_FRAMES) as f64 / f64::from(RATE);
    let block_s = BLOCK_FRAMES as f64 / f64::from(RATE);
    let mut ranges = Vec::new();
    let mut open: Option<usize> = None;
    for (block, level) in momentary.iter().enumerate().chain([(momentary.len(), &Some(0.0))]) {
        let quiet = level.is_none_or(|level| level < SILENCE_LUFS);
        match (quiet, open) {
            (true, None) => open = Some(block),
            (false, Some(first)) => {
                ranges.push((start_of(first), (start_of(block - 1) + block_s).min(seconds)));
                open = None;
            }
            _ => {}
        }
    }
    ranges.into_iter().filter(|(start, end)| end - start >= SILENCE_MIN_S - 1e-9).collect()
}

pub(crate) fn analyze(stereo: &[f32]) -> Loudness {
    let seconds = (stereo.len() / 2) as f64 / f64::from(RATE);
    let prefix = weighted_energy(stereo);
    let momentary_energy = block_energies(&prefix, BLOCK_FRAMES);
    let short_term = block_energies(&prefix, SHORT_TERM_FRAMES);
    let momentary: Vec<Option<f64>> = momentary_energy.iter().map(|&energy| lufs(energy)).collect();
    let max_of = |levels: &mut dyn Iterator<Item = Option<f64>>| levels.flatten().reduce(f64::max);
    let sample_peak = stereo.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    Loudness {
        seconds,
        integrated_lufs: gated_mean(&momentary_energy, RELATIVE_GATE_LU).and_then(|(energy, _)| lufs(energy)),
        range_lu: loudness_range(&short_term),
        momentary_max_lufs: max_of(&mut momentary.iter().copied()),
        short_term_max_lufs: max_of(&mut short_term.iter().map(|&energy| lufs(energy))),
        sample_peak_dbfs: decibels(f64::from(sample_peak)),
        true_peak_dbtp: decibels(true_peak(stereo)),
        clipped_samples: stereo.iter().filter(|sample| sample.abs() >= CLIP_LEVEL).count() as u64,
        silent_ranges: silent_ranges(&momentary, seconds),
        momentary,
    }
}

pub(crate) struct Marks<'a> {
    pub(crate) scenes: &'a [f64],
    pub(crate) cues: &'a [f64],
}

const WAVE_WIDTH: usize = 1600;
const WAVE_HEIGHT: usize = 420;
const LANE_HEIGHT: usize = 192;
const LANE_TOPS: [usize; 2] = [12, 216];
const CURVE_FLOOR_LUFS: f64 = -60.0;
const STEP_S: f64 = STEP_FRAMES as f64 / RATE as f64;
const BLOCK_CENTRE_S: f64 = BLOCK_FRAMES as f64 / RATE as f64 / 2.0;
const BACKGROUND: [u8; 3] = [15, 17, 21];
const LANE: [u8; 3] = [24, 28, 35];
const CENTRE: [u8; 3] = [52, 58, 70];
const CHANNELS: [[u8; 3]; 2] = [[56, 189, 248], [167, 139, 250]];
const CLIPPED: [u8; 3] = [239, 68, 68];
const CURVE: [u8; 3] = [250, 204, 21];
const SCENE: [u8; 3] = [244, 114, 182];
const CUE: [u8; 3] = [52, 211, 153];

struct Canvas {
    pixels: Vec<u8>,
}

impl Canvas {
    fn new() -> Self {
        let mut pixels = Vec::with_capacity(WAVE_WIDTH * WAVE_HEIGHT * 4);
        for _ in 0..WAVE_WIDTH * WAVE_HEIGHT {
            pixels.extend_from_slice(&[BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255]);
        }
        Self { pixels }
    }

    fn set(&mut self, x: usize, y: usize, color: [u8; 3]) {
        if x < WAVE_WIDTH && y < WAVE_HEIGHT {
            let at = (y * WAVE_WIDTH + x) * 4;
            self.pixels[at..at + 3].copy_from_slice(&color);
        }
    }

    fn column(&mut self, x: usize, from: usize, to: usize, color: [u8; 3]) {
        for y in from.min(to)..=from.max(to) {
            self.set(x, y, color);
        }
    }
}

pub(crate) fn write_waveform(path: &Path, stereo: &[f32], loudness: &Loudness, marks: Marks<'_>) -> Result<(), Error> {
    let mut canvas = Canvas::new();
    let frames = stereo.len() / 2;
    let per_column = frames as f64 / WAVE_WIDTH as f64;
    for x in 0..WAVE_WIDTH {
        let first = (x as f64 * per_column) as usize;
        let end = (((x + 1) as f64 * per_column) as usize).clamp(first, frames);
        for (channel, top) in LANE_TOPS.iter().enumerate() {
            canvas.column(x, *top, top + LANE_HEIGHT, LANE);
            let centre = top + LANE_HEIGHT / 2;
            canvas.set(x, centre, CENTRE);
            let (mut low, mut high, mut clipped) = (0.0f32, 0.0f32, false);
            for frame in first..end {
                let sample = stereo[frame * 2 + channel];
                low = low.min(sample);
                high = high.max(sample);
                clipped |= sample.abs() >= CLIP_LEVEL;
            }
            let half = (LANE_HEIGHT / 2) as f32;
            let to_y = |level: f32| (centre as f32 - level.clamp(-1.0, 1.0) * half).round() as usize;
            if end > first {
                canvas.column(x, to_y(high), to_y(low), CHANNELS[channel]);
            }
            if clipped {
                canvas.column(x, *top, top + 4, CLIPPED);
            }
        }
    }
    let curve_top = LANE_TOPS[0];
    let curve_bottom = LANE_TOPS[1] + LANE_HEIGHT;
    let mut previous: Option<usize> = None;
    for x in 0..WAVE_WIDTH {
        let time = (x as f64 + 0.5) / WAVE_WIDTH as f64 * loudness.seconds;
        let position = ((time - BLOCK_CENTRE_S) / STEP_S).max(0.0);
        let block = position.floor() as usize;
        let level = match (loudness.momentary.get(block).copied().flatten(), loudness.momentary.get(block + 1)) {
            (Some(level), Some(Some(next))) => level + (next - level) * position.fract(),
            (Some(level), _) => level,
            (None, _) => {
                previous = None;
                continue;
            }
        };
        let share = ((level - CURVE_FLOOR_LUFS) / -CURVE_FLOOR_LUFS).clamp(0.0, 1.0);
        let y = curve_bottom - (share * (curve_bottom - curve_top) as f64).round() as usize;
        canvas.column(x, previous.unwrap_or(y), y, CURVE);
        previous = Some(y);
    }
    let x_of = |seconds: f64| {
        (loudness.seconds > 0.0).then(|| ((seconds / loudness.seconds) * WAVE_WIDTH as f64).round() as usize)
    };
    for x in marks.scenes.iter().filter_map(|&seconds| x_of(seconds)) {
        canvas.column(x.min(WAVE_WIDTH - 1), 0, WAVE_HEIGHT - 1, SCENE);
    }
    for x in marks.cues.iter().filter_map(|&seconds| x_of(seconds)) {
        canvas.column(x.min(WAVE_WIDTH - 1), 0, 9, CUE);
    }
    let frame = nsh_media::Frame::new(nsh_media::FrameSize::new(WAVE_WIDTH as u32, WAVE_HEIGHT as u32), canvas.pixels)
        .map_err(Error::Media)?;
    nsh_media::write_png(path, &frame).map_err(Error::Media)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TimePoint {
    Seconds(f64),
    Frame(u32),
}

pub(crate) fn parse_times(text: &str) -> Result<Vec<TimePoint>, String> {
    text.split(',').map(str::trim).map(parse_time).collect()
}

fn parse_time(text: &str) -> Result<TimePoint, String> {
    let seconds = |number: &str, scale: f64| {
        number
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|value| TimePoint::Seconds(value * scale))
            .ok_or_else(|| format!("{text:?} is not a time: give seconds (1.5s), milliseconds (250ms) or a frame (90)"))
    };
    if let Some(number) = text.strip_suffix("ms") {
        return seconds(number, 0.001);
    }
    if let Some(number) = text.strip_suffix('s') {
        return seconds(number, 1.0);
    }
    text.parse::<u32>()
        .map(TimePoint::Frame)
        .map_err(|_| format!("{text:?} is not a time: give seconds (1.5s), milliseconds (250ms) or a frame (90)"))
}

pub(crate) struct AnalyzeJob {
    pub(crate) input: PathBuf,
    pub(crate) frames: Option<FrameSpan>,
    pub(crate) composition: Option<String>,
    pub(crate) props: Option<Value>,
    pub(crate) extensions: Extensions,
    pub(crate) waveform: Option<PathBuf>,
    pub(crate) cancel: Cancel,
}

const ENTRY_EXTENSIONS: [&str; 6] = ["tsx", "ts", "jsx", "js", "mjs", "mts"];

pub(crate) fn is_entry(path: &Path) -> bool {
    path.is_dir()
        || path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| ENTRY_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

fn decode_stereo(path: &Path) -> Result<Vec<f32>, Error> {
    if !path.is_file() {
        return Err(Error::invalid(format!("{} is not a file", path.display())));
    }
    let binary = nsh_media::ffmpeg_binary();
    let output = Command::new(&binary)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-t"])
        .arg(nsh_media::MAX_DECODE_SECONDS.to_string())
        .args(["-f", "f32le", "-c:a", "pcm_f32le", "pipe:1"])
        .output()
        .map_err(|error| Error::io(format!("running {binary} to decode {}", path.display()), error))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::invalid(format!("{} could not be decoded: {}", path.display(), stderr.trim())));
    }
    Ok(output.stdout.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect())
}

struct Section {
    name: String,
    start_s: f64,
    end_s: f64,
}

struct Mixed {
    stereo: Vec<f32>,
    sections: Vec<Section>,
    cues: Vec<f64>,
}

fn plan_of(
    entry: &Path,
    extensions: &Extensions,
    props: Option<&Value>,
    composition: Option<&str>,
    frames: Option<FrameSpan>,
    cancel: &Cancel,
) -> Result<MixPlan, Error> {
    let request = MixRequest { entry, extensions, props, composition, frames };
    let plan = mix_plan(request, cancel)?;
    if plan.inputs.is_empty() {
        return Err(Error::invalid(format!("{} has no sound in the frames asked for", entry.display())));
    }
    Ok(plan)
}

fn mix_entry(job: &AnalyzeJob) -> Result<Mixed, Error> {
    let plan =
        plan_of(&job.input, &job.extensions, job.props.as_ref(), job.composition.as_deref(), job.frames, &job.cancel)?;
    let temp = tempfile::Builder::new()
        .prefix("nsh-motion-audio-")
        .suffix(".wav")
        .tempfile()
        .map_err(|error| Error::io("creating a temporary mix", error))?;
    let (start_s, duration_s) = (plan.start_s(), plan.duration_s());
    nsh_media::encode_audio(temp.path(), &plan.inputs, duration_s, None, plan.meta.loudness, || {
        job.cancel.is_cancelled()
    })?;
    let stereo = decode_stereo(temp.path())?;
    let fps = plan.meta.fps;
    let whole_s = f64::from(plan.meta.duration_in_frames) / fps;
    let sections = plan
        .studio
        .tracks
        .iter()
        .filter(|track| track.kind == "sequence")
        .enumerate()
        .filter_map(|(index, track)| {
            let start = (track.from / fps - start_s).max(0.0);
            let end = (track.end.map_or(whole_s, |end| end / fps) - start_s).min(duration_s);
            let name = track.name.clone().unwrap_or_else(|| format!("sequence {}", index + 1));
            (end > start).then_some(Section { name, start_s: start, end_s: end })
        })
        .collect();
    let mut cues: Vec<f64> = plan.inputs.iter().map(|input| input.start_s).collect();
    cues.sort_by(f64::total_cmp);
    cues.dedup();
    Ok(Mixed { stereo, sections, cues })
}

fn rounded(value: Option<f64>) -> Value {
    value.map_or(Value::Null, |value| json!((value * 100.0).round() / 100.0))
}

fn span_json(&(start, end): &(f64, f64)) -> Value {
    json!({ "start": (start * 1000.0).round() / 1000.0, "end": (end * 1000.0).round() / 1000.0 })
}

pub(crate) fn analyze_job(job: &AnalyzeJob) -> Result<Value, Error> {
    let mixed = if is_entry(&job.input) {
        mix_entry(job)?
    } else if job.frames.is_some() {
        return Err(Error::invalid("--frames applies to a TSX entry; trim the audio file instead"));
    } else {
        Mixed { stereo: decode_stereo(&job.input)?, sections: Vec::new(), cues: Vec::new() }
    };
    let loudness = analyze(&mixed.stereo);
    let sections: Vec<Value> = mixed
        .sections
        .iter()
        .map(|section| {
            let first = ((section.start_s * f64::from(RATE)).round() as usize * 2).min(mixed.stereo.len());
            let end = ((section.end_s * f64::from(RATE)).round() as usize * 2).clamp(first, mixed.stereo.len());
            let part = analyze(&mixed.stereo[first..end]);
            json!({
                "name": section.name,
                "start": (section.start_s * 1000.0).round() / 1000.0,
                "end": (section.end_s * 1000.0).round() / 1000.0,
                "integratedLufs": rounded(part.integrated_lufs),
                "momentaryMaxLufs": rounded(part.momentary_max_lufs),
                "samplePeakDbfs": rounded(part.sample_peak_dbfs),
            })
        })
        .collect();
    if let Some(path) = &job.waveform {
        let mut scenes: Vec<f64> = mixed.sections.iter().flat_map(|section| [section.start_s, section.end_s]).collect();
        scenes.sort_by(f64::total_cmp);
        scenes.dedup();
        write_waveform(path, &mixed.stereo, &loudness, Marks { scenes: &scenes, cues: &mixed.cues })?;
    }
    Ok(json!({
        "type": "result",
        "command": "audio analyze",
        "input": job.input.display().to_string(),
        "seconds": (loudness.seconds * 1000.0).round() / 1000.0,
        "integratedLufs": rounded(loudness.integrated_lufs),
        "loudnessRangeLu": rounded(Some(loudness.range_lu)),
        "momentaryMaxLufs": rounded(loudness.momentary_max_lufs),
        "shortTermMaxLufs": rounded(loudness.short_term_max_lufs),
        "samplePeakDbfs": rounded(loudness.sample_peak_dbfs),
        "truePeakDbtp": rounded(loudness.true_peak_dbtp),
        "clippedSamples": loudness.clipped_samples,
        "silentRanges": loudness.silent_ranges.iter().map(span_json).collect::<Vec<Value>>(),
        "sequences": sections,
        "waveform": job.waveform.as_ref().map(|path| path.display().to_string()),
    }))
}

pub(crate) struct AtJob {
    pub(crate) entry: PathBuf,
    pub(crate) times: Vec<TimePoint>,
    pub(crate) composition: Option<String>,
    pub(crate) props: Option<Value>,
    pub(crate) extensions: Extensions,
    pub(crate) cancel: Cancel,
}

const FRAME_EPSILON: f64 = 1e-9;

fn resolve_time(point: TimePoint, fps: f64) -> (f64, u64) {
    match point {
        TimePoint::Seconds(seconds) => (seconds, (seconds * fps + FRAME_EPSILON).floor() as u64),
        TimePoint::Frame(frame) => (f64::from(frame) / fps, u64::from(frame)),
    }
}

pub(crate) fn at_job(job: &AtJob) -> Result<Value, Error> {
    let plan = plan_of(&job.entry, &job.extensions, job.props.as_ref(), job.composition.as_deref(), None, &job.cancel)?;
    let sources = nsh_media::source_seconds(&plan.inputs);
    let fps = plan.meta.fps;
    let duration_s = plan.duration_s();
    let times: Vec<Value> = job
        .times
        .iter()
        .map(|point| {
            let (seconds, frame) = resolve_time(*point, fps);
            let clips: Vec<Value> = nsh_media::active_clips(&plan.inputs, &sources, duration_s, seconds)
                .iter()
                .map(|active| {
                    let input = &plan.inputs[active.index];
                    json!({
                        "file": input.path.display().to_string(),
                        "fileSeconds": (active.file_seconds * 1000.0).round() / 1000.0,
                        "gainDb": rounded(decibels(active.gain)),
                        "voice": input.voice,
                        "duckedDb": rounded(Some(20.0 * active.duck_gain.log10())),
                        "rate": input.playback_rate,
                        "preservePitch": input.preserve_pitch,
                        "pan": input.pan,
                    })
                })
                .collect();
            json!({ "seconds": seconds, "frame": frame, "clips": clips })
        })
        .collect();
    Ok(json!({ "type": "result", "command": "audio at", "entry": job.entry.display().to_string(), "times": times }))
}

pub(crate) fn beats_job(path: &Path) -> Result<Value, Error> {
    let found = crate::kit::audio::file_beats(path)?;
    Ok(json!({
        "type": "result",
        "command": "audio beats",
        "file": path.display().to_string(),
        "seconds": (found.seconds * 1000.0).round() / 1000.0,
        "bpm": found.bpm,
        "beats": found.beats,
        "onsets": found.onsets,
    }))
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;

    fn tone(frequency: f64, amplitude: f64, seconds: f64, phase: f64) -> Vec<f32> {
        (0..(seconds * f64::from(RATE)) as usize)
            .flat_map(|index| {
                let value = (amplitude * (2.0 * PI * frequency * index as f64 / f64::from(RATE) + phase).sin()) as f32;
                [value, value]
            })
            .collect()
    }

    fn silence(seconds: f64) -> Vec<f32> {
        vec![0.0; (seconds * f64::from(RATE)) as usize * 2]
    }

    #[test]
    fn a_stereo_sine_at_half_scale_reads_minus_six_lufs_and_its_peaks() {
        let loudness = analyze(&tone(997.0, 0.5, 5.0, 0.0));
        let integrated = loudness.integrated_lufs.expect("a level");
        assert!((integrated + 6.02).abs() < 0.15, "{integrated}");
        let peak = loudness.sample_peak_dbfs.expect("a peak");
        assert!((peak + 6.02).abs() < 0.01, "{peak}");
        let true_peak = loudness.true_peak_dbtp.expect("a true peak");
        assert!(true_peak >= peak - 1e-9 && true_peak < peak + 0.1, "{true_peak} {peak}");
        assert!(loudness.range_lu < 0.5, "a steady tone has no range: {}", loudness.range_lu);
        assert_eq!(loudness.clipped_samples, 0);
        assert!(loudness.silent_ranges.is_empty());
        assert!((loudness.seconds - 5.0).abs() < 1e-9);
    }

    #[test]
    fn two_levels_ten_decibels_apart_have_a_range_of_ten_lu() {
        let mut samples = tone(997.0, 0.5, 10.0, 0.0);
        samples.extend(tone(997.0, 0.5 * 10f64.powf(-0.5), 10.0, 0.0));
        let range = analyze(&samples).range_lu;
        assert!((range - 10.0).abs() < 1.0, "{range}");
    }

    #[test]
    fn an_inter_sample_peak_lifts_the_true_peak_above_the_sample_peak() {
        let loudness = analyze(&tone(12_000.0, 0.5, 1.0, PI / 4.0));
        let (sample, true_peak) = (loudness.sample_peak_dbfs.unwrap(), loudness.true_peak_dbtp.unwrap());
        assert!((sample + 9.03).abs() < 0.05, "{sample}");
        assert!((true_peak + 6.02).abs() < 0.3, "{true_peak}");
    }

    #[test]
    fn a_long_gap_is_a_silent_range_and_full_scale_samples_are_clipped() {
        let mut samples = tone(997.0, 0.5, 1.0, 0.0);
        samples.extend(silence(2.0));
        samples.extend(tone(997.0, 0.5, 1.0, 0.0));
        samples.extend(silence(0.5));
        samples.extend([1.0, -1.0, 0.99995, 0.5]);
        let loudness = analyze(&samples);
        assert_eq!(loudness.clipped_samples, 3);
        assert_eq!(loudness.silent_ranges.len(), 1, "{:?}", loudness.silent_ranges);
        let (start, end) = loudness.silent_ranges[0];
        assert!((start - 1.0).abs() < 0.11 && (end - 3.0).abs() < 0.11, "{start} {end}");
    }

    #[test]
    fn silence_has_no_level() {
        let loudness = analyze(&silence(2.0));
        assert_eq!((loudness.integrated_lufs, loudness.sample_peak_dbfs), (None, None));
        assert_eq!(loudness.silent_ranges, [(0.0, 2.0)]);
    }

    #[test]
    fn the_waveform_is_a_1600_by_420_png() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wave.png");
        let samples = tone(440.0, 0.5, 2.0, 0.0);
        let loudness = analyze(&samples);
        write_waveform(&path, &samples, &loudness, Marks { scenes: &[1.0], cues: &[0.5] }).unwrap();
        let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        let reader = decoder.read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (1600, 420));
    }

    #[test]
    fn a_frame_keeps_its_number_and_a_time_rounds_to_the_frame_it_falls_on() {
        assert_eq!(resolve_time(TimePoint::Frame(123), 30.0), (4.1, 123));
        assert_eq!(resolve_time(TimePoint::Seconds(4.1), 30.0), (4.1, 123));
        assert_eq!(resolve_time(TimePoint::Seconds(4.12), 30.0).1, 123);
    }

    #[test]
    fn times_are_seconds_milliseconds_or_frames() {
        assert_eq!(
            parse_times("1.5s, 250ms,90").unwrap(),
            [TimePoint::Seconds(1.5), TimePoint::Seconds(0.25), TimePoint::Frame(90)]
        );
        for bad in ["", "abc", "-1s", "1.5"] {
            assert!(parse_times(bad).is_err(), "{bad}");
        }
    }
}
