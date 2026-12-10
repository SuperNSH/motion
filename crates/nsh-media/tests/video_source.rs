//! Frame-accurate reads: each frame index yields its own picture, reading forward and seeking agree, and the
//! end holds. The clips are lossless QuickTime RLE, so a pixel names the frame it came from.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use nsh_media::{DecoderKill, FrameSize, VideoSource, code, ffmpeg_binary, probe_source};

fn have_ffmpeg() -> bool {
    let available = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

/// The colour of frame `index`: distinct for every index below 256.
fn colour(index: u32) -> [u8; 4] {
    [index as u8, 255 - index as u8, (index * 7 % 256) as u8, 255]
}

/// Writes `count` frames of `colour` at `rate` frames per second, as a QuickTime RLE file.
fn write_clip(dir: &Path, name: &str, size: FrameSize, rate: u32, count: u32) -> PathBuf {
    let path = dir.join(name);
    let mut child = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{}x{}", size.width, size.height))
        .args(["-r", &rate.to_string(), "-i", "pipe:0", "-c:v", "qtrle"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ffmpeg starts");
    let mut stdin = child.stdin.take().expect("piped stdin");
    for index in 0..count {
        let pixel = colour(index);
        let frame: Vec<u8> = pixel.repeat(size.width as usize * size.height as usize);
        stdin.write_all(&frame).expect("a frame is written");
    }
    drop(stdin);
    let output = child.wait_with_output().expect("ffmpeg ends");
    assert!(output.status.success(), "writing the clip failed: {}", String::from_utf8_lossy(&output.stderr));
    path
}

fn size() -> FrameSize {
    FrameSize::new(16, 8)
}

fn assert_colour(data: &[u8], expected: [u8; 4], what: &str) {
    let wrong = data.as_chunks::<4>().0.iter().position(|pixel| *pixel != expected);
    assert!(wrong.is_none(), "{what}: pixel {:?} is not {expected:?}", wrong.map(|at| &data[at * 4..at * 4 + 4]));
}

#[test]
fn each_requested_frame_is_its_own_picture() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = write_clip(dir.path(), "clip.mov", size(), 30, 60);
    let killer = DecoderKill::default();
    let mut source = VideoSource::open(&clip, &killer).unwrap();
    assert_eq!(source.info().rate.as_arg(), "30/1");
    for index in [0, 1, 2, 10, 9, 0, 59] {
        let frame = source.frame(index).unwrap();
        assert_eq!(frame.size(), size());
        assert_colour(frame.data(), colour(index as u32), &format!("frame {index}"));
    }
}

#[test]
fn reading_forward_and_seeking_give_the_same_pictures() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = write_clip(dir.path(), "clip.mov", size(), 30, 60);
    let killer = DecoderKill::default();
    let mut forward = VideoSource::open(&clip, &killer).unwrap();
    let read: Vec<Vec<u8>> = (0..60).map(|index| forward.frame(index).unwrap().data().to_vec()).collect();
    for index in [5, 17, 40, 59] {
        let mut seeking = VideoSource::open(&clip, &killer).unwrap();
        let sought = seeking.frame(index).unwrap();
        assert_eq!(sought.data(), read[index as usize].as_slice(), "frame {index} differs when sought");
        assert_colour(sought.data(), colour(index as u32), &format!("sought frame {index}"));
    }
}

#[test]
fn past_the_end_the_last_frame_is_held() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = write_clip(dir.path(), "clip.mov", size(), 30, 60);
    let killer = DecoderKill::default();
    let mut source = VideoSource::open(&clip, &killer).unwrap();
    assert_colour(source.frame(500).unwrap().data(), colour(59), "a frame past the end");
    assert_colour(source.frame(59).unwrap().data(), colour(59), "the last frame after holding");
}

#[test]
fn a_clip_at_another_rate_maps_time_to_its_own_frames() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = write_clip(dir.path(), "clip24.mov", size(), 24, 48);
    let killer = DecoderKill::default();
    let mut source = VideoSource::open(&clip, &killer).unwrap();
    assert_eq!(source.frame_index(0.5), 12, "half a second of a 24 fps clip is frame 12");
    assert_colour(source.frame(source.frame_index(0.5)).unwrap().data(), colour(12), "the picture at 0.5 s");
}

#[test]
fn a_file_without_video_is_a_typed_error_that_names_it() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voice.wav");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono", "-t", "0.1"])
        .arg(&path)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    let error = probe_source(&path).unwrap_err();
    assert_eq!(error.code(), code::NO_VIDEO_STREAM);
    assert!(error.to_string().contains("voice.wav has no video stream"), "{error}");
}

#[test]
fn a_missing_file_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = probe_source(&dir.path().join("absent.mov")).unwrap_err();
    assert_eq!(error.code(), code::IO);
}

#[test]
fn dropping_a_source_stops_and_unregisters_its_decoder() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = write_clip(dir.path(), "clip.mov", size(), 30, 60);
    let killer = DecoderKill::default();
    let mut source = VideoSource::open(&clip, &killer).unwrap();
    source.frame(0).unwrap();
    assert_eq!(killer.running(), 1, "a read starts one decoder");
    drop(source);
    assert_eq!(killer.running(), 0, "dropping the source kills and reaps its decoder");
}
