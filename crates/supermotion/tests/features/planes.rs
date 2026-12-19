use std::{
    path::{Path, PathBuf},
    process::Command,
};

use nsh_media::{Codec, Hardware, ffmpeg_binary, probe};
use supermotion::{Cancel, FrameRange, RenderJob, Segments, render};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/planes").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-planes-{name}-")).tempdir().expect("a temp dir")
}

fn have_ffmpeg() -> bool {
    let found = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !found {
        eprintln!("skipping: ffmpeg is not available");
    }
    found
}

fn decode(path: &Path, pix_fmt: &str) -> Vec<u8> {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "rawvideo", "-pix_fmt", pix_fmt, "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "decode failed: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

fn framemd5(path: &Path) -> String {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "framemd5", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "framemd5 failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("framemd5 is ASCII")
}

fn audio_samples(path: &Path) -> usize {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a", "-f", "s16le", "-ac", "1", "-ar", "48000", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "audio decode failed: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout.len() / 2
}

fn write_tone(path: &Path) {
    let rate = 48_000u32;
    let mut data = Vec::new();
    for sample in 0..rate {
        let phase = 2.0 * std::f32::consts::PI * 440.0 * sample as f32 / rate as f32;
        let value = (phase.sin() * 0.5 * f32::from(i16::MAX)) as i16;
        data.extend_from_slice(&value.to_le_bytes());
    }
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).expect("the tone");
}

fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("the directory")
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".nsh-segments-") || name.contains(".partial-"))
        .collect()
}

#[test]
fn an_opaque_h264_render_takes_the_nv12_path_within_two_levels_of_rgba() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("nv12");
    let render_to = |name: &str, hashes: bool| -> PathBuf {
        let output = dir.path().join(format!("{name}.mp4"));
        let mut job = RenderJob::new(fixture("grey.tsx"), &output);
        job.hardware = Hardware::Software;
        job.crf = Some(0);
        if hashes {
            job.frame_hashes = Some(dir.path().join(format!("{name}.txt")));
        }
        render(&job, |_| {}).expect("renders");
        output
    };
    let planar = render_to("planar", false);
    let straight = render_to("straight", true);
    let (planar_info, straight_info) = (probe(&planar).expect("probes"), probe(&straight).expect("probes"));
    assert_eq!(planar_info.frames, 12);
    assert_eq!(planar_info.pix_fmt, "yuv420p");
    assert_eq!(straight_info.pix_fmt, "yuv420p");
    assert_eq!(planar_info.color_space, straight_info.color_space, "the colour tags of today's output");
    assert_eq!(planar_info.color_primaries, straight_info.color_primaries);
    assert_eq!(planar_info.color_transfer, straight_info.color_transfer);
    assert_eq!(planar_info.color_range, straight_info.color_range);
    let (a, b) = (decode(&planar, "rgba"), decode(&straight, "rgba"));
    assert_eq!(a.len(), b.len());
    let worst = a.iter().zip(&b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).abs()).max().unwrap_or(0);
    assert!(worst <= 2, "the NV12 path is {worst} levels from the RGBA path");
}

#[test]
fn a_transparent_composition_keeps_its_alpha_in_prores_4444() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("alpha");
    let output = dir.path().join("alpha.mov");
    let mut job = RenderJob::new(fixture("transparent.tsx"), &output);
    job.codec = Codec::ProRes4444;
    job.frames = Some(FrameRange::new(0, 0).expect("a range").into());
    render(&job, |_| {}).expect("renders");
    assert!(probe(&output).expect("probes").pix_fmt.starts_with("yuva444p"));
    let rgba = decode(&output, "rgba");
    let at = |x: usize, y: usize| -> [u8; 4] {
        let offset = (y * 320 + x) * 4;
        rgba[offset..offset + 4].try_into().expect("four bytes")
    };
    assert_eq!(at(5, 5)[3], 0, "nothing is drawn outside the box");
    let inside = at(80, 80);
    assert!((120..=136).contains(&inside[3]), "{inside:?}");
    assert!(inside[0] > 200 && inside[1] < 40 && inside[2] < 40, "{inside:?}");
}

#[test]
fn the_frames_and_the_pixels_do_not_depend_on_the_painter_count() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("painters");
    let render_at = |workers: usize, hashes: bool| -> (Vec<String>, String) {
        let output = dir.path().join(format!("painters-{workers}-{hashes}.mp4"));
        let mut job = RenderJob::new(fixture("grey.tsx"), &output);
        job.concurrency = Some(workers);
        job.hardware = Hardware::Software;
        let hash_file = dir.path().join(format!("painters-{workers}-{hashes}.txt"));
        if hashes {
            job.frame_hashes = Some(hash_file.clone());
        }
        render(&job, |_| {}).expect("renders");
        let lines = if hashes {
            std::fs::read_to_string(&hash_file).expect("the hash file").lines().map(str::to_owned).collect()
        } else {
            Vec::new()
        };
        (lines, framemd5(&output))
    };
    let (one_hashes, one_video) = render_at(1, true);
    let (eight_hashes, eight_video) = render_at(8, true);
    assert_eq!(one_hashes.len(), 12);
    assert_eq!(one_hashes, eight_hashes, "the frame hashes");
    let (_, one_planar) = render_at(1, false);
    let (_, eight_planar) = render_at(8, false);
    assert_eq!(one_planar, eight_planar, "the NV12 video at 1 and 8 painters");
    assert_eq!(one_video, eight_video, "the RGBA video at 1 and 8 painters");
}

fn composition_in(dir: &Path, durations: u32) -> PathBuf {
    let source = std::fs::read_to_string(fixture("sound.tsx")).expect("the composition");
    let entry = dir.join("sound.tsx");
    std::fs::write(&entry, source.replace("durationInFrames={45}", &format!("durationInFrames={{{durations}}}")))
        .expect("the composition is written");
    write_tone(&dir.join("tone.wav"));
    entry
}

fn hash_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).expect("the hash file").lines().map(str::to_owned).collect()
}

fn index_of(line: &str) -> u32 {
    line[..5].parse().expect("a five digit frame index")
}

#[test]
fn three_segments_hold_the_frames_and_the_sound_of_one_encode() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("segments");
    let entry = composition_in(dir.path(), 45);
    let render_to = |name: &str, segments: Segments| -> (PathBuf, Vec<String>) {
        let output = dir.path().join(format!("{name}.mp4"));
        let hashes = dir.path().join(format!("{name}.txt"));
        let mut job = RenderJob::new(&entry, &output);
        job.hardware = Hardware::Software;
        job.segments = segments;
        job.frame_hashes = Some(hashes.clone());
        render(&job, |_| {}).expect("renders");
        (output, hash_lines(&hashes))
    };
    let (one, one_hashes) = render_to("one", Segments::Off);
    let (three, three_hashes) = render_to("three", Segments::Count(3));
    let (one_info, three_info) = (probe(&one).expect("probes"), probe(&three).expect("probes"));
    assert_eq!(one_info.frames, 45);
    assert_eq!(three_info.frames, one_info.frames, "the same frame count");
    assert_eq!((three_info.width, three_info.height), (64, 36));
    assert_eq!(three_info.codec, "h264");
    assert!(three_info.has_audio);
    assert_eq!(one_hashes.len(), 45);
    assert_eq!(one_hashes, three_hashes, "every frame of the segments is the frame of one encode, in order");
    let (one_samples, three_samples) = (audio_samples(&one), audio_samples(&three));
    assert!(
        one_samples.abs_diff(three_samples) <= 2048,
        "one encode has {one_samples} samples, three have {three_samples}"
    );
    assert!(leftovers(dir.path()).is_empty(), "the segments and their list are removed");
}

#[test]
fn a_segmented_render_over_a_late_range_hashes_the_frames_of_the_full_render() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("late");
    let entry = composition_in(dir.path(), 45);
    let full_hashes = dir.path().join("full.txt");
    let mut full = RenderJob::new(&entry, dir.path().join("full.mp4"));
    full.hardware = Hardware::Software;
    full.frame_hashes = Some(full_hashes.clone());
    render(&full, |_| {}).expect("renders");
    let late_output = dir.path().join("late.mp4");
    let late_hashes = dir.path().join("late.txt");
    let mut late = RenderJob::new(&entry, &late_output);
    late.hardware = Hardware::Software;
    late.segments = Segments::Count(3);
    late.frames = Some(FrameRange::new(20, 31).expect("a range").into());
    late.frame_hashes = Some(late_hashes.clone());
    render(&late, |_| {}).expect("renders");
    assert_eq!(probe(&late_output).expect("probes").frames, 12);
    let wanted: Vec<String> =
        hash_lines(&full_hashes).into_iter().filter(|line| (20..=31).contains(&index_of(line))).collect();
    assert_eq!(hash_lines(&late_hashes), wanted);
}

#[test]
fn a_cancelled_segmented_render_leaves_no_segment_directory_or_partial_video() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("cancelled");
    let entry = composition_in(dir.path(), 600);
    let output = dir.path().join("cancelled.mp4");
    let mut job = RenderJob::new(&entry, &output);
    job.hardware = Hardware::Software;
    job.segments = Segments::Count(3);
    let cancel = Cancel::new();
    job.cancel = cancel.clone();
    let trigger = cancel.clone();
    let error = render(&job, move |progress| {
        if progress.done() >= 3 {
            trigger.cancel();
        }
    })
    .expect_err("the render is cancelled");
    assert!(matches!(error, supermotion::Error::Cancelled), "{error}");
    assert!(!output.exists());
    assert!(leftovers(dir.path()).is_empty(), "the segment directory and the partial video are removed");
}

#[test]
fn a_codec_without_a_software_segment_encoder_is_refused_before_anything_is_written() {
    let dir = scratch("refused");
    std::fs::copy(fixture("sound.tsx"), dir.path().join("sound.tsx")).expect("the composition");
    write_tone(&dir.path().join("tone.wav"));
    let output = dir.path().join("out.mov");
    let mut job = RenderJob::new(dir.path().join("sound.tsx"), &output);
    job.codec = Codec::ProRes422;
    job.segments = Segments::Count(3);
    let error = render(&job, |_| {}).expect_err("ProRes has no segment encoder");
    assert!(error.to_string().contains("--segments"), "{error}");
    assert!(!output.exists());
    assert!(leftovers(dir.path()).is_empty());
}

#[test]
fn a_loop_repeats_the_pixels_of_the_frames_it_shows_again() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loop");
    let hashes = dir.path().join("loop.txt");
    let mut job = RenderJob::new(fixture("loop.tsx"), dir.path().join("loop.mp4"));
    job.hardware = Hardware::Software;
    job.frame_hashes = Some(hashes.clone());
    render(&job, |_| {}).expect("renders");
    let lines = hash_lines(&hashes);
    assert_eq!(lines.len(), 30);
    let digest = |frame: usize| lines[frame][6..].to_owned();
    for frame in 0..20 {
        assert_eq!(digest(frame), digest(frame + 10), "frame {frame} and the frame ten later");
    }
    assert_ne!(digest(0), digest(1));
}
