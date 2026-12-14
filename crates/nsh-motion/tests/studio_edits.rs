use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use nsh_motion::{
    EditDocument, FramesJob, RenderJob, StillJob, compile_with, render, render_frames, render_still, to_tsx,
};
use nsh_render::{FontRegistry, SkiaTextEngine};
use serde_json::{Value, json};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-studio-{name}-")).tempdir().expect("a temp dir")
}

fn have_ffmpeg() -> bool {
    let available =
        Command::new(nsh_media::ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = std::fs::read(path).expect("the PNG");
    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn pixel(width: u32, pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    pixels[at..at + 4].try_into().expect("four bytes")
}

fn studio_document() -> Value {
    json!({ "layers": [
        {
            "id": "l_title01", "kind": "text", "name": "Headline", "text": "Studio title", "x": 20, "y": 20, "fontSize": 36,
            "color": "#ffd166", "shadow": { "color": "#000000aa", "x": 2, "y": 3, "blur": 6 },
            "keyframes": { "x": [{ "frame": 0, "value": 20, "easing": "easeOut" }, { "frame": 20, "value": 90 }] },
            "transitionIn": { "kind": "slideUp", "duration": 8, "easing": "spring" },
            "transitionOut": { "kind": "blur", "duration": 200 }
        },
        {
            "id": "l_box0001", "kind": "shape", "name": "Plate", "shape": "rect", "x": 40, "y": 90, "width": 120, "height": 60,
            "fill": "#86aaff", "stroke": "#0b0d11", "strokeWidth": 3, "radius": 12, "rotation": 10, "scale": 1.2,
            "from": 2, "transitionIn": { "kind": "wipe", "duration": 6 }
        },
        { "id": "l_badge1", "kind": "badge", "name": "Tag", "text": "NEW", "x": 200, "y": 120, "padding": 12, "shadow": { "color": "#00000080", "x": 0, "y": 4, "blur": 8 } },
        { "id": "l_star01", "kind": "shape", "name": "Star", "shape": "star", "x": 220, "y": 20, "width": 70, "height": 70, "fill": "#f97316", "shadow": { "color": "#00000080", "x": 0, "y": 2, "blur": 4 } },
        { "id": "l_arrow1", "kind": "shape", "name": "Arrow", "shape": "arrow", "x": 20, "y": 160, "width": 140, "height": 20, "from": 3 },
        { "id": "l_iris01", "kind": "shape", "name": "Iris", "shape": "ellipse", "x": 250, "y": 110, "width": 50, "height": 50, "fill": "#34d399", "from": 4, "transitionIn": { "kind": "circleIris", "duration": 4 } }
    ] })
}

fn engine() -> SkiaTextEngine {
    SkiaTextEngine::with_fonts(Arc::new(FontRegistry::new(false))).warnings(false)
}

fn overlay_project(dir: &Path, document: &Value) -> (PathBuf, EditDocument) {
    let document = EditDocument::from_value(document, 30.0).expect("the document");
    let tsx = to_tsx(&document, 320, 200, &engine());
    std::fs::write(dir.join("studio-overlay.tsx"), &tsx).expect("writes the module");
    std::fs::write(
        dir.join("video.tsx"),
        r##"import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "nsh-motion";
import { StudioOverlay } from "./studio-overlay";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View style={{ position: "absolute", left: frame() * 4, top: 20, width: 24, height: 24, backgroundColor: "#38bdf8" }} />
      <Text style={{ position: "absolute", left: 10, top: 60, fontSize: 18, color: "#f8fafc" }}>{`frame ${frame()}`}</Text>
      <StudioOverlay />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="animated" width={320} height={200} fps={30} durationInFrames={12} component={Scene} />);
"##,
    )
    .expect("writes the entry");
    (dir.join("video.tsx"), document)
}

#[test]
fn the_exported_tsx_compiles_and_renders_over_the_composition() {
    let dir = scratch("tsx");
    let (entry, document) = overlay_project(dir.path(), &studio_document());
    let tsx = std::fs::read_to_string(dir.path().join("studio-overlay.tsx")).expect("the module");
    assert_eq!(tsx.matches("<Sequence ").count(), 6, "{tsx}");
    compile_with(&entry, &nsh_motion::CompileOptions::default()).expect("the exported module compiles");
    let still = |frame: u32, studio: Option<EditDocument>| {
        let output = dir.path().join(format!("still-{frame}-{}.png", studio.is_some()));
        let mut job = StillJob::new(&entry, &output);
        job.frame = frame;
        job.scale = 1.0;
        render_still(&job).expect("renders the still");
        decode_png(&output)
    };
    let mut painted = Vec::new();
    for frame in [0, 3, 5, 9] {
        let (width, height, pixels) = still(frame, None);
        assert_eq!((width, height), (320, 200));
        painted.push(pixels);
    }
    assert_ne!(painted[0], painted[3], "the composition's own box moves under the overlay");
    let tag = pixel(320, &painted[0], 230, 140);
    assert_eq!(&tag[..3], &[255, 255, 255], "the badge's white plate is painted from frame 0: {tag:?}");
    let frame5 = &painted[2];
    let plate = pixel(320, frame5, 80, 120);
    assert!(plate[2] > 200 && plate[0] < 180, "the blue plate is wiped in by frame 5: {plate:?}");
    let star = pixel(320, frame5, 255, 55);
    assert!(star[0] > 200 && star[2] < 120, "the orange star is painted: {star:?}");
    let arrow = pixel(320, &painted[1], 80, 170);
    assert_eq!(&arrow[..3], &[134, 170, 255], "the arrow takes the shape fill and is painted at frame 3: {arrow:?}");
    let iris = pixel(320, frame5, 275, 135);
    assert!(iris[1] > 180 && iris[0] < 120, "the iris opens on its green ellipse: {iris:?}");
    let title = pixel(320, frame5, 60, 40);
    assert_ne!(&title[..3], &[16, 24, 32], "the headline is on screen at frame 5: {title:?}");
    let _ = document;
}

#[test]
fn the_cli_studio_flag_applies_the_sidecar_to_still_frames_and_render() {
    let dir = scratch("cli");
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    let document = EditDocument::from_value(&studio_document(), 30.0).expect("the document");
    let mut compositions = std::collections::BTreeMap::new();
    compositions.insert("animated".to_owned(), document.clone());
    let sidecar = dir.path().join("video.studio.json");
    std::fs::write(&sidecar, EditDocument::sidecar_value(&compositions).to_string()).expect("writes the sidecar");

    let cli_still = dir.path().join("cli.png");
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .arg("still")
        .arg(&entry)
        .arg("-o")
        .arg(&cli_still)
        .args(["--frame", "5", "--studio"])
        .arg(&sidecar)
        .output()
        .expect("the CLI runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let library_still = dir.path().join("library.png");
    let mut job = StillJob::new(&entry, &library_still);
    job.frame = 5;
    job.scale = 1.0;
    job.studio = Some(("animated".to_owned(), document.clone()));
    render_still(&job).expect("renders the still");
    assert_eq!(
        std::fs::read(&cli_still).unwrap(),
        std::fs::read(&library_still).unwrap(),
        "the CLI still is the library still"
    );
    let plain = dir.path().join("plain.png");
    let mut job = StillJob::new(&entry, &plain);
    job.frame = 5;
    render_still(&job).expect("renders the still");
    assert_ne!(std::fs::read(&cli_still).unwrap(), std::fs::read(&plain).unwrap(), "the layers change the still");

    let frames = dir.path().join("frames");
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .arg("frames")
        .arg(&entry)
        .arg("-o")
        .arg(&frames)
        .args(["--frames", "4-6", "--studio"])
        .arg(&sidecar)
        .output()
        .expect("the CLI runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let files: Vec<PathBuf> =
        std::fs::read_dir(&frames).expect("the frames").filter_map(Result::ok).map(|entry| entry.path()).collect();
    assert_eq!(files.len(), 3, "{files:?}");
    let fifth = files.iter().find(|path| path.to_string_lossy().contains("00005")).expect("frame 5");
    assert_eq!(decode_png(fifth), decode_png(&cli_still), "the PNG sequence frame is the still");

    let missing = dir.path().join("other.studio.json");
    std::fs::write(&missing, json!({ "format": 1, "compositions": { "still": { "layers": [] } } }).to_string())
        .expect("writes the sidecar");
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .arg("still")
        .arg(&entry)
        .arg("-o")
        .arg(dir.path().join("never.png"))
        .args(["--frame", "5", "--studio"])
        .arg(&missing)
        .output()
        .expect("the CLI runs");
    assert!(!output.status.success(), "a sidecar without the composition is refused");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no layers for composition \"animated\""),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!dir.path().join("never.png").exists());

    if !have_ffmpeg() {
        return;
    }
    let cli_video = dir.path().join("cli.mp4");
    let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
        .arg("render")
        .arg(&entry)
        .arg("-o")
        .arg(&cli_video)
        .args(["--frames", "0-7", "--hardware", "software", "--studio"])
        .arg(&sidecar)
        .output()
        .expect("the CLI runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let library_video = dir.path().join("library.mp4");
    let mut job = RenderJob::new(&entry, &library_video);
    job.frames = Some(nsh_motion::FrameRange::new(0, 7).unwrap().into());
    job.hardware = nsh_media::Hardware::Software;
    job.studio = Some(("animated".to_owned(), document));
    render(&job, |_| {}).expect("renders");
    assert_eq!(framemd5(&cli_video), framemd5(&library_video), "the CLI's MP4 is the library's MP4");
    let plain_video = dir.path().join("plain.mp4");
    let mut job = RenderJob::new(&entry, &plain_video);
    job.frames = Some(nsh_motion::FrameRange::new(0, 7).unwrap().into());
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    assert_ne!(framemd5(&cli_video), framemd5(&plain_video), "the layers reach the video");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(&entry, dir.path().join("hashed.mp4"));
    job.frames = Some(nsh_motion::FrameRange::new(0, 7).unwrap().into());
    job.hardware = nsh_media::Hardware::Software;
    job.studio =
        Some(("animated".to_owned(), EditDocument::from_value(&studio_document(), 30.0).expect("the document")));
    job.frame_hashes = Some(hashes.clone());
    render(&job, |_| {}).expect("renders");
    let hashes: Vec<String> =
        std::fs::read_to_string(&hashes).expect("the hashes").lines().map(str::to_owned).collect();
    assert_eq!(hashes.len(), 8);
    assert_eq!(
        hashes[5][6..],
        blake3::hash(&decode_png(&cli_still).2).to_hex().to_string(),
        "frame 5 of the video is the still's pixels"
    );
}

fn have_gpu() -> bool {
    let ready = nsh_render::SharedGpuContext::get().and_then(|shared| shared.ganesh_available());
    if cfg!(target_os = "macos") {
        ready.expect("a Mac has a Metal device");
        return true;
    }
    ready.is_ok()
}

#[test]
fn a_gpu_render_with_a_studio_sidecar_hashes_the_same_frames_for_any_painter_count() {
    if !have_ffmpeg() || !have_gpu() {
        return;
    }
    let dir = scratch("gpu-workers");
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    let document = EditDocument::from_value(&studio_document(), 30.0).expect("the document");
    let mut compositions = std::collections::BTreeMap::new();
    compositions.insert("animated".to_owned(), document);
    let sidecar = dir.path().join("video.studio.json");
    std::fs::write(&sidecar, EditDocument::sidecar_value(&compositions).to_string()).expect("writes the sidecar");
    let render_at = |workers: usize| -> String {
        let hashes = dir.path().join(format!("hashes-{workers}.txt"));
        let output = Command::new(env!("CARGO_BIN_EXE_nsh-motion"))
            .arg("render")
            .arg(&entry)
            .arg("-o")
            .arg(dir.path().join(format!("out-{workers}.mp4")))
            .args(["--renderer", "gpu", "--hardware", "software", "--concurrency", &workers.to_string(), "--studio"])
            .arg(&sidecar)
            .arg("--frame-hashes")
            .arg(&hashes)
            .output()
            .expect("the CLI runs");
        assert!(output.status.success(), "{} workers: {}", workers, String::from_utf8_lossy(&output.stderr));
        std::fs::read_to_string(&hashes).expect("the frame hashes")
    };
    let one = render_at(1);
    let four = render_at(4);
    assert_eq!(one.lines().count(), 12);
    assert_eq!(one, four, "the GPU render is bit-identical across painter counts");
}

fn framemd5(path: &Path) -> String {
    let output = Command::new(nsh_media::ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "framemd5", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "framemd5 failed: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("framemd5 is ASCII")
}

#[test]
fn a_studio_document_for_another_composition_is_refused_by_the_render() {
    let dir = scratch("wrong");
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    let document = EditDocument::from_value(&studio_document(), 30.0).expect("the document");
    let mut job = StillJob::new(&entry, dir.path().join("still.png"));
    job.frame = 0;
    job.studio = Some(("other".to_owned(), document));
    let error = render_still(&job).expect_err("a document for another composition is refused");
    assert!(error.to_string().contains("other"), "{error}");
    let mut job = FramesJob::new(&entry, dir.path().join("frames"));
    job.frames = Some(nsh_motion::FrameRange::new(0, 1).unwrap().into());
    job.studio = Some(("other".to_owned(), EditDocument::default()));
    assert!(render_frames(&job, |_| {}).is_err());
}
