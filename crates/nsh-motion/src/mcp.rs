use std::{
    io::{BufRead, Write},
    path::{Component, Path, PathBuf},
};

use nsh_media::DecoderKill;
use nsh_render::{Gpu, ImageStore};
use nsh_scene::display::{DisplayItem, DisplayList, LayerBlend, LayerFilter, Paint, Rect, Rgba, ShaderItem, TextItem};
use serde_json::{Map, Value, json};

use crate::{
    Cancel, DriverOptions, Error, Extensions, RenderJob, StillJob, audio_qa,
    bundle::{CompileOptions, compile_with},
    cli::{default_codec, parse_range, still_format},
    compositions_with, doctor, render,
    render::{StepSetup, Stepper},
    render_still, report,
    review::{
        self, DiffJob, Edges, Sampling, Source as ReviewSource, StripJob, StripOptions, Xf, is_png, text_color,
        text_font_size,
    },
    skill,
};

const PROTOCOL_VERSION: &str = "2024-11-05";
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const STILL_QUALITY: u8 = 90;
const MAX_INSPECT_NODES: usize = 5000;
const HEX_BYTES: usize = 32;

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
            "name": "strip",
            "description": "Write a contact sheet (.png) of a composition's frames, optionally with onion-skin trails.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string", "description": "The TSX entry or app directory." },
                    "output": { "type": "string", "description": "The contact sheet .png file to write." },
                    "count": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 256,
                        "description": "Number of thumbnails, 1 to 256. Conflicts with every.",
                    },
                    "every": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Seconds between thumbnails. Conflicts with count.",
                    },
                    "cols": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 16,
                        "description": "Thumbnails per row, 1 to 16 (default 4).",
                    },
                    "scale": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Device pixels per point (default 0.25).",
                    },
                    "composition": { "type": "string" },
                    "props": { "type": "object", "description": "Merged over the composition's defaultProps." },
                    "onion": {
                        "type": "boolean",
                        "description": "Composite prior sampled frames at decaying alpha onto each tile.",
                    },
                },
                "required": ["entry", "output"],
                "additionalProperties": false,
            },
        },
        {
            "name": "check",
            "description": "Compile and check a composition for layout, contrast, blank/frozen spans, pops, glyphs and audio.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string", "description": "The TSX entry or app directory." },
                    "composition": { "type": "string" },
                    "props": { "type": "object", "description": "Merged over the composition's defaultProps." },
                    "scale": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Device pixels per point (default 0.25).",
                    },
                },
                "required": ["entry"],
                "additionalProperties": false,
            },
        },
        {
            "name": "diff",
            "description": "Compare two PNG stills, PNG frame directories, or video files.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "a": { "type": "string", "description": "First .png still, PNG directory, or video file." },
                    "b": { "type": "string", "description": "Second .png still, PNG directory, or video file." },
                    "threshold": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "maximum": 1,
                        "description": "Minimum similarity from 0 to 1 (default 0.98).",
                    },
                    "output": {
                        "type": "string",
                        "description": "Where the worst differing frame .png is written (default diff.png).",
                    },
                },
                "required": ["a", "b"],
                "additionalProperties": false,
            },
        },
        {
            "name": "inspect",
            "description": "Inspect a composition's layout, scene tree and display items at a frame.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string", "description": "The TSX entry or app directory." },
                    "frame": { "type": "integer", "minimum": 0, "description": "Frame index to inspect (default 0)." },
                    "composition": { "type": "string" },
                    "props": { "type": "object", "description": "Merged over the composition's defaultProps." },
                    "scale": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Device pixels per point (default 1).",
                    },
                },
                "required": ["entry"],
                "additionalProperties": false,
            },
        },
        {
            "name": "doctor",
            "description": "Check ffmpeg, encoders, fonts, GPU, painters, speech and transcription.",
            "inputSchema": {
                "type": "object",
                "properties": {},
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
        {
            "name": "audio_analyze",
            "description": "Measure the loudness of a composition's mix or an audio file per EBU R128: integrated LUFS, loudness range, momentary and short-term maxima, sample and true peak, clipped samples, silent ranges and each <Sequence>. Optionally draws a waveform PNG.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string", "description": "The TSX entry or app directory, or an audio file." },
                    "frames": { "type": "string", "description": "Frames of an entry to measure, such as 30-59 or 1.5s..4s." },
                    "waveform": { "type": "string", "description": "A .png to draw the waveform and loudness curve to." },
                    "composition": { "type": "string" },
                    "props": { "type": "object" },
                },
                "required": ["entry"],
                "additionalProperties": false,
            },
        },
        {
            "name": "audio_at",
            "description": "List the clips playing at given times of a composition: file, file time, gain, voice, ducking, rate and pan.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entry": { "type": "string" },
                    "times": { "type": "string", "description": "Comma separated: seconds (1.5s), milliseconds (250ms) or frames (90)." },
                    "composition": { "type": "string" },
                    "props": { "type": "object" },
                },
                "required": ["entry", "times"],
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
        "strip" => strip_tool(&arguments, cwd, extensions),
        "check" => check_tool(&arguments, cwd, extensions),
        "diff" => diff_tool(&arguments, cwd),
        "inspect" => inspect_tool(&arguments, cwd, extensions),
        "doctor" => doctor_tool(),
        "skill" => skill_tool(&arguments),
        "audio_analyze" => audio_analyze_tool(&arguments, cwd, extensions),
        "audio_at" => audio_at_tool(&arguments, cwd, extensions),
        other => {
            return Err((
                INVALID_PARAMS,
                format!(
                    "no tool named {other}; the tools are compositions, still, render, strip, check, diff, inspect, doctor, skill, audio_analyze, audio_at"
                ),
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
        Some(key) if allowed.is_empty() => Err(format!("{name} takes no arguments, got {key:?}")),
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

fn audio_analyze_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let input = confined(cwd, required_text(arguments, "entry")?, true)?;
    let frames = optional_text(arguments, "frames")?.map(parse_range).transpose()?;
    let waveform = optional_text(arguments, "waveform")?.map(|raw| confined(cwd, raw, false)).transpose()?;
    if let Some(path) = &waveform {
        create_parent(path)?;
    }
    let job = audio_qa::AnalyzeJob {
        input,
        frames,
        composition: optional_text(arguments, "composition")?.map(str::to_owned),
        props: props_argument(arguments)?,
        extensions: extensions.clone(),
        waveform,
        cancel: Cancel::new(),
    };
    audio_qa::analyze_job(&job).map(|report| report.to_string()).map_err(|error| error.to_string())
}

fn audio_at_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let job = audio_qa::AtJob {
        entry: confined(cwd, required_text(arguments, "entry")?, true)?,
        times: audio_qa::parse_times(required_text(arguments, "times")?)?,
        composition: optional_text(arguments, "composition")?.map(str::to_owned),
        props: props_argument(arguments)?,
        extensions: extensions.clone(),
        cancel: Cancel::new(),
    };
    audio_qa::at_job(&job).map(|report| report.to_string()).map_err(|error| error.to_string())
}

fn skill_tool(arguments: &Value) -> Result<String, String> {
    match optional_text(arguments, "area")? {
        Some(area) => skill::reference(area).map(str::to_owned).map_err(|error| error.to_string()),
        None => Ok(skill::GUIDE.to_owned()),
    }
}

fn strip_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let entry = confined(cwd, required_text(arguments, "entry")?, true)?;
    let output = confined(cwd, required_text(arguments, "output")?, false)?;
    if !is_png(&output) {
        return Err(format!("a contact sheet is written as .png; got {}", output.display()));
    }
    let count = optional_u32(arguments, "count")?;
    let every = optional_f64(arguments, "every")?;
    if count.is_some() && every.is_some() {
        return Err("strip takes either `count` or `every`, not both".to_owned());
    }
    let sampling = match every {
        Some(seconds) => Sampling::Every(seconds),
        None => Sampling::Count(count.unwrap_or(review::DEFAULT_STRIP_COUNT)),
    };
    let mut source = ReviewSource::new(&entry);
    source.composition = optional_text(arguments, "composition")?.map(str::to_owned);
    source.props = props_argument(arguments)?;
    source.scale = optional_scale_with(arguments, review::DEFAULT_SCALE)?;
    source.extensions = extensions.clone();
    let mut job = StripJob::new(&entry, &output);
    job.source = source;
    job.sampling = sampling;
    job.columns = optional_u32(arguments, "cols")?.unwrap_or(4);
    let onion = optional_bool(arguments, "onion")?.unwrap_or(false);
    let options = StripOptions::new().with_onion(onion);
    create_parent(&output)?;
    let summary = review::strip_with(&job, &options).map_err(|error| error.to_string())?;
    Ok(json!({
        "type": "result",
        "command": "strip",
        "output": summary.output.display().to_string(),
        "frames": summary.frames,
        "width": summary.width,
        "height": summary.height,
        "onion": onion,
    })
    .to_string())
}

fn check_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let entry = confined(cwd, required_text(arguments, "entry")?, true)?;
    let mut source = ReviewSource::new(&entry);
    source.composition = optional_text(arguments, "composition")?.map(str::to_owned);
    source.props = props_argument(arguments)?;
    source.scale = optional_scale_with(arguments, review::DEFAULT_SCALE)?;
    source.extensions = extensions.clone();
    let report = review::check(&source).map_err(|error| error.to_string())?;
    let findings: Vec<Value> = report
        .findings
        .iter()
        .map(|finding| {
            json!({
                "code": finding.code,
                "severity": finding.severity.as_str(),
                "frames": finding.frames.map(|range| json!({ "start": range.start, "end": range.end })),
                "node": finding.node,
                "message": finding.message,
            })
        })
        .collect();
    Ok(json!({
        "type": "result",
        "command": "check",
        "composition": report.composition,
        "width": report.width,
        "height": report.height,
        "frames": report.frames,
        "fps": report.fps,
        "errors": report.errors(),
        "warnings": report.warnings(),
        "findings": findings,
    })
    .to_string())
}

fn diff_tool(arguments: &Value, cwd: &Path) -> Result<String, String> {
    let a = confined(cwd, required_text(arguments, "a")?, true)?;
    let b = confined(cwd, required_text(arguments, "b")?, true)?;
    let output_arg = optional_text(arguments, "output")?.unwrap_or("diff.png");
    let output = confined(cwd, output_arg, false)?;
    if !is_png(&output) {
        return Err(format!("diff output must be a .png file; got {}", output.display()));
    }
    let threshold = optional_f64(arguments, "threshold")?.unwrap_or(review::DEFAULT_THRESHOLD);
    if !threshold.is_finite() || threshold <= 0.0 || threshold > 1.0 {
        return Err(format!("`threshold` must be above 0 and at most 1, got {threshold}"));
    }
    let mut job = DiffJob::new(&a, &b);
    job.threshold = threshold;
    job.output = output;
    let report = review::diff(&job).map_err(|error| error.to_string())?;
    Ok(json!({
        "type": "result",
        "command": "diff",
        "a": job.a.display().to_string(),
        "b": job.b.display().to_string(),
        "passed": report.passed(),
        "threshold": job.threshold,
        "compared": report.similarities.len(),
        "framesA": report.frames_a,
        "framesB": report.frames_b,
        "belowThreshold": report.below_threshold,
        "unmatched": report.unmatched,
        "worst": report.worst.map(|(frame, similarity)| json!({ "frame": frame, "similarity": similarity })),
        "image": report.image.map(|path| path.display().to_string()),
        "similarities": report.similarities,
    })
    .to_string())
}

fn inspect_tool(arguments: &Value, cwd: &Path, extensions: &Extensions) -> Result<String, String> {
    let entry = confined(cwd, required_text(arguments, "entry")?, true)?;
    let frame = optional_u32(arguments, "frame")?.unwrap_or(0);
    let composition = optional_text(arguments, "composition")?;
    let props = props_argument(arguments)?;
    let scale = optional_scale_with(arguments, 1.0)?;

    let options = CompileOptions { extensions: extensions.clone(), studio: true, ..CompileOptions::default() };
    let bundle = compile_with(&entry, &options).map_err(|error| error.to_string())?;
    let gpu = Gpu::lazy();
    let images = ImageStore::default();
    let mut stepper = Stepper::start(
        &bundle,
        StepSetup {
            scale,
            props: props.as_ref(),
            composition,
            motion_blur: None,
            system_fonts: false,
            decoders: DecoderKill::default(),
            gpu: Some(gpu),
            gpu_views: true,
            warnings: false,
            delay_timeout: DriverOptions::default().delay_timeout,
            images,
        },
        || false,
    )
    .map_err(|error| error.to_string())?;
    let meta = stepper.meta().clone();
    if frame >= meta.duration_in_frames {
        return Err(format!("frame {frame} is outside the {} frames of {}", meta.duration_in_frames, meta.id));
    }
    for index in 0..frame {
        stepper.step(index, false).map_err(|error| error.to_string())?;
    }
    let stepped = stepper
        .step(frame, true)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("frame {frame} produced no display list"))?;
    let (list, _) = stepped.parts.first().ok_or_else(|| format!("frame {frame} has no display list"))?;
    let studio = stepper.studio();
    let (tree, texts, truncated) = inspect_display_list(list);
    let tracks: Vec<Value> = studio
        .tracks
        .into_iter()
        .map(|track| {
            json!({
                "kind": track.kind,
                "name": track.name,
                "from": track.from,
                "end": track.end,
                "depth": track.depth,
                "sound": track.sound,
            })
        })
        .collect();
    Ok(json!({
        "type": "result",
        "command": "inspect",
        "composition": meta.id,
        "frame": frame,
        "time": meta.time(frame),
        "width": meta.width,
        "height": meta.height,
        "fps": meta.fps,
        "durationInFrames": meta.duration_in_frames,
        "scale": scale,
        "pixelWidth": list.size().width,
        "pixelHeight": list.size().height,
        "displayListHash": hex_digest(&stepped.key),
        "itemCount": list.len(),
        "truncated": truncated,
        "tracks": tracks,
        "texts": texts,
        "tree": tree,
    })
    .to_string())
}

fn doctor_tool() -> Result<String, String> {
    let checks = doctor::run();
    let failed = checks.iter().filter(|check| check.status == doctor::Status::Fail).count();
    let warnings = checks.iter().filter(|check| check.status == doctor::Status::Warn).count();
    let list: Vec<Value> = checks
        .iter()
        .map(|check| {
            json!({
                "name": check.name,
                "status": check.status.as_str(),
                "detail": check.detail,
            })
        })
        .collect();
    Ok(json!({
        "type": "result",
        "command": "doctor",
        "ok": failed == 0,
        "failed": failed,
        "warnings": warnings,
        "checks": list,
    })
    .to_string())
}

struct TreeFrame {
    kind: &'static str,
    xf: Xf,
    clip: Option<Edges>,
    props: Map<String, Value>,
    children: Vec<Value>,
}

impl TreeFrame {
    fn new(kind: &'static str, xf: Xf, clip: Option<Edges>) -> Self {
        Self { kind, xf, clip, props: Map::new(), children: Vec::new() }
    }

    fn into_json(self) -> Value {
        let mut object = self.props;
        object.insert("kind".into(), Value::String(self.kind.into()));
        if let Some(clip) = self.clip {
            object.insert("clip".into(), edges_json(clip));
        }
        object.insert("children".into(), Value::Array(self.children));
        Value::Object(object)
    }
}

fn inspect_display_list(list: &DisplayList) -> (Value, Vec<Value>, bool) {
    let canvas = list.size();
    let mut stack = vec![TreeFrame::new("root", Xf::IDENTITY, None)];
    let mut texts = Vec::new();
    let truncated = list.len() > MAX_INSPECT_NODES;

    for item in list.items().iter().take(MAX_INSPECT_NODES) {
        match item {
            DisplayItem::Save => {
                let top = stack.last().expect("root frame");
                stack.push(TreeFrame::new("group", top.xf, top.clip));
            }
            DisplayItem::SaveLayerAlpha { alpha } => {
                let top = stack.last().expect("root frame");
                let mut frame = TreeFrame::new("layer", top.xf, top.clip);
                frame.props.insert("opacity".into(), json!(alpha));
                stack.push(frame);
            }
            DisplayItem::SaveLayerFilter { filters } => {
                let top = stack.last().expect("root frame");
                let mut frame = TreeFrame::new("layer", top.xf, top.clip);
                frame.props.insert("filters".into(), filters_json(filters));
                stack.push(frame);
            }
            DisplayItem::SaveLayerBlend { alpha, blend } => {
                let top = stack.last().expect("root frame");
                let mut frame = TreeFrame::new("layer", top.xf, top.clip);
                frame.props.insert("opacity".into(), json!(alpha));
                frame.props.insert("blend".into(), Value::String(blend_label(*blend)));
                stack.push(frame);
            }
            DisplayItem::BackdropFilter { filters, alpha } => {
                let top = stack.last().expect("root frame");
                let mut frame = TreeFrame::new("backdropLayer", top.xf, top.clip);
                frame.props.insert("opacity".into(), json!(alpha));
                frame.props.insert("filters".into(), filters_json(filters));
                stack.push(frame);
            }
            DisplayItem::SaveLayerShader { item } => {
                let top = stack.last().expect("root frame");
                let mut frame = TreeFrame::new("shaderLayer", top.xf, top.clip);
                insert_shader_props(&mut frame.props, item);
                stack.push(frame);
            }
            DisplayItem::Restore | DisplayItem::RestoreLayer => {
                if stack.len() > 1 {
                    let closed = stack.pop().expect("non-root frame").into_json();
                    stack.last_mut().expect("parent frame").children.push(closed);
                }
            }
            DisplayItem::Translate { x, y } => {
                let top = stack.last_mut().expect("root frame");
                top.xf = top.xf.compose(Xf::translate(*x, *y));
                top.props.insert("translate".into(), json!([x, y]));
            }
            DisplayItem::Concat(matrix) => {
                let top = stack.last_mut().expect("root frame");
                if let Some(affine) = matrix.affine() {
                    top.xf = top.xf.compose(Xf::from_affine(affine));
                    top.props.insert(
                        "transform".into(),
                        json!([
                            affine.scale_x,
                            affine.skew_y,
                            affine.skew_x,
                            affine.scale_y,
                            affine.trans_x,
                            affine.trans_y,
                        ]),
                    );
                } else {
                    top.props.insert("transform3d".into(), json!(matrix.0));
                }
            }
            DisplayItem::ClipRect(rect) | DisplayItem::ClipRRect { rect, .. } => {
                let top = stack.last_mut().expect("root frame");
                let edges = top.xf.edges(*rect);
                top.clip = Some(top.clip.map_or(edges, |existing| existing.intersect(edges)));
            }
            DisplayItem::ClipPath { shape } => {
                let top = stack.last_mut().expect("root frame");
                top.props.insert("clipPathSegments".into(), json!(shape.segments.len()));
            }
            DisplayItem::FillRect { rect, paint } => {
                let top = stack.last_mut().expect("root frame");
                let bounds = top.xf.edges(*rect);
                top.children.push(json!({
                    "kind": "rect",
                    "rect": rect_json(*rect),
                    "bounds": edges_json(bounds),
                    "paint": paint_json(paint),
                    "clipped": is_clipped(bounds, canvas.width, canvas.height),
                }));
            }
            DisplayItem::FillRRect { rect, radii, paint } => {
                let top = stack.last_mut().expect("root frame");
                let bounds = top.xf.edges(*rect);
                top.children.push(json!({
                    "kind": "rect",
                    "rect": rect_json(*rect),
                    "bounds": edges_json(bounds),
                    "radii": [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left],
                    "paint": paint_json(paint),
                    "clipped": is_clipped(bounds, canvas.width, canvas.height),
                }));
            }
            DisplayItem::StrokeRRect { rect, stroke, .. } => {
                let top = stack.last_mut().expect("root frame");
                let bounds = top.xf.edges(*rect);
                top.children.push(json!({
                    "kind": "border",
                    "rect": rect_json(*rect),
                    "bounds": edges_json(bounds),
                    "widths": stroke.widths,
                }));
            }
            DisplayItem::BoxShadow(shadow) => {
                let top = stack.last_mut().expect("root frame");
                let bounds = top.xf.edges(shadow.rect);
                top.children.push(json!({
                    "kind": "shadow",
                    "rect": rect_json(shadow.rect),
                    "bounds": edges_json(bounds),
                    "blur": shadow.blur,
                    "spread": shadow.spread,
                    "inset": shadow.inset,
                    "color": rgba_hex(shadow.color),
                }));
            }
            DisplayItem::Text(text) => {
                let top = stack.last_mut().expect("root frame");
                let node = text_node_json(text, top.xf, top.clip, canvas.width, canvas.height);
                texts.push(node.clone());
                top.children.push(node);
            }
            DisplayItem::Image(image) => {
                let top = stack.last_mut().expect("root frame");
                let bounds = top.xf.edges(image.rect);
                top.children.push(json!({
                    "kind": "image",
                    "key": image.key.as_ref(),
                    "rect": rect_json(image.rect),
                    "bounds": edges_json(bounds),
                    "naturalSize": image.natural_size.map(|size| json!({ "width": size.width, "height": size.height })),
                    "opacity": image.opacity,
                    "clipped": is_clipped(bounds, canvas.width, canvas.height),
                }));
            }
            DisplayItem::FillPath { shape, paint } => {
                let top = stack.last_mut().expect("root frame");
                top.children.push(json!({
                    "kind": "path",
                    "segments": shape.segments.len(),
                    "paint": paint_json(paint),
                }));
            }
            DisplayItem::Canvas(canvas_item) => {
                let top = stack.last_mut().expect("root frame");
                let rect = Rect::new(0.0, 0.0, canvas_item.size.width, canvas_item.size.height);
                let bounds = top.xf.edges(rect);
                top.children.push(json!({
                    "kind": "canvas",
                    "size": { "width": canvas_item.size.width, "height": canvas_item.size.height },
                    "bounds": edges_json(bounds),
                }));
            }
            DisplayItem::ShaderFill { item, .. } => {
                let top = stack.last_mut().expect("root frame");
                let mut props = Map::new();
                props.insert("kind".into(), Value::String("shader".into()));
                insert_shader_props(&mut props, item);
                top.children.push(Value::Object(props));
            }
            DisplayItem::ShaderBackdrop { item } => {
                let top = stack.last_mut().expect("root frame");
                let mut props = Map::new();
                props.insert("kind".into(), Value::String("shaderBackdrop".into()));
                insert_shader_props(&mut props, item);
                top.children.push(Value::Object(props));
            }
        }
    }

    while stack.len() > 1 {
        let closed = stack.pop().expect("non-root frame").into_json();
        stack.last_mut().expect("parent frame").children.push(closed);
    }
    (stack.pop().expect("root frame").into_json(), texts, truncated)
}

fn text_node_json(item: &TextItem, xf: Xf, clip: Option<Edges>, width: f32, height: f32) -> Value {
    let rect = Rect::new(item.origin.x, item.origin.y, item.size.width, item.size.height);
    let bounds = xf.edges(rect);
    let font_size = text_font_size(item);
    let color = text_color(item);
    json!({
        "kind": "text",
        "text": item.text.text,
        "rect": rect_json(rect),
        "bounds": edges_json(bounds),
        "clip": clip.map(edges_json),
        "fontSize": font_size,
        "opacity": item.opacity,
        "color": color.map(rgba_hex),
        "clipped": is_clipped(bounds, width, height),
    })
}

fn insert_shader_props(props: &mut Map<String, Value>, item: &ShaderItem) {
    props.insert("role".into(), Value::String(format!("{:?}", item.role)));
    props.insert("size".into(), json!({ "width": item.size.width, "height": item.size.height }));
    props.insert("progress".into(), json!(item.progress));
    props.insert("time".into(), json!(item.time_s));
}

fn filters_json(filters: &[LayerFilter]) -> Value {
    Value::Array(
        filters
            .iter()
            .map(|filter| match filter {
                LayerFilter::Blur { sigma } => json!({ "kind": "blur", "sigma": sigma }),
                LayerFilter::DropShadow { offset_x, offset_y, sigma, color } => json!({
                    "kind": "dropShadow",
                    "offsetX": offset_x,
                    "offsetY": offset_y,
                    "sigma": sigma,
                    "color": rgba_hex(*color),
                }),
                LayerFilter::ColorMatrix(_) => json!({ "kind": "colorMatrix" }),
            })
            .collect(),
    )
}

fn blend_label(blend: LayerBlend) -> String {
    match blend {
        LayerBlend::Css(mode) => format!("{mode:?}"),
        LayerBlend::DestinationIn => "DestinationIn".to_owned(),
    }
}

fn paint_json(paint: &Paint) -> Value {
    match paint {
        Paint::Solid(color) => json!({ "kind": "solid", "color": rgba_hex(*color) }),
        Paint::Linear(gradient) => json!({ "kind": "linearGradient", "stops": gradient.stops.len() }),
        Paint::Radial(gradient) => json!({ "kind": "radialGradient", "stops": gradient.stops.len() }),
        Paint::Conic(gradient) => json!({ "kind": "conicGradient", "stops": gradient.stops.len() }),
    }
}

fn rect_json(rect: Rect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn edges_json(edges: Edges) -> Value {
    json!({ "left": edges.left, "top": edges.top, "right": edges.right, "bottom": edges.bottom })
}

fn is_clipped(bounds: Edges, width: f32, height: f32) -> bool {
    bounds.left < -0.5 || bounds.top < -0.5 || bounds.right > width + 0.5 || bounds.bottom > height + 0.5
}

fn rgba_hex(color: Rgba) -> String {
    if color.a == 255 {
        format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", color.r, color.g, color.b, color.a)
    }
}

fn hex_digest(bytes: &[u8; HEX_BYTES]) -> String {
    let mut out = String::with_capacity(HEX_BYTES * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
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

fn optional_bool(arguments: &Value, key: &str) -> Result<Option<bool>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(other) => Err(format!("`{key}` must be a boolean, got {other}")),
    }
}

fn optional_f64(arguments: &Value, key: &str) -> Result<Option<f64>, String> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a finite number, got {value}")),
    }
}

fn optional_scale(arguments: &Value) -> Result<f32, String> {
    optional_scale_with(arguments, 1.0)
}

fn optional_scale_with(arguments: &Value, default: f32) -> Result<f32, String> {
    match arguments.get("scale") {
        None | Some(Value::Null) => Ok(default),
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
    fn tools_list_offers_all_eleven_tools() {
        let response = reply(&request("tools/list", json!({})));
        let names: Vec<&str> = response["result"]["tools"]
            .as_array()
            .expect("a list")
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
                "diff",
                "inspect",
                "doctor",
                "skill",
                "audio_analyze",
                "audio_at"
            ]
        );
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

    #[test]
    fn unknown_tool_and_unexpected_tool_arguments_are_refused() {
        let missing = reply(&request("tools/call", json!({ "name": "nope", "arguments": {} })));
        assert_eq!(missing["error"]["code"], INVALID_PARAMS);
        assert!(missing["error"]["message"].as_str().is_some_and(|m| m.contains("doctor")));

        let bad_doctor = reply(&request("tools/call", json!({ "name": "doctor", "arguments": { "extra": true } })));
        assert_eq!(bad_doctor["error"]["code"], INVALID_PARAMS);

        let bad_strip = reply(&request(
            "tools/call",
            json!({ "name": "strip", "arguments": { "entry": "a.tsx", "output": "s.png", "unknown": 1 } }),
        ));
        assert_eq!(bad_strip["error"]["code"], INVALID_PARAMS);
    }

    fn call_in(cwd: &Path, name: &str, arguments: Value) -> (bool, Value) {
        let req = request("tools/call", json!({ "name": name, "arguments": arguments }));
        let resp = handle(&req, cwd, &Extensions::default()).expect("a reply");
        assert!(resp.get("error").is_none(), "unexpected JSON-RPC error: {resp}");
        let is_error = resp["result"]["isError"].as_bool().expect("isError");
        let text = resp["result"]["content"][0]["text"].as_str().expect("text");
        let body = if is_error { Value::String(text.to_owned()) } else { serde_json::from_str(text).expect("json") };
        (is_error, body)
    }

    #[test]
    fn audio_tools_measure_a_file_and_list_the_clips_at_a_time() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let made = std::process::Command::new(nsh_media::ffmpeg_binary())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-ac", "2"])
            .arg(dir.path().join("tone.wav"))
            .status()
            .is_ok_and(|status| status.success());
        if !made {
            return;
        }
        let (is_error, report) =
            call_in(dir.path(), "audio_analyze", json!({ "entry": "tone.wav", "waveform": "w.png" }));
        assert!(!is_error, "{report}");
        assert!(report["integratedLufs"].as_f64().is_some(), "{report}");
        assert!(dir.path().join("w.png").is_file());
        std::fs::write(
            dir.path().join("video.tsx"),
            "import { mount } from \"nsh\";\nimport { Audio, Composition } from \"nsh-motion\";\n\nfunction Scene() {\n  return <Audio src=\"tone.wav\" from={15} />;\n}\n\nmount(() => <Composition id=\"main\" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);\n",
        )
        .unwrap();
        let (is_error, report) = call_in(dir.path(), "audio_at", json!({ "entry": "video.tsx", "times": "0.25s,30" }));
        assert!(!is_error, "{report}");
        assert_eq!(report["times"][0]["clips"].as_array().expect("clips").len(), 0, "{report}");
        assert_eq!(report["times"][1]["clips"][0]["fileSeconds"], 0.5, "{report}");
        let (is_error, _) = call_in(dir.path(), "audio_at", json!({ "entry": "video.tsx", "times": "soon" }));
        assert!(is_error);
    }

    #[test]
    fn a_refused_audio_analyze_call_leaves_no_waveform_directory() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (is_error, _) =
            call_in(dir.path(), "audio_analyze", json!({ "entry": "missing.wav", "waveform": "out/w.png" }));
        assert!(is_error);
        let (is_error, _) = call_in(
            dir.path(),
            "audio_analyze",
            json!({ "entry": "video.tsx", "frames": "nonsense", "waveform": "out/w.png" }),
        );
        assert!(is_error);
        assert!(!dir.path().join("out").exists());
    }

    fn write_moving_scene(dir: &Path, text_x: &str) -> PathBuf {
        let entry = dir.join("video.tsx");
        std::fs::write(
            &entry,
            format!(
                r##"import {{ mount, Text, View }} from "nsh";
import {{ AbsoluteFill, Composition, Sequence, useCurrentFrame }} from "nsh-motion";

function Scene() {{
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{{{ backgroundColor: "#101820" }}}}>
      <Sequence from={{0}} durationInFrames={{6}} name="Intro">
        <View style={{{{ position: "absolute", left: frame() * 20, top: 20, width: 40, height: 40, backgroundColor: "#38bdf8" }}}} />
        <Text style={{{{ position: "absolute", left: {text_x}, top: 80, fontSize: 32, color: "#ffffff" }}}}>Hello Motion</Text>
      </Sequence>
    </AbsoluteFill>
  );
}}

mount(() => <Composition id="main" width={{320}} height={{180}} fps={{30}} durationInFrames={{6}} component={{Scene}} />);
"##
            ),
        )
        .expect("entry");
        entry
    }

    #[test]
    fn doctor_tool_returns_structured_environment_status() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (is_error, body) = call_in(dir.path(), "doctor", json!({}));
        assert!(!is_error);
        assert_eq!(body["command"], "doctor");
        assert!(body["ok"].is_boolean());
        let checks = body["checks"].as_array().expect("checks");
        let names: Vec<&str> = checks.iter().filter_map(|item| item["name"].as_str()).collect();
        assert!(names.contains(&"ffmpeg") && names.contains(&"painters"));
    }

    #[test]
    fn strip_tool_generates_plain_and_onion_sheets_and_validates_inputs() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical");
        write_moving_scene(&root, "16");

        let (err, plain) = call_in(
            &root,
            "strip",
            json!({
                "entry": "video.tsx",
                "output": "out/plain.png",
                "count": 4,
                "cols": 2,
                "scale": 1.0,
                "onion": false,
            }),
        );
        assert!(!err, "{plain}");
        assert_eq!(plain["command"], "strip");
        assert_eq!(plain["onion"], false);
        assert_eq!(plain["frames"], json!([0, 2, 3, 5]));

        let (err, onion) = call_in(
            &root,
            "strip",
            json!({
                "entry": "video.tsx",
                "output": "out/onion.png",
                "count": 4,
                "cols": 2,
                "scale": 1.0,
                "onion": true,
            }),
        );
        assert!(!err, "{onion}");
        assert_eq!(onion["onion"], true);
        assert_eq!((&onion["width"], &onion["height"]), (&plain["width"], &plain["height"]));
        assert_ne!(
            std::fs::read(root.join("out/plain.png")).expect("plain"),
            std::fs::read(root.join("out/onion.png")).expect("onion")
        );

        let (conflict, msg) =
            call_in(&root, "strip", json!({ "entry": "video.tsx", "output": "out/bad.png", "count": 4, "every": 0.5 }));
        assert!(conflict);
        assert!(msg.as_str().is_some_and(|text| text.contains("not both")));

        let (escape, _) = call_in(&root, "strip", json!({ "entry": "video.tsx", "output": "../escape.png" }));
        assert!(escape);
    }

    #[test]
    fn check_tool_validates_and_reports_findings() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical");
        write_moving_scene(&root, "16");
        let (err, clean) = call_in(&root, "check", json!({ "entry": "video.tsx", "scale": 1.0 }));
        assert!(!err, "{clean}");
        assert_eq!(clean["command"], "check");
        assert_eq!(clean["composition"], "main");
        assert_eq!(clean["errors"], 0);

        write_moving_scene(&root, "290");
        let (err, clipped) = call_in(&root, "check", json!({ "entry": "video.tsx", "scale": 1.0 }));
        assert!(!err, "{clipped}");
        assert_eq!(clipped["errors"], 1);
        assert_eq!(clipped["findings"][0]["code"], "MOTION_E001");

        std::fs::write(root.join("broken.tsx"), "mount(() => <Composition id=\"x\"").expect("broken");
        let (err, _) = call_in(&root, "check", json!({ "entry": "broken.tsx" }));
        assert!(err);
    }

    #[test]
    fn diff_tool_compares_stills_and_writes_diff_image() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical");
        write_moving_scene(&root, "16");
        let (err, _) = call_in(&root, "still", json!({ "entry": "video.tsx", "output": "a.png", "frame": 0 }));
        assert!(!err);
        let (err, _) = call_in(&root, "still", json!({ "entry": "video.tsx", "output": "b.png", "frame": 4 }));
        assert!(!err);

        let (err, same) = call_in(&root, "diff", json!({ "a": "a.png", "b": "a.png" }));
        assert!(!err, "{same}");
        assert_eq!(same["passed"], true);
        assert_eq!(same["compared"], 1);
        assert!(same["image"].is_null());

        let (err, changed) =
            call_in(&root, "diff", json!({ "a": "a.png", "b": "b.png", "output": "out/diff.png", "threshold": 0.999 }));
        assert!(!err, "{changed}");
        assert_eq!(changed["passed"], false);
        assert_eq!(changed["worst"]["frame"], 0);
        assert!(root.join("out/diff.png").is_file());

        let (bad_ext, _) = call_in(&root, "diff", json!({ "a": "a.png", "b": "b.png", "output": "out/diff.jpg" }));
        assert!(bad_ext);
    }

    #[test]
    fn inspect_tool_returns_scene_tree_tracks_and_texts() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path().canonicalize().expect("canonical");
        write_moving_scene(&root, "frame() * 10");

        let (err, f0) = call_in(&root, "inspect", json!({ "entry": "video.tsx", "frame": 0 }));
        assert!(!err, "{f0}");
        let (err, f4) = call_in(&root, "inspect", json!({ "entry": "video.tsx", "frame": 4 }));
        assert!(!err, "{f4}");

        assert_eq!(f0["command"], "inspect");
        assert_eq!(f0["composition"], "main");
        assert_eq!(f0["tracks"][0]["name"], "Intro");
        assert_ne!(f0["displayListHash"], f4["displayListHash"]);
        assert_eq!(f0["texts"][0]["text"], "Hello Motion");
        let x0 = f0["texts"][0]["bounds"]["left"].as_f64().expect("x0");
        let x4 = f4["texts"][0]["bounds"]["left"].as_f64().expect("x4");
        assert!((x4 - x0 - 40.0).abs() < 0.1, "x0={x0}, x4={x4}");
        assert_eq!(f0["tree"]["kind"], "root");
        assert!(!f0["tree"]["children"].as_array().expect("children").is_empty());

        let (oob, _) = call_in(&root, "inspect", json!({ "entry": "video.tsx", "frame": 99 }));
        assert!(oob);
    }
}
