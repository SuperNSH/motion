use std::{
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use nsh_media::{
    AudioInput, Codec, EncoderConfig, FfmpegEncoder, Fps, Frame, FrameSize, Hardware, ImageSequence, OrderedWriter,
    probe, write_jpeg, write_png,
};

fn tool_available(binary: &str) -> bool {
    Command::new(binary)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn ffmpeg_available() -> bool {
    tool_available(&nsh_media::ffmpeg_binary())
}

fn note_skip(test: &str) {
    eprintln!("note: skipping {test}: ffmpeg or ffprobe is not on PATH");
}

/// A moving gradient; different bytes every frame so the encoder has real work.
fn synthetic_frame(size: FrameSize, index: usize) -> Frame {
    let mut data = Vec::with_capacity(size.rgba_len());
    for y in 0..size.height {
        for x in 0..size.width {
            data.extend_from_slice(&[
                (x as u8).wrapping_add(index as u8),
                (y as u8).wrapping_add((index * 3) as u8),
                ((x + y) as u8).wrapping_add((index * 7) as u8),
                255,
            ]);
        }
    }
    Frame::new(size, data).unwrap()
}

fn h264_config(output: &Path, size: FrameSize, frames: u64) -> EncoderConfig {
    let mut config = EncoderConfig::new(output, size, Fps::new(30, 1), frames, Codec::H264);
    config.hardware = Hardware::Software;
    config.crf = Some(23);
    config
}

#[test]
fn encodes_h264_mp4_in_frame_order_from_two_threads() {
    if !ffmpeg_available() || !tool_available(&nsh_media::ffprobe_binary()) {
        note_skip("encodes_h264_mp4_in_frame_order_from_two_threads");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(320, 240);
    let writer = OrderedWriter::new(FfmpegEncoder::spawn(h264_config(&output, size, 30)).unwrap(), 8).unwrap();
    let sender = writer.sender();

    thread::scope(|scope| {
        let even = sender.clone();
        scope.spawn(move || {
            for index in (0..30u64).rev().filter(|index| index % 2 == 0) {
                even.send(index, synthetic_frame(size, index as usize)).unwrap();
            }
        });
        let odd = sender.clone();
        scope.spawn(move || {
            for index in (0..30u64).rev().filter(|index| index % 2 == 1) {
                odd.send(index, synthetic_frame(size, index as usize)).unwrap();
            }
        });
    });
    drop(sender);

    let summary = writer.finish().unwrap();
    assert_eq!(summary.frames, 30);
    assert!(summary.bytes > 0);
    assert!((summary.duration_s - 1.0).abs() < 1e-9);

    let info = probe(&output).unwrap();
    assert_eq!(info.codec, "h264");
    assert_eq!(info.width, 320);
    assert_eq!(info.height, 240);
    assert_eq!(info.frames, 30);
    assert_eq!(info.pix_fmt, "yuv420p");
    assert_eq!(info.fps, Fps::new(30, 1));
    assert!((info.duration - 1.0).abs() < 0.05, "duration {}", info.duration);
    assert!(!info.has_audio);
    assert_eq!(info.color_space.as_deref(), Some("bt709"));
    assert_eq!(info.color_primaries.as_deref(), Some("bt709"));
    assert_eq!(info.color_transfer.as_deref(), Some("bt709"));
    assert_eq!(info.color_range.as_deref(), Some("tv"));
}

#[test]
fn muxes_shorter_audio_without_truncating_the_video() {
    if !ffmpeg_available() || !tool_available(&nsh_media::ffprobe_binary()) {
        note_skip("muxes_shorter_audio_without_truncating_the_video");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("tone.wav");
    let generated = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=0.5"])
        .args(["-c:a", "pcm_s16le"])
        .arg(&wav)
        .status()
        .unwrap();
    assert!(generated.success(), "failed to generate the sine wav");

    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(320, 240);
    let mut config = h264_config(&output, size, 30);
    config.audio = vec![AudioInput::new(&wav)];
    let mut encoder = FfmpegEncoder::spawn(config).unwrap();
    for index in 0..30 {
        encoder.write_frame(&synthetic_frame(size, index)).unwrap();
    }
    let summary = encoder.finish().unwrap();
    assert_eq!(summary.frames, 30);

    let info = probe(&output).unwrap();
    assert_eq!(info.frames, 30);
    assert!(info.has_audio);
    // -shortest would end the file at the 0.5 s audio; -t must keep the full second of video.
    assert!((info.duration - 1.0).abs() < 0.05, "duration {}", info.duration);
}

#[test]
fn an_envelope_of_64_points_mixes_with_ffmpeg() {
    if !ffmpeg_available() || !tool_available(&nsh_media::ffprobe_binary()) {
        note_skip("an_envelope_of_64_points_mixes_with_ffmpeg");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("tone.wav");
    let generated = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .args(["-c:a", "pcm_s16le"])
        .arg(&wav)
        .status()
        .unwrap();
    assert!(generated.success(), "failed to generate the sine wav");

    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(320, 240);
    let mut config = h264_config(&output, size, 30);
    let mut clip = AudioInput::new(&wav);
    clip.envelope = (0..64).map(|index| (f64::from(index) / 63.0, f64::from(index % 9) / 8.0)).collect();
    config.audio = vec![clip];
    let mut encoder = FfmpegEncoder::spawn(config).unwrap();
    for index in 0..30 {
        encoder.write_frame(&synthetic_frame(size, index)).unwrap();
    }
    let summary = encoder.finish().unwrap();
    assert_eq!(summary.frames, 30);
    assert!(probe(&output).unwrap().has_audio);
}

#[test]
fn png_round_trip_is_lossless() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("still.png");
    let frame = synthetic_frame(FrameSize::new(16, 9), 3);
    write_png(&path, &frame).unwrap();

    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    assert_eq!((info.width, info.height), (16, 9));
    assert_eq!(&buffer[..info.buffer_size()], frame.data());
}

#[test]
fn jpeg_has_soi_and_eoi_markers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("still.jpg");
    write_jpeg(&path, &synthetic_frame(FrameSize::new(16, 9), 0), 90).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    assert_eq!(&bytes[bytes.len() - 2..], &[0xFF, 0xD9]);
}

#[test]
fn encodes_three_frames_through_the_ordered_writer() {
    if !ffmpeg_available() || !tool_available(&nsh_media::ffprobe_binary()) {
        note_skip("encodes_three_frames_through_the_ordered_writer");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    let writer = OrderedWriter::new(FfmpegEncoder::spawn(h264_config(&output, size, 3)).unwrap(), 2).unwrap();
    let sender = writer.sender();
    for index in 0..3 {
        sender.send(index, synthetic_frame(size, index as usize)).unwrap();
    }
    drop(sender);

    let summary = writer.finish().unwrap();
    assert_eq!(summary.frames, 3);
    assert!(summary.bytes > 0);
    let info = probe(&output).unwrap();
    assert_eq!(info.frames, 3);
    assert_eq!(info.codec, "h264");
}

#[test]
fn ordered_writer_rejects_a_duplicate_index_after_it_was_flushed() {
    if !ffmpeg_available() {
        note_skip("ordered_writer_rejects_a_duplicate_index_after_it_was_flushed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    // Capacity 1 makes the order deterministic: the third send completes only after the writer
    // has taken frame 1, so frame 0 is flushed and cannot be caught by the pending buffer.
    let writer = OrderedWriter::new(FfmpegEncoder::spawn(h264_config(&output, size, 2)).unwrap(), 1).unwrap();
    let sender = writer.sender();
    sender.send(0, synthetic_frame(size, 0)).unwrap();
    sender.send(1, synthetic_frame(size, 1)).unwrap();
    sender.send(0, synthetic_frame(size, 0)).unwrap();
    drop(sender);

    let error = writer.finish().unwrap_err();
    assert_eq!(error.code(), nsh_media::code::WRITER);
    assert!(error.to_string().contains("frame index 0 was sent twice"), "{error}");
}

#[test]
fn ordered_writer_rejects_an_index_past_the_configured_frames() {
    if !ffmpeg_available() {
        note_skip("ordered_writer_rejects_an_index_past_the_configured_frames");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    let writer = OrderedWriter::new(FfmpegEncoder::spawn(h264_config(&output, size, 3)).unwrap(), 2).unwrap();
    let sender = writer.sender();
    sender.send(3, synthetic_frame(size, 3)).unwrap();
    drop(sender);

    let error = writer.finish().unwrap_err();
    assert_eq!(error.code(), nsh_media::code::WRITER);
    assert!(error.to_string().contains("frame index 3 is outside 0..3"), "{error}");
}

#[test]
fn ordered_writer_reports_missing_frames_at_finish() {
    if !ffmpeg_available() {
        note_skip("ordered_writer_reports_missing_frames_at_finish");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    let writer = OrderedWriter::new(FfmpegEncoder::spawn(h264_config(&output, size, 3)).unwrap(), 2).unwrap();
    let sender = writer.sender();
    sender.send(0, synthetic_frame(size, 0)).unwrap();
    sender.send(2, synthetic_frame(size, 2)).unwrap();
    drop(sender);

    // Frame 1 never arrives, so frame 2 stays in the reorder buffer and ffmpeg sees one frame.
    let error = writer.finish().unwrap_err();
    assert_eq!(error.code(), nsh_media::code::WRITER);
    assert!(error.to_string().contains("of 3 frames"), "{error}");
}

#[test]
fn encoder_rejects_a_frame_past_the_configured_count() {
    if !ffmpeg_available() {
        note_skip("encoder_rejects_a_frame_past_the_configured_count");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    let mut encoder = FfmpegEncoder::spawn(h264_config(&output, size, 1)).unwrap();
    encoder.write_frame(&synthetic_frame(size, 0)).unwrap();
    let error = encoder.write_frame(&synthetic_frame(size, 1)).unwrap_err();
    assert_eq!(error.code(), nsh_media::code::WRITER);
    assert!(error.to_string().contains("exceeds the configured 1 frames"), "{error}");
}

#[test]
fn encoder_rejects_a_wrong_size_frame() {
    if !ffmpeg_available() {
        note_skip("encoder_rejects_a_wrong_size_frame");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let mut encoder = FfmpegEncoder::spawn(h264_config(&output, FrameSize::new(64, 64), 1)).unwrap();
    let error = encoder.write_frame(&synthetic_frame(FrameSize::new(32, 32), 0)).unwrap_err();
    assert_eq!(error.code(), nsh_media::code::INVALID_FRAME);
    assert!(error.to_string().contains("frame is 32x32, expected 64x64"), "{error}");
}

#[test]
fn auto_hardware_encodes_with_the_available_encoder() {
    if !ffmpeg_available() || !tool_available(&nsh_media::ffprobe_binary()) {
        note_skip("auto_hardware_encodes_with_the_available_encoder");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    let config = EncoderConfig::new(&output, size, Fps::new(30, 1), 6, Codec::H264);
    let mut encoder = FfmpegEncoder::spawn(config).unwrap();
    for index in 0..6 {
        encoder.write_frame(&synthetic_frame(size, index)).unwrap();
    }
    let summary = encoder.finish().unwrap();
    assert_eq!(summary.frames, 6);
    let info = probe(&output).unwrap();
    assert_eq!(info.codec, "h264");
    assert_eq!(info.frames, 6);
}

#[test]
fn aborted_writer_stops_ffmpeg_and_reports_the_missing_frames() {
    if !ffmpeg_available() {
        note_skip("aborted_writer_stops_ffmpeg_and_reports_the_missing_frames");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    let size = FrameSize::new(64, 64);
    let writer = OrderedWriter::new(FfmpegEncoder::spawn(h264_config(&output, size, 3)).unwrap(), 2).unwrap();
    let sender = writer.sender();
    sender.send(0, synthetic_frame(size, 0)).unwrap();
    drop(sender);

    // The stream ends after one of three frames; ffmpeg gets its stdin closed and exits on its own.
    let error = writer.abort(Duration::from_secs(60)).unwrap_err();
    assert_eq!(error.code(), nsh_media::code::WRITER);
    assert!(error.to_string().contains("received 1 of 3 frames"), "{error}");
}

#[test]
fn image_sequence_writes_zero_padded_files() {
    let dir = tempfile::tempdir().unwrap();
    let sequence = ImageSequence::png(dir.path().join("frames"));
    let frame = synthetic_frame(FrameSize::new(4, 4), 0);
    let first = sequence.write(0, &frame).unwrap();
    let second = sequence.write(1, &frame).unwrap();
    assert_eq!(first.file_name().unwrap(), "frame-00000.png");
    assert_eq!(second.file_name().unwrap(), "frame-00001.png");
    assert!(first.is_file() && second.is_file());
}

fn loud_sine(path: &Path) -> bool {
    Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg("aevalsrc=0.9*sin(2*PI*440*t):s=48000:d=1")
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

fn decoded_peak(path: &Path) -> f32 {
    let output = Command::new(nsh_media::ffmpeg_binary())
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
        .output()
        .unwrap();
    output.stdout.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes).abs()).fold(0.0, f32::max)
}

#[test]
fn overlapping_loud_clips_leave_ffmpeg_under_minus_one_dbfs() {
    if !ffmpeg_available() {
        note_skip("overlapping_loud_clips_leave_ffmpeg_under_minus_one_dbfs");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sine = dir.path().join("sine.wav");
    assert!(loud_sine(&sine));
    let output = dir.path().join("mix.wav");
    let clips = [AudioInput::new(&sine), AudioInput::new(&sine)];
    nsh_media::encode_audio(&output, &clips, 1.0, None, None, || false).unwrap();
    let peak = decoded_peak(&output);
    let ceiling = 10f32.powf(-1.0 / 20.0);
    assert!(peak <= ceiling + 1.0 / 32_768.0, "peak {peak}");
    assert!(peak > ceiling * 0.95, "the limiter holds the peak near the ceiling, got {peak}");
}
