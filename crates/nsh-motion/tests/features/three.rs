use std::path::PathBuf;

use nsh_motion::{Renderer, StillJob, render_still};
use serde_json::json;

fn decode_still(path: &std::path::Path) -> (usize, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("pixels");
    (info.width as usize, pixels)
}

fn still_in(
    name: &str,
    composition: Option<&str>,
    props: Option<serde_json::Value>,
    frame: u32,
) -> Result<(usize, Vec<u8>), nsh_motion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("three.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(name);
    let mut job = StillJob::new(entry, &out);
    job.composition = composition.map(str::to_owned);
    job.props = props;
    job.frame = frame;
    render_still(&job)?;
    Ok(decode_still(&out))
}

fn still_of(name: &str, props: Option<serde_json::Value>, frame: u32) -> Result<(usize, Vec<u8>), nsh_motion::Error> {
    still_in(name, None, props, frame)
}

fn still(props: Option<serde_json::Value>) -> Result<(usize, Vec<u8>), nsh_motion::Error> {
    still_of("cube.tsx", props, 0)
}

fn centre_pixel(width: usize, pixels: &[u8]) -> [u8; 4] {
    let height = pixels.len() / (width * 4);
    pixel_at(width, pixels, width / 2, height / 2)
}

fn pixel_at(width: usize, pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    let offset = (y * width + x) * 4;
    [pixels[offset], pixels[offset + 1], pixels[offset + 2], pixels[offset + 3]]
}

#[test]
fn a_scene_paints_its_mesh_at_the_centre() {
    let (width, pixels) = still(None).expect("renders");
    let centre = centre_pixel(width, &pixels);
    assert!(centre[0] > centre[1] + 40 && centre[3] == 255, "the red box covers the centre: {centre:?}");
}

#[test]
fn the_same_scene_renders_the_same_bytes_twice() {
    let first = still(None).expect("renders").1;
    let second = still(None).expect("renders").1;
    assert_eq!(first, second, "a 3D still is a pure function of its scene");
}

#[test]
fn an_unknown_geometry_fails_the_render_naming_mesh() {
    let error = still(Some(json!({ "geometry": "blob" }))).expect_err("blob is not a geometry");
    let message = error.to_string();
    assert!(message.contains("Mesh") && message.contains("blob"), "{message}");
}

#[test]
fn a_nan_position_fails_the_render_naming_mesh() {
    let error = still_of("mesh.tsx", Some(json!({ "x": "nope" })), 0).expect_err("NaN is not a position");
    let message = error.to_string();
    assert!(message.contains("Mesh") && message.contains("NaN"), "{message}");
}

#[test]
fn a_missing_model_fails_the_render_naming_mesh() {
    let error = still_of("mesh.tsx", Some(json!({ "src": "missing.glb" })), 0).expect_err("there is no such model");
    let message = error.to_string();
    assert!(message.contains("Mesh") && message.contains("missing.glb"), "{message}");
}

#[test]
fn text3d_stands_its_glyph_up_from_the_origin() {
    let (width, pixels) = still_of("text.tsx", None, 0).expect("renders");
    let stem = pixel_at(width, &pixels, 140, 80);
    let foot = pixel_at(width, &pixels, 170, 114);
    let top_right = pixel_at(width, &pixels, 180, 60);
    assert!(stem[0] > 150 && stem[1] < 40, "the L stem stands above the origin: {stem:?}");
    assert!(foot[0] > 150 && foot[1] < 40, "the L foot sits on the origin's line: {foot:?}");
    assert!(
        top_right[0] < 20 && top_right[1] < 20 && top_right[2] < 20,
        "the top right of an L is empty: {top_right:?}"
    );
}

#[test]
fn a_child_that_starts_late_or_ends_is_in_the_picture_only_while_mounted() {
    let (width, early) = still_of("lifecycle.tsx", None, 1).expect("renders");
    let (_, late) = still_of("lifecycle.tsx", None, 5).expect("renders");
    let sphere = (78, 120);
    assert!(pixel_at(width, &early, sphere.0, sphere.1)[1] > 150, "the sphere shows before it ends");
    assert!(pixel_at(width, &early, 160, 120)[0] < 20, "the box has not started yet");
    assert!(pixel_at(width, &late, sphere.0, sphere.1)[1] < 20, "the sphere is gone after its sequence ends");
    assert!(pixel_at(width, &late, 160, 120)[0] > 150, "the box starts at frame 3 and covers the centre");
}

#[test]
fn a_camera_straight_above_the_scene_still_renders() {
    let (width, pixels) = still_of("topdown.tsx", None, 0).expect("renders");
    let centre = pixel_at(width, &pixels, 160, 120);
    assert!(centre[0] > 150 && centre[3] == 255, "the box under a top-down camera covers the centre: {centre:?}");
}

#[test]
fn text3d_names_a_font_it_cannot_find() {
    let error = still_of("text.tsx", Some(json!({ "font": "Nope" })), 0).expect_err("there is no such font");
    let message = error.to_string();
    assert!(message.contains("Text3D") && message.contains("Nope"), "{message}");
}

#[test]
fn a_group_moves_its_children_by_its_position() {
    let (width, pixels) = still_of("group.tsx", None, 0).expect("renders");
    assert!(pixel_at(width, &pixels, 242, 120)[0] > 150, "the box sits one unit right of the centre");
    assert!(pixel_at(width, &pixels, 60, 120)[0] < 20, "the left side has no box");
}

#[test]
fn project_to_screen_puts_a_point_where_the_camera_sees_it() {
    let (width, pixels) = still_of("project.tsx", None, 0).expect("renders");
    let greens: Vec<usize> = (0..width)
        .filter(|&x| {
            let pixel = pixel_at(width, &pixels, x, 120);
            pixel[1] > 200 && pixel[0] < 60
        })
        .collect();
    let (first, last) = (greens.first().copied().expect("the marker is drawn"), greens[greens.len() - 1]);
    let centre = (first + last + 1) as f32 / 2.0;
    assert!((centre - 201.2).abs() < 1.5, "(0.5, 0, 0) projects to x 201.2 for this camera, the marker is at {centre}");
}

#[test]
fn a_turntable_camera_follows_the_frame() {
    let start = still_of("turntable.tsx", None, 0).expect("renders").1;
    let again = still_of("turntable.tsx", None, 0).expect("renders").1;
    let quarter = still_of("turntable.tsx", None, 15).expect("renders").1;
    assert_eq!(start, again, "the same frame is the same picture");
    assert_ne!(start, quarter, "a quarter turn shows the box from another side");
}

#[test]
fn a_nan_material_value_fails_the_render_naming_mesh() {
    let error = still_of("material.tsx", None, 0).expect_err("NaN is not a metalness");
    let message = error.to_string();
    assert!(message.contains("Mesh") && message.contains("metalness") && message.contains("NaN"), "{message}");
}

#[test]
fn text3d_children_must_be_one_string() {
    let error = still_of("children.tsx", None, 0).expect_err("mixed children are not one string");
    let message = error.to_string();
    assert!(message.contains("Text3D") && message.contains("one string"), "{message}");
}

#[test]
fn text3d_names_a_character_the_font_lacks() {
    let error = still_of("glyph.tsx", None, 0).expect_err("the bundled font has no CJK glyph");
    let message = error.to_string();
    assert!(message.contains("Text3D") && message.contains("no glyph"), "{message}");
}

#[test]
fn scene3d_takes_tone_mapping_fog_bloom_and_a_shadow_catcher() {
    let (width, pixels) = still_of("look.tsx", None, 0).expect("renders");
    let brand = pixel_at(width, &pixels, 160, 120);
    assert!(
        brand.iter().zip([255u8, 102, 51, 255]).all(|(a, e)| (i32::from(*a) - i32::from(e)).abs() <= 6),
        "linear tone mapping draws the emissive #ff6633 as it is, plus a little specular from the sun: {brand:?}"
    );
    let shadow = pixel_at(width, &pixels, 95, 120);
    assert!(shadow[0] < 70, "the shadow catcher darkens the white page under the sphere's shadow: {shadow:?}");
    assert_eq!(pixel_at(width, &pixels, 300, 120), [255, 255, 255, 255], "the lit catcher is clear");
    let (_, unshadowed) = still_of("look.tsx", Some(json!({ "shadows": false })), 0).expect("renders");
    assert_eq!(
        pixel_at(width, &unshadowed, 95, 120),
        [255, 255, 255, 255],
        "without shadows the catcher draws nothing"
    );
}

#[test]
fn an_unknown_tone_mapping_fails_naming_scene3d() {
    let error =
        still_of("look.tsx", Some(json!({ "toneMapping": "filmic" })), 0).expect_err("filmic is not a tone mapping");
    let message = error.to_string();
    assert!(message.contains("Scene3D") && message.contains("toneMapping") && message.contains("filmic"), "{message}");
}

#[test]
fn an_animated_scene3d_keeps_its_last_picture_while_the_next_one_settles() {
    use nsh_core::{ApproxTextEngine, MountItem, Points, Size};
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/turntable.tsx");
    let bundle = nsh_motion::compile(&entry).expect("compiles");
    let mut driver = nsh_motion::Driver::start(&bundle, Size::new(Points(320.0), Points(240.0)), 1.0, ApproxTextEngine)
        .expect("starts");
    driver.select(None).expect("selects");
    let mut sources = Vec::new();
    for frame in 0..4 {
        for item in driver.step(frame).expect("steps").batches.iter().flat_map(|batch| batch.items.iter()) {
            if let MountItem::Image { source, .. } = item {
                sources.push(source.as_ref().map(|source| source.uri.to_string()).unwrap_or_default());
            }
        }
    }
    let first = sources.iter().position(|uri| uri.contains(".nsh-motion-3d")).expect("a 3D picture");
    assert!(sources.len() > first + 1, "each frame sends a new picture: {sources:?}");
    assert!(
        sources[first..].iter().all(|uri| uri.contains(".nsh-motion-3d")),
        "no frame clears the picture: {sources:?}"
    );
}

#[test]
fn a_scene_with_fog_bloom_and_a_shadow_catcher_renders_the_same_frames_at_any_worker_count() {
    let hashes = |workers: usize| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hashes = dir.path().join("hashes.txt");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/look.tsx");
        let mut job = nsh_motion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("look-spin".to_owned());
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        nsh_motion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let one = hashes(1);
    assert_eq!(one.lines().count(), 8);
    assert_eq!(one, hashes(4));
}

fn still_with_renderer(
    name: &str,
    composition: Option<&str>,
    props: Option<serde_json::Value>,
    frame: u32,
    renderer: Renderer,
) -> Result<(usize, Vec<u8>), nsh_motion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("three.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(name);
    let mut job = StillJob::new(entry, &out);
    job.composition = composition.map(str::to_owned);
    job.props = props;
    job.frame = frame;
    job.renderer = renderer;
    render_still(&job)?;
    Ok(decode_still(&out))
}

fn edge_energy(width: usize, pixels: &[u8]) -> f64 {
    pixels
        .as_chunks::<4>()
        .0
        .chunks(width)
        .map(|row| row.windows(2).map(|pair| (f64::from(pair[1][0]) - f64::from(pair[0][0])).powi(2)).sum::<f64>())
        .sum()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let squared: f64 = a.iter().zip(b).map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2)).sum();
    let mse = squared / a.len() as f64;
    if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() }
}

fn video_hashes(fixture: &str, composition: &str, workers: usize) -> String {
    let dir = tempfile::tempdir().expect("a temp dir");
    let hashes = dir.path().join("hashes.txt");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(fixture);
    let mut job = nsh_motion::RenderJob::new(entry, dir.path().join("out.mp4"));
    job.composition = Some(composition.to_owned());
    job.concurrency = Some(workers);
    job.frame_hashes = Some(hashes.clone());
    job.hardware = nsh_media::Hardware::Software;
    nsh_motion::render(&job, |_| {}).expect("renders");
    std::fs::read_to_string(&hashes).expect("the hash file")
}

#[test]
fn nested_four_level_svg_and_sub_scene_matches_cpu_and_gpu_and_stays_deterministic() {
    let (_w, cpu) = still_with_renderer("nested.tsx", None, None, 0, Renderer::Cpu).expect("CPU renders nested");
    let amber_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 180 && p[1] > 100 && p[2] < 80).count();
    let green_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[1] > 160 && p[0] < 90 && p[2] < 120).count();
    let white_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] > 200 && p[2] > 200).count();
    assert!(amber_hits > 30, "level-4 amber SVG logo inside cube inside monitor rendered: {amber_hits}");
    assert!(green_hits > 30, "level-2 UI SVG badge rendered: {green_hits}");
    assert!(white_hits > 10, "level-2 UI SVG text rendered: {white_hits}");

    if let Ok((_, gpu)) = still_with_renderer("nested.tsx", None, None, 0, Renderer::Gpu) {
        let db = psnr(&cpu, &gpu);
        assert!(db >= 34.0, "4-level nested GPU matches CPU: {db:.2} dB");
    } else if cfg!(target_os = "macos") {
        panic!("a Mac has a Metal GPU");
    }

    let one = video_hashes("nested.tsx", "nested-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("nested.tsx", "nested-spin", 4), "nested 1T == 4T");
}

#[test]
fn an_hdri_environment_lights_the_scene_on_cpu_and_gpu_and_stays_deterministic() {
    let (width, cpu) =
        still_with_renderer("hdri.tsx", None, None, 0, nsh_motion::Renderer::Cpu).expect("CPU renders the HDRI scene");
    assert_ne!(
        pixel_at(width, &cpu, 4, 4),
        [255, 0, 255, 255],
        "background=\"environment\" paints the map, not the View"
    );
    assert_ne!(pixel_at(width, &cpu, 236, 176), [255, 0, 255, 255], "the backdrop covers the whole frame");
    assert!(
        pixel_at(width, &cpu, 4, 4)[2] > pixel_at(width, &cpu, 4, 176)[2],
        "the backdrop is brighter above than below"
    );
    let (_, clear) = still_of("hdri.tsx", Some(json!({ "clear": true })), 0).expect("renders without a backdrop");
    assert_eq!(pixel_at(width, &clear, 4, 4), [255, 0, 255, 255], "a null background leaves the View showing");
    let chrome = (20..100).flat_map(|y| (20..100).map(move |x| (x, y))).map(|(x, y)| pixel_at(width, &cpu, x, y)[0]);
    assert!(chrome.clone().max().unwrap_or_default() > 240, "the polished sphere mirrors the map's sun");
    assert!(chrome.min().unwrap_or_default() < 90, "and its dark floor");

    if let Ok((_, gpu)) = still_with_renderer("hdri.tsx", None, None, 0, nsh_motion::Renderer::Gpu) {
        let db = psnr(&cpu, &gpu);
        eprintln!("hdri GPU vs CPU: {db:.2} dB");
        assert!(db >= 34.0, "HDRI scene GPU matches CPU: {db:.2} dB");
    } else if cfg!(target_os = "macos") {
        panic!("a Mac has a Metal GPU");
    }

    let one = video_hashes("hdri.tsx", "hdri-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("hdri.tsx", "hdri-spin", 4), "HDRI 1T == 4T");
    assert_ne!(
        one.lines().next(),
        one.lines().last(),
        "the turning envRotation changes the reflections frame to frame"
    );
}

#[test]
fn a_missing_or_broken_environment_map_fails_the_render_naming_it() {
    let error = still_of("hdri.tsx", Some(json!({ "src": "missing.hdr" })), 0).expect_err("there is no such map");
    let message = error.to_string();
    assert!(message.contains("Scene3D") && message.contains("missing.hdr"), "{message}");
    use base64::Engine as _;
    let truncated =
        base64::engine::general_purpose::STANDARD.encode(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 64 +X 128\n\0\0");
    let error = still_of("hdri.tsx", Some(json!({ "src": format!("data:image/vnd.radiance;base64,{truncated}") })), 0)
        .expect_err("a truncated map fails");
    let message = error.to_string();
    assert!(message.contains("Scene3D") && message.contains("ends before"), "{message}");
}

fn banded_hdri_src() -> serde_json::Value {
    use base64::Engine as _;
    let (width, height) = (64u32, 32u32);
    let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 32 +X 64\n".to_vec();
    for _ in 0..height {
        for column in 0..width {
            let value = if column % 16 < 8 { 255 } else { 0 };
            bytes.extend_from_slice(&[value, value, value, 128]);
        }
    }
    serde_json::json!({ "src": format!("data:image/vnd.radiance;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)) })
}

fn backdrop_frame(composition: &str, frame: u32) -> (usize, Vec<u8>, Vec<u8>) {
    let (width, pixels) =
        still_in("backdrop.tsx", Some(composition), Some(banded_hdri_src()), frame).expect("renders the backdrop");
    let outside: Vec<u8> = (0..180)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|(x, y)| (*x as i64 - 120).pow(2) + (*y as i64 - 90).pow(2) > 52 * 52)
        .flat_map(|(x, y)| pixel_at(width, &pixels, x, y))
        .collect();
    (width, outside, pixels)
}

#[test]
fn background_rotation_and_blurriness_animate_every_frame_through_getters() {
    let (width, first, whole) = backdrop_frame("backdrop", 0);
    assert_ne!(pixel_at(width, &whole, 4, 4), [255, 0, 255, 255], "the backdrop covers the View");
    let centre = pixel_at(width, &whole, 120, 90);
    assert_ne!(centre, [0, 0, 0, 255], "the mirror sphere covers the centre");
    for frame in 1..4 {
        let (_, backdrop, pixels) = backdrop_frame("backdrop-spin", frame);
        assert_ne!(backdrop, first, "frame {frame}: the backgroundRotation getter turns the backdrop");
        assert_eq!(
            pixel_at(width, &pixels, 120, 90),
            centre,
            "frame {frame}: the mirror's reflection still follows envRotation"
        );
    }
    let energies: Vec<f64> =
        (0..4).map(|frame| edge_energy(width, &backdrop_frame("backdrop-blur", frame).1)).collect();
    assert!(
        energies.windows(2).all(|pair| pair[0] > pair[1]),
        "backgroundBlurriness 0, 0.25, 0.5, 0.75 lowers the backdrop's edge energy every frame: {energies:?}"
    );
    for frame in 0..4 {
        assert_eq!(
            pixel_at(width, &backdrop_frame("backdrop-blur", frame).2, 120, 90),
            centre,
            "blur frame {frame}: reflections are left alone"
        );
    }
}

#[test]
fn invalid_background_rotation_or_blurriness_fail_naming_scene3d() {
    let error = |props: serde_json::Value| still_of("backdrop.tsx", Some(props), 0).expect_err("fails").to_string();
    let message = error(json!({ "rotation": "soon" }));
    assert!(
        message.contains("Scene3D") && message.contains("backgroundRotation") && message.contains("NaN"),
        "{message}"
    );
    let message = error(json!({ "blurriness": "1.5" }));
    assert!(
        message.contains("Scene3D")
            && message.contains("backgroundBlurriness")
            && message.contains("0 to 1")
            && message.contains("1.5"),
        "{message}"
    );
    let message = error(json!({ "blurriness": "soon" }));
    assert!(
        message.contains("Scene3D") && message.contains("backgroundBlurriness") && message.contains("NaN"),
        "{message}"
    );
}

#[test]
fn a_turned_blurred_backdrop_matches_the_gpu_and_stays_deterministic() {
    let src = banded_hdri_src();
    let (_, turned) = still_with_renderer("backdrop.tsx", Some("backdrop-spin"), Some(src.clone()), 2, Renderer::Cpu)
        .expect("CPU renders the turned backdrop");
    let (_, blurred) = still_with_renderer("backdrop.tsx", Some("backdrop-blur"), Some(src.clone()), 3, Renderer::Cpu)
        .expect("CPU renders the blurred backdrop");
    let parity = |composition: &str, frame: u32, cpu: &[u8]| match still_with_renderer(
        "backdrop.tsx",
        Some(composition),
        Some(src.clone()),
        frame,
        Renderer::Gpu,
    ) {
        Ok((_, gpu)) => {
            let db = psnr(cpu, &gpu);
            eprintln!("{composition} frame {frame} GPU vs CPU: {db:.2} dB");
            assert!(db >= 34.0, "{composition} frame {frame} GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    };
    parity("backdrop-spin", 2, &turned);
    parity("backdrop-blur", 3, &blurred);
    for composition in ["backdrop-spin", "backdrop-blur"] {
        let hashes = |workers: usize| {
            let dir = tempfile::tempdir().expect("a temp dir");
            let hashes = dir.path().join("hashes.txt");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join("backdrop.tsx");
            let mut job = nsh_motion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some(composition.to_owned());
            job.props = Some(src.clone());
            job.concurrency = Some(workers);
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            nsh_motion::render(&job, |_| {}).expect("renders");
            std::fs::read_to_string(&hashes).expect("the hash file")
        };
        let one = hashes(1);
        assert_eq!(one.lines().count(), 4);
        assert_eq!(one, hashes(4), "{composition} 1T == 4T");
        assert_ne!(one.lines().next(), one.lines().last(), "{composition} changes frame to frame");
    }
}

#[test]
fn cinema_3d_features_render_with_cpu_gpu_parity_and_determinism() {
    let (width, cpu) = still_with_renderer("cinema.tsx", None, None, 0, Renderer::Cpu).expect("CPU renders cinema");
    let expected_px = (180.0 / (2.0 * (4.8_f64.hypot(1.4)) * (22.5_f64.to_radians()).tan())).round() as usize;
    let marker_rows = (4..180)
        .filter(|&y| {
            let px = pixel_at(width, &cpu, 5, y);
            px[1] > 220 && px[0] < 40 && px[2] > 100
        })
        .count();
    assert!(
        marker_rows.abs_diff(expected_px) <= 1,
        "pixelSize marker height {marker_rows} matches analytical {expected_px}"
    );

    if let Ok((_, gpu)) = still_with_renderer("cinema.tsx", None, None, 0, Renderer::Gpu) {
        let db = psnr(&cpu, &gpu);
        assert!(db >= 34.0, "cinema 3D GPU matches CPU: {db:.2} dB");
    } else if cfg!(target_os = "macos") {
        panic!("a Mac has a Metal GPU");
    }

    let one = video_hashes("cinema.tsx", "cinema-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("cinema.tsx", "cinema-spin", 4), "cinema 1T == 4T");
}

/// `animated.tsx` and its `slider.gltf`, copied side by side so the fixture's relative `src` resolves inside the
/// temporary app; the render resolves asset paths from the nearest `nsh.json` directory, the repository here.
fn animated_fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temp dir");
    for name in ["animated.tsx", "slider.gltf"] {
        let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(name);
        std::fs::copy(from, dir.path().join(name)).expect("the fixture");
    }
    let entry = dir.path().join("animated.tsx");
    (dir, entry)
}

fn animated_still(
    composition: &str,
    props: Option<serde_json::Value>,
    frame: u32,
    renderer: Renderer,
) -> Result<(usize, Vec<u8>), nsh_motion::Error> {
    let (dir, entry) = animated_fixture();
    let out = dir.path().join("three.png");
    let mut job = StillJob::new(entry, &out);
    job.composition = Some(composition.to_owned());
    job.props = props;
    job.frame = frame;
    job.renderer = renderer;
    render_still(&job)?;
    Ok(decode_still(&out))
}

#[test]
fn an_animated_gltf_plays_its_clip_frame_by_frame() {
    let still_at =
        |composition: &str, frame: u32| animated_still(composition, None, frame, Renderer::Cpu).expect("renders");
    let (width, start) = still_at("slider", 0);
    let (_, middle) = still_at("slider", 1);
    let (_, looped) = still_at("slider", 2);
    let (_, again) = still_at("slider", 3);
    assert!(
        pixel_at(width, &start, 40, 120)[0] > 150 && pixel_at(width, &start, 160, 120)[0] < 20,
        "t=0: the slider is on the left"
    );
    assert!(
        pixel_at(width, &middle, 160, 120)[0] > 150 && pixel_at(width, &middle, 40, 120)[0] < 20,
        "t=0.5: it is centred"
    );
    assert_eq!(looped, start, "t=1: a looping clip is back at its first frame");
    assert_eq!(again, middle, "t=1.5: and at t=0.5 again");
    for frame in 0..4 {
        assert_eq!(
            still_at("slider-index", frame).1,
            still_at("slider", frame).1,
            "frame {frame}: clip 0 is the clip named Slide"
        );
    }
    let (_, held) = still_at("slider-hold", 2);
    assert!(
        pixel_at(width, &held, 280, 120)[0] > 150 && pixel_at(width, &held, 160, 120)[0] < 20,
        "t=1 of a clamped clip: on the right"
    );
    assert_eq!(still_at("slider-hold", 3).1, held, "t=1.5 of a clamped clip holds t=1");
}

#[test]
fn an_animated_gltf_names_its_animation_errors() {
    let error = |composition: &str, props: Option<serde_json::Value>| {
        animated_still(composition, props, 0, Renderer::Cpu).expect_err("an error").to_string()
    };
    let message = error("slider", Some(json!({ "animation": "Nope" })));
    assert!(message.contains("Mesh: ") && message.contains("\"Nope\"") && message.contains("Slide, Spin"), "{message}");
    let message = error("slider", Some(json!({ "time": "nan" })));
    assert!(
        message.contains("Mesh: ") && message.contains("animationTime must be a finite number, got NaN"),
        "{message}"
    );
    let message = error("slider-untimed", None);
    assert!(message.contains("Mesh: ") && message.contains("animation needs animationTime"), "{message}");
}

#[test]
fn an_animated_gltf_renders_with_cpu_gpu_parity_and_determinism() {
    let (_, cpu) = animated_still("slider", None, 0, Renderer::Cpu).expect("CPU renders the slider");
    match animated_still("slider", None, 0, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&cpu, &gpu);
            assert!(db >= 35.0, "the animated GPU still matches the CPU one: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }
    let hashes = |workers: usize| {
        let (dir, entry) = animated_fixture();
        let hashes = dir.path().join("hashes.txt");
        let mut job = nsh_motion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("slider".to_owned());
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        nsh_motion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let one = hashes(1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, hashes(4), "the animated clip is 1T == 4T");
}
