//! The exact preview's contract over HTTP: the page, the state, frames that are the renderer's own pictures, the
//! Host check, version and range errors, rebuilds on save and the shutdown. Every socket read has a timeout.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use nsh_media::ffmpeg_binary;
use nsh_motion::{
    StillJob,
    exact::{ExactOptions, Server},
    render_still,
};
use serde_json::Value;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/render").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("nsh-motion-exact-{name}-")).tempdir().expect("a temp dir")
}

/// The animated fixture copied into a directory the test can change.
fn entry_in(dir: &Path) -> PathBuf {
    let entry = dir.join("video.tsx");
    std::fs::copy(fixture("animated.tsx"), &entry).expect("copies the fixture");
    entry
}

fn start(entry: &Path) -> Server {
    Server::start(ExactOptions::new(entry)).expect("the server starts")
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

/// One request with `Connection: close`, read to the end of the response.
fn request(port: u16, host: &str, path: &str, extra: &[(&str, &str)]) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a read timeout");
    let mut text = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    for (name, value) in extra {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str("\r\n");
    stream.write_all(text.as_bytes()).expect("writes the request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("the server closes the response");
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

fn get(port: u16, path: &str) -> Reply {
    request(port, &format!("127.0.0.1:{port}"), path, &[])
}

fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

/// The picture `render_still` paints for `frame` at `scale`, as decoded pixels.
fn still(entry: &Path, frame: u32, scale: f32) -> (u32, u32, Vec<u8>) {
    let dir = scratch("still");
    let output = dir.path().join("still.png");
    let mut job = StillJob::new(entry, &output);
    job.frame = frame;
    job.scale = scale;
    render_still(&job).expect("renders the still");
    decode_png(&std::fs::read(&output).expect("the still"))
}

#[test]
fn serves_the_page_and_the_state_with_the_security_headers() {
    let dir = scratch("page");
    let server = start(&entry_in(dir.path()));
    let port = server.port();

    let page = get(port, "/");
    assert_eq!(page.status, 200);
    assert!(page.header("content-type").unwrap().starts_with("text/html"));
    assert!(String::from_utf8_lossy(&page.body).contains("<!doctype html>"));
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(page.header("cache-control"), Some("no-store"));
    assert!(page.header("access-control-allow-origin").is_none(), "no CORS headers");

    let state = get(port, "/api/state").json();
    assert_eq!(state["version"], 1);
    assert_eq!(state["selected"], "animated");
    assert!(state["error"].is_null());
    let composition = &state["compositions"][0];
    assert_eq!(composition["id"], "animated");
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
    let server = start(&entry);
    let port = server.port();

    let reply = get(port, "/frame/1/animated/5.png?scale=0.5");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-type"), Some("image/png"));
    assert_eq!(reply.header("cache-control"), Some("max-age=3600, immutable"));
    let (width, height, pixels) = decode_png(&reply.body);
    assert_eq!((width, height), (160, 90));
    assert_eq!((width, height, pixels.clone()), still(&entry, 5, 0.5), "the frame is the render's picture");

    let first = decode_png(&get(port, "/frame/1/animated/0.png?scale=0.5").body);
    assert_ne!(first.2, pixels, "the picture moves: frame 0 and frame 5 differ");
    server.shutdown();
}

#[test]
fn a_frame_behind_the_engine_restarts_it_and_still_matches() {
    let dir = scratch("back");
    let entry = entry_in(dir.path());
    let server = start(&entry);
    let port = server.port();
    let _ahead = get(port, "/frame/1/animated/7.png?scale=0.5");
    let back = get(port, "/frame/1/animated/2.png?scale=0.5");
    assert_eq!(back.status, 200);
    assert_eq!(decode_png(&back.body), still(&entry, 2, 0.5));
    server.shutdown();
}

#[test]
fn jpeg_frames_and_the_format_parameter_are_served() {
    let dir = scratch("jpeg");
    let server = start(&entry_in(dir.path()));
    let port = server.port();
    let jpeg = get(port, "/frame/1/animated/3.jpg?scale=0.5");
    assert_eq!(jpeg.status, 200);
    assert_eq!(jpeg.header("content-type"), Some("image/jpeg"));
    assert_eq!(&jpeg.body[..2], &[0xff, 0xd8], "a JPEG starts with SOI");
    let forced = get(port, "/frame/1/animated/3.jpg?scale=0.5&format=png");
    assert_eq!(forced.header("content-type"), Some("image/png"));
    server.shutdown();
}

#[test]
fn frames_out_of_range_and_unknown_compositions_are_not_found() {
    let dir = scratch("range");
    let server = start(&entry_in(dir.path()));
    let port = server.port();
    let past = get(port, "/frame/1/animated/12.png?scale=0.5");
    assert_eq!(past.status, 404);
    assert_eq!(past.json()["error"]["code"], "ERR_EXACT_FRAME_RANGE");
    let unknown = get(port, "/frame/1/nope/1.png?scale=0.5");
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["error"]["code"], "ERR_EXACT_NOT_FOUND");
    assert_eq!(get(port, "/nope").status, 404);
    server.shutdown();
}

#[test]
fn a_foreign_host_is_refused_and_the_loopback_names_are_allowed() {
    let dir = scratch("host");
    let server = start(&entry_in(dir.path()));
    let port = server.port();
    let foreign = request(port, "evil.example", "/api/state", &[]);
    assert_eq!(foreign.status, 403);
    let other_port = request(port, &format!("127.0.0.1:{}", port.wrapping_add(1)), "/api/state", &[]);
    assert_eq!(other_port.status, 403);
    assert_eq!(request(port, &format!("localhost:{port}"), "/api/state", &[]).status, 200);
    server.shutdown();
}

#[test]
fn a_bad_method_and_an_oversized_head_are_refused() {
    let dir = scratch("methods");
    let server = start(&entry_in(dir.path()));
    let port = server.port();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a read timeout");
    stream
        .write_all(
            format!("POST /api/state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .expect("writes");
    let mut raw = String::new();
    stream.read_to_string(&mut raw).expect("the response");
    assert!(raw.starts_with("HTTP/1.1 405"), "{raw}");

    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a read timeout");
    let padding = "a".repeat(9000);
    stream
        .write_all(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: {padding}\r\n\r\n").as_bytes())
        .expect("writes");
    let mut raw = String::new();
    stream.read_to_string(&mut raw).expect("the response");
    assert!(raw.starts_with("HTTP/1.1 431"), "{raw}");
    server.shutdown();
}

#[test]
fn a_frame_of_an_old_version_is_gone() {
    let dir = scratch("gone");
    let server = start(&entry_in(dir.path()));
    let reply = get(server.port(), "/frame/0/animated/1.png?scale=0.5");
    assert_eq!(reply.status, 410);
    assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_STALE_VERSION");
    server.shutdown();
}

/// Reads the event stream until a message satisfies `wanted`, or the deadline passes.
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
    let server = start(&entry);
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
    let initial = next_event(&mut reader, |value| value["version"] == 1);
    assert!(initial["error"].is_null());

    let source = std::fs::read_to_string(&entry).expect("the fixture");
    std::fs::write(&entry, format!("{source}\n// saved\n")).expect("saves the source");
    let rebuilt = next_event(&mut reader, |value| value["version"] == 2);
    assert!(rebuilt["error"].is_null());
    assert_eq!(get(port, "/api/state").json()["version"], 2);
    assert_eq!(get(port, "/frame/1/animated/5.png?scale=0.5").status, 410, "version 1 is gone");
    let rebuilt_frame = get(port, "/frame/2/animated/5.png?scale=0.5");
    assert_eq!(rebuilt_frame.status, 200);
    assert_eq!(decode_png(&rebuilt_frame.body), still(&entry, 5, 0.5));

    std::fs::write(
        &entry,
        "mount(() => <Composition id=\"animated\" width={320} height={180} fps={30} durationInFrames={12}\n",
    )
    .expect("saves the broken source");
    let failed = next_event(&mut reader, |value| !value["error"].is_null());
    assert_eq!(failed["version"], 2, "a failed build keeps the version");
    assert!(failed["error"]["code"].as_str().is_some_and(|code| code.starts_with("ERR_MOTION")));
    let state = get(port, "/api/state").json();
    assert_eq!(state["version"], 2);
    assert!(!state["error"].is_null(), "the page shows the error");
    assert_eq!(get(port, "/frame/2/animated/5.png?scale=0.5").status, 200, "the old frames stay on screen");
    server.shutdown();
}

#[test]
fn audio_is_made_once_and_served_with_ranges() {
    let ffmpeg_ok = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !ffmpeg_ok {
        eprintln!("skipping: ffmpeg is not available");
        return;
    }
    let dir = scratch("audio");
    let entry = dir.path().join("video.tsx");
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

mount(() => <Composition id="tone" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
"##,
    )
    .expect("writes the composition");
    let status = Command::new(ffmpeg_binary())
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-y"])
        .arg(dir.path().join("clip.wav"))
        .status()
        .expect("ffmpeg runs");
    assert!(status.success());

    let server = start(&entry);
    let port = server.port();
    let whole = get(port, "/audio/1/tone.m4a");
    assert_eq!(whole.status, 200);
    assert_eq!(whole.header("content-type"), Some("audio/mp4"));
    assert_eq!(&whole.body[4..8], b"ftyp");
    let length = whole.body.len();
    let ranged = request(port, &format!("127.0.0.1:{port}"), "/audio/1/tone.m4a", &[("Range", "bytes=0-9")]);
    assert_eq!(ranged.status, 206);
    assert_eq!(ranged.body, whole.body[..10]);
    assert_eq!(ranged.header("content-range"), Some(format!("bytes 0-9/{length}").as_str()));
    let unsatisfiable =
        request(port, &format!("127.0.0.1:{port}"), "/audio/1/tone.m4a", &[("Range", "bytes=999999999-")]);
    assert_eq!(unsatisfiable.status, 416);
    assert_eq!(get(port, "/audio/1/animated.m4a").status, 404, "a composition without audio has none");
    server.shutdown();
}

#[test]
fn shutdown_ends_the_threads_quickly() {
    let dir = scratch("shutdown");
    let server = start(&entry_in(dir.path()));
    let port = server.port();
    assert_eq!(get(port, "/frame/1/animated/11.png?scale=0.5").status, 200);
    let started = Instant::now();
    server.shutdown();
    assert!(started.elapsed() < Duration::from_secs(2), "shutdown took {:?}", started.elapsed());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the listener is closed");
}
