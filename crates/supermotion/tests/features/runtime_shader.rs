use std::path::{Path, PathBuf};

use supermotion::{FramesJob, Renderer, StillJob, render_frames, render_still};

fn read_png(path: &Path) -> (usize, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("open png")));
    let mut reader = decoder.read_info().expect("png info");
    let width = reader.info().width as usize;
    let mut pixels = vec![0u8; reader.output_buffer_size().expect("size")];
    reader.next_frame(&mut pixels).expect("next frame");
    (width, pixels)
}

fn pixel(width: usize, pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * width + x) * 4;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

fn psnr_db(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mse = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| {
            let d = f64::from(x) - f64::from(y);
            d * d
        })
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0_f64 * 255.0 / mse).log10() }
}

fn ssim(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let n = a.len() as f64;
    let mean_a = a.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
    let mean_b = b.iter().map(|&v| f64::from(v)).sum::<f64>() / n;
    let (mut var_a, mut var_b, mut cov) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.iter().zip(b.iter()) {
        let da = f64::from(x) - mean_a;
        let db = f64::from(y) - mean_b;
        var_a += da * da;
        var_b += db * db;
        cov += da * db;
    }
    var_a /= n;
    var_b /= n;
    cov /= n;
    let c1 = (0.01_f64 * 255.0).powi(2);
    let c2 = (0.03_f64 * 255.0).powi(2);
    ((2.0 * mean_a * mean_b + c1) * (2.0 * cov + c2))
        / ((mean_a * mean_a + mean_b * mean_b + c1) * (var_a + var_b + c2))
}

fn write_split_png(path: &Path) {
    let mut surface = skia_safe::surfaces::raster_n32_premul((16, 16)).expect("surface");
    surface.canvas().clear(skia_safe::Color::BLUE);
    let mut red = skia_safe::Paint::default();
    red.set_color(skia_safe::Color::RED);
    surface.canvas().draw_rect(skia_safe::Rect::new(0.0, 0.0, 8.0, 16.0), &red);
    let png = surface.image_snapshot().encode(None, skia_safe::EncodedImageFormat::PNG, 100).expect("png");
    std::fs::write(path, png.as_bytes()).expect("write png");
}

fn render_sequence_bytes(
    entry: &Path,
    renderer: Renderer,
    concurrency: usize,
) -> Result<Vec<Vec<u8>>, supermotion::Error> {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut job = FramesJob::new(entry, dir.path());
    job.renderer = renderer;
    job.concurrency = Some(concurrency);
    render_frames(&job, |_| {})?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.path())
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("png"))
        .collect();
    files.sort();
    Ok(files.into_iter().map(|path| std::fs::read(path).expect("read frame png")).collect())
}

#[test]
fn standalone_runtime_shader_uniforms_cpu_gpu_parity_and_1t_4t_determinism() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("nsh.json"), "{}").expect("nsh.json");
    let entry = dir.path().join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount } from "nsh";
import { Composition, RuntimeShader, useCurrentFrame } from "supermotion";

const SKSL = `
uniform float uTime;
uniform vec2 uResolution;
uniform vec3 uGain;
uniform vec4 uColor;
uniform int uShift;

vec4 main(vec2 fragCoord) {
  vec2 uv = fragCoord / uResolution;
  float r = clamp((uv.x + uTime * 0.25) * uGain.x, 0.0, 1.0);
  float g = clamp(uv.y * uGain.y + (uShift == 1 ? 0.15 : 0.0), 0.0, 1.0);
  float b = clamp(uColor.b * uGain.z, 0.0, 1.0);
  return vec4(r, g, b, 1.0);
}
`;

function Comp() {
  const frame = useCurrentFrame();
  return (
    <RuntimeShader
      source={SKSL}
      width={96}
      height={64}
      uniforms={{
        uTime: frame() / 4,
        uResolution: [96, 64],
        uGain: [1.0, 0.8, 1.0],
        uColor: "#2060e0",
        uShift: 1,
      }}
    />
  );
}

mount(() => <Composition id="sksl" width={96} height={64} fps={30} durationInFrames={6} component={Comp} />);
"##,
    )
    .expect("write entry");

    let cpu_1t = render_sequence_bytes(&entry, Renderer::Cpu, 1).expect("cpu 1T");
    let cpu_4t = render_sequence_bytes(&entry, Renderer::Cpu, 4).expect("cpu 4T");
    assert_eq!(cpu_1t.len(), 6);
    assert_eq!(cpu_1t, cpu_4t, "CPU 1T and 4T must be bit-identical");
    assert_ne!(cpu_1t[0], cpu_1t[3], "uTime animates the shader across frames");

    let still_cpu_path = dir.path().join("cpu.png");
    let mut cpu_still = StillJob::new(&entry, &still_cpu_path);
    cpu_still.renderer = Renderer::Cpu;
    cpu_still.frame = 2;
    render_still(&cpu_still).expect("cpu still");
    let (w, cpu_px) = read_png(&still_cpu_path);
    let sample = pixel(w, &cpu_px, 80, 56);
    assert!(sample[0] > 200, "red animated gradient: {sample:?}");
    assert!(sample[1] > 180, "green vertical gradient + int shift: {sample:?}");
    assert!((i32::from(sample[2]) - 0xe0).abs() <= 2, "blue from hex color uniform: {sample:?}");

    if let Ok(gpu_1t) = render_sequence_bytes(&entry, Renderer::Gpu, 1) {
        let gpu_4t = render_sequence_bytes(&entry, Renderer::Gpu, 4).expect("gpu 4T");
        assert_eq!(gpu_1t, gpu_4t, "GPU 1T and 4T must be bit-identical");

        let still_gpu_path = dir.path().join("gpu.png");
        let mut gpu_still = StillJob::new(&entry, &still_gpu_path);
        gpu_still.renderer = Renderer::Gpu;
        gpu_still.frame = 2;
        render_still(&gpu_still).expect("gpu still");
        let (_, gpu_px) = read_png(&still_gpu_path);
        let psnr = psnr_db(&cpu_px, &gpu_px);
        let score = ssim(&cpu_px, &gpu_px);
        assert!(psnr > 40.0, "CPU vs GPU PSNR too low: {psnr:.2} dB");
        assert!(score > 0.995, "CPU vs GPU SSIM too low: {score:.6}");
    }
}

#[test]
fn multi_texture_runtime_shader_binds_asset_inline_svg_and_video() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("nsh.json"), "{}").expect("nsh.json");
    write_split_png(&dir.path().join("split.png"));

    let clip_path = dir.path().join("clip.mov");
    let has_video = std::process::Command::new(nsh_media::ffmpeg_binary())
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x00ff00:s=32x32:r=30:d=0.3", "-c:v", "qtrle"])
        .arg(&clip_path)
        .status()
        .is_ok_and(|status| status.success());

    let entry = dir.path().join("video.tsx");
    let tsx = if has_video {
        r##"import { mount } from "nsh";
import { Composition, RuntimeShader, useCurrentFrame } from "supermotion";

const SKSL = `
uniform shader uSource;
uniform shader uMask;
uniform shader uVideo;

vec4 main(vec2 fragCoord) {
  vec4 src = uSource.eval(fragCoord);
  vec4 mask = uMask.eval(fragCoord);
  vec4 vid = uVideo.eval(fragCoord);
  return mix(vec4(vid.rgb, 1.0), vec4(src.rgb, 1.0), mask.a);
}
`;

function Comp() {
  const frame = useCurrentFrame();
  return (
    <RuntimeShader
      source={SKSL}
      width={64}
      height={64}
      images={{
        uSource: { src: "split.png", tile: "clamp", filter: "nearest" },
        uMask: {
          svg: '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect x="0" y="0" width="64" height="32" fill="#ffffff"/><text x="4" y="24" font-family="Inter" font-size="14" fill="#ffffff">M</text></svg>',
          width: 64,
          height: 64,
          filter: "nearest",
        },
        uVideo: { video: "clip.mov", time: frame() / 30, filter: "nearest" },
      }}
    />
  );
}

mount(() => <Composition id="multi" width={64} height={64} fps={30} durationInFrames={2} component={Comp} />);
"##
    } else {
        r##"import { mount } from "nsh";
import { Composition, RuntimeShader } from "supermotion";

const SKSL = `
uniform shader uSource;
uniform shader uMask;

vec4 main(vec2 fragCoord) {
  vec4 src = uSource.eval(fragCoord);
  vec4 mask = uMask.eval(fragCoord);
  return mix(vec4(0.0, 1.0, 0.0, 1.0), vec4(src.rgb, 1.0), mask.a);
}
`;

function Comp() {
  return (
    <RuntimeShader
      source={SKSL}
      width={64}
      height={64}
      images={{
        uSource: { src: "split.png", tile: "clamp", filter: "nearest" },
        uMask: {
          svg: '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect x="0" y="0" width="64" height="32" fill="#ffffff"/><text x="4" y="24" font-family="Inter" font-size="14" fill="#ffffff">M</text></svg>',
          width: 64,
          height: 64,
          filter: "nearest",
        },
      }}
    />
  );
}

mount(() => <Composition id="multi" width={64} height={64} fps={30} durationInFrames={2} component={Comp} />);
"##
    };
    std::fs::write(&entry, tsx).expect("write multi entry");

    for renderer in [Renderer::Cpu, Renderer::Gpu] {
        let out = dir.path().join(format!("multi-{renderer:?}.png"));
        let mut job = StillJob::new(&entry, &out);
        job.renderer = renderer;
        let res = render_still(&job);
        if renderer == Renderer::Gpu && res.is_err() {
            continue;
        }
        res.expect("multi-texture still renders");
        let (w, px) = read_png(&out);
        let top_left = pixel(w, &px, 8, 8);
        let top_right = pixel(w, &px, 56, 8);
        let bottom = pixel(w, &px, 32, 52);
        assert!(top_left[0] > 220 && top_left[2] < 30, "{renderer:?} top-left red from PNG: {top_left:?}");
        assert!(top_right[2] > 220 && top_right[0] < 30, "{renderer:?} top-right blue from PNG: {top_right:?}");
        assert!(
            bottom[1] > 200 && bottom[0] < 40 && bottom[2] < 40,
            "{renderer:?} bottom green from video/bg outside SVG mask: {bottom:?}"
        );
    }
}

#[test]
fn runtime_shader_reports_invalid_sksl_missing_child_and_wrong_uniform_cleanly() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("nsh.json"), "{}").expect("nsh.json");

    let run = |name: &str, body: &str| -> String {
        let entry = dir.path().join(name);
        std::fs::write(&entry, body).expect("write");
        let out = dir.path().join(format!("{name}.png"));
        render_still(&StillJob::new(&entry, &out)).expect_err("must fail").to_string()
    };

    let bad_sksl = run(
        "bad_sksl.tsx",
        r##"import { mount } from "nsh";
import { Composition, RuntimeShader } from "supermotion";
mount(() => <Composition id="c" width={32} height={32} fps={30} durationInFrames={1} component={() => (
  <RuntimeShader source="vec4 main(vec2 p) { return missing_fn(p); }" width={32} height={32} />
)} />);"##,
    );
    assert!(bad_sksl.contains("SkSL") || bad_sksl.contains("missing_fn"), "{bad_sksl}");

    let missing_child = run(
        "missing_child.tsx",
        r##"import { mount } from "nsh";
import { Composition, RuntimeShader } from "supermotion";
mount(() => <Composition id="c" width={32} height={32} fps={30} durationInFrames={1} component={() => (
  <RuntimeShader source="uniform shader uMask; vec4 main(vec2 p) { return uMask.eval(p); }" width={32} height={32} />
)} />);"##,
    );
    assert!(missing_child.contains("uMask"), "{missing_child}");

    let wrong_uniform = run(
        "wrong_uniform.tsx",
        r##"import { mount } from "nsh";
import { Composition, RuntimeShader } from "supermotion";
mount(() => <Composition id="c" width={32} height={32} fps={30} durationInFrames={1} component={() => (
  <RuntimeShader source="uniform vec2 uSize; vec4 main(vec2 p) { return vec4(p / uSize, 0, 1); }" width={32} height={32} uniforms={{ uSize: [1, 2, 3] }} />
)} />);"##,
    );
    assert!(wrong_uniform.contains("uSize"), "{wrong_uniform}");
}
