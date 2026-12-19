use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use nsh_media::ffmpeg_binary;
use serde_json::{Value, json};
use supermotion::{
    EditDocument, FramesJob, MotionBlur, RenderJob, StillJob,
    exact::{ExactOptions, Server},
    render, render_frames, render_still,
};

const COMPOSITION: &str = "animated";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-exact-{name}-")).tempdir().expect("a temp dir")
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
    assert!(
        html.contains("if (target) target.name = uniqueName(doc, name, target.id);")
            && html.contains("Array.from(stem).slice(0, 80 - tail.length).join(\"\") + tail"),
        "a rename never collides with another layer's name"
    );
    assert!(
        html.contains("#panel-qa { display: flex; flex-direction: column; gap: 8px; overflow: auto;")
            && html.contains("#panel-qa > .qa-check { flex: 1 0 auto; }")
            && html.contains("min-height: 140px;")
            && html.contains(".qa-progress { flex: none; height: 4px;"),
        "the QA panel scrolls as a whole and keeps a finding card and its progress bar visible"
    );
    assert!(
        html.contains("node.style.left = Math.max(6, marker.frame * ppf) + \"px\";")
            && html.contains("return Math.max(5.5 * Math.SQRT2, (layer.from + frame) * ppf) + \"px\";"),
        "a marker or keyframe at frame 0 stays clear of the label column"
    );
    assert!(
        html.contains("row.sync(value === undefined ? row.default : value);")
            && html.contains("row.default = definition.default;")
            && html.contains("app.defaults = schemaDefaults(c);"),
        "a props field shows its schema default until a value is set"
    );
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
fn the_top_bar_keeps_quick_add_one_click_away() {
    let dir = scratch("top-bar");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    for hook in ["id=\"add-text\"", "id=\"add-shape\"", "id=\"add-badge\"", "id=\"add-image\""] {
        assert!(html.contains(hook), "quick add needs {hook}");
    }
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_7_fixes() {
    let dir = scratch("round-7");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    for hook in [
        "occupied.has(other)",
        "max-height: 30%",
        "min-height: 140px",
        "slice(0, slash + 1)) + studio.state.saved.relative",
        "function withFocusedSync",
        "Stop alpha",
        "Stop colour as #RRGGBBAA",
        "would pass the keyframe at",
        "Distribute needs room between the outer layers",
        "column-fill: auto",
        "break-after: avoid",
        "function keyChord",
        "Shift+drag marquees the timeline",
        "markers lane: add a marker at that frame",
        "+ = - 0",
        "Right-click or Alt+click it to remove it",
        "Shadow on",
        "#add-group .btn:not(.caret)::before",
        "data-section=\"transform\"",
        "function transitionProgress",
    ] {
        assert!(html.contains(hook), "the page needs {hook}");
    }
    assert!(!html.contains("help-scroll"), "the help sheet scrolls with an ordinary scrollbar");
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_8_fixes() {
    let dir = scratch("round-8");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    for hook in [
        "const target = hit || primaryLayer();",
        "function pollStudioError",
        "function markStudioError",
        " · no longer exists",
        "is gone; pick another file",
        "function closeOnOutsidePointerdown",
        "}, true);",
        "splitter.blur();",
        "aria-valuenow",
        "label: \"Shadow\"",
        "label: \"Radius\"",
        "label: \"Stroke\"",
        "label: \"Gradient angle\"",
        "label: \"Padding\"",
        "label: \"Inner radius\"",
        "label: \"Head angle\"",
        "class=\"field-hint\"",
        "max-height: 30%",
        "[data-kind=\"image\"] [data-section=\"transform\"]",
        "id=\"f-src-choose\"",
        "id=\"f-src-picker\"",
    ] {
        assert!(html.contains(hook), "the page needs {hook}");
    }
    assert!(!html.contains("label: \"Color\""), "no number field is recorded as a colour any more");
    assert!(!html.contains("f-fill-note\" class=\"field-error\""), "the no-fill note is informational");
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_9_fixes() {
    let dir = scratch("round-9");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    let flat = html.split_whitespace().collect::<Vec<_>>().join(" ");
    for hook in [
        "if (app.picking) setPicking(false);",
        "if (on && app.tool !== \"select\") setTool(\"select\");",
        "toggleStudioInSelection(layer.id); if (!sel.ids.includes(layer.id)) return;",
        "if (!hit && sel.ids.length > 1) { startMarquee(event); return; }",
        "if (currentFlight && response.headers.get(\"Retry-After\") !== null) refreshState();",
        ".viewport.razor #canvas { cursor: crosshair; }",
    ] {
        assert!(flat.contains(hook), "the page needs {hook}");
    }
    assert!(
        !flat.contains("if (!sel.ids.includes(layer.id)) toggleStudioInSelection(layer.id);"),
        "Shift+click on a selected clip removes it from the selection"
    );
    assert!(
        !flat.contains("if (response.status === 410) { if (currentFlight) refreshState(); return null; }"),
        "the frame route answers a stale version with the 204 the superseded retry already handles"
    );
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_12_fixes() {
    let dir = scratch("round-12");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    let flat = html.split_whitespace().collect::<Vec<_>>().join(" ");
    let hooks = [
        "const live = layerById(layer.id); if (live) renameInline(name, live.name, (value) => renameLayer(live.id, value));",
        "if (live) toggleLayerField(live.id, \"visible\", live.visible === false);",
        "if (live) toggleLayerField(live.id, \"locked\", !live.locked);",
        "const title = layer.name + \": double-click to rename\"; if (nameNode.title !== title) nameNode.title = title;",
        "container.textContent = current; if (commit && (value || (options && options.allowEmpty)) && value !== current) done(value);",
        "const stem = Array.from(base).slice(0, 80).join(\"\");",
        "const capped = (tail) => Array.from(stem).slice(0, 80 - tail.length).join(\"\") + tail;",
        "if (layer) { clearStickyStatus(); setStatus(\"Logo uses \" + images[0].path + \". Pick another file in the inspector.\", \"ok\"); }",
        "if (!layer) return; clearStickyStatus(); setStatus(src ?",
        "if (value && value !== layer.name) renameLayer(layer.id, value); else name.value = layer.name;",
    ];
    let missing: Vec<&str> = hooks.iter().copied().filter(|hook| !flat.contains(*hook)).collect();
    assert!(missing.is_empty(), "the page needs {missing:?}");
    assert_eq!(
        flat.matches("renameInline(name, layer.name, (value) => renameLayer(layer.id, value));").count(),
        1,
        "only the Layers tab, which rebuilds its rows, renames from the name captured at row creation"
    );
    assert!(!flat.contains("base.slice(0, 80)"), "a name is capped at code points, never inside a surrogate pair");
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
fn the_studio_page_carries_the_round_13_fixes() {
    let dir = scratch("round-13");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    let flat = html.split_whitespace().collect::<Vec<_>>().join(" ");
    let hooks = [
        "return !!layer && layer.kind === \"image\" && !layer.src;",
        "const placeholders = sameComposition ? studio.doc.layers.map((layer, index) => [index, layer]).filter(([, layer]) => isImagePlaceholder(layer)) : [];",
        "if (!studio.doc.layers.some((other) => other.id === layer.id)) studio.doc.layers.splice(index, 0, layer);",
        "const posted = studio.doc.layers.filter((layer) => !isImagePlaceholder(layer));",
        "const layer = match ? posted[Number(match[1])] : null;",
        "id=\"qa-run-note\"",
        "runNote.appendChild(progress);",
        ".qa-run-note:not([hidden]) { flex: none; display: grid; gap: 6px; }",
        ".finding .msg-text { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; overflow: hidden; min-width: 0; flex: 1 1 160px; }",
        "text.title = group.message;",
        "node.title = node.textContent;",
    ];
    let missing: Vec<&str> = hooks.iter().copied().filter(|hook| !flat.contains(*hook)).collect();
    assert!(missing.is_empty(), "the page needs {missing:?}");
    assert!(
        !flat.contains("&& !!studio.provisional && studio.provisional.id === layer.id;"),
        "an image layer with an empty src is never posted, whatever the provisional layer is"
    );
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_14_fixes() {
    let dir = scratch("round-14");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    let flat = html.split_whitespace().collect::<Vec<_>>().join(" ");
    let hooks = [
        "const MISSING_IMAGE_ERROR = /^layers\\[(\\d+)\\]\\.src\\b/;",
        "if (MISSING_IMAGE_ERROR.test(message)) studio.refusedStatus = message;",
        "const gone = next === null && stickyIsStudioError();",
        "return text === studio.refusedStatus || text.replace(/ \\(composition .*\\)$/, \"\") === studio.state.studioError;",
        "if (previous === next && !gone) return;",
        "showFieldError(input, null); refusedFields.delete(input); studio.refusedStatus = null;",
        "if (app.stickyStatus && !sticky) return;",
    ];
    let missing: Vec<&str> = hooks.iter().copied().filter(|hook| !flat.contains(*hook)).collect();
    assert!(missing.is_empty(), "the page needs {missing:?}");
    assert!(
        !flat.contains("if (previous && $(\"status\").textContent === previous) clearStickyStatus();"),
        "a sticky left by a refused edit clears once the poll reports its error gone, with or without the server's composition suffix"
    );
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_15_fixes() {
    let dir = scratch("round-15");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    let flat = html.split_whitespace().collect::<Vec<_>>().join(" ");
    let hooks = [
        "const newer = studio.pending;",
        "if (newer) { studio.pending = newer; scheduleEdits(); }",
        "function scheduleEdits() { if (studio.scheduled) return; studio.scheduled = true; requestAnimationFrame(() => { studio.scheduled = false; postEdits(); }); }",
        "if (refused.markers && !sameJson(refused.markers, confirmedMarkers)) studio.doc.markers = copyObject(confirmedMarkers);",
    ];
    let missing: Vec<&str> = hooks.iter().copied().filter(|hook| !flat.contains(*hook)).collect();
    assert!(missing.is_empty(), "the page needs {missing:?}");
    assert!(
        !flat.contains("function rollbackEdits(message, refused) { studio.pending = null; studio.scheduled = false;"),
        "a rollback keeps the edit made after the refused payload was built and posts it on its own"
    );
    server.shutdown();
}

#[test]
fn the_studio_page_carries_the_round_16_fixes() {
    let dir = scratch("round-16");
    let (server, _version) = start(&entry_in(dir.path()));
    let html = String::from_utf8_lossy(&get(server.port(), "/").body).into_owned();
    let flat = html.split_whitespace().collect::<Vec<_>>().join(" ");
    let hooks = [
        "src: \"f-src-field\",",
        "input = field && (field.tagName === \"INPUT\" || match[6] === \"src\" ? field : field.querySelector(\"input\") || field);",
    ];
    let missing: Vec<&str> = hooks.iter().copied().filter(|hook| !flat.contains(*hook)).collect();
    assert!(missing.is_empty(), "the page needs {missing:?}");
    assert!(
        !flat.contains("src: \"f-src-search\""),
        "a refused src error lands on the File field's container, the one note the poll's missing-image error writes and its clear removes"
    );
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
fn a_plain_restart_loads_the_saved_props_and_a_props_flag_wins() {
    let dir = scratch("saved-props");
    let entry = entry_in(dir.path());
    let (server, _) = start(&entry);
    let saved = json!({ "title": "From the file", "count": 3 });
    let body = json!({ "composition": COMPOSITION, "props": saved }).to_string();
    let reply = post(server.port(), "/api/props/save", &body);
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    server.shutdown();
    let file = dir.path().join("animated.props.json");
    let before = std::fs::metadata(&file).expect("the saved file").modified().expect("a modification time");

    let preview = spawn_preview(&entry, &[]);
    let state = wait_for(preview.port, |state| state["props"] == saved);
    assert!(state["error"].is_null(), "{state}");
    assert_eq!(get(preview.port, "/api/state").json()["props"], saved, "a plain restart loads the saved file");
    let notes = preview.end();
    assert!(notes.contains("note: loaded props from animated.props.json"), "{notes}");
    assert_eq!(
        std::fs::metadata(&file).expect("the saved file").modified().expect("a modification time"),
        before,
        "startup writes nothing"
    );

    let mut options = ExactOptions::new(&entry);
    options.props = Some(json!({ "title": "From the flag" }));
    let (server, _) = start_with(options);
    assert_eq!(
        get(server.port(), "/api/state").json()["props"],
        json!({ "title": "From the flag" }),
        "--props wins over the saved file"
    );
    assert_eq!(get(server.port(), "/api/state").json()["propsSource"], Value::Null, "inline props name no file");
    server.shutdown();
}

#[test]
fn the_state_names_the_file_the_props_were_loaded_from() {
    let dir = scratch("props-source");
    let entry = entry_in(dir.path());
    let (server, _) = start(&entry);
    let state = get(server.port(), "/api/state").json();
    assert_eq!(
        (state["props"].clone(), state["propsSource"].clone()),
        (Value::Null, Value::Null),
        "nothing loaded names no file: {state}"
    );
    server.shutdown();

    let saved = json!({ "title": "From the file", "count": 3 });
    let (server, _) = start(&entry);
    let body = json!({ "composition": COMPOSITION, "props": saved }).to_string();
    let reply = post(server.port(), "/api/props/save", &body);
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    server.shutdown();

    let preview = spawn_preview(&entry, &[]);
    let state = wait_for(preview.port, |state| state["props"] == saved);
    assert_eq!(state["propsSource"], "animated.props.json", "the auto-loaded file is named: {state}");
    preview.end();

    let inside = format!("@{}", dir.path().join("animated.props.json").display());
    let preview = spawn_preview(&entry, &["--props", &inside]);
    let state = wait_for(preview.port, |state| state["compositions"].as_array().is_some_and(|list| !list.is_empty()));
    assert_eq!(
        (state["props"].clone(), state["propsSource"].clone()),
        (saved.clone(), json!("animated.props.json")),
        "a --props file inside the project is named relative to it: {state}"
    );
    preview.end();

    let elsewhere = scratch("props-source-outside");
    let outside = elsewhere.path().join("props.json");
    std::fs::write(&outside, saved.to_string()).expect("writes the props");
    let typed = format!("@{}", outside.display());
    let preview = spawn_preview(&entry, &["--props", &typed]);
    let state = wait_for(preview.port, |state| state["props"] == saved);
    assert_eq!(
        state["propsSource"].as_str().map(|s| s.replace('\\', "/")),
        Some(outside.display().to_string().replace('\\', "/")),
        "a file outside the project is named as typed: {state}"
    );
    preview.end();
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
    assert_eq!(reply.status, 204, "{}", String::from_utf8_lossy(&reply.body));
    assert_eq!(reply.header("retry-after"), Some("1"), "{:?}", reply.headers);
    assert!(reply.body.is_empty(), "the 204 carries no body");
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
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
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
    let gone = get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=0.5"));
    assert_eq!(gone.status, 204, "the old version is gone: {}", String::from_utf8_lossy(&gone.body));
    assert_eq!(gone.header("retry-after"), Some("1"), "the page retries at once");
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
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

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

fn keep_alive_get(stream: &mut TcpStream, port: u16, path: &str) {
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes())
        .expect("writes the request");
}

fn read_response(stream: &mut TcpStream) -> Reply {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let split = loop {
        if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
        let read = stream.read(&mut chunk).expect("reads the response");
        assert!(read > 0, "the connection closed before a response head: {:?}", String::from_utf8_lossy(&bytes));
        bytes.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
    let len = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.trim().parse::<usize>().expect("a content length"))
        .expect("a content-length header");
    while bytes.len() < split + len {
        let read = stream.read(&mut chunk).expect("reads the body");
        assert!(read > 0, "the body ended early");
        bytes.extend_from_slice(&chunk[..read]);
    }
    parse_reply(&bytes[..split + len])
}

#[test]
fn a_superseded_frame_request_gets_a_204_and_its_connection_stays_usable() {
    let dir = scratch("seek");
    let entry = long_composition(dir.path(), 30000);
    let (server, version) = start(&entry);
    let port = server.port();
    let far = format!("/frame/{version}/{COMPOSITION}/29000.png?scale=0.5");
    for (round, reused, near_frame) in [(0, false, 3u32), (1, true, 43)] {
        let started = Instant::now();
        let mut older = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        older.set_read_timeout(Some(Duration::from_secs(20))).expect("a read timeout");
        if reused {
            keep_alive_get(&mut older, port, "/api/state");
            assert_eq!(read_response(&mut older).status, 200, "the keep-alive connection served a request first");
        }
        keep_alive_get(&mut older, port, &far);
        thread::sleep(Duration::from_millis(200));
        let near = get(port, &format!("/frame/{version}/{COMPOSITION}/{near_frame}.png?scale=0.5"));
        assert_eq!(near.status, 200, "round {round}: {}", String::from_utf8_lossy(&near.body));
        older.set_read_timeout(Some(Duration::from_secs(5))).expect("a read timeout");
        let superseded = read_response(&mut older);
        assert_eq!(superseded.status, 204, "round {round}: {:?}", String::from_utf8_lossy(&superseded.body));
        assert!(superseded.body.is_empty(), "round {round}: the 204 carries a body");
        assert_eq!(superseded.header("connection"), Some("keep-alive"), "round {round}");
        keep_alive_get(&mut older, port, "/api/state");
        let after = read_response(&mut older);
        assert_eq!(after.status, 200, "round {round}: the connection still answers after the 204");
        assert!(after.json()["version"].is_u64(), "round {round}: {}", String::from_utf8_lossy(&after.body));
        assert!(started.elapsed() < Duration::from_secs(5), "round {round}: both ended in {:?}", started.elapsed());
    }
    server.shutdown();
}

#[test]
fn a_frame_request_cut_by_a_rebuild_gets_a_204_and_the_new_version_answers() {
    let dir = scratch("rebuild-cut");
    let entry = long_composition(dir.path(), 30000);
    let (server, version) = start(&entry);
    let port = server.port();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    stream.set_read_timeout(Some(Duration::from_secs(20))).expect("a read timeout");
    keep_alive_get(&mut stream, port, &format!("/frame/{version}/{COMPOSITION}/20000.png?scale=0.5"));
    thread::sleep(Duration::from_millis(300));
    let source = std::fs::read_to_string(&entry).expect("the long composition");
    std::fs::write(&entry, format!("{source}\n// saved\n")).expect("saves the source");
    let started = Instant::now();
    let cut = read_response(&mut stream);
    assert_eq!(
        cut.status,
        204,
        "a request retired by the rebuild is retried, not refused: {}",
        String::from_utf8_lossy(&cut.body)
    );
    assert_eq!(cut.header("retry-after"), Some("1"), "{:?}", cut.headers);
    assert!(cut.body.is_empty(), "the 204 carries no body");
    assert!(started.elapsed() < Duration::from_secs(5), "the retired seek ended in {:?}", started.elapsed());
    let rebuilt = wait_for(port, |state| state["version"].as_u64().is_some_and(|current| current > version));
    let fresh = format!("/frame/{}/{COMPOSITION}/5.png?scale=0.5", rebuilt["version"].as_u64().expect("a version"));
    assert_eq!(get(port, &fresh).status, 200);
    keep_alive_get(&mut stream, port, "/api/state");
    assert_eq!(read_response(&mut stream).status, 200, "the connection still answers after the 204");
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
            "history": { "undo": 0, "redo": 0, "label": null, "redoLabel": null, "entries": [], "redoEntries": [] },
            "saved": null,
            "dirty": false,
            "studioError": null,
            "orphaned": [],
            "measured": {}
        })
    );
    assert_eq!(get(port, "/api/state").json()["editsVersion"], 0);

    let first = post_edit(port, COMPOSITION, &edit_document(), r#"{ "label": "Add Headline" }"#);
    assert_eq!(first.status, 200, "{}", String::from_utf8_lossy(&first.body));
    let state = first.json();
    assert_eq!(state["version"], 1);
    assert_eq!(state["history"], history(1, 0, Some("Add Headline"), None, &["Add Headline"], &[]));
    assert_eq!(state["dirty"], true);
    assert_eq!(
        state["measured"]["l_cccc3333"],
        json!({ "width": 360.0, "height": 56.0 }),
        "the badge is measured: {}",
        state["measured"]
    );
    assert!(state["measured"]["l_bbbb2222"].is_null(), "shapes are not measured");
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
        history(2, 0, Some("Move Headline"), None, &["Add Headline", "Move Headline"], &[]),
        "one undo point per gesture"
    );
    let mut other = dragged_again.clone();
    other["layers"][1]["rotation"] = json!(25);
    let separate = post_edit(port, COMPOSITION, &other, r#"{ "label": "Turn Box", "coalesce": "rotate:l_bbbb2222" }"#);
    assert_eq!(
        separate.json()["history"],
        history(3, 0, Some("Turn Box"), None, &["Add Headline", "Move Headline", "Turn Box"], &[])
    );

    let undone = post(port, "/api/edits/undo", "{}");
    assert_eq!(undone.status, 200);
    let state = undone.json();
    assert_eq!(
        (state["version"].as_u64(), state["history"]["undo"].as_u64(), state["history"]["redo"].as_u64()),
        (Some(5), Some(2), Some(1))
    );
    assert_eq!(state["document"]["layers"][1]["rotation"], 10, "the box is back where it was");
    let redone = post(port, "/api/edits/redo", "{}");
    assert_eq!(
        redone.json()["history"],
        history(3, 0, Some("Turn Box"), None, &["Add Headline", "Move Headline", "Turn Box"], &[])
    );
    assert_eq!(redone.json()["document"]["layers"][1]["rotation"], 25);
    assert_eq!(redone.json()["version"], 6);
    let undo_to_redo = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(undo_to_redo["version"], 7);
    assert_eq!(
        undo_to_redo["history"],
        history(2, 1, Some("Move Headline"), Some("Turn Box"), &["Add Headline", "Move Headline"], &["Turn Box"]),
        "redoLabel names the redo and the redo stack is listed oldest first"
    );
    let redo_by_name = post(port, "/api/edits/redo", &json!({ "composition": COMPOSITION }).to_string());
    assert_eq!(redo_by_name.json()["version"], 8);
    assert_eq!(
        redo_by_name.json()["history"],
        history(3, 0, Some("Turn Box"), None, &["Add Headline", "Move Headline", "Turn Box"], &[])
    );
    assert_eq!(redo_by_name.json()["document"]["layers"][1]["rotation"], 25);
    for version in 9..=11 {
        let undone = post(port, "/api/edits/undo", "{}").json();
        assert_eq!(undone["version"], version, "{}", undone);
        assert_eq!(undone["history"]["undo"], 11 - version);
    }
    let empty = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(empty["document"], json!({ "layers": [] }));
    assert_eq!(empty["history"]["label"], Value::Null);
    let exhausted = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(
        (exhausted["version"].as_u64(), exhausted["history"]["undo"].as_u64()),
        (Some(11), Some(0)),
        "nothing to undo changes nothing"
    );
    let bodyless =
        post_with(port, &format!("127.0.0.1:{port}"), "/api/edits/redo", "", &[("Content-Type", "application/json")]);
    assert_eq!(bodyless.status, 200, "an empty body counts as {{}}");
    assert_eq!(bodyless.json()["history"]["redo"], 2, "one of three redos is taken");
    assert_eq!(bodyless.json()["history"]["undo"], 1);
    assert_eq!(get(port, "/api/edits").json()["version"], 12);
    assert_eq!(get(port, "/api/state").json()["editsVersion"], 12);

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
    assert_eq!(get(port, "/api/edits").json()["version"], 12, "refused edits change nothing");
    server.shutdown();
}

fn history(
    undo: u64,
    redo: u64,
    label: Option<&str>,
    redo_label: Option<&str>,
    entries: &[&str],
    redo_entries: &[&str],
) -> Value {
    json!({
        "undo": undo,
        "redo": redo,
        "label": label,
        "redoLabel": redo_label,
        "entries": entries.iter().map(|label| json!({ "label": label, "composition": COMPOSITION })).collect::<Vec<_>>(),
        "redoEntries": redo_entries.iter().map(|label| json!({ "label": label, "composition": COMPOSITION })).collect::<Vec<_>>(),
    })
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
fn dirty_reports_unsaved_documents_not_the_edit_count() {
    let dir = scratch("edits-dirty");
    let entry = entry_in(dir.path());
    let (server, _) = start(&entry);
    let port = server.port();
    let marker = json!({ "layers": [], "markers": [{ "frame": 60, "label": "Intro" }] });
    let added = post_edit(port, COMPOSITION, &marker, r#"{ "label": "Add marker" }"#);
    assert_eq!((added.json()["version"].as_u64(), added.json()["dirty"].as_bool()), (Some(1), Some(true)));
    let undone = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(undone["document"], json!({ "layers": [] }), "the marker is gone");
    assert_eq!(undone["history"]["redo"], 1, "the undo is on the redo stack");
    assert_eq!(undone["dirty"], false, "the document equals the never-saved empty one: {undone}");
    let redone = post(port, "/api/edits/redo", "{}").json();
    assert_eq!((redone["dirty"].as_bool(), redone["document"]["markers"][0]["frame"].as_u64()), (Some(true), Some(60)));
    let cleared = post_edit(port, COMPOSITION, &json!({ "layers": [] }), r#"{ "label": "Delete marker" }"#);
    assert_eq!(
        (cleared.json()["version"].as_u64(), cleared.json()["dirty"].as_bool()),
        (Some(4), Some(false)),
        "an empty document is nothing to save"
    );
    assert_eq!(get(port, "/api/edits").json()["dirty"], false);

    let again = post_edit(port, COMPOSITION, &marker, r#"{ "label": "Add marker" }"#);
    assert_eq!((again.json()["version"].as_u64(), again.json()["dirty"].as_bool()), (Some(5), Some(true)));
    let saved = post(port, "/api/edits/save", "{}");
    assert_eq!(saved.status, 200, "{}", String::from_utf8_lossy(&saved.body));
    let state = get(port, "/api/edits").json();
    assert_eq!((state["dirty"].as_bool(), state["saved"]["version"].as_u64()), (Some(false), Some(5)));
    let mut moved = marker.clone();
    moved["markers"][0]["frame"] = json!(90);
    let edited = post_edit(port, COMPOSITION, &moved, r#"{ "label": "Move marker" }"#);
    assert_eq!(edited.json()["dirty"], true);
    let undone = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(
        (undone["document"].clone(), undone["dirty"].as_bool()),
        (marker.clone(), Some(false)),
        "the saved marker is back: {undone}"
    );
    assert_eq!(post(port, "/api/edits/redo", "{}").json()["dirty"], true);
    server.shutdown();

    let (server, _) = start(&entry);
    let port = server.port();
    let loaded = get(port, "/api/edits").json();
    assert_eq!(
        (loaded["document"].clone(), loaded["dirty"].as_bool()),
        (marker.clone(), Some(false)),
        "the sidecar loads clean"
    );
    let edited = post_edit(port, COMPOSITION, &edit_document(), r#"{ "label": "Add layers" }"#);
    assert_eq!(edited.json()["dirty"], true);
    let undone = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(
        (undone["document"].clone(), undone["dirty"].as_bool()),
        (marker.clone(), Some(false)),
        "back at the saved document: {undone}"
    );
    let mut relabelled = marker.clone();
    relabelled["markers"][0]["label"] = json!("Cut");
    let same_frame = post_edit(port, COMPOSITION, &relabelled, r#"{ "label": "Label marker" }"#);
    assert_eq!(same_frame.json()["dirty"], true, "a label is part of the saved document");
    assert_eq!(post(port, "/api/edits/undo", "{}").json()["dirty"], false);
    server.shutdown();
}

#[test]
fn unsaved_work_in_any_composition_keeps_the_dirty_flag_on() {
    let dir = scratch("edits-dirty-multi");
    let entry = dir.path().join("multi.tsx");
    std::fs::copy(fixture("multi.tsx"), &entry).expect("copies the fixture");
    let (server, _) = start(&entry);
    let port = server.port();
    let first = json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "First" }] });
    assert_eq!(get(port, "/api/edits?composition=second").json()["dirty"], false);
    let edited = post_edit(port, "first", &first, r#"{ "label": "Edit the first" }"#);
    assert_eq!(edited.json()["dirty"], true);
    assert_eq!(
        get(port, "/api/edits?composition=second").json()["dirty"],
        true,
        "another composition's reply still reports the first's unsaved layers"
    );
    assert_eq!(post(port, "/api/edits/save", "{}").status, 200);
    assert_eq!(get(port, "/api/edits?composition=second").json()["dirty"], false);
    assert_eq!(post(port, "/api/edits/undo", &json!({ "composition": "first" }).to_string()).status, 200);
    assert_eq!(
        get(port, "/api/edits?composition=first").json()["dirty"],
        true,
        "undoing past the saved document is unsaved work"
    );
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
    assert!(tsx.contains("export function StudioOverlay()") && tsx.contains("from \"supermotion\""));
    let hidden = post(port, "/api/edits/export-tsx", &json!({ "document": { "layers": [{ "id": "l_1", "kind": "badge", "text": "Hi" }, { "id": "l_2", "kind": "text", "visible": false }] } }).to_string());
    assert_eq!(hidden.status, 200);
    let hidden = hidden.json();
    let tsx = hidden["tsx"].as_str().expect("the module");
    assert_eq!(tsx.matches("<Sequence ").count(), 2, "a hidden layer is exported switched off: {tsx}");
    assert!(
        tsx.contains("display: \"none\"") && tsx.contains("function Layer_Text()") && !tsx.contains("Layer_l_2"),
        "{tsx}"
    );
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

fn wait_check(port: u16) -> Value {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let status = get(port, "/api/check/status").json();
        if status["state"] != "running" {
            return status;
        }
        assert!(Instant::now() < deadline, "the check did not end within two minutes: {status}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn finding_nodes(status: &Value) -> Vec<(&str, Value)> {
    status["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .map(|finding| (finding["code"].as_str().expect("a code"), finding["node"].clone()))
        .collect()
}

#[test]
fn a_check_reports_studio_layers_by_name() {
    let dir = scratch("check-studio");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let run = |safe_area: bool| {
        let started = post(
            port,
            "/api/check",
            &json!({ "composition": COMPOSITION, "safeArea": safe_area, "captionZone": 20 }).to_string(),
        );
        assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
        let status = wait_check(port);
        assert_eq!(status["state"], "done", "{status}");
        status
    };
    let plain = run(true);
    assert!(
        !finding_nodes(&plain).iter().any(|(code, node)| *code == "MOTION_W014" || node == "Lower third"),
        "the composition alone has nothing in the caption zone and no Lower third: {plain}"
    );

    let badge = json!({ "layers": [
        { "id": "l_lower3rd", "kind": "badge", "name": "Lower third", "text": "Hello", "x": 16, "y": 150 }
    ] });
    assert_eq!(post_edit(port, COMPOSITION, &badge, "{}").status, 200);
    let edited = run(true);
    let findings = finding_nodes(&edited);
    for code in ["MOTION_W014", "MOTION_W013"] {
        assert!(findings.contains(&(code, json!("Lower third"))), "{code} names the badge layer: {edited}");
    }
    let finding = edited["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|finding| finding["code"].as_str() == Some("MOTION_W014"))
        .expect("the caption-zone finding");
    assert_eq!(&finding["frames"], &json!({ "start": 0, "end": 11 }), "the badge spans the composition");
    let region = &finding["region"];
    assert_eq!(
        region,
        &json!({ "x": 32, "y": 166, "width": 328, "height": 24 }),
        "the region is the badge's text in composition pixels: {finding}"
    );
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
    let limit = 2 * 1024 * 1024;
    let oversized = raw(
        port,
        &format!(
            "POST /api/edits HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            limit + 1
        ),
    );
    assert_eq!(oversized.status, 400, "the cap is read from the head before the body");
    let message = oversized.json()["error"]["message"].clone();
    assert!(message.as_str().expect("a message").contains(&format!("larger than {limit}")), "{message}");
    let props_cap = raw(
        port,
        &format!(
            "POST /api/props HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            limit
        ),
    );
    assert_eq!(props_cap.status, 400, "props keep their own cap");
    let expected = post_with(port, &host, "/api/edits", "", &[json, ("Expect", "100-continue")]);
    assert_eq!(expected.status, 400);
    assert_eq!(expected.json()["error"]["message"], "send a Content-Length body without Expect or Transfer-Encoding");
    let long_key = post_edit(port, COMPOSITION, &edit_document(), &json!({ "coalesce": "k".repeat(81) }).to_string());
    assert_eq!(long_key.status, 400, "a coalesce key is at most 80 characters");
    assert_eq!(get(port, "/api/edits").json()["version"], 0, "nothing was applied");
    assert_eq!(get(port, "/api/check/status").json()["state"], "idle");
    let long_key = post_edit(port, COMPOSITION, &edit_document(), &json!({ "coalesce": "k".repeat(80) }).to_string());
    assert_eq!(long_key.status, 200, "an 80-character key is accepted");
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
fn the_edits_query_selects_a_composition_and_the_history_is_per_composition() {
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
    let second = json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Second" }] });
    let first = json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "First" }] });
    let edit = |composition: &str, document: &Value, label: &str| {
        let reply = post_edit(port, composition, document, &json!({ "label": label }).to_string());
        assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
        reply.json()
    };
    let edited = edit(&ids[1], &second, "Edit the second");
    assert_eq!(edited["composition"], ids[1]);
    let state = get(port, &format!("/api/edits?composition={}", ids[1])).json();
    assert_eq!(state["composition"], ids[1]);
    assert_eq!(state["document"]["layers"][0]["text"], "Second");
    assert_eq!(state["history"]["undo"], 1);
    assert_eq!(state["history"]["label"], "Edit the second");
    let first_state = get(port, &format!("/api/edits?composition={}", ids[0])).json();
    assert_eq!(first_state["composition"], ids[0]);
    assert_eq!(first_state["document"], json!({ "layers": [] }), "the first composition has no layers");
    assert_eq!(first_state["history"]["undo"], 0, "the history is kept per composition");
    assert_eq!(
        get(port, &format!("/api/edits?composition={}", ids[1])).body,
        state.to_string().as_bytes(),
        "a repeated read is stable"
    );
    let unknown = get(port, "/api/edits?composition=nope");
    assert_eq!(unknown.status, 404);
    assert_eq!(unknown.json()["error"]["code"], "ERR_EXACT_NOT_FOUND");

    edit(&ids[0], &first, "Edit the first");
    let moved = json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Second, moved", "x": 40 }] });
    edit(&ids[1], &moved, "Move the second");
    let undone = post(port, "/api/edits/undo", &json!({ "composition": ids[1] }).to_string()).json();
    assert_eq!(undone["composition"], ids[1], "the undo names the composition it walked");
    assert_eq!(undone["document"]["layers"][0]["text"], "Second", "the move on the second is undone");
    assert_eq!(undone["history"]["undo"], 1);
    assert_eq!(undone["history"]["redo"], 1);
    assert_eq!(undone["history"]["redoLabel"], "Move the second");
    assert_eq!(undone["history"]["entries"], json!([{ "label": "Edit the second", "composition": ids[1] }]));
    assert_eq!(undone["history"]["redoEntries"], json!([{ "label": "Move the second", "composition": ids[1] }]));
    assert_eq!(
        get(port, &format!("/api/edits?composition={}", ids[0])).json()["history"]["undo"],
        1,
        "the first composition's history is untouched"
    );
    assert_eq!(
        get(port, &format!("/api/edits?composition={}", ids[0])).json()["document"]["layers"][0]["text"],
        "First"
    );
    let redone = post(port, "/api/edits/redo", &json!({ "composition": ids[1] }).to_string()).json();
    assert_eq!(redone["document"]["layers"][0]["x"], 40);
    assert_eq!(redone["history"]["redo"], 0);
    assert_eq!(redone["history"]["redoLabel"], Value::Null);
    assert_eq!(redone["history"]["redoEntries"], json!([]), "a taken redo leaves the list");
    let selected_undo = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(selected_undo["composition"], ids[0], "without a name the server's selection is walked");
    assert_eq!(selected_undo["document"], json!({ "layers": [] }));
    for route in ["/api/edits/undo", "/api/edits/redo"] {
        let missing = post(port, route, &json!({ "composition": "nope" }).to_string());
        assert_eq!(missing.status, 404, "{route} names an unknown composition");
        let typed = post(port, route, r#"{"composition": 3}"#);
        assert_eq!(typed.status, 400, "{route} takes a string");
        assert_eq!(post(port, route, "[1]").status, 400, "{route} takes an object");
        assert_eq!(post(port, route, r#"{"extra": 1}"#).status, 400, "{route} refuses other fields");
    }
    assert_eq!(get(port, &format!("/api/edits?composition={}", ids[0])).json()["history"]["undo"], 0);

    let exported = post(port, "/api/edits/export-tsx", &json!({ "composition": ids[1] }).to_string()).json();
    let tsx = exported["tsx"].as_str().expect("the module");
    assert!(
        tsx.contains("{\"Second, moved\"}") && !tsx.contains("First"),
        "the export names the composition it was asked for: {tsx}"
    );
    let selected_export = post(port, "/api/edits/export-tsx", "{}").json();
    assert!(
        selected_export["tsx"].as_str().expect("the module").contains("return null;"),
        "the server's selection has no layers"
    );
    let missing = post(port, "/api/edits/export-tsx", &json!({ "composition": "nope" }).to_string());
    assert_eq!(missing.status, 404);
    let named_document = post(
        port,
        "/api/edits/export-tsx",
        &json!({ "composition": ids[0], "document": { "layers": [{ "id": "l_1", "kind": "text", "text": "Draft" }] } })
            .to_string(),
    );
    assert_eq!(named_document.status, 200);
    assert!(named_document.json()["tsx"].as_str().expect("the module").contains("Draft"));
    server.shutdown();
}

#[test]
fn the_history_lists_the_redo_stack_oldest_first_with_the_next_redo_last() {
    let dir = scratch("edits-redo-entries");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let layer = |text: &str| json!({ "layers": [{ "id": "l_1", "kind": "text", "text": text }] });
    for text in ["One", "Two", "Three"] {
        let reply = post_edit(port, COMPOSITION, &layer(text), &json!({ "label": format!("Edit {text}") }).to_string());
        assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    }
    let state = get(port, "/api/edits").json();
    assert_eq!(state["history"]["entries"].as_array().expect("entries").len(), 3);
    assert_eq!(state["history"]["redoEntries"], json!([]), "nothing to redo, nothing listed");
    for _ in 0..2 {
        assert_eq!(post(port, "/api/edits/undo", "{}").status, 200);
    }
    let history = get(port, "/api/edits").json()["history"].clone();
    let entries = history["entries"].as_array().expect("entries");
    let redo = history["redoEntries"].as_array().expect("the redo stack is listed");
    assert_eq!(entries.len(), 1, "one undo step is left: {history}");
    assert_eq!(redo.len(), 2, "two redos are listed: {history}");
    assert_eq!((history["undo"].clone(), history["redo"].clone()), (json!(1), json!(2)));
    assert_eq!(redo[1]["label"], history["redoLabel"], "the last listed redo is the next one");
    assert_eq!(redo[1]["label"], "Edit Two");
    assert_eq!(redo[0]["label"], "Edit Three", "the stack is listed oldest first");
    assert_eq!(redo[1]["composition"], COMPOSITION);
    let redone = post(port, "/api/edits/redo", "{}").json();
    assert_eq!(redone["document"]["layers"][0]["text"], "Two");
    assert_eq!(redone["history"]["redoEntries"], json!([{ "label": "Edit Three", "composition": COMPOSITION }]));
    server.shutdown();
}

fn pixel(width: u32, pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    pixels[at..at + 4].try_into().expect("four bytes")
}

fn tiny_png() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 4, 4);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut pixels = Vec::new();
    for index in 0..16 {
        pixels.extend_from_slice(&if index % 4 < 2 { [255, 0, 255, 255] } else { [0, 255, 0, 255] });
    }
    encoder.write_header().expect("a PNG header").write_image_data(&pixels).expect("PNG pixels");
    out
}

fn wait_render(port: u16) -> Value {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let status = get(port, "/api/render/status").json();
        if status["state"] != "running" {
            return status;
        }
        assert!(Instant::now() < deadline, "the render did not end within two minutes: {status}");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_render_size_in_pixels_sets_the_scale_at_full_precision() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("render-size");
    let entry = dir.path().join("video.tsx");
    let source = std::fs::read_to_string(fixture("render/animated.tsx")).expect("the fixture");
    std::fs::write(&entry, source.replace("width={320} height={180}", "width={1920} height={1080}"))
        .expect("writes the composition");
    let (server, _) = start(&entry);
    let port = server.port();
    let ask = |fields: Value| {
        let mut body = json!({ "composition": COMPOSITION, "output": "out.mp4", "codec": "h264", "frames": { "first": 0, "last": 3 } });
        for (key, value) in fields.as_object().expect("fields") {
            body[key] = value.clone();
        }
        let reply = post(port, "/api/render", &body.to_string());
        (reply.status, reply.json(), String::from_utf8_lossy(&reply.body).into_owned())
    };
    for (fields, expected) in [
        (json!({ "width": 1280 }), "width and height"),
        (json!({ "width": 1280, "height": 720, "scale": 0.5 }), "scale"),
        (json!({ "width": 1281, "height": 720 }), "even"),
        (json!({ "width": 1280, "height": 8 }), "16 to 7680"),
        (json!({ "width": 12800, "height": 7200 }), "16 to 7680"),
        (json!({ "width": 1280, "height": 722 }), "proportions"),
    ] {
        let (status, reply, body) = ask(fields.clone());
        assert_eq!(status, 400, "{fields}: {body}");
        let message = reply["error"]["message"].as_str().expect("a message");
        assert!(message.contains(expected), "{fields}: {message}");
    }
    assert_eq!(get(port, "/api/render/status").json()["state"], "idle", "nothing started");

    let (status, started, body) = ask(json!({ "width": 1280, "height": 720 }));
    assert_eq!(status, 202, "{body}");
    assert_eq!(started["scale"], json!(1280.0f32 / 1920.0), "the scale is not rounded: {started}");
    let status = wait_render(port);
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(status["scale"], json!(1280.0f32 / 1920.0), "{status}");
    let info = nsh_media::probe(dir.path().join("out.mp4")).expect("probes the rendered file");
    assert_eq!((info.width, info.height), (1280, 720), "{}x{}", info.width, info.height);
    assert_eq!(info.frames, 4);
    server.shutdown();
}

#[cfg(unix)]
#[test]
fn an_image_layer_is_confined_to_the_project_and_paints() {
    let dir = scratch("edits-image");
    let entry = entry_in(dir.path());
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).expect("the assets directory");
    std::fs::write(assets.join("logo.png"), tiny_png()).expect("the logo");
    std::fs::write(assets.join("notes.txt"), b"not an image").expect("a text file");
    let outside = tempfile::tempdir().expect("another temp dir");
    std::fs::write(outside.path().join("secret.png"), tiny_png()).expect("a secret");
    std::os::unix::fs::symlink(outside.path().join("secret.png"), assets.join("link.png")).expect("a link outside");
    std::os::unix::fs::symlink(assets.join("logo.png"), assets.join("inside.png")).expect("a link inside");
    let (server, version) = start(&entry);
    let port = server.port();
    let url = format!("/frame/{version}/{COMPOSITION}/5.png?scale=1");
    let base = decode_png(&get(port, &url).body);
    let logo = |src: &str| json!({ "layers": [{ "id": "l_1", "kind": "image", "src": src, "x": 10, "y": 10, "width": 40, "height": 20 }] });
    for src in [
        "../logo.png",
        "/etc/logo.png",
        "assets/logo.png/",
        "assets/../../logo.png",
        "https://evil.example/logo.png",
        "assets/notes.txt",
    ] {
        let reply = post_edit(port, COMPOSITION, &logo(src), "{}");
        assert_eq!(reply.status, 400, "{src}: {}", String::from_utf8_lossy(&reply.body));
        let message = reply.json()["error"]["message"].as_str().expect("a message").to_owned();
        assert!(message.contains("layers[0].src must be a project-relative POSIX path"), "{src}: {message}");
    }
    for src in ["assets/missing.png", "assets/link.png"] {
        let reply = post_edit(port, COMPOSITION, &logo(src), "{}");
        assert_eq!(reply.status, 400, "{src}: {}", String::from_utf8_lossy(&reply.body));
        let message = reply.json()["error"]["message"].as_str().expect("a message").to_owned();
        assert!(message.contains("layers[0].src names no image in the project"), "{src}: {message}");
        assert!(message.contains(src), "{src}: {message}");
    }
    assert_eq!(get(port, "/api/edits").json()["version"], 0, "refused images change nothing");
    let inside = post_edit(port, COMPOSITION, &logo("assets/inside.png"), "{}");
    assert_eq!(
        inside.status,
        200,
        "a link that stays inside the project is read: {}",
        String::from_utf8_lossy(&inside.body)
    );
    let added = post_edit(port, COMPOSITION, &logo("assets/logo.png"), r#"{ "label": "Add logo" }"#);
    assert_eq!(added.status, 200, "{}", String::from_utf8_lossy(&added.body));
    let frame = get(port, &url);
    assert_eq!(frame.status, 200, "{}", String::from_utf8_lossy(&frame.body));
    let frame = decode_png(&frame.body);
    assert_eq!(pixel(320, &frame.2, 15, 12), [255, 0, 255, 255], "the logo's magenta stripe is painted");
    assert_ne!(frame, base, "the image paints over the composition");
    let document = added.json()["document"].clone();
    assert_eq!(frame, studio_still(&entry, &document, 5), "the preview is the render's picture with the image");
    let saved = post(port, "/api/edits/save", "{}");
    assert_eq!(saved.status, 200);
    server.shutdown();

    let (server, loaded) = start(&entry);
    let port = server.port();
    let state = get(port, "/api/edits").json();
    assert_eq!(state["document"], document, "the image layer is loaded from the sidecar");
    assert!(state["studioError"].is_null(), "{state}");
    assert_eq!(decode_png(&get(port, &format!("/frame/{loaded}/{COMPOSITION}/5.png?scale=1")).body), frame);
    server.shutdown();

    std::fs::remove_file(assets.join("logo.png")).expect("the logo goes away");
    let (server, _) = start(&entry);
    let state = get(server.port(), "/api/edits").json();
    assert_eq!(state["document"], json!({ "layers": [] }), "a sidecar with a missing image loads nothing: {state}");
    let error = state["studioError"].as_str().expect("an error");
    assert!(error.contains("layers[0].src") && error.contains("assets/logo.png"), "{error}");
    assert!(state["saved"].is_null());
    server.shutdown();
}

#[test]
fn an_image_file_that_vanishes_hides_its_layer_in_the_preview_and_is_reported() {
    let dir = scratch("edits-vanished-image");
    let entry = entry_in(dir.path());
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).expect("the assets directory");
    let png = tiny_png();
    std::fs::write(assets.join("logo.png"), &png).expect("the logo");
    let (server, version) = start(&entry);
    let port = server.port();
    let url =
        |version: u64, frame: u32, query: &str| format!("/frame/{version}/{COMPOSITION}/{frame}.png?scale=1{query}");
    let frame = |version: u64, frame: u32, query: &str| {
        let reply = get(port, &url(version, frame, query));
        assert_eq!(reply.status, 200, "frame {frame}{query}: {}", String::from_utf8_lossy(&reply.body));
        decode_png(&reply.body)
    };
    let rebuilt = |before: u64| {
        wait_for(port, |state| state["version"].as_u64().is_some_and(|version| version != before))["version"]
            .as_u64()
            .expect("a version")
    };
    let logo = json!({ "layers": [
        { "id": "l_1", "kind": "image", "src": "assets/logo.png", "x": 10, "y": 10, "width": 40, "height": 20 },
        { "id": "l_2", "kind": "shape", "shape": "rect", "x": 100, "y": 100, "width": 40, "height": 40, "fill": "#ff8800" }
    ] });
    assert_eq!(post_edit(port, COMPOSITION, &logo, r#"{ "label": "Add logo" }"#).status, 200);
    assert_eq!(pixel(320, &frame(version, 5, "").2, 15, 12), [255, 0, 255, 255], "the logo is painted");

    std::fs::remove_file(assets.join("logo.png")).expect("the logo goes away");
    let version = rebuilt(version);
    let state = get(port, "/api/edits").json();
    let error = state["studioError"].as_str().expect("the missing file is reported");
    assert!(error.contains("layers[0].src names no image in the project: assets/logo.png"), "{error}");
    for frame_number in [5, 6] {
        assert_eq!(
            frame(version, frame_number, ""),
            frame(version, frame_number, "&hide=l_1"),
            "frame {frame_number} paints as if the logo were hidden"
        );
    }
    let without = frame(version, 6, "");
    assert_ne!(pixel(320, &without.2, 15, 12), [255, 0, 255, 255], "nothing is painted where the logo was");
    assert_eq!(pixel(320, &without.2, 120, 120), [255, 136, 0, 255], "the other layers still paint");
    assert_eq!(post(port, "/api/check", &json!({ "composition": COMPOSITION }).to_string()).status, 202);
    let check = wait_check(port);
    assert_eq!(check["state"], "failed", "a check still fails loudly: {check}");
    assert!(check["error"].as_str().unwrap_or("").contains("layers[0].src names no image in the project"), "{check}");

    std::fs::write(assets.join("logo.png"), &png).expect("the logo is back");
    let version = rebuilt(version);
    let state = get(port, "/api/edits").json();
    assert!(state["studioError"].is_null(), "the error clears when the file is back: {state}");
    assert_eq!(pixel(320, &frame(version, 7, "").2, 15, 12), [255, 0, 255, 255], "the image paints again");
    server.shutdown();
}

#[test]
fn a_null_fill_clears_the_shape_and_reads_back_as_null() {
    let dir = scratch("edits-null-fill");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    let url = format!("/frame/{version}/{COMPOSITION}/5.png?scale=1");
    let base = decode_png(&get(port, &url).body);
    let centre = |pixels: &[u8]| pixel(320, pixels, 250, 130);
    assert_eq!(centre(&base.2), [16, 24, 32, 255], "the card's spot is the composition's background");
    let card = |fill: Option<&str>, stroke: Option<&str>| {
        let mut layer = json!({ "id": "l_1", "kind": "shape", "name": "Card", "shape": "rect", "x": 200, "y": 100, "width": 100, "height": 60, "radius": null, "fill": fill });
        if let Some(stroke) = stroke {
            layer["stroke"] = json!(stroke);
            layer["strokeWidth"] = json!(3);
        }
        json!({ "layers": [layer] })
    };
    let painted = post_edit(port, COMPOSITION, &card(Some("#ff0000"), None), r#"{ "label": "Paint the card" }"#);
    assert_eq!(painted.status, 200, "{}", String::from_utf8_lossy(&painted.body));
    let layer = &painted.json()["document"]["layers"][0];
    assert_eq!(
        (layer["fill"].clone(), layer["radius"].clone(), layer["stroke"].clone()),
        (json!("#ff0000"), json!(0), Value::Null)
    );
    let red = decode_png(&get(port, &url).body);
    assert_eq!(centre(&red.2), [255, 0, 0, 255], "the card is painted");
    let cleared = post_edit(port, COMPOSITION, &card(None, None), r#"{ "label": "Clear the fill" }"#);
    assert_eq!(cleared.status, 200, "{}", String::from_utf8_lossy(&cleared.body));
    let layer = &cleared.json()["document"]["layers"][0];
    assert_eq!(layer["fill"], Value::Null, "a null fill reads back as null, not the default colour: {layer}");
    assert_eq!(layer["radius"], 0, "a null radius is no radius");
    assert_eq!(layer["stroke"], Value::Null, "a null stroke reads back as null");
    let frame = decode_png(&get(port, &url).body);
    assert_eq!(centre(&frame.2), centre(&base.2), "the cleared card leaves the composition's pixel, not #86aaff");
    assert_eq!(frame, base, "a rect with no fill, stroke or shadow paints nothing");
    let outlined = post_edit(port, COMPOSITION, &card(None, Some("#00ff00")), r#"{ "label": "Outline the card" }"#);
    assert_eq!(outlined.status, 200, "{}", String::from_utf8_lossy(&outlined.body));
    assert_eq!(outlined.json()["document"]["layers"][0]["fill"], Value::Null);
    let outlined_frame = decode_png(&get(port, &url).body);
    assert_eq!(centre(&outlined_frame.2), centre(&base.2), "the outlined card's centre is the composition");
    assert_eq!(pixel(320, &outlined_frame.2, 201, 130), [0, 255, 0, 255], "its 3 px stroke is painted");
    assert_eq!(
        outlined_frame,
        studio_still(&entry, &outlined.json()["document"], 5),
        "the preview is the render's picture with the stroke-only card"
    );
    let badge = post_edit(
        port,
        COMPOSITION,
        &json!({ "layers": [{ "id": "l_2", "kind": "badge", "text": "NEW", "x": 40, "y": 130, "fill": null, "padding": null, "stroke": "#00ff00", "strokeWidth": 3 }] }),
        r#"{ "label": "Outline the badge" }"#,
    );
    let layer = &badge.json()["document"]["layers"][0];
    assert_eq!(
        (layer["fill"].clone(), layer["padding"].clone()),
        (Value::Null, json!(0)),
        "a badge loses its plate: {layer}"
    );
    let frame = decode_png(&get(port, &url).body);
    assert_eq!(pixel(320, &frame.2, 41, 150), [0, 255, 0, 255], "the badge's stroke is painted");
    assert_eq!(
        frame,
        studio_still(&entry, &badge.json()["document"], 5),
        "the stroke-only badge is the render's picture"
    );
    let undone = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(undone["document"]["layers"][0]["fill"], Value::Null, "undo restores the cleared fill, not the default");
    assert_eq!(decode_png(&get(port, &url).body), outlined_frame, "the undone frame is the stroke-only card again");
    server.shutdown();
}

#[test]
fn markers_ride_the_edits_the_history_and_the_sidecar() {
    let dir = scratch("edits-markers");
    let entry = entry_in(dir.path());
    let (server, _) = start(&entry);
    let port = server.port();
    let markers = json!([{ "frame": 5, "label": "Intro" }, { "frame": 40, "label": "Outro" }]);
    let with_markers = json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Hi" }], "markers": [{ "frame": 40, "label": "Outro" }, { "frame": 5, "label": "Intro" }] });
    let edited = post_edit(port, COMPOSITION, &with_markers, r#"{ "label": "Add marker" }"#);
    assert_eq!(edited.status, 200, "{}", String::from_utf8_lossy(&edited.body));
    assert_eq!(edited.json()["document"]["markers"], markers, "markers are sorted by frame");
    let only_markers = post_edit(
        port,
        COMPOSITION,
        &json!({ "layers": [], "markers": [{ "frame": 3 }] }),
        r#"{ "label": "Add marker" }"#,
    );
    assert_eq!(only_markers.json()["version"], 2, "markers alone make a document");
    assert_eq!(only_markers.json()["document"], json!({ "layers": [], "markers": [{ "frame": 3, "label": "" }] }));
    assert_eq!(only_markers.json()["history"]["label"], "Add marker");
    let same = post_edit(port, COMPOSITION, &json!({ "layers": [], "markers": [{ "frame": 3, "label": "" }] }), "{}");
    assert_eq!(same.json()["version"], 2, "the same markers change nothing");
    for (document, field) in [
        (
            json!({ "layers": [], "markers": [{ "frame": 1 }, { "frame": 1 }] }),
            "markers[1] is on the frame of document.markers[0]",
        ),
        (json!({ "layers": [], "markers": [{ "frame": 1, "label": "bad\u{1}" }] }), "markers[0].label"),
        (json!({ "layers": [], "markers": [{ "frame": 1, "colour": "#fff" }] }), "markers[0].colour"),
        (json!({ "layers": [], "markers": "none" }), "document.markers"),
    ] {
        let reply = post_edit(port, COMPOSITION, &document, "{}");
        assert_eq!(reply.status, 400, "{document}");
        let message = reply.json()["error"]["message"].as_str().expect("a message").to_owned();
        assert!(message.contains(field), "{message} does not name {field}");
    }
    let undone = post(port, "/api/edits/undo", "{}").json();
    assert_eq!(undone["document"]["markers"], markers, "undo restores the markers");
    let removed = post_edit(
        port,
        COMPOSITION,
        &json!({ "layers": [{ "id": "l_1", "kind": "text", "text": "Hi" }], "markers": [] }),
        r#"{ "label": "Delete marker" }"#,
    );
    assert!(
        removed.json()["document"].get("markers").is_none(),
        "no markers, no field: {}",
        removed.json()["document"]
    );
    assert_eq!(removed.json()["document"]["layers"].as_array().expect("layers").len(), 1);
    let saved = post(port, "/api/edits/save", "{}");
    assert_eq!(saved.status, 200);
    let sidecar: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("video.studio.json")).expect("the sidecar"))
            .expect("JSON");
    assert!(sidecar["compositions"][COMPOSITION].get("markers").is_none(), "{sidecar}");
    let saved = post_edit(port, COMPOSITION, &with_markers, "{}");
    assert_eq!(saved.json()["version"], 5);
    assert_eq!(post(port, "/api/edits/save", "{}").status, 200);
    server.shutdown();
    let (server, _) = start(&entry);
    let state = get(server.port(), "/api/edits").json();
    assert_eq!(state["document"]["markers"], markers, "the markers are loaded from the sidecar");
    assert!(state["studioError"].is_null(), "{state}");
    server.shutdown();
}

#[test]
fn the_document_limits_are_enforced_on_the_route() {
    let dir = scratch("edits-limits");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let many: Vec<Value> = (0..1024).map(|index| json!({ "id": format!("l_{index}"), "kind": "shape" })).collect();
    let accepted = post_edit(port, COMPOSITION, &json!({ "layers": many }), "{}");
    assert_eq!(accepted.status, 200, "{}", String::from_utf8_lossy(&accepted.body));
    assert_eq!(accepted.json()["document"]["layers"].as_array().expect("layers").len(), 1024);
    let too_many: Vec<Value> = (0..1025).map(|index| json!({ "id": format!("l_{index}"), "kind": "shape" })).collect();
    let refused = post_edit(port, COMPOSITION, &json!({ "layers": too_many }), "{}");
    assert_eq!(refused.status, 400);
    assert!(refused.json()["error"]["message"].as_str().expect("a message").contains("more than 1024 layers"));
    let at_bounds = post_edit(
        port,
        COMPOSITION,
        &json!({ "layers": [
        { "id": "l_1", "kind": "badge", "text": "", "strokeWidth": 200, "padding": 400, "fontSize": 2000, "shadow": { "color": "#000000", "blur": 200 }, "x": -100000, "y": 100000, "rotation": -36000, "scale": 100, "fontFamily": "Comic Sans", "duration": 10_000_000 },
        { "id": "l_2", "kind": "shape", "shape": "star", "starPoints": 24, "starInner": 0.05 },
        { "id": "l_3", "kind": "shape", "shape": "arrow", "headLength": 120, "headAngle": 80 },
        { "id": "l_4", "kind": "text", "text": "a".repeat(4000), "blur": 100, "blend": "plus-lighter", "keyframes": { "x": [{ "frame": 29, "value": 1 }] } }
    ] }),
        "{}",
    );
    assert_eq!(at_bounds.status, 200, "{}", String::from_utf8_lossy(&at_bounds.body));
    for (layer, field) in [
        (json!({ "id": "l_1", "kind": "text", "x": 100_001 }), "layers[0].x"),
        (json!({ "id": "l_1", "kind": "text", "y": -100_001 }), "layers[0].y"),
        (json!({ "id": "l_1", "kind": "text", "rotation": 36_001 }), "layers[0].rotation"),
        (json!({ "id": "l_1", "kind": "text", "scale": 0.001 }), "layers[0].scale"),
        (json!({ "id": "l_1", "kind": "text", "duration": 10_000_001 }), "layers[0].duration"),
        (json!({ "id": "l_1", "kind": "text", "fontFamily": "bad\nfamily" }), "layers[0].fontFamily"),
        (json!({ "id": "l_1", "kind": "text", "fontSize": 2001 }), "layers[0].fontSize"),
        (json!({ "id": "l_1", "kind": "text", "maxWidth": 0 }), "layers[0].maxWidth"),
        (json!({ "id": "l_1", "kind": "text", "fontStyle": "oblique" }), "layers[0].fontStyle"),
        (json!({ "id": "l_1", "kind": "text", "textTransform": "title" }), "layers[0].textTransform"),
        (json!({ "id": "l_1", "kind": "text", "textDecoration": "blink" }), "layers[0].textDecoration"),
        (json!({ "id": "l_1", "kind": "text", "text": "a".repeat(4001) }), "layers[0].text"),
        (
            json!({ "id": "l_1", "kind": "text", "duration": 5, "keyframes": { "x": [{ "frame": 0, "value": 0 }, { "frame": 5, "value": 1 }] } }),
            "layers[0].keyframes.x[1].frame is beyond the layer's duration",
        ),
        (
            json!({ "id": "l_1", "kind": "text", "keyframes": { "x": [{ "frame": 0, "value": 0, "easing": "snap" }] } }),
            "layers[0].keyframes.x[0].easing",
        ),
        (
            json!({ "id": "l_1", "kind": "text", "transitionIn": { "kind": "slideDiagonal" } }),
            "layers[0].transitionIn.kind",
        ),
        (json!({ "id": "l_1", "kind": "shape", "strokeWidth": 201 }), "layers[0].strokeWidth"),
        (json!({ "id": "l_1", "kind": "badge", "padding": 401 }), "layers[0].padding"),
        (
            json!({ "id": "l_1", "kind": "shape", "shadow": { "color": "#000000", "blur": 201 } }),
            "layers[0].shadow.blur",
        ),
        (json!({ "id": "l_1", "kind": "shape", "blend": "divide" }), "layers[0].blend"),
        (json!({ "id": "l_1", "kind": "shape", "blur": 101 }), "layers[0].blur"),
        (json!({ "id": "l_1", "kind": "shape", "backdropBlur": 101 }), "layers[0].backdropBlur"),
        (json!({ "id": "l_1", "kind": "shape", "starPoints": 25 }), "layers[0].starPoints"),
        (json!({ "id": "l_1", "kind": "shape", "starInner": 0.96 }), "layers[0].starInner"),
        (json!({ "id": "l_1", "kind": "shape", "headLength": 121 }), "layers[0].headLength"),
        (json!({ "id": "l_1", "kind": "shape", "headAngle": 4 }), "layers[0].headAngle"),
        (
            json!({ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff0000" }] } }),
            "layers[0].fill.stops",
        ),
        (
            json!({ "id": "l_1", "kind": "shape", "fill": { "angle": 90, "stops": [{ "at": 0.1, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] } }),
            "layers[0].fill.stops",
        ),
        (
            json!({ "id": "l_1", "kind": "shape", "shape": "ellipse", "fill": { "angle": 90, "stops": [{ "at": 0, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] } }),
            "layers[0].fill gradients are for rect and badge",
        ),
        (json!({ "id": "l_1", "kind": "image", "src": "../x.png" }), "layers[0].src"),
        (json!({ "id": "l_1", "kind": "image", "src": "assets/x.png", "fit": "stretch" }), "layers[0].fit"),
    ] {
        let reply = post_edit(port, COMPOSITION, &json!({ "layers": [layer] }), "{}");
        assert_eq!(reply.status, 400, "{layer}");
        let message = reply.json()["error"]["message"].as_str().expect("a message").to_owned();
        assert!(message.contains(field), "{layer}: {message} does not name {field}");
    }
    let new_enums = post_edit(
        port,
        COMPOSITION,
        &json!({ "layers": [
        { "id": "l_1", "kind": "shape", "shape": "rect", "fill": { "angle": 0, "stops": [{ "at": 0, "color": "#ff0000" }, { "at": 1, "color": "#0000ff" }] }, "blend": "multiply", "backdropBlur": 4,
          "keyframes": { "x": [{ "frame": 0, "value": 0, "easing": "easeIn" }, { "frame": 10, "value": 100, "easing": "easeIn" }] },
          "transitionIn": { "kind": "slideDown", "duration": 6, "easing": "easeIn" }, "transitionOut": { "kind": "slideRight", "duration": 6 } }
    ] }),
        "{}",
    );
    assert_eq!(new_enums.status, 200, "{}", String::from_utf8_lossy(&new_enums.body));
    let stored = new_enums.json()["document"]["layers"][0].clone();
    assert_eq!(stored["keyframes"]["x"][1]["easing"], "easeIn");
    assert_eq!(stored["transitionIn"]["kind"], "slideDown");
    assert_eq!(stored["transitionOut"]["kind"], "slideRight");
    assert_eq!(stored["blend"], "multiply");
    assert_eq!(stored["fill"]["stops"][1]["color"], "#0000ff");
    server.shutdown();
}

#[test]
fn the_state_lists_fonts_and_the_edits_reply_measures_and_reports_orphans() {
    let dir = scratch("edits-reply");
    let entry = entry_in(dir.path());
    let sidecar = json!({ "format": 1, "compositions": { "gone": { "layers": [{ "id": "l_g", "kind": "text", "text": "Old" }] } } });
    std::fs::write(dir.path().join("video.studio.json"), sidecar.to_string()).expect("writes the sidecar");
    let (server, version) = start(&entry);
    let port = server.port();
    let state = get(port, "/api/state").json();
    assert_eq!(
        state["fonts"],
        json!(["Inter", "JetBrains Mono", "Newsreader", "Oswald", "Space Grotesk"]),
        "{}",
        state
    );
    let edits = get(port, "/api/edits").json();
    assert_eq!(edits["orphaned"], json!(["gone"]), "a sidecar composition without a composition is orphaned: {edits}");
    assert_eq!(edits["measured"], json!({}));
    let document = json!({ "layers": [
        { "id": "l_s", "kind": "shape", "shape": "rect" },
        { "id": "l_t", "kind": "text", "text": "First\nSecond", "width": 300, "fontSize": 40 },
        { "id": "l_b", "kind": "badge", "text": "NEW", "x": 16, "y": 100, "padding": 20 }
    ] });
    let edited = post_edit(port, COMPOSITION, &document, "{}");
    let measured = edited.json()["measured"].clone();
    let badge = &measured["l_b"];
    assert!(
        badge["width"].as_f64().is_some_and(|width| width >= 360.0)
            && badge["height"].as_f64().is_some_and(|height| height > 60.0),
        "{measured}"
    );
    assert!(
        measured["l_t"]["height"].as_f64().is_some_and(|height| height > 80.0),
        "two 40 px lines are taller than the 80 pt box: {measured}"
    );
    assert!(measured["l_s"].is_null(), "shapes are not measured: {measured}");
    let still = studio_still(&entry, &edited.json()["document"], 5);
    let bottom = (100.0 + badge["height"].as_f64().expect("a height")).round() as u32;
    let column = 16 + 8 + 2;
    let rows: Vec<u32> = (90..180u32).filter(|y| pixel(320, &still.2, column, *y) == [255, 255, 255, 255]).collect();
    if rows.is_empty() {
        let mut whites = Vec::new();
        for y in 0..180u32 {
            for x in 0..320u32 {
                if pixel(320, &still.2, x, y) == [255, 255, 255, 255] {
                    whites.push((x, y));
                }
            }
        }
        panic!("no plate at column {column}; white pixels span {whites:?}");
    }
    assert_eq!(
        (rows.first().copied(), rows.last().copied()),
        (Some(100), Some(bottom - 1)),
        "the measured height is the painted plate's: {rows:?}"
    );
    assert_eq!(get(port, &format!("/api/edits?composition={COMPOSITION}")).json()["measured"], measured);
    let cleared = post_edit(port, COMPOSITION, &json!({ "layers": [] }), "{}");
    assert_eq!(cleared.json()["orphaned"], json!(["gone"]), "the orphan stays stored until it is deleted");
    let kept =
        post_edit(port, "gone", &json!({ "layers": [{ "id": "l_g", "kind": "text", "text": "Still here" }] }), "{}");
    assert_eq!(kept.status, 404, "an unknown composition takes no layers");
    let deleted = post_edit(port, "gone", &json!({ "layers": [] }), r#"{ "label": "Delete unused layers" }"#);
    assert_eq!(deleted.status, 200, "{}", String::from_utf8_lossy(&deleted.body));
    assert_eq!(deleted.json()["orphaned"], json!([]));
    assert_eq!(deleted.json()["composition"], "gone");
    assert_eq!(deleted.json()["document"], json!({ "layers": [] }));
    assert_eq!(get(port, "/api/edits").json()["orphaned"], json!([]));
    let again = post_edit(port, "gone", &json!({ "layers": [] }), "{}");
    assert_eq!(again.status, 200, "an empty document for a composition that never existed changes nothing");
    assert_eq!(again.json()["version"], deleted.json()["version"]);
    let _ = version;
    server.shutdown();
}

#[cfg(unix)]
#[test]
fn the_assets_route_lists_project_images_and_refuses_a_forged_host() {
    let dir = scratch("assets");
    let entry = entry_in(dir.path());
    let png = tiny_png();
    for path in [
        "assets/logo.png",
        "assets/one/two/three/four/five/six.png",
        "assets/one/two/three/four/five/six/seven/too-deep.png",
        "node_modules/x.png",
        ".git/x.png",
        "out/x.png",
        "target/x.png",
        ".supermotion/x.png",
        "assets/.hidden.png",
        "assets/notes.txt",
        "assets/PHOTO.JPG",
    ] {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        std::fs::write(&path, &png).expect("a file");
    }
    std::os::unix::fs::symlink(dir.path().join("assets/logo.png"), dir.path().join("assets/link.png")).expect("a link");
    let (server, _) = start(&entry);
    let port = server.port();
    let reply = get(port, "/api/assets");
    assert_eq!(reply.status, 200, "{}", String::from_utf8_lossy(&reply.body));
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    assert_eq!(
        reply.json(),
        json!({ "images": [
            { "path": "assets/PHOTO.JPG", "bytes": png.len() },
            { "path": "assets/logo.png", "bytes": png.len() },
            { "path": "assets/one/two/three/four/five/six.png", "bytes": png.len() }
        ] }),
        "images only, six levels deep, no links, no skipped directories, sorted by path"
    );
    assert_eq!(request(port, "evil.example", "/api/assets", &[]).status, 403);
    assert_eq!(
        request(port, &format!("127.0.0.1:{port}"), "/api/assets", &[("Sec-Fetch-Site", "cross-site")]).status,
        403
    );
    server.shutdown();
}

#[test]
fn a_render_takes_a_preset_a_quality_and_mute_and_refuses_an_existing_output() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("render-options");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let ask = |fields: Value| {
        let mut body = json!({ "composition": COMPOSITION, "output": "out/clip.mp4", "codec": "h264", "frames": { "first": 0, "last": 1 } });
        for (key, value) in fields.as_object().expect("fields") {
            body[key] = value.clone();
        }
        post(port, "/api/render", &body.to_string())
    };
    for (fields, message) in [
        (json!({ "preset": "turbo" }), "preset must be"),
        (json!({ "preset": 7 }), "preset must be"),
        (json!({ "crf": 52 }), "crf must be a whole number from 0 to 51"),
        (json!({ "crf": -1 }), "crf must be a whole number from 0 to 51"),
        (json!({ "crf": 23.5 }), "crf must be a whole number from 0 to 51"),
        (json!({ "muted": "yes" }), "muted must be true or false"),
        (json!({ "overwrite": 1 }), "overwrite must be true or false"),
    ] {
        let reply = ask(fields.clone());
        assert_eq!(reply.status, 400, "{fields}: {}", String::from_utf8_lossy(&reply.body));
        assert!(reply.json()["error"]["message"].as_str().expect("a message").contains(message), "{fields}");
    }
    assert_eq!(get(port, "/api/render/status").json()["state"], "idle", "nothing started");
    std::fs::create_dir_all(dir.path().join("out")).expect("the output directory");
    std::fs::write(dir.path().join("out/clip.mp4"), b"an old render").expect("an existing output");
    let refused = ask(json!({ "preset": "veryfast", "crf": 23, "muted": true }));
    assert_eq!(refused.status, 409, "{}", String::from_utf8_lossy(&refused.body));
    assert_eq!(refused.json()["error"]["code"], "ERR_EXACT_BUSY", "the code the client matches to offer an overwrite");
    assert_eq!(
        refused.json()["error"]["message"],
        "the output exists; send overwrite: true to replace it",
        "the message says what to do"
    );
    assert_eq!(
        std::fs::read(dir.path().join("out/clip.mp4")).unwrap(),
        b"an old render",
        "a refused render leaves the file alone"
    );
    let started = ask(json!({ "preset": "veryfast", "crf": 23, "muted": true, "overwrite": true }));
    assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
    let echoed = started.json();
    assert_eq!(
        (echoed["preset"].as_str(), echoed["crf"].as_u64(), echoed["muted"].as_bool()),
        (Some("veryfast"), Some(23), Some(true))
    );
    let status = wait_render(port);
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!(
        (status["preset"].as_str(), status["crf"].as_u64(), status["muted"].as_bool()),
        (Some("veryfast"), Some(23), Some(true))
    );
    assert!(std::fs::metadata(dir.path().join("out/clip.mp4")).unwrap().len() > 14, "the output was overwritten");
    let defaults = ask(json!({ "output": "out/plain.mp4" }));
    assert_eq!(defaults.status, 202);
    let status = wait_render(port);
    assert_eq!(
        (status["preset"].clone(), status["crf"].clone(), status["muted"].clone()),
        (Value::Null, Value::Null, json!(false)),
        "the defaults are echoed as absent: {status}"
    );
    assert_eq!(get(port, "/api/render/status").json()["preset"], Value::Null);
    server.shutdown();
}

#[test]
fn a_render_for_a_codec_without_presets_drops_the_preset_and_the_quality() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("render-presets");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let ask = |fields: Value| {
        let mut body = json!({ "composition": COMPOSITION, "output": "out/clip.mov", "codec": "prores4444", "frames": { "first": 0, "last": 1 } });
        for (key, value) in fields.as_object().expect("fields") {
            body[key] = value.clone();
        }
        post(port, "/api/render", &body.to_string())
    };
    assert_eq!(ask(json!({ "preset": "turbo" })).status, 400, "the preset is still checked");
    assert_eq!(ask(json!({ "crf": 52 })).status, 400, "the quality is still checked");
    assert_eq!(get(port, "/api/render/status").json()["state"], "idle", "nothing started");
    let started = ask(json!({ "preset": "veryslow", "crf": 18 }));
    assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
    let echoed = started.json();
    assert_eq!(
        (echoed["preset"].clone(), echoed["crf"].clone()),
        (Value::Null, Value::Null),
        "ProRes takes neither: {echoed}"
    );
    let status = wait_render(port);
    assert_eq!(status["state"], "done", "{status}");
    assert_eq!((status["preset"].clone(), status["crf"].clone()), (Value::Null, Value::Null));
    assert!(std::fs::metadata(dir.path().join("out/clip.mov")).expect("the render").len() > 14);
    server.shutdown();
}

#[test]
fn a_check_can_be_cancelled_frames_can_hide_layers_and_fonts_are_served() {
    let dir = scratch("check-cancel");
    let (server, version) = start(&long_composition(dir.path(), 3000));
    let port = server.port();
    let started = post(port, "/api/check", &json!({ "composition": COMPOSITION, "every": "1" }).to_string());
    assert_eq!(started.status, 202, "{}", String::from_utf8_lossy(&started.body));
    assert_eq!(started.json()["state"], "running");
    let cancelled = post(port, "/api/check/cancel", "{}");
    assert_eq!(cancelled.status, 202, "{}", String::from_utf8_lossy(&cancelled.body));
    assert_eq!(cancelled.json()["state"], "cancelled");
    assert_eq!(get(port, "/api/check/status").json()["state"], "cancelled");
    let again = post(port, "/api/check", &json!({ "every": "10" }).to_string());
    assert_eq!(again.status, 202, "a new check starts after a cancel: {}", String::from_utf8_lossy(&again.body));
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let status = get(port, "/api/check/status").json();
        if status["state"] == "done" {
            assert!(status["error"].is_null(), "{status}");
            break;
        }
        assert_ne!(status["state"], "failed", "{status}");
        assert!(Instant::now() < deadline, "the check did not end within two minutes: {status}");
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        post(port, "/api/check/cancel", "{}").json()["state"],
        "done",
        "cancelling an idle check changes nothing"
    );

    let two = json!({ "layers": [
        { "id": "l_1", "kind": "shape", "shape": "rect", "x": 10, "y": 10, "width": 40, "height": 40, "fill": "#ff00ff" },
        { "id": "l_2", "kind": "shape", "shape": "rect", "x": 200, "y": 100, "width": 40, "height": 40, "fill": "#00ffff" }
    ] });
    assert_eq!(post_edit(port, COMPOSITION, &two, "{}").status, 200);
    let plain = get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1")).body;
    let hidden = get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1&hide=l_1"));
    assert_eq!(hidden.status, 200, "{}", String::from_utf8_lossy(&hidden.body));
    assert_eq!(hidden.header("cache-control"), Some("max-age=3600, immutable"));
    let pixels = decode_png(&hidden.body);
    assert_eq!(pixel(320, &pixels.2, 30, 30), [16, 24, 32, 255], "the hidden layer is absent");
    assert_eq!(pixel(320, &pixels.2, 220, 120), [0, 255, 255, 255], "the other layer is painted");
    assert_eq!(pixel(320, &decode_png(&plain).2, 30, 30), [255, 0, 255, 255], "the unhidden frame paints it");
    assert_eq!(
        get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1")).body,
        plain,
        "the unhidden frame is still cached"
    );
    let one = json!({ "layers": [{ "id": "l_2", "kind": "shape", "shape": "rect", "x": 200, "y": 100, "width": 40, "height": 40, "fill": "#00ffff" }] });
    assert_eq!(post_edit(port, COMPOSITION, &one, "{}").status, 200);
    let only = get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1"));
    assert_eq!(decode_png(&only.body), pixels, "hiding a layer paints exactly what removing it paints");
    assert_eq!(post_edit(port, COMPOSITION, &two, "{}").status, 200);
    assert_eq!(
        decode_png(&get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1&hide=l_1,l_2")).body),
        still(&entry_in(dir.path()), 5, 1.0),
        "every layer hidden is the plain frame"
    );
    for bad in ["l_1,", "bad id", "l_1;l_2", "a,b,c,d,e,f,g,h,i,j,k,l,m,n,o,p,q"] {
        let reply = get(port, &format!("/frame/{version}/{COMPOSITION}/5.png?scale=1&hide={bad}"));
        assert_eq!(reply.status, 400, "hide={bad}: {}", String::from_utf8_lossy(&reply.body));
        assert_eq!(reply.json()["error"]["code"], "ERR_EXACT_BAD_REQUEST");
    }

    let inter = get(port, "/api/fonts/Inter");
    assert_eq!(inter.status, 200);
    assert_eq!(inter.header("content-type"), Some("font/ttf"));
    assert!(
        inter.header("cache-control").is_some_and(|value| value.starts_with("max-age=3600, immutable")),
        "{:?}",
        inter.headers
    );
    assert_eq!(&inter.body[..4], &[0x00, 0x01, 0x00, 0x00], "a TrueType signature");
    assert!(inter.body.len() > 100_000);
    assert_eq!(get(port, "/api/fonts/JetBrains%20Mono").status, 200);
    assert_eq!(get(port, "/api/fonts/Nope").status, 404);
    assert_eq!(get(port, "/api/fonts/").status, 404);
    assert_eq!(request(port, "evil.example", "/api/fonts/Inter", &[]).status, 403);
    assert_eq!(
        request(port, &format!("127.0.0.1:{port}"), "/api/fonts/Inter", &[("Sec-Fetch-Site", "cross-site")]).status,
        403
    );
    server.shutdown();
}

#[test]
fn a_full_connection_cap_is_refused_with_retry_after() {
    let dir = scratch("cap");
    let (server, _) = start(&entry_in(dir.path()));
    let port = server.port();
    let mut held = Vec::new();
    for _ in 0..32 {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
        stream
            .write_all(format!("GET /api/state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n").as_bytes())
            .expect("writes a partial head");
        held.push(stream);
    }
    thread::sleep(Duration::from_millis(400));
    let refused = get(port, "/api/state");
    assert_eq!(refused.status, 503, "{}", String::from_utf8_lossy(&refused.body));
    assert_eq!(refused.json()["error"]["code"], "ERR_EXACT_UNAVAILABLE");
    assert_eq!(refused.header("retry-after"), Some("1"), "the client learns when to come back: {:?}", refused.headers);
    drop(held);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let reply = get(port, "/api/state");
        if reply.status == 200 {
            break;
        }
        assert!(Instant::now() < deadline, "the freed slots were not reused: {}", reply.status);
        thread::sleep(Duration::from_millis(50));
    }
    let origin = format!("http://127.0.0.1:{port}");
    assert_eq!(
        post_with(
            port,
            &format!("127.0.0.1:{port}"),
            "/api/selection",
            "null",
            &[("Content-Type", "application/json"), ("Origin", origin.as_str())]
        )
        .status,
        200
    );
    assert_eq!(
        post_with(
            port,
            &format!("127.0.0.1:{port}"),
            "/api/selection",
            "null",
            &[("Content-Type", "application/json"), ("Origin", "http://127.0.0.1")]
        )
        .status,
        403,
        "an origin without a port means 80, not this port"
    );
    server.shutdown();
}

#[test]
fn nine_own_writes_are_all_remembered_when_the_oldest_goes_away() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("own-writes");
    let entry = entry_in(dir.path());
    let (server, version) = start(&entry);
    let port = server.port();
    let started = Instant::now();
    for index in 0..9 {
        let body = json!({ "composition": COMPOSITION, "output": format!("out/clip-{index}.mp4"), "codec": "h264", "frames": { "first": 0, "last": 0 } });
        let reply = post(port, "/api/render", &body.to_string());
        assert_eq!(reply.status, 202, "{}", String::from_utf8_lossy(&reply.body));
        let status = wait_render(port);
        assert_eq!(status["state"], "done", "{status}");
    }
    assert!(
        started.elapsed() < Duration::from_secs(9),
        "nine one-frame renders took {:?}, too slow to test the window",
        started.elapsed()
    );
    std::fs::remove_file(dir.path().join("out/clip-0.mp4")).expect("the oldest own write goes away");
    thread::sleep(Duration::from_millis(300));
    assert_no_rebuild(port, version, "removing the oldest of nine own writes");
    let edited = post_edit(port, COMPOSITION, &edit_document(), "{}");
    assert_eq!(edited.status, 200);
    assert_eq!(post(port, "/api/edits/save", "{}").status, 200);
    assert_no_rebuild(port, version, "saving the sidecar after nine own writes");
    server.shutdown();
}

#[cfg(unix)]
#[test]
fn ctrl_c_ends_the_exact_preview_with_a_clean_exit() {
    let dir = scratch("ctrl-c");
    let entry = entry_in(dir.path());
    let mut child = Command::new(env!("CARGO_BIN_EXE_supermotion"))
        .args(["preview", "--exact", "--no-open", "--renderer", "auto", "--port", "0"])
        .arg(&entry)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the preview starts");
    let stdout = child.stdout.take().expect("stdout");
    let (announced, ready) = mpsc::channel();
    let address = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(rest) = line.strip_prefix("preview: http://127.0.0.1:") {
                let port = rest.split(' ').next().unwrap_or("").trim_end_matches('/').parse().expect("a port");
                let _ = announced.send(port);
            }
        }
    });
    let stderr = child.stderr.take().expect("stderr");
    let reader = thread::spawn(move || {
        let mut notes = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            notes.push_str(&line);
            notes.push('\n');
        }
        notes
    });
    let port = recv_timeout(&ready, "the preview's address");
    let state = wait_for(port, |state| state["compositions"].as_array().is_some_and(|list| !list.is_empty()));
    assert!(state["error"].is_null(), "{state}");
    assert_eq!(unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) }, 0);
    let output = child.wait_with_output().expect("the preview ends");
    assert!(output.status.success(), "a clean Ctrl-C exits 0: {}", output.status);
    let text = reader.join().expect("the stderr reader ends with the process");
    assert!(address.join().is_ok());
    assert!(text.contains("interrupting"), "the first press is noted: {text}");
    assert!(!text.contains("interrupted"), "no error line after a clean stop: {text}");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the listener is closed");
}

fn recv_timeout<T>(receiver: &mpsc::Receiver<T>, what: &str) -> T {
    receiver
        .recv_timeout(Duration::from_secs(60))
        .unwrap_or_else(|error| panic!("{what} was not announced within a minute: {error}"))
}

struct Preview {
    child: std::process::Child,
    port: u16,
    notes: thread::JoinHandle<String>,
}

fn spawn_preview(entry: &Path, args: &[&str]) -> Preview {
    let mut child = Command::new(env!("CARGO_BIN_EXE_supermotion"))
        .args(["preview", "--exact", "--no-open", "--renderer", "auto", "--port", "0"])
        .args(args)
        .arg(entry)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the preview starts");
    let stdout = child.stdout.take().expect("stdout");
    let (announced, ready) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(rest) = line.strip_prefix("preview: http://127.0.0.1:")
                && let Ok(port) = rest.split(' ').next().unwrap_or("").trim_end_matches('/').parse()
            {
                let _ = announced.send(port);
            }
        }
    });
    let stderr = child.stderr.take().expect("stderr");
    let notes = thread::spawn(move || {
        let mut notes = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            notes.push_str(&line);
            notes.push('\n');
        }
        notes
    });
    let port = recv_timeout(&ready, "the preview's address");
    Preview { child, port, notes }
}

impl Preview {
    fn end(mut self) -> String {
        #[cfg(unix)]
        {
            assert_eq!(unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGINT) }, 0);
            let status = self.child.wait().expect("the preview ends");
            assert!(status.success(), "a clean stop: {status}");
        }
        #[cfg(not(unix))]
        {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.notes.join().expect("the stderr reader ends with the process")
    }
}

const WARNING_ENTRY: &str = r##"import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

console.warn("studio warning one");
console.warn("studio warning two");

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View style={{ position: "absolute", left: frame() * 4, top: 20, width: 24, height: 24, backgroundColor: "#38bdf8" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="animated" width={240} height={120} fps={30} durationInFrames={48} component={Scene} />);
"##;

#[test]
fn a_console_line_is_reported_once_per_build_version() {
    let dir = scratch("console");
    let entry = dir.path().join("video.tsx");
    std::fs::write(&entry, WARNING_ENTRY).expect("writes the entry");
    let preview = spawn_preview(&entry, &[]);
    let port = preview.port;
    let state = wait_for(port, |state| state["compositions"].as_array().is_some_and(|list| !list.is_empty()));
    assert!(state["error"].is_null(), "{state}");
    let version = state["version"].as_u64().expect("a version");
    let (one, two) = ("warning: studio warning one", "warning: studio warning two");
    let console = || -> Vec<String> {
        let state = get(port, "/api/state").json();
        assert_eq!(state["consoleTotal"], json!(2), "two lines, however many engines ran: {state}");
        state["console"].as_array().expect("lines").iter().map(|line| line.as_str().expect("text").to_owned()).collect()
    };
    assert_eq!(console(), vec![one.to_owned(), two.to_owned()], "the build's engine logs the module once");
    let frame = |frame: u32, scale: f32, what: &str| {
        let reply = get(port, &format!("/frame/{version}/{COMPOSITION}/{frame}.jpg?scale={scale}"));
        assert_eq!(reply.status, 200, "{what}: {}", String::from_utf8_lossy(&reply.body));
    };
    for (restarts, what, frame_number, scale) in [(1, "the stage engine", 5, 0.5), (2, "a scale change", 5, 1.0)] {
        frame(frame_number, scale, what);
        assert_eq!(
            console(),
            vec![format!("{one} (x{})", restarts + 1), format!("{two} (x{})", restarts + 1)],
            "{what} restarts an engine: counted, not repeated"
        );
    }
    frame(30, 0.5, "forward");
    frame(2, 0.5, "a backward seek");
    assert_eq!(
        console(),
        vec![format!("{one} (x4)"), format!("{two} (x4)")],
        "the backward seek's engine is counted too"
    );
    let notes = preview.end();
    assert_eq!(notes.matches("studio warning one").count(), 1, "stderr keeps one line per message: {notes}");
}
