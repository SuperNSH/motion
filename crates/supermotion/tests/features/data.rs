use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use nsh_media::ffmpeg_binary;
use serde_json::{Value, json};
use supermotion::{StillJob, render_still};

const ACCENT: [u8; 3] = [56, 189, 248];

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_supermotion")
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data/schema.tsx")
}

fn fixture_arg() -> String {
    fixture().display().to_string()
}

fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("supermotion-test-{name}-")).tempdir().expect("a temp dir")
}

fn have_ffmpeg() -> bool {
    let available = Command::new(ffmpeg_binary()).arg("-version").output().is_ok_and(|output| output.status.success());
    if !available {
        eprintln!("skipping: ffmpeg is not available");
    }
    available
}

fn run(args: &[&str]) -> Output {
    Command::new(binary()).args(args).output().expect("the command runs")
}

fn json_lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{line:?} is not JSON: {error}")))
        .collect()
}

fn decode_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("the PNG"));
    let mut reader = png::Decoder::new(file).read_info().expect("a PNG header");
    let mut buffer = vec![0; reader.output_buffer_size().expect("a buffer size")];
    let info = reader.next_frame(&mut buffer).expect("PNG pixels");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buffer.truncate(info.buffer_size());
    (info.width, info.height, buffer)
}

fn still(props: Option<Value>) -> Result<(u32, u32, Vec<u8>), supermotion::Error> {
    let dir = scratch("schema");
    let out = dir.path().join("still.png");
    let mut job = StillJob::new(fixture(), &out);
    job.props = props;
    render_still(&job)?;
    Ok(decode_png(&out))
}

fn accent_box(width: u32, pixels: &[u8]) -> Option<(u32, u32, u32, u32, usize)> {
    let mut bounds: Option<(u32, u32, u32, u32, usize)> = None;
    for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[..3].iter().zip(ACCENT).all(|(channel, want)| channel.abs_diff(want) <= 2) {
            let x = index as u32 % width;
            let y = index as u32 / width;
            bounds = Some(match bounds {
                None => (x, x, y, y, 1),
                Some((left, right, top, bottom, count)) => {
                    (left.min(x), right.max(x), top.min(y), bottom.max(y), count + 1)
                }
            });
        }
    }
    bounds
}

#[test]
fn schema_defaults_fill_the_fields_a_scene_reads() {
    let (width, _, pixels) = still(Some(json!({ "size": 60 }))).expect("the composition renders");
    let (left, right, top, bottom, count) =
        accent_box(width, &pixels).expect("the box is painted in the schema's default accent");
    assert!((59..=61).contains(&(right - left + 1)), "the box is {} px wide, not 60", right - left + 1);
    assert!((59..=61).contains(&(bottom - top + 1)), "the box is {} px tall, not 60", bottom - top + 1);
    assert!(count >= 3000, "only {count} pixels carry the default accent");
}

#[test]
fn colors_the_renderer_paints_pass_the_schema() {
    for accent in [
        "tomato",
        " red",
        "hsl(120deg 50% 50%)",
        "oklch(0.7 0.1 200)",
        "rgb(56 189 248 / 50%)",
        "color-mix(in srgb, red 50%, blue)",
        "color-mix(in srgb, 25% red, blue)",
        "color-mix(in oklch longer hue, red, blue)",
    ] {
        assert!(still(Some(json!({ "accent": accent }))).is_ok(), "{accent} should pass the schema");
    }
}

#[test]
fn colors_the_renderer_cannot_paint_fail_the_schema() {
    for accent in [
        "lab(50 40 30)",
        "hwb(120 0% 0%)",
        "color(srgb 1 0 0)",
        "hsl(none 50% 50%)",
        "color-mix(in display-p3, red, blue)",
        "color-mix(in srgb, red 150%, blue)",
    ] {
        let error = still(Some(json!({ "accent": accent }))).expect_err("a color the renderer cannot paint is refused");
        assert!(error.to_string().contains("props.accent must be a CSS color"), "{accent}: {error}");
    }
}

#[test]
fn a_null_value_counts_as_missing() {
    still(Some(json!({ "hue": null, "note": null }))).expect("a null takes the default or is left out");
}

#[test]
fn visible_false_paints_no_box() {
    let (width, _, pixels) = still(Some(json!({ "visible": false }))).expect("the composition renders");
    assert!(accent_box(width, &pixels).is_none(), "a hidden box leaves no accent pixels");
}

#[test]
fn invalid_props_fail_the_render_with_the_field_path_and_the_rule() {
    let cases = [
        (json!({ "size": 1000 }), "props.size must be between 10 and 400, got 1000"),
        (json!({ "hue": 400 }), "props.hue must be between 0 and 360, got 400"),
        (json!({ "tone": "neon" }), "props.tone must be one of \"light\", \"dark\", got \"neon\""),
        (
            json!({ "accent": "#12345" }),
            "props.accent must be a CSS color such as #38bdf8, rgb(56 189 248) or tomato, got \"#12345\"",
        ),
        (json!({ "accent": "rgb(1 2)" }), "props.accent must be a CSS color"),
        (json!({ "visible": "yes" }), "props.visible must be true or false, got \"yes\""),
        (json!({ "title": "x".repeat(41) }), "props.title must be at most 40 characters long, got 41"),
        (json!({ "tags": ["a", "b", "c", "d", "e"] }), "props.tags must have at most 4 items, got 5"),
    ];
    for (props, message) in cases {
        let error = still(Some(props)).expect_err("an invalid value fails the render");
        assert!(error.to_string().contains(message), "{error} does not contain {message:?}");
    }
}

#[test]
fn compositions_json_describes_the_schema_for_each_field() {
    let output = run(&["compositions", &fixture_arg(), "--json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let lines = json_lines(&output);
    assert_eq!(lines.len(), 1, "one JSON object per listing");
    assert_eq!(lines[0]["type"], "result");
    let composition = &lines[0]["compositions"][0];
    assert_eq!(composition["id"], "data");
    let schema = &composition["schema"];
    assert_eq!(schema["type"], "object");
    assert_eq!(schema["fields"]["size"]["type"], "number");
    assert_eq!(schema["fields"]["size"]["max"], 400);
    assert_eq!(schema["fields"]["size"]["required"], false);
    assert_eq!(schema["fields"]["tone"]["type"], "enum");
    assert_eq!(schema["fields"]["tags"]["items"]["type"], "string");
    assert_eq!(schema["fields"]["body"]["type"], "string");
    assert_eq!(schema["fields"]["body"]["multiline"], true);
    assert_eq!(schema["fields"]["body"]["rows"], 3);
    assert_eq!(schema["fields"]["body"]["default"], "Line one\nLine two");
    assert_eq!(schema["fields"]["caption"]["multiline"], true);
    assert!(schema["fields"]["caption"]["rows"].is_null());
    assert!(schema["fields"]["title"]["multiline"].is_null());
}

#[test]
fn still_json_is_one_result_line_and_a_refused_prop_is_one_error_line() {
    let dir = scratch("still-json");
    let entry = fixture_arg();
    let png = dir.path().join("frame.png").display().to_string();
    let ok = run(&["still", &entry, "-o", &png, "--json"]);
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    let lines = json_lines(&ok);
    assert_eq!(lines.len(), 1, "one JSON object for a still");
    assert_eq!(lines[0]["type"], "result");
    assert_eq!(lines[0]["command"], "still");
    assert_eq!((lines[0]["width"].as_u64(), lines[0]["height"].as_u64()), (Some(320), Some(240)));

    let refused = run(&["still", &entry, "-o", &png, "--props", "{\"size\":1000}", "--json"]);
    assert_eq!(refused.status.code(), Some(1));
    let lines = json_lines(&refused);
    let error = lines.last().expect("an error line");
    assert_eq!(error["type"], "error");
    assert!(error["code"].as_str().is_some_and(|code| code.starts_with("ERR_MOTION_")), "{error}");
    assert!(error["message"].as_str().is_some_and(|message| message.contains("props.size")), "{error}");
}

#[test]
fn render_json_ends_with_a_result_line() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("render-json");
    let video = dir.path().join("out.mp4").display().to_string();
    let output = run(&["render", &fixture_arg(), "-o", &video, "--json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let lines = json_lines(&output);
    let result = lines.last().expect("a result line");
    assert_eq!(result["type"], "result");
    assert_eq!(result["command"], "render");
    assert_eq!(result["frames"], 2);
    assert!(dir.path().join("out.mp4").exists());
}

#[test]
fn doctor_json_names_each_check_then_a_result() {
    let output = run(&["doctor", "--json"]);
    let lines = json_lines(&output);
    let names: Vec<&str> =
        lines.iter().filter(|line| line["type"] == "check").filter_map(|line| line["name"].as_str()).collect();
    assert_eq!(names, ["ffmpeg", "ffprobe", "encoders", "native", "fonts", "gpu", "painters", "speech", "transcribe"]);
    let result = lines.iter().find(|line| line["type"] == "result").expect("a result line");
    assert_eq!(result["command"], "doctor");
    let last = lines.last().expect("the output ends");
    if output.status.success() {
        assert_eq!(last["type"], "result");
    } else {
        assert_eq!(last["type"], "error");
    }
}

fn write_rows(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("rows.jsonl");
    std::fs::write(&path, text).expect("the rows file");
    path
}

fn batch(dir: &Path, rows: &Path, extra: &[&str]) -> Output {
    Command::new(binary())
        .arg("batch")
        .arg(fixture())
        .arg("--data")
        .arg(rows)
        .arg("-o")
        .arg("out/{id}.mp4")
        .args(extra)
        .current_dir(dir)
        .output()
        .expect("the batch runs")
}

#[test]
fn a_failed_row_stops_the_batch_unless_keep_going_is_set() {
    let dir = scratch("batch-stop");
    let rows = write_rows(
        dir.path(),
        "{\"id\":\"bad/one\",\"size\":5000}\n{\"id\":\"red\",\"size\":60}\n{\"id\":\"blue\",\"size\":30}\n",
    );
    let output = batch(dir.path(), &rows, &[]);
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("1 failed, 2 not run"), "{stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("props.size must be between 10 and 400, got 5000"), "{stderr}");
    assert!(!dir.path().join("out/red.mp4").exists(), "the batch stopped before red");
    assert!(!dir.path().join("out/blue.mp4").exists(), "the batch stopped before blue");
}

#[test]
fn skip_existing_leaves_a_finished_row_alone() {
    let dir = scratch("batch-skip");
    std::fs::create_dir_all(dir.path().join("out")).expect("the output directory");
    std::fs::write(dir.path().join("out/red.mp4"), b"finished").expect("the existing video");
    let rows = write_rows(dir.path(), "{\"id\":\"red\",\"size\":60}\n");
    let output = batch(dir.path(), &rows, &["--skip-existing"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 skipped"));
    assert_eq!(std::fs::read(dir.path().join("out/red.mp4")).expect("the video"), b"finished");
}

#[test]
fn json_batch_reports_each_row_and_keeps_going_past_a_failure() {
    if !have_ffmpeg() {
        return;
    }
    let dir = scratch("batch-json");
    let rows = write_rows(
        dir.path(),
        "{\"id\":\"red\",\"size\":60}\n{\"id\":\"bad/one\",\"size\":5000}\n{\"id\":\"blue\",\"size\":30}\n",
    );
    let output = batch(dir.path(), &rows, &["--json", "--keep-going"]);
    assert_eq!(output.status.code(), Some(1));
    let lines = json_lines(&output);
    let row = |id: &str| {
        lines
            .iter()
            .find(|line| line["type"] == "row" && line["id"] == id)
            .unwrap_or_else(|| panic!("no row line for {id}: {lines:?}"))
            .clone()
    };
    assert_eq!(row("red")["status"], "rendered");
    assert_eq!(row("blue")["status"], "rendered");
    let failed = row("bad/one");
    assert_eq!(failed["status"], "failed");
    assert!(failed["error"]["code"].as_str().is_some_and(|code| code.starts_with("ERR_MOTION_")), "{failed}");
    assert!(dir.path().join("out/red.mp4").exists());
    assert!(dir.path().join("out/blue.mp4").exists());
    assert!(!dir.path().join("out/bad_one.mp4").exists());
    let result = lines.iter().find(|line| line["type"] == "result").expect("a result line");
    assert_eq!((result["rendered"].as_u64(), result["failed"].as_u64()), (Some(2), Some(1)));
    let error = lines.last().expect("an error line");
    assert_eq!(error["type"], "error");
    assert_eq!(error["code"], "ERR_MOTION_BATCH");
}

fn mcp(dir: &Path, requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(binary())
        .arg("mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the MCP server starts");
    {
        let stdin = child.stdin.as_mut().expect("the server's stdin");
        for request in requests {
            writeln!(stdin, "{request}").expect("a request line");
        }
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("the server ends at end of input");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    json_lines(&output)
}

#[test]
fn the_mcp_server_answers_tools_and_keeps_paths_inside_its_directory() {
    let dir = scratch("mcp");
    std::fs::copy(fixture(), dir.path().join("schema.tsx")).expect("the fixture");
    let replies = mcp(
        dir.path(),
        &[
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                "params": { "name": "compositions", "arguments": { "entry": "schema.tsx" } }
            }),
            json!({
                "jsonrpc": "2.0", "id": 4, "method": "tools/call",
                "params": { "name": "still", "arguments": { "entry": "schema.tsx", "output": "out/frame.png", "props": { "size": 40 } } }
            }),
            json!({
                "jsonrpc": "2.0", "id": 5, "method": "tools/call",
                "params": { "name": "still", "arguments": { "entry": "schema.tsx", "output": "../escape.png" } }
            }),
            json!({ "jsonrpc": "2.0", "id": 6, "method": "no/such" }),
            json!({
                "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                "params": { "name": "still", "arguments": { "entry": "schema.tsx", "output": "x.png", "prop": {} } }
            }),
            json!(5),
        ],
    );
    assert_eq!(replies.len(), 8, "a notification gets no reply: {replies:?}");
    assert_eq!(replies[0]["result"]["protocolVersion"], "2024-11-05");
    let names: Vec<&str> = replies[1]["result"]["tools"]
        .as_array()
        .expect("a tool list")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "compositions",
            "still",
            "render",
            "strip",
            "check",
            "timeline",
            "diff",
            "inspect",
            "doctor",
            "skill",
            "audio_analyze",
            "audio_at",
        ]
    );
    assert_eq!(replies[2]["result"]["isError"], false);
    assert!(replies[2]["result"]["content"][0]["text"].as_str().is_some_and(|text| text.contains("\"data\"")));
    assert_eq!(replies[3]["result"]["isError"], false);
    assert!(dir.path().join("out/frame.png").exists());
    assert_eq!(replies[4]["result"]["isError"], true);
    assert!(
        replies[4]["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("outside the working directory"))
    );
    assert_eq!(replies[5]["error"]["code"], -32601);
    assert_eq!(replies[6]["error"]["code"], -32602);
    assert!(replies[7]["id"].is_null());
    assert_eq!(replies[7]["error"]["code"], -32600);
}
