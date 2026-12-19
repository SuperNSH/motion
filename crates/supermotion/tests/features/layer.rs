use std::{path::Path, process::Command};

use nsh_media::{Hardware, ffmpeg_binary};
use nsh_render::Gpu;
use supermotion::{RenderJob, StillJob, render, render_still};

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-layer-{name}-")).tempdir().expect("a temp dir")
}

fn have_gpu() -> bool {
    if Gpu::lazy().available() {
        return true;
    }
    let require = std::env::var_os("NSH_REQUIRE_GPU").is_some_and(|value| !value.is_empty());
    assert!(!require, "NSH_REQUIRE_GPU is set, and this machine has no GPU adapter");
    eprintln!("skipping: no GPU adapter on this machine");
    false
}

fn have_ffmpeg() -> bool {
    if Command::new(ffmpeg_binary()).arg("-version").output().map(|output| output.status.success()).unwrap_or(false) {
        true
    } else {
        eprintln!("skipping: ffmpeg is not available");
        false
    }
}

struct Still {
    width: u32,
    pixels: Vec<u8>,
}

impl Still {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let offset = ((y * self.width + x) * 4) as usize;
        self.pixels[offset..offset + 4].try_into().expect("four bytes")
    }
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let file = std::fs::File::create(path).expect("creates png");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().expect("writes header").write_image_data(rgba).expect("writes pixels");
}

fn render_tsx_at(
    name: &str,
    tsx: &str,
    frame: u32,
    extra_assets: &[(&str, u32, u32, &[u8])],
) -> Result<Still, supermotion::Error> {
    let dir = scratch(name);
    std::fs::write(dir.path().join("nsh.json"), r##"{"name":"layer-test"}"##).expect("writes config");
    for &(asset_name, width, height, rgba) in extra_assets {
        write_png(&dir.path().join(asset_name), width, height, rgba);
    }
    let entry = dir.path().join("entry.tsx");
    std::fs::write(&entry, tsx).expect("writes tsx");
    let out = dir.path().join("frame.png");
    let mut job = StillJob::new(&entry, &out);
    job.frame = frame;
    render_still(&job)?;
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut pixels).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    pixels.truncate(info.buffer_size());
    Ok(Still { width: info.width, pixels })
}

fn render_tsx(name: &str, tsx: &str) -> Result<Still, supermotion::Error> {
    render_tsx_at(name, tsx, 0, &[])
}

fn near(actual: [u8; 4], expected: [u8; 4], tolerance: i32) -> bool {
    actual.iter().zip(expected).all(|(a, e)| (i32::from(*a) - i32::from(e)).abs() <= tolerance)
}

#[test]
fn plain_layer_matches_plain_view_pixel_for_pixel() {
    let view = render_tsx(
        "plain-view",
        r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 20, top: 20, width: 80, height: 60, backgroundColor: "#ff4422", borderRadius: 12 }} />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="plain" width={120} height={100} fps={30} durationInFrames={2} component={Scene} />);
"##,
    )
    .expect("renders view");

    let layer = render_tsx(
        "plain-layer",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer style={{ position: "absolute", left: 20, top: 20, width: 80, height: 60, backgroundColor: "#ff4422", borderRadius: 12 }} />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="layer" width={120} height={100} fps={30} durationInFrames={2} component={Scene} />);
"##,
    )
    .expect("renders layer");

    assert_eq!(view.pixels, layer.pixels);
}

#[test]
fn inset_clip_cuts_edges_and_rounds_corners() {
    let frame = render_tsx(
        "inset",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        clip={{ kind: "inset", top: 20, right: 20, bottom: 20, left: 20, radius: 16 }}
        style={{ width: 120, height: 120, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="inset" width={120} height={120} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(60, 60), [255, 0, 0, 255], 2), "center: {:?}", frame.at(60, 60));
    assert!(near(frame.at(10, 60), [0, 0, 0, 255], 2), "outside left inset: {:?}", frame.at(10, 60));
    assert!(near(frame.at(21, 21), [0, 0, 0, 255], 2), "rounded top-left corner cut: {:?}", frame.at(21, 21));
    assert!(near(frame.at(40, 40), [255, 0, 0, 255], 2), "inside rounded area: {:?}", frame.at(40, 40));
}

#[test]
fn rect_clip_with_outline_keeps_outline_outside_the_clip() {
    let frame = render_tsx(
        "rect-outline",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        clip={{ kind: "rect", x: 30, y: 20, width: 60, height: 40 }}
        outline={{ color: "#00ff00", width: 4, offset: 4 }}
        style={{ position: "absolute", left: 40, top: 40, width: 120, height: 80, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="rect" width={200} height={160} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(100, 80), [255, 0, 0, 255], 2), "inside rect clip: {:?}", frame.at(100, 80));
    assert!(near(frame.at(50, 80), [0, 0, 0, 255], 2), "outside rect clip inside box: {:?}", frame.at(50, 80));
    assert!(near(frame.at(166, 80), [0, 255, 0, 255], 2), "outline outside right edge: {:?}", frame.at(166, 80));
    assert!(near(frame.at(34, 80), [0, 255, 0, 255], 2), "outline outside left edge: {:?}", frame.at(34, 80));
}

#[test]
fn circle_and_ellipse_clips_shape_without_gpu() {
    let frame = render_tsx(
        "circle-ellipse",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        clip={{ kind: "circle", cx: 80, cy: 80, radius: 50 }}
        style={{ position: "absolute", left: 0, top: 0, width: 160, height: 160, backgroundColor: "#ff0000" }}
      />
      <Layer
        clip={{ kind: "ellipse", cx: 80, cy: 80, rx: 70, ry: 25 }}
        style={{ position: "absolute", left: 160, top: 0, width: 160, height: 160, backgroundColor: "#00ff00" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="shapes" width={320} height={160} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(80, 80), [255, 0, 0, 255], 2), "circle center: {:?}", frame.at(80, 80));
    assert!(near(frame.at(40, 40), [0, 0, 0, 255], 2), "circle corner cut: {:?}", frame.at(40, 40));
    assert!(near(frame.at(295, 80), [0, 255, 0, 255], 2), "ellipse horizontal tip: {:?}", frame.at(295, 80));
    assert!(near(frame.at(240, 40), [0, 0, 0, 255], 2), "ellipse above vertical ry: {:?}", frame.at(240, 40));
}

#[test]
fn css_filter_strings_and_arrays_apply_including_drop_shadow() {
    let frame = render_tsx(
        "filters",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        filters="brightness(0.5) invert(1)"
        style={{ position: "absolute", left: 0, top: 0, width: 60, height: 60, backgroundColor: "#ff0000" }}
      />
      <Layer
        filters={[{ brightness: 1 }, { dropShadow: { x: 24, y: 0, blur: 0, color: "#0000ff" } }]}
        style={{ position: "absolute", left: 80, top: 10, width: 40, height: 40, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="filters" width={200} height={80} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(20, 20), [128, 255, 255, 255], 3), "brightness + invert: {:?}", frame.at(20, 20));
    assert!(near(frame.at(95, 30), [255, 0, 0, 255], 2), "box foreground: {:?}", frame.at(95, 30));
    assert!(near(frame.at(132, 30), [0, 0, 255, 255], 2), "dropShadow offset: {:?}", frame.at(132, 30));
}

#[test]
fn blend_mode_and_opacity_composite_against_backdrop() {
    let frame = render_tsx(
        "blend",
        r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: 120, height: 80, backgroundColor: "#ffffff" }} />
      <Layer
        blend="difference"
        opacity={1}
        style={{ position: "absolute", left: 20, top: 20, width: 40, height: 40, backgroundColor: "#ff0000" }}
      />
      <Layer
        opacity={0.5}
        style={{ position: "absolute", left: 70, top: 20, width: 40, height: 40, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="blend" width={120} height={80} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(40, 40), [0, 255, 255, 255], 3), "difference(white, red): {:?}", frame.at(40, 40));
    assert!(near(frame.at(90, 40), [255, 128, 128, 255], 3), "half-opaque red over white: {:?}", frame.at(90, 40));
}

#[test]
fn gradient_matte_masks_without_gpu() {
    let frame = render_tsx(
        "gradient-matte",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        matte="linear-gradient(to right, #000000 0%, #000000 35%, transparent 65%, transparent 100%)"
        style={{ width: 120, height: 80, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="matte" width={120} height={80} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(15, 40), [255, 0, 0, 255], 2), "opaque region: {:?}", frame.at(15, 40));
    assert!(near(frame.at(105, 40), [0, 0, 0, 255], 2), "transparent region: {:?}", frame.at(105, 40));
}

#[test]
fn animated_layer_props_change_across_frames_and_repeat_deterministically() {
    let source = r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, interpolate, Layer, useCurrentFrame } from "supermotion";
function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        clip={{
          kind: "circle",
          cx: 60,
          cy: 60,
          radius: interpolate(frame(), [0, 10], [10, 50], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }),
        }}
        filters={{
          brightness: interpolate(frame(), [0, 10], [0.25, 1.0], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }),
        }}
        style={{ width: 120, height: 120, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="anim" width={120} height={120} fps={30} durationInFrames={12} component={Scene} />);
"##;

    let f0 = render_tsx_at("anim-0", source, 0, &[]).expect("renders frame 0");
    let f10_first = render_tsx_at("anim-10a", source, 10, &[]).expect("renders frame 10");
    let f10_second = render_tsx_at("anim-10b", source, 10, &[]).expect("renders frame 10 again");
    assert_eq!(f10_first.pixels, f10_second.pixels);
    assert!(near(f0.at(90, 60), [0, 0, 0, 255], 2), "frame 0 small circle excludes x=90: {:?}", f0.at(90, 60));
    assert!(
        near(f10_first.at(90, 60), [255, 0, 0, 255], 2),
        "frame 10 large circle reveals x=90: {:?}",
        f10_first.at(90, 60)
    );
    assert!(f0.at(60, 60)[0] < f10_first.at(60, 60)[0]);
}

#[test]
fn invalid_layer_props_fail_with_descriptive_errors() {
    let cases = [
        ("bad-blend", r##"<Layer blend={"bogus" as never} style={{ width: 40, height: 40 }} />"##, "blend"),
        ("bad-blur", r##"<Layer filters={{ blur: -2 }} style={{ width: 40, height: 40 }} />"##, "blur"),
        (
            "bad-outline",
            r##"<Layer outline={{ style: "zigzag" as never }} style={{ width: 40, height: 40 }} />"##,
            "outline",
        ),
        ("bad-path", r##"<Layer clip="L 10 10" style={{ width: 40, height: 40 }} />"##, "start with M"),
    ];

    for (name, body, expected) in cases {
        let tsx = format!(
            r##"import {{ mount }} from "nsh";
import {{ AbsoluteFill, Composition, Layer }} from "supermotion";
function Scene() {{ return <AbsoluteFill>{body}</AbsoluteFill>; }}
mount(() => <Composition id="err" width={{80}} height={{80}} fps={{30}} durationInFrames={{1}} component={{Scene}} />);
"##
        );
        let error = render_tsx(name, &tsx).err().expect("invalid prop must fail render").to_string();
        assert!(error.contains(expected), "{name}: expected {expected:?} in {error:?}");
    }
}

#[test]
fn path_clip_and_evenodd_hole_render_with_gpu() {
    if !have_gpu() {
        return;
    }
    let frame = render_tsx(
        "path-evenodd",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        clip={{
          kind: "path",
          d: "M 20 20 H 180 V 180 H 20 Z M 70 70 H 130 V 130 H 70 Z",
          fillRule: "evenodd",
        }}
        style={{ width: 200, height: 200, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="path" width={200} height={200} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(45, 100), [255, 0, 0, 255], 3), "inside outer ring: {:?}", frame.at(45, 100));
    assert!(near(frame.at(100, 100), [0, 0, 0, 255], 3), "inside evenodd hole: {:?}", frame.at(100, 100));
    assert!(near(frame.at(5, 5), [0, 0, 0, 255], 3), "outside ring: {:?}", frame.at(5, 5));
}

#[test]
fn node_alpha_luminance_and_inverted_mattes_render_with_gpu() {
    if !have_gpu() {
        return;
    }
    let frame = render_tsx(
        "node-mattes",
        r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        matte={<View style={{ position: "absolute", left: 20, top: 20, width: 40, height: 40, backgroundColor: "#ffffff" }} />}
        style={{ position: "absolute", left: 0, top: 0, width: 80, height: 80, backgroundColor: "#ff0000" }}
      />
      <Layer
        matte={{
          mode: "luminance",
          element: (
            <View style={{ width: "100%", height: "100%", flexDirection: "row" }}>
              <View style={{ width: 40, height: 80, backgroundColor: "#ffffff" }} />
              <View style={{ width: 40, height: 80, backgroundColor: "#000000" }} />
            </View>
          ),
        }}
        style={{ position: "absolute", left: 80, top: 0, width: 80, height: 80, backgroundColor: "#00ff00" }}
      />
      <Layer
        matte={{
          mode: "luminance",
          invert: true,
          element: <View style={{ position: "absolute", left: 0, top: 0, width: 40, height: 80, backgroundColor: "#ffffff" }} />,
        }}
        style={{ position: "absolute", left: 160, top: 0, width: 80, height: 80, backgroundColor: "#0000ff" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="mattes" width={240} height={80} fps={30} durationInFrames={1} component={Scene} />);
"##,
    )
    .expect("renders");

    assert!(near(frame.at(40, 40), [255, 0, 0, 255], 3), "alpha matte inside: {:?}", frame.at(40, 40));
    assert!(near(frame.at(5, 5), [0, 0, 0, 255], 3), "alpha matte outside: {:?}", frame.at(5, 5));
    assert!(near(frame.at(100, 40), [0, 255, 0, 255], 3), "luma white reveals: {:?}", frame.at(100, 40));
    assert!(near(frame.at(140, 40), [0, 0, 0, 255], 3), "luma black hides: {:?}", frame.at(140, 40));
    assert!(near(frame.at(180, 40), [0, 0, 0, 255], 3), "inverted luma white hides: {:?}", frame.at(180, 40));
    assert!(near(frame.at(220, 40), [0, 0, 255, 255], 3), "inverted empty reveals: {:?}", frame.at(220, 40));
}

#[test]
fn png_image_matte_masks_by_luminance_with_gpu() {
    if !have_gpu() {
        return;
    }
    let mut mask_rgba = Vec::with_capacity(4 * 2 * 4);
    for _y in 0..2 {
        mask_rgba.extend_from_slice(&[255, 255, 255, 255]);
        mask_rgba.extend_from_slice(&[255, 255, 255, 255]);
        mask_rgba.extend_from_slice(&[0, 0, 0, 255]);
        mask_rgba.extend_from_slice(&[0, 0, 0, 255]);
    }
    let frame = render_tsx_at(
        "image-matte",
        r##"import { mount } from "nsh";
import { AbsoluteFill, Composition, Layer } from "supermotion";
import mask from "./mask.png";
function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Layer
        matte={{ src: mask, mode: "luminance", fit: "fill" }}
        style={{ width: 120, height: 80, backgroundColor: "#ff0000" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="img-matte" width={120} height={80} fps={30} durationInFrames={1} component={Scene} />);
"##,
        0,
        &[("mask.png", 4, 2, &mask_rgba)],
    )
    .expect("renders");

    assert!(near(frame.at(15, 40), [255, 0, 0, 255], 3), "white left half reveals: {:?}", frame.at(15, 40));
    assert!(near(frame.at(105, 40), [0, 0, 0, 255], 3), "black right half hides: {:?}", frame.at(105, 40));
}

#[test]
fn layered_gpu_render_hashes_match_across_worker_counts() {
    if !have_gpu() || !have_ffmpeg() {
        return;
    }
    let dir = scratch("hashes");
    std::fs::write(dir.path().join("nsh.json"), r##"{"name":"layer-hash"}"##).expect("writes config");
    let entry = dir.path().join("entry.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Layer, useCurrentFrame } from "supermotion";
function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#111111" }}>
      <Layer
        clip={`M 10 10 L ${100 + frame() * 10} 20 L 60 110 Z`}
        matte={<View style={{ width: "100%", height: "100%", backgroundColor: "#ffffff" }} />}
        filters={{ brightness: 0.7 + frame() * 0.05 }}
        outline={{ color: "#ffffff", width: 2 }}
        blend="screen"
        style={{ position: "absolute", left: 10, top: 10, width: 140, height: 120, backgroundColor: "#ff4400" }}
      />
    </AbsoluteFill>
  );
}
mount(() => <Composition id="hash" width={160} height={140} fps={30} durationInFrames={6} component={Scene} />);
"##,
    )
    .expect("writes tsx");

    let run_hashes = |workers: usize| -> Vec<String> {
        let out = dir.path().join(format!("out-{workers}.mp4"));
        let hash_path = dir.path().join(format!("hashes-{workers}.txt"));
        let mut job = RenderJob::new(&entry, &out);
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hash_path.clone());
        job.hardware = Hardware::Software;
        render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hash_path).expect("reads hashes").lines().map(str::to_owned).collect()
    };

    let one = run_hashes(1);
    assert_eq!(one.len(), 6);
    assert_eq!(one, run_hashes(4));
}
