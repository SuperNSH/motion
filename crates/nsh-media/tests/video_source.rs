//! Frame-accurate reads. Frame k is the k-th presentation time ffprobe lists, the picture of frame k is the same
//! whether it is reached by reading forward or by seeking, and the clips here cover the timelines that broke the
//! old rate-based reader: dropped frames, a late start, an audio track from 0, 24000/1001 with B-frames.
//! The clips are lossless, so a pixel names the frame it came from.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use std::{
    thread,
    time::{Duration, Instant},
};

use nsh_media::{DecoderKill, Decoders, FrameSize, HARD_DECODER_CAP, VideoSource, code, ffmpeg_binary, probe_source};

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
    VideoSource::open(path, &DecoderKill::default()).expect("the clip opens")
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
    let error = probe_source(&dir.path().join("voice.wav"), &DecoderKill::default()).unwrap_err();
    assert_eq!(error.code(), code::NO_VIDEO_STREAM);
    assert!(error.to_string().contains("voice.wav has no video stream"), "{error}");
}

#[test]
fn a_missing_file_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = probe_source(&dir.path().join("absent.mov"), &DecoderKill::default()).unwrap_err();
    assert_eq!(error.code(), code::IO);
}

#[test]
fn the_pool_grows_past_its_limit_only_for_clips_one_frame_needs_and_ends_idle_ones() {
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
            assert!(killer.running() <= HARD_DECODER_CAP, "{} decoders run", killer.running());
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

#[test]
fn b_frames_without_presentation_times_are_read_on_the_decoder_timeline() {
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
            "testsrc=size=64x48:rate=30:duration=3",
            "-c:v",
            "mpeg4",
            "-bf",
            "2",
            "-q:v",
            "3",
            "bframes.avi",
        ],
    );
    let clip = dir.path().join("bframes.avi");
    let source = source(&clip);
    let pts = source.info().pts.clone();
    assert_eq!(pts.len(), 90, "the packets without a time do not shorten the list");
    assert!(pts.windows(2).all(|pair| pair[0] < pair[1]), "times increase");
    for (k, time) in pts.iter().enumerate() {
        assert_eq!(source.frame_index(*time), k, "frame {k} is shown at its own time");
    }
    assert_same_as_forward(&clip);
}

#[test]
fn open_gop_seeks_decode_from_the_keyframe_before_the_last_one() {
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
            "testsrc=size=64x48:rate=30:duration=3",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-x264-params",
            "open-gop=1:keyint=12:bframes=3",
            "-pix_fmt",
            "yuv420p",
            "open_gop.mp4",
        ],
    );
    let clip = dir.path().join("open_gop.mp4");
    let source = source(&clip);
    assert_eq!(source.info().keys, vec![0, 12, 24, 36, 48, 60, 72, 84], "a keyframe every 12 frames");
    assert_same_as_forward(&clip);
}

#[test]
fn attached_cover_art_is_not_the_video() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // The cover is video stream 1, flagged attached_pic; the picture is stream 0.
    ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=64x48:rate=30:duration=1",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x3060c0:s=32x32:d=1",
            "-map",
            "0:v",
            "-map",
            "1:v",
            "-c:v:0",
            "libx264",
            "-qp",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-c:v:1",
            "png",
            "-disposition:v:1",
            "attached_pic",
            "cover.mp4",
        ],
    );
    let source = source(&dir.path().join("cover.mp4"));
    assert_eq!(source.info().stream, 0, "the picture, not the cover");
    assert_eq!((source.info().width, source.info().frames()), (64, 30));
    assert_same_as_forward(&dir.path().join("cover.mp4"));

    ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=0x3060c0:s=32x32",
            "-frames:v",
            "1",
            "-c:v",
            "png",
            "-disposition:v",
            "attached_pic",
            "only_cover.mp4",
        ],
    );
    let error = probe_source(&dir.path().join("only_cover.mp4"), &DecoderKill::default()).unwrap_err();
    assert_eq!(error.code(), code::NO_VIDEO_STREAM, "a file with only cover art has no video");
}

#[test]
fn a_probe_is_listed_while_it_runs_and_a_cancel_ends_it() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // No packet has a time in an AVI with B-frames, so the probe lists the decoder's frames: slow enough to observe.
    ffmpeg(
        dir.path(),
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=640x360:rate=30:duration=120",
            "-c:v",
            "mpeg4",
            "-bf",
            "2",
            "-q:v",
            "3",
            "long.avi",
        ],
    );
    let clip = dir.path().join("long.avi");
    let killer = DecoderKill::default();
    let worker = {
        let killer = killer.clone();
        thread::spawn(move || probe_source(&clip, &killer))
    };
    let started = Instant::now();
    while killer.running() == 0 && !worker.is_finished() && started.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(2));
    }
    let listed = killer.running() > 0;
    killer.kill_all();
    let result = worker.join().expect("the probe thread ends");
    assert!(listed, "ffprobe was not listed while it ran");
    assert!(result.is_err(), "a killed probe is an error");
    assert_eq!(killer.running(), 0, "the killed ffprobe is unlisted");
}

#[test]
fn eight_clips_on_each_of_six_frames_start_eight_decoders_and_idle_ones_end() {
    if !have_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = variable_rate_clip(dir.path());
    let sources: Vec<VideoSource> = (0..8)
        .map(|index| {
            let copy = dir.path().join(format!("copy-{index}.mov"));
            std::fs::copy(&clip, &copy).unwrap();
            source(&copy)
        })
        .collect();
    let killer = DecoderKill::default();
    let mut pool = Decoders::new(killer.clone(), 6);
    for k in 0..6 {
        for clip in &sources {
            pool.frame(clip, k).unwrap();
        }
        pool.end_pass();
    }
    assert_eq!(pool.starts(), 8, "every clip keeps its decoder through the frames");
    assert_eq!(killer.running(), 8, "eight decoders run for eight clips in one frame");
    for _ in 0..31 {
        pool.end_pass();
    }
    assert_eq!(killer.running(), 0, "decoders no frame used for 30 passes are ended");
}
