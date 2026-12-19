use std::{
    io::{Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use nsh_core::{ApproxTextEngine, Points, Size};
use serde_json::{Value, json};
use supermotion::{
    CompileOptions, Driver, StillJob, compile_with,
    exact::{ExactOptions, Server},
    render_still,
};

const COMPOSITION: &str = "reel";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/studio").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-studio-{name}-")).tempdir().expect("a temp dir")
}

fn entry_in(dir: &Path, name: &str) -> PathBuf {
    let entry = dir.join(name);
    std::fs::copy(fixture(name), &entry).expect("copies the fixture");
    entry
}

fn make_clip(path: &Path) -> bool {
    Command::new(nsh_media::ffmpeg_binary())
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x90:rate=30:duration=1",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

fn write_tone(path: &Path) {
    let rate: u32 = 8_000;
    let mut data = Vec::new();
    for sample in 0..1_600_u32 {
        let value = ((sample as f32 * 0.2).sin() * 9_000.0) as i16;
        data.extend_from_slice(&value.to_le_bytes());
    }
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).expect("writes the tone");
}

fn start(entry: &Path) -> (Server, u64) {
    let server = Server::start(ExactOptions::new(entry)).expect("the server starts");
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

fn post(port: u16, path: &str, body: &str) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(60))).expect("a read timeout");
    let text = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(text.as_bytes()).expect("writes the request");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("the server closes the response");
    parse_reply(&bytes)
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

fn request(port: u16, method: &str, host: &str, path: &str, extra: &[(&str, &str)]) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(60))).expect("a read timeout");
    let mut text = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (name, value) in extra {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str("\r\n");
    stream.write_all(text.as_bytes()).expect("writes the request");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("the server closes the response");
    parse_reply(&bytes)
}

fn get(port: u16, path: &str) -> Reply {
    request(port, "GET", &format!("127.0.0.1:{port}"), path, &[])
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn still(entry: &Path, frame: u32, scale: f32) -> (u32, u32, Vec<u8>) {
    let dir = scratch("still");
    let output = dir.path().join("still.png");
    let mut job = StillJob::new(entry, &output);
    job.frame = frame;
    job.scale = scale;
    render_still(&job).expect("renders the still");
    decode_png(&std::fs::read(&output).expect("the still"))
}

fn line_of(source: &str, needle: &str) -> usize {
    source.lines().position(|line| line.contains(needle)).expect("the needle is in the source") + 1
}

fn studio_tracks(entry: &Path, studio: bool) -> Vec<Option<String>> {
    let options = CompileOptions { studio, ..CompileOptions::default() };
    let bundle = compile_with(entry, &options).expect("the entry compiles");
    let mut driver = Driver::start(&bundle, Size::new(Points(1920.0), Points(1080.0)), 1.0, ApproxTextEngine)
        .expect("the driver starts");
    driver.resolve_compositions(None).expect("the compositions resolve");
    driver.select(None).expect("a composition is selected");
    driver.step(0).expect("the first frame steps");
    driver.studio().tracks.into_iter().map(|track| track.name).collect()
}

fn track<'a>(timeline: &'a Value, name: &str) -> &'a Value {
    timeline["tracks"]
        .as_array()
        .expect("a track list")
        .iter()
        .find(|track| track["name"] == name)
        .unwrap_or_else(|| panic!("no track named {name} in {timeline}"))
}

#[test]
fn the_timeline_names_each_sequence_and_sound_in_frames() {
    let dir = scratch("timeline");
    let entry = entry_in(dir.path(), "reel.tsx");
    write_tone(&dir.path().join("tone.wav"));
    let (server, version) = start(&entry);
    let reply = get(server.port(), &format!("/api/timeline/{version}/{COMPOSITION}"));
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    let timeline = reply.json();
    assert_eq!(timeline["fps"], 30.0);
    assert_eq!(timeline["durationInFrames"], 60);
    assert_eq!(
        track(&timeline, "Title"),
        &json!({ "kind": "sequence", "name": "Title", "from": 0.0, "end": 30.0, "depth": 1, "sound": false })
    );
    assert_eq!(
        track(&timeline, "Bars"),
        &json!({ "kind": "sequence", "name": "Bars", "from": 30.0, "end": 60.0, "depth": 1, "sound": false })
    );
    let sound = track(&timeline, "tone.wav");
    assert_eq!(sound["kind"], "audio");
    assert_eq!(sound["sound"], true);
    assert!((sound["from"].as_f64().expect("a start") - 10.0).abs() < 1e-6, "{sound}");
    assert!(sound["end"].is_null() || sound["end"].as_f64().is_some_and(|end| end > 10.0), "{sound}");
}

#[test]
fn a_sound_is_served_as_wav_and_its_ranges_are_answered() {
    let dir = scratch("wav");
    let entry = entry_in(dir.path(), "reel.tsx");
    write_tone(&dir.path().join("tone.wav"));
    let (server, version) = start(&entry);
    let port = server.port();
    let whole = get(port, &format!("/audio/{version}/{COMPOSITION}.wav"));
    assert_eq!(whole.status, 200, "{}", String::from_utf8_lossy(&whole.body));
    assert_eq!(whole.header("content-type"), Some("audio/wav"));
    assert_eq!(whole.header("accept-ranges"), Some("bytes"));
    assert_eq!(&whole.body[..4], b"RIFF");
    assert_eq!(&whole.body[8..12], b"WAVE");
    let len = whole.body.len();
    let head = request(
        port,
        "GET",
        &format!("127.0.0.1:{port}"),
        &format!("/audio/{version}/{COMPOSITION}.wav"),
        &[("Range", "bytes=0-11")],
    );
    assert_eq!(head.status, 206);
    assert_eq!(head.header("content-range"), Some(format!("bytes 0-11/{len}").as_str()));
    assert_eq!(head.body, whole.body[..12]);
    let stale = get(port, &format!("/audio/{}/{COMPOSITION}.wav", version + 1));
    assert_eq!(stale.status, 410, "a version that is not current has no sound");
}

#[test]
fn the_props_route_takes_one_json_object_posted_as_its_body() {
    let dir = scratch("props");
    let entry = entry_in(dir.path(), "reel.tsx");
    let (server, version) = start(&entry);
    let port = server.port();
    let array = post(port, "/api/props", "[1]");
    assert_eq!(array.status, 400, "an array is not props");
    assert_eq!(array.json()["error"]["code"], "ERR_EXACT_BAD_REQUEST");
    assert_eq!(post(port, "/api/props", "{").status, 400, "text that is not JSON is refused");
    assert_eq!(get(port, "/api/props").status, 405, "props are posted, and a GET is not read");
    let long = "x".repeat(20_000);
    let accepted = post(port, "/api/props", &json!({ "label": long }).to_string());
    assert_eq!(accepted.status, 202, "{}", String::from_utf8_lossy(&accepted.body));
    assert_eq!(accepted.json()["props"]["label"].as_str().map(str::len), Some(20_000), "a body over 8 KB is read");
    assert_eq!(post(port, "/api/props", r#"{"label":"Hello"}"#).status, 202);
    let state = wait_for(port, |state| state["version"].as_u64() > Some(version) && state["props"]["label"] == "Hello");
    assert_eq!(state["props"]["label"], "Hello", "the build reports the props it used");
    assert!(state["consoleTotal"].is_u64(), "the state counts the console lines");
}

#[test]
fn a_muted_video_gets_a_track_named_by_its_file() {
    let dir = scratch("video");
    if !make_clip(&dir.path().join("clip.mp4")) {
        eprintln!("skipping: ffmpeg is not available");
        return;
    }
    let entry = entry_in(dir.path(), "clips.tsx");
    let (server, version) = start(&entry);
    let reply = get(server.port(), &format!("/api/timeline/{version}/clips"));
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    assert_eq!(
        track(&reply.json(), "clip.mp4"),
        &json!({ "kind": "video", "name": "clip.mp4", "from": 0.0, "end": 30.0, "depth": 2, "sound": false })
    );
}

#[test]
fn only_the_studio_build_posts_tracks() {
    let dir = scratch("tracks");
    let entry = entry_in(dir.path(), "reel.tsx");
    assert!(studio_tracks(&entry, false).is_empty(), "a render posts no studio tracks");
    assert_eq!(
        studio_tracks(&entry, true),
        vec![Some("Title".to_owned()), Some("Bars".to_owned())],
        "the studio build names each sequence"
    );
}

#[test]
fn a_request_from_another_host_or_site_is_refused() {
    let dir = scratch("refused");
    let entry = entry_in(dir.path(), "reel.tsx");
    let (server, version) = start(&entry);
    let port = server.port();
    let foreign = request(port, "GET", "evil.example", &format!("/api/timeline/{version}/{COMPOSITION}"), &[]);
    assert_eq!(foreign.status, 403);
    assert_eq!(foreign.json()["error"]["code"], "ERR_EXACT_FORBIDDEN_HOST");
    let cross_site = request(
        port,
        "GET",
        &format!("127.0.0.1:{port}"),
        &format!("/audio/{version}/{COMPOSITION}.wav"),
        &[("Sec-Fetch-Site", "cross-site")],
    );
    assert_eq!(cross_site.status, 403);
    assert_eq!(cross_site.json()["error"]["code"], "ERR_EXACT_FORBIDDEN_SITE");
}

#[test]
fn a_failing_frame_names_its_line_in_the_code_frame() {
    let dir = scratch("frame");
    let entry = entry_in(dir.path(), "broken.tsx");
    let (server, version) = start(&entry);
    let port = server.port();
    let reply = get(port, &format!("/frame/{version}/broken/0.png?scale=0.5"));
    assert_eq!(reply.status, 500, "{}", String::from_utf8_lossy(&reply.body));
    let error = &reply.json()["error"];
    assert!(error["message"].as_str().expect("a message").contains("the card has no label"), "{error}");
    let frame = &error["frame"];
    let source = std::fs::read_to_string(&entry).expect("the source");
    assert_eq!(frame["file"], "broken.tsx");
    assert_eq!(frame["line"], line_of(&source, "the card has no label") as u64);
    let rows = frame["lines"].as_array().expect("the code rows");
    let current = rows.iter().find(|row| row["current"] == true).expect("the failing row");
    assert_eq!(current["number"], frame["line"]);
    assert!(current["text"].as_str().expect("the text").contains("throw"), "{current}");
}

#[test]
fn a_failing_frame_in_an_imported_module_names_that_module() {
    let dir = scratch("nested-frame");
    std::fs::create_dir_all(dir.path().join("ui")).expect("the ui directory");
    let card = "export function Card() {\n  throw new Error(\"the imported card failed\");\n}\n";
    std::fs::write(dir.path().join("ui").join("Card.tsx"), card).expect("the card module");
    let entry = dir.path().join("app.tsx");
    let source = "import { mount } from \"nsh\";\nimport { Composition } from \"supermotion\";\nimport { Card } from \"./ui/Card\";\n\nmount(() => <Composition id=\"nested\" width={320} height={180} fps={30} durationInFrames={30} component={Card} />);\n";
    std::fs::write(&entry, source).expect("the entry");
    let (server, version) = start(&entry);
    let port = server.port();
    let reply = get(port, &format!("/frame/{version}/nested/0.png?scale=0.5"));
    assert_eq!(reply.status, 500, "{}", String::from_utf8_lossy(&reply.body));
    let error = &reply.json()["error"];
    assert!(error["message"].as_str().expect("a message").contains("the imported card failed"), "{error}");
    let frame = &error["frame"];
    assert_eq!(frame["file"], "ui/Card.tsx");
    assert_eq!(frame["line"], line_of(card, "the imported card failed") as u64);
}

#[test]
fn the_studio_build_paints_the_pictures_of_the_render() {
    let dir = scratch("pictures");
    let entry = entry_in(dir.path(), "reel.tsx");
    write_tone(&dir.path().join("tone.wav"));
    let (server, version) = start(&entry);
    let port = server.port();
    for frame in [15_u32, 45] {
        let reply = get(port, &format!("/frame/{version}/{COMPOSITION}/{frame}.png?scale=0.5"));
        assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
        assert_eq!(decode_png(&reply.body), still(&entry, frame, 0.5), "frame {frame} is the render's picture");
    }
}
