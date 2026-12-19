use std::{
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use clap::ValueEnum;
use nsh_media::{decode_mono, ffmpeg_binary};
use serde_json::{Value, json};

use crate::error::Error;

const SAMPLE_RATE: u32 = 48_000;
const DEFAULT_PAUSE_SECONDS: f64 = 0.5;
const TRIM_PEAK: f32 = 0.01;
const TRIM_PAD_MS: f64 = 20.0;
const SILENCE_RMS: f32 = 0.01;
const SILENCE_WINDOW_MS: f64 = 10.0;
const MIN_SILENCE_MS: f64 = 60.0;
const SNAP_MS: f64 = 150.0;
const DECLICK_MS: f64 = 5.0;
const MAX_PAUSE_SECONDS: f64 = 600.0;
const MAX_SAMPLES: usize = ((u32::MAX - 36) / 2) as usize;
const RATE_RANGE: std::ops::RangeInclusive<u32> = 50..=600;
const NORMAL_RATE: f64 = 175.0;
const CACHE_FORMAT: &str = "supermotion voice 1";
const CACHE_DIR: &str = ".supermotion/voice-cache";
const WORD_TIMING: &str = "estimated";
const CUE_CHARS: i64 = 42;
const CUE_MS: i64 = 4000;
const CUE_GAP_MS: i64 = 800;
const POWERSHELL_SPEAK: &str = "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Add-Type -AssemblyName System.Speech; $speech = New-Object System.Speech.Synthesis.SpeechSynthesizer; try { if ($env:NSH_VOICE_NAME) { $speech.SelectVoice($env:NSH_VOICE_NAME) }; $speech.Rate = [int]$env:NSH_VOICE_RATE; $speech.SetOutputToWaveFile($env:NSH_VOICE_OUT); $speech.Speak([Console]::In.ReadToEnd()) } finally { $speech.Dispose() }";
const POWERSHELL_VOICES: &str = "Add-Type -AssemblyName System.Speech; $speech = New-Object System.Speech.Synthesis.SpeechSynthesizer; try { $speech.GetInstalledVoices() | ForEach-Object { $_.VoiceInfo.Name } } finally { $speech.Dispose() }";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum VoiceEngine {
    Auto,
    Say,
    Espeak,
    Piper,
    Powershell,
    Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum TranscribeEngine {
    Auto,
    WhisperCpp,
    Whisper,
    Command,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scene {
    pub id: String,
    pub text: String,
    pub voice: Option<String>,
    pub pause_after: Option<f64>,
}

pub(crate) fn parse_script(path: &Path, text: &str) -> Result<Vec<Scene>, Error> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let extension = path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase);
    let scenes = match extension.as_deref() {
        Some("txt") => paragraph_scenes(text, false),
        Some("md") => paragraph_scenes(text, true),
        Some("json") => json_scenes(text)?,
        _ => {
            return Err(Error::invalid(format!("voice reads a .txt, .md or .json script; got {}", path.display())));
        }
    };
    if scenes.is_empty() {
        return Err(Error::invalid(format!("{} has no text to speak", path.display())));
    }
    Ok(scenes)
}

fn paragraph_scenes(text: &str, markdown: bool) -> Vec<Scene> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = if markdown { markdown_text(line) } else { line.to_owned() };
        if line.trim().is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    paragraphs
        .iter()
        .map(|paragraph| normalized(paragraph))
        .filter(|text| !text.is_empty())
        .enumerate()
        .map(|(index, text)| Scene { id: format!("scene-{}", index + 1), text, voice: None, pause_after: None })
        .collect()
}

fn markdown_text(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.starts_with("```") {
        return String::new();
    }
    let unheaded = match trimmed.trim_start_matches('#') {
        rest if rest.len() < trimmed.len() && rest.starts_with(' ') => rest.trim_start(),
        _ => trimmed,
    };
    let item = unheaded
        .strip_prefix("- ")
        .or_else(|| unheaded.strip_prefix("* "))
        .or_else(|| unheaded.strip_prefix("+ "))
        .or_else(|| ordered_item(unheaded))
        .unwrap_or(unheaded);
    item.to_owned()
}

fn ordered_item(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| line[digits..].strip_prefix(". ")).flatten()
}

fn json_scenes(text: &str) -> Result<Vec<Scene>, Error> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| Error::invalid(format!("the script is not JSON: {error}")))?;
    let items = value.as_array().ok_or_else(|| {
        Error::invalid(r#"a JSON script is an array of {"id", "text", "voice"?, "pauseAfter"?} objects"#)
    })?;
    let mut scenes: Vec<Scene> = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let scene = json_scene(index, item)?;
        if scenes.iter().any(|earlier| earlier.id == scene.id) {
            return Err(Error::invalid(format!(
                "scene {} repeats the id {:?}; ids must be unique",
                index + 1,
                scene.id
            )));
        }
        scenes.push(scene);
    }
    Ok(scenes)
}

fn json_scene(index: usize, item: &Value) -> Result<Scene, Error> {
    let number = index + 1;
    let object =
        item.as_object().ok_or_else(|| Error::invalid(format!("scene {number} must be an object, got {item}")))?;
    if let Some(key) = object.keys().find(|key| !matches!(key.as_str(), "id" | "text" | "voice" | "pauseAfter")) {
        return Err(Error::invalid(format!(
            "scene {number} has the unknown key {key:?}; the keys are id, text, voice and pauseAfter"
        )));
    }
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Error::invalid(format!("scene {number} needs an id: a non-empty string")))?;
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .map(normalized)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Error::invalid(format!("scene {id:?} needs text: a non-empty string")))?;
    let voice = match object.get("voice") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .map(str::trim)
                .filter(|voice| !voice.is_empty())
                .ok_or_else(|| Error::invalid(format!("scene {id:?}: voice must be a non-empty string, got {value}")))?
                .to_owned(),
        ),
    };
    let pause_after = match object.get("pauseAfter") {
        None => None,
        Some(value) => {
            Some(value.as_f64().filter(|seconds| (0.0..=MAX_PAUSE_SECONDS).contains(seconds)).ok_or_else(|| {
                Error::invalid(format!(
                    "scene {id:?}: pauseAfter must be from 0 to {MAX_PAUSE_SECONDS} seconds, got {value}"
                ))
            })?)
        }
    };
    Ok(Scene { id: id.to_owned(), text, voice, pause_after })
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Synth {
    Say,
    Espeak,
    Piper,
    Powershell,
    Command(String),
}

impl Synth {
    fn id(&self) -> String {
        match self {
            Self::Say => "say".to_owned(),
            Self::Espeak => "espeak-ng".to_owned(),
            Self::Piper => "piper".to_owned(),
            Self::Powershell => "powershell".to_owned(),
            Self::Command(template) => format!("command {template}"),
        }
    }
}

fn resolve(engine: VoiceEngine, command: Option<&str>) -> Result<Synth, Error> {
    match (engine, command) {
        (VoiceEngine::Command, Some(template)) => {
            check_command(template, &["{out}"])?;
            Ok(Synth::Command(template.to_owned()))
        }
        (VoiceEngine::Command, None) => {
            Err(Error::invalid(r#"--engine command needs --command "tool {text} {out}" (no shell: quote with " or ')"#))
        }
        (_, Some(_)) => Err(Error::invalid("--command goes with --engine command")),
        (VoiceEngine::Auto, None) => auto_engine(),
        (VoiceEngine::Say, None) => Ok(Synth::Say),
        (VoiceEngine::Espeak, None) => Ok(Synth::Espeak),
        (VoiceEngine::Piper, None) => Ok(Synth::Piper),
        (VoiceEngine::Powershell, None) => Ok(Synth::Powershell),
    }
}

fn auto_engine() -> Result<Synth, Error> {
    [("say", Synth::Say), ("espeak-ng", Synth::Espeak), ("powershell", Synth::Powershell)]
        .into_iter()
        .find(|(program, _)| find_program(program).is_some())
        .map(|(_, synth)| synth)
        .ok_or_else(|| {
            Error::invalid(
                r#"no speech engine found: install say (macOS), espeak-ng, or use PowerShell on Windows; or pass --engine command --command "tool {text} {out}""#,
            )
        })
}

fn check_command(template: &str, placeholders: &[&str]) -> Result<(), Error> {
    let words = command_words(template)?;
    let Some((program, arguments)) = words.split_first() else {
        return Err(Error::invalid("the command is empty"));
    };
    if program.contains('{') {
        return Err(Error::invalid(format!(
            "the command must start with the tool's name, not a placeholder: {template}"
        )));
    }
    for placeholder in placeholders {
        if !arguments.iter().any(|argument| argument.contains(placeholder)) {
            return Err(Error::invalid(format!("the command must contain {placeholder}: {template}")));
        }
    }
    Ok(())
}

fn command_words(template: &str) -> Result<Vec<String>, Error> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut open = false;
    for character in template.chars() {
        match quote {
            Some(mark) if character == mark => quote = None,
            Some(_) => word.push(character),
            None if character == '"' || character == '\'' => {
                quote = Some(character);
                open = true;
            }
            None if character.is_whitespace() => {
                if open {
                    words.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            None => {
                word.push(character);
                open = true;
            }
        }
    }
    if quote.is_some() {
        return Err(Error::invalid(format!("the command has an unclosed quote: {template}")));
    }
    if open {
        words.push(word);
    }
    if words.is_empty() {
        return Err(Error::invalid("the command is empty"));
    }
    Ok(words)
}

fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        filled.push_str(&rest[..start]);
        let after = &rest[start..];
        match values.iter().find(|(name, _)| after[1..].starts_with(name) && after[1 + name.len()..].starts_with('}')) {
            Some(&(name, value)) => {
                filled.push_str(value);
                rest = &after[name.len() + 2..];
            }
            None => {
                filled.push('{');
                rest = &after[1..];
            }
        }
    }
    filled.push_str(rest);
    filled
}

#[derive(Debug, PartialEq)]
struct Invocation {
    program: String,
    args: Vec<String>,
    stdin: Option<String>,
    env: Vec<(&'static str, String)>,
}

fn option(args: &mut Vec<String>, flag: &str, value: Option<String>) {
    if let Some(value) = value {
        args.push(flag.to_owned());
        args.push(value);
    }
}

fn invocation(
    synth: &Synth,
    text: &str,
    voice: Option<&str>,
    rate: Option<u32>,
    out: &Path,
) -> Result<Invocation, Error> {
    let out = out.to_string_lossy().into_owned();
    let speech = |program: &str, args: Vec<String>| Invocation {
        program: program.to_owned(),
        args,
        stdin: Some(text.to_owned()),
        env: Vec::new(),
    };
    match synth {
        Synth::Say => {
            let mut args = Vec::new();
            option(&mut args, "-v", voice.map(str::to_owned));
            option(&mut args, "-r", rate.map(|value| value.to_string()));
            args.push("--file-format=WAVE".to_owned());
            args.push(format!("--data-format=LEI16@{SAMPLE_RATE}"));
            args.push("-o".to_owned());
            args.push(out);
            Ok(speech("say", args))
        }
        Synth::Espeak => {
            let mut args = vec!["--stdin".to_owned()];
            option(&mut args, "-v", voice.map(str::to_owned));
            option(&mut args, "-s", rate.map(|value| value.to_string()));
            args.push("-w".to_owned());
            args.push(out);
            Ok(speech("espeak-ng", args))
        }
        Synth::Piper => {
            let model = voice.ok_or_else(|| Error::invalid("piper needs --voice PATH to an .onnx voice model"))?;
            let mut args = vec!["--model".to_owned(), model.to_owned(), "--output_file".to_owned(), out];
            option(&mut args, "--length_scale", rate.map(|value| format!("{:.3}", NORMAL_RATE / f64::from(value))));
            Ok(speech("piper", args))
        }
        Synth::Powershell => {
            let step =
                rate.map_or(0, |value| ((f64::from(value) - NORMAL_RATE) / 25.0).round().clamp(-10.0, 10.0) as i32);
            Ok(Invocation {
                program: "powershell".to_owned(),
                args: vec![
                    "-NoProfile".to_owned(),
                    "-NonInteractive".to_owned(),
                    "-Command".to_owned(),
                    POWERSHELL_SPEAK.to_owned(),
                ],
                stdin: Some(text.to_owned()),
                env: vec![
                    ("NSH_VOICE_OUT", out),
                    ("NSH_VOICE_NAME", voice.unwrap_or("").to_owned()),
                    ("NSH_VOICE_RATE", step.to_string()),
                ],
            })
        }
        Synth::Command(template) => {
            let words = command_words(template)?;
            let Some((program, arguments)) = words.split_first() else {
                return Err(Error::invalid("the command is empty"));
            };
            let rate_text = rate.map_or_else(String::new, |value| value.to_string());
            let values =
                [("text", text), ("out", out.as_str()), ("voice", voice.unwrap_or("")), ("rate", rate_text.as_str())];
            let uses_text = arguments.iter().any(|argument| argument.contains("{text}"));
            Ok(Invocation {
                program: program.clone(),
                args: arguments.iter().map(|argument| fill(argument, &values)).collect(),
                stdin: (!uses_text).then(|| text.to_owned()),
                env: Vec::new(),
            })
        }
    }
}

fn run(invocation: &Invocation) -> Result<(), Error> {
    let mut command = Command::new(&invocation.program);
    command
        .args(&invocation.args)
        .stdin(if invocation.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for (key, value) in &invocation.env {
        command.env(key, value);
    }
    let mut child = command.spawn().map_err(|error| Error::io(format!("starting {}", invocation.program), error))?;
    if let (Some(text), Some(mut stdin)) = (&invocation.stdin, child.stdin.take()) {
        match stdin.write_all(text.as_bytes()) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::BrokenPipe => {}
            Err(error) => return Err(Error::io(format!("sending the text to {}", invocation.program), error)),
        }
    }
    let output =
        child.wait_with_output().map_err(|error| Error::io(format!("waiting for {}", invocation.program), error))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut tail: Vec<&str> = stderr.lines().rev().take(3).collect();
    tail.reverse();
    Err(Error::invalid(format!("{} failed ({}): {}", invocation.program, output.status, tail.join(" | "))))
}

fn capture(program: &str, args: &[&str]) -> Result<String, Error> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| Error::io(format!("starting {program}"), error))?;
    if !output.status.success() {
        return Err(Error::invalid(format!("{program} could not list its voices ({})", output.status)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    let suffixes: &[&str] = if cfg!(windows) { &["", ".exe"][..] } else { &[""][..] };
    let dirs = std::env::split_paths(&std::env::var_os("PATH")?).collect::<Vec<_>>();
    dirs.iter()
        .flat_map(|dir| suffixes.iter().map(move |suffix| dir.join(format!("{name}{suffix}"))))
        .find(|candidate| candidate.is_file())
}

pub(crate) fn speech_engines() -> Vec<&'static str> {
    ["say", "espeak-ng", "piper", "powershell"].into_iter().filter(|program| find_program(program).is_some()).collect()
}

pub(crate) fn transcribers() -> Vec<&'static str> {
    ["whisper-cli", "whisper"].into_iter().filter(|program| find_program(program).is_some()).collect()
}

pub(crate) fn listed_voices() -> Result<Vec<String>, Error> {
    let mut lines = Vec::new();
    if find_program("say").is_some() {
        lines.extend(say_voices(&capture("say", &["-v", "?"])?).into_iter().map(|voice| format!("say\t{voice}")));
    }
    if find_program("espeak-ng").is_some() {
        lines.extend(
            espeak_voices(&capture("espeak-ng", &["--voices"])?)
                .into_iter()
                .map(|(language, name)| format!("espeak-ng\t{language}\t{name}")),
        );
    }
    if find_program("powershell").is_some() {
        let names = capture("powershell", &["-NoProfile", "-NonInteractive", "-Command", POWERSHELL_VOICES])?;
        lines.extend(
            names.lines().map(str::trim).filter(|name| !name.is_empty()).map(|name| format!("powershell\t{name}")),
        );
    }
    if lines.is_empty() {
        return Err(Error::invalid("no speech engine found to list voices from: install say, espeak-ng or PowerShell"));
    }
    Ok(lines)
}

fn say_voices(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter_map(|line| {
            let (left, _) = line.split_once(" # ")?;
            let mut fields: Vec<&str> = left.split_whitespace().collect();
            fields.pop()?;
            (!fields.is_empty()).then(|| fields.join(" "))
        })
        .collect()
}

fn espeak_voices(listing: &str) -> Vec<(String, String)> {
    listing
        .lines()
        .filter(|line| !line.trim_start().starts_with("Pty"))
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            Some((fields.get(1)?.to_string(), fields.get(3)?.to_string()))
        })
        .collect()
}

#[derive(Debug)]
pub(crate) struct Synthesis {
    pub script: PathBuf,
    pub output: PathBuf,
    pub timings: PathBuf,
    pub voice: Option<String>,
    pub rate: Option<u32>,
    pub engine: VoiceEngine,
    pub command: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Synthesized {
    pub duration: f64,
    pub scenes: usize,
    pub cached: usize,
    pub engine: String,
}

#[derive(Debug, PartialEq)]
struct WordSpan {
    text: String,
    start_ms: f64,
    end_ms: f64,
}

#[derive(Debug, PartialEq)]
struct Clip {
    samples: Vec<f32>,
    words: Vec<WordSpan>,
}

pub(crate) fn synthesize(request: &Synthesis) -> Result<Synthesized, Error> {
    if let Some(rate) = request.rate
        && !RATE_RANGE.contains(&rate)
    {
        return Err(Error::invalid(format!("--rate is words per minute, from 50 to 600; got {rate}")));
    }
    refuse_shared_paths(request)?;
    let text = std::fs::read_to_string(&request.script)
        .map_err(|error| Error::io(format!("reading {}", request.script.display()), error))?;
    let scenes = parse_script(&request.script, &text)?;
    let synth = resolve(request.engine, request.command.as_deref())?;
    if synth == Synth::Say {
        check_say_voices(&scenes, request.voice.as_deref())?;
    }
    let cache = parent_of(&request.output).join(CACHE_DIR);
    std::fs::create_dir_all(&cache).map_err(|error| Error::io(format!("creating {}", cache.display()), error))?;
    let mut clips = Vec::with_capacity(scenes.len());
    let mut cached = 0;
    for scene in &scenes {
        let voice = scene.voice.as_deref().or(request.voice.as_deref());
        let key = cache_key(&synth.id(), voice, request.rate, &scene.text);
        let stored = cache.join(format!("{key}.wav"));
        if stored.is_file() {
            cached += 1;
        } else {
            let raw = cache.join(format!("{key}.synth.wav"));
            store_scene(&synth, scene, voice, request.rate, &raw, &stored)?;
        }
        let decoded = decode_mono(&stored, SAMPLE_RATE)?;
        clips.push(clip_of(&scene.text, decoded.samples.clone()));
    }
    let mut samples: Vec<f32> = Vec::new();
    let mut scene_json = Vec::with_capacity(scenes.len());
    let last = scenes.len() - 1;
    for (index, (scene, clip)) in scenes.iter().zip(clips).enumerate() {
        let start_ms = samples.len() as f64 * 1000.0 / f64::from(SAMPLE_RATE);
        let end_ms = start_ms + clip.samples.len() as f64 * 1000.0 / f64::from(SAMPLE_RATE);
        let words: Vec<Value> = clip
            .words
            .iter()
            .map(|word| {
                json!({
                    "text": word.text,
                    "startMs": (start_ms + word.start_ms).round() as i64,
                    "endMs": (start_ms + word.end_ms).round() as i64,
                })
            })
            .collect();
        scene_json.push(json!({
            "id": scene.id,
            "text": scene.text,
            "start": ms_to_seconds(start_ms),
            "end": ms_to_seconds(end_ms),
            "words": words,
        }));
        ensure_fits_wav(samples.len() + clip.samples.len())?;
        samples.extend_from_slice(&clip.samples);
        let pause = scene.pause_after.unwrap_or(if index == last { 0.0 } else { DEFAULT_PAUSE_SECONDS });
        let pause_samples = (pause * f64::from(SAMPLE_RATE)).round() as usize;
        ensure_fits_wav(samples.len() + pause_samples)?;
        samples.resize(samples.len() + pause_samples, 0.0);
    }
    let duration = ms_to_seconds(samples.len() as f64 * 1000.0 / f64::from(SAMPLE_RATE));
    write_file(&request.output, &wav_bytes(&samples))?;
    let timings = json!({"duration": duration, "wordTiming": WORD_TIMING, "scenes": scene_json});
    write_file(&request.timings, pretty(&timings)?.as_bytes())?;
    Ok(Synthesized { duration, scenes: scenes.len(), cached, engine: synth.id() })
}

fn refuse_shared_paths(request: &Synthesis) -> Result<(), Error> {
    if is_same_file(&request.output, &request.script) {
        return Err(Error::invalid(format!("-o {} is the script; choose another output", request.output.display())));
    }
    if is_same_file(&request.timings, &request.script) {
        return Err(Error::invalid(format!(
            "--timings {} is the script; choose another --timings",
            request.timings.display()
        )));
    }
    if is_same_file(&request.timings, &request.output) {
        return Err(Error::invalid(format!(
            "--timings {} and -o {} are the same file; choose another --timings",
            request.timings.display(),
            request.output.display()
        )));
    }
    Ok(())
}

fn is_same_file(first: &Path, second: &Path) -> bool {
    match (same_file::Handle::from_path(first), same_file::Handle::from_path(second)) {
        (Ok(first), Ok(second)) => first == second,
        _ => resolved_path(first) == resolved_path(second),
    }
}

fn resolved_path(path: &Path) -> PathBuf {
    match (parent_of(path).canonicalize(), path.file_name()) {
        (Ok(parent), Some(name)) => parent.join(name),
        _ => path.to_path_buf(),
    }
}

fn check_say_voices(scenes: &[Scene], default: Option<&str>) -> Result<(), Error> {
    let named: Vec<&str> = scenes.iter().filter_map(|scene| scene.voice.as_deref()).chain(default).collect();
    if named.is_empty() {
        return Ok(());
    }
    let known = say_voices(&capture("say", &["-v", "?"])?);
    match named.into_iter().find(|name| !known_say_voice(&known, name)) {
        Some(name) => {
            Err(Error::invalid(format!("say has no voice named {name:?}; run supermotion voices to list them")))
        }
        None => Ok(()),
    }
}

fn known_say_voice(known: &[String], name: &str) -> bool {
    known.iter().any(|voice| voice.eq_ignore_ascii_case(name) || short_say_name(voice).eq_ignore_ascii_case(name))
}

fn short_say_name(voice: &str) -> &str {
    voice.split_once(" (").map_or(voice, |(short, _)| short)
}

fn store_scene(
    synth: &Synth,
    scene: &Scene,
    voice: Option<&str>,
    rate: Option<u32>,
    raw: &Path,
    stored: &Path,
) -> Result<(), Error> {
    remove_if_present(raw)?;
    let outcome = synthesise_scene(synth, scene, voice, rate, raw, stored);
    let cleanup = remove_if_present(raw);
    outcome.and(cleanup)
}

fn synthesise_scene(
    synth: &Synth,
    scene: &Scene,
    voice: Option<&str>,
    rate: Option<u32>,
    raw: &Path,
    stored: &Path,
) -> Result<(), Error> {
    run(&invocation(synth, &scene.text, voice, rate, raw)?)?;
    let decoded = decode_mono(raw, SAMPLE_RATE)?;
    let trimmed = trim(&decoded.samples, &scene.id)?;
    write_atomically(stored, &wav_bytes(&trimmed))
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let partial = path.with_extension("partial");
    let outcome = write_file(&partial, bytes).and_then(|()| {
        std::fs::rename(&partial, path)
            .map_err(|error| Error::io(format!("moving {} to {}", partial.display(), path.display()), error))
    });
    outcome.or_else(|error| remove_if_present(&partial).and(Err(error)))
}

fn remove_if_present(path: &Path) -> Result<(), Error> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Error::io(format!("removing {}", path.display()), error)),
    }
}

fn ensure_fits_wav(length: usize) -> Result<(), Error> {
    if length <= MAX_SAMPLES {
        return Ok(());
    }
    let seconds = |samples: usize| samples as f64 / f64::from(SAMPLE_RATE);
    Err(Error::invalid(format!(
        "the narration is {:.0} s long; a 16-bit WAV holds at most {:.0} s, so split the script",
        seconds(length),
        seconds(MAX_SAMPLES)
    )))
}

fn parent_of(path: &Path) -> &Path {
    path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

fn ms_to_seconds(ms: f64) -> f64 {
    ms.round() / 1000.0
}

fn cache_key(engine: &str, voice: Option<&str>, rate: Option<u32>, text: &str) -> String {
    let rate_text = rate.map_or_else(String::new, |value| value.to_string());
    let mut hasher = blake3::Hasher::new();
    for field in [CACHE_FORMAT, engine, voice.unwrap_or(""), rate_text.as_str(), text] {
        hasher.update(field.as_bytes());
        hasher.update(&[0]);
    }
    hasher.finalize().to_hex().to_string()
}

fn trim(samples: &[f32], id: &str) -> Result<Vec<f32>, Error> {
    let pad = (TRIM_PAD_MS * f64::from(SAMPLE_RATE) / 1000.0) as usize;
    let (Some(first), Some(last)) = (
        samples.iter().position(|sample| sample.abs() >= TRIM_PEAK),
        samples.iter().rposition(|sample| sample.abs() >= TRIM_PEAK),
    ) else {
        return Err(Error::invalid(format!("scene {id:?} came back silent: its engine produced no audible speech")));
    };
    let start = first.saturating_sub(pad);
    let end = (last + 1 + pad).min(samples.len());
    let mut clip = samples[start..end].to_vec();
    declick(&mut clip);
    Ok(clip)
}

fn declick(samples: &mut [f32]) {
    let ramp = ((DECLICK_MS * f64::from(SAMPLE_RATE) / 1000.0) as usize).min(samples.len() / 2);
    let length = samples.len();
    for index in 0..ramp {
        let gain = index as f32 / ramp as f32;
        samples[index] *= gain;
        samples[length - 1 - index] *= gain;
    }
}

fn clip_of(text: &str, samples: Vec<f32>) -> Clip {
    let duration_ms = samples.len() as f64 * 1000.0 / f64::from(SAMPLE_RATE);
    let words = estimate_words(text, duration_ms, &silences(&samples));
    Clip { samples, words }
}

fn silences(samples: &[f32]) -> Vec<(f64, f64)> {
    let window = (SILENCE_WINDOW_MS * f64::from(SAMPLE_RATE) / 1000.0) as usize;
    let quiet: Vec<bool> = samples.chunks(window).map(|chunk| rms(chunk) < SILENCE_RMS).collect();
    let mut runs = Vec::new();
    let mut run_start: Option<usize> = None;
    for (index, &is_quiet) in quiet.iter().enumerate() {
        match (is_quiet, run_start) {
            (true, None) => run_start = Some(index),
            (false, Some(start)) => {
                runs.push((start, index));
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(start) = run_start {
        runs.push((start, quiet.len()));
    }
    runs.into_iter()
        .map(|(first, end)| (first as f64 * SILENCE_WINDOW_MS, end as f64 * SILENCE_WINDOW_MS))
        .filter(|(start, end)| end - start >= MIN_SILENCE_MS)
        .collect()
}

fn rms(chunk: &[f32]) -> f32 {
    (chunk.iter().map(|sample| sample * sample).sum::<f32>() / chunk.len() as f32).sqrt()
}

fn estimate_words(text: &str, duration_ms: f64, silences: &[(f64, f64)]) -> Vec<WordSpan> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let weights: Vec<f64> = words.iter().map(|word| weight(word)).collect();
    let total: f64 = weights.iter().sum();
    let mut boundaries = vec![0.0];
    let mut used = 0.0;
    for part in &weights[..weights.len() - 1] {
        used += part;
        boundaries.push(snap(duration_ms * used / total, silences));
    }
    boundaries.push(duration_ms);
    for index in 1..boundaries.len() {
        if boundaries[index] < boundaries[index - 1] {
            boundaries[index] = boundaries[index - 1];
        }
    }
    words
        .iter()
        .enumerate()
        .map(|(index, word)| WordSpan {
            text: (*word).to_owned(),
            start_ms: boundaries[index],
            end_ms: boundaries[index + 1],
        })
        .collect()
}

fn snap(boundary: f64, silences: &[(f64, f64)]) -> f64 {
    silences
        .iter()
        .map(|(start, end)| (start + end) / 2.0)
        .filter(|middle| (middle - boundary).abs() <= SNAP_MS)
        .min_by(|a, b| (a - boundary).abs().total_cmp(&(b - boundary).abs()))
        .unwrap_or(boundary)
}

fn weight(word: &str) -> f64 {
    let base = if word.chars().any(|character| character.is_ascii_alphabetic()) {
        syllables(word) as f64
    } else {
        word.chars().filter(|character| !character.is_whitespace()).count().max(1) as f64
    };
    let pause = match word.chars().last() {
        Some(',' | ';' | ':' | '，' | '、' | '；') => 1.0,
        Some('.' | '!' | '?' | '。' | '！' | '？') => 2.0,
        _ => 0.0,
    };
    base + pause
}

fn syllables(word: &str) -> usize {
    let letters: Vec<char> = word.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()).collect();
    let vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let mut groups = 0;
    let mut in_vowel = false;
    for &letter in &letters {
        let is_vowel = vowel(letter);
        if is_vowel && !in_vowel {
            groups += 1;
        }
        in_vowel = is_vowel;
    }
    let silent_e = letters.len() >= 3
        && letters.last() == Some(&'e')
        && !vowel(letters[letters.len() - 2])
        && letters[letters.len() - 2] != 'l';
    if groups > 1 && silent_e {
        groups -= 1;
    }
    groups.max(1)
}

pub(crate) fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_length = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_length).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_length.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    std::fs::write(path, bytes).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}

fn pretty(value: &Value) -> Result<String, Error> {
    let mut text =
        serde_json::to_string_pretty(value).map_err(|error| Error::invalid(format!("writing JSON: {error}")))?;
    text.push('\n');
    Ok(text)
}

#[derive(Debug)]
pub(crate) struct Transcription {
    pub audio: PathBuf,
    pub output: PathBuf,
    pub engine: TranscribeEngine,
    pub model: Option<String>,
    pub command: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Transcribed {
    pub words: usize,
    pub engine: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CaptionWord {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaptionFormat {
    Json,
    Srt,
    Vtt,
}

enum Transcriber {
    WhisperCpp { model: String },
    Whisper { model: String },
    Command(String),
}

impl Transcriber {
    fn name(&self) -> &'static str {
        match self {
            Self::WhisperCpp { .. } => "whisper-cpp",
            Self::Whisper { .. } => "whisper",
            Self::Command(_) => "command",
        }
    }
}

pub(crate) fn transcribe(request: &Transcription) -> Result<Transcribed, Error> {
    let format = caption_format(&request.output)?;
    if !request.audio.is_file() {
        return Err(Error::invalid(format!("no audio file at {}", request.audio.display())));
    }
    let transcriber = resolve_transcriber(request.engine, request.model.as_deref(), request.command.as_deref())?;
    let work = tempfile::tempdir().map_err(|error| Error::io("creating a temp dir", error))?;
    let wav = work.path().join("audio.wav");
    run(&Invocation {
        program: ffmpeg_binary(),
        args: vec![
            "-nostdin".to_owned(),
            "-v".to_owned(),
            "error".to_owned(),
            "-y".to_owned(),
            "-i".to_owned(),
            text_of(&request.audio),
            "-vn".to_owned(),
            "-ac".to_owned(),
            "1".to_owned(),
            "-ar".to_owned(),
            "16000".to_owned(),
            "-c:a".to_owned(),
            "pcm_s16le".to_owned(),
            text_of(&wav),
        ],
        stdin: None,
        env: Vec::new(),
    })?;
    let transcript = work.path().join("transcript.json");
    match &transcriber {
        Transcriber::WhisperCpp { model } => run(&Invocation {
            program: "whisper-cli".to_owned(),
            args: vec![
                "-m".to_owned(),
                model.clone(),
                "-f".to_owned(),
                text_of(&wav),
                "-ml".to_owned(),
                "1".to_owned(),
                "-sow".to_owned(),
                "-oj".to_owned(),
                "-of".to_owned(),
                text_of(&work.path().join("transcript")),
                "-np".to_owned(),
            ],
            stdin: None,
            env: Vec::new(),
        })?,
        Transcriber::Whisper { model } => run(&Invocation {
            program: "whisper".to_owned(),
            args: vec![
                text_of(&wav),
                "--model".to_owned(),
                model.clone(),
                "--word_timestamps".to_owned(),
                "True".to_owned(),
                "--output_format".to_owned(),
                "json".to_owned(),
                "--output_dir".to_owned(),
                text_of(work.path()),
                "--verbose".to_owned(),
                "False".to_owned(),
            ],
            stdin: None,
            env: Vec::new(),
        })?,
        Transcriber::Command(template) => {
            let words = command_words(template)?;
            let Some((program, arguments)) = words.split_first() else {
                return Err(Error::invalid("the command is empty"));
            };
            let audio = text_of(&wav);
            let transcript_path = text_of(&transcript);
            let values = [("audio", audio.as_str()), ("out", transcript_path.as_str())];
            run(&Invocation {
                program: program.clone(),
                args: arguments.iter().map(|argument| fill(argument, &values)).collect(),
                stdin: None,
                env: Vec::new(),
            })?;
        }
    }
    let json_path = match &transcriber {
        Transcriber::Whisper { .. } => work.path().join("audio.json"),
        Transcriber::WhisperCpp { .. } | Transcriber::Command(_) => transcript,
    };
    let text = std::fs::read_to_string(&json_path)
        .map_err(|error| Error::io(format!("reading the transcript {}", json_path.display()), error))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|error| Error::invalid(format!("the transcript is not JSON: {error}")))?;
    let words = transcript_words(&value)?;
    let rendered = render_captions(format, &words)?;
    write_file(&request.output, rendered.as_bytes())?;
    Ok(Transcribed { words: words.len(), engine: transcriber.name() })
}

fn text_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn caption_format(path: &Path) -> Result<CaptionFormat, Error> {
    match path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("json") => Ok(CaptionFormat::Json),
        Some("srt") => Ok(CaptionFormat::Srt),
        Some("vtt") => Ok(CaptionFormat::Vtt),
        _ => Err(Error::invalid(format!("captions are written as .json, .srt or .vtt; got {}", path.display()))),
    }
}

fn resolve_transcriber(
    engine: TranscribeEngine,
    model: Option<&str>,
    command: Option<&str>,
) -> Result<Transcriber, Error> {
    match (engine, command) {
        (TranscribeEngine::Command, Some(template)) => {
            check_command(template, &["{audio}", "{out}"])?;
            Ok(Transcriber::Command(template.to_owned()))
        }
        (TranscribeEngine::Command, None) => {
            Err(Error::invalid(r#"--engine command needs --command "tool {audio} {out}" (no shell)"#))
        }
        (_, Some(_)) => Err(Error::invalid("--command goes with --engine command")),
        (TranscribeEngine::Auto, None) if find_program("whisper-cli").is_some() => whisper_cpp(model),
        (TranscribeEngine::Auto, None) if find_program("whisper").is_some() => Ok(whisper(model)),
        (TranscribeEngine::Auto, None) => Err(Error::invalid(
            r#"no transcriber found: install whisper.cpp (whisper-cli, with --model PATH to a ggml model) or openai whisper (whisper); or pass --engine command --command "tool {audio} {out}""#,
        )),
        (TranscribeEngine::WhisperCpp, None) => whisper_cpp(model),
        (TranscribeEngine::Whisper, None) => Ok(whisper(model)),
    }
}

fn whisper_cpp(model: Option<&str>) -> Result<Transcriber, Error> {
    if find_program("whisper-cli").is_none() {
        return Err(Error::invalid(
            "whisper-cli is not on PATH: install whisper.cpp, or choose --engine whisper or command",
        ));
    }
    let model = model
        .ok_or_else(|| Error::invalid("whisper-cpp needs --model PATH to a ggml model, such as ggml-base.en.bin"))?;
    Ok(Transcriber::WhisperCpp { model: model.to_owned() })
}

fn whisper(model: Option<&str>) -> Transcriber {
    Transcriber::Whisper { model: model.unwrap_or("base").to_owned() }
}

pub(crate) fn transcript_words(json: &Value) -> Result<Vec<CaptionWord>, Error> {
    let mut words = if let Some(entries) = json.get("transcription").and_then(Value::as_array) {
        whisper_cpp_words(entries)?
    } else if let Some(segments) = json.get("segments").and_then(Value::as_array) {
        segment_words(segments)?
    } else if let Some(words) = json.get("words").and_then(Value::as_array) {
        stored_words(words)?
    } else {
        return Err(Error::invalid(
            r#"the transcript has no transcription, segments or words array: write whisper.cpp -oj or openai whisper JSON, or {"words": [{"text", "startMs", "endMs"}]}"#,
        ));
    };
    words.sort_by_key(|word| word.start_ms);
    Ok(words)
}

fn whisper_cpp_words(entries: &[Value]) -> Result<Vec<CaptionWord>, Error> {
    let mut words = Vec::new();
    for entry in entries {
        let text = string_field(entry, "text")?.trim();
        if text.is_empty() || is_annotation(text) {
            continue;
        }
        let offsets = entry
            .get("offsets")
            .ok_or_else(|| Error::invalid(format!("a whisper.cpp transcription entry needs offsets: {entry}")))?;
        let start = number_field(offsets, "from")?.round() as i64;
        let end = number_field(offsets, "to")?.round() as i64;
        words.extend(shared_words(text, start, end));
    }
    Ok(words)
}

fn segment_words(segments: &[Value]) -> Result<Vec<CaptionWord>, Error> {
    let mut words = Vec::new();
    for segment in segments {
        if let Some(entries) = segment.get("words").and_then(Value::as_array) {
            for word in entries {
                let text = string_field(word, "word").or_else(|_| string_field(word, "text"))?.trim();
                let start = seconds_to_ms(number_field(word, "start")?);
                let end = seconds_to_ms(number_field(word, "end")?);
                words.extend(shared_words(text, start, end));
            }
        } else {
            let text = string_field(segment, "text")?;
            let start = seconds_to_ms(number_field(segment, "start")?);
            let end = seconds_to_ms(number_field(segment, "end")?);
            words.extend(shared_words(text, start, end));
        }
    }
    Ok(words)
}

fn stored_words(entries: &[Value]) -> Result<Vec<CaptionWord>, Error> {
    entries
        .iter()
        .map(|entry| {
            Ok(CaptionWord {
                text: string_field(entry, "text")?.to_owned(),
                start_ms: number_field(entry, "startMs")?.round() as i64,
                end_ms: number_field(entry, "endMs")?.round() as i64,
            })
        })
        .collect()
}

fn seconds_to_ms(seconds: f64) -> i64 {
    (seconds * 1000.0).round() as i64
}

fn is_annotation(text: &str) -> bool {
    (text.starts_with('[') && text.ends_with(']')) || (text.starts_with('(') && text.ends_with(')'))
}

fn shared_words(text: &str, start_ms: i64, end_ms: i64) -> Vec<CaptionWord> {
    let text = text.trim();
    if is_annotation(text) {
        return Vec::new();
    }
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let lengths: Vec<i64> = tokens.iter().map(|token| token.chars().count() as i64).collect();
    let total: i64 = lengths.iter().sum();
    let span = (end_ms - start_ms).max(0);
    let mut used = 0;
    tokens
        .iter()
        .zip(&lengths)
        .map(|(token, length)| {
            let from = start_ms + span * used / total;
            used += length;
            let to = start_ms + span * used / total;
            CaptionWord { text: (*token).to_owned(), start_ms: from, end_ms: to }
        })
        .collect()
}

fn string_field<'a>(entry: &'a Value, key: &str) -> Result<&'a str, Error> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::invalid(format!("the transcript needs a string {key:?} in {entry}")))
}

fn number_field(entry: &Value, key: &str) -> Result<f64, Error> {
    entry
        .get(key)
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite() && *number >= 0.0)
        .ok_or_else(|| Error::invalid(format!("the transcript needs a number {key:?}, 0 or more, in {entry}")))
}

struct Cue {
    start_ms: i64,
    end_ms: i64,
    text: String,
}

fn render_captions(format: CaptionFormat, words: &[CaptionWord]) -> Result<String, Error> {
    match format {
        CaptionFormat::Json => {
            let entries: Vec<Value> = words
                .iter()
                .map(|word| json!({"text": word.text, "startMs": word.start_ms, "endMs": word.end_ms}))
                .collect();
            pretty(&Value::Array(entries))
        }
        CaptionFormat::Srt => Ok(srt(&cues(words))),
        CaptionFormat::Vtt => Ok(vtt(&cues(words))),
    }
}

fn cues(words: &[CaptionWord]) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut group: Vec<&CaptionWord> = Vec::new();
    for word in words {
        if !group.is_empty() && breaks_cue(&group, word) {
            cues.push(cue_of(&group));
            group.clear();
        }
        group.push(word);
    }
    if !group.is_empty() {
        cues.push(cue_of(&group));
    }
    cues
}

fn breaks_cue(group: &[&CaptionWord], word: &CaptionWord) -> bool {
    let (Some(first), Some(last)) = (group.first(), group.last()) else {
        return false;
    };
    let group_end = group.iter().map(|item| item.end_ms).max().unwrap_or(first.start_ms);
    let characters: i64 =
        group.iter().map(|item| item.text.chars().count() as i64 + 1).sum::<i64>() + word.text.chars().count() as i64;
    word.start_ms < last.start_ms
        || word.start_ms - group_end > CUE_GAP_MS
        || word.end_ms - first.start_ms > CUE_MS
        || characters > CUE_CHARS
}

fn cue_of(group: &[&CaptionWord]) -> Cue {
    let start_ms = group.first().map_or(0, |word| word.start_ms);
    let end_ms = group.iter().map(|word| word.end_ms).max().unwrap_or(start_ms).max(start_ms + 1);
    let text = group.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ");
    Cue { start_ms, end_ms, text }
}

fn srt(cues: &[Cue]) -> String {
    cues.iter()
        .enumerate()
        .map(|(index, cue)| {
            format!("{}\n{} --> {}\n{}\n", index + 1, stamp(cue.start_ms, ','), stamp(cue.end_ms, ','), cue.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn vtt(cues: &[Cue]) -> String {
    let blocks: String = cues
        .iter()
        .map(|cue| format!("\n{} --> {}\n{}\n", stamp(cue.start_ms, '.'), stamp(cue.end_ms, '.'), cue.text))
        .collect();
    format!("WEBVTT\n{blocks}")
}

fn stamp(ms: i64, separator: char) -> String {
    let total = ms.max(0);
    format!(
        "{:02}:{:02}:{:02}{separator}{:03}",
        total / 3_600_000,
        (total % 3_600_000) / 60_000,
        (total % 60_000) / 1000,
        total % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene_texts(scenes: &[Scene]) -> Vec<&str> {
        scenes.iter().map(|scene| scene.text.as_str()).collect()
    }

    #[test]
    fn paragraphs_split_on_blank_lines_and_collapse_whitespace() {
        let scenes = parse_script(Path::new("talk.txt"), "First  line\nsecond line.\n\n\n  Second   paragraph.\n")
            .expect("parses");
        assert_eq!(scene_texts(&scenes), ["First line second line.", "Second paragraph."]);
        assert_eq!(scenes[0].id, "scene-1");
        assert_eq!(scenes[1].id, "scene-2");
        assert_eq!(scenes[0].pause_after, None);
    }

    #[test]
    fn markdown_drops_headings_list_markers_and_fences_but_keeps_the_words() {
        let script = "# Welcome\n\n- first point\n\n2. second point\n```\n```\n\n## Plain #tag stays\n";
        let scenes = parse_script(Path::new("notes.MD"), script).expect("parses");
        assert_eq!(scene_texts(&scenes), ["Welcome", "first point", "second point", "Plain #tag stays"]);
    }

    #[test]
    fn json_scenes_read_voices_and_pauses() {
        let script =
            r#"[{"id":"intro","text":"Hello there."},{"id":"end","text":"Bye.","voice":"Samantha","pauseAfter":1.5}]"#;
        let scenes = parse_script(Path::new("a.json"), script).expect("parses");
        assert_eq!(scenes[0].id, "intro");
        assert_eq!(scenes[1].voice.as_deref(), Some("Samantha"));
        assert_eq!(scenes[1].pause_after, Some(1.5));
    }

    #[test]
    fn json_scenes_reject_unknown_keys_repeated_ids_and_bad_pauses() {
        let unknown = parse_script(Path::new("a.json"), r#"[{"id":"a","text":"x","pause":1}]"#).expect_err("unknown");
        assert!(unknown.to_string().contains("\"pause\""), "{unknown}");
        let repeated = parse_script(Path::new("a.json"), r#"[{"id":"a","text":"x"},{"id":"a","text":"y"}]"#)
            .expect_err("repeated");
        assert!(repeated.to_string().contains("repeats the id"), "{repeated}");
        let negative =
            parse_script(Path::new("a.json"), r#"[{"id":"a","text":"x","pauseAfter":-1}]"#).expect_err("negative");
        assert!(negative.to_string().contains("pauseAfter"), "{negative}");
        let too_long =
            parse_script(Path::new("a.json"), r#"[{"id":"a","text":"x","pauseAfter":601}]"#).expect_err("too long");
        assert!(too_long.to_string().contains("from 0 to 600 seconds"), "{too_long}");
    }

    #[test]
    fn a_script_with_no_text_or_another_extension_is_refused() {
        assert!(parse_script(Path::new("empty.txt"), " \n\n ").expect_err("empty").to_string().contains("no text"));
        assert!(
            parse_script(Path::new("script.docx"), "text")
                .expect_err("format")
                .to_string()
                .contains(".txt, .md or .json")
        );
    }

    #[test]
    fn command_words_split_on_whitespace_and_quotes_only() {
        let words = command_words(r#"tool --name "two words" '{text}' {out}"#).expect("splits");
        assert_eq!(words, ["tool", "--name", "two words", "{text}", "{out}"]);
        assert!(command_words("tool \"open").expect_err("unclosed").to_string().contains("unclosed quote"));
        assert!(command_words("   ").expect_err("empty").to_string().contains("empty"));
    }

    #[test]
    fn placeholders_are_filled_once_so_text_that_looks_like_one_stays_literal() {
        let values = [("text", "a {out} b"), ("out", "/tmp/x.wav")];
        assert_eq!(fill("{text}", &values), "a {out} b");
        assert_eq!(fill("--out={out}", &values), "--out=/tmp/x.wav");
        assert_eq!(fill("{unknown} {", &values), "{unknown} {");
    }

    #[test]
    fn hostile_text_reaches_say_and_espeak_on_stdin_and_never_in_argv() {
        let text = r#"He said "hi"; then $(touch pwned) and `ls` -x"#;
        for synth in [Synth::Say, Synth::Espeak] {
            let built = invocation(&synth, text, Some("Alex"), Some(180), Path::new("/tmp/out.wav")).expect("builds");
            assert_eq!(built.stdin.as_deref(), Some(text));
            assert!(built.args.iter().all(|arg| !arg.contains("pwned") && !arg.contains("hi\"")), "{:?}", built.args);
        }
        let say = invocation(&Synth::Say, text, Some("Alex"), Some(180), Path::new("/tmp/out.wav")).expect("builds");
        assert_eq!(say.program, "say");
        assert_eq!(
            say.args,
            ["-v", "Alex", "-r", "180", "--file-format=WAVE", "--data-format=LEI16@48000", "-o", "/tmp/out.wav"]
        );
    }

    #[test]
    fn a_command_engine_gets_text_as_one_argument_when_its_template_asks_for_it() {
        let synth = Synth::Command(r#"tool --text={text} --out {out}"#.to_owned());
        let text = r#"quote " semi ; $(id)"#;
        let built = invocation(&synth, text, None, None, Path::new("/tmp/o.wav")).expect("builds");
        assert_eq!(built.program, "tool");
        assert_eq!(built.args, [format!("--text={text}"), "--out".to_owned(), "/tmp/o.wav".to_owned()]);
        assert_eq!(built.stdin, None);
    }

    #[test]
    fn a_command_engine_without_a_text_placeholder_reads_the_text_on_stdin() {
        let synth = Synth::Command("speak {out}".to_owned());
        let built = invocation(&synth, "hello; rm", None, None, Path::new("o.wav")).expect("builds");
        assert_eq!(built.stdin.as_deref(), Some("hello; rm"));
        assert_eq!(built.args, ["o.wav"]);
    }

    #[test]
    fn a_command_must_name_its_output_and_start_with_a_program() {
        assert!(check_command("tool {text}", &["{out}"]).expect_err("no out").to_string().contains("{out}"));
        assert!(
            check_command("{text} {out}", &["{out}"]).expect_err("placeholder").to_string().contains("tool's name")
        );
        assert!(check_command("tool {out}", &["{out}"]).is_ok());
    }

    #[test]
    fn piper_needs_a_model_and_scales_its_length_from_the_rate() {
        assert!(
            invocation(&Synth::Piper, "x", None, None, Path::new("o.wav"))
                .expect_err("model")
                .to_string()
                .contains("--voice")
        );
        let built = invocation(&Synth::Piper, "x", Some("voice.onnx"), Some(350), Path::new("o.wav")).expect("builds");
        assert_eq!(built.args, ["--model", "voice.onnx", "--output_file", "o.wav", "--length_scale", "0.500"]);
    }

    #[test]
    fn syllables_follow_vowel_groups_and_silent_e() {
        assert_eq!(syllables("hello"), 2);
        assert_eq!(syllables("make"), 1);
        assert_eq!(syllables("table"), 2);
        assert_eq!(syllables("the"), 1);
        assert_eq!(syllables("rhythm"), 1);
        assert_eq!(syllables("3"), 1);
    }

    #[test]
    fn non_latin_words_weigh_their_characters_and_pauses_add_weight() {
        assert_eq!(weight("你好"), 2.0);
        assert_eq!(weight("hello,"), 3.0);
        assert_eq!(weight("done."), 3.0);
    }

    #[test]
    fn estimated_words_tile_the_scene_in_order() {
        let words = estimate_words("one two three four", 2000.0, &[]);
        assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), ["one", "two", "three", "four"]);
        assert_eq!(words[0].start_ms, 0.0);
        assert_eq!(words[3].end_ms, 2000.0);
        for pair in words.windows(2) {
            assert_eq!(pair[0].end_ms, pair[1].start_ms);
            assert!(pair[0].end_ms > pair[0].start_ms);
        }
    }

    #[test]
    fn a_word_boundary_snaps_to_a_nearby_silence_and_leaves_a_far_one_alone() {
        let near = estimate_words("alpha beta", 1000.0, &[(490.0, 530.0)]);
        assert_eq!(near[0].end_ms, 510.0);
        let far = estimate_words("alpha beta", 1000.0, &[(100.0, 140.0)]);
        assert_eq!(far[0].end_ms, 500.0);
    }

    #[test]
    fn silences_are_runs_of_quiet_windows_at_least_sixty_milliseconds_long() {
        let rate = SAMPLE_RATE as usize;
        let mut samples = vec![0.5f32; rate / 10];
        samples.extend(vec![0.0f32; rate / 5]);
        samples.extend(vec![0.5f32; rate / 10]);
        samples.extend(vec![0.0f32; rate / 50]);
        let found = silences(&samples);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].0 - 100.0).abs() < 1e-9 && (found[0].1 - 300.0).abs() < 1e-9, "{found:?}");
    }

    #[test]
    fn trimming_keeps_a_pad_around_the_speech_and_refuses_silence() {
        let mut samples = vec![0.0f32; 48_000];
        samples.extend(vec![0.3f32; 4_800]);
        samples.extend(vec![0.0f32; 48_000]);
        let trimmed = trim(&samples, "a").expect("trims");
        assert_eq!(trimmed.len(), 4_800 + 2 * 960);
        assert!(trim(&vec![0.001f32; 100], "quiet").expect_err("silent").to_string().contains("silent"));
    }

    #[test]
    fn a_narration_longer_than_a_wav_can_hold_is_refused() {
        assert!(ensure_fits_wav(MAX_SAMPLES).is_ok());
        let error = ensure_fits_wav(MAX_SAMPLES + 1).expect_err("too long");
        assert!(error.to_string().contains("holds at most"), "{error}");
    }

    #[test]
    fn wav_output_is_48_khz_mono_sixteen_bit_pcm() {
        let bytes = wav_bytes(&[0.0, 1.0, -1.0]);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().expect("four bytes")), 48_000);
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().expect("two bytes")), 1);
        assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().expect("two bytes")), 16);
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(bytes.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([bytes[46], bytes[47]]), i16::MAX);
    }

    #[test]
    fn cache_keys_depend_on_every_field_and_on_no_other_state() {
        let base = cache_key("say", Some("Alex"), Some(180), "Hello.");
        assert_eq!(base, cache_key("say", Some("Alex"), Some(180), "Hello."));
        assert_ne!(base, cache_key("espeak-ng", Some("Alex"), Some(180), "Hello."));
        assert_ne!(base, cache_key("say", Some("Samantha"), Some(180), "Hello."));
        assert_ne!(base, cache_key("say", Some("Alex"), Some(181), "Hello."));
        assert_ne!(base, cache_key("say", Some("Alex"), Some(180), "Hello!"));
        assert_ne!(cache_key("say", None, Some(12), "x"), cache_key("say", Some("1"), Some(2), "x"));
        assert_ne!(cache_key("a", Some("b"), None, "c"), cache_key("ab", None, None, "c"));
    }

    #[test]
    fn whisper_cpp_json_gives_one_word_per_entry_and_drops_special_tokens() {
        let json: Value = serde_json::from_str(
            r#"{"transcription":[
                {"text":"[_BEG_]","offsets":{"from":0,"to":0}},
                {"text":" Hello","offsets":{"from":120,"to":540}},
                {"text":" world,","offsets":{"from":540,"to":1100}},
                {"text":" [BLANK_AUDIO]","offsets":{"from":1100,"to":1500}},
                {"text":" (music)","offsets":{"from":1500,"to":1800}},
                {"text":"  ","offsets":{"from":1800,"to":1900}}
            ]}"#,
        )
        .expect("json");
        let words = transcript_words(&json).expect("words");
        assert_eq!(
            words,
            [
                CaptionWord { text: "Hello".into(), start_ms: 120, end_ms: 540 },
                CaptionWord { text: "world,".into(), start_ms: 540, end_ms: 1100 },
            ]
        );
    }

    #[test]
    fn openai_json_gives_word_times_in_seconds_and_shares_segments_without_words() {
        let json: Value = serde_json::from_str(
            r#"{"segments":[
                {"start":0.0,"end":1.0,"text":" Hi there","words":[{"word":" Hi","start":0.0,"end":0.4},{"word":" there","start":0.4,"end":1.0}]},
                {"start":1.0,"end":2.0,"text":" one two"}
            ]}"#,
        )
        .expect("json");
        let words = transcript_words(&json).expect("words");
        assert_eq!(words[0], CaptionWord { text: "Hi".into(), start_ms: 0, end_ms: 400 });
        assert_eq!(words[1], CaptionWord { text: "there".into(), start_ms: 400, end_ms: 1000 });
        assert_eq!(words[2], CaptionWord { text: "one".into(), start_ms: 1000, end_ms: 1500 });
        assert_eq!(words[3], CaptionWord { text: "two".into(), start_ms: 1500, end_ms: 2000 });
    }

    #[test]
    fn a_transcript_without_a_known_array_is_refused_with_both_shapes() {
        let error = transcript_words(&json!({"text": "hi"})).expect_err("no words");
        assert!(error.to_string().contains("whisper.cpp") && error.to_string().contains("startMs"), "{error}");
    }

    #[test]
    fn srt_and_vtt_cues_break_on_gaps_and_use_their_own_separators() {
        let words = vec![
            CaptionWord { text: "one".into(), start_ms: 0, end_ms: 400 },
            CaptionWord { text: "two".into(), start_ms: 450, end_ms: 900 },
            CaptionWord { text: "three".into(), start_ms: 2000, end_ms: 2500 },
        ];
        let srt = render_captions(CaptionFormat::Srt, &words).expect("srt");
        assert_eq!(srt, "1\n00:00:00,000 --> 00:00:00,900\none two\n\n2\n00:00:02,000 --> 00:00:02,500\nthree\n");
        let vtt = render_captions(CaptionFormat::Vtt, &words).expect("vtt");
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:00.900\none two\n"), "{vtt}");
    }

    #[test]
    fn caption_formats_come_from_the_output_extension() {
        assert_eq!(caption_format(Path::new("c.SRT")).expect("srt"), CaptionFormat::Srt);
        assert!(caption_format(Path::new("c.txt")).expect_err("txt").to_string().contains(".json, .srt or .vtt"));
    }

    #[test]
    fn say_and_espeak_listings_parse_names_with_spaces_and_languages() {
        let say = "Albert              en_US    # Hello! My name is Albert.\nBad News            en_US    # Hello!\n";
        assert_eq!(say_voices(say), ["Albert", "Bad News"]);
        let espeak = "Pty Language       Age/Gender VoiceName          File\n 5  af              --/M      Afrikaans          gmw/af\n";
        assert_eq!(espeak_voices(espeak), [("af".to_owned(), "Afrikaans".to_owned())]);
    }

    #[test]
    fn say_accepts_a_listed_name_or_its_short_form_in_any_case_and_refuses_a_typo() {
        let known = say_voices(
            "Samantha (English (US)) en_US    # Hello! My name is Samantha.\nBad News            en_US    # Hello!\n",
        );
        assert_eq!(known, ["Samantha (English (US))", "Bad News"]);
        for name in ["Samantha", "samantha", "Samantha (English (US))", "bad news"] {
            assert!(known_say_voice(&known, name), "{name} should be accepted");
        }
        for name in ["Alxe", "Samantha (English", "Samantha Bad"] {
            assert!(!known_say_voice(&known, name), "{name} should be refused");
        }
    }
}
