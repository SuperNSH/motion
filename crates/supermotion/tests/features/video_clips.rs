use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use nsh_media::{DecoderKill, Decoders, HARD_DECODER_CAP, Hardware, VideoSource, ffmpeg_binary};
use supermotion::{FramesJob, RenderJob, render, render_frames};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;
const SCENE: &str = include_str!("../fixtures/video_clips/scene.tsx");

fn makes_animated_webp() -> bool {
    let lists = |table: &str, name: &str| {
        Command::new(ffmpeg_binary())
            .args(["-hide_banner", table])
            .output()
            .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).split_whitespace().any(|word| word == name))
    };
    lists("-decoders", "webp_anim") && lists("-encoders", "libwebp")
}

fn have_ffmpeg() -> bool {
    let available = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-clips-{name}-")).tempdir().expect("a temp dir")
}

fn colour(index: u32) -> [u8; 4] {
    [index as u8, 255 - index as u8, (index * 7 % 256) as u8, 255]
}

fn tagged(index: u32, clip: u32) -> [u8; 4] {
    [index as u8, 255 - index as u8, clip as u8, 255]
}

fn clip_index(pixel: [u8; 4]) -> u32 {
    assert_eq!(pixel, colour(u32::from(pixel[0])), "a pixel of the clip");
    u32::from(pixel[0])
}

fn lossless_clip(dir: &Path, name: &str, rate: u32, count: u32) -> PathBuf {
    lossless_clip_with(dir, name, rate, count, colour)
}

fn lossless_clip_with(dir: &Path, name: &str, rate: u32, count: u32, frame_colour: impl Fn(u32) -> [u8; 4]) -> PathBuf {
    let path = dir.join(name);
    let mut child = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{WIDTH}x{HEIGHT}"))
        .args(["-r", &rate.to_string(), "-i", "pipe:0", "-c:v", "qtrle"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ffmpeg starts");
    let mut stdin = child.stdin.take().expect("piped stdin");
    for index in 0..count {
        let frame: Vec<u8> = frame_colour(index).repeat((WIDTH * HEIGHT) as usize);
        stdin.write_all(&frame).expect("a frame is written");
    }
    drop(stdin);
    let output = child.wait_with_output().expect("ffmpeg ends");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    path
}

fn run_ffmpeg(args: &[&str]) {
    let status = Command::new(ffmpeg_binary()).args(["-v", "error", "-y"]).args(args).status().expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg {args:?} failed");
}

fn entry(dir: &Path, clip: &str, fps: u32, frames: u32, scene: &str, extra: &str) -> PathBuf {
    let source = SCENE
        .replace("__EXTRA__", extra)
        .replace("__CLIP__", clip)
        .replace("__SCENE__", scene)
        .replace("__FPS__", &fps.to_string())
        .replace("__FRAMES__", &frames.to_string());
    let path = dir.join("video.tsx");
    std::fs::write(&path, source).expect("the entry is written");
    path
}

fn video(props: &str) -> String {
    format!(r#"<Video src={{clip}} {props} style={{{{ width: 64, height: 48 }}}} />"#)
}

fn centre_pixels(entry: &Path, output: &Path, frames: u32) -> Vec<[u8; 4]> {
    let job = FramesJob::new(entry, output);
    render_frames(&job, |_| {}).expect("renders");
    (0..frames).map(|index| pixel_of(&output.join(format!("frame-{index:05}.png")))).collect()
}

fn pixel_of(path: &Path) -> [u8; 4] {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let index = (((info.height / 2) * info.width + info.width / 2) * 4) as usize;
    [buffer[index], buffer[index + 1], buffer[index + 2], buffer[index + 3]]
}

fn render_video(dir: &Path, name: &str, entry: &Path) -> PathBuf {
    let output = dir.join(name);
    let mut job = RenderJob::new(entry, &output);
    job.hardware = Hardware::Software;
    render(&job, |_| {}).expect("renders");
    output
}

fn audio_seconds(path: &Path) -> f64 {
    let output = Command::new(nsh_media::ffprobe_binary())
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&output.stdout).trim().parse().expect("an audio duration")
}

#[test]
fn read_ahead_shows_the_same_frames_as_a_synchronous_read_in_any_order() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("read-ahead");
    let path = lossless_clip(dir.path(), "clip.mov", 30, 90);
    let killer = DecoderKill::default();
    let source = VideoSource::open(&path, &killer).expect("the clip probes");
    let order: Vec<usize> = (0..30).chain((30..60).rev()).chain([61, 62, 5, 70, 71, 72, 4, 4]).collect();
    for ahead in [0, 6] {
        let mut decoders = Decoders::new(killer.clone(), 6).with_read_ahead(ahead);
        for &index in &order {
            let picture = decoders.frame(&source, index).expect("a frame");
            assert_eq!(picture.rgba().as_slice()[..4], colour(index as u32), "frame {index} with read-ahead {ahead}");
        }
    }
    assert_eq!(killer.running(), 0, "no decoder outlives its pool");
}

#[test]
fn seven_clips_each_keep_their_own_frame_under_the_decoder_cap() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("seven");
    let killer = DecoderKill::default();
    let sources: Vec<VideoSource> = (0..7)
        .map(|clip| {
            let path = lossless_clip_with(dir.path(), &format!("clip-{clip}.mov"), 30, 90, |index| tagged(index, clip));
            VideoSource::open(&path, &killer).expect("the clip probes")
        })
        .collect();
    let mut decoders = Decoders::new(killer.clone(), 6);
    for step in 0..40usize {
        for (clip, source) in sources.iter().enumerate() {
            let index = step * 2;
            let picture = decoders.frame(source, index).expect("a frame");
            assert_eq!(picture.rgba().as_slice()[..4], tagged(index as u32, clip as u32), "clip {clip} frame {index}");
        }
        decoders.end_pass();
        assert!(killer.running() <= HARD_DECODER_CAP, "{} decoders run", killer.running());
    }
    drop(decoders);
    assert_eq!(killer.running(), 0, "no decoder outlives the pool");
}

#[test]
fn a_reverse_clip_shows_its_frames_from_the_last_one_back() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("reverse");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &video("reverse trimEnd={2}"), "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in shown.iter().enumerate() {
        assert_eq!(clip_index(*pixel), 59 - frame as u32, "composition frame {frame}");
    }
}

#[test]
fn a_reverse_loop_runs_its_span_backwards_on_every_pass() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("reverse-loop");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 75, &video("muted reverse loop trimEnd={1}"), "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 75);
    for (frame, pixel) in shown.iter().enumerate() {
        assert_eq!(clip_index(*pixel), 29 - (frame as u32 % 30), "composition frame {frame}");
    }
}
#[test]
fn a_looped_clip_repeats_its_trim_every_pass() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loop");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 45, &video("muted loop trimEnd={1}"), "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 45);
    for (frame, pixel) in shown.iter().enumerate() {
        assert_eq!(clip_index(*pixel), frame as u32 % 30, "composition frame {frame}");
    }
}

#[test]
fn a_playback_rate_function_advances_the_clip_by_its_whole_frames() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("rate-function");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let scene = video("muted playbackRate={(frame) => (frame < 30 ? 1 : 0.5)}");
    let entry = entry(dir.path(), "clip.mov", 30, 60, &scene, "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 60);
    for (frame, pixel) in shown.iter().enumerate().take(30) {
        assert_eq!(clip_index(*pixel), frame as u32, "composition frame {frame} plays at full speed");
    }
    for (frame, pixel) in shown.iter().enumerate().skip(30) {
        let expected = 30 + (frame as u32 - 30) / 2;
        assert_eq!(clip_index(*pixel), expected, "composition frame {frame} plays at half speed");
    }
}

#[test]
fn a_playback_rate_function_in_a_trimmed_sequence_reads_the_rate_at_each_local_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("rate-function-trim");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let scene = format!(
        "<Sequence trimBefore={{20}} durationInFrames={{20}}>{}</Sequence>",
        video("muted playbackRate={(frame) => (frame < 30 ? 1 : 0.5)}")
    );
    let entry = entry(dir.path(), "clip.mov", 30, 20, &scene, "import { Sequence } from \"supermotion\";");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 20);
    for (frame, pixel) in shown.iter().enumerate() {
        let local = 20 + frame as u32;
        let expected = if local <= 30 { local } else { 30 + (local - 30) / 2 };
        assert_eq!(clip_index(*pixel), expected, "composition frame {frame} is local frame {local}");
    }
}

#[test]
fn freeze_at_holds_the_clip_frame_of_that_frame() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("freeze");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &video("muted freezeAt={10}"), "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 30);
    for (frame, pixel) in shown.iter().enumerate() {
        assert_eq!(clip_index(*pixel), frame.min(10) as u32, "composition frame {frame}");
    }
}

#[test]
fn a_looped_clip_with_sound_plays_one_clip_of_sound_per_pass() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loop-sound");
    let clip = dir.path().join("tone.mp4");
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=64x48:rate=30:duration=1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=1",
        "-c:a",
        "aac",
        "-shortest",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        clip.to_str().expect("a UTF-8 path"),
    ]);
    let entry = entry(dir.path(), "tone.mp4", 30, 90, &video("loop"), "");
    let output = render_video(dir.path(), "out.mp4", &entry);
    let seconds = audio_seconds(&output);
    assert!(seconds > 2.9, "the sound covers all three seconds, not {seconds} s");
}

fn animation(dir: &Path, name: &str, codec: &[&str]) {
    let path = dir.join(name);
    let path = path.to_str().expect("a UTF-8 path");
    let mut args = vec![
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=64x48:r=10:d=0.5",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=64x48:r=10:d=0.5",
        "-filter_complex",
        "[0:v][1:v]concat=n=2:v=1:a=0",
    ];
    args.extend_from_slice(codec);
    args.push(path);
    run_ffmpeg(&args);
}

#[test]
fn an_animated_image_shows_each_frame_for_its_delay() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("animated");
    lossless_clip(dir.path(), "clip.mov", 30, 30);
    let formats: [(&str, &[&str]); 3] = [
        ("anim.gif", &["-loop", "0"]),
        ("anim.webp", &["-c:v", "libwebp", "-lossless", "1", "-loop", "0"]),
        ("anim.apng", &["-f", "apng"]),
    ];
    for (name, codec) in formats {
        if name == "anim.webp" && !makes_animated_webp() {
            continue;
        }
        animation(dir.path(), name, codec);
        let scene = format!(r#"<AnimatedImage src="./{name}" style={{{{ width: 64, height: 48 }}}} />"#);
        let entry = entry(dir.path(), "clip.mov", 30, 30, &scene, "");
        let shown = centre_pixels(&entry, &dir.path().join(format!("frames-{name}")), 30);
        for (frame, pixel) in shown.iter().enumerate() {
            let (red, blue) = (pixel[0] > 200 && pixel[2] < 60, pixel[2] > 150 && pixel[0] < 60);
            if frame < 15 {
                assert!(red, "{name}: composition frame {frame} shows the red delay: {pixel:?}");
            } else {
                assert!(blue, "{name}: composition frame {frame} shows the blue delay: {pixel:?}");
            }
        }
    }
}
#[test]
fn an_animated_image_rejects_a_file_that_is_not_animated() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("not-animated");
    lossless_clip(dir.path(), "clip.mov", 30, 30);
    let entry = entry(dir.path(), "clip.mov", 30, 30, r#"<AnimatedImage src={clip} />"#, "");
    let error = render(&RenderJob::new(&entry, dir.path().join("out.mov")), |_| {}).unwrap_err();
    assert!(error.to_string().contains("<AnimatedImage>"), "{error}");
}

#[test]
fn a_loop_wraps_on_its_frame_boundaries_for_any_span() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loop-span");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 100, &video("muted loop trimEnd={0.8}"), "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 100);
    for (frame, pixel) in shown.iter().enumerate() {
        assert_eq!(clip_index(*pixel), frame as u32 % 24, "composition frame {frame}");
    }
}

#[test]
fn a_loop_trim_past_the_clip_end_is_rejected() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("loop-past-end");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    let entry = entry(dir.path(), "clip.mov", 30, 30, &video("muted loop trimEnd={5}"), "");
    let error = render(&RenderJob::new(&entry, dir.path().join("out.mov")), |_| {}).unwrap_err();
    assert!(error.to_string().contains("trimEnd 5"), "{error}");
}

#[test]
fn a_volume_curve_with_many_corners_renders_within_the_envelope_limit() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("volume-curve");
    lossless_clip(dir.path(), "clip.mov", 30, 100);
    let scene = video("volume={(frame) => 0.5 + 0.5 * Math.sin(frame / 2)}");
    let entry = entry(dir.path(), "clip.mov", 30, 100, &scene, "");
    let output = render_video(dir.path(), "out.mp4", &entry);
    assert!(output.is_file(), "the video is written");
}

#[test]
fn a_cancel_fails_the_reads_still_pending() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("cancel");
    let path = lossless_clip(dir.path(), "clip.mov", 30, 90);
    let killer = DecoderKill::default();
    let source = VideoSource::open(&path, &killer).expect("the clip probes");
    let mut decoders = Decoders::new(killer.clone(), 6);
    decoders.frame(&source, 0).expect("the first frame");
    killer.kill_all();
    assert!(decoders.frame(&source, 0).is_err(), "a cached frame fails after the cancel");
    assert!(decoders.frame(&source, 1).is_err(), "a prefetched frame fails after the cancel");
    assert!(decoders.frame(&source, 20).is_err(), "a read after the cancel fails");
    drop(decoders);
    assert_eq!(killer.running(), 0, "no decoder outlives the cancel");
}

#[test]
fn idle_clips_give_way_when_a_pass_needs_other_clips() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("eviction");
    let killer = DecoderKill::default();
    let sources: Vec<VideoSource> = (0..5)
        .map(|clip| {
            let path = lossless_clip_with(dir.path(), &format!("clip-{clip}.mov"), 30, 60, |index| tagged(index, clip));
            VideoSource::open(&path, &killer).expect("the clip probes")
        })
        .collect();
    let limit = 2;
    let mut decoders = Decoders::new(killer.clone(), limit);
    for pass in 0..20usize {
        for clip in [pass % 5, (pass + 1) % 5] {
            let picture = decoders.frame(&sources[clip], pass).expect("a frame");
            assert_eq!(picture.rgba().as_slice()[..4], tagged(pass as u32, clip as u32), "clip {clip} at pass {pass}");
        }
        decoders.end_pass();
        assert!(killer.running() <= 2 * limit, "pass {pass}: {} decoders run", killer.running());
    }
    assert!(decoders.starts() >= 20, "the pool restarted {} decoders", decoders.starts());
    drop(decoders);
    assert_eq!(killer.running(), 0, "no decoder outlives the pool");
}

#[test]
fn a_decoder_reused_for_another_clip_does_not_show_the_first_clips_frames() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("reused-reader");
    let killer = DecoderKill::default();
    let open = |clip: u32| {
        let path = lossless_clip_with(dir.path(), &format!("clip-{clip}.mov"), 30, 60, |index| tagged(index, clip));
        VideoSource::open(&path, &killer).expect("the clip probes")
    };
    let (first, second) = (open(0), open(1));
    let mut decoders = Decoders::new(killer.clone(), 1);
    for pass in 0..4u32 {
        let (clip, source) = if pass % 2 == 0 { (0, &first) } else { (1, &second) };
        let picture = decoders.frame(source, 0).expect("a frame");
        assert_eq!(picture.rgba().as_slice()[..4], tagged(0, clip), "pass {pass} reads clip {clip}");
        decoders.end_pass();
    }
    drop(decoders);
    assert_eq!(killer.running(), 0, "no decoder outlives the pool");
}

#[test]
fn a_clip_with_long_gops_shows_each_frame_in_any_order() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("gop");
    let raw = lossless_clip(dir.path(), "raw.mov", 30, 90);
    let path = dir.path().join("gop.mp4");
    run_ffmpeg(&[
        "-i",
        raw.to_str().expect("a UTF-8 path"),
        "-c:v",
        "libx264",
        "-qp",
        "0",
        "-pix_fmt",
        "yuv444p",
        "-g",
        "40",
        "-keyint_min",
        "40",
        "-sc_threshold",
        "0",
        "-bf",
        "2",
        path.to_str().expect("a UTF-8 path"),
    ]);
    let killer = DecoderKill::default();
    let source = VideoSource::open(&path, &killer).expect("the clip probes");
    let keys = &source.info().keys;
    assert!(keys.len() >= 2 && keys.windows(2).all(|pair| pair[1] - pair[0] > 30), "keyframes {keys:?}");
    let order: Vec<usize> = (0..90).chain((0..90).rev()).chain([65, 3, 44, 89]).collect();
    let mut decoders = Decoders::new(killer.clone(), 6);
    for index in order {
        let picture = decoders.frame(&source, index).expect("a frame");
        let red = picture.rgba().as_slice()[0];
        assert!(i32::from(red).abs_diff(index as i32) <= 3, "frame {index} shows red {red}");
    }
}

fn held_colour(seconds: f64) -> &'static str {
    const SPAN: f64 = 0.12 + 0.12 + 0.6 + 0.04;
    let within = seconds % SPAN;
    if within < 0.12 {
        "red"
    } else if within < 0.24 {
        "blue"
    } else {
        "green"
    }
}

fn colour_name(pixel: [u8; 4]) -> &'static str {
    let [red, green, blue, _] = pixel;
    if red > 200 && green < 60 && blue < 60 {
        "red"
    } else if red < 60 && green < 60 && blue > 200 {
        "blue"
    } else if red < 60 && green > 200 && blue < 60 {
        "green"
    } else {
        panic!("{pixel:?} is none of the frame colours")
    }
}

#[test]
fn an_animated_image_wraps_after_its_last_frame_is_held_for_its_own_delay() {
    if !have_ffmpeg() || !makes_animated_webp() {
        return;
    }
    let dir = scratch("held-last-frame");
    lossless_clip(dir.path(), "clip.mov", 30, 60);
    for (name, hex) in [("red.png", "0xff0000"), ("blue.png", "0x0000ff"), ("green.png", "0x00ff00")] {
        let source_colour = format!("color=c={hex}:s={WIDTH}x{HEIGHT}");
        let frame = dir.path().join(name);
        run_ffmpeg(&["-f", "lavfi", "-i", &source_colour, "-frames:v", "1", frame.to_str().expect("a UTF-8 path")]);
    }
    let list = dir.path().join("hold.txt");
    std::fs::write(
        &list,
        "file 'red.png'\nduration 0.12\nfile 'blue.png'\nduration 0.12\nfile 'green.png'\nduration 0.6\nfile 'green.png'\n",
    )
    .expect("the list is written");
    let webp = dir.path().join("hold.webp");
    // why: ffmpeg gives the repeated last file the default 1/25 s frame duration, which is the final packet's delay.
    run_ffmpeg(&[
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        list.to_str().expect("a UTF-8 path"),
        "-c:v",
        "libwebp",
        "-lossless",
        "1",
        "-loop",
        "0",
        "-fps_mode",
        "passthrough",
        webp.to_str().expect("a UTF-8 path"),
    ]);
    let scene = r#"<AnimatedImage src="./hold.webp" style={{ width: 64, height: 48 }} />"#.to_string();
    let entry = entry(dir.path(), "clip.mov", 30, 60, &scene, "");
    let shown = centre_pixels(&entry, &dir.path().join("frames"), 60);
    for (frame, pixel) in shown.iter().enumerate() {
        assert_eq!(colour_name(*pixel), held_colour(frame as f64 / 30.0), "composition frame {frame}");
    }
}

#[test]
fn clips_of_one_file_at_different_times_keep_their_own_decoders() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("apart");
    let killer = DecoderKill::default();
    let path = lossless_clip(dir.path(), "clip.mov", 30, 240);
    let source = VideoSource::open(&path, &killer).expect("the clip probes");
    let mut decoders = Decoders::new(killer, 4);
    for pass in 0..60usize {
        for index in [100 + pass, pass, 239 - pass] {
            let picture = decoders.frame(&source, index).expect("a frame");
            assert_eq!(clip_index(picture.rgba().as_slice()[..4].try_into().expect("a pixel")), index as u32);
        }
        decoders.end_pass();
    }
    assert!(decoders.starts() <= 5, "the pool started {} decoders", decoders.starts());
}
