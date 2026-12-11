use std::{
    io::{BufRead, Write},
    path::{Component, Path, PathBuf},
};

use serde_json::{Value, json};

use crate::{
    Error, Extensions, RenderJob, StillJob,
    cli::{default_codec, parse_range, still_format},
    compositions_with, render, render_still, report, skill,
};

const PROTOCOL_VERSION: &str = "2024-11-05";
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const STILL_QUALITY: u8 = 90;

pub(crate) fn serve(
    input: impl BufRead,
    mut output: impl Write,
    cwd: &Path,
    extensions: &Extensions,
) -> Result<(), Error> {
    for line in input.lines() {
        let line = line.map_err(|error| Error::io("reading an MCP request", error))?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(request) => handle(&request, cwd, extensions),
            Err(error) => Some(failure(Value::Null, PARSE_ERROR, format!("the request is not JSON: {error}"))),
        };
        if let Some(response) = response {
            writeln!(output, "{response}")
                .and_then(|()| output.flush())
                .map_err(|error| Error::io("writing an MCP response", error))?;
        }
    }
    Ok(())
}

fn handle(request: &Value, cwd: &Path, extensions: &Extensions) -> Option<Value> {
    if !request.is_object() {
        return Some(failure(Value::Null, INVALID_REQUEST, "the request is not a JSON object".to_owned()));
    }
    let id = request.get("id").cloned()?;
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Some(failure(id, INVALID_REQUEST, "the request names no method".to_owned()));
    };
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(initialize()),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call(&params, cwd, extensions),
        other => Err((METHOD_NOT_FOUND, format!("no method named {other}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => failure(id, code, message),
    })
}

fn failure(id: Value, code: i64, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn initialize() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "nsh-motion", "version": env!("CARGO_PKG_VERSION") },
        "instructions": "Paths are relative to the working directory and must stay inside it.",
    })
}

fn tools() -> Value {
    json!([
        {
            "name": "compositions",
            "description": "List the compositions a TSX entry registers, with size, timing and the props schema.",
            "inputSchema": {
                "type": "object",
                "properties": { "entry": { "type": "string", "description": "The TSX entry or app directory." } },
                "required": ["entry"],
                "additionalProperties": false,
            },
        },
        {
            "name": "still",
            "description": "Render one frame of a composition to a .png, .jpg or .jpeg file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string" },
                    "output": { "type": "string", "description": "The image file to write." },
                    "frame": { "type": "integer", "minimum": 0 },
                    "composition": { "type": "string" },
                    "props": { "type": "object", "description": "Merged over the composition's defaultProps." },
                    "scale": { "type": "number", "exclusiveMinimum": 0 },
                },
                "required": ["entry", "output"],
                "additionalProperties": false,
            },
        },
        {
            "name": "render",
            "description": "Render a composition to a video file: .mp4, .mov, .webm or .gif.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string" },
                    "output": { "type": "string", "description": "The video file to write." },
                    "frames": { "type": "string", "description": "A frame range such as 30-59." },
                    "composition": { "type": "string" },
                    "props": { "type": "object" },
                    "scale": { "type": "number", "exclusiveMinimum": 0 },
                },
                "required": ["entry", "output"],
                "additionalProperties": false,
            },
        },
        {
            "name": "skill",
            "description": "The guide for writing nsh-motion videos, or one reference page such as timing or data.",
            "inputSchema": {
                "type": "object",
                "properties": { "area": { "type": "string" } },
                "additionalProperties": false,
            },
        },
    ])
}

fn call(params: &Value, cwd: &Path, extensions: &Extensions) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| (INVALID_PARAMS, "tools/call needs the tool's name".to_owned()))?;
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(given) => given.clone(),
    };
    check_arguments(name, &arguments).map_err(|message| (INVALID_PARAMS, message))?;
    let outcome = match name {
        "compositions" => compositions_tool(&arguments, cwd, extensions),
        "still" => still_tool(&arguments, cwd, extensions),
        "render" => render_tool(&arguments, cwd, extensions),
        "skill" => skill_tool(&arguments),
        other => {
            return Err((
                INVALID_PARAMS,
                format!("no tool named {other}; the tools are compositions, still, render, skill"),
            ));
        }
    };
    Ok(match outcome {
        Ok(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
        Err(message) => json!({ "content": [{ "type": "text", "text": message }], "isError": true }),
    })
}

fn check_arguments(name: &str, arguments: &Value) -> Result<(), String> {
    let list = tools();
    let Some(tool) = list.as_array().into_iter().flatten().find(|tool| tool["name"] == name) else {
        return Ok(());
    };
    let allowed: Vec<&str> = tool["inputSchema"]["properties"]
        .as_object()
        .map(|properties| properties.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let Some(object) = arguments.as_object() else {
        return Err(format!("the arguments of {name} must be a JSON object, got {arguments}"));
    };
    match object.keys().find(|key| !allowed.contains(&key.as_str())) {
        Some(key) => Err(format!("{name} takes no argument named {key:?}; its arguments are {}", allowed.join(", "))),
        None => Ok(()),
    }
}

fn compositions_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let entry = confined(cwd, required_text(arguments, "entry")?, true)?;
    let list = compositions_with(&entry, extensions).map_err(|error| error.to_string())?;
    Ok(report::compositions(&entry, &list).to_string())
}

fn still_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let entry = confined(cwd, required_text(arguments, "entry")?, true)?;
    let output = confined(cwd, required_text(arguments, "output")?, false)?;
    let mut job = StillJob::new(&entry, &output);
    job.extensions = extensions.clone();
    job.frame = optional_u32(arguments, "frame")?.unwrap_or(0);
    job.composition = optional_text(arguments, "composition")?.map(str::to_owned);
    job.scale = optional_scale(arguments)?;
    job.props = props_argument(arguments)?;
    job.format = still_format(&output, STILL_QUALITY).map_err(|error| error.to_string())?;
    create_parent(&output)?;
    let summary = render_still(&job).map_err(|error| error.to_string())?;
    Ok(report::still(&summary).to_string())
}

fn render_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let entry = confined(cwd, required_text(arguments, "entry")?, true)?;
    let output = confined(cwd, required_text(arguments, "output")?, false)?;
    let mut job = RenderJob::new(&entry, &output);
    job.extensions = extensions.clone();
    job.codec = default_codec(&output);
    job.composition = optional_text(arguments, "composition")?.map(str::to_owned);
    job.scale = optional_scale(arguments)?;
    job.props = props_argument(arguments)?;
    job.frames = optional_text(arguments, "frames")?.map(parse_range).transpose()?;
    create_parent(&output)?;
    let summary = render(&job, |_| {}).map_err(|error| error.to_string())?;
    Ok(report::render(&summary).to_string())
}

fn skill_tool(arguments: &Value) -> Result<String, String> {
    match optional_text(arguments, "area")? {
        Some(area) => skill::reference(area).map(str::to_owned).map_err(|error| error.to_string()),
        None => Ok(skill::GUIDE.to_owned()),
    }
}

fn required_text<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, String> {
    optional_text(arguments, key)?.ok_or_else(|| format!("the tool needs `{key}`"))
}

fn optional_text<'a>(arguments: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(other) => Err(format!("`{key}` must be a string, got {other}")),
    }
}

fn optional_u32(arguments: &Value, key: &str) -> Result<Option<u32>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a whole number from 0 up, got {value}")),
    }
}

fn optional_scale(arguments: &Value) -> Result<f32, String> {
    match arguments.get("scale") {
        None | Some(Value::Null) => Ok(1.0),
        Some(value) => value
            .as_f64()
            .filter(|scale| *scale > 0.0 && *scale <= 4.0)
            .map(|scale| scale as f32)
            .ok_or_else(|| format!("`scale` must be a number above 0 and at most 4, got {value}")),
    }
}

fn props_argument(arguments: &Value) -> Result<Option<Value>, String> {
    match arguments.get("props") {
        None | Some(Value::Null) => Ok(None),
        Some(value) if value.is_object() => Ok(Some(value.clone())),
        Some(other) => Err(format!("`props` must be a JSON object, got {other}")),
    }
}

fn create_parent(output: &Path) -> Result<(), String> {
    match output.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        Some(parent) => {
            std::fs::create_dir_all(parent).map_err(|error| format!("creating {}: {error}", parent.display()))
        }
        None => Ok(()),
    }
}

pub(crate) fn confined(cwd: &Path, raw: &str, must_exist: bool) -> Result<PathBuf, String> {
    let root = cwd.canonicalize().map_err(|error| format!("the working directory: {error}"))?;
    let joined = if Path::new(raw).is_absolute() { PathBuf::from(raw) } else { cwd.join(raw) };
    let resolved = resolve_links(&normalize(&joined))?;
    if !resolved.starts_with(&root) {
        return Err(format!("{raw} is outside the working directory {}", root.display()));
    }
    if must_exist && !resolved.exists() {
        return Err(format!("{raw} does not exist"));
    }
    Ok(resolved)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn resolve_links(path: &Path) -> Result<PathBuf, String> {
    let mut existing = path.to_path_buf();
    let mut missing = Vec::new();
    while !existing.exists() {
        match existing.file_name() {
            Some(name) => {
                missing.push(name.to_owned());
                existing.pop();
            }
            None => break,
        }
    }
    let mut resolved = existing.canonicalize().map_err(|error| format!("{}: {error}", existing.display()))?;
    for name in missing.iter().rev() {
        resolved.push(Path::new(name));
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(method: &str, params: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
    }

    fn reply(value: &Value) -> Value {
        handle(value, Path::new("."), &Extensions::default()).expect("a reply")
    }

    #[test]
    fn initialize_names_the_protocol_and_the_tools_capability() {
        let response = reply(&request("initialize", json!({})));
        assert_eq!(response["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(response["result"]["capabilities"]["tools"].is_object());
    }

    #[test]
    fn tools_list_offers_the_four_tools() {
        let response = reply(&request("tools/list", json!({})));
        let names: Vec<&str> = response["result"]["tools"]
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(names, ["compositions", "still", "render", "skill"]);
    }

    #[test]
    fn a_request_that_is_not_an_object_is_an_invalid_request() {
        let response = handle(&json!(5), Path::new("."), &Extensions::default()).expect("a reply");
        assert_eq!(response["error"]["code"], INVALID_REQUEST);
        assert!(response["id"].is_null());
    }

    #[test]
    fn an_argument_the_tool_does_not_take_is_refused() {
        let response = reply(&request(
            "tools/call",
            json!({ "name": "render", "arguments": { "entry": "a.tsx", "output": "a.mp4", "prop": {} } }),
        ));
        assert_eq!(response["error"]["code"], INVALID_PARAMS);
        assert!(response["error"]["message"].as_str().is_some_and(|message| message.contains("\"prop\"")));
    }

    #[test]
    fn notifications_get_no_reply_and_unknown_methods_get_an_error() {
        let notification = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle(&notification, Path::new("."), &Extensions::default()).is_none());
        let response = reply(&request("nope/nope", json!({})));
        assert_eq!(response["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn the_skill_tool_returns_the_guide_or_a_named_page() {
        let guide = skill_tool(&json!({})).expect("the guide");
        assert!(guide.contains("nsh-motion"));
        let page = skill_tool(&json!({ "area": "data" })).expect("the data page");
        assert!(page.contains("Data and automation") || page.contains("batch"));
        assert!(skill_tool(&json!({ "area": "unknown-page" })).is_err());
    }

    #[test]
    fn paths_stay_inside_the_working_directory() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let root = dir.path().canonicalize().expect("canonical");
        std::fs::create_dir_all(root.join("out")).expect("out");
        std::fs::write(root.join("video.tsx"), "").expect("entry");
        assert_eq!(confined(&root, "video.tsx", true).expect("inside"), root.join("video.tsx"));
        assert_eq!(confined(&root, "out/new.png", false).expect("inside"), root.join("out/new.png"));
        assert!(confined(&root, "../escape.png", false).is_err());
        assert!(confined(&root, "out/../../escape.png", false).is_err());
        assert!(confined(&root, "/definitely/outside.png", false).is_err());
        assert!(confined(&root, "missing.tsx", true).is_err());
    }

    #[test]
    fn a_tool_error_is_a_result_with_is_error_set() {
        let response = reply(&request("tools/call", json!({ "name": "skill", "arguments": { "area": "nope" } })));
        assert_eq!(response["result"]["isError"], true);
    }
}
