use std::{
    path::{Path, PathBuf},
    process::Command,
};

use nsh_render::{FontRegistry, Painter, SkiaTextEngine};
use nsh_scene::display::{DisplayItem, DisplayList, Paint, Rect, Rgba, Size as DSize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use supermotion::ImageCache;
use supermotion::{
    EditDocument, FramesJob, RenderJob, StillJob, compile_with, render, render_frames, render_still, to_tsx,
};
use supermotion::{FrameRange, Renderer, composite, overlay};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-studio-{name}-")).tempdir().expect("a temp dir")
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
        { "id": "l_iris01", "kind": "shape", "name": "Iris", "shape": "ellipse", "x": 250, "y": 110, "width": 50, "height": 50, "fill": "#34d399", "from": 4, "transitionIn": { "kind": "circleIris", "duration": 4 } },
        { "id": "l_logo01", "kind": "image", "name": "Logo", "src": "assets/logo.png", "fit": "cover", "x": 120, "y": 130, "width": 64, "height": 48, "radius": 6, "from": 1,
          "keyframes": { "x": [{ "frame": 0, "value": 120, "easing": "easeIn" }, { "frame": 8, "value": 100, "easing": "spring" }] } },
        { "id": "l_grad01", "kind": "shape", "name": "Sheen", "shape": "rect", "x": 200, "y": 160, "width": 100, "height": 30, "blend": "screen", "from": 2,
          "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff000080" }, { "at": 1, "color": "#0000ff80" }] },
          "keyframes": { "rotation": [{ "frame": 0, "value": 0 }, { "frame": 9, "value": 20 }] } }
    ] })
}

fn write_logo(dir: &Path) {
    std::fs::create_dir_all(dir.join("assets")).expect("the assets directory");
    let mut pixels = Vec::new();
    for y in 0..48 {
        for x in 0..64 {
            pixels.extend_from_slice(&[(x * 4) as u8, (y * 5) as u8, 200, 255]);
        }
    }
    let mut file = std::fs::File::create(dir.join("assets/logo.png")).expect("the logo");
    let mut encoder = png::Encoder::new(&mut file, 64, 48);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a PNG header").write_image_data(&pixels).expect("PNG pixels");
}

fn engine() -> SkiaTextEngine {
    SkiaTextEngine::with_fonts(Arc::new(FontRegistry::new(false))).warnings(false)
}
fn overlay_project(dir: &Path, document: &Value) -> (PathBuf, EditDocument) {
    write_logo(dir);
    let document = EditDocument::from_value(document, 30.0).expect("the document");
    let tsx = to_tsx(&document, 320, 200, &engine());
    std::fs::write(dir.join("studio-overlay.tsx"), &tsx).expect("writes the module");
    std::fs::write(
        dir.join("video.tsx"),
        r##"import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";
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
    assert_eq!(tsx.matches("<Sequence ").count(), 8, "{tsx}");
    assert!(
        tsx.contains("Sequence, Img, Arrow, Easing, Ellipse, Star, interpolate, keyframes, useCurrentFrame } from \"supermotion\";")
            && tsx.contains("backgroundImage: \"linear-gradient(90deg"),
        "{tsx}"
    );
    compile_with(&entry, &supermotion::CompileOptions::default()).expect("the exported module compiles");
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
    let logo = pixel(320, frame5, 140, 150);
    assert_eq!(logo[1..], [100, 200, 255], "the logo paints its own pixels through the exported Img: {logo:?}");
    assert!((60..=100).contains(&logo[0]), "the red ramp is sampled where the eased keyframe puts the logo: {logo:?}");
    let sheen = pixel(320, frame5, 250, 172);
    assert_ne!(&sheen[..3], &[16, 24, 32], "the blended gradient rect is on screen at frame 5: {sheen:?}");
    let _ = document;
}

#[test]
fn the_cli_studio_flag_applies_the_sidecar_to_still_frames_and_render() {
    let dir = scratch("cli");
    write_logo(dir.path());
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    let document = EditDocument::from_value(&studio_document(), 30.0).expect("the document");
    let mut compositions = std::collections::BTreeMap::new();
    compositions.insert("animated".to_owned(), document.clone());
    let sidecar = dir.path().join("video.studio.json");
    std::fs::write(&sidecar, EditDocument::sidecar_value(&compositions).to_string()).expect("writes the sidecar");

    let cli_still = dir.path().join("cli.png");
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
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
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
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
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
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
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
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
    job.frames = Some(supermotion::FrameRange::new(0, 7).unwrap().into());
    job.hardware = nsh_media::Hardware::Software;
    job.studio = Some(("animated".to_owned(), document));
    render(&job, |_| {}).expect("renders");
    assert_eq!(framemd5(&cli_video), framemd5(&library_video), "the CLI's MP4 is the library's MP4");
    let plain_video = dir.path().join("plain.mp4");
    let mut job = RenderJob::new(&entry, &plain_video);
    job.frames = Some(supermotion::FrameRange::new(0, 7).unwrap().into());
    job.hardware = nsh_media::Hardware::Software;
    render(&job, |_| {}).expect("renders");
    assert_ne!(framemd5(&cli_video), framemd5(&plain_video), "the layers reach the video");
    let hashes = dir.path().join("hashes.txt");
    let mut job = RenderJob::new(&entry, dir.path().join("hashed.mp4"));
    job.frames = Some(supermotion::FrameRange::new(0, 7).unwrap().into());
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
    write_logo(dir.path());
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    let document = EditDocument::from_value(&studio_document(), 30.0).expect("the document");
    let mut compositions = std::collections::BTreeMap::new();
    compositions.insert("animated".to_owned(), document);
    let sidecar = dir.path().join("video.studio.json");
    std::fs::write(&sidecar, EditDocument::sidecar_value(&compositions).to_string()).expect("writes the sidecar");
    let render_at = |workers: usize| -> String {
        let hashes = dir.path().join(format!("hashes-{workers}.txt"));
        let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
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
    assert_eq!(
        one, four,
        "the GPU render with an image, a gradient, a blend and keyframes is bit-identical across painter counts"
    );
    let plain = dir.path().join("plain.studio.json");
    let document = EditDocument::from_value(&json!({ "layers": [] }), 30.0).expect("a document");
    std::fs::write(
        &plain,
        EditDocument::sidecar_value(&BTreeMap::from([("animated".to_owned(), document)])).to_string(),
    )
    .expect("writes the sidecar");
    assert_ne!(one.lines().next(), render_hashes(dir.path(), &plain, 1).lines().next(), "the layers reach the frames");
}

fn backdrop_document() -> Value {
    json!({ "layers": [
        { "id": "l_frost1", "kind": "shape", "name": "Frost", "shape": "rect", "x": 40, "y": 30, "width": 160, "height": 90, "fill": "#ffffff33", "stroke": "#ffffff80", "strokeWidth": 2, "radius": 16, "rotation": 10, "scale": 1.1, "backdropBlur": 12, "shadow": { "color": "#00000080", "x": 4, "y": 6, "blur": 8 } },
        { "id": "l_tag002", "kind": "badge", "name": "Tag", "text": "NEW", "x": 200, "y": 120, "padding": 8, "backdropBlur": 6, "shadow": { "color": "#00000080", "x": 0, "y": 4, "blur": 8 } },
        { "id": "l_orange3", "kind": "shape", "name": "Later", "shape": "ellipse", "x": 240, "y": 20, "width": 60, "height": 40, "fill": "#ff8800" }
    ] })
}

#[test]
fn a_backdrop_blur_layer_renders_the_same_frames_for_any_painter_count_and_frame_set() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("backdrop-workers");
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    let document = EditDocument::from_value(&backdrop_document(), 30.0).expect("the document");
    let sidecar = dir.path().join("video.studio.json");
    std::fs::write(
        &sidecar,
        EditDocument::sidecar_value(&BTreeMap::from([("animated".to_owned(), document.clone())])).to_string(),
    )
    .expect("writes the sidecar");
    let render_at = |renderer: &str, workers: usize| -> String {
        let hashes = dir.path().join(format!("hashes-{renderer}-{workers}t.txt"));
        let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
            .arg("render")
            .arg(&entry)
            .arg("-o")
            .arg(dir.path().join(format!("out-{renderer}-{workers}t.mp4")))
            .args([
                "--renderer",
                renderer,
                "--hardware",
                "software",
                "--concurrency",
                &workers.to_string(),
                "--frames",
                "0-11",
                "--studio",
            ])
            .arg(&sidecar)
            .arg("--frame-hashes")
            .arg(&hashes)
            .output()
            .expect("the CLI runs");
        assert!(output.status.success(), "{renderer} {workers}T: {}", String::from_utf8_lossy(&output.stderr));
        std::fs::read_to_string(&hashes).expect("the frame hashes")
    };
    for renderer in [Renderer::Cpu, Renderer::Gpu] {
        if renderer == Renderer::Gpu && !have_gpu() {
            continue;
        }
        let name = format!("{renderer:?}").to_lowercase();
        let one = render_at(&name, 1);
        let four = render_at(&name, 4);
        assert_eq!(one.lines().count(), 12);
        assert_eq!(one, four, "{name}: the rotated, scaled backdrop-blur layer is bit-identical across painter counts");
        let mut alone = String::new();
        for frame in 0..12 {
            let output = dir.path().join(format!("alone-{name}-{frame}.png"));
            let mut job = StillJob::new(&entry, &output);
            job.frame = frame;
            job.renderer = renderer;
            job.studio = Some(("animated".to_owned(), document.clone()));
            render_still(&job).expect("renders the still");
            let hash = blake3::hash(&decode_png(&output).2).to_hex();
            alone.push_str(&format!("{frame:05} {hash}\n"));
        }
        assert_eq!(one, alone, "{name}: a frame painted after a backdrop frame equals the frame rendered alone");
    }
}

fn render_hashes(dir: &Path, sidecar: &Path, workers: usize) -> String {
    let hashes = dir.join(format!("hashes-plain-{workers}.txt"));
    let output = Command::new(env!("CARGO_BIN_EXE_supermotion"))
        .arg("render")
        .arg(dir.join("video.tsx"))
        .arg("-o")
        .arg(dir.join(format!("out-plain-{workers}.mp4")))
        .args(["--renderer", "gpu", "--hardware", "software", "--concurrency", &workers.to_string(), "--studio"])
        .arg(sidecar)
        .arg("--frame-hashes")
        .arg(&hashes)
        .output()
        .expect("the CLI runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    std::fs::read_to_string(&hashes).expect("the frame hashes")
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
    job.frames = Some(supermotion::FrameRange::new(0, 1).unwrap().into());
    job.studio = Some(("other".to_owned(), EditDocument::default()));
    assert!(render_frames(&job, |_| {}).is_err());
}

const PARITY_WIDTH: u32 = 320;
const PARITY_HEIGHT: u32 = 200;
const PARITY_BACKGROUND: [u8; 3] = [46, 58, 72];
const PARITY_SPAN: u32 = 8;

struct Case {
    name: &'static str,
    local: u32,
    layer: Value,
    tight: bool,
}

fn case(name: &'static str, layer: Value) -> Case {
    Case { name, local: 0, layer, tight: false }
}

fn at(mut case: Case, local: u32) -> Case {
    case.local = local;
    case
}

fn tight(mut case: Case) -> Case {
    case.tight = true;
    case
}

fn parity_cases() -> Vec<Case> {
    vec![
        case(
            "text two lines centre",
            json!({ "kind": "text", "text": "First line\nSecond line", "x": 20, "y": 20, "width": 200, "height": 90, "align": "center", "fontSize": 28 }),
        ),
        case(
            "text right aligned with shadow",
            json!({ "kind": "text", "text": "Right", "x": 100, "y": 120, "width": 200, "align": "right", "fontSize": 32, "color": "#ffd166", "shadow": { "color": "#000000aa", "x": 2, "y": 3, "blur": 4 } }),
        ),
        case(
            "text maxWidth wraps",
            json!({ "kind": "text", "text": "A line that is wrapped by a max width", "x": 20, "y": 20, "width": 300, "height": 120, "fontSize": 32, "maxWidth": 180 }),
        ),
        at(
            case(
                "text maxWidth with scale keyframes",
                json!({ "kind": "text", "text": "Scaled and wrapped by a max width", "x": 20, "y": 20, "width": 300, "height": 120, "fontSize": 32, "maxWidth": 180, "keyframes": { "scale": [{ "frame": 0, "value": 0.5 }, { "frame": 7, "value": 1.5 }] } }),
            ),
            2,
        ),
        case(
            "fontStyle italic",
            json!({ "kind": "text", "text": "Italic", "x": 20, "y": 20, "fontSize": 36, "fontStyle": "italic" }),
        ),
        case(
            "textTransform uppercase",
            json!({ "kind": "text", "text": "shout this", "x": 20, "y": 70, "fontSize": 36, "textTransform": "uppercase" }),
        ),
        case(
            "textDecoration underline",
            json!({ "kind": "text", "text": "Underlined", "x": 20, "y": 120, "fontSize": 36, "textDecoration": "underline" }),
        ),
        case("empty text paints nothing", json!({ "kind": "text", "text": "", "x": 20, "y": 20 })),
        case("badge padding 0", json!({ "kind": "badge", "text": "NEW", "x": 20, "y": 130, "padding": 0 })),
        case("badge padding 16", json!({ "kind": "badge", "text": "Tag", "x": 20, "y": 150, "padding": 16 })),
        case(
            "badge maxWidth wrap",
            json!({ "kind": "badge", "text": "A longer badge label that wraps", "x": 20, "y": 20, "padding": 12, "maxWidth": 160 }),
        ),
        case(
            "rect radius clamp",
            json!({ "kind": "shape", "shape": "rect", "x": 200, "y": 20, "width": 80, "height": 40, "radius": 60, "fill": "#34d399" }),
        ),
        case(
            "rect stroke 3",
            json!({ "kind": "shape", "shape": "rect", "x": 200, "y": 80, "width": 80, "height": 40, "fill": "#f472b6", "stroke": "#0b0d11", "strokeWidth": 3, "radius": 8 }),
        ),
        case(
            "rect fill null stroke 3",
            json!({ "kind": "shape", "shape": "rect", "x": 200, "y": 80, "width": 80, "height": 40, "fill": null, "stroke": "#0b0d11", "strokeWidth": 3, "radius": 8 }),
        ),
        case(
            "rect gradient 90deg",
            json!({ "kind": "shape", "shape": "rect", "x": 200, "y": 20, "width": 100, "height": 60, "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] } }),
        ),
        case(
            "ellipse stroke 0 and colour",
            json!({ "kind": "shape", "shape": "ellipse", "x": 220, "y": 140, "width": 60, "height": 40, "fill": "#86aaff", "stroke": "#ffffff", "strokeWidth": 0 }),
        ),
        case(
            "line default width",
            json!({ "kind": "shape", "shape": "line", "x": 20, "y": 180, "width": 120, "height": 10 }),
        ),
        tight(case(
            "arrow headLength 40",
            json!({ "kind": "shape", "shape": "arrow", "x": 160, "y": 180, "width": 120, "height": 10, "stroke": "#ff8800", "headLength": 40, "headAngle": 20 }),
        )),
        tight(case(
            "arrow head taller than the box",
            json!({ "kind": "shape", "shape": "arrow", "x": 0, "y": 76, "width": 320, "height": 48, "stroke": "#ffd166", "strokeWidth": 4, "headLength": 60, "headAngle": 45 }),
        )),
        case(
            "star six points inner 0.3",
            json!({ "kind": "shape", "shape": "star", "x": 240, "y": 100, "width": 60, "height": 50, "fill": "#f97316", "starPoints": 6, "starInner": 0.3 }),
        ),
        case(
            "triangle",
            json!({ "kind": "shape", "shape": "triangle", "x": 160, "y": 120, "width": 60, "height": 50, "fill": "#a3e635" }),
        ),
        case(
            "blend multiply over a box",
            json!({ "kind": "shape", "shape": "rect", "x": 20, "y": 20, "width": 100, "height": 60, "fill": "#ff6060", "blend": "multiply" }),
        ),
        case(
            "blur 2 static",
            json!({ "kind": "shape", "shape": "rect", "x": 150, "y": 100, "width": 60, "height": 60, "fill": "#ffffff", "blur": 2 }),
        ),
        case(
            "image fill",
            json!({ "kind": "image", "src": "assets/two.png", "x": 20, "y": 100, "width": 80, "height": 40 }),
        ),
        case(
            "image cover",
            json!({ "kind": "image", "src": "assets/two.png", "x": 120, "y": 100, "width": 80, "height": 40, "fit": "cover" }),
        ),
        case(
            "image stroke radius shadow",
            json!({ "kind": "image", "src": "assets/two.png", "x": 220, "y": 100, "width": 80, "height": 40, "radius": 12, "stroke": "#0b0d11", "strokeWidth": 3, "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 } }),
        ),
        tight(case(
            "image radius 40 scale-down stroke 4",
            json!({ "kind": "image", "src": "assets/wide.png", "x": 40, "y": 40, "width": 240, "height": 120, "fit": "scale-down", "radius": 40, "stroke": "#ffffff", "strokeWidth": 4 }),
        )),
        at(
            case(
                "wipe p 0.5 with rotation 30",
                json!({ "kind": "shape", "shape": "rect", "x": 60, "y": 40, "width": 120, "height": 80, "fill": "#34d399", "rotation": 30, "transitionIn": { "kind": "wipe", "duration": 2, "easing": "linear" } }),
            ),
            1,
        ),
        at(
            case(
                "iris non-square",
                json!({ "kind": "shape", "shape": "rect", "x": 60, "y": 40, "width": 160, "height": 60, "fill": "#34d399", "transitionIn": { "kind": "circleIris", "duration": 2, "easing": "linear" } }),
            ),
            1,
        ),
        at(
            case(
                "blur transition p 0.5",
                json!({ "kind": "text", "text": "Blur", "x": 40, "y": 60, "fontSize": 48, "transitionIn": { "kind": "blur", "duration": 2, "easing": "linear" } }),
            ),
            1,
        ),
        at(
            case(
                "slideDown and slideRight",
                json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "transitionIn": { "kind": "slideDown", "duration": 4, "easing": "linear" }, "transitionOut": { "kind": "slideRight", "duration": 4, "easing": "linear" } }),
            ),
            3,
        ),
        at(
            case(
                "slideUp with y keyframe",
                json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "keyframes": { "y": [{ "frame": 0, "value": 60 }, { "frame": 7, "value": 160 }] }, "transitionIn": { "kind": "slideUp", "duration": 4, "easing": "linear" } }),
            ),
            1,
        ),
        at(
            case(
                "opacity keyframe and fade",
                json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "keyframes": { "opacity": [{ "frame": 0, "value": 1 }, { "frame": 7, "value": 0.2 }] }, "transitionOut": { "kind": "fade", "duration": 4, "easing": "linear" } }),
            ),
            3,
        ),
        at(
            case(
                "spring out-transition opacity clamp",
                json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "transitionOut": { "kind": "fade", "duration": 4, "easing": "spring" } }),
            ),
            6,
        ),
        at(
            case(
                "in and out clips",
                json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "transitionIn": { "kind": "wipe", "duration": 6, "easing": "linear" }, "transitionOut": { "kind": "wipe", "duration": 6, "easing": "linear" } }),
            ),
            3,
        ),
        at(
            case(
                "scalePop",
                json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "transitionIn": { "kind": "scalePop", "duration": 4, "easing": "linear" } }),
            ),
            2,
        ),
        case(
            "hidden layer exported with display none",
            json!({ "kind": "shape", "shape": "rect", "x": 100, "y": 60, "width": 80, "height": 40, "fill": "#f472b6", "visible": false }),
        ),
    ]
}

fn parity_layers(cases: &[Case]) -> Vec<Value> {
    cases
        .iter()
        .enumerate()
        .map(|(index, case)| {
            let mut layer = case.layer.clone();
            layer["id"] = json!(format!("l_{index}"));
            layer["from"] = json!((index as u32) * PARITY_SPAN);
            layer["duration"] = json!(PARITY_SPAN);
            layer
        })
        .collect()
}

fn parity_project(dir: &Path, cases: &[Case]) -> PathBuf {
    let document = EditDocument::from_value(&json!({ "layers": parity_layers(cases) }), 30.0).expect("the document");
    std::fs::create_dir_all(dir.join("assets")).expect("the assets directory");
    let mut halves = vec![0u8; 16 * 8 * 4];
    for (index, pixel) in halves.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let red = index % 16 < 8;
        pixel.copy_from_slice(&if red { [255, 0, 0, 255] } else { [0, 0, 255, 255] });
    }
    let mut file = std::fs::File::create(dir.join("assets/two.png")).expect("the image file");
    let mut encoder = png::Encoder::new(&mut file, 16, 8);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a PNG header").write_image_data(&halves).expect("PNG pixels");
    let mut wide = vec![0u8; 320 * 180 * 4];
    for (index, pixel) in wide.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index % 320, index / 320);
        let right = x >= 160;
        let low = y >= 90;
        let color = match (right, low) {
            (false, false) => [255, 0, 0, 255],
            (true, false) => [0, 200, 0, 255],
            (false, true) => [0, 0, 255, 255],
            (true, true) => [255, 255, 0, 255],
        };
        pixel.copy_from_slice(&color);
    }
    let mut file = std::fs::File::create(dir.join("assets/wide.png")).expect("the wide image file");
    let mut encoder = png::Encoder::new(&mut file, 320, 180);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a PNG header").write_image_data(&wide).expect("PNG pixels");
    let module = to_tsx(&document, PARITY_WIDTH, PARITY_HEIGHT, &engine());
    std::fs::write(dir.join("studio-overlay.tsx"), &module).expect("writes the module");
    if let Some(dump) = std::env::var_os("PARITY_DUMP") {
        std::fs::write(PathBuf::from(dump).join("studio-overlay.tsx"), &module).expect("dumps the module");
    }
    parity_entry(dir, (PARITY_WIDTH, PARITY_HEIGHT), cases.len() as u32 * PARITY_SPAN)
}

fn parity_entry(dir: &Path, size: (u32, u32), frames: u32) -> PathBuf {
    let (width, height) = size;
    let background = format!("#{:02x}{:02x}{:02x}", PARITY_BACKGROUND[0], PARITY_BACKGROUND[1], PARITY_BACKGROUND[2]);
    std::fs::write(
        dir.join("video.tsx"),
        format!(
            r##"import {{ mount, View }} from "nsh";
import {{ AbsoluteFill, Composition }} from "supermotion";
import {{ StudioOverlay }} from "./studio-overlay";

function Scene() {{
  return (
    <AbsoluteFill style={{{{ backgroundColor: "{background}" }}}}>
      <StudioOverlay />
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="parity" width={{{width}}} height={{{height}}} fps={{30}} durationInFrames={{{frames}}} component={{Scene}} />);
"##
        ),
    )
    .expect("writes the entry");
    dir.join("video.tsx")
}

fn overlay_pixels(dir: &Path, document: &EditDocument, frame: u32, size: (u32, u32)) -> Vec<u8> {
    let (width, height) = size;
    let fonts = Arc::new(FontRegistry::new(false));
    let background = Rgba::new(PARITY_BACKGROUND[0], PARITY_BACKGROUND[1], PARITY_BACKGROUND[2], 255);
    let mut base = DisplayList::new(DSize::new(width as f32, height as f32), 1.0, background);
    base.push(DisplayItem::FillRect {
        rect: Rect::new(0.0, 0.0, width as f32, height as f32),
        paint: Paint::solid(background),
    });
    let overlay = overlay(document, frame, width as f32, height as f32, 1.0, &engine(), &ImageCache::new(dir), &[])
        .expect("the overlay");
    let merged = composite(&base, &overlay);
    let mut out = vec![0; (width * height * 4) as usize];
    let mut painter = Painter::new();
    painter.set_font_registry(fonts);
    painter.paint(&merged, &mut out).expect("paints");
    out
}

fn channel_at(size: (u32, u32), pixels: &[u8], x: i32, y: i32, channel: usize) -> u8 {
    let x = x.clamp(0, size.0 as i32 - 1) as u32;
    let y = y.clamp(0, size.1 as i32 - 1) as u32;
    pixels[((y * size.0 + x) * 4) as usize + channel]
}

fn edge_band(size: (u32, u32), a: &[u8], b: &[u8]) -> Vec<bool> {
    let mut band = vec![false; (size.0 * size.1) as usize];
    for y in 0..size.1 as i32 {
        for x in 0..size.0 as i32 {
            let mut edge = false;
            for pixels in [a, b] {
                for channel in 0..3 {
                    let mut high = 0u8;
                    let mut low = 255u8;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let value = channel_at(size, pixels, x + dx, y + dy, channel);
                            high = high.max(value);
                            low = low.min(value);
                        }
                    }
                    edge |= high - low > 24;
                }
            }
            if edge {
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        let px = (x + dx).clamp(0, size.0 as i32 - 1) as u32;
                        let py = (y + dy).clamp(0, size.1 as i32 - 1) as u32;
                        band[(py * size.0 + px) as usize] = true;
                    }
                }
            }
        }
    }
    band
}

fn write_png(size: (u32, u32), path: &Path, pixels: &[u8]) {
    let mut file = std::fs::File::create(path).expect("a PNG file");
    let mut encoder = png::Encoder::new(&mut file, size.0, size.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("a PNG header").write_image_data(pixels).expect("PNG pixels");
}

fn parity_failure(name: &str, tight: bool, size: (u32, u32), overlay: &[u8], tsx: &[u8]) -> Option<String> {
    if let Some(dir) = std::env::var_os("PARITY_DUMP") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("the dump directory");
        write_png(size, &dir.join(format!("{}-overlay.png", name.replace(' ', "_"))), overlay);
        write_png(size, &dir.join(format!("{}-tsx.png", name.replace(' ', "_"))), tsx);
    }
    assert_eq!(overlay.len(), tsx.len(), "{name}");
    let band = edge_band(size, overlay, tsx);
    let mut total = 0u64;
    let mut worst = 0u8;
    let mut worst_at = (0, 0);
    let mut offenders = Vec::new();
    for (index, (a, b)) in overlay.as_chunks::<4>().0.iter().zip(tsx.as_chunks::<4>().0.iter()).enumerate() {
        for c in 0..3 {
            let difference = u8::abs_diff(a[c], b[c]);
            total += u64::from(difference);
            if !band[index] && difference > worst {
                worst = difference;
                worst_at = ((index % size.0 as usize) as u32, (index / size.0 as usize) as u32);
            }
            if !band[index] && difference > 12 && offenders.len() < 8 {
                offenders.push((
                    (index % size.0 as usize) as u32,
                    (index / size.0 as usize) as u32,
                    a[..3].to_vec(),
                    b[..3].to_vec(),
                ));
            }
        }
    }
    let mean = total as f64 / (size.0 * size.1 * 3) as f64;
    let limit = if tight { 0.1 } else { 1.5 };
    if mean > limit {
        return Some(format!("{name}: mean channel difference {mean:.3} over {limit}"));
    }
    (worst > 12)
        .then(|| format!("{name}: pixel {worst_at:?} differs by {worst} outside edges; offenders {offenders:?}"))
}

#[test]
fn parity_the_overlay_and_the_exported_tsx_paint_the_same_pixels() {
    let dir = scratch("parity");
    let cases = parity_cases();
    let entry = parity_project(dir.path(), &cases);
    compile_with(&entry, &supermotion::CompileOptions::default()).expect("the exported module compiles");
    let mut job = FramesJob::new(&entry, dir.path().join("frames"));
    job.frames = Some(FrameRange::new(0, cases.len() as u32 * PARITY_SPAN - 1).unwrap().into());
    job.scale = 1.0;
    job.renderer = Renderer::Cpu;
    render_frames(&job, |_| {}).expect("renders the frames");
    let document = EditDocument::from_value(&json!({ "layers": parity_layers(&cases) }), 30.0).expect("the document");
    let mut failures = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let frame = index as u32 * PARITY_SPAN + case.local;
        let tsx = decode_png(&dir.path().join("frames").join(format!("frame-{:05}.png", frame))).2;
        let overlay = overlay_pixels(dir.path(), &document, frame, (PARITY_WIDTH, PARITY_HEIGHT));
        failures.extend(parity_failure(case.name, case.tight, (PARITY_WIDTH, PARITY_HEIGHT), &overlay, &tsx));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_parity_fixtures_headline_at_frame_20_paints_where_the_painter_puts_it() {
    let dir = scratch("parity-fixture");
    let size = (320, 180);
    let text = std::fs::read_to_string(fixture("studio/export-parity.studio.json")).expect("the sidecar");
    let documents = EditDocument::read_sidecar(&text, |_| 30.0).expect("the documents");
    write_logo(dir.path());
    std::fs::write(dir.path().join("studio-overlay.tsx"), include_str!("fixtures/studio/export-parity.tsx"))
        .expect("writes the module");
    let entry = parity_entry(dir.path(), size, 40);
    compile_with(&entry, &supermotion::CompileOptions::default()).expect("the exported module compiles");
    let mut job = FramesJob::new(&entry, dir.path().join("frames"));
    job.frames = Some(FrameRange::new(20, 20).unwrap().into());
    job.scale = 1.0;
    job.renderer = Renderer::Cpu;
    render_frames(&job, |_| {}).expect("renders the frame");
    let tsx = decode_png(&dir.path().join("frames").join("frame-00020.png")).2;
    let overlay = overlay_pixels(dir.path(), &documents["main"], 20, size);
    let failure = parity_failure("export-parity at frame 20", false, size, &overlay, &tsx);
    assert!(failure.is_none(), "{}", failure.unwrap_or_default());
}

#[test]
fn the_parity_fixture_exports_to_the_golden_tsx_byte_for_byte() {
    let text = std::fs::read_to_string(fixture("studio/export-parity.studio.json")).expect("the sidecar");
    let documents = EditDocument::read_sidecar(&text, |_| 30.0).expect("the documents");
    let golden = include_str!("fixtures/studio/export-parity.tsx");
    assert_eq!(to_tsx(&documents["main"], 320, 180, &engine()), golden);
    let mirror: Value = serde_json::from_str(include_str!("fixtures/studio/export-parity.golden.json"))
        .expect("the headless test's copy of the golden");
    assert_eq!(mirror["tsx"], golden, "export-parity.golden.json is the .tsx as the headless suite imports it");
}
