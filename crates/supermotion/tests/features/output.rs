use std::{
    path::{Path, PathBuf},
    process::Command,
};

use nsh_media::{Backend, Codec, Preset, ffmpeg_binary, media_info, probe};
use supermotion::{
    Crop, Extensions, FrameRange, FramesJob, ImageFormat, RenderJob, StillJob, render, render_audio, render_frames,
    render_still, scale_to,
};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/output").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-output-{name}-")).tempdir().expect("a temp dir")
}

fn reads_animated_webp() -> bool {
    Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-decoders"])
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).split_whitespace().any(|word| word == "webp_anim"))
}

fn ffmpeg_lists(name: &str) -> bool {
    let Ok(output) = Command::new(ffmpeg_binary()).args(["-hide_banner", "-encoders"]).output() else {
        eprintln!("skipping: ffmpeg is not available");
        return false;
    };
    let listed = String::from_utf8_lossy(&output.stdout).split_whitespace().any(|word| word == name);
    if !listed {
        eprintln!("skipping: this ffmpeg has no {name} encoder");
    }
    listed
}

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the directory")
        .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn write_tone(path: &Path, seconds: u32) {
    let rate = 48_000u32;
    let mut data = Vec::new();
    for sample in 0..rate * seconds {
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

fn sound_job(dir: &Path, output: &str) -> RenderJob {
    std::fs::copy(fixture("sound.tsx"), dir.join("sound.tsx")).expect("the composition");
    write_tone(&dir.join("tone.wav"), 1);
    RenderJob::new(dir.join("sound.tsx"), dir.join(output))
}

#[test]
fn every_nth_frame_is_written_and_named_by_its_composition_frame() {
    let dir = scratch("every");
    let out = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("clip.tsx"), &out);
    job.every = 3;
    let summary = render_frames(&job, |_| {}).expect("renders");
    assert_eq!(listing(&out), ["frame-00000.png", "frame-00003.png", "frame-00006.png", "frame-00009.png"]);
    assert_eq!(summary.frames, 4);
}

#[test]
fn every_nth_frame_of_a_range_keeps_the_composition_numbers() {
    let dir = scratch("every-range");
    let out = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("clip.tsx"), &out);
    job.frames = Some(FrameRange::new(3, 8).expect("a range").into());
    job.every = 3;
    render_frames(&job, |_| {}).expect("renders");
    assert_eq!(listing(&out), ["frame-00003.png", "frame-00006.png"]);
}

#[test]
fn an_every_that_selects_no_frame_of_the_range_is_refused_before_anything_is_written() {
    let dir = scratch("every-none");
    let out = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("clip.tsx"), &out);
    job.frames = Some(FrameRange::new(1, 2).expect("a range").into());
    job.every = 5;
    let error = render_frames(&job, |_| {}).expect_err("no frame of the range is a multiple of 5");
    assert!(error.to_string().contains("--every 5 selects no frame of the range 1-2"), "{error}");
    assert!(!out.exists(), "no directory is created");
}

#[test]
fn a_frame_pattern_names_the_files() {
    let dir = scratch("pattern");
    let out = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("clip.tsx"), &out);
    job.frames = Some(FrameRange::new(0, 1).expect("a range").into());
    job.frame_pattern = Some("shot-%02d.png".to_owned());
    render_frames(&job, |_| {}).expect("renders");
    assert_eq!(listing(&out), ["shot-00.png", "shot-01.png"]);
}

#[test]
fn a_frame_pattern_with_the_wrong_extension_is_refused_before_rendering() {
    let dir = scratch("bad-pattern");
    let out = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("clip.tsx"), &out);
    job.frame_pattern = Some("frame.jpg".to_owned());
    assert!(render_frames(&job, |_| {}).is_err());
    assert!(!out.exists());
}

#[test]
fn webp_frames_are_webp_files() {
    if !ffmpeg_lists("libwebp") {
        return;
    }
    let dir = scratch("webp-frames");
    let out = dir.path().join("frames");
    let mut job = FramesJob::new(fixture("clip.tsx"), &out);
    job.frames = Some(FrameRange::new(0, 0).expect("a range").into());
    job.format = ImageFormat::WebP { quality: 90 };
    render_frames(&job, |_| {}).expect("renders");
    let bytes = std::fs::read(out.join("frame-00000.webp")).expect("the WebP frame");
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WEBP");
}

#[test]
fn a_crop_keeps_the_same_pixels_as_the_full_frame() {
    let dir = scratch("crop");
    let full = dir.path().join("full.png");
    let cropped = dir.path().join("cropped.png");
    let mut job = StillJob::new(fixture("clip.tsx"), &full);
    job.frame = 5;
    render_still(&job).expect("renders the full frame");
    let mut job = StillJob::new(fixture("clip.tsx"), &cropped);
    job.frame = 5;
    job.crop = Some(Crop::new(16, 18, 8, 4));
    render_still(&job).expect("renders the crop");
    let (full_width, _, full_pixels) = decode_png(&full);
    let (width, height, pixels) = decode_png(&cropped);
    assert_eq!((width, height), (8, 4));
    let mut colours: Vec<&[u8]> = pixels.chunks(4).collect();
    colours.sort();
    colours.dedup();
    assert!(colours.len() >= 3, "the crop straddles the bar's edge and the stripe: {colours:?}");
    for row in 0..4usize {
        for column in 0..8usize {
            let inside = (row * 8 + column) * 4;
            let source = ((row + 18) * full_width as usize + column + 16) * 4;
            assert_eq!(&pixels[inside..inside + 4], &full_pixels[source..source + 4], "pixel {column},{row}");
        }
    }
}

#[test]
fn a_crop_outside_the_frame_fails_before_a_file_is_written() {
    let dir = scratch("bad-crop");
    let out = dir.path().join("crop.png");
    let mut job = StillJob::new(fixture("clip.tsx"), &out);
    job.crop = Some(Crop::new(60, 0, 10, 10));
    let error = render_still(&job).expect_err("the crop leaves the frame");
    assert!(error.to_string().contains("does not fit"), "{error}");
    assert!(!out.exists());
}

#[test]
fn size_keeps_the_proportions_and_scales_the_frame() {
    let entry = fixture("clip.tsx");
    let scale = scale_to(&entry, None, &Extensions::default(), 1280, 720).expect("16:9 scales");
    assert!((scale - 20.0).abs() < 1e-4, "{scale}");
    let error = scale_to(&entry, None, &Extensions::default(), 1280, 1080).expect_err("4:3 is refused");
    assert!(error.to_string().contains("proportions"), "{error}");
    let dir = scratch("size");
    let out = dir.path().join("big.png");
    let mut job = StillJob::new(entry, &out);
    job.scale = scale;
    render_still(&job).expect("renders");
    let (width, height, _) = decode_png(&out);
    assert_eq!((width, height), (1280, 720));
}

#[test]
fn an_audio_file_holds_the_sound_and_nothing_else() {
    if !ffmpeg_lists("aac") {
        return;
    }
    let dir = scratch("audio");
    for name in ["m4a", "wav"] {
        let job = sound_job(dir.path(), &format!("sound.{name}"));
        let summary = render_audio(&job).expect("writes the audio");
        assert!((summary.duration_s - 1.0).abs() < 0.01, "{}", summary.duration_s);
        let info = media_info(dir.path().join(format!("sound.{name}"))).expect("probes");
        assert!(info.has_audio && !info.has_video, "{name}");
    }
}

#[test]
fn an_audio_output_is_refused_by_the_video_render() {
    let dir = scratch("audio-refused");
    let error = render(&RenderJob::new(fixture("clip.tsx"), dir.path().join("clip.wav")), |_| {})
        .expect_err("a WAV is not a video");
    assert!(error.to_string().contains("render_audio"), "{error}");
}

#[test]
fn muted_drops_the_sound_and_unmuted_keeps_it() {
    if !ffmpeg_lists("libx264") {
        return;
    }
    let dir = scratch("muted");
    let mut job = sound_job(dir.path(), "muted.mp4");
    job.encoding.muted = true;
    render(&job, |_| {}).expect("renders");
    let info = media_info(dir.path().join("muted.mp4")).expect("probes");
    assert!(info.has_video && !info.has_audio);
    job.encoding.muted = false;
    job.output = dir.path().join("sound.mp4");
    render(&job, |_| {}).expect("renders");
    let info = media_info(dir.path().join("sound.mp4")).expect("probes");
    assert!(info.has_video && info.has_audio);
}

#[test]
fn av1_writes_an_mkv_that_probes_as_av1() {
    if !ffmpeg_lists("libsvtav1") && !ffmpeg_lists("libaom-av1") {
        return;
    }
    let dir = scratch("av1");
    let out = dir.path().join("clip.mkv");
    let mut job = RenderJob::new(fixture("clip.tsx"), &out);
    job.codec = Codec::Av1;
    job.scale = 2.0;
    job.encoding.preset = Some(Preset::UltraFast);
    render(&job, |_| {}).expect("renders");
    let info = probe(&out).expect("probes");
    assert_eq!(info.codec, "av1");
    assert_eq!(info.frames, 12);
}

#[test]
fn animated_webp_and_apng_keep_every_frame() {
    if !ffmpeg_lists("libwebp_anim") || !ffmpeg_lists("apng") {
        return;
    }
    let dir = scratch("animated");
    for (codec, name) in [(Codec::WebpAnim, "clip.webp"), (Codec::Apng, "clip.apng")] {
        if codec == Codec::WebpAnim && !reads_animated_webp() {
            continue;
        }
        let out = dir.path().join(name);
        let mut job = RenderJob::new(fixture("clip.tsx"), &out);
        job.codec = codec;
        job.encoding.loop_count = Some(0);
        render(&job, |_| {}).expect("renders");
        assert_eq!(probe(&out).expect("probes").frames, 12, "{name}");
    }
}

#[test]
fn animated_loop_counts_are_plays_in_each_format() {
    let dir = scratch("loop-plays");
    let out = dir.path().join("loop.gif");
    let mut job = RenderJob::new(fixture("clip.tsx"), &out);
    job.codec = Codec::Gif;
    if ffmpeg_lists("gif") {
        job.encoding.loop_count = Some(1);
        render(&job, |_| {}).expect("renders");
        let once = std::fs::read(&out).expect("the GIF");
        assert!(!once.windows(11).any(|window| window == b"NETSCAPE2.0"), "one play writes no loop block");
        job.encoding.loop_count = Some(3);
        render(&job, |_| {}).expect("renders");
        let thrice = std::fs::read(&out).expect("the GIF");
        assert!(
            thrice.windows(15).any(|window| window == b"NETSCAPE2.0\x03\x01\x02\x00"),
            "three plays are two repeats"
        );
    }
    if ffmpeg_lists("apng") {
        let out = dir.path().join("loop.apng");
        job.output = out.clone();
        job.codec = Codec::Apng;
        job.encoding.loop_count = Some(3);
        render(&job, |_| {}).expect("renders");
        let bytes = std::fs::read(&out).expect("the APNG");
        let chunk = bytes.windows(4).position(|window| window == b"acTL").expect("an acTL chunk");
        assert_eq!(&bytes[chunk + 8..chunk + 12], &3u32.to_be_bytes(), "acTL plays");
    }
    if ffmpeg_lists("libwebp_anim") {
        let out = dir.path().join("loop.webp");
        job.output = out.clone();
        job.codec = Codec::WebpAnim;
        job.encoding.loop_count = Some(3);
        render(&job, |_| {}).expect("renders");
        let bytes = std::fs::read(&out).expect("the WebP");
        let chunk = bytes.windows(4).position(|window| window == b"ANIM").expect("an ANIM chunk");
        assert_eq!(&bytes[chunk + 12..chunk + 14], &3u16.to_le_bytes(), "ANIM loop count");
    }
}

#[test]
fn a_transparent_background_keeps_its_alpha_in_an_apng() {
    if !ffmpeg_lists("apng") {
        return;
    }
    let dir = scratch("alpha-apng");
    let out = dir.path().join("alpha.apng");
    let mut job = RenderJob::new(fixture("alpha.tsx"), &out);
    job.codec = Codec::Apng;
    render(&job, |_| {}).expect("renders");
    let decoded = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&out)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .expect("ffmpeg decodes the APNG");
    let alpha_at = |x: usize| decoded.stdout[x * 4 + 3];
    assert_eq!(alpha_at(0), 255, "the bar is opaque");
    assert_eq!(alpha_at(63), 0, "the background stays transparent");
}

#[test]
fn a_loop_count_on_a_video_codec_is_refused_before_anything_is_written() {
    let dir = scratch("loop");
    let out = dir.path().join("clip.mp4");
    let mut job = RenderJob::new(fixture("clip.tsx"), &out);
    job.encoding.loop_count = Some(2);
    let error = render(&job, |_| {}).expect_err("a loop count is for animations");
    assert!(error.to_string().contains("--loop-count"), "{error}");
    assert!(!out.exists());
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
#[test]
fn the_native_encoder_refuses_ffmpeg_only_options() {
    let dir = scratch("native");
    let out = dir.path().join("clip.mp4");
    let mut job = RenderJob::new(fixture("clip.tsx"), &out);
    job.backend = Backend::Native;
    job.encoding.preset = Some(Preset::Fast);
    let error = render(&job, |_| {}).expect_err("the native encoder takes no preset");
    assert!(error.to_string().contains("--preset needs ffmpeg"), "{error}");
    assert!(!out.exists());
}
