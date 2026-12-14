use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use nsh_media::ffmpeg_binary;
use nsh_motion::{
    EditDocument, FramesJob, MotionBlur, RenderJob, StillJob,
    exact::{ExactOptions, Server},
    render, render_frames, render_still,
};
use serde_json::{Value, json};

const COMPOSITION: &str = "animated";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-exact-{name}-")).tempdir().expect("a temp dir")
}

fn entry_in(dir: &Path) -> PathBuf {
    let entry = dir.join("video.tsx");
    std::fs::copy(fixture("render/animated.tsx"), &entry).expect("copies the fixture");
    entry
}

fn start(entry: &Path) -> (Server, u64) {
    start_with(ExactOptions::new(entry))
}

fn start_with(options: ExactOptions) -> (Server, u64) {
    let server = Server::start(options).expect("the server starts");
    let state = wait_for(server.port(), |state| {
        state["compositions"].as_array().is_some_and(|list| !list.is_empty()) || !state["error"].is_null()
    });
    let version = state["version"].as_u64().expect("a version");
    (server, version)
}

fn wait_for(port: u16, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        let state = get(port, "/api/state").json();
        if ready(&state) {
            return state;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("the state did not reach the expected form within a minute");
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }
}

fn parse_reply(raw: &[u8]) -> Reply {
    let split = raw.windows(4).position(|window| window == b"\r\n\r\n").expect("a response head");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status =
        lines.next().and_then(|line| line.split(' ').nth(1)).and_then(|code| code.parse().ok()).expect("a status");
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    Reply { status, headers, body: raw[split + 4..].to_vec() }
}

fn raw(port: u16, text: &str) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a read timeout");
    stream.write_all(text.as_bytes()).expect("writes the request");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("the server closes the response");
    parse_reply(&bytes)
}

fn request(port: u16, host: &str, path: &str, extra: &[(&str, &str)]) -> Reply {
    let mut text = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (name, value) in extra {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str("\r\n");
    raw(port, &text)
}

fn get(port: u16, path: &str) -> Reply {
    request(port, &format!("127.0.0.1:{port}"), path, &[])
}

fn post(port: u16, path: &str, body: &str) -> Reply {
    post_with(port, &format!("127.0.0.1:{port}"), path, body, &[("Content-Type", "application/json")])
}

fn post_with(port: u16, host: &str, path: &str, body: &str, extra: &[(&str, &str)]) -> Reply {
    let mut text =
        format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (name, value) in extra {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str("\r\n");
    text.push_str(body);
    raw(port, &text)
}

fn assert_no_rebuild(port: u16, version: u64, after: &str) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        assert_eq!(get(port, "/api/state").json()["version"], version, "{after} rebuilt the preview");
        thread::sleep(Duration::from_millis(100));
    }
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn still(entry: &Path, frame: u32, scale: f32) -> (u32, u32, Vec<u8>) {
    still_with(entry, frame, scale, None)
}

fn still_with(entry: &Path, frame: u32, scale: f32, motion_blur: Option<MotionBlur>) -> (u32, u32, Vec<u8>) {
    let dir = scratch("still");
    let output = dir.path().join("still.png");
    let mut job = StillJob::new(entry, &output);
    job.frame = frame;
    job.scale = scale;
    job.motion_blur = motion_blur;
    job.system_fonts = motion_blur.is_some();
    render_still(&job).expect("renders the still");
    decode_png(&std::fs::read(&output).expect("the still"))
}

fn assert_frames_match_stills(port: u16, version: u64, comp: &str, entry: &Path, frames: &[u32]) {
    for &frame in frames {
        let reply = get(port, &format!("/frame/{version}/{comp}/{frame}.png?scale=0.5"));
        assert_eq!(reply.status, 200, "frame {frame}: {}", String::from_utf8_lossy(&reply.body));
        assert_eq!(decode_png(&reply.body), still(entry, frame, 0.5), "frame {frame} is the render's picture");
    }
}

#[test]
fn serves_the_page_and_the_state_with_the_security_headers() {
    let dir = scratch("page");
    let (server, version) = start(&entry_in(dir.path()));
    let port = server.port();
    assert!(version > 1_000_000_000, "the first version is the start-up time in seconds, got {version}");

    let page = get(port, "/");
    assert_eq!(page.status, 200);
    assert!(page.header("content-type").unwrap().starts_with("text/html"));
    let html = String::from_utf8_lossy(&page.body);
    assert!(html.contains("<!doctype html>"));
    assert!(html.contains("definition.multiline"), "multiline strings get a textarea");
    for hook in [
        "function resetLayers",
        "track.sound === true",
        "Math.max(0, (wave.end",
        "function multilineItem",
        "headers: JSON_HEADERS",
    ] {
        assert!(html.contains(hook), "the page needs {hook}");
    }
    assert!(html.contains("/api/waveform/") && html.contains("tl-wave"), "sound bars draw the waveform");
    assert!(html.contains("id=\"tl-film\"") && html.contains("FILMSTRIP_SCALE = 0.15"), "a filmstrip toggle");
    assert!(html.contains("id=\"save-props\"") && html.contains("/api/props/save"), "a save props button");
    for hook in
        ["id=\"render-dialog\"", "id=\"render-codec\"", "\"/api/render\"", "/api/render/status", "/api/render/file"]
    {
        assert!(html.contains(hook), "the render dialog needs {hook}");
    }
    for hook in ["id=\"tab-layers\"", "id=\"pick\"", "id=\"highlight\"", "/api/inspect/", "/api/selection"] {
        assert!(html.contains(hook), "the layers inspector needs {hook}");
    }
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(page.header("cache-control"), Some("no-store"));
    assert_eq!(page.header("cross-origin-resource-policy"), Some("same-origin"));
    assert_eq!(page.header("content-security-policy"), Some("frame-ancestors 'none'"));
    assert!(page.header("access-control-allow-origin").is_none(), "no CORS headers");

    let state = get(port, "/api/state").json();
    assert_eq!(state["version"], version);
    assert_eq!(state["selected"], COMPOSITION);
    assert!(state["error"].is_null());
    let composition = &state["compositions"][0];
    assert_eq!(composition["id"], COMPOSITION);
    assert_eq!(composition["width"], 320);
    assert_eq!(composition["height"], 180);
    assert_eq!(composition["durationInFrames"], 12);
    assert_eq!(composition["alpha"], false);
    server.shutdown();
}

#[test]
fn frame_five_is_the_render_still_of_frame_five() {
    let dir = scratch("frame");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();

    let reply = get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=0.5"));
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("image/png"));
    assert_eq!(reply.header("cache-control"), Some("max-age=3600, immutable"));
    let (width, height, pixels) = decode_png(&reply.body);
    assert_eq!((width, height), (160, 90));
    assert_eq!((width, height, pixels.clone()), still(&entry, 5, 0.5), "the frame is the render's picture");

    let first = decode_png(&get(port, &format!("/frame/{version}/{COMPOSITION}/0.png?scale=0.5")).body);
    assert_ne!(first.2, pixels, "the picture moves: frame 0 and frame 5 differ");
    server.shutdown();
}

#[test]
fn consecutive_frames_and_a_frame_behind_the_engine_match_the_stills() {
    let dir = scratch("sequence");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    assert_frames_match_stills(server.port(), version, COMPOSITION, &entry, &[3, 4, 8, 2]);
    server.shutdown();
}

#[test]
fn motion_blur_frames_match_the_stills() {
    let dir = scratch("blur");
    let entry = dir.path().join("video.tsx");
    let source = std::fs::read_to_string(fixture("render/motion-box.tsx")).expect("the fixture");
    let blurred =
        source.replace("durationInFrames={8}", "durationInFrames={8} motionBlur={{ samples: 4, shutterAngle: 180 }}");
    assert_ne!(blurred, source, "the fixture has a composition to blur");
    std::fs::write(&entry, blurred).expect("writes the blurred composition");
    let (server, version) = start(&entry);
    assert_frames_match_stills(server.port(), version, "box", &entry, &[3, 4, 6, 2]);
    server.shutdown();
}

#[test]
fn the_motion_blur_and_system_fonts_options_reach_the_frames_and_the_state() {
    let dir = scratch("blur-option");
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/motion-box.tsx"), &entry).expect("copies the fixture");
    let blur = MotionBlur::new(4, 180.0).expect("a motion blur");
    let mut options = ExactOptions::new(&entry);
    options.motion_blur = Some(blur);
    options.system_fonts = true;
    let (server, version) = start_with(options);
    let port = server.port();
    let state = get(port, "/api/state").json();
    assert_eq!(state["systemFonts"], true);
    assert_eq!(state["motionBlur"]["samples"], 4);
    assert_eq!(state["motionBlur"]["shutterAngle"], 180.0);
    for frame in [3, 5] {
        let reply = get(port, &format!("/frame/{version}/box/{frame}.png?scale=0.5"));
        assert_eq!(reply.status, 200, "frame {frame}: {}", String::from_utf8_lossy(&reply.body));
        let painted = decode_png(&reply.body);
        assert_eq!(painted, still_with(&entry, frame, 0.5, Some(blur)), "frame {frame} is the blurred still");
        assert_ne!(painted, still(&entry, frame, 0.5), "frame {frame} is blurred");
    }
    server.shutdown();
}

#[test]
fn a_registered_font_is_painted_the_same_as_the_still() {
    let dir = scratch("font");
    let root = dir.path().join("app");
    copy_dir(&fixture("fonts"), &root);
    let entry = root.join("late.tsx");
    let (server, version) = start(&entry);
    let comp = std::fs::read_to_string(&entry)
        .expect("the entry")
        .split("id=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("a composition id")
        .to_owned();
    assert_frames_match_stills(server.port(), version, &comp, &entry, &[3, 4]);
    server.shutdown();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a directory");
    for entry in std::fs::read_dir(from).expect("the fixture directory") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a file type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copies a fixture file");
        }
    }
}

#[test]
fn inspect_lists_the_frame_layers_and_hits_the_node_under_a_point() {
    let dir = scratch("inspect");
    let (server, version) = start(&entry_in(dir.path()));
    let port = server.port();
    for frame in [11u32, 3, 4] {
        let reply = get(port, &format!("/api/inspect/{version}/{COMPOSITION}/{frame}"));
        assert_eq!(reply.status, 200, "frame {frame}: {}", String::from_utf8_lossy(&reply.body));
        let tree = reply.json();
        assert_eq!(tree["frame"], frame);
        assert_eq!((tree["width"].as_u64(), tree["height"].as_u64()), (Some(320), Some(180)));
        let nodes = tree["nodes"].as_array().expect("nodes");
        let orange = nodes.iter().find(|node| node["color"] == "#ff8800ff").expect("the orange box");
        assert_eq!(orange["kind"], "rect");
        let left = 160.0 * f64::from(frame) / 11.0;
        let x = orange["bounds"]["x"].as_f64().expect("an x");
        assert!(
            (x - left).abs() <= 0.5,
            "frame {frame}: the box is at {x}, not at {left} rounded to the layout's points"
        );
        assert_eq!(orange["bounds"]["y"], 40.0);
        assert_eq!((orange["bounds"]["w"].as_f64(), orange["bounds"]["h"].as_f64()), (Some(80.0), Some(100.0)));
        let label = nodes.iter().find(|node| node["kind"] == "text").expect("the label");
        assert_eq!(label["text"], format!("frame {frame}"));
        for node in nodes {
            assert!(node["depth"].is_u64() && node["id"].is_u64() && node["opacity"].is_number(), "{node}");
        }
    }
    let hit = get(port, &format!("/api/inspect/{version}/{COMPOSITION}/11?x=200&y=90")).json();
    let id = hit["hit"].as_u64().expect("a node is hit") as usize;
    assert_eq!(hit["nodes"][id]["color"], "#ff8800ff");
    let miss = get(port, &format!("/api/inspect/{version}/{COMPOSITION}/11?x=-5&y=-5")).json();
    assert!(miss["hit"].is_null());
    assert_eq!(get(port, &format!("/api/inspect/{version}/{COMPOSITION}/12")).status, 404);
    assert_eq!(get(port, &format!("/api/inspect/{}/{COMPOSITION}/1", version - 1)).status, 410);
    assert_eq!(get(port, &format!("/api/inspect/{version}/{COMPOSITION}/1?x=1")).status, 400);
    server.shutdown();
}

#[test]
fn posts_from_another_origin_or_without_a_json_type_are_refused() {
    let dir = scratch("csrf");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let host = format!("127.0.0.1:{port}");
    let json = ("Content-Type", "application/json");
    let body = r#"{"composition": "animated", "frame": 1}"#;
    let forged = post_with(port, &host, "/api/selection", body, &[json, ("Origin", "http://evil.example")]);
    assert_eq!(forged.status, 403);
    assert_eq!(forged.json()["error"]["code"], "ERR_EXACT_FORBIDDEN_SITE");
    let origin = format!("http://{host}");
    assert_eq!(post_with(port, &host, "/api/selection", body, &[json, ("Origin", origin.as_str())]).status, 200);
    for (route, payload) in [
        ("/api/selection", body),
        ("/api/props", "{}"),
        ("/api/props/save", r#"{"composition": "animated", "props": {}}"#),
        ("/api/render", r#"{"composition": "animated", "output": "out.mp4"}"#),
        ("/api/render/cancel", ""),
    ] {
        for extra in [&[][..], &[("Content-Type", "text/plain")][..]] {
            let reply = post_with(port, &host, route, payload, extra);
            assert_eq!(reply.status, 415, "{route} {extra:?}: {}", String::from_utf8_lossy(&reply.body));
            assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_CONTENT_TYPE");
        }
    }
    let typed = [("Content-Type", "Application/JSON; charset=utf-8")];
    assert_eq!(post_with(port, &host, "/api/selection", body, &typed).status, 200);
    assert!(!dir.path().join("animated.props.json").exists() && !dir.path().join("out.mp4").exists());
    assert_eq!(get(port, "/api/render/status").json()["state"], "idle");
    server.shutdown();
}

#[test]
fn a_posted_selection_is_read_back_and_a_bad_one_is_refused() {
    let dir = scratch("selection");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    assert!(get(port, "/api/selection").json()["selection"].is_null());
    let selection = json!({
        "composition": COMPOSITION,
        "frame": 4,
        "node": { "id": 2, "kind": "rect", "bounds": { "x": 58.0, "y": 40.0, "w": 80.0, "h": 100.0 } },
    });
    let posted = post(port, "/api/selection", &selection.to_string());
    assert_eq!(posted.status, 200, "{}", String::from_utf8_lossy(&posted.body));
    assert_eq!(get(port, "/api/selection").json()["selection"], selection);
    assert_eq!(post(port, "/api/selection", "[1]").status, 400);
    assert_eq!(post(port, "/api/selection", r#"{"frame": 1}"#).status, 400, "a selection names its composition");
    assert_eq!(post(port, "/api/selection", r#"{"composition": "animated", "frame": -1}"#).status, 400);
    assert_eq!(post(port, "/api/selection", "null").status, 200);
    assert!(get(port, "/api/selection").json()["selection"].is_null());
    server.shutdown();
}

#[test]
fn saved_props_land_next_to_the_entry_or_in_the_props_file_and_never_outside() {
    let dir = scratch("save");
    let entry = entry_in(dir.path());
    let props = json!({ "title": "Saved\nline", "count": 3 });
    let body = json!({ "composition": COMPOSITION, "props": props }).to_string();
    let (server, version) = start(&entry);
    let port = server.port();
    let reply = post(port, "/api/props/save", &body);
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    assert_no_rebuild(port, version, "saving props");
    let saved = dir.path().join("animated.props.json");
    let text = std::fs::read_to_string(&saved).expect("the saved props");
    assert_eq!(serde_json::from_str::<Value>(&text).expect("JSON"), props);
    assert!(text.ends_with("}\n") && text.contains("\n  \""), "the file is pretty-printed: {text}");
    assert!(reply.json()["path"].as_str().expect("a path").ends_with("animated.props.json"));
    let unknown = post(port, "/api/props/save", &json!({ "composition": "nope", "props": {} }).to_string());
    assert_eq!(unknown.status, 404);
    let list = post(port, "/api/props/save", &json!({ "composition": COMPOSITION, "props": [1] }).to_string());
    assert_eq!(list.status, 400);
    server.shutdown();

    let mut options = ExactOptions::new(&entry);
    options.props_file = Some(dir.path().join("looks/custom.json"));
    let (server, _) = start_with(options);
    assert_eq!(post(server.port(), "/api/props/save", &body).status, 200);
    let custom = std::fs::read_to_string(dir.path().join("looks/custom.json")).expect("the --props file");
    assert_eq!(serde_json::from_str::<Value>(&custom).expect("JSON"), props);
    server.shutdown();

    let mut options = ExactOptions::new(&entry);
    options.props_file = Some(dir.path().join("nsh.json"));
    let (server, _) = start_with(options);
    let manifest = post(server.port(), "/api/props/save", &body);
    assert_eq!(manifest.status, 403, "the app manifest is never overwritten");
    assert!(!dir.path().join("nsh.json").exists());
    server.shutdown();

    let elsewhere = scratch("save-outside");
    let mut options = ExactOptions::new(&entry);
    options.props_file = Some(elsewhere.path().join("props.json"));
    let (server, _) = start_with(options);
    let refused = post(server.port(), "/api/props/save", &body);
    assert_eq!(refused.status, 403);
    assert_eq!(refused.json()["error"]["code"], "ERR_EXACT_OUTSIDE_PROJECT");
    assert!(!elsewhere.path().join("props.json").exists());
    server.shutdown();
}

#[test]
fn a_render_request_is_refused_outside_the_project_or_out_of_shape() {
    let dir = scratch("render-refused");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let status = get(port, "/api/render/status");
    assert_eq!(status.status, 200);
    assert_eq!(status.json()["state"], "idle");
    assert_eq!(get(port, "/api/render/file").status, 404);
    let ask = |fields: Value| {
        let mut body = json!({ "composition": COMPOSITION, "output": "out.mp4", "codec": "h264" });
        for (key, value) in fields.as_object().expect("fields") {
            body[key] = value.clone();
        }
        post(port, "/api/render", &body.to_string())
    };
    for output in ["../escape.mp4", "/tmp/escape.mp4", "renders/../../escape.mp4"] {
        let reply = ask(json!({ "output": output }));
        assert_eq!(reply.status, 403, "{output}");
        assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_OUTSIDE_PROJECT");
    }
    assert!(!dir.path().parent().expect("a parent").join("escape.mp4").exists());
    assert_eq!(ask(json!({ "output": "clip.gif" })).status, 400, "the extension follows the codec");
    assert_eq!(ask(json!({ "codec": "theora" })).status, 400);
    assert_eq!(ask(json!({ "frames": { "first": 4, "last": 12 } })).status, 400, "frames past the end");
    assert_eq!(ask(json!({ "frames": { "first": 5, "last": 4 } })).status, 400);
    assert_eq!(ask(json!({ "scale": 0 })).status, 400);
    assert_eq!(ask(json!({ "composition": "nope" })).status, 404);
    assert_eq!(get(port, "/api/render/status").json()["state"], "idle", "nothing started");
    server.shutdown();
}

#[test]
fn a_render_from_the_studio_reports_progress_and_serves_its_file() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("render-studio");
    let (server, version) = start(&entry_in(dir.path()));
    let port = server.port();
    let body = json!({
        "composition": COMPOSITION,
        "output": "renders/clip.mp4",
        "codec": "h264",
        "scale": 0.5,
        "frames": { "first": 2, "last": 9 },
    });
    let started = post(port, "/api/render", &body.to_string());
    assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        let status = get(port, "/api/render/status").json();
        if status["state"] != "running" {
            break status;
        }
        assert!(Instant::now() < deadline, "the render did not end within two minutes");
        thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["total"], 8);
    assert_eq!(status["frame"], 8);
    assert_eq!(status["output"], "renders/clip.mp4");
    let written = dir.path().join("renders/clip.mp4");
    assert!(written.is_file());
    let id = status["id"].as_u64().expect("a render id");
    assert_eq!(get(port, &format!("/api/render/file?id={}", id + 1)).status, 410, "another render's id is stale");
    let file = get(port, &format!("/api/render/file?id={id}"));
    assert_eq!(file.status, 200);
    assert_eq!(file.header("content-length"), Some(file.body.len().to_string().as_str()));
    assert_eq!(file.header("content-type"), Some("video/mp4"));
    assert!(file.header("content-disposition").is_some_and(|value| value.contains("clip.mp4")));
    assert_eq!(&file.body[4..8], b"ftyp");
    assert_eq!(file.body, std::fs::read(&written).expect("the rendered file"));
    assert_no_rebuild(port, version, "writing the render");
    server.shutdown();
}

#[test]
fn a_running_render_refuses_a_second_and_a_cancel_ends_it() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("render-cancel");
    let (server, _) = start(&long_composition(dir.path(), 20_000));
    let port = server.port();
    let body = json!({ "composition": COMPOSITION, "output": "long.mp4", "codec": "h264" }).to_string();
    assert_eq!(post(port, "/api/render", &body).status, 202);
    let other = json!({ "composition": COMPOSITION, "output": "other/nested/x.mp4", "codec": "h264" }).to_string();
    let second = post(port, "/api/render", &other);
    assert_eq!(second.status, 409, "one render at a time");
    assert!(!dir.path().join("other").exists(), "a refused render makes no directories");
    assert_eq!(second.json()["error"]["code"], "ERR_EXACT_BUSY");
    assert_eq!(
        post_with(
            port,
            &format!("127.0.0.1:{port}"),
            "/api/render/cancel",
            "",
            &[("Content-Type", "application/json")]
        )
        .status,
        202
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while get(port, "/api/render/status").json()["state"] == "running" {
        assert!(Instant::now() < deadline, "the cancelled render did not stop within a minute");
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(get(port, "/api/render/status").json()["state"], "cancelled");
    assert_eq!(get(port, "/api/render/file").status, 404);
    server.shutdown();
}

#[test]
fn frames_out_of_range_and_unknown_compositions_are_not_found() {
    let dir = scratch("range");
    let (server, version) = start(&entry_in(dir.path()));
    let port = server.port();
    let past = get(port, &format!("/frame/{version}/{COMPOSITION}/12.png?scale=0.5"));
    assert_eq!(past.status, 404);
    assert_eq!(past.json()["error"]["code"], "ERR_EXACT_FRAME_RANGE");
    let unknown = get(port, &format!("/frame/{version}/nope/1.png?scale=0.5"));
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["error"]["code"], "ERR_EXACT_NOT_FOUND");
    assert_eq!(get(port, "/nope").status, 404);
    server.shutdown();
}

#[test]
fn a_foreign_host_is_refused_and_the_loopback_names_are_allowed() {
    let dir = scratch("host");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    assert_eq!(request(port, "evil.example", "/api/state", &[]).status, 403);
    assert_eq!(request(port, &format!("127.0.0.1:{}", port.wrapping_add(1)), "/api/state", &[]).status, 403);
    assert_eq!(request(port, &format!("localhost:{port}"), "/api/state", &[]).status, 200);
    assert_eq!(request(port, &format!("10.1.2.3:{port}"), "/api/state", &[]).status, 403);
    assert!(server.lan_urls().is_empty(), "a loopback server has no network address");
    server.shutdown();
}

#[test]
fn a_lan_bound_server_answers_an_ip_host_and_refuses_a_name() {
    let dir = scratch("lan");
    let mut options = ExactOptions::new(entry_in(dir.path()));
    options.host = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let (server, _) = start_with(options);
    let port = server.port();
    assert_eq!(server.url(), format!("http://127.0.0.1:{port}/"));
    assert_eq!(request(port, &format!("10.1.2.3:{port}"), "/api/state", &[]).status, 200);
    assert_eq!(request(port, &format!("localhost:{port}"), "/api/state", &[]).status, 200);
    assert_eq!(request(port, &format!("evil.example:{port}"), "/api/state", &[]).status, 403);
    let host = format!("10.1.2.3:{port}");
    let json = ("Content-Type", "application/json");
    let same = post_with(port, &host, "/api/selection", "null", &[json, ("Origin", &format!("http://{host}"))]);
    assert_eq!(same.status, 200, "a page served from the LAN address posts to it");
    let other = format!("http://10.9.9.9:{port}");
    let forged = post_with(port, &host, "/api/selection", "null", &[json, ("Origin", other.as_str())]);
    assert_eq!(forged.status, 403, "another LAN page cannot post");
    for url in server.lan_urls() {
        assert!(url.starts_with("http://") && url.ends_with(&format!(":{port}/")), "{url}");
        assert!(!url.contains("127.0.0.1") && !url.contains("0.0.0.0"), "{url}");
    }
    server.shutdown();
}

#[test]
fn a_missing_host_is_forbidden_and_two_hosts_are_a_bad_request() {
    let dir = scratch("hosts");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let missing = raw(port, "GET /api/state HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert_eq!(missing.status, 403);
    let two = raw(
        port,
        &format!(
            "GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert_eq!(two.status, 400);
    server.shutdown();
}

#[test]
fn cross_site_requests_are_refused_and_same_origin_passes() {
    let dir = scratch("site");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let host = format!("127.0.0.1:{port}");
    assert_eq!(request(port, &host, "/api/state", &[("Sec-Fetch-Site", "cross-site")]).status, 403);
    assert_eq!(request(port, &host, "/api/state", &[("Sec-Fetch-Site", "same-site")]).status, 403);
    assert_eq!(request(port, &host, "/api/state", &[("Sec-Fetch-Site", "same-origin")]).status, 200);
    assert_eq!(request(port, &host, "/api/state", &[("Sec-Fetch-Site", "none")]).status, 200);
    server.shutdown();
}

#[test]
fn scales_that_are_not_numbers_or_too_large_are_refused() {
    let dir = scratch("scale");
    let (server, version) = start(&entry_in(dir.path()));
    let port = server.port();
    for scale in ["NaN", "1e9", "0", "-1"] {
        let reply = get(port, &format!("/frame/{version}/{COMPOSITION}/1.png?scale={scale}"));
        assert_eq!(reply.status, 400, "scale {scale}");
    }
    server.shutdown();
}

#[test]
fn a_request_body_and_a_bad_method_and_an_oversized_head_are_refused() {
    let dir = scratch("refused");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let host = format!("127.0.0.1:{port}");
    let body = raw(
        port,
        &format!("POST /api/state HTTP/1.1\r\nHost: {host}\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello"),
    );
    assert_eq!(body.status, 400);
    let chunked = raw(
        port,
        &format!("GET /api/state HTTP/1.1\r\nHost: {host}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"),
    );
    assert_eq!(chunked.status, 400);
    let method = raw(port, &format!("POST /api/state HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"));
    assert_eq!(method.status, 405);
    let padding = "a".repeat(9000);
    let oversized = raw(port, &format!("GET / HTTP/1.1\r\nHost: {host}\r\nX-Pad: {padding}\r\n\r\n"));
    assert_eq!(oversized.status, 431);
    server.shutdown();
}

#[test]
fn a_frame_of_an_old_version_is_gone() {
    let dir = scratch("gone");
    let (server, version) = start(&entry_in(dir.path()));
    let reply = get(server.port(), &format!("/frame/{}/{COMPOSITION}/1.png?scale=0.5", version - 1));
    assert_eq!(reply.status, 410);
    assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_STALE_VERSION");
    server.shutdown();
}

fn next_event(reader: &mut BufReader<TcpStream>, wanted: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut line = String::new();
    while Instant::now() < deadline {
        match reader.read_line(&mut line) {
            Ok(0) => panic!("the event stream closed"),
            Ok(_) => {
                if !line.ends_with('\n') {
                    continue;
                }
                let text = line.trim_end().to_owned();
                line.clear();
                if let Some(data) = text.strip_prefix("data: ") {
                    let value: Value = serde_json::from_str(data).expect("an event's JSON");
                    if wanted(&value) {
                        return value;
                    }
                }
            }
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(error) => panic!("reading the event stream: {error}"),
        }
    }
    panic!("no matching event within a minute");
}

#[test]
fn a_saved_source_rebuilds_at_once_and_a_broken_one_keeps_the_frames() {
    let dir = scratch("rebuild");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();

    let mut events = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    events.set_read_timeout(Some(Duration::from_secs(2))).expect("a read timeout");
    events.write_all(format!("GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).expect("writes");
    let mut reader = BufReader::new(events);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("a header line");
        headers.push_str(&line);
        if line == "\r\n" {
            break;
        }
    }
    assert!(headers.contains("text/event-stream"), "{headers}");
    let initial = next_event(&mut reader, |value| value["version"] == version);
    assert!(initial["error"].is_null());

    let source = std::fs::read_to_string(&entry).expect("the fixture");
    std::fs::write(&entry, format!("{source}\n// saved\n")).expect("saves the source");
    let rebuilt_version = version + 1;
    let rebuilt = next_event(&mut reader, |value| value["version"] == rebuilt_version);
    assert!(rebuilt["error"].is_null());
    assert_eq!(get(port, "/api/state").json()["version"], rebuilt_version);
    assert_eq!(
        get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=0.5")).status,
        410,
        "the old version is gone"
    );
    let rebuilt_frame = get(port, &format!("/frame/{rebuilt_version}/{COMPOSITION}/5.png?scale=0.5"));
    assert_eq!(rebuilt_frame.status, 200);
    assert_eq!(decode_png(&rebuilt_frame.body), still(&entry, 5, 0.5));

    std::fs::write(
        &entry,
        "mount(() => <Composition id=\"animated\" width={320} height={180} fps={30} durationInFrames={12}\n",
    )
    .expect("saves the broken source");
    let failed = next_event(&mut reader, |value| !value["error"].is_null());
    assert_eq!(failed["version"], rebuilt_version, "a failed build keeps the version");
    assert!(failed["error"]["code"].as_str().is_some_and(|code| code.starts_with("ERR_MOTION")));
    let state = get(port, "/api/state").json();
    assert_eq!(state["version"], rebuilt_version);
    assert!(!state["error"].is_null(), "the page shows the error");
    assert_eq!(
        get(port, &format!("/frame/{rebuilt_version}/{COMPOSITION}/5.png?scale=0.5")).status,
        200,
        "the old frames stay on screen"
    );
    server.shutdown();
}

fn have_ffmpeg() -> bool {
    let available = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

fn tone_entry(dir: &Path) -> PathBuf {
    let entry = dir.join("video.tsx");
    std::fs::write(
        &entry,
        r##"import { mount, View } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "nsh-motion";

function Scene() {
  useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Audio src="clip.wav" volume={0.5} />
      <View style={{ width: 10, height: 10, backgroundColor: "#ff8800" }} />
    </AbsoluteFill>
  );
}

function Silent() {
  return <AbsoluteFill style={{ backgroundColor: "#101820" }} />;
}

mount(() => [
  <Composition id="tone" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />,
  <Composition id="silent" width={320} height={180} fps={30} durationInFrames={30} component={Silent} />,
]);
"##,
    )
    .expect("writes the composition");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-y"])
        .arg(dir.join("clip.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());
    entry
}

#[test]
fn audio_is_made_once_and_served_with_ranges() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("audio");
    let entry = tone_entry(dir.path());

    let (server, version) = start(&entry);
    let port = server.port();
    let whole = get(port, &format!("/audio/{version}/tone.m4a"));
    assert_eq!(whole.status, 200, "{}", String::from_utf8_lossy(&whole.body));
    assert_eq!(whole.header("content-type"), Some("audio/mp4"));
    assert_eq!(&whole.body[4..8], b"ftyp");
    let length = whole.body.len();
    let ranged =
        request(port, &format!("127.0.0.1:{port}"), &format!("/audio/{version}/tone.m4a"), &[("Range", "bytes=0-9")]);
    assert_eq!(ranged.status, 206);
    assert_eq!(ranged.body, whole.body[..10]);
    assert_eq!(ranged.header("content-range"), Some(format!("bytes 0-9/{length}").as_str()));
    let unsatisfiable = request(
        port,
        &format!("127.0.0.1:{port}"),
        &format!("/audio/{version}/tone.m4a"),
        &[("Range", "bytes=999999999-")],
    );
    assert_eq!(unsatisfiable.status, 416);
    assert_eq!(unsatisfiable.header("content-range"), Some(format!("bytes */{length}").as_str()));
    let silent = get(port, &format!("/audio/{version}/silent.m4a"));
    assert_eq!(silent.status, 404);
    assert_eq!(silent.json()["error"]["code"], "ERR_EXACT_NO_AUDIO");
    server.shutdown();
}

#[test]
fn the_waveform_of_the_mixed_audio_is_normalised_buckets_over_its_duration() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("waveform");
    let entry = tone_entry(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    let reply = get(port, &format!("/api/waveform/{version}/tone?buckets=30"));
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    let waveform = reply.json();
    let peaks = waveform["buckets"].as_array().expect("peak buckets");
    let rms = waveform["rms"].as_array().expect("rms buckets");
    assert_eq!((peaks.len(), rms.len()), (30, 30));
    let duration = waveform["durationSeconds"].as_f64().expect("a duration");
    assert!((duration - 1.0).abs() < 0.05, "the tone composition lasts one second, got {duration}");
    let first = peaks[0].as_f64().expect("a number");
    for (peak, rms) in peaks.iter().zip(rms) {
        let (peak, rms) = (peak.as_f64().expect("a number"), rms.as_f64().expect("a number"));
        assert!((0.02..=1.0).contains(&peak), "the steady tone is heard in every bucket, got {peak} in {peaks:?}");
        assert!((peak - first).abs() < 0.01, "a steady tone has an even level, got {peaks:?}");
        assert!(rms > 0.0 && rms <= peak, "rms {rms} sits under the peak {peak}");
    }
    let again = get(port, &format!("/api/waveform/{version}/tone?buckets=30"));
    assert_eq!(again.body, reply.body, "a cached waveform is the same");
    let silent = get(port, &format!("/api/waveform/{version}/silent"));
    assert_eq!(silent.status, 404);
    assert_eq!(silent.json()["error"]["code"], "ERR_EXACT_NO_AUDIO");
    assert_eq!(get(port, &format!("/api/waveform/{version}/tone?buckets=0")).status, 400);
    assert_eq!(get(port, &format!("/api/waveform/{}/tone", version - 1)).status, 410);
    server.shutdown();
}

#[test]
fn a_newer_frame_supersedes_a_long_seek_and_both_end_quickly() {
    let dir = scratch("seek");
    let entry = long_composition(dir.path(), 30000);
    let (server, version) = start(&entry);
    let port = server.port();
    let started = Instant::now();
    let far = thread::spawn(move || get(port, &format!("/frame/{version}/{COMPOSITION}/29000.png?scale=0.5")));
    thread::sleep(Duration::from_millis(200));
    let near = get(port, &format!("/frame/{version}/{COMPOSITION}/3.png?scale=0.5"));
    assert_eq!(near.status, 200, "{}", String::from_utf8_lossy(&near.body));
    let far = far.join().expect("the far request thread");
    assert_eq!(far.status, 503);
    assert_eq!(far.json()["error"]["code"], "ERR_EXACT_SUPERSEDED");
    assert!(started.elapsed() < Duration::from_secs(5), "both ended in {:?}", started.elapsed());
    server.shutdown();
}

#[test]
fn shutdown_in_the_middle_of_a_long_seek_ends_quickly() {
    let dir = scratch("stop-seek");
    let entry = long_composition(dir.path(), 30000);
    let (server, version) = start(&entry);
    let port = server.port();
    let seek = thread::spawn(move || get(port, &format!("/frame/{version}/{COMPOSITION}/29999.png?scale=0.5")));
    thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    server.shutdown();
    assert!(started.elapsed() < Duration::from_secs(3), "shutdown took {:?}", started.elapsed());
    let answer = seek.join().expect("the seek's request thread");
    assert_eq!(answer.status, 503, "the stopped seek is answered, not left open");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the listener is closed");
}

fn long_composition(dir: &Path, frames: u32) -> PathBuf {
    let entry = dir.join("video.tsx");
    let source = std::fs::read_to_string(fixture("render/animated.tsx")).expect("the fixture");
    std::fs::write(&entry, source.replace("durationInFrames={12}", &format!("durationInFrames={{{frames}}}")))
        .expect("writes the long composition");
    entry
}

#[test]
fn shutdown_ends_the_threads_quickly() {
    let dir = scratch("shutdown");
    let (server, version) = start(&entry_in(dir.path()));
    let port = server.port();
    assert_eq!(get(port, &format!("/frame/{version}/{COMPOSITION}/11.png?scale=0.5")).status, 200);
    let started = Instant::now();
    server.shutdown();
    assert!(started.elapsed() < Duration::from_secs(3), "shutdown took {:?}", started.elapsed());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the listener is closed");
}

#[test]
fn shutdown_removes_the_audio_directory() {
    let dir = scratch("tmp");
    let (server, _) = start(&entry_in(dir.path()));
    let audio = server.audio_dir().to_path_buf();
    assert!(audio.is_dir(), "the audio directory exists while serving");
    server.shutdown();
    assert!(!audio.exists(), "the audio directory is gone after shutdown");
}

#[test]
fn a_scrolled_list_frame_is_the_still() {
    let dir = scratch("scroll");
    let entry = dir.path().join("video.tsx");
    std::fs::copy(fixture("render/scroll-list.tsx"), &entry).expect("copies the fixture");
    let (server, version) = start(&entry);
    let comp = "scroll-list";
    assert_frames_match_stills(server.port(), version, comp, &entry, &[5]);
    server.shutdown();
}

fn edit_document() -> Value {
    json!({ "layers": [
        {
            "id": "l_aaaa1111", "kind": "text", "name": "Headline", "text": "Studio edit", "x": 20, "y": 24, "fontSize": 32,
            "color": "#ffd166",
            "keyframes": { "x": [{ "frame": 0, "value": 20, "easing": "easeOut" }, { "frame": 12, "value": 120 }] },
            "transitionIn": { "kind": "slideUp", "duration": 6, "easing": "easeOut" }
        },
        {
            "id": "l_bbbb2222", "kind": "shape", "name": "Box", "shape": "rect", "x": 200, "y": 100, "width": 80, "height": 60,
            "fill": "#86aaffcc", "radius": 12, "rotation": 10, "shadow": { "color": "#00000080", "x": 4, "y": 6, "blur": 10 }
        },
        {
            "id": "l_cccc3333", "kind": "badge", "name": "Tag", "text": "NEW", "from": 2, "x": 16, "y": 150,
            "transitionIn": { "kind": "fade", "duration": 4 }
        }
    ] })
}

fn studio_still(entry: &Path, document: &Value, frame: u32) -> (u32, u32, Vec<u8>) {
    let dir = scratch("studio-still");
    let output = dir.path().join("still.png");
    let mut job = StillJob::new(entry, &output);
    job.frame = frame;
    job.scale = 1.0;
    job.studio = Some((COMPOSITION.to_owned(), EditDocument::from_value(document, 30.0).expect("the document")));
    render_still(&job).expect("renders the still");
    decode_png(&std::fs::read(&output).expect("the still"))
}

fn post_edit(port: u16, composition: &str, document: &Value, extra: &str) -> Reply {
    let mut body = json!({ "composition": composition, "document": document });
    for (key, value) in serde_json::from_str::<Value>(extra).expect("fields").as_object().expect("fields") {
        body[key] = value.clone();
    }
    post(port, "/api/edits", &body.to_string())
}

#[test]
fn edits_start_empty_and_walk_their_history() {
    let dir = scratch("edits-history");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let state = get(port, "/api/edits").json();
    assert_eq!(
        state,
        json!({
            "version": 0,
            "composition": COMPOSITION,
            "document": { "layers": [] },
            "history": { "undo": 0, "redo": 0, "label": null },
            "saved": null,
            "dirty": false,
            "studioError": null
        })
    );
    assert_eq!(get(port, "/api/state").json()["editsVersion"], 0);

    let first = post_edit(port, COMPOSITION, &edit_document(), r#"{ "label": "Add Headline" }"#);
    assert_eq!(first.status, 200, "{}", String::from_utf8_lossy(&first.body));
    let state = first.json();
    assert_eq!(state["version"], 1);
    assert_eq!(state["history"], json!({ "undo": 1, "redo": 0, "label": "Add Headline" }));
    assert_eq!(state["dirty"], true);
    let headline = &state["document"]["layers"][0];
    assert_eq!(headline["duration"], 30, "defaults are filled in: {headline}");
    assert_eq!(headline["fontFamily"], "Inter");
    assert_eq!(headline["keyframes"]["x"][0]["frame"], 0);
    assert!(headline.get("fill").is_none() && headline.get("radius").is_none(), "a text layer carries no box");
    let stored = state["document"].clone();

    let same = post_edit(port, COMPOSITION, &stored, r#"{ "label": "No change" }"#);
    assert_eq!(same.json()["version"], 1, "the same document changes nothing");
    assert_eq!(same.json()["history"]["undo"], 1);

    let mut moved = stored.clone();
    moved["layers"][0]["x"] = json!(40);
    let dragged =
        post_edit(port, COMPOSITION, &moved, r#"{ "label": "Move Headline", "coalesce": "move:l_aaaa1111" }"#);
    assert_eq!(dragged.json()["version"], 2);
    let mut dragged_again = moved.clone();
    dragged_again["layers"][0]["x"] = json!(60);
    let coalesced =
        post_edit(port, COMPOSITION, &dragged_again, r#"{ "label": "Move Headline", "coalesce": "move:l_aaaa1111" }"#);
    assert_eq!(coalesced.json()["version"], 3);
    assert_eq!(
        coalesced.json()["history"],
        json!({ "undo": 2, "redo": 0, "label": "Move Headline" }),
        "one undo point per gesture"
    );
    let mut other = dragged_again.clone();
    other["layers"][1]["rotation"] = json!(25);
    let separate = post_edit(port, COMPOSITION, &other, r#"{ "label": "Turn Box", "coalesce": "rotate:l_bbbb2222" }"#);
    assert_eq!(separate.json()["history"], json!({ "undo": 3, "redo": 0, "label": "Turn Box" }));

    let undone = post(port, "/api/edits/undo", "{}");
    assert_eq!(undone.status, 200);
    let state = undone.json();
    assert_eq!(
        (state["version"].as_u64(), state["history"]["undo"].as_u64(), state["history"]["redo"].as_u64()),
        (Some(5), Some(2), Some(1))
    );
    assert_eq!(state["document"]["layers"][1]["rotation"], 10, "the box is back where it was");
    let redone = post(port, "/api/edits/redo", "{}");
    assert_eq!(redone.json()["history"], json!({ "undo": 3, "redo": 0, "label": "Turn Box" }));
    assert_eq!(redone.json()["document"]["layers"][1]["rotation"], 25);
    assert_eq!(redone.json()["version"], 6);
    for version in 7..=9 {
        let undone = post(port, "/api/edits/undo", "{}").json();
        assert_eq!(undone["version"], version);
        assert_eq!(undone["history"]["undo"], 9 - version);
    }
    let empty = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(empty["document"], json!({ "layers": [] }));
    assert_eq!(empty["history"]["label"], Value::Null);
    let exhausted = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(
        (exhausted["version"].as_u64(), exhausted["history"]["undo"].as_u64()),
        (Some(9), Some(0)),
        "nothing to undo changes nothing"
    );
    let bodyless =
        post_with(port, &format!("127.0.0.1:{port}"), "/api/edits/redo", "", &[("Content-Type", "application/json")]);
    assert_eq!(bodyless.status, 200, "an empty body counts as {{}}");
    assert_eq!(bodyless.json()["history"]["redo"], 2);
    assert_eq!(get(port, "/api/edits").json()["version"], 10);
    assert_eq!(get(port, "/api/state").json()["editsVersion"], 10);

    for (document, field) in [
        (json!({ "layers": [{ "id": "l_1", "kind": "text", "opacity": 1.5 }] }), "layers[0].opacity"),
        (json!({ "layers": [{ "id": "l_1", "kind": "text", "x": 1e39 }] }), "layers[0].x"),
        (json!({ "layers": [{ "id": "l_1", "kind": "text" }, { "id": "l_1", "kind": "shape" }] }), "layers[1].id"),
        (json!({ "layers": [{ "id": "l_1", "kind": "text", "colour": "#fff" }] }), "layers[0].colour"),
        (
            json!({ "layers": [{ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0, "value": 0 }, { "frame": 0, "value": 1 }] } }] }),
            "layers[0].keyframes.x",
        ),
        (
            json!({ "layers": [{ "id": "l_1", "kind": "text", "transitionIn": { "kind": "zoom" } }] }),
            "layers[0].transitionIn.kind",
        ),
        (json!({ "layers": "none" }), "document.layers"),
    ] {
        let reply = post_edit(port, COMPOSITION, &document, "{}");
        assert_eq!(reply.status, 400, "{document}: {}", String::from_utf8_lossy(&reply.body));
        assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_BAD_REQUEST");
        let error = reply.json()["error"]["message"].clone();
        let message = error.as_str().expect("a message");
        assert!(message.contains(field), "{message} does not name {field}");
    }
    let raw = r#"{"composition": "animated", "document": {"layers": [{"id": "l_1", "kind": "text", "x": NaN}]}}"#;
    let reply = post(port, "/api/edits", raw);
    assert_eq!(reply.status, 400, "NaN is not JSON: {}", String::from_utf8_lossy(&reply.body));
    assert_eq!(post_edit(port, "nope", &edit_document(), "{}").status, 404);
    assert_eq!(post(port, "/api/edits", r#"{"composition": "animated"}"#).status, 400, "a document is required");
    assert_eq!(
        post(port, "/api/edits", r#"{"composition": "animated", "document": {"layers": []}, "colour": 1}"#).status,
        400
    );
    assert_eq!(get(port, "/api/edits").json()["version"], 10, "refused edits change nothing");
    server.shutdown();
}

#[test]
fn an_edit_changes_the_preview_frame_and_is_deterministic_across_servers() {
    let dir = scratch("edits-frames");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    let url = format!("/frame/{version}/{COMPOSITION}/5.png?scale=1");
    let base = get(port, &url);
    assert_eq!(base.status, 200);
    let base_pixels = decode_png(&base.body);
    assert_eq!(base_pixels, still(&entry, 5, 1.0), "the frame without edits is the plain still");

    let edited = post_edit(port, COMPOSITION, &edit_document(), "{}");
    assert_eq!(edited.status, 200, "{}", String::from_utf8_lossy(&edited.body));
    assert_eq!(edited.json()["version"], 1);
    assert_eq!(get(port, "/api/state").json()["editsVersion"], 1);
    let frame = get(port, &url);
    assert_eq!(frame.status, 200, "{}", String::from_utf8_lossy(&frame.body));
    let pixels = decode_png(&frame.body);
    assert_eq!((pixels.0, pixels.1), (320, 180));
    assert_ne!(pixels, base_pixels, "the layers paint over the composition");
    assert_eq!(get(port, &url).body, frame.body, "repeated reads are byte-identical");
    assert_eq!(
        get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1&e=1")).body,
        frame.body,
        "e is ignored"
    );
    let document = edited.json()["document"].clone();
    assert_eq!(
        pixels,
        studio_still(&entry, &document, 5),
        "the preview is the render's picture with the same document"
    );
    let plain_still = {
        let dir = scratch("plain-still");
        let output = dir.path().join("still.png");
        let mut job = StillJob::new(&entry, &output);
        job.frame = 5;
        job.scale = 1.0;
        render_still(&job).expect("renders the still");
        decode_png(&std::fs::read(&output).expect("the still"))
    };
    assert_eq!(plain_still, base_pixels, "a still without a document is unchanged");
    assert_eq!(get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=0.5")).status, 200);

    let (other, other_version) = start(&entry);
    let other_port = other.port();
    let other_edit = post_edit(other_port, COMPOSITION, &document, "{}");
    assert_eq!(other_edit.json()["version"], 1, "a fresh server starts at 0");
    let other_frame = get(other_port, &format!("/frame/{other_version}/{COMPOSITION}/5.png?scale=1"));
    assert_eq!(other_frame.body, frame.body, "two servers, one document, one picture");
    other.shutdown();

    let cleared = post_edit(port, COMPOSITION, &json!({ "layers": [] }), "{}");
    assert_eq!(cleared.json()["version"], 2);
    assert_eq!(decode_png(&get(port, &url).body), base_pixels, "an empty document restores the plain frame");
    server.shutdown();
}

#[test]
fn saving_writes_the_sidecar_without_a_rebuild_and_a_new_server_loads_it() {
    let dir = scratch("edits-save");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    let edited = post_edit(port, COMPOSITION, &edit_document(), r#"{ "label": "Add layers" }"#);
    assert_eq!(edited.json()["version"], 1);
    let saved = post(port, "/api/edits/save", "{}");
    assert_eq!(saved.status, 200, "{}", String::from_utf8_lossy(&saved.body));
    let reply = saved.json();
    let path = dir.path().join("video.studio.json");
    assert_eq!(reply["path"], path.canonicalize().expect("canonical").display().to_string());
    assert_eq!(reply["relative"], "video.studio.json");
    assert_eq!(reply["version"], 1);
    assert_no_rebuild(port, version, "saving the sidecar");
    let text = std::fs::read_to_string(&path).expect("the sidecar");
    let sidecar: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(sidecar["format"], 1);
    assert_eq!(sidecar["compositions"][COMPOSITION], edited.json()["document"]);
    assert!(text.ends_with("}\n") && text.contains("\n  \"format\""), "the file is pretty-printed: {text}");
    let state = get(port, "/api/edits").json();
    assert_eq!(state["saved"]["version"], 1);
    assert_eq!(state["dirty"], false);
    assert_eq!(state["saved"]["relative"], "video.studio.json");
    let moved = post_edit(port, COMPOSITION, &json!({ "layers": [{ "id": "l_1", "kind": "shape" }] }), "{}");
    assert_eq!(moved.json()["dirty"], true);
    assert_eq!(moved.json()["saved"]["version"], 1);
    server.shutdown();

    let (server, loaded_version) = start(&entry);
    let port = server.port();
    let state = get(port, "/api/edits").json();
    assert_eq!(state["version"], 0);
    assert_eq!(state["document"], edited.json()["document"], "the saved layers are back: {state}");
    assert_eq!(state["history"]["undo"], 0);
    assert_eq!(state["saved"]["version"], 0);
    assert_eq!(state["saved"]["relative"], "video.studio.json");
    assert_eq!(state["dirty"], false);
    assert!(state["studioError"].is_null());
    let loaded_still = studio_still(&entry, &state["document"], 5);
    assert_eq!(
        decode_png(&get(port, &format!("/frame/{loaded_version}/{COMPOSITION}/5.png?scale=1")).body),
        loaded_still,
        "the loaded layers paint"
    );
    server.shutdown();

    std::fs::write(&path, "{ not json").expect("a broken sidecar");
    let (server, _) = start(&entry);
    let state = get(server.port(), "/api/edits").json();
    assert_eq!(state["document"], json!({ "layers": [] }));
    assert!(state["studioError"].as_str().is_some_and(|error| error.contains("sidecar")), "{state}");
    assert!(state["saved"].is_null());
    server.shutdown();
}

#[test]
fn the_sidecar_name_comes_from_the_entry_and_never_from_the_request() {
    let dir = scratch("edits-name");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    assert_eq!(post_edit(port, COMPOSITION, &edit_document(), "{}").status, 200);
    for body in [
        r#"{ "path": "../escape.studio.json" }"#,
        r#"{ "path": ".git/hooks/studio.json" }"#,
        r#"{ "path": "sub/../../escape.json" }"#,
        r#"{ "path": "nsh.json" }"#,
    ] {
        let saved = post(port, "/api/edits/save", body);
        assert_eq!(saved.status, 200, "{body}: {}", String::from_utf8_lossy(&saved.body));
        assert_eq!(saved.json()["relative"], "video.studio.json", "{body}");
    }
    assert!(!dir.path().parent().expect("a parent").join("escape.studio.json").exists());
    assert!(
        !dir.path().join("nsh.json").exists() && !dir.path().join(".git").exists() && !dir.path().join("sub").exists()
    );
    let written: Vec<PathBuf> =
        std::fs::read_dir(dir.path()).expect("the project").filter_map(Result::ok).map(|entry| entry.path()).collect();
    assert!(written.contains(&dir.path().join("video.studio.json")) && written.len() == 2, "{written:?}");
    assert_no_rebuild(port, version, "saving the sidecar");
    server.shutdown();
}

#[test]
fn export_tsx_returns_a_module_with_a_sequence_per_layer() {
    let dir = scratch("edits-tsx");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    assert_eq!(post_edit(port, COMPOSITION, &edit_document(), "{}").status, 200);
    let exported = post(port, "/api/edits/export-tsx", "{}");
    assert_eq!(exported.status, 200, "{}", String::from_utf8_lossy(&exported.body));
    let exported = exported.json();
    let tsx = exported["tsx"].as_str().expect("the module");
    assert_eq!(tsx.matches("<Sequence ").count(), 3, "{tsx}");
    assert!(tsx.contains("export function StudioOverlay()") && tsx.contains("from \"nsh-motion\""));
    let hidden = post(port, "/api/edits/export-tsx", &json!({ "document": { "layers": [{ "id": "l_1", "kind": "badge", "text": "Hi" }, { "id": "l_2", "kind": "text", "visible": false }] } }).to_string());
    assert_eq!(hidden.status, 200);
    let hidden = hidden.json();
    let tsx = hidden["tsx"].as_str().expect("the module");
    assert_eq!(tsx.matches("<Sequence ").count(), 1, "{tsx}");
    assert!(tsx.contains("justifyContent"), "{tsx}");
    let bad = post(
        port,
        "/api/edits/export-tsx",
        &json!({ "document": { "layers": [{ "id": "l_1", "kind": "text", "opacity": 2 }] } }).to_string(),
    );
    assert_eq!(bad.status, 400);
    let message = bad.json()["error"]["message"].clone();
    assert!(message.as_str().expect("a message").contains("layers[0].opacity"));
    assert_eq!(post(port, "/api/edits/export-tsx", r#"{"document": {"layers": []}, "extra": 1}"#).status, 400);
    let bodyless = post_with(
        port,
        &format!("127.0.0.1:{port}"),
        "/api/edits/export-tsx",
        "",
        &[("Content-Type", "application/json")],
    );
    assert_eq!(bodyless.status, 200);
    assert!(bodyless.json()["tsx"].as_str().is_some_and(|tsx| tsx.contains("<Sequence ")));
    server.shutdown();
}

#[test]
fn a_render_applies_the_edits_and_matches_the_preview() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("edits-render");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    let edited = post_edit(port, COMPOSITION, &edit_document(), "{}");
    let document = edited.json()["document"].clone();
    let preview = decode_png(&get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1")).body);
    let started = post(
        port,
        "/api/render",
        &json!({ "composition": COMPOSITION, "output": "renders/edits.mp4", "codec": "h264", "scale": 1 }).to_string(),
    );
    assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        let status = get(port, "/api/render/status").json();
        if status["state"] != "running" {
            break status;
        }
        assert!(Instant::now() < deadline, "the render did not end within two minutes");
        thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(status["state"], "done", "{status}");
    let video = dir.path().join("renders/edits.mp4");
    let encoded = decode_video_frame(&video, 5, "rgb24");
    let (width, height, rgba) = (&preview.0, &preview.1, &preview.2);
    assert_eq!(encoded.len(), (width * height * 3) as usize);
    let mut total = 0u64;
    let mut far = 0usize;
    for (index, pixel) in encoded.as_chunks::<3>().0.iter().enumerate() {
        for channel in 0..3 {
            let difference = u64::abs_diff(u64::from(pixel[channel]), u64::from(rgba[index * 4 + channel]));
            total += difference;
            if difference > 32 {
                far += 1;
            }
        }
    }
    let mean = total as f64 / (width * height * 3) as f64;
    assert!(mean < 4.0, "frame 5 of the MP4 is far from the preview: mean channel difference {mean}");
    assert!(far < (width * height * 3 / 100) as usize, "{far} channels differ by more than 32");

    let hashes = dir.path().join("hashes.txt");
    let output = dir.path().join("direct.mp4");
    let mut job = RenderJob::new(&entry, &output);
    job.studio = Some((COMPOSITION.to_owned(), EditDocument::from_value(&document, 30.0).expect("the document")));
    job.frame_hashes = Some(hashes.clone());
    let summary = render(&job, |_| {}).expect("renders");
    assert_eq!(summary.frames, 12);
    let hash_of = |frame: u32| {
        std::fs::read_to_string(&hashes)
            .expect("the hashes")
            .lines()
            .find(|line| line.starts_with(&format!("{frame:05} ")))
            .map(|line| line[6..].to_owned())
            .expect("the frame's hash")
    };
    let digest = blake3::hash(&preview.2).to_hex().to_string();
    assert_eq!(hash_of(5), digest, "the render pipeline paints frame 5 exactly as the preview");
    let direct = decode_video_frame(&output, 5, "rgb24");
    let mut total = 0u64;
    for (a, b) in direct.iter().zip(&encoded) {
        total += u64::abs_diff(u64::from(*a), u64::from(*b));
    }
    assert!((total as f64 / direct.len() as f64) < 1.0, "the server's MP4 and a direct render agree");

    let frames = dir.path().join("frames");
    let mut job = FramesJob::new(&entry, &frames);
    job.studio = Some((COMPOSITION.to_owned(), EditDocument::from_value(&document, 30.0).expect("the document")));
    job.scale = 1.0;
    render_frames(&job, |_| {}).expect("renders the frames");
    let files: Vec<PathBuf> = std::fs::read_dir(&frames)
        .expect("the frames directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    assert_eq!(files.len(), 12);
    let fifth = files.iter().find(|path| path.to_string_lossy().contains("00005")).expect("frame 5's file");
    assert_eq!(decode_png(&std::fs::read(fifth).expect("frame 5")), preview, "the PNG sequence frame is the preview");
    server.shutdown();
}

fn decode_video_frame(path: &Path, frame: u32, pix_fmt: &str) -> Vec<u8> {
    let output = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vf", &format!("select=eq(n\\,{frame})"), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", pix_fmt, "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "decode failed: {}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

#[test]
fn a_check_runs_in_the_background_and_reports_its_findings() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("edits-check");
    let (server, _) = start(&long_composition(dir.path(), 3000));
    let port = server.port();
    let initial = get(port, "/api/check/status").json();
    assert_eq!(
        initial,
        json!({ "state": "idle", "composition": null, "frames": 0, "checked": null, "error": null, "findings": [] })
    );
    let started = post(
        port,
        "/api/check",
        &json!({ "composition": COMPOSITION, "every": "10", "safeArea": true, "captionZone": 20 }).to_string(),
    );
    assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
    assert_eq!(started.json()["state"], "running");
    assert_eq!(started.json()["composition"], COMPOSITION);
    let busy = post(port, "/api/check", "{}");
    assert_eq!(busy.status, 409, "one check at a time: {}", String::from_utf8_lossy(&busy.body));
    assert_eq!(
        get(port, "/api/check/status").json()["state"],
        "running",
        "the refused POST leaves the first check running"
    );
    assert_eq!(busy.json()["error"]["code"], "ERR_EXACT_BUSY");
    assert_eq!(get(port, "/api/render/status").json()["state"], "idle", "a check never blocks a render");
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        let status = get(port, "/api/check/status").json();
        if status["state"] != "running" {
            break status;
        }
        assert!(Instant::now() < deadline, "the check did not end within two minutes");
        thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["composition"], COMPOSITION);
    assert_eq!(status["frames"], 3000);
    assert_eq!(status["checked"], json!({ "start": 0, "end": 2999 }));
    assert!(status["findings"].is_array());
    assert!(status["error"].is_null());
    let frames: Vec<u64> = status["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .map(|finding| finding["frame"].as_u64().unwrap_or(0))
        .collect();
    assert!(frames.windows(2).all(|pair| pair[0] <= pair[1]), "findings are sorted by frame: {frames:?}");
    let again = post(port, "/api/check", &json!({ "every": "bogus" }).to_string());
    assert_eq!(again.status, 400);
    let message = again.json()["error"]["message"].clone();
    assert!(message.as_str().expect("a message").contains("every"));
    assert_eq!(post(port, "/api/check", &json!({ "captionZone": 0 }).to_string()).status, 400);
    assert_eq!(post(port, "/api/check", &json!({ "composition": "nope" }).to_string()).status, 404);
    assert_eq!(post(port, "/api/check", r#"{"frames": 3}"#).status, 400);
    assert_eq!(get(port, "/api/check").status, 405);
    server.shutdown();
}

#[test]
fn the_edit_routes_refuse_other_origins_and_plain_text_bodies() {
    let dir = scratch("edits-csrf");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let host = format!("127.0.0.1:{port}");
    let json = ("Content-Type", "application/json");
    let body = r#"{"composition": "animated", "document": {"layers": []}}"#;
    let forged = post_with(port, &host, "/api/edits", body, &[json, ("Origin", "http://evil.example")]);
    assert_eq!(forged.status, 403);
    assert_eq!(forged.json()["error"]["code"], "ERR_EXACT_FORBIDDEN_SITE");
    let origin = format!("http://{host}");
    assert_eq!(post_with(port, &host, "/api/edits", body, &[json, ("Origin", origin.as_str())]).status, 200);
    for (route, payload) in [
        ("/api/edits", body),
        ("/api/edits/undo", "{}"),
        ("/api/edits/redo", "{}"),
        ("/api/edits/save", "{}"),
        ("/api/edits/export-tsx", "{}"),
        ("/api/check", "{}"),
    ] {
        for extra in [&[][..], &[("Content-Type", "text/plain")][..]] {
            let reply = post_with(port, &host, route, payload, extra);
            assert_eq!(reply.status, 415, "{route} {extra:?}: {}", String::from_utf8_lossy(&reply.body));
            assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_CONTENT_TYPE");
        }
    }
    for route in ["/api/edits/undo", "/api/edits/redo", "/api/edits/save", "/api/edits/export-tsx", "/api/check"] {
        for extra in [&[][..], &[("Content-Type", "text/plain")][..]] {
            let bodyless = post_with(port, &host, route, "", extra);
            assert_eq!(bodyless.status, 415, "bodyless {route} {extra:?}: {}", String::from_utf8_lossy(&bodyless.body));
            assert_eq!(bodyless.json()["error"]["code"], "ERR_EXACT_CONTENT_TYPE");
        }
    }
    let oversized = raw(
        port,
        &format!(
            "POST /api/edits HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            256 * 1024 + 1
        ),
    );
    assert_eq!(oversized.status, 400);
    let message = oversized.json()["error"]["message"].clone();
    assert!(message.as_str().expect("a message").contains("larger than"), "{message}");
    assert_eq!(get(port, "/api/edits").json()["version"], 0, "nothing was applied");
    assert_eq!(get(port, "/api/check/status").json()["state"], "idle");
    let fits = format!(
        r#"{{"composition": "animated", "document": {{"layers": [{{"id": "l_1", "kind": "text", "text": "{}"}}]}}}}"#,
        "a".repeat(100 * 1024)
    );
    assert_eq!(
        post(port, "/api/edits", &fits).status,
        400,
        "100 KiB of text is past the 4000-character rule, but under the byte limit"
    );
    let message = post(port, "/api/edits", &fits).json()["error"]["message"].clone();
    assert!(!message.as_str().expect("a message").contains("bytes"));
    server.shutdown();
}

#[test]
fn the_edits_query_selects_a_composition_and_the_history_is_shared() {
    let dir = scratch("edits-query");
    let entry = dir.path().join("multi.tsx");
    std::fs::copy(fixture("multi.tsx"), &entry).expect("copies the fixture");
    let (server, _) = start(&entry);
    let port = server.port();
    let ids: Vec<String> = get(port, "/api/state").json()["compositions"]
        .as_array()
        .expect("compositions")
        .iter()
        .map(|meta| meta["id"].as_str().expect("an id").to_owned())
        .collect();
    assert!(ids.len() >= 2, "{ids:?}");
    let selected = get(port, "/api/edits").json();
    assert_eq!(selected["composition"], ids[0], "without a query the selected composition is described");
    let document = json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Second" }] });
    let edited = post_edit(port, &ids[1], &document, r#"{ "label": "Edit the second" }"#);
    assert_eq!(edited.status, 200, "{}", String::from_utf8_lossy(&edited.body));
    assert_eq!(edited.json()["composition"], ids[1]);
    let second = get(port, &format!("/api/edits?composition={}", ids[1])).json();
    assert_eq!(second["composition"], ids[1]);
    assert_eq!(second["document"]["layers"][0]["text"], "Second");
    assert_eq!(second["history"], json!({ "undo": 1, "redo": 0, "label": "Edit the second" }));
    let first = get(port, &format!("/api/edits?composition={}", ids[0])).json();
    assert_eq!(first["composition"], ids[0]);
    assert_eq!(first["document"], json!({ "layers": [] }), "the first composition has no layers");
    assert_eq!(first["history"]["undo"], 1, "the history is shared across compositions");
    assert_eq!(
        get(port, &format!("/api/edits?composition={}", ids[1])).body,
        second.to_string().as_bytes(),
        "a repeated read is stable"
    );
    let unknown = get(port, "/api/edits?composition=nope");
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["error"]["code"], "ERR_EXACT_NOT_FOUND");
    let undone = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(
        (
            undone["composition"].as_str(),
            undone["document"]["layers"].as_array().is_some_and(|layers| layers.is_empty())
        ),
        (Some(ids[0].as_str()), true),
        "the reply describes the selected composition"
    );
    assert_eq!(
        get(port, &format!("/api/edits?composition={}", ids[1])).json()["document"],
        json!({ "layers": [] }),
        "the second composition's edit was undone"
    );
    server.shutdown();
}
