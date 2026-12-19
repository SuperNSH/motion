use std::{
    collections::HashMap,
    ffi::OsString,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::Error;

pub const DEFAULT_WIDTH: u32 = 1440;
pub const DEFAULT_HEIGHT: u32 = 2600;
const MIN_WIDTH: u32 = 320;
const MIN_HEIGHT: u32 = 240;
const MAX_WIDTH: u32 = 3840;
// why: 8192 is the smallest maximum texture side among the GPUs nsh-render targets, and <Img> uploads one texture.
const MAX_HEIGHT: u32 = 8192;
const SETTLE_MS: u32 = 5000;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(25);
const MAX_COLORS: usize = 12;
const MAX_FONTS: usize = 8;
const MAX_HEADINGS: usize = 24;
const MAX_CTAS: usize = 16;
const MAX_LABEL_CHARS: usize = 80;
const CHROME_NAMES: [&str; 6] =
    ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "chrome", "microsoft-edge"];
const GENERIC_FONTS: [&str; 14] = [
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "system-ui",
    "-apple-system",
    "blinkmacsystemfont",
    "ui-sans-serif",
    "ui-serif",
    "ui-monospace",
    "inherit",
    "initial",
    "var",
];
const HIDDEN_TAGS: [&str; 7] = ["script", "style", "noscript", "template", "svg", "head", "iframe"];
const BLOCK_TAGS: [&str; 22] = [
    "p",
    "div",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "br",
    "section",
    "article",
    "header",
    "footer",
    "nav",
    "main",
    "tr",
    "table",
    "blockquote",
    "button",
];

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CaptureJob {
    pub target: String,
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub browser: Option<PathBuf>,
    pub timeout: Duration,
}

impl CaptureJob {
    pub fn new(target: impl Into<String>, output: impl Into<PathBuf>) -> Self {
        Self {
            target: target.into(),
            output: output.into(),
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            browser: None,
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CaptureSummary {
    pub url: String,
    pub browser: PathBuf,
    pub width: u32,
    pub height: u32,
    pub capped: bool,
    pub page: PathBuf,
    pub tokens: PathBuf,
    pub text: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Browser {
    Chrome(PathBuf),
    AgentBrowser(PathBuf),
}

impl Browser {
    fn path(&self) -> &Path {
        match self {
            Self::Chrome(path) | Self::AgentBrowser(path) => path,
        }
    }
}

pub fn capture(job: &CaptureJob) -> Result<CaptureSummary, Error> {
    let url = target_url(&job.target)?;
    let (width, height, capped) = viewport(job.width, job.height)?;
    let browser = discover(
        job.browser.as_deref(),
        std::env::var_os("CHROME").map(PathBuf::from),
        std::env::var_os("PATH"),
        &installed_browsers(),
    )?;
    std::fs::create_dir_all(&job.output)
        .map_err(|error| Error::io(format!("creating {}", job.output.display()), error))?;
    let page = job.output.join("page.png");
    let html = match &browser {
        Browser::Chrome(chrome) => chrome_capture(chrome, &url, width, height, &page, job.timeout)?,
        Browser::AgentBrowser(agent) => agent_capture(agent, &url, width, height, &page, job.timeout)?,
    };
    if !page.is_file() {
        return Err(Error::engine(format!("{} wrote no screenshot of {url}", browser.path().display())));
    }
    let tokens_path = job.output.join("tokens.json");
    let text_path = job.output.join("visible-text.txt");
    let tokens = tokens(&html, &url);
    let pretty = serde_json::to_string_pretty(&tokens).map_err(|error| Error::engine(error.to_string()))?;
    write_text(&tokens_path, &(pretty + "\n"))?;
    write_text(&text_path, &(visible_text(&html) + "\n"))?;
    Ok(CaptureSummary {
        url,
        browser: browser.path().to_path_buf(),
        width,
        height,
        capped,
        page,
        tokens: tokens_path,
        text: text_path,
    })
}

fn write_text(path: &Path, text: &str) -> Result<(), Error> {
    std::fs::write(path, text).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}

pub fn target_url(target: &str) -> Result<String, Error> {
    let target = target.trim();
    let path = Path::new(target);
    if !target.is_empty() && path.is_file() {
        return local_url(path);
    }
    if target.is_empty() || target.chars().any(|character| character.is_whitespace() || character.is_control()) {
        return Err(Error::invalid(format!("{target:?} is empty or holds spaces or control characters")));
    }
    let lower = target.to_ascii_lowercase();
    if let Some(scheme) = ["http://", "https://", "file://"].into_iter().find(|scheme| lower.starts_with(scheme)) {
        let host = target[scheme.len()..].split(['/', '?', '#']).next().unwrap_or("");
        if host.is_empty() && scheme != "file://" {
            return Err(Error::invalid(format!("{target:?} names no host")));
        }
        return Ok(target.to_owned());
    }
    let host = target.split('/').next().unwrap_or("");
    if host.contains('.') && !host.starts_with('.') && !lower.ends_with(".html") {
        return Ok(format!("https://{target}"));
    }
    Err(Error::invalid(format!("{target:?} is not an http(s) URL or an existing .html file")))
}

fn local_url(path: &Path) -> Result<String, Error> {
    let absolute = path.canonicalize().map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
    let text = absolute
        .to_string_lossy()
        .replace('\\', "/")
        .replace('%', "%25")
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F");
    let text = text.strip_prefix("//?/").unwrap_or(&text).to_owned();
    Ok(if text.starts_with('/') { format!("file://{text}") } else { format!("file:///{text}") })
}

pub fn viewport(width: u32, height: u32) -> Result<(u32, u32, bool), Error> {
    if width == 0 || height == 0 {
        return Err(Error::invalid(format!("capture needs a viewport above 0x0, got {width}x{height}")));
    }
    let clamped = (width.clamp(MIN_WIDTH, MAX_WIDTH), height.clamp(MIN_HEIGHT, MAX_HEIGHT));
    Ok((clamped.0, clamped.1, clamped != (width, height)))
}

pub fn discover(
    explicit: Option<&Path>,
    chrome_env: Option<PathBuf>,
    path_var: Option<OsString>,
    installed: &[PathBuf],
) -> Result<Browser, Error> {
    if let Some(path) = explicit {
        if !path.is_file() {
            return Err(Error::invalid(format!("--browser {} is not a file", path.display())));
        }
        let agent = path.file_stem().is_some_and(|stem| stem == "agent-browser");
        return Ok(if agent { Browser::AgentBrowser(path.to_path_buf()) } else { Browser::Chrome(path.to_path_buf()) });
    }
    if let Some(path) = chrome_env.filter(|path| path.is_file()) {
        return Ok(Browser::Chrome(path));
    }
    let on_path = |name: &str| -> Option<PathBuf> {
        let dirs = path_var.as_ref()?;
        std::env::split_paths(dirs).find_map(|dir| {
            [dir.join(name), dir.join(format!("{name}.exe"))].into_iter().find(|candidate| candidate.is_file())
        })
    };
    if let Some(path) = CHROME_NAMES.iter().find_map(|name| on_path(name)) {
        return Ok(Browser::Chrome(path));
    }
    if let Some(path) = installed.iter().find(|path| path.is_file()) {
        return Ok(Browser::Chrome(path.clone()));
    }
    if let Some(path) = on_path("agent-browser") {
        return Ok(Browser::AgentBrowser(path));
    }
    Err(Error::invalid(
        "capture found no Chrome, Chromium or Edge and no agent-browser: install Google Chrome, or set CHROME=/path/to/chrome, or pass --browser",
    ))
}

fn installed_browsers() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        for app in ["Google Chrome", "Google Chrome Canary", "Chromium", "Microsoft Edge", "Brave Browser"] {
            found.push(PathBuf::from(format!("/Applications/{app}.app/Contents/MacOS/{app}")));
        }
    } else if cfg!(target_os = "windows") {
        for root in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"] {
            if let Some(base) = std::env::var_os(root).map(PathBuf::from) {
                found.push(base.join("Google/Chrome/Application/chrome.exe"));
                found.push(base.join("Microsoft/Edge/Application/msedge.exe"));
            }
        }
    } else {
        for path in ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser", "/snap/bin/chromium"] {
            found.push(PathBuf::from(path));
        }
    }
    found
}

fn run(command: &mut Command, what: &str, timeout: Duration) -> Result<Output, Error> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| Error::io(format!("running {what}"), error))?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = drain(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>));
    let stderr = drain(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait().map_err(|error| Error::io(format!("waiting for {what}"), error))? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::engine(format!(
                    "{what} timed out after {:.0}s and was stopped",
                    timeout.as_secs_f64()
                )));
            }
            None => std::thread::sleep(POLL),
        }
    };
    let output =
        Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() };
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = stderr.lines().rev().take(6).collect();
        return Err(Error::engine(format!(
            "{what} exited with {}: {}",
            output.status,
            tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
        )));
    }
    Ok(output)
}

fn chrome_capture(
    chrome: &Path,
    url: &str,
    width: u32,
    height: u32,
    page: &Path,
    timeout: Duration,
) -> Result<String, Error> {
    let profile = tempfile::tempdir().map_err(|error| Error::io("creating a browser profile", error))?;
    let base = |command: &mut Command| {
        command
            .arg("--headless=new")
            .arg("--disable-gpu")
            .arg("--hide-scrollbars")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--force-device-scale-factor=1")
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg(format!("--virtual-time-budget={SETTLE_MS}"))
            .arg(format!("--window-size={width},{height}"));
    };
    let mut shot = Command::new(chrome);
    base(&mut shot);
    shot.arg(format!("--screenshot={}", page.display())).arg(url);
    run(&mut shot, "the headless browser screenshot", timeout)?;
    let mut dom = Command::new(chrome);
    base(&mut dom);
    dom.arg("--dump-dom").arg(url);
    let output = run(&mut dom, "the headless browser --dump-dom", timeout)?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

struct AgentSession<'a> {
    agent: &'a Path,
    timeout: Duration,
}

impl AgentSession<'_> {
    fn step(&self, args: &[&str]) -> Result<Output, Error> {
        run(Command::new(self.agent).args(args), "agent-browser", self.timeout)
    }
}

impl Drop for AgentSession<'_> {
    fn drop(&mut self) {
        let _ = self.step(&["close"]);
    }
}

fn agent_capture(
    agent: &Path,
    url: &str,
    width: u32,
    height: u32,
    page: &Path,
    timeout: Duration,
) -> Result<String, Error> {
    let session = AgentSession { agent, timeout };
    session.step(&["set", "viewport", &width.to_string(), &height.to_string()])?;
    session.step(&["open", url])?;
    session.step(&["screenshot", &page.to_string_lossy()])?;
    let output = session.step(&["eval", "document.documentElement.outerHTML"])?;
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(serde_json::from_str::<String>(&raw).unwrap_or(raw))
}

pub fn tokens(html: &str, url: &str) -> Value {
    let styles = style_text(html);
    let html = &without_code(html);
    let mut headings = Vec::new();
    for level in 1..=3 {
        for text in elements(html, &format!("h{level}")).into_iter().map(|inner| clean(&inner)) {
            if !text.is_empty() {
                headings.push((position_of(html, &text), level, text));
            }
        }
    }
    headings.sort_by_key(|(position, _, _)| *position);
    let headings: Vec<Value> = headings
        .into_iter()
        .take(MAX_HEADINGS)
        .map(|(_, level, text)| json!({ "level": level, "text": text }))
        .collect();
    json!({
        "url": url,
        "title": elements(html, "title").first().map(|title| clean(title)).unwrap_or_default(),
        "colors": colors(&styles, html),
        "fonts": fonts(&styles, html),
        "headings": headings,
        "ctas": ctas(html),
    })
}

fn without_code(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut kept = String::with_capacity(html.len());
    let mut index = 0;
    while index < html.len() {
        let rest = &lower[index..];
        let skip = if rest.starts_with("<!--") {
            Some(rest.find("-->").map_or(rest.len(), |end| end + 3))
        } else {
            ["script", "noscript", "template"].iter().find_map(|name| {
                let open = rest.strip_prefix('<')?.strip_prefix(name)?;
                if !open.starts_with(['>', ' ', '\t', '\n', '\r', '/']) {
                    return None;
                }
                let close = format!("</{name}");
                let end = rest.find(&close).map_or(rest.len(), |at| at + close.len());
                Some(end + rest[end..].find('>').map_or(0, |at| at + 1))
            })
        };
        match skip {
            Some(length) => index += length,
            None => {
                let first = rest.chars().next().map_or(1, char::len_utf8);
                let next = rest[first..].find('<').map_or(rest.len(), |at| at + first);
                kept.push_str(&html[index..index + next]);
                index += next;
            }
        }
    }
    kept
}

fn position_of(html: &str, text: &str) -> usize {
    html.find(text).unwrap_or(usize::MAX)
}

fn style_text(html: &str) -> String {
    let mut styles = elements(html, "style").join("\n");
    for value in attributes(html, "style") {
        styles.push(';');
        styles.push_str(&value);
    }
    styles
}

pub fn colors(styles: &str, html: &str) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut add = |color: String| match counts.iter_mut().find(|(known, _)| *known == color) {
        Some((_, count)) => *count += 1,
        None => counts.push((color, 1)),
    };
    for theme in meta_contents(html, "theme-color") {
        if let Some(color) = parse_color(&theme) {
            add(color);
        }
    }
    let lower = styles.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let rest = &lower[index..];
        let token_end = if rest.starts_with('#') {
            rest.strip_prefix('#')
                .and_then(|digits| digits.find(|character: char| !character.is_ascii_alphanumeric()))
                .map_or(rest.len(), |end| end + 1)
        } else if rest.starts_with("rgb") && (index == 0 || !bytes[index - 1].is_ascii_alphanumeric()) {
            rest.find(')').map_or(0, |end| end + 1)
        } else {
            0
        };
        if token_end > 0 {
            if let Some(color) = parse_color(&rest[..token_end]) {
                add(color);
            }
            index += token_end;
        } else {
            index += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts.into_iter().take(MAX_COLORS).map(|(color, _)| color).collect()
}

pub fn parse_color(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(digits) = text.strip_prefix('#') {
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let expanded: String = match digits.len() {
            3 | 4 => digits.chars().take(3).flat_map(|digit| [digit, digit]).collect(),
            6 | 8 => digits[..6].to_owned(),
            _ => return None,
        };
        if matches!(digits.len(), 4 | 8) && digits.ends_with(if digits.len() == 4 { "0" } else { "00" }) {
            return None;
        }
        return Some(format!("#{expanded}"));
    }
    let inner = text.strip_prefix("rgba(").or_else(|| text.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner
        .split(|character: char| character == ',' || character == '/' || character.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let channel = |part: &str| -> Option<u8> {
        match part.strip_suffix('%') {
            Some(percent) => {
                percent.parse::<f64>().ok().map(|value| (value.clamp(0.0, 100.0) / 100.0 * 255.0).round() as u8)
            }
            None => part.parse::<f64>().ok().map(|value| value.clamp(0.0, 255.0).round() as u8),
        }
    };
    if let Some(alpha) = parts.get(3) {
        let alpha: f64 = match alpha.strip_suffix('%') {
            Some(percent) => percent.parse::<f64>().ok()? / 100.0,
            None => alpha.parse().ok()?,
        };
        if alpha <= 0.0 {
            return None;
        }
    }
    Some(format!("#{:02x}{:02x}{:02x}", channel(parts[0])?, channel(parts[1])?, channel(parts[2])?))
}

pub fn fonts(styles: &str, html: &str) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut add = |family: String| match counts.iter_mut().find(|(known, _)| known.eq_ignore_ascii_case(&family)) {
        Some((_, count)) => *count += 1,
        None => counts.push((family, 1)),
    };
    for href in attributes(html, "href") {
        if let Some(query) = href.split_once("fonts.googleapis.com/css").map(|(_, rest)| rest) {
            for part in query.split(['?', '&']).filter_map(|part| part.strip_prefix("family=")) {
                let name = part.split(':').next().unwrap_or("").replace('+', " ").replace("%20", " ");
                if !name.is_empty() {
                    add(name);
                }
            }
        }
    }
    let lower = styles.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("font-family") {
        let start = from + found + "font-family".len();
        let rest = &styles[start..];
        let Some(value) = rest.trim_start().strip_prefix(':') else {
            from = start;
            continue;
        };
        let end = value.find([';', '}']).unwrap_or(value.len());
        for family in parse_font_families(&value[..end]) {
            add(family);
        }
        from = start;
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts.into_iter().take(MAX_FONTS).map(|(family, _)| family).collect()
}

pub fn parse_font_families(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|family| family.trim().trim_end_matches("!important").trim().trim_matches(['"', '\'']).trim().to_owned())
        .filter(|family| {
            let lower = family.to_ascii_lowercase();
            !family.is_empty() && !GENERIC_FONTS.iter().any(|generic| lower == *generic || lower.starts_with("var("))
        })
        .collect()
}

pub fn ctas(html: &str) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    let mut found: Vec<(usize, String)> = Vec::new();
    for (position, tag, inner) in tagged(html, &["button", "a"]) {
        let lower = tag.to_ascii_lowercase();
        let is_cta = lower.starts_with("<button")
            || ["btn", "button", "cta"]
                .iter()
                .any(|word| class_of(&lower).split_whitespace().any(|class| class.contains(word)))
            || lower.contains("role=\"button\"");
        if is_cta {
            found.push((position, clean(&inner)));
        }
    }
    for (position, tag) in open_tags(html, "input") {
        let lower = tag.to_ascii_lowercase();
        if (lower.contains("type=\"submit\"") || lower.contains("type=\"button\""))
            && let Some(value) = attribute(&tag, "value")
        {
            found.push((position, decode(&value)));
        }
    }
    found.sort_by_key(|(position, _)| *position);
    for (_, label) in found {
        let label: String = label.chars().take(MAX_LABEL_CHARS).collect();
        if !label.is_empty() && !labels.contains(&label) {
            labels.push(label);
        }
        if labels.len() == MAX_CTAS {
            break;
        }
    }
    labels
}

fn class_of(tag: &str) -> String {
    attribute(tag, "class").unwrap_or_default()
}

pub fn visible_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 4);
    let lower = html.to_ascii_lowercase();
    let mut index = 0;
    while index < html.len() {
        let rest = &html[index..];
        if rest.starts_with("<!--") {
            index += rest.find("-->").map_or(rest.len(), |end| end + 3);
            continue;
        }
        if rest.starts_with('<') {
            let end = rest.find('>').map_or(rest.len(), |end| end + 1);
            let name = tag_name(&rest[..end]);
            if let Some(hidden) = HIDDEN_TAGS.iter().find(|tag| name == **tag && !rest.starts_with("</")) {
                let close = format!("</{hidden}");
                index += lower[index..].find(&close).map_or(rest.len(), |at| at + close.len());
                index += html[index..].find('>').map_or(0, |at| at + 1);
                continue;
            }
            if BLOCK_TAGS.contains(&name.as_str()) {
                text.push('\n');
            } else {
                text.push(' ');
            }
            index += end;
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        text.push_str(&decode(&rest[..end]));
        index += end;
    }
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn tag_name(tag: &str) -> String {
    tag.trim_start_matches('<')
        .trim_start_matches('/')
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn open_tags(html: &str, name: &str) -> Vec<(usize, String)> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("<{name}");
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&needle) {
        let start = from + at;
        let after = lower.as_bytes().get(start + needle.len()).copied().unwrap_or(b'>');
        let end = html[start..].find('>').map_or(html.len(), |end| start + end + 1);
        if after == b'>' || after.is_ascii_whitespace() || after == b'/' {
            found.push((start, html[start..end].to_owned()));
        }
        from = end.max(start + 1);
    }
    found
}

fn tagged(html: &str, names: &[&str]) -> Vec<(usize, String, String)> {
    let lower = html.to_ascii_lowercase();
    let mut found = Vec::new();
    for name in names {
        let close = format!("</{name}>");
        for (start, tag) in open_tags(html, name) {
            let body = start + tag.len();
            if let Some(end) = lower[body..].find(&close) {
                found.push((start, tag, html[body..body + end].to_owned()));
            }
        }
    }
    found
}

fn elements(html: &str, name: &str) -> Vec<String> {
    tagged(html, &[name]).into_iter().map(|(_, _, inner)| inner).collect()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let body = tag.trim_start_matches('<');
    let mut rest = body.trim_start_matches(|character: char| !character.is_whitespace() && character != '>');
    loop {
        rest = rest.trim_start_matches(|character: char| character.is_whitespace() || character == '/');
        if rest.is_empty() || rest.starts_with('>') {
            return None;
        }
        let key_end = rest
            .find(|character: char| character.is_whitespace() || matches!(character, '=' | '>' | '/'))
            .unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        let value = match rest.strip_prefix('=') {
            Some(after) => {
                let after = after.trim_start();
                match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => {
                        let inner = &after[1..];
                        let end = inner.find(quote).unwrap_or(inner.len());
                        rest = inner.get(end + 1..).unwrap_or("");
                        &inner[..end]
                    }
                    _ => {
                        let end = after
                            .find(|character: char| character.is_whitespace() || character == '>')
                            .unwrap_or(after.len());
                        rest = &after[end..];
                        &after[..end]
                    }
                }
            }
            None => "",
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(value.to_owned());
        }
    }
}

fn attributes(html: &str, name: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut from = 0;
    while let Some(at) = html[from..].find('<') {
        let start = from + at;
        let end = html[start..].find('>').map_or(html.len(), |end| start + end + 1);
        if let Some(value) = attribute(&html[start..end], name) {
            values.push(decode(&value));
        }
        from = end.max(start + 1);
    }
    values
}

fn meta_contents(html: &str, name: &str) -> Vec<String> {
    open_tags(html, "meta")
        .into_iter()
        .filter(|(_, tag)| attribute(tag, "name").is_some_and(|value| value.eq_ignore_ascii_case(name)))
        .filter_map(|(_, tag)| attribute(&tag, "content"))
        .collect()
}

fn clean(inner: &str) -> String {
    visible_text(inner).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode(text: &str) -> String {
    let named: HashMap<&str, &str> = [
        ("amp", "&"),
        ("lt", "<"),
        ("gt", ">"),
        ("quot", "\""),
        ("apos", "'"),
        ("nbsp", " "),
        ("copy", "©"),
        ("reg", "®"),
        ("trade", "™"),
        ("mdash", "—"),
        ("ndash", "–"),
        ("hellip", "…"),
        ("lsquo", "‘"),
        ("rsquo", "’"),
        ("ldquo", "“"),
        ("rdquo", "”"),
    ]
    .into_iter()
    .collect();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 1..];
        let entity = tail.find(';').filter(|end| *end <= 8).map(|end| &tail[..end]);
        let decoded = entity.and_then(|entity| {
            named.get(entity).map(|text| (*text).to_owned()).or_else(|| {
                let number = entity.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code).map(String::from)
            })
        });
        match (entity, decoded) {
            (Some(entity), Some(decoded)) => {
                out.push_str(&decoded);
                rest = &tail[entity.len() + 1..];
            }
            _ => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r##"<!doctype html>
<html><head>
<title>Acme &amp; Co — Ship faster</title>
<meta name="theme-color" content="#0F172A">
<link href="https://fonts.googleapis.com/css2?family=Space+Grotesk:wght@500&family=Inter&display=swap" rel="stylesheet">
<style>
  body { font-family: "Inter", system-ui, sans-serif; color: #0f172a; background: rgb(248, 250, 252); }
  .hero h1 { font-family: 'Space Grotesk', serif; color: #F60; }
  .btn { background: #ff6600; color: rgba(255,255,255,1); }
  .ghost { color: rgba(0,0,0,0); }
  code { font-family:"JetBrains Mono",monospace; }
</style>
<script>var title = "<h1>not a heading</h1>";</script>
</head>
<body>
  <nav><a href="/">Home</a><a class="btn btn-primary" href="/signup">Start free trial</a></nav>
  <section class="hero"><h1>Ship <em>faster</em></h1><p>Deploy in seconds.</p></section>
  <h2>Pricing</h2>
  <button type="button">Book a demo</button>
  <input type="submit" value="Subscribe">
  <!-- a comment with <h3>hidden</h3> -->
  <div style="color: #0f172a">Footer &copy; 2026</div>
</body></html>"##;

    #[test]
    fn tokens_name_the_title_palette_fonts_headings_and_calls_to_action() {
        let tokens = tokens(PAGE, "https://acme.test/");
        assert_eq!(tokens["title"], "Acme & Co — Ship faster");
        assert_eq!(tokens["url"], "https://acme.test/");
        let colors: Vec<&str> = tokens["colors"].as_array().expect("colors").iter().filter_map(Value::as_str).collect();
        assert_eq!(colors[0], "#0f172a");
        assert!(colors.contains(&"#ff6600") && colors.contains(&"#f8fafc") && colors.contains(&"#ffffff"));
        assert!(!colors.contains(&"#000000"), "a transparent color is not in the palette: {colors:?}");
        let fonts: Vec<&str> = tokens["fonts"].as_array().expect("fonts").iter().filter_map(Value::as_str).collect();
        assert_eq!(fonts, vec!["Space Grotesk", "Inter", "JetBrains Mono"]);
        assert_eq!(
            tokens["headings"],
            json!([{ "level": 1, "text": "Ship faster" }, { "level": 2, "text": "Pricing" }])
        );
        assert_eq!(tokens["ctas"], json!(["Start free trial", "Book a demo", "Subscribe"]));
    }

    #[test]
    fn visible_text_drops_scripts_styles_comments_and_the_head() {
        let text = visible_text(PAGE);
        assert_eq!(text, "Home Start free trial\nShip faster\nDeploy in seconds.\nPricing\nBook a demo\nFooter © 2026");
    }

    #[test]
    fn colors_parse_from_hex_and_rgb_forms() {
        assert_eq!(parse_color("#ABC"), Some("#aabbcc".to_owned()));
        assert_eq!(parse_color("#11223344"), Some("#112233".to_owned()));
        assert_eq!(parse_color("#11223300"), None);
        assert_eq!(parse_color("rgb(255, 0, 10)"), Some("#ff000a".to_owned()));
        assert_eq!(parse_color("rgb(100% 0% 50% / 0.5)"), Some("#ff0080".to_owned()));
        assert_eq!(parse_color("rgba(1,2,3,0)"), None);
        assert_eq!(parse_color("#ggg"), None);
        assert_eq!(parse_color("red"), None);
    }

    #[test]
    fn font_families_drop_quotes_and_generic_names() {
        assert_eq!(
            parse_font_families(" 'Inter Var', \"Helvetica Neue\", sans-serif !important"),
            vec!["Inter Var".to_owned(), "Helvetica Neue".to_owned()]
        );
        assert!(parse_font_families("system-ui, -apple-system, var(--font)").is_empty());
    }

    #[test]
    fn the_viewport_is_clamped_to_the_texture_limits() {
        assert_eq!(viewport(1440, 2600).expect("default"), (1440, 2600, false));
        assert_eq!(viewport(100, 20_000).expect("clamped"), (MIN_WIDTH, MAX_HEIGHT, true));
        assert_eq!(viewport(9000, 100).expect("clamped"), (MAX_WIDTH, MIN_HEIGHT, true));
        assert!(viewport(0, 600).is_err());
    }

    #[test]
    fn a_target_is_a_url_a_bare_domain_or_a_local_html_file() {
        assert_eq!(target_url("https://example.com/a").expect("url"), "https://example.com/a");
        assert_eq!(target_url("example.com/pricing").expect("domain"), "https://example.com/pricing");
        let dir = tempfile::tempdir().expect("temp dir");
        let page = dir.path().join("my page.html");
        std::fs::write(&page, "<p>hi</p>").expect("page");
        let url = target_url(&page.to_string_lossy()).expect("file");
        assert!(url.starts_with("file:///") && url.ends_with("my%20page.html"), "{url}");
        assert!(target_url("missing.html").is_err());
        assert!(target_url("not a url").is_err());
    }

    #[test]
    fn code_is_skipped_without_splitting_a_utf8_character() {
        let html = "\u{feff}é<p>ü 🎬</p><!--x-->ö<script>var a = 1;</script>ñ<h1>Ünïcode 🎬</h1>";
        assert_eq!(without_code(html), "\u{feff}é<p>ü 🎬</p>öñ<h1>Ünïcode 🎬</h1>");
        assert_eq!(tokens(html, "file:///a.html")["headings"], json!([{ "level": 1, "text": "Ünïcode 🎬" }]));
    }

    #[test]
    fn an_attribute_name_inside_a_quoted_value_is_not_read() {
        assert_eq!(attribute(r#"<a title="see class=fake" class="btn">"#, "class"), Some("btn".to_owned()));
        assert_eq!(attribute(r#"<a data-x='a class="no"' href=/go>"#, "class"), None);
        assert_eq!(attribute(r#"<a data-x='a class="no"' href=/go>"#, "href"), Some("/go".to_owned()));
    }

    #[test]
    fn a_url_with_spaces_controls_or_no_host_is_refused_and_a_local_path_is_escaped() {
        assert!(target_url("https://").is_err());
        assert!(target_url("https://exa mple.com").is_err());
        assert!(target_url("https://example.com/\u{7}").is_err());
        let dir = tempfile::tempdir().expect("temp dir");
        #[cfg(windows)]
        let (name, suffix) = ("a#b%d.html", "/a%23b%25d.html");
        #[cfg(not(windows))]
        let (name, suffix) = ("a#b?c%d.html", "/a%23b%3Fc%25d.html");
        let page = dir.path().join(name);
        std::fs::write(&page, "<p>hi</p>").expect("page");
        let url = target_url(&page.to_string_lossy()).expect("file");
        assert!(url.ends_with(suffix), "{url}");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_past_its_timeout_is_killed() {
        let started = std::time::Instant::now();
        let error = run(Command::new("sleep").arg("5"), "sleep", Duration::from_millis(200)).expect_err("times out");
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn agent_browser_is_closed_when_a_step_fails() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("temp dir");
        let log = dir.path().join("calls.log");
        let agent = dir.path().join("agent-browser");
        std::fs::write(
            &agent,
            format!("#!/bin/sh\necho \"$1\" >> '{}'\nif [ \"$1\" = open ]; then exit 3; fi\n", log.display()),
        )
        .expect("script");
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).expect("executable");
        let page = dir.path().join("page.png");
        let result = agent_capture(&agent, "https://example.com", 800, 600, &page, Duration::from_secs(10));
        assert!(result.is_err());
        let calls = std::fs::read_to_string(&log).expect("log");
        assert_eq!(calls.lines().collect::<Vec<_>>(), vec!["set", "open", "close"]);
    }

    #[test]
    fn discovery_prefers_an_explicit_browser_then_chrome_then_agent_browser() {
        let dir = tempfile::tempdir().expect("temp dir");
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let agent = bin.join("agent-browser");
        std::fs::write(&agent, "").expect("agent");
        let path = Some(OsString::from(bin.as_os_str()));
        assert_eq!(discover(None, None, path.clone(), &[]).expect("agent"), Browser::AgentBrowser(agent.clone()));
        let chromium = bin.join("chromium");
        std::fs::write(&chromium, "").expect("chromium");
        assert_eq!(discover(None, None, path.clone(), &[]).expect("chrome"), Browser::Chrome(chromium.clone()));
        let pinned = dir.path().join("my-chrome");
        std::fs::write(&pinned, "").expect("pinned");
        assert_eq!(
            discover(None, Some(pinned.clone()), path.clone(), &[]).expect("env"),
            Browser::Chrome(pinned.clone())
        );
        assert_eq!(discover(Some(&agent), Some(pinned), path, &[]).expect("explicit"), Browser::AgentBrowser(agent));
        let none = discover(None, None, Some(OsString::from(dir.path().join("empty").as_os_str())), &[]);
        assert!(none.expect_err("nothing found").to_string().contains("CHROME="));
    }
}
