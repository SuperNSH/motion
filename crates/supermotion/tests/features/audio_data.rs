use std::path::PathBuf;

use serde_json::{Value, json};
use supermotion::{StillJob, render_still};

#[derive(Debug)]
struct Picture {
    width: usize,
    height: usize,
    channels: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn red(&self, x: usize, y: usize) -> u8 {
        self.pixels[(y * self.width + x) * self.channels]
    }

    fn lit(&self, x: usize, y: usize) -> bool {
        self.red(x, y) > 128
    }

    fn lit_count(&self) -> usize {
        (0..self.height).flat_map(|y| (0..self.width).map(move |x| (x, y))).filter(|&(x, y)| self.lit(x, y)).count()
    }

    fn lit_in_row(&self, y: usize) -> usize {
        (0..self.width).filter(|&x| self.lit(x, y)).count()
    }
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/audio_data").join(name)
}

fn sound(name: &str) -> String {
    fixture(name).display().to_string()
}

fn still(entry: &str, frame: u32, props: Value) -> Result<Picture, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("frame.png");
    let mut job = StillJob::new(fixture(entry), &out);
    job.frame = frame;
    job.props = Some(props);
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    let channels = pixels.len() / (width * height);
    Ok(Picture { width, height, channels, pixels })
}

#[test]
fn a_tone_lights_its_own_band_and_leaves_the_others_dark() {
    let picture = still("spectrum.tsx", 15, json!({ "src": sound("tone-1k.wav"), "kind": "bars" })).expect("renders");
    assert!(picture.lit(185, 100), "the 1 kHz band is tall at its centre");
    assert!(!picture.lit(25, 100), "a band an octave-plus away stays flat");
}

#[test]
fn every_spectrum_kind_draws_the_tone() {
    for kind in ["bars", "mirror", "line", "circle"] {
        let picture = still("spectrum.tsx", 15, json!({ "src": sound("tone-1k.wav"), "kind": kind })).expect("renders");
        assert!(picture.lit_count() > 200, "{kind} drew {} lit pixels", picture.lit_count());
    }
}

#[test]
fn the_spectrum_of_a_still_is_bit_identical_on_every_render() {
    let props = json!({ "src": sound("tone-1k.wav"), "kind": "mirror" });
    let first = still("spectrum.tsx", 15, props.clone()).expect("renders");
    let second = still("spectrum.tsx", 15, props).expect("renders again");
    assert!(first.pixels == second.pixels, "two renders of one frame differ");
}

#[test]
fn a_missing_sound_fails_the_render_with_its_name() {
    let error = still("spectrum.tsx", 15, json!({ "src": "missing.wav", "kind": "bars" })).expect_err("no such file");
    assert!(error.to_string().contains("missing.wav"), "{error}");
}

#[test]
fn a_volume_meter_fills_with_the_sound_and_empties_in_the_gap() {
    let loud = still("meter.tsx", 15, json!({ "src": sound("tone-gaps.wav") })).expect("renders");
    assert!(loud.lit(24, 80), "a half-scale tone fills the meter about 295 px up on a dB scale");
    assert!(!loud.lit(24, 50), "the fill stops below the top of the meter");
    let quiet = still("meter.tsx", 45, json!({ "src": sound("tone-gaps.wav") })).expect("renders");
    assert!(!quiet.lit(24, 300), "the silence after the tone releases the fill");
}

#[test]
fn a_beat_pulse_swells_on_the_beat_and_has_fallen_by_the_next_third() {
    let on_beat = still("pulse.tsx", 16, json!({ "src": sound("clicks-120.wav") })).expect("renders");
    assert!(on_beat.lit(128, 80), "the disc reaches 48 px out just after the click at 0.5 s");
    let later = still("pulse.tsx", 25, json!({ "src": sound("clicks-120.wav") })).expect("renders");
    assert!(!later.lit(128, 80), "a third of a second after the click the disc has shrunk back");
}

#[test]
fn a_waveform_is_full_up_to_its_progress_and_dim_after_it() {
    let picture = still("waveform.tsx", 15, json!({ "src": sound("tone-1k.wav"), "progress": 0.5 })).expect("renders");
    assert!(picture.red(42, 60) > 200, "the played part is full brightness");
    let unplayed = picture.red(282, 60);
    assert!((40..=120).contains(&unplayed), "the unplayed part is dimmed, got {unplayed}");
}

#[test]
fn silence_spans_are_reported_for_the_gaps_only() {
    let picture = still("silences.tsx", 15, json!({ "src": sound("tone-gaps.wav") })).expect("renders");
    let lit = picture.lit_in_row(10);
    assert!((96..=104).contains(&lit), "two one-second gaps draw two 50 px bars, got {lit} lit pixels");
}

#[test]
fn a_waveform_portion_and_smoothed_bands_are_raw_numbers_a_canvas_can_draw() {
    let during = still("portion.tsx", 15, json!({ "src": sound("tone-gaps.wav") })).expect("renders");
    assert!(during.lit(40, 10) && during.lit(280, 10), "the tone at both ends of the portion has its peak");
    assert!(!during.lit(120, 10) && !during.lit(200, 10), "the gap in the middle of the portion is flat");
    assert!(!during.lit(40, 25), "a half-scale peak reaches half the 40 px bar");
    assert!(during.lit(20, 45), "the bands are loud during the tone");
    let gap = still("portion.tsx", 45, json!({ "src": sound("tone-gaps.wav") })).expect("renders");
    assert!(!gap.lit(20, 45), "the bands have released half a second into the gap");
}
