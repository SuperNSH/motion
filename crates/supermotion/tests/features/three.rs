use std::path::PathBuf;

use serde_json::json;
use supermotion::{Renderer, StillJob, render_still};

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
) -> Result<(usize, Vec<u8>), supermotion::Error> {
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

fn still_of(name: &str, props: Option<serde_json::Value>, frame: u32) -> Result<(usize, Vec<u8>), supermotion::Error> {
    still_in(name, None, props, frame)
}

fn still(props: Option<serde_json::Value>) -> Result<(usize, Vec<u8>), supermotion::Error> {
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
    let bundle = supermotion::compile(&entry).expect("compiles");
    let mut driver =
        supermotion::Driver::start(&bundle, Size::new(Points(320.0), Points(240.0)), 1.0, ApproxTextEngine)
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
    let first = sources.iter().position(|uri| uri.contains(".supermotion-3d")).expect("a 3D picture");
    assert!(sources.len() > first + 1, "each frame sends a new picture: {sources:?}");
    assert!(
        sources[first..].iter().all(|uri| uri.contains(".supermotion-3d")),
        "no frame clears the picture: {sources:?}"
    );
}

#[test]
fn a_scene_with_fog_bloom_and_a_shadow_catcher_renders_the_same_frames_at_any_worker_count() {
    let hashes = |workers: usize| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hashes = dir.path().join("hashes.txt");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/look.tsx");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("look-spin".to_owned());
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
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
) -> Result<(usize, Vec<u8>), supermotion::Error> {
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
    video_hashes_with_renderer(fixture, composition, workers, Renderer::Auto)
}

fn video_hashes_with_renderer(fixture: &str, composition: &str, workers: usize, renderer: Renderer) -> String {
    let dir = tempfile::tempdir().expect("a temp dir");
    let hashes = dir.path().join("hashes.txt");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(fixture);
    let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
    job.composition = Some(composition.to_owned());
    job.concurrency = Some(workers);
    job.frame_hashes = Some(hashes.clone());
    job.hardware = nsh_media::Hardware::Software;
    job.renderer = renderer;
    supermotion::render(&job, |_| {}).expect("renders");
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
        still_with_renderer("hdri.tsx", None, None, 0, supermotion::Renderer::Cpu).expect("CPU renders the HDRI scene");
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

    if let Ok((_, gpu)) = still_with_renderer("hdri.tsx", None, None, 0, supermotion::Renderer::Gpu) {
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
            let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some(composition.to_owned());
            job.props = Some(src.clone());
            job.concurrency = Some(workers);
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            supermotion::render(&job, |_| {}).expect("renders");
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

#[test]
fn directional_spot_and_point_lights_each_cast_shadows_with_cpu_gpu_parity_and_determinism() {
    let shadowed = |props: Option<serde_json::Value>| {
        still_of("shadows.tsx", props, 0)
            .expect("renders")
            .1
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 150 && p[1] < 150 && p[2] < 170)
            .count()
    };
    let all = shadowed(None);
    assert!(all > 400, "every light's shadow darkens the catcher: {all} dark pixels");
    for (light, props) in [
        ("point", json!({ "rim": false })),
        ("second directional", json!({ "second": false })),
        ("spot", json!({ "spot": false })),
    ] {
        let fewer = shadowed(Some(props));
        assert!(fewer + 60 < all, "opting the {light} light out removes its shadow: {fewer} of {all}");
    }
    let error = still_of("shadows.tsx", Some(json!({ "bad": true })), 0).expect_err("castShadow must be a boolean");
    let message = error.to_string();
    assert!(message.contains("Light: castShadow must be true or false"), "{message}");

    if let Ok((_, gpu)) = still_with_renderer("shadows.tsx", None, None, 0, Renderer::Gpu) {
        let (_, cpu) = still_with_renderer("shadows.tsx", None, None, 0, Renderer::Cpu).expect("CPU renders");
        let db = psnr(&cpu, &gpu);
        eprintln!("multi-light shadows GPU vs CPU: {db:.2} dB");
        assert!(db >= 34.0, "multi-light shadows GPU matches CPU: {db:.2} dB");
    } else if cfg!(target_os = "macos") {
        panic!("a Mac has a Metal GPU");
    }

    let one = video_hashes("shadows.tsx", "shadows-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("shadows.tsx", "shadows-spin", 4), "multi-light shadows 1T == 4T");
    assert_ne!(one.lines().next(), one.lines().last(), "the turning camera changes the picture");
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
) -> Result<(usize, Vec<u8>), supermotion::Error> {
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
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("slider".to_owned());
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let one = hashes(1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, hashes(4), "the animated clip is 1T == 4T");
}

#[test]
fn platonic_solids_catmull_rom_and_fit_camera_render_with_cpu_gpu_parity_and_determinism() {
    let (_w, cpu) =
        still_with_renderer("platonic_spline.tsx", None, None, 0, Renderer::Cpu).expect("CPU renders platonic_spline");
    let red_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 140 && p[1] < 80 && p[2] < 80).count();
    let green_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[1] > 120 && p[0] < 90 && p[2] < 100).count();
    let blue_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[2] > 140 && p[0] < 90 && p[1] < 140).count();
    let amber_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 140 && p[1] > 90 && p[2] < 80).count();
    assert!(red_hits > 100, "tetrahedron rendered red pixels: {red_hits}");
    assert!(green_hits > 100, "octahedron rendered green pixels: {green_hits}");
    assert!(blue_hits > 100, "dodecahedron rendered blue pixels: {blue_hits}");
    assert!(amber_hits > 80, "catmullRom3 tube rendered amber pixels: {amber_hits}");

    if let Ok((_, gpu)) = still_with_renderer("platonic_spline.tsx", None, None, 0, Renderer::Gpu) {
        let db = psnr(&cpu, &gpu);
        assert!(db >= 35.0, "platonic_spline GPU matches CPU: {db:.2} dB");
    } else if cfg!(target_os = "macos") {
        panic!("a Mac has a Metal GPU");
    }

    let one = video_hashes("platonic_spline.tsx", "platonic-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("platonic_spline.tsx", "platonic-spin", 4), "platonic_spline 1T == 4T");
}

#[test]
fn clip_plane_animates_reactively_with_cpu_gpu_parity_and_determinism() {
    let still_clip = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("clip.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/clip_plane.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (width, early) = still_clip("clip-spin", None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, late) = still_clip("clip-spin", None, 3, Renderer::Cpu).expect("CPU frame 3");
    assert_ne!(early, late, "reactive clipPlane changes the cutaway across frames");
    let early_upper = pixel_at(width, &early, 120, 62);
    let late_upper = pixel_at(width, &late, 120, 62);
    assert!(early_upper[2] > early_upper[0], "frame 0 clips upper sphere at y > -0.4: {early_upper:?}");
    assert!(late_upper[0] > late_upper[2], "frame 3 reveals upper sphere up to y <= 0.6: {late_upper:?}");

    match still_clip("clip-spin", None, 1, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let (_, cpu) = still_clip("clip-spin", None, 1, Renderer::Cpu).expect("CPU frame 1");
            let db = psnr(&cpu, &gpu);
            eprintln!("tsx clipPlane GPU vs CPU: {db:.2} dB");
            assert!(db >= 35.0, "TSX clipPlane GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let (_, omitted) =
        still_clip("clip-baseline", Some(json!({ "useNull": false })), 0, Renderer::Cpu).expect("omitted");
    let (_, nulled) = still_clip("clip-baseline", Some(json!({ "useNull": true })), 0, Renderer::Cpu).expect("null");
    assert_eq!(omitted, nulled, "clipPlane: null matches omitted bit-identically");

    let hashes = |workers: usize| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hashes = dir.path().join("hashes.txt");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/clip_plane.tsx");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("clip-spin".to_owned());
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let one = hashes(1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, hashes(4), "reactive clipPlane video is 1T == 4T");
}

#[test]
fn invalid_clip_plane_in_tsx_fails_naming_clip_plane() {
    for bad in ["zero", "nan"] {
        let err = still_in("clip_plane.tsx", Some("clip-baseline"), Some(json!({ "bad": bad })), 0)
            .expect_err("invalid clipPlane should fail");
        let msg = err.to_string();
        assert!(msg.contains("clipPlane"), "expected clipPlane in TSX error for {bad}, got: {msg}");
    }
}

#[test]
fn reactive_texture_uv_offset_and_rotation_animate_across_frames_with_parity() {
    let still_at = |frame: u32, renderer: Renderer| -> (usize, Vec<u8>) {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("uv.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/uv_transform.tsx");
        let mut job = StillJob::new(entry, &out);
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).expect("renders");
        decode_still(&out)
    };

    let (w, f0_cpu) = still_at(0, Renderer::Cpu);
    let (_, f1_cpu) = still_at(1, Renderer::Cpu);
    let (_, f2_cpu) = still_at(2, Renderer::Cpu);
    let (_, f3_cpu) = still_at(3, Renderer::Cpu);

    assert!(pixel_at(w, &f0_cpu, 50, 90)[0] > 200 && pixel_at(w, &f0_cpu, 50, 90)[1] < 30, "f0 bottom-left red");
    assert!(pixel_at(w, &f0_cpu, 110, 90)[1] > 200 && pixel_at(w, &f0_cpu, 110, 90)[0] < 30, "f0 bottom-right green");
    assert!(pixel_at(w, &f0_cpu, 50, 30)[2] > 200 && pixel_at(w, &f0_cpu, 50, 30)[0] < 30, "f0 top-left blue");

    assert!(
        pixel_at(w, &f1_cpu, 50, 90)[1] > 200 && pixel_at(w, &f1_cpu, 50, 90)[0] < 30,
        "f1 offset shifts green to bottom-left"
    );
    assert!(
        pixel_at(w, &f1_cpu, 110, 90)[0] > 200 && pixel_at(w, &f1_cpu, 110, 90)[1] < 30,
        "f1 offset wraps red to bottom-right"
    );

    assert!(
        pixel_at(w, &f2_cpu, 50, 90)[1] > 200 && pixel_at(w, &f2_cpu, 50, 90)[0] < 30,
        "f2 rotation puts green at bottom-left"
    );
    assert!(
        pixel_at(w, &f2_cpu, 110, 90)[0] > 200 && pixel_at(w, &f2_cpu, 110, 90)[1] > 200,
        "f2 rotation puts yellow at bottom-right"
    );
    assert!(
        pixel_at(w, &f2_cpu, 50, 30)[0] > 200 && pixel_at(w, &f2_cpu, 50, 30)[1] < 30,
        "f2 rotation puts red at top-left"
    );
    assert!(
        pixel_at(w, &f2_cpu, 110, 30)[2] > 200 && pixel_at(w, &f2_cpu, 110, 30)[0] < 30,
        "f2 rotation puts blue at top-right"
    );

    if cfg!(target_os = "macos") {
        for (frame, cpu) in [(0, &f0_cpu), (1, &f1_cpu), (2, &f2_cpu), (3, &f3_cpu)] {
            let (_, gpu) = still_at(frame, Renderer::Gpu);
            let db = psnr(cpu, &gpu);
            assert!(db >= 40.0, "frame {frame} UV transform GPU matches CPU: {db:.2} dB");
        }
    }

    let one = video_hashes("uv_transform.tsx", "uv-transform", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("uv_transform.tsx", "uv-transform", 4), "uv_transform 1T == 4T");

    let bad_offset = still_of("uv_transform.tsx", Some(json!({ "badOffset": true })), 0)
        .expect_err("non-finite offset fails")
        .to_string();
    assert!(bad_offset.contains("offset") && bad_offset.contains("finite"), "{bad_offset}");

    let bad_rotation = still_of("uv_transform.tsx", Some(json!({ "badRotation": true })), 0)
        .expect_err("non-finite rotation fails")
        .to_string();
    assert!(bad_rotation.contains("rotation") && bad_rotation.contains("finite"), "{bad_rotation}");
}

#[test]
fn reactive_ssao_darkens_creases_across_frames_with_parity_and_determinism() {
    let still_at =
        |mode: Option<&str>, frame: u32, renderer: Renderer| -> Result<(usize, Vec<u8>), supermotion::Error> {
            let dir = tempfile::tempdir().expect("a temp dir");
            let out = dir.path().join("ssao.png");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/ssao.tsx");
            let mut job = StillJob::new(entry, &out);
            job.frame = frame;
            job.renderer = renderer;
            if let Some(mode) = mode {
                job.props = Some(json!({ "mode": mode }));
            }
            render_still(&job)?;
            Ok(decode_still(&out))
        };

    let (w, off) = still_at(Some("off"), 0, Renderer::Cpu).expect("off renders");
    let (_, bool_on) = still_at(Some("bool"), 0, Renderer::Cpu).expect("bool renders");
    let (_, f0_cpu) = still_at(None, 0, Renderer::Cpu).expect("f0 renders");
    let (_, f2_cpu) = still_at(None, 2, Renderer::Cpu).expect("f2 renders");

    let max_darken = |img: &[u8]| -> i32 {
        (88..112)
            .map(|y| i32::from(pixel_at(w, &off, 80, y)[0]) - i32::from(pixel_at(w, img, 80, y)[0]))
            .max()
            .unwrap_or(0)
    };
    assert!(max_darken(&bool_on) >= 15, "ssao=true darkens crease: {}", max_darken(&bool_on));
    let d0 = max_darken(&f0_cpu);
    let d2 = max_darken(&f2_cpu);
    assert!(d2 > d0 + 8, "reactive ssao intensity increases darkening across frames: f0={d0}, f2={d2}");

    if cfg!(target_os = "macos") {
        let (_, f2_gpu) = still_at(None, 2, Renderer::Gpu).expect("GPU renders");
        let db = psnr(&f2_cpu, &f2_gpu);
        assert!(db >= 37.0, "TSX SSAO GPU matches CPU: {db:.2} dB");
    }

    let one = video_hashes("ssao.tsx", "ssao", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("ssao.tsx", "ssao", 4), "ssao 1T == 4T");

    for bad in ["bad-radius", "bad-bias"] {
        let err = still_at(Some(bad), 0, Renderer::Cpu).expect_err("invalid ssao fails").to_string();
        assert!(err.contains("Scene3D") && err.contains("ssao"), "expected Scene3D + ssao in {err}");
    }
}

#[test]
fn reactive_points3d_animates_with_cpu_gpu_parity_and_determinism() {
    let still_points = |props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("points.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/points.tsx");
        let mut job = StillJob::new(entry, &out);
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, f0) = still_points(None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, f3) = still_points(None, 3, Renderer::Cpu).expect("CPU frame 3");
    assert_ne!(f0, f3, "reactive Points3D positions and colors animate across frames");
    let f0_left = pixel_at(w, &f0, 44, 60);
    let f0_right = pixel_at(w, &f0, 116, 60);
    assert!(f0_left[0] > 180 && f0_left[1] < 80, "frame 0 left particle is red: {f0_left:?}");
    assert!(f0_right[1] > 180 && f0_right[0] < 80, "frame 0 right particle is green: {f0_right:?}");

    let f3_left = pixel_at(w, &f3, 44, 60);
    let f3_right = pixel_at(w, &f3, 116, 60);
    assert!(f3_left[0] > 140 && f3_left[1] > 140 && f3_left[2] < 80, "frame 3 left particle is yellow: {f3_left:?}");
    assert!(f3_right[2] > 140 && f3_right[0] < 80, "frame 3 right particle is blue: {f3_right:?}");

    if cfg!(target_os = "macos") {
        for frame in [0, 3] {
            let (_, cpu) = still_points(None, frame, Renderer::Cpu).expect("CPU frame");
            let (_, gpu) = still_points(None, frame, Renderer::Gpu).expect("GPU frame");
            let db = psnr(&cpu, &gpu);
            eprintln!("tsx Points3D frame {frame} GPU vs CPU: {db:.2} dB");
            assert!(db >= 38.0, "TSX Points3D frame {frame} GPU matches CPU: {db:.2} dB");
        }
    }

    let video_with_renderer = |renderer: Renderer, workers: usize| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hashes = dir.path().join("hashes.txt");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/points.tsx");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("points-cloud".to_owned());
        job.concurrency = Some(workers);
        job.renderer = renderer;
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let cpu_one = video_with_renderer(Renderer::Cpu, 1);
    assert_eq!(cpu_one.lines().count(), 4);
    assert_eq!(cpu_one, video_with_renderer(Renderer::Cpu, 4), "points.tsx CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = video_with_renderer(Renderer::Gpu, 1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, video_with_renderer(Renderer::Gpu, 4), "points.tsx GPU 1T == 4T");
    }

    for bad in ["colors-len", "sizes-len", "neg-size", "nan-pos"] {
        let err = still_points(Some(json!({ "bad": bad })), 0, Renderer::Cpu)
            .expect_err("invalid Points3D prop should fail")
            .to_string();
        assert!(err.contains("Points3D"), "expected Points3D in error for {bad}, got: {err}");
    }
}

#[test]
fn rect_area_light_animates_reactively_emits_front_only_and_matches_cpu_gpu_parity() {
    let still_rect = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("rect.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/rect_area.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, wide) = still_rect("rect-spin", None, 0, Renderer::Cpu).expect("CPU frame 0 wide");
    let (_, tall) = still_rect("rect-spin", None, 2, Renderer::Cpu).expect("CPU frame 2 tall");
    assert_ne!(wide, tall, "switching wide vs tall rectArea changes the rendered frame");

    let highlight_span = |pixels: &[u8]| -> (usize, usize) {
        let mut min_x = usize::MAX;
        let mut max_x = 0usize;
        let mut min_y = usize::MAX;
        let mut max_y = 0usize;
        for y in 20..160 {
            for x in 10..135 {
                let p = pixel_at(w, pixels, x, y);
                if p[0] > 170 && p[1] > 170 && p[2] > 170 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        (max_x.saturating_sub(min_x), max_y.saturating_sub(min_y))
    };
    let (wide_w, wide_h) = highlight_span(&wide);
    let (tall_w, tall_h) = highlight_span(&tall);
    assert!(wide_w > wide_h * 2, "wide rectArea highlight is much wider than tall: ({wide_w}, {wide_h})");
    assert!(tall_h > tall_w * 2, "tall rectArea highlight is much taller than wide: ({tall_w}, {tall_h})");

    let (_, back) = still_rect("rect-back", None, 0, Renderer::Cpu).expect("CPU back");
    assert!(
        back.as_chunks::<4>().0.iter().all(|p| p == &[0, 0, 0, 255]),
        "back side of rectArea emitter receives zero light"
    );

    for bad in ["width", "height", "nanWidth", "target"] {
        let err = still_rect("rect-invalid", Some(json!({ "bad": bad })), 0, Renderer::Cpu)
            .expect_err("invalid rectArea light fails")
            .to_string();
        assert!(err.contains("Light"), "expected Light in error for {bad}, got: {err}");
    }

    if cfg!(target_os = "macos") {
        for (frame, cpu) in [(0, &wide), (2, &tall)] {
            let (_, gpu) = still_rect("rect-spin", None, frame, Renderer::Gpu).expect("GPU renders");
            let db = psnr(cpu, &gpu);
            eprintln!("tsx rectArea frame {frame} GPU vs CPU: {db:.2} dB");
            assert!(db >= 40.0, "frame {frame} rectArea GPU matches CPU: {db:.2} dB");
        }
        let (_, gpu_back) = still_rect("rect-back", None, 0, Renderer::Gpu).expect("GPU back");
        assert!(
            gpu_back.as_chunks::<4>().0.iter().all(|p| p == &[0, 0, 0, 255]),
            "GPU back side of rectArea emitter receives zero light"
        );
        let gpu_hashes = |workers: usize| {
            let dir = tempfile::tempdir().expect("a temp dir");
            let hashes = dir.path().join("hashes.txt");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/rect_area.tsx");
            let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some("rect-spin".to_owned());
            job.concurrency = Some(workers);
            job.renderer = Renderer::Gpu;
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            supermotion::render(&job, |_| {}).expect("renders");
            std::fs::read_to_string(&hashes).expect("the hash file")
        };
        let gpu_one = gpu_hashes(1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, gpu_hashes(4), "rectArea GPU 1T == 4T");
    }

    let one = video_hashes("rect_area.tsx", "rect-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("rect_area.tsx", "rect-spin", 4), "rectArea CPU 1T == 4T");
}

fn region_edge_energy(width: usize, pixels: &[u8], x0: usize, x1: usize, y0: usize, y1: usize) -> f64 {
    let luma = |x: usize, y: usize| {
        let p = pixel_at(width, pixels, x, y);
        0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2])
    };
    let mut sum = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = luma(x + 1, y) - luma(x, y);
            let dy = luma(x, y + 1) - luma(x, y);
            sum += dx * dx + dy * dy;
        }
    }
    sum / ((x1 - x0) * (y1 - y0)) as f64
}

#[test]
fn reactive_dof_rack_focus_renders_with_cpu_gpu_parity_and_determinism() {
    let still_dof = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("dof.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/dof.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, near_focus_cpu) = still_dof("dof-rack", None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, far_focus_cpu) = still_dof("dof-rack", None, 3, Renderer::Cpu).expect("CPU frame 3");
    assert_ne!(near_focus_cpu, far_focus_cpu, "reactive rack focus changes image across frames");

    let near_sharp_energy = region_edge_energy(w, &near_focus_cpu, 15, 115, 45, 135);
    let far_blur_energy = region_edge_energy(w, &near_focus_cpu, 125, 225, 45, 135);
    assert!(
        near_sharp_energy > far_blur_energy * 2.0,
        "frame 0 focus on near keeps near crisp ({near_sharp_energy:.1}) while far blurs ({far_blur_energy:.1})"
    );

    let near_blur_energy = region_edge_energy(w, &far_focus_cpu, 15, 115, 45, 135);
    let far_sharp_energy = region_edge_energy(w, &far_focus_cpu, 125, 225, 45, 135);
    assert!(
        far_sharp_energy > near_blur_energy * 2.0,
        "frame 3 rack focus to far keeps far crisp ({far_sharp_energy:.1}) while near blurs ({near_blur_energy:.1})"
    );

    let (_, baseline) = still_dof("dof-baseline", Some(json!({ "mode": "none" })), 0, Renderer::Cpu).expect("baseline");
    for mode in ["null", "zero-aperture", "zero-blur"] {
        let (_, variant) = still_dof("dof-baseline", Some(json!({ "mode": mode })), 0, Renderer::Cpu).expect("variant");
        assert_eq!(baseline, variant, "dof {mode} matches baseline bit-identically");
    }

    match still_dof("dof-rack", None, 1, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let (_, cpu) = still_dof("dof-rack", None, 1, Renderer::Cpu).expect("CPU frame 1");
            let db = psnr(&cpu, &gpu);
            assert!(db >= 40.0, "TSX dof rack focus GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let one = video_hashes("dof.tsx", "dof-rack", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("dof.tsx", "dof-rack", 4), "reactive dof video is 1T == 4T");
}

#[test]
fn invalid_dof_in_tsx_fails_naming_dof() {
    for mode in ["bad-focus", "bad-aperture", "bad-blur", "nan"] {
        let err = still_in("dof.tsx", Some("dof-baseline"), Some(json!({ "mode": mode })), 0)
            .expect_err("invalid dof should fail");
        let msg = err.to_string();
        assert!(msg.contains("dof") && msg.contains("Scene3D"), "expected Scene3D/dof error for {mode}, got: {msg}");
    }
}

fn morph_fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("a temp dir");
    for name in ["morph.tsx", "morph.gltf", "mesh-weights.gltf", "broken-weights.gltf"] {
        let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(name);
        std::fs::copy(from, dir.path().join(name)).expect("the fixture");
    }
    let entry = dir.path().join("morph.tsx");
    (dir, entry)
}

fn morph_still(composition: &str, frame: u32, renderer: Renderer) -> Result<(usize, Vec<u8>), supermotion::Error> {
    let (dir, entry) = morph_fixture();
    let out = dir.path().join("morph.png");
    let mut job = StillJob::new(entry, &out);
    job.composition = Some(composition.to_owned());
    job.frame = frame;
    job.renderer = renderer;
    render_still(&job)?;
    Ok(decode_still(&out))
}

#[test]
fn a_gltf_with_morph_targets_shows_its_default_weights_with_node_weights_over_mesh_weights() {
    let (width, wide) = morph_still("morph-still", 0, Renderer::Cpu).expect("node weights");
    assert!(
        pixel_at(width, &wide, 100, 120)[0] > 90 && pixel_at(width, &wide, 240, 120)[0] > 90,
        "node weights [0, 1] widen the quad to x = 78..242"
    );
    assert!(pixel_at(width, &wide, 160, 50)[0] < 20, "and leave its top edge at y = 79");
    let (_, tall) = morph_still("morph-mesh-weights", 0, Renderer::Cpu).expect("mesh weights");
    assert!(pixel_at(width, &tall, 160, 50)[0] > 90, "mesh weights [1, 0] lift the quad's top edge to y = 38");
    assert!(pixel_at(width, &tall, 100, 120)[0] < 20, "and leave its side edges at x = 119..201");
    assert!(
        pixel_at(width, &tall, 160, 120)[0] >= pixel_at(width, &wide, 160, 120)[0] + 6,
        "the tilted normals catch more of the light at (160, 120)"
    );
}

#[test]
fn a_weights_channel_plays_frame_by_frame_and_loops_or_holds() {
    let at = |composition: &str, frame: u32| morph_still(composition, frame, Renderer::Cpu).expect("renders");
    let (width, start) = at("morph", 0);
    assert!(
        pixel_at(width, &start, 160, 120)[0] > 90 && pixel_at(width, &start, 160, 70)[0] < 20,
        "t=0: the first key [0, 0] replaces the node weights, so the quad is plain"
    );
    assert!(pixel_at(width, &start, 115, 120)[0] < 20, "and narrow");
    let (_, middle) = at("morph", 1);
    assert!(pixel_at(width, &middle, 160, 60)[0] > 90, "t=0.5: weights [0.5, 0.25] lift the top edge to y = 58");
    assert!(pixel_at(width, &middle, 160, 50)[0] < 20, "but not to y = 50");
    assert!(pixel_at(width, &middle, 115, 120)[0] > 90, "and move the left edge to x = 108");
    assert!(pixel_at(width, &middle, 100, 120)[0] < 20, "but not to x = 100");
    assert_eq!(at("morph", 2).1, start, "t=1 of a looping clip is back at its first key");
    assert_eq!(at("morph", 3).1, middle, "and t=1.5 is t=0.5 again");
    for frame in 0..4 {
        assert_eq!(at("morph-index", frame).1, at("morph", frame).1, "frame {frame}: clip 0 is the clip named Blink");
    }
    let (_, held) = at("morph-hold", 2);
    assert!(
        pixel_at(width, &held, 160, 50)[0] > 90 && pixel_at(width, &held, 100, 120)[0] > 90,
        "t=1 held: weights [1, 0.5] lift the top edge to y = 38 and move the left edge to x = 98"
    );
    assert_eq!(at("morph-hold", 3).1, held, "t=1.5 of a clamped clip holds t=1");
}

#[test]
fn a_morphed_gltf_renders_with_cpu_gpu_parity_and_determinism() {
    let (_, cpu) = morph_still("morph", 1, Renderer::Cpu).expect("CPU renders the morph");
    let has_gpu = match morph_still("morph", 1, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&cpu, &gpu);
            assert!(db >= 35.0, "the morphed GPU still matches the CPU one: {db:.2} dB");
            true
        }
        Err(_) if !cfg!(target_os = "macos") => false,
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    };
    let hashes = |composition: &str, workers: usize, renderer| {
        let (dir, entry) = morph_fixture();
        let hashes = dir.path().join("hashes.txt");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some(composition.to_owned());
        job.concurrency = Some(workers);
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        job.renderer = renderer;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    for composition in ["morph", "morph-hold"] {
        let one = hashes(composition, 1, Renderer::Cpu);
        assert_eq!(one.lines().count(), 4);
        assert_eq!(one, hashes(composition, 4, Renderer::Cpu), "{composition} is 1T == 4T on the CPU");
    }
    if has_gpu {
        for composition in ["morph", "morph-hold"] {
            let one = hashes(composition, 1, Renderer::Gpu);
            assert_eq!(one, hashes(composition, 4, Renderer::Gpu), "{composition} is 1T == 4T on the GPU");
        }
    }
    let hashes_of = |composition: &str| -> Vec<String> {
        hashes(composition, 1, Renderer::Cpu)
            .lines()
            .map(|line| line.split_once(' ').expect("frame hash").1.to_owned())
            .collect()
    };
    let one = hashes_of("morph");
    assert_ne!(one[0], one[1], "the weights change the picture between frames");
    assert_eq!(one[0], one[2], "and loop");
    let held = hashes_of("morph-hold");
    assert_ne!(held[0], held[2], "a clamped clip reaches its last key");
    assert_eq!(held[2], held[3], "and holds it");
}

#[test]
fn broken_morph_weights_fail_the_render_naming_mesh() {
    let error = morph_still("morph-broken", 0, Renderer::Cpu).expect_err("one weight for two targets").to_string();
    assert!(error.contains("Mesh: ") && error.contains("1 weights") && error.contains("2 morph targets"), "{error}");
}

#[test]
fn reactive_post_fx_animates_across_frames_with_parity_and_determinism() {
    let still_post = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("post.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/post.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, f0_cpu) = still_post("post-reactive", None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, f3_cpu) = still_post("post-reactive", None, 3, Renderer::Cpu).expect("CPU frame 3");
    assert_ne!(f0_cpu, f3_cpu, "reactive post vignette & grainSeed animate across frames");
    let corner0 = pixel_at(w, &f0_cpu, 2, 2);
    let corner3 = pixel_at(w, &f3_cpu, 2, 2);
    assert!(
        i32::from(corner0[0]) + i32::from(corner0[2]) > i32::from(corner3[0]) + i32::from(corner3[2]) + 10,
        "frame 3 higher vignette darkens corner vs frame 0: f0={corner0:?} f3={corner3:?}"
    );

    let (_, baseline) =
        still_post("post-baseline", Some(json!({ "mode": "none" })), 0, Renderer::Cpu).expect("baseline");
    for mode in ["null", "defaults"] {
        let (_, variant) =
            still_post("post-baseline", Some(json!({ "mode": mode })), 0, Renderer::Cpu).expect("variant");
        assert_eq!(baseline, variant, "post {mode} matches baseline bit-identically");
    }

    match still_post("post-reactive", None, 2, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let (_, cpu) = still_post("post-reactive", None, 2, Renderer::Cpu).expect("CPU frame 2");
            let db = psnr(&cpu, &gpu);
            eprintln!("tsx post frame 2 GPU vs CPU: {db:.2} dB");
            assert!(db >= 45.0, "TSX post GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let one = video_hashes("post.tsx", "post-reactive", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("post.tsx", "post-reactive", 4), "reactive post CPU 1T == 4T");

    if cfg!(target_os = "macos") {
        let gpu_hashes = |workers: usize| {
            let dir = tempfile::tempdir().expect("a temp dir");
            let hashes = dir.path().join("hashes.txt");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/post.tsx");
            let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some("post-reactive".to_owned());
            job.concurrency = Some(workers);
            job.renderer = Renderer::Gpu;
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            supermotion::render(&job, |_| {}).expect("renders");
            std::fs::read_to_string(&hashes).expect("the hash file")
        };
        let gpu_one = gpu_hashes(1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, gpu_hashes(4), "reactive post GPU 1T == 4T");
    }
}

#[test]
fn invalid_post_fx_in_tsx_fails_naming_post() {
    for mode in ["bad-vignette", "bad-ca", "bad-saturation", "bad-contrast", "bad-grain", "bad-seed", "nan"] {
        let err = still_in("post.tsx", Some("post-baseline"), Some(json!({ "mode": mode })), 0)
            .expect_err("invalid post should fail");
        let msg = err.to_string();
        assert!(msg.contains("post") && msg.contains("Scene3D"), "expected Scene3D/post error for {mode}, got: {msg}");
    }
}

#[test]
fn frustum_circle_helpers_and_curve_math_render_with_cpu_gpu_parity_and_determinism() {
    let (_w, cpu) =
        still_with_renderer("helpers_prims.tsx", None, None, 0, Renderer::Cpu).expect("CPU renders helpers_prims");
    let orange_hits =
        cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 170 && p[1] > 70 && p[1] < 160 && p[2] < 60).count();
    let purple_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 110 && p[2] > 170 && p[1] < 110).count();
    let teal_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[1] > 130 && p[2] > 120 && p[0] < 60).count();
    let red_axis_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 180 && p[1] < 70 && p[2] < 70).count();
    let green_axis_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[1] > 160 && p[0] < 80 && p[2] < 100).count();
    let blue_axis_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[2] > 180 && p[0] < 80 && p[1] < 130).count();
    let yellow_hits = cpu.as_chunks::<4>().0.iter().filter(|p| p[0] > 170 && p[1] > 130 && p[2] < 60).count();
    assert!(orange_hits > 80, "frustum rendered orange pixels: {orange_hits}");
    assert!(purple_hits > 60, "pointed frustum rendered purple pixels: {purple_hits}");
    assert!(teal_hits > 80, "circle rendered teal pixels: {teal_hits}");
    assert!(red_axis_hits > 10, "AxesHelper3D rendered +X red pixels: {red_axis_hits}");
    assert!(green_axis_hits > 10, "AxesHelper3D rendered +Y green pixels: {green_axis_hits}");
    assert!(blue_axis_hits > 10, "AxesHelper3D rendered +Z blue pixels: {blue_axis_hits}");
    assert!(yellow_hits > 40, "cubicBezier3 tube rendered yellow pixels: {yellow_hits}");

    match still_with_renderer("helpers_prims.tsx", None, None, 0, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&cpu, &gpu);
            eprintln!("helpers_prims GPU vs CPU: {db:.2} dB");
            assert!(db >= 35.0, "helpers_prims GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let one = video_hashes("helpers_prims.tsx", "helpers-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("helpers_prims.tsx", "helpers-spin", 4), "helpers_prims CPU 1T == 4T");

    if cfg!(target_os = "macos") {
        let gpu_hashes = |workers: usize| {
            let dir = tempfile::tempdir().expect("a temp dir");
            let hashes = dir.path().join("hashes.txt");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/helpers_prims.tsx");
            let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some("helpers-spin".to_owned());
            job.concurrency = Some(workers);
            job.renderer = Renderer::Gpu;
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            supermotion::render(&job, |_| {}).expect("renders");
            std::fs::read_to_string(&hashes).expect("the hash file")
        };
        let gpu_one = gpu_hashes(1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, gpu_hashes(4), "helpers_prims GPU 1T == 4T");
    }

    for (bad, expected) in [
        ("grid-size", "GridHelper3D"),
        ("grid-div", "GridHelper3D"),
        ("axes-size", "AxesHelper3D"),
        ("axes-width", "AxesHelper3D"),
    ] {
        let err = still_in("helpers_prims.tsx", Some("helpers"), Some(json!({ "bad": bad })), 0)
            .expect_err("invalid helper prop fails")
            .to_string();
        assert!(err.contains(expected), "expected {expected} in error for {bad}, got: {err}");
    }
}

#[test]
fn reactive_sprite3d_animates_with_cpu_gpu_parity_and_determinism() {
    let still_sprite = |props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("sprite.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/sprite.tsx");
        let mut job = StillJob::new(entry, &out);
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, f0) = still_sprite(None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, f3) = still_sprite(None, 3, Renderer::Cpu).expect("CPU frame 3");
    assert_ne!(f0, f3, "reactive Sprite3D position and rotation animate across frames");

    let f0_left = pixel_at(w, &f0, 62, 60);
    let f0_right = pixel_at(w, &f0, 80, 60);
    assert!(
        f0_left[0] > 200 && f0_left[1] < 60,
        "frame 0 depthTest=false left half is red over blue cube: {f0_left:?}"
    );
    assert!(
        f0_right[1] > 200 && f0_right[0] < 60,
        "frame 0 depthTest=false right half is green over blue cube: {f0_right:?}"
    );

    let f3_top = pixel_at(w, &f3, 89, 52);
    let f3_bot = pixel_at(w, &f3, 89, 68);
    let occluded_left = pixel_at(w, &f3, 71, 60);
    assert!(f3_top[1] > 200 && f3_top[0] < 60, "frame 3 rolled 90deg top half is green: {f3_top:?}");
    assert!(f3_bot[0] > 200 && f3_bot[1] < 60, "frame 3 rolled 90deg bottom half is red: {f3_bot:?}");
    assert!(
        occluded_left[2] > 180 && occluded_left[0] < 50,
        "depthTest=true sprite behind cube stays occluded: {occluded_left:?}"
    );

    if cfg!(target_os = "macos") {
        for frame in [0, 3] {
            let (_, cpu) = still_sprite(None, frame, Renderer::Cpu).expect("CPU frame");
            let (_, gpu) = still_sprite(None, frame, Renderer::Gpu).expect("GPU frame");
            let db = psnr(&cpu, &gpu);
            eprintln!("tsx Sprite3D frame {frame} GPU vs CPU: {db:.2} dB");
            assert!(db >= 40.0, "TSX Sprite3D frame {frame} GPU matches CPU: {db:.2} dB");
        }
    }

    let video_with_renderer = |renderer: Renderer, workers: usize| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hashes = dir.path().join("hashes.txt");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/sprite.tsx");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("sprite-billboard".to_owned());
        job.concurrency = Some(workers);
        job.renderer = renderer;
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let cpu_one = video_with_renderer(Renderer::Cpu, 1);
    assert_eq!(cpu_one.lines().count(), 4);
    assert_eq!(cpu_one, video_with_renderer(Renderer::Cpu, 4), "sprite.tsx CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = video_with_renderer(Renderer::Gpu, 1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, video_with_renderer(Renderer::Gpu, 4), "sprite.tsx GPU 1T == 4T");
    }

    for bad in ["neg-size", "nan-pos", "bad-rot", "bad-opacity"] {
        let err = still_sprite(Some(json!({ "bad": bad })), 0, Renderer::Cpu)
            .expect_err("invalid Sprite3D prop should fail")
            .to_string();
        assert!(err.contains("Sprite3D"), "expected Sprite3D in error for {bad}, got: {err}");
    }
}

#[test]
fn reactive_sheen_and_toon_render_with_cpu_gpu_parity_and_determinism() {
    let still_mat = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("sheen_toon.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/sheen_toon.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, no_sheen) = still_mat("velvet", None, 0, Renderer::Cpu).expect("CPU velvet frame 0");
    let (_, with_sheen) = still_mat("velvet", None, 2, Renderer::Cpu).expect("CPU velvet frame 2");
    let (_, rough_sheen) = still_mat("velvet", None, 3, Renderer::Cpu).expect("CPU velvet frame 3");
    assert_ne!(no_sheen, with_sheen, "reactive sheen changes image");
    assert_ne!(with_sheen, rough_sheen, "reactive sheenRoughness changes image");

    let luma = |p: [u8; 4]| 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
    let rim_off = pixel_at(w, &no_sheen, 125, 80);
    let rim_on = pixel_at(w, &with_sheen, 125, 80);
    assert!(luma(rim_on) > luma(rim_off) + 20.0, "velvet rim brighter: off={rim_off:?} on={rim_on:?}");
    assert!(rim_on[0] > rim_on[1] + 20 && rim_on[2] > rim_on[1] + 10, "velvet rim magenta: {rim_on:?}");

    let (_, smooth_toon) = still_mat("toon", None, 0, Renderer::Cpu).expect("CPU toon frame 0");
    let (_, cel_toon) = still_mat("toon", None, 2, Renderer::Cpu).expect("CPU toon frame 2");
    let unique_row = |pixels: &[u8]| -> std::collections::BTreeSet<[u8; 3]> {
        (38..122)
            .map(|x| {
                let p = pixel_at(w, pixels, x, 80);
                [p[0], p[1], p[2]]
            })
            .collect()
    };
    assert!(unique_row(&smooth_toon).len() > 25, "smooth PBR has continuous gradient");
    let cel_bands = unique_row(&cel_toon);
    assert!((2..=4).contains(&cel_bands.len()), "toonSteps=3 has 2..=4 quantized bands, got {}", cel_bands.len());

    let (_, base) = still_mat("baseline", Some(json!({ "mode": "default" })), 0, Renderer::Cpu).expect("baseline");
    let (_, zero) = still_mat("baseline", Some(json!({ "mode": "explicit-zero" })), 0, Renderer::Cpu).expect("zero");
    assert_eq!(base, zero, "sheen=0 toonSteps=0 matches baseline bit-identically");

    for (comp, frame) in [("velvet", 2), ("toon", 2)] {
        match still_mat(comp, None, frame, Renderer::Gpu) {
            Ok((_, gpu)) => {
                let (_, cpu) = still_mat(comp, None, frame, Renderer::Cpu).expect("CPU frame");
                let db = psnr(&cpu, &gpu);
                assert!(db >= 45.0, "TSX {comp} GPU matches CPU: {db:.2} dB");
            }
            Err(_) if !cfg!(target_os = "macos") => {}
            Err(error) => panic!("a Mac has a Metal GPU: {error}"),
        }
    }

    for comp in ["velvet", "toon"] {
        let one = video_hashes("sheen_toon.tsx", comp, 1);
        assert_eq!(one.lines().count(), 4);
        assert_eq!(one, video_hashes("sheen_toon.tsx", comp, 4), "TSX {comp} CPU 1T == 4T");
        if cfg!(target_os = "macos") {
            let gpu_hashes = |workers: usize| {
                let dir = tempfile::tempdir().expect("a temp dir");
                let hashes = dir.path().join("hashes.txt");
                let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/sheen_toon.tsx");
                let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
                job.composition = Some(comp.to_owned());
                job.concurrency = Some(workers);
                job.renderer = Renderer::Gpu;
                job.frame_hashes = Some(hashes.clone());
                job.hardware = nsh_media::Hardware::Software;
                supermotion::render(&job, |_| {}).expect("renders");
                std::fs::read_to_string(&hashes).expect("the hash file")
            };
            let gpu_one = gpu_hashes(1);
            assert_eq!(gpu_one.lines().count(), 4);
            assert_eq!(gpu_one, gpu_hashes(4), "TSX {comp} GPU 1T == 4T");
        }
    }

    for (mode, expected) in [
        ("bad-sheen", "sheen"),
        ("bad-sheen-roughness", "sheenRoughness"),
        ("bad-toon-one", "toonSteps"),
        ("bad-toon-high", "toonSteps"),
    ] {
        let err = still_in("sheen_toon.tsx", Some("baseline"), Some(json!({ "mode": mode })), 0)
            .expect_err("invalid sheen/toon should fail");
        let msg = err.to_string();
        assert!(msg.contains(expected), "expected {expected} for {mode}, got: {msg}");
    }
}

#[test]
fn height_fog_layers_near_floor_spares_high_surfaces_and_matches_gpu_and_threads() {
    let (width, cpu) = still_in("height_fog.tsx", Some("height-fog"), None, 0).expect("CPU height fog renders");
    let bottom = pixel_at(width, &cpu, 120, 144);
    let top = pixel_at(width, &cpu, 120, 25);
    assert!(
        bottom[0] > 210 && bottom[2] < 80,
        "bottom of pillar near baseY=0 is strongly fogged toward red: {bottom:?}"
    );
    assert!(top[2] > 170 && top[0] < 95, "top of pillar high above baseY=0 stays blue and clear: {top:?}");
    assert!(
        bottom[0] > top[0] + 100 && top[2] > bottom[2] + 100,
        "strong vertical fog gradient: {bottom:?} vs {top:?}"
    );

    let (_, none) =
        still_in("height_fog.tsx", Some("height-fog"), Some(json!({ "mode": "none" })), 0).expect("baseline");
    let (_, zero) = still_in("height_fog.tsx", Some("height-fog"), Some(json!({ "mode": "zero-density" })), 0)
        .expect("zero density");
    assert_eq!(zero, none, "density = 0 height fog must match baseline bit-identically");

    let (_, high) = still_in("height_fog.tsx", Some("height-fog"), Some(json!({ "mode": "high" })), 0).expect("high");
    let high_center = pixel_at(width, &high, 120, 90);
    assert!(high_center[2] > 190 && high_center[0] < 25, "high camera and surface stay clear: {high_center:?}");

    let has_gpu = match still_with_renderer("height_fog.tsx", None, None, 0, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&cpu, &gpu);
            assert!(db >= 50.0, "TSX height fog GPU matches CPU: {db:.2} dB");
            true
        }
        Err(_) if !cfg!(target_os = "macos") => false,
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    };

    let one_cpu = video_hashes_with_renderer("height_fog.tsx", "height-fog-spin", 1, Renderer::Cpu);
    assert_eq!(one_cpu.lines().count(), 4);
    assert_eq!(
        one_cpu,
        video_hashes_with_renderer("height_fog.tsx", "height-fog-spin", 4, Renderer::Cpu),
        "height fog CPU video is 1T == 4T"
    );
    if has_gpu {
        let one_gpu = video_hashes_with_renderer("height_fog.tsx", "height-fog-spin", 1, Renderer::Gpu);
        assert_eq!(
            one_gpu,
            video_hashes_with_renderer("height_fog.tsx", "height-fog-spin", 4, Renderer::Gpu),
            "height fog GPU video is 1T == 4T"
        );
    }
}

#[test]
fn invalid_height_fog_in_tsx_fails_naming_fog() {
    for mode in ["bad-density", "bad-falloff", "bad-falloff-neg", "nan-basey", "nan-density", "nan-falloff"] {
        let err = still_in("height_fog.tsx", Some("height-fog"), Some(json!({ "mode": mode })), 0)
            .expect_err("invalid height fog should fail");
        let msg = err.to_string();
        assert!(msg.contains("fog") && msg.contains("Scene3D"), "expected Scene3D/fog error for {mode}, got: {msg}");
    }
}

#[test]
fn reactive_edges3d_renders_crisp_creases_with_cpu_gpu_parity_and_determinism() {
    let still_edges = |props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("edges.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/edges.tsx");
        let mut job = StillJob::new(entry, &out);
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, f0) = still_edges(None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, f1) = still_edges(None, 1, Renderer::Cpu).expect("CPU frame 1");
    let (_, f2) = still_edges(None, 2, Renderer::Cpu).expect("CPU frame 2");
    let (_, f3) = still_edges(None, 3, Renderer::Cpu).expect("CPU frame 3");

    assert_ne!(f0, f1, "reactive rotation animates Edges3D");
    let white_edges = f0.as_chunks::<4>().0.iter().filter(|p| p[0] > 200 && p[1] > 200 && p[2] > 200).count();
    assert!(white_edges > 100, "white crease edges stand out over dark cube: {white_edges}");
    let centre = pixel_at(w, &f0, 120, 90);
    assert!(centre[0] < 40 && centre[1] < 45 && centre[2] < 60, "dark cube face has no diagonal split: {centre:?}");

    let f2_bright = f2.as_chunks::<4>().0.iter().filter(|p| p[0] > 120 || p[1] > 120 || p[2] > 120).count();
    assert_eq!(f2_bright, 0, "reactive threshold 95 hides 90 deg cube creases: {f2_bright}");

    let cyan_edges = f3.as_chunks::<4>().0.iter().filter(|p| p[2] > p[0] + 40 && p[2] > 80).count();
    assert!(cyan_edges > 100, "reactive color and opacity draw translucent cyan edges: {cyan_edges}");

    if cfg!(target_os = "macos") {
        for frame in [0, 3] {
            let (_, cpu) = still_edges(None, frame, Renderer::Cpu).expect("CPU frame");
            let (_, gpu) = still_edges(None, frame, Renderer::Gpu).expect("GPU frame");
            let db = psnr(&cpu, &gpu);
            eprintln!("tsx Edges3D frame {frame} GPU vs CPU: {db:.2} dB");
            assert!(db >= 40.0, "TSX Edges3D frame {frame} GPU matches CPU: {db:.2} dB");
        }
    }

    let video_with_renderer = |renderer: Renderer, workers: usize| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let hashes = dir.path().join("hashes.txt");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/edges.tsx");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("edges-cube".to_owned());
        job.concurrency = Some(workers);
        job.renderer = renderer;
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };
    let cpu_one = video_with_renderer(Renderer::Cpu, 1);
    assert_eq!(cpu_one.lines().count(), 4);
    assert_eq!(cpu_one, video_with_renderer(Renderer::Cpu, 4), "edges.tsx CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = video_with_renderer(Renderer::Gpu, 1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, video_with_renderer(Renderer::Gpu, 4), "edges.tsx GPU 1T == 4T");
    }

    for bad in ["missing", "both", "bad-threshold", "bad-width", "bad-opacity", "bad-geom"] {
        let err = still_edges(Some(json!({ "bad": bad })), 0, Renderer::Cpu)
            .expect_err("invalid Edges3D prop should fail")
            .to_string();
        assert!(err.contains("Edges3D"), "expected Edges3D in error for {bad}, got: {err}");
    }
}

fn contrast(pixels: &[u8], width: usize, bounds: (usize, usize, usize, usize)) -> u64 {
    let (x0, y0, x1, y1) = bounds;
    let luma = |p: &[u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
    (y0..y1)
        .map(|y| {
            (x0..x1 - 1)
                .map(|x| luma(&pixel_at(width, pixels, x, y)).abs_diff(luma(&pixel_at(width, pixels, x + 1, y))))
                .sum::<u32>()
        })
        .sum::<u32>() as u64
}

fn region(pixels: &[u8], width: usize, bounds: (usize, usize, usize, usize)) -> Vec<[u8; 4]> {
    let (x0, y0, x1, y1) = bounds;
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| pixel_at(width, pixels, x, y))).collect()
}

#[test]
fn glass_refracts_frosts_and_tints_on_cpu_and_gpu_and_stays_deterministic() {
    let dark = json!({ "unlitEnv": true });
    let (width, cpu) = still_with_renderer("glass.tsx", None, None, 0, Renderer::Cpu).expect("CPU renders the glass");
    let (_, flat) = still_of("glass.tsx", Some(json!({ "ior": 1.0, "unlitEnv": true })), 0).expect("ior 1 renders");
    let (_, plain) = still_of("glass.tsx", Some(dark.clone()), 0).expect("clear renders");
    let glass = (70, 45, 170, 135);
    let (clear, unseen) = (region(&cpu, width, glass), region(&flat, width, glass));
    let moved = clear.iter().zip(&unseen).filter(|(a, b)| a[..3] != b[..3]).count();
    assert!(moved > clear.len() / 6, "ior 1.5 displaces the stripes seen through the sphere: {moved}");
    assert!(clear.iter().all(|p| p[3] == 255), "transmission 1 glass stays fully visible over the backdrop");
    let (_, frosted) =
        still_of("glass.tsx", Some(json!({ "unlitEnv": true, "roughness": 0.5 })), 0).expect("frosted renders");
    let (clear_contrast, frosted_contrast) = (contrast(&plain, width, glass), contrast(&frosted, width, glass));
    assert!(
        frosted_contrast * 2 < clear_contrast,
        "roughness 0.5 frosts the stripes: {frosted_contrast} vs {clear_contrast} contrast"
    );
    let (_, transparent) =
        still_of("glass.tsx", Some(json!({ "clear": true })), 0).expect("a clear background renders");
    assert_eq!(pixel_at(width, &transparent, 4, 4), [255, 0, 255, 255], "a null background leaves the View showing");
    let lit = region(&transparent, width, glass).iter().filter(|p| p[3] > 0).count();
    assert!(lit > clear.len() / 4, "over a null background the glass keeps its reflections: {lit}");

    if let Ok((_, gpu)) = still_with_renderer("glass.tsx", None, None, 0, Renderer::Gpu) {
        let db = psnr(&cpu, &gpu);
        eprintln!("glass GPU vs CPU: {db:.2} dB");
        assert!(db >= 40.0, "glass GPU matches CPU: {db:.2} dB");
    } else if cfg!(target_os = "macos") {
        panic!("a Mac has a Metal GPU");
    }

    let one = video_hashes("glass.tsx", "glass-spin", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("glass.tsx", "glass-spin", 4), "glass 1T == 4T");
    assert_ne!(one.lines().next(), one.lines().last(), "the turning backdrop moves behind the glass frame to frame");
}

#[test]
fn glass_props_out_of_range_fail_the_render_naming_mesh_and_the_field() {
    for (props, message) in [
        (json!({ "ior": 0.5 }), "material ior must be from 1 to 2.5, not 0.5"),
        (json!({ "roughness": -1 }), "material roughness must be from 0 to 1, not -1"),
    ] {
        let error = still_of("glass.tsx", Some(props), 0).expect_err("an error").to_string();
        assert!(error.contains("Mesh: ") && error.contains(message), "{message}: {error}");
    }
}

#[test]
fn reactive_anisotropy_renders_with_cpu_gpu_parity_and_determinism() {
    let still_aniso = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("anisotropy.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/anisotropy.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let wing_luma = |w: usize, pixels: &[u8], horizontal: bool| {
        let mut sum = 0.0;
        let mut count = 0usize;
        for d in 18isize..=34 {
            for sign in [-1isize, 1isize] {
                let (x, y) =
                    if horizontal { ((80 + sign * d) as usize, 80usize) } else { (80usize, (80 + sign * d) as usize) };
                let p = pixel_at(w, pixels, x, y);
                sum += 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
                count += 1;
            }
        }
        sum / count as f64
    };

    let (w, iso) = still_aniso("brushed", None, 0, Renderer::Cpu).expect("CPU frame 0");
    let (_, rot0) = still_aniso("brushed", None, 1, Renderer::Cpu).expect("CPU frame 1");
    let (_, rot90) = still_aniso("brushed", None, 2, Renderer::Cpu).expect("CPU frame 2");
    assert_ne!(iso, rot0, "reactive anisotropy changes image");
    assert_ne!(rot0, rot90, "reactive anisotropyRotation changes image");
    assert!(wing_luma(w, &rot0, true) > wing_luma(w, &rot0, false) + 40.0, "frame 1 stretches horizontally");
    assert!(wing_luma(w, &rot90, false) > wing_luma(w, &rot90, true) + 40.0, "frame 2 rotates 90 degrees vertically");

    let (_, base) = still_aniso("baseline", Some(json!({ "mode": "default" })), 0, Renderer::Cpu).expect("baseline");
    let (_, zero) = still_aniso("baseline", Some(json!({ "mode": "explicit-zero" })), 0, Renderer::Cpu).expect("zero");
    assert_eq!(base, zero, "anisotropy=0 matches baseline bit-identically on CPU");

    for frame in [1u32, 2u32] {
        match still_aniso("brushed", None, frame, Renderer::Gpu) {
            Ok((_, gpu)) => {
                let (_, cpu) = still_aniso("brushed", None, frame, Renderer::Cpu).expect("CPU frame");
                let db = psnr(&cpu, &gpu);
                assert!(db >= 45.0, "TSX anisotropy frame {frame} GPU matches CPU: {db:.2} dB");
            }
            Err(_) if !cfg!(target_os = "macos") => {}
            Err(error) => panic!("a Mac has a Metal GPU: {error}"),
        }
    }

    let one = video_hashes("anisotropy.tsx", "brushed", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("anisotropy.tsx", "brushed", 4), "TSX anisotropy CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let base_gpu =
            still_aniso("baseline", Some(json!({ "mode": "default" })), 0, Renderer::Gpu).expect("GPU base").1;
        let zero_gpu =
            still_aniso("baseline", Some(json!({ "mode": "explicit-zero" })), 0, Renderer::Gpu).expect("GPU zero").1;
        assert_eq!(base_gpu, zero_gpu, "anisotropy=0 matches baseline bit-identically on GPU");

        let gpu_hashes = |workers: usize| {
            let dir = tempfile::tempdir().expect("a temp dir");
            let hashes = dir.path().join("hashes.txt");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/anisotropy.tsx");
            let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some("brushed".to_owned());
            job.concurrency = Some(workers);
            job.renderer = Renderer::Gpu;
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            supermotion::render(&job, |_| {}).expect("renders");
            std::fs::read_to_string(&hashes).expect("the hash file")
        };
        let gpu_one = gpu_hashes(1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, gpu_hashes(4), "TSX anisotropy GPU 1T == 4T");
    }

    for (mode, expected) in [("bad-aniso-high", "anisotropy"), ("bad-aniso-neg", "anisotropy")] {
        let err = still_in("anisotropy.tsx", Some("baseline"), Some(json!({ "mode": mode })), 0)
            .expect_err("invalid anisotropy should fail");
        let msg = err.to_string();
        assert!(msg.contains(expected), "expected {expected} for {mode}, got: {msg}");
    }
}

#[test]
fn reactive_iridescence_renders_with_cpu_gpu_parity_and_determinism() {
    let still_mat = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("iridescence.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/iridescence.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, off) = still_mat("irid", None, 0, Renderer::Cpu).expect("CPU irid frame 0");
    let (_, nm_200) = still_mat("irid", None, 1, Renderer::Cpu).expect("CPU irid frame 1");
    let (_, nm_400) = still_mat("irid", None, 2, Renderer::Cpu).expect("CPU irid frame 2");
    let (_, nm_500) = still_mat("irid", None, 3, Renderer::Cpu).expect("CPU irid frame 3");
    assert_ne!(off, nm_400, "reactive iridescence changes image");
    assert_ne!(nm_200, nm_500, "reactive iridescenceThickness changes image");

    let chroma = |p: [u8; 4]| {
        let sum = (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])).max(1.0);
        [f32::from(p[0]) / sum, f32::from(p[1]) / sum, f32::from(p[2]) / sum]
    };
    let chroma_dist = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    let base_shift = chroma_dist(chroma(pixel_at(w, &off, 80, 80)), chroma(pixel_at(w, &off, 124, 80)));
    let irid_shift = chroma_dist(chroma(pixel_at(w, &nm_400, 80, 80)), chroma(pixel_at(w, &nm_400, 124, 80)));
    assert!(
        irid_shift > base_shift + 0.08,
        "iridescence increases center-to-rim hue shift: base={base_shift:.3}, irid={irid_shift:.3}"
    );

    let (_, base) = still_mat("baseline", Some(json!({ "mode": "default" })), 0, Renderer::Cpu).expect("baseline");
    let (_, zero) = still_mat("baseline", Some(json!({ "mode": "explicit-zero" })), 0, Renderer::Cpu).expect("zero");
    assert_eq!(base, zero, "iridescence=0 matches baseline bit-identically");

    match still_mat("irid", None, 2, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&nm_400, &gpu);
            assert!(db >= 45.0, "TSX iridescence GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let one = video_hashes("iridescence.tsx", "irid", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("iridescence.tsx", "irid", 4), "TSX irid CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_hashes = |workers: usize| {
            let dir = tempfile::tempdir().expect("a temp dir");
            let hashes = dir.path().join("hashes.txt");
            let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/iridescence.tsx");
            let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
            job.composition = Some("irid".to_owned());
            job.concurrency = Some(workers);
            job.renderer = Renderer::Gpu;
            job.frame_hashes = Some(hashes.clone());
            job.hardware = nsh_media::Hardware::Software;
            supermotion::render(&job, |_| {}).expect("renders");
            std::fs::read_to_string(&hashes).expect("the hash file")
        };
        let gpu_one = gpu_hashes(1);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, gpu_hashes(4), "TSX irid GPU 1T == 4T");
    }

    for (mode, expected) in
        [("bad-iridescence", "iridescence"), ("bad-ior", "iridescenceIor"), ("bad-thickness", "iridescenceThickness")]
    {
        let err = still_in("iridescence.tsx", Some("baseline"), Some(json!({ "mode": mode })), 0)
            .expect_err("invalid iridescence should fail");
        let msg = err.to_string();
        assert!(msg.contains(expected), "expected {expected} for {mode}, got: {msg}");
    }
}

#[test]
fn gltf_material_and_texture_extensions_render_with_cpu_gpu_parity_and_determinism() {
    let fixture = || {
        let dir = tempfile::tempdir().expect("a temp dir");
        for name in ["gltf_exts.tsx", "gltf_exts.gltf"] {
            let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(name);
            std::fs::copy(from, dir.path().join(name)).expect("the fixture");
        }
        let entry = dir.path().join("gltf_exts.tsx");
        (dir, entry)
    };
    let still_exts = |frame: u32, renderer: Renderer| {
        let (dir, entry) = fixture();
        let out = dir.path().join("gltf_exts.png");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some("exts".to_owned());
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (_, cpu) = still_exts(0, Renderer::Cpu).expect("CPU gltf_exts");
    match still_exts(0, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&cpu, &gpu);
            assert!(db >= 40.0, "glTF extensions GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let hashes = |workers: usize, renderer: Renderer| {
        let (dir, entry) = fixture();
        let hashes = dir.path().join("hashes.txt");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("exts".to_owned());
        job.concurrency = Some(workers);
        job.renderer = renderer;
        job.frame_hashes = Some(hashes.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hashes).expect("the hash file")
    };

    let one = hashes(1, Renderer::Cpu);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, hashes(4, Renderer::Cpu), "glTF extensions CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = hashes(1, Renderer::Gpu);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, hashes(4, Renderer::Gpu), "glTF extensions GPU 1T == 4T");
    }
}

#[test]
fn reactive_reflector_renders_with_cpu_gpu_parity_and_determinism() {
    let still_ref = |mode: &str, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("reflector.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/reflector.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some("reflector".to_owned());
        job.props = Some(json!({ "mode": mode }));
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (_, sharp) = still_ref("anim", 0, Renderer::Cpu).expect("CPU sharp reflector");
    let (_, rough) = still_ref("anim", 3, Renderer::Cpu).expect("CPU rough reflector");
    let (_, zero) = still_ref("zero", 0, Renderer::Cpu).expect("CPU zero reflector");
    let (_, none) = still_ref("none", 0, Renderer::Cpu).expect("CPU baseline without reflector");
    assert_eq!(zero, none, "reflectivity=0 matches scene without Reflector3D bit-identically");
    assert_ne!(sharp, rough, "reactive roughness changes reflection image");
    assert_ne!(sharp, none, "reflector renders visible reflection");

    match still_ref("anim", 0, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let db = psnr(&sharp, &gpu);
            assert!(db >= 40.0, "TSX Reflector3D GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let one = video_hashes("reflector.tsx", "reflector", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("reflector.tsx", "reflector", 4), "TSX reflector CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = video_hashes_with_renderer("reflector.tsx", "reflector", 1, Renderer::Gpu);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(
            gpu_one,
            video_hashes_with_renderer("reflector.tsx", "reflector", 4, Renderer::Gpu),
            "TSX reflector GPU 1T == 4T"
        );
    }

    for mode in ["bad-width", "bad-reflectivity"] {
        let err = still_ref(mode, 0, Renderer::Cpu).expect_err("invalid reflector should fail");
        assert!(err.to_string().contains("Reflector3D"), "error names Reflector3D for {mode}: {err}");
    }
}

#[test]
fn scene3d_motion_blur_preserves_hdr_and_matches_cpu_gpu_deterministically() {
    let fixture = || {
        let dir = tempfile::tempdir().expect("a temp dir");
        for name in ["motion_blur.tsx", "studio.hdr", "slider.gltf"] {
            let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three").join(name);
            std::fs::copy(from, dir.path().join(name)).expect("the fixture");
        }
        let entry = dir.path().join("motion_blur.tsx");
        (dir, entry)
    };
    let still_mb = |mode: &str, frame: u32, renderer: Renderer| {
        let (dir, entry) = fixture();
        let out = dir.path().join("blur.png");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some("blur".to_owned());
        job.props = Some(json!({ "mode": mode }));
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (w, none) = still_mb("none", 1, Renderer::Cpu).expect("CPU baseline");
    let (_, s1) = still_mb("samples1", 1, Renderer::Cpu).expect("CPU samples=1");
    let (_, sh0) = still_mb("shutter0", 1, Renderer::Cpu).expect("CPU shutterAngle=0");
    assert_eq!(s1, none, "samples=1 matches omitted motionBlur bit-identically");
    assert_eq!(sh0, none, "shutterAngle=0 matches omitted motionBlur bit-identically");

    let (_, narrow) = still_mb("narrow", 1, Renderer::Cpu).expect("CPU narrow blur");
    let (_, wide) = still_mb("wide", 1, Renderer::Cpu).expect("CPU wide blur");
    assert_ne!(narrow, none, "motion blur smears moving cube");
    let red_count = |pixels: &[u8]| pixels.as_chunks::<4>().0.iter().filter(|p| p[0] > 15).count();
    let count_none = red_count(&none);
    let count_narrow = red_count(&narrow);
    let count_wide = red_count(&wide);
    assert!(
        count_wide > count_narrow && count_narrow > count_none,
        "wider shutter yields wider trail: none={count_none} narrow={count_narrow} wide={count_wide}"
    );

    let (_, hdr_blur) = still_mb("hdr", 1, Renderer::Cpu).expect("CPU HDR blur");
    let mut max_trail = 0u8;
    for x in 0..w {
        let p = pixel_at(w, &hdr_blur, x, 60);
        if p[0] > max_trail {
            max_trail = p[0];
        }
    }
    let off_center_max = (0..w)
        .filter(|&x| (x as isize - (w / 2) as isize).abs() > 14)
        .map(|x| pixel_at(w, &hdr_blur, x, 60)[0])
        .max()
        .unwrap_or(0);
    assert!(off_center_max > 180, "linear HDR keeps moving highlight luminous instead of gray: {off_center_max}");
    assert!(max_trail > 220, "peak highlight stays bright: {max_trail}");

    let (_, cpu_bloom) = still_mb("bloom", 1, Renderer::Cpu).expect("CPU bloom+AA4 blur");
    let (_, cpu_sky) = still_mb("sky", 1, Renderer::Cpu).expect("CPU sky blur");
    let (_, cpu_gltf) = still_mb("gltf", 1, Renderer::Cpu).expect("CPU glTF blur");

    if cfg!(target_os = "macos") {
        let (_, gpu_none) = still_mb("none", 1, Renderer::Gpu).expect("GPU baseline");
        let (_, gpu_s1) = still_mb("samples1", 1, Renderer::Gpu).expect("GPU samples=1");
        let (_, gpu_sh0) = still_mb("shutter0", 1, Renderer::Gpu).expect("GPU shutterAngle=0");
        assert_eq!(gpu_s1, gpu_none, "GPU samples=1 matches omitted motionBlur bit-identically");
        assert_eq!(gpu_sh0, gpu_none, "GPU shutterAngle=0 matches omitted motionBlur bit-identically");

        for (mode, cpu) in
            [("wide", &wide), ("hdr", &hdr_blur), ("bloom", &cpu_bloom), ("sky", &cpu_sky), ("gltf", &cpu_gltf)]
        {
            let (_, gpu) = still_mb(mode, 1, Renderer::Gpu).expect("GPU blur");
            let db = psnr(cpu, &gpu);
            assert!(db >= 40.0, "Scene3D motionBlur mode={mode} GPU matches CPU: {db:.2} dB");
        }
    }

    let hashes = |workers: usize, renderer: Renderer| {
        let (dir, entry) = fixture();
        let hash_file = dir.path().join("hashes.txt");
        let mut job = supermotion::RenderJob::new(entry, dir.path().join("out.mp4"));
        job.composition = Some("blur".to_owned());
        job.props = Some(json!({ "mode": "anim" }));
        job.concurrency = Some(workers);
        job.renderer = renderer;
        job.frame_hashes = Some(hash_file.clone());
        job.hardware = nsh_media::Hardware::Software;
        supermotion::render(&job, |_| {}).expect("renders");
        std::fs::read_to_string(&hash_file).expect("the hash file")
    };

    let one = hashes(1, Renderer::Cpu);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, hashes(4, Renderer::Cpu), "motionBlur CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = hashes(1, Renderer::Gpu);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(gpu_one, hashes(4, Renderer::Gpu), "motionBlur GPU 1T == 4T");
    }

    for mode in ["bad-samples", "bad-samples-high", "bad-samples-float", "bad-shutter", "bad-shutter-neg"] {
        let err = still_mb(mode, 1, Renderer::Cpu).expect_err("invalid motionBlur should fail");
        assert!(err.to_string().contains("Scene3D"), "error names Scene3D for {mode}: {err}");
    }
}

#[test]
fn reactive_shader_material_renders_validates_and_is_deterministic() {
    let still_shader = |mode: &str, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("shader.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/shader_material.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some("shader".to_owned());
        job.props = Some(json!({ "mode": mode }));
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let cpu_err = still_shader("anim", 0, Renderer::Cpu).expect_err("CPU renderer rejects shader material");
    let cpu_msg = cpu_err.to_string();
    assert!(cpu_msg.contains("shader") && cpu_msg.contains("--renderer gpu"), "unexpected CPU error: {cpu_msg}");

    if cfg!(target_os = "macos") {
        let (_, f0) = still_shader("anim", 0, Renderer::Gpu).expect("GPU shader frame 0");
        let (_, f2) = still_shader("anim", 2, Renderer::Gpu).expect("GPU shader frame 2");
        assert_ne!(f0, f2, "reactive time uniform animates shader material");

        let bad_err = still_shader("bad", 0, Renderer::Gpu).expect_err("invalid WGSL must fail");
        assert!(
            bad_err.to_string().to_ascii_lowercase().contains("shader"),
            "invalid WGSL error must name shader: {bad_err}"
        );

        let gpu_one = video_hashes_with_renderer("shader_material.tsx", "shader", 1, Renderer::Gpu);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(
            gpu_one,
            video_hashes_with_renderer("shader_material.tsx", "shader", 4, Renderer::Gpu),
            "TSX shader material GPU 1T == 4T"
        );
    }
}

#[test]
fn pcss_and_cube_lut_asset_render_with_parity_determinism_and_validation() {
    let still_pcss_lut = |composition: &str, props: Option<serde_json::Value>, frame: u32, renderer: Renderer| {
        let dir = tempfile::tempdir().expect("a temp dir");
        let out = dir.path().join("pcss_lut.png");
        let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/three/pcss_lut.tsx");
        let mut job = StillJob::new(entry, &out);
        job.composition = Some(composition.to_owned());
        job.props = props;
        job.frame = frame;
        job.renderer = renderer;
        render_still(&job).map(|_| decode_still(&out))
    };

    let (_, pcss_none) =
        still_pcss_lut("pcss-lut", Some(json!({ "mode": "pcss-none" })), 0, Renderer::Cpu).expect("pcss none");
    let (_, pcss_zero) =
        still_pcss_lut("pcss-lut", Some(json!({ "mode": "pcss-zero" })), 0, Renderer::Cpu).expect("pcss zero");
    assert_eq!(pcss_none, pcss_zero, "shadowRadius 0 matches omitted bit-identically");

    let (_, lut_none) =
        still_pcss_lut("pcss-lut", Some(json!({ "mode": "none" })), 0, Renderer::Cpu).expect("lut none");
    let (_, lut_zero) =
        still_pcss_lut("pcss-lut", Some(json!({ "mode": "zero" })), 0, Renderer::Cpu).expect("lut zero");
    let (_, lut_half) =
        still_pcss_lut("pcss-lut", Some(json!({ "mode": "half" })), 0, Renderer::Cpu).expect("lut half");
    let (_, lut_full) =
        still_pcss_lut("pcss-lut", Some(json!({ "mode": "full" })), 0, Renderer::Cpu).expect("lut full");
    assert_eq!(lut_none, lut_zero, "lutIntensity 0 matches baseline bit-identically");
    assert_ne!(lut_none, lut_full, "warm .cube LUT transforms pixels");
    assert_ne!(lut_none, lut_half, "lutIntensity 0.5 differs from baseline");
    assert_ne!(lut_full, lut_half, "lutIntensity 0.5 differs from full");
    let (w, _) = still_pcss_lut("pcss-lut", Some(json!({ "mode": "none" })), 0, Renderer::Cpu).expect("dims");
    let base_px = pixel_at(w, &lut_none, 8, 8);
    let half_px = pixel_at(w, &lut_half, 8, 8);
    let full_px = pixel_at(w, &lut_full, 8, 8);
    let expect = |a: u8, b: u8| ((f32::from(a) + f32::from(b)) * 0.5).round() as u8;
    for ch in 0..3 {
        assert!(
            half_px[ch].abs_diff(expect(base_px[ch], full_px[ch])) <= 1,
            "TSX lutIntensity 0.5 blends halfway on ch {ch}: base={base_px:?} half={half_px:?} full={full_px:?}"
        );
    }

    match still_pcss_lut("pcss-lut-anim", None, 2, Renderer::Gpu) {
        Ok((_, gpu)) => {
            let (_, cpu) = still_pcss_lut("pcss-lut-anim", None, 2, Renderer::Cpu).expect("CPU frame 2");
            let db = psnr(&cpu, &gpu);
            eprintln!("tsx pcss+lut frame 2 GPU vs CPU: {db:.2} dB");
            assert!(db >= 40.0, "TSX pcss+lut GPU matches CPU: {db:.2} dB");
        }
        Err(_) if !cfg!(target_os = "macos") => {}
        Err(error) => panic!("a Mac has a Metal GPU: {error}"),
    }

    let one = video_hashes("pcss_lut.tsx", "pcss-lut-anim", 1);
    assert_eq!(one.lines().count(), 4);
    assert_eq!(one, video_hashes("pcss_lut.tsx", "pcss-lut-anim", 4), "TSX pcss+lut CPU 1T == 4T");
    if cfg!(target_os = "macos") {
        let gpu_one = video_hashes_with_renderer("pcss_lut.tsx", "pcss-lut-anim", 1, Renderer::Gpu);
        assert_eq!(gpu_one.lines().count(), 4);
        assert_eq!(
            gpu_one,
            video_hashes_with_renderer("pcss_lut.tsx", "pcss-lut-anim", 4, Renderer::Gpu),
            "TSX pcss+lut GPU 1T == 4T"
        );
    }

    for (mode, expected_a, expected_b) in [
        ("bad-lut", "post", "lut"),
        ("bad-intensity", "post", "lutIntensity"),
        ("bad-radius", "Light", "shadowRadius"),
        ("escape", "3D asset", "secret.cube"),
    ] {
        let err = still_pcss_lut("pcss-lut", Some(json!({ "mode": mode })), 0, Renderer::Cpu)
            .expect_err("invalid input should fail")
            .to_string();
        assert!(
            err.contains(expected_a) && err.contains(expected_b),
            "error for {mode} should contain {expected_a} & {expected_b}: {err}"
        );
    }
}
