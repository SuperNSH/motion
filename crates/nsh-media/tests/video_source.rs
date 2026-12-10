//! Frame-accurate reads. Frame k is the k-th presentation time ffprobe lists, the picture of frame k is the same
//! whether it is reached by reading forward or by seeking, and the clips here cover the timelines that broke the
//! old rate-based reader: dropped frames, a late start, an audio track from 0, 24000/1001 with B-frames.
//! The clips are lossless, so a pixel names the frame it came from.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use nsh_media::{DecoderKill, Decoders, FrameSize, VideoSource, code, ffmpeg_binary, probe_source};

fn have_ffmpeg() -> bool {
    let available = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

/// Runs ffmpeg with `args` in `dir`, failing the test with its stderr.
fn ffmpeg(dir: &Path, args: &[&str]) {
    let output = Command::new(ffmpeg_binary())
        .current_dir(dir)
        .args(["-v", "error", "-y"])
        .args(args)
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "ffmpeg {args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
}

/// The colour of source frame `index`: distinct for every index below 128 in red.
fn colour(index: u32) -> [u8; 4] {
    [(index * 2) as u8, 255 - (index * 2) as u8, (index * 5 % 256) as u8, 255]
}

/// A 64 x 48 clip at `rate`: 90 frames of `colour`, of which every seventh (from the fourth) is dropped, so the
/// frame times have gaps. Frames are kept with their own times (passthrough).
fn variable_rate_clip(dir: &Path) -> PathBuf {
    let filter = "geq=r='mod(N*2\\,256)':g='255-mod(N*2\\,256)':b='mod(N*5\\,256)',select='not(eq(mod(n\\,7)\\,3))'";
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("color=c=black:s=64x48:r=30:d=3,format=rgb24,{filter}"),
            "-fps_mode",
            "passthrough",
            "-c:v",
            "qtrle",
            "vfr.mov",
        ],
    );
    dir.join("vfr.mov")
}

/// The source indices kept by `variable_rate_clip`.
fn kept_indices() -> Vec<u32> {
    (0..90).filter(|index| index % 7 != 3).collect()
}

fn source(path: &Path) -> VideoSource {
    VideoSource::open(path).expect("the clip opens")
}

/// Every frame of `source`, read forward through one pool.
fn read_forward(source: &VideoSource) -> Vec<Vec<u8>> {
    let mut pool = Decoders::new(DecoderKill::default(), 6);
    (0..source.info().frames()).map(|k| pool.frame(source, k).expect("a frame").rgba().as_ref().clone()).collect()
}

/// Frame `k` read by a fresh pool: a seek, with nothing read before it.
fn seek_to(source: &VideoSource, k: usize) -> Vec<u8> {
    let mut pool = Decoders::new(DecoderKill::default(), 6);
    pool.frame(source, k).expect("a frame").rgba().as_ref().clone()
}

fn first_pixel(rgba: &[u8]) -> [u8; 4] {
    [rgba[0], rgba[1], rgba[2], rgba[3]]
}

fn assert_same_as_forward(path: &Path) {
    let source = source(path);
    let forward = read_forward(&source);
    assert_eq!(forward.len(), source.info().frames());
    for (k, read) in forward.iter().enumerate() {
        assert!(seek_to(&source, k) == *read, "frame {k} of {} differs between a seek and a read", path.display());
    }
}

#[test]
fn a_variable_rate_clip_is_read_by_its_own_frame_times() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = variable_rate_clip(dir.path());
    let source = source(&clip);
    assert_eq!(source.info().frames(), kept_indices().len(), "the dropped frames are not frames");
    let forward = read_forward(&source);
    for (k, picture) in forward.iter().enumerate() {
        assert_eq!(first_pixel(picture), colour(kept_indices()[k]), "frame {k}");
    }
    assert_same_as_forward(&clip);
    // Frame 8 is source frame 9, shown from 0.3 s; a time of 0.33 s is still inside it.
    assert_eq!(source.frame_index(0.33), 8);
}

#[test]
fn a_clip_with_an_audio_track_from_zero_and_a_late_video_start_seeks_exactly() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    variable_rate_clip(dir.path());
    ffmpeg(
        dir.path(),
        &[
            "-itsoffset",
            "0.5",
            "-i",
            "vfr.mov",
            "-f",
            "lavfi",
            "-i",
            "sine=d=3.5",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-shortest",
            "late_start.mov",
        ],
    );
    let clip = dir.path().join("late_start.mov");
    assert!(source(&clip).info().has_audio);
    assert!((source(&clip).info().start_time).abs() < 1e-9, "audio from zero keeps the file's start at zero");
    assert!((source(&clip).info().pts[0] - 0.5).abs() < 1e-6, "the video starts at 0.5 s");
    assert_same_as_forward(&clip);
}

#[test]
fn a_file_whose_timeline_starts_late_seeks_exactly() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    variable_rate_clip(dir.path());
    ffmpeg(dir.path(), &["-itsoffset", "0.5", "-i", "vfr.mov", "-c", "copy", "shifted.mov"]);
    let clip = dir.path().join("shifted.mov");
    let info = source(&clip).info().clone();
    assert!((info.start_time - 0.5).abs() < 1e-6, "every stream starts at 0.5 s, so the file does too");
    assert_same_as_forward(&clip);
}

#[test]
fn b_frames_at_24000_over_1001_seek_to_the_same_pictures_as_reading() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x48:r=24000/1001:d=4,format=rgb24,geq=r='mod(N\\,32)*8':g='mod(N\\,32)*8':b='mod(N\\,32)*8'",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-bf",
            "3",
            "-pix_fmt",
            "yuv420p",
            "bframes.mp4",
        ],
    );
    let clip = dir.path().join("bframes.mp4");
    let source = source(&clip);
    assert_eq!(source.info().frames(), 96);
    let forward = read_forward(&source);
    for (k, picture) in forward.iter().enumerate() {
        let gray = first_pixel(picture)[0] as i32;
        assert!((gray - (k as i32 % 32) * 8).abs() <= 3, "frame {k} is gray {gray}");
    }
    assert_same_as_forward(&clip);
}

#[test]
fn a_hd_clip_without_tags_is_decoded_with_bt709_as_players_do() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // The colour 224,48,32 in BT.709 limited-range YUV, written as raw planes so that no colour tag reaches the encoder.
    ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=0xE03020:s=1280x720:r=30:d=0.2",
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            "-f",
            "rawvideo",
            "hd709.yuv",
        ],
    );
    ffmpeg(
        dir.path(),
        &[
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv420p",
            "-s",
            "1280x720",
            "-r",
            "30",
            "-i",
            "hd709.yuv",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "untagged.mp4",
        ],
    );
    let clip = dir.path().join("untagged.mp4");
    let source = source(&clip);
    assert!(source.info().untagged_hd, "no colour tag at 720 lines");
    let picture = Decoders::new(DecoderKill::default(), 2).frame(&source, 0).unwrap();
    assert_eq!((picture.width(), picture.height()), (1280, 720), "the filter keeps the size");
    let [r, g, b, _] = first_pixel(picture.rgba());
    for (channel, (got, want)) in [r, g, b].into_iter().zip([224u8, 48, 32]).enumerate() {
        assert!((i32::from(got) - i32::from(want)).abs() <= 3, "channel {channel}: {got} is not within 3 of {want}");
    }
}

#[test]
fn a_sample_aspect_ratio_stretches_the_picture_to_its_display_width() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    ffmpeg(
        dir.path(),
        &["-f", "lavfi", "-i", "color=c=0x404080:s=64x32:r=30:d=0.2", "-vf", "setsar=2", "-c:v", "qtrle", "sar.mov"],
    );
    let source = source(&dir.path().join("sar.mov"));
    assert_eq!((source.info().width, source.info().height), (128, 32));
    let picture = Decoders::new(DecoderKill::default(), 1).frame(&source, 0).unwrap();
    assert_eq!((picture.width(), picture.height()), (128, 32));
    assert_eq!(picture.rgba().len(), FrameSize::new(128, 32).rgba_len());
}

#[test]
fn each_frame_is_its_own_picture_and_a_past_the_end_request_holds_the_last() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = variable_rate_clip(dir.path());
    let source = source(&clip);
    let mut pool = Decoders::new(DecoderKill::default(), 6);
    for k in [0usize, 1, 2, 10, 9, 0, 40, 9] {
        let picture = pool.frame(&source, k).unwrap();
        assert_eq!(first_pixel(picture.rgba()), colour(kept_indices()[k]), "frame {k}");
    }
    let last = pool.frame(&source, 999).unwrap();
    assert_eq!(first_pixel(last.rgba()), colour(*kept_indices().last().unwrap()));
}

#[test]
fn a_held_frame_shares_its_bytes() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = variable_rate_clip(dir.path());
    let source = source(&clip);
    let mut pool = Decoders::new(DecoderKill::default(), 6);
    let first = pool.frame(&source, 3).unwrap();
    let again = pool.frame(&source, 3).unwrap();
    assert!(std::sync::Arc::ptr_eq(first.rgba(), again.rgba()), "a repeated frame is the same allocation");
}

#[test]
fn a_file_without_video_is_a_typed_error_that_names_it() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    ffmpeg(dir.path(), &["-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono", "-t", "0.1", "voice.wav"]);
    let error = probe_source(&dir.path().join("voice.wav")).unwrap_err();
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
fn the_pool_runs_no_more_decoders_than_its_limit_and_ends_them_when_idle() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = variable_rate_clip(dir.path());
    let killer = DecoderKill::default();
    let sources: Vec<VideoSource> = (0..3)
        .map(|index| {
            let copy = dir.path().join(format!("copy-{index}.mov"));
            std::fs::copy(&clip, &copy).unwrap();
            source(&copy)
        })
        .collect();
    let mut pool = Decoders::new(killer.clone(), 2);
    for k in 0..6 {
        for source in &sources {
            pool.frame(source, k).unwrap();
            assert!(killer.running() <= 2, "{} decoders run", killer.running());
        }
    }
    for _ in 0..40 {
        pool.end_pass();
    }
    assert_eq!(killer.running(), 0, "decoders unused for 30 passes are ended");
}

#[test]
fn dropping_the_pool_stops_and_unregisters_its_decoders() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = variable_rate_clip(dir.path());
    let source = source(&clip);
    let killer = DecoderKill::default();
    let mut pool = Decoders::new(killer.clone(), 6);
    pool.frame(&source, 0).unwrap();
    assert_eq!(killer.running(), 1, "a read starts one decoder");
    drop(pool);
    assert_eq!(killer.running(), 0, "dropping the pool ends its decoders");
}
