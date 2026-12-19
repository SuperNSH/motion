use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use glam::Vec2;
use nsh_render::FontRegistry;
use serde_json::{Map, Value, json};
use supermotion_3d::TextAlign;

use crate::{
    Error,
    assets::AssetResolver,
    bundle,
    kit::{SharedFonts, three::outline_registered_with_fonts},
    render::Renderer,
    three::{MAX_SCENE_BYTES, SceneAssets, render_preview_rgba},
};

pub(crate) const DEFAULT_MAX_SIDE: u32 = 960;
const MAX_DISK_FRAMES: usize = 32;
const DEFAULT_LINE_HEIGHT: f32 = 1.25;
const DEFAULT_TEXT_SIZE: f32 = 1.0;
const DEFAULT_TEXT_DEPTH: f32 = 0.2;
const DEFAULT_FONT_WEIGHT: u16 = 700;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub(crate) struct Preview3dConfig {
    pub entry: PathBuf,
    pub out_dir: PathBuf,
    pub max_side: u32,
    pub renderer: Renderer,
}

#[derive(Debug, Clone)]
struct CachedFrame {
    url: String,
    width: u32,
    height: u32,
    backend: &'static str,
    path: PathBuf,
    last_used: u64,
}

struct Session {
    assets: SceneAssets,
    out_dir: PathBuf,
    canonical_out_dir: Option<PathBuf>,
    max_side: u32,
    renderer: Renderer,
    cache: HashMap<String, CachedFrame>,
    order: BTreeMap<u64, String>,
    clock: u64,
}

struct DeleteOnDrop(PathBuf);

impl Drop for DeleteOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn run(config: Preview3dConfig) -> Result<(), Error> {
    if config.max_side == 0 {
        return Err(Error::invalid("preview-3d: --max-side must be at least 1"));
    }
    let entry = bundle::resolve_entry(&config.entry)?;
    let app_dir = nsh_bundler::app_dir::app_dir(entry.parent().unwrap_or(Path::new(".")));
    let resolver = Arc::new(AssetResolver::new(app_dir, &[])?);
    let mut session = Session::new(resolver, config.out_dir, config.max_side, config.renderer);
    session.clean_stale_files();

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).map_err(|error| Error::io("reading preview-3d stdin", error))?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (reply, should_exit) = session.handle_line(trimmed);
        writeln!(writer, "{reply}").map_err(|error| Error::io("writing preview-3d stdout", error))?;
        writer.flush().map_err(|error| Error::io("flushing preview-3d stdout", error))?;
        if should_exit {
            break;
        }
    }
    Ok(())
}

impl Session {
    fn new(resolver: Arc<AssetResolver>, out_dir: PathBuf, max_side: u32, renderer: Renderer) -> Self {
        let assets = SceneAssets::new(resolver);
        assets.set_fonts(SharedFonts::from_registry(Arc::new(FontRegistry::new(false))));
        Self {
            assets,
            out_dir,
            canonical_out_dir: None,
            max_side,
            renderer,
            cache: HashMap::new(),
            order: BTreeMap::new(),
            clock: 0,
        }
    }

    fn clean_stale_files(&self) {
        let Ok(entries) = fs::read_dir(&self.out_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if (name.starts_with("frame-") && name.ends_with(".png")) || name.starts_with(".tmp-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn ensure_out_dir(&mut self) -> Result<PathBuf, String> {
        if let Some(dir) = &self.canonical_out_dir {
            return Ok(dir.clone());
        }
        fs::create_dir_all(&self.out_dir)
            .map_err(|error| format!("Scene3D preview: creating {}: {error}", self.out_dir.display()))?;
        let canonical = fs::canonicalize(&self.out_dir)
            .map_err(|error| format!("Scene3D preview: resolving {}: {error}", self.out_dir.display()))?;
        self.canonical_out_dir = Some(canonical.clone());
        Ok(canonical)
    }

    fn handle_line(&mut self, line: &str) -> (Value, bool) {
        let parsed: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => {
                return (
                    json!({ "id": Value::Null, "ok": false, "error": format!("Scene3D preview: invalid request JSON: {error}") }),
                    false,
                );
            }
        };
        let id = parsed.get("id").cloned().unwrap_or(Value::Null);
        let op = parsed.get("op").and_then(Value::as_str).unwrap_or("render");
        match op {
            "ping" => (json!({ "id": id, "ok": true }), false),
            "shutdown" => (json!({ "id": id, "ok": true }), true),
            "render" => {
                let reply = match self.handle_render(&parsed) {
                    Ok(mut body) => {
                        body.insert("id".to_owned(), id);
                        body.insert("ok".to_owned(), Value::Bool(true));
                        Value::Object(body)
                    }
                    Err(error) => json!({ "id": id, "ok": false, "error": error }),
                };
                (reply, false)
            }
            other => {
                (json!({ "id": id, "ok": false, "error": format!("Scene3D preview: unknown op \"{other}\"") }), false)
            }
        }
    }

    fn handle_render(&mut self, req: &Value) -> Result<Map<String, Value>, String> {
        let started = Instant::now();
        let width = parse_dimension(req.get("width"), "width")?;
        let height = parse_dimension(req.get("height"), "height")?;
        let (render_w, render_h) = scale_preview_size(width, height, self.max_side)?;

        let scene_text = self.read_scene_text(req)?;
        if scene_text.len() > MAX_SCENE_BYTES {
            return Err(format!(
                "Scene3D: a scene of {} bytes is over the {MAX_SCENE_BYTES} limit: lower the Surface3D steps",
                scene_text.len()
            ));
        }

        let key = cache_key(&scene_text, render_w, render_h, self.renderer);
        if let Some(hit) = self.touch_cache(&key) {
            let mut body = Map::new();
            body.insert("url".to_owned(), json!(hit.url));
            body.insert("width".to_owned(), json!(hit.width));
            body.insert("height".to_owned(), json!(hit.height));
            body.insert("backend".to_owned(), json!(hit.backend));
            body.insert("ms".to_owned(), json!(started.elapsed().as_millis() as u64));
            body.insert("cached".to_owned(), Value::Bool(true));
            return Ok(body);
        }

        let resolved_json = resolve_preview_text_objects(&scene_text, &self.assets)?;
        let (rgba, backend) = render_preview_rgba(&self.assets, &resolved_json, render_w, render_h, self.renderer)?;
        let out_dir = self.ensure_out_dir()?;
        let frame_path = out_dir.join(format!("frame-{key}-{render_w}x{render_h}.png"));
        write_png_atomic(&frame_path, render_w, render_h, &rgba)?;
        let url = file_url(&frame_path)?;
        self.insert_cache(
            key,
            CachedFrame {
                url: url.clone(),
                width: render_w,
                height: render_h,
                backend,
                path: frame_path,
                last_used: 0,
            },
        );

        let mut body = Map::new();
        body.insert("url".to_owned(), json!(url));
        body.insert("width".to_owned(), json!(render_w));
        body.insert("height".to_owned(), json!(render_h));
        body.insert("backend".to_owned(), json!(backend));
        body.insert("ms".to_owned(), json!(started.elapsed().as_millis() as u64));
        body.insert("cached".to_owned(), Value::Bool(false));
        Ok(body)
    }

    fn read_scene_text(&mut self, req: &Value) -> Result<String, String> {
        if let Some(scene) = req.get("scene").and_then(Value::as_str) {
            return Ok(scene.to_owned());
        }
        let Some(scene_file) = req.get("sceneFile").and_then(Value::as_str) else {
            return Err("Scene3D preview: request needs scene or sceneFile".to_owned());
        };
        let out_dir = self.ensure_out_dir()?;
        let candidate = Path::new(scene_file);
        let canonical = fs::canonicalize(candidate)
            .map_err(|error| format!("Scene3D preview: resolving sceneFile {scene_file}: {error}"))?;
        if !canonical.starts_with(&out_dir) || !canonical.is_file() {
            return Err("Scene3D preview: sceneFile must stay inside the preview-3d directory".to_owned());
        }
        let _cleanup = DeleteOnDrop(canonical.clone());
        let metadata = fs::metadata(&canonical)
            .map_err(|error| format!("Scene3D preview: reading metadata for {scene_file}: {error}"))?;
        if metadata.len() > MAX_SCENE_BYTES as u64 {
            return Err(format!(
                "Scene3D: a scene of {} bytes is over the {MAX_SCENE_BYTES} limit: lower the Surface3D steps",
                metadata.len()
            ));
        }
        fs::read_to_string(&canonical)
            .map_err(|error| format!("Scene3D preview: reading sceneFile {scene_file}: {error}"))
    }

    fn touch_cache(&mut self, key: &str) -> Option<CachedFrame> {
        let entry = self.cache.get_mut(key)?;
        if !entry.path.is_file() {
            let old_clock = entry.last_used;
            self.order.remove(&old_clock);
            self.cache.remove(key);
            return None;
        }
        self.clock += 1;
        let old_clock = entry.last_used;
        entry.last_used = self.clock;
        self.order.remove(&old_clock);
        self.order.insert(self.clock, key.to_owned());
        Some(entry.clone())
    }

    fn insert_cache(&mut self, key: String, mut frame: CachedFrame) {
        self.clock += 1;
        frame.last_used = self.clock;
        if let Some(old) = self.cache.insert(key.clone(), frame) {
            self.order.remove(&old.last_used);
            if old.path != self.cache[&key].path {
                let _ = fs::remove_file(old.path);
            }
        }
        self.order.insert(self.clock, key);
        while self.cache.len() > MAX_DISK_FRAMES {
            let Some((_, oldest_key)) = self.order.pop_first() else {
                break;
            };
            if let Some(evicted) = self.cache.remove(&oldest_key) {
                let _ = fs::remove_file(evicted.path);
            }
        }
    }
}

pub(crate) fn scale_preview_size(width: u32, height: u32, max_side: u32) -> Result<(u32, u32), String> {
    if width == 0 || height == 0 {
        return Err("Scene3D: width and height must be at least 1".to_owned());
    }
    if max_side == 0 {
        return Err("Scene3D preview: max_side must be at least 1".to_owned());
    }
    let longest = width.max(height);
    if longest <= max_side {
        return Ok((width, height));
    }
    let scale = f64::from(max_side) / f64::from(longest);
    let scaled_w = (f64::from(width) * scale).round().max(1.0) as u32;
    let scaled_h = (f64::from(height) * scale).round().max(1.0) as u32;
    Ok((scaled_w, scaled_h))
}

fn parse_dimension(value: Option<&Value>, name: &str) -> Result<u32, String> {
    let raw = value
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("Scene3D preview: {name} must be a positive integer"))?;
    Ok(raw)
}

fn cache_key(scene_json: &str, width: u32, height: u32, renderer: Renderer) -> String {
    let tag = match renderer {
        Renderer::Auto => 0u8,
        Renderer::Cpu => 1u8,
        Renderer::Gpu => 2u8,
    };
    let mut hasher = blake3::Hasher::new();
    hasher.update(&[tag]);
    hasher.update(&width.to_le_bytes());
    hasher.update(&height.to_le_bytes());
    hasher.update(scene_json.as_bytes());
    hasher.finalize().to_hex()[..32].to_owned()
}

fn write_png_atomic(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".tmp-{}-{seq}.png", std::process::id()));
    let result = (|| -> Result<(), String> {
        let file =
            File::create(&tmp).map_err(|error| format!("Scene3D preview: creating {}: {error}", tmp.display()))?;
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer =
            encoder.write_header().map_err(|error| format!("Scene3D preview: encoding PNG header: {error}"))?;
        writer.write_image_data(rgba).map_err(|error| format!("Scene3D preview: encoding PNG pixels: {error}"))?;
        writer.finish().map_err(|error| format!("Scene3D preview: finishing PNG: {error}"))?;
        fs::rename(&tmp, path)
            .map_err(|error| format!("Scene3D preview: renaming {} to {}: {error}", tmp.display(), path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub(crate) fn file_url(path: &Path) -> Result<String, String> {
    if !path.is_absolute() {
        return Err(format!("Scene3D preview: expected absolute output path, got {}", path.display()));
    }
    let text = path.to_str().ok_or_else(|| format!("Scene3D preview: non-UTF-8 output path {}", path.display()))?;
    let mut normalized = text.replace('\\', "/");
    if let Some(rest) = normalized.strip_prefix("//?/") {
        normalized = rest.to_owned();
    }
    let has_drive =
        normalized.len() >= 2 && normalized.as_bytes()[0].is_ascii_alphabetic() && normalized.as_bytes()[1] == b':';
    if !normalized.starts_with('/') {
        normalized.insert(0, '/');
    }
    let mut out = String::from("file://");
    for (index, byte) in normalized.bytes().enumerate() {
        let is_drive_colon = has_drive && index == 2 && byte == b':';
        if is_drive_colon || matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/')
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(hex_upper(byte >> 4));
            out.push(hex_upper(byte & 0x0f));
        }
    }
    Ok(out)
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        _ => (b'A' + (nibble - 10)) as char,
    }
}

pub(crate) fn resolve_preview_text_objects<'a>(
    scene_json: &'a str,
    assets: &SceneAssets,
) -> Result<Cow<'a, str>, String> {
    if !scene_json.contains("\"text\"") {
        return Ok(Cow::Borrowed(scene_json));
    }
    let mut root: Value = serde_json::from_str(scene_json).map_err(|error| format!("Scene3D: {error}"))?;
    let Some(objects) = root.get_mut("objects").and_then(Value::as_array_mut) else {
        return Ok(Cow::Borrowed(scene_json));
    };
    let mut changed = false;
    for object in objects.iter_mut() {
        let Some(fields) = object.as_object() else {
            continue;
        };
        if fields.get("kind").and_then(Value::as_str) != Some("text") {
            continue;
        }
        let has_custom_font =
            ["fontPath", "fontSrc", "fontData"].iter().any(|key| fields.get(*key).is_some_and(|v| !v.is_null()));
        if has_custom_font {
            continue;
        }
        let Some(replacement) = outline_text_object(fields, assets)? else {
            *object = json!({
                "kind": "mesh",
                "component": "Text3D",
                "geometry": "box",
                "args": [0.001, 0.001, 0.001],
                "matrix": fields.get("matrix").cloned().unwrap_or_else(|| json!([1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1])),
                "castShadow": false,
                "receiveShadow": false,
                "material": { "opacity": 0 }
            });
            changed = true;
            continue;
        };
        *object = replacement;
        changed = true;
    }
    if changed {
        serde_json::to_string(&root).map(Cow::Owned).map_err(|error| format!("Scene3D: {error}"))
    } else {
        Ok(Cow::Borrowed(scene_json))
    }
}

fn outline_text_object(fields: &Map<String, Value>, assets: &SceneAssets) -> Result<Option<Value>, String> {
    let text = fields.get("text").and_then(Value::as_str).ok_or_else(|| "Text3D: text must be a string".to_owned())?;
    let weight = match fields.get("fontWeight") {
        None | Some(Value::Null) => DEFAULT_FONT_WEIGHT,
        Some(value) => value
            .as_u64()
            .and_then(|weight| u16::try_from(weight).ok())
            .filter(|weight| (1..=1000).contains(weight))
            .ok_or_else(|| format!("Text3D: fontWeight must be from 1 to 1000, not {value}"))?,
    };
    let size = match fields.get("size") {
        None | Some(Value::Null) => DEFAULT_TEXT_SIZE,
        Some(value) => value
            .as_f64()
            .filter(|size| size.is_finite() && *size > 0.0)
            .ok_or_else(|| format!("Text3D: size must be above 0, not {value}"))? as f32,
    };
    let depth = match fields.get("depth") {
        None | Some(Value::Null) => DEFAULT_TEXT_DEPTH,
        Some(value) => value
            .as_f64()
            .filter(|depth| depth.is_finite() && *depth > 0.0)
            .ok_or_else(|| format!("Text3D: depth must be above 0, not {value}"))? as f32,
    };
    let line_height = match fields.get("lineHeight") {
        None | Some(Value::Null) => DEFAULT_LINE_HEIGHT,
        Some(value) => value
            .as_f64()
            .filter(|height| height.is_finite() && *height > 0.0)
            .ok_or_else(|| format!("Text3D: lineHeight must be above 0, not {value}"))? as f32,
    };
    let align = match fields.get("align").and_then(Value::as_str).unwrap_or("center") {
        "left" => TextAlign::Left,
        "center" => TextAlign::Center,
        "right" => TextAlign::Right,
        other => return Err(format!("Text3D: align must be left, center or right, not \"{other}\"")),
    };
    let family = fields
        .get("fontFamily")
        .or_else(|| fields.get("font"))
        .and_then(|v| if v.is_null() { None } else { v.as_str() })
        .unwrap_or("Inter");
    let raw = outline_registered_with_fonts(assets.font_registry(), text, family, weight, size, line_height, align)?;
    if raw.is_empty() {
        return Ok(None);
    }
    let contours = raw
        .into_iter()
        .map(|contour| contour.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect())
        .collect();
    let outline = assets.store_outline(contours);
    let mut out = Map::new();
    out.insert("kind".to_owned(), json!("extrude"));
    out.insert("component".to_owned(), json!("Text3D"));
    out.insert("outline".to_owned(), json!(outline));
    out.insert("depth".to_owned(), json!(depth));
    out.insert("bevelSize".to_owned(), fields.get("bevelSize").cloned().unwrap_or(Value::Null));
    out.insert("bevelSegments".to_owned(), fields.get("bevelSegments").cloned().unwrap_or(Value::Null));
    out.insert(
        "matrix".to_owned(),
        fields.get("matrix").cloned().unwrap_or_else(|| json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])),
    );
    out.insert("material".to_owned(), fields.get("material").cloned().unwrap_or(Value::Null));
    out.insert("castShadow".to_owned(), fields.get("castShadow").cloned().unwrap_or(Value::Bool(true)));
    out.insert("receiveShadow".to_owned(), fields.get("receiveShadow").cloned().unwrap_or(Value::Bool(true)));
    Ok(Some(Value::Object(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX_SCENE: &str = r#"{"camera":{"position":[2.4,1.8,3.6],"target":[0,0,0],"up":[0,1,0],"fov":40,"near":0.1,"far":100},"background":[0.05,0.08,0.14,1],"environment":"studio","shadows":false,"antialias":1,"toneMapping":"aces","exposure":1,"fog":null,"bloom":null,"lights":[{"type":"directional","color":[1,1,1],"groundColor":null,"intensity":2.2,"position":[3,5,4],"target":[0,0,0],"cone":30,"shadowMapSize":null,"shadowSoftness":null,"shadowStrength":null,"shadowBounds":null,"castShadow":null}],"objects":[{"kind":"mesh","component":"Mesh","geometry":"box","args":[1,1,1],"src":null,"colors":null,"matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"instances":null,"material":{"color":[0.2,0.7,1,1],"roughness":0.35,"metalness":0.1},"castShadow":true,"receiveShadow":true}]}"#;

    fn test_session(renderer: Renderer, max_side: u32) -> (tempfile::TempDir, Session) {
        let dir = tempfile::tempdir().expect("temp dir");
        let resolver = Arc::new(AssetResolver::new(dir.path(), &[]).expect("resolver"));
        let session = Session::new(resolver, dir.path().join(".supermotion/preview-3d"), max_side, renderer);
        (dir, session)
    }

    #[test]
    fn scale_preview_size_caps_longest_side_without_upscaling() {
        assert_eq!(scale_preview_size(1920, 1080, 960).unwrap(), (960, 540));
        assert_eq!(scale_preview_size(1080, 1920, 960).unwrap(), (540, 960));
        assert_eq!(scale_preview_size(320, 180, 960).unwrap(), (320, 180));
        assert_eq!(scale_preview_size(4000, 10, 960).unwrap(), (960, 2));
        assert!(scale_preview_size(0, 180, 960).is_err());
        assert!(scale_preview_size(320, 180, 0).is_err());
    }

    fn file_url_to_path(url: &str) -> String {
        let raw = if cfg!(windows) {
            url.strip_prefix("file:///").expect("file url")
        } else {
            url.strip_prefix("file://").expect("file url")
        };
        let mut bytes = Vec::with_capacity(raw.len());
        let src = raw.as_bytes();
        let mut i = 0;
        while i < src.len() {
            if src[i] == b'%'
                && i + 2 < src.len()
                && let Ok(hex) = std::str::from_utf8(&src[i + 1..i + 3])
                && let Ok(byte) = u8::from_str_radix(hex, 16)
            {
                bytes.push(byte);
                i += 3;
                continue;
            }
            bytes.push(src[i]);
            i += 1;
        }
        String::from_utf8(bytes).expect("utf-8 path")
    }

    #[test]
    fn file_url_encodes_spaces_and_unicode_and_rejects_relative_paths() {
        #[cfg(windows)]
        {
            assert_eq!(
                file_url(Path::new(r"C:\my project\frame 1.png")).unwrap(),
                "file:///C:/my%20project/frame%201.png"
            );
            assert_eq!(file_url(Path::new(r"C:\café\f.png")).unwrap(), "file:///C:/caf%C3%A9/f.png");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(
                file_url(Path::new("/tmp/my project/frame 1.png")).unwrap(),
                "file:///tmp/my%20project/frame%201.png"
            );
            assert_eq!(file_url(Path::new("/tmp/café/f.png")).unwrap(), "file:///tmp/caf%C3%A9/f.png");
        }
        assert!(file_url(Path::new("relative/frame.png")).is_err());
    }

    #[test]
    fn render_writes_valid_png_caches_repeat_requests_and_recovers_after_errors() {
        let (_dir, mut session) = test_session(Renderer::Cpu, 160);
        let (first, exit) = session.handle_line(
            &json!({
                "op": "render",
                "id": 1,
                "width": 320,
                "height": 180,
                "scene": BOX_SCENE,
            })
            .to_string(),
        );
        assert!(!exit);
        assert_eq!(first["ok"], true, "{first}");
        assert_eq!(first["id"], 1);
        assert_eq!(first["width"], 160);
        assert_eq!(first["height"], 90);
        assert_eq!(first["backend"], "cpu");
        assert_eq!(first["cached"], false);
        let url = first["url"].as_str().expect("url");
        let path = file_url_to_path(url);
        let png_bytes = fs::read(path).expect("png exists");
        assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");

        let (second, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 2,
                "width": 320,
                "height": 180,
                "scene": BOX_SCENE,
            })
            .to_string(),
        );
        assert_eq!(second["ok"], true);
        assert_eq!(second["cached"], true);
        assert_eq!(second["url"], first["url"]);

        let bad = BOX_SCENE.replace("\"box\"", "\"blob\"");
        let (err_reply, exit) = session.handle_line(
            &json!({
                "op": "render",
                "id": 3,
                "width": 320,
                "height": 180,
                "scene": bad,
            })
            .to_string(),
        );
        assert!(!exit);
        assert_eq!(err_reply["ok"], false);
        assert_eq!(err_reply["id"], 3);
        assert!(err_reply["error"].as_str().unwrap_or_default().contains("blob"), "{err_reply}");

        let (recovered, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 4,
                "width": 320,
                "height": 180,
                "scene": BOX_SCENE,
            })
            .to_string(),
        );
        assert_eq!(recovered["ok"], true);
    }

    #[test]
    fn scene_file_confines_reads_to_out_dir_and_deletes_temp_input() {
        let (dir, mut session) = test_session(Renderer::Cpu, 128);
        let outside = dir.path().join("outside.json");
        fs::write(&outside, BOX_SCENE).unwrap();
        let (denied, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 1,
                "width": 128,
                "height": 72,
                "sceneFile": outside,
            })
            .to_string(),
        );
        assert_eq!(denied["ok"], false);
        assert!(denied["error"].as_str().unwrap_or_default().contains("preview-3d"), "{denied}");
        assert!(outside.is_file(), "rejected file outside out_dir must not be deleted");

        let out_dir = session.ensure_out_dir().unwrap();
        let req_file = out_dir.join("req-2.json");
        fs::write(&req_file, BOX_SCENE).unwrap();
        let (ok, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 2,
                "width": 128,
                "height": 72,
                "sceneFile": req_file,
            })
            .to_string(),
        );
        assert_eq!(ok["ok"], true, "{ok}");
        assert!(!req_file.exists(), "temp sceneFile is deleted after read");
    }

    #[test]
    fn registered_text3d_objects_resolve_to_extruded_inter_outlines() {
        let (_dir, mut session) = test_session(Renderer::Cpu, 160);
        let with_text = r#"{"camera":{"position":[0,0.4,4],"target":[0,0,0],"up":[0,1,0],"fov":40,"near":0.1,"far":100},"background":[0.05,0.08,0.14,1],"environment":"studio","shadows":false,"antialias":1,"toneMapping":"aces","exposure":1,"fog":null,"bloom":null,"lights":[{"type":"directional","color":[1,1,1],"intensity":2.2,"position":[2,4,3],"target":[0,0,0]}],"objects":[{"kind":"text","component":"Text3D","text":"HI","fontFamily":"Inter","fontWeight":700,"size":0.8,"depth":0.15,"lineHeight":1.25,"align":"center","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"material":{"color":[1,1,1,1]},"castShadow":true,"receiveShadow":true}]}"#;
        let resolved = resolve_preview_text_objects(with_text, &session.assets).expect("resolves Inter text");
        assert!(resolved.contains("\"kind\":\"extrude\""), "{resolved}");
        let (reply, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 1,
                "width": 160,
                "height": 90,
                "scene": with_text,
            })
            .to_string(),
        );
        assert_eq!(reply["ok"], true, "{reply}");
    }

    #[test]
    fn empty_text3d_object_renders_without_error() {
        let (_dir, mut session) = test_session(Renderer::Cpu, 128);
        let blank_text = r#"{"camera":{"position":[0,0,4],"target":[0,0,0],"up":[0,1,0],"fov":40,"near":0.1,"far":100},"background":[0.05,0.08,0.14,1],"environment":"none","shadows":false,"antialias":1,"toneMapping":"aces","exposure":1,"fog":null,"bloom":null,"lights":[],"objects":[{"kind":"text","component":"Text3D","text":"","fontFamily":"Inter","fontWeight":700,"size":0.8,"depth":0.15,"lineHeight":1.25,"align":"center","matrix":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],"material":{"color":[1,1,1,1]},"castShadow":true,"receiveShadow":true}]}"#;
        let (reply, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 1,
                "width": 128,
                "height": 72,
                "scene": blank_text,
            })
            .to_string(),
        );
        assert_eq!(reply["ok"], true, "{reply}");
    }

    #[test]
    fn disk_frame_cache_prunes_oldest_past_limit_and_cleans_stale_files() {
        let (_dir, mut session) = test_session(Renderer::Cpu, 64);
        let mut urls = Vec::new();
        for index in 0..(MAX_DISK_FRAMES + 4) {
            let scene = BOX_SCENE.replace("2.4,1.8,3.6", &format!("{:.2},1.8,3.6", 2.0 + index as f32 * 0.05));
            let (reply, _) = session.handle_line(
                &json!({
                    "op": "render",
                    "id": index + 1,
                    "width": 64,
                    "height": 36,
                    "scene": scene,
                })
                .to_string(),
            );
            assert_eq!(reply["ok"], true, "{reply}");
            urls.push(reply["url"].as_str().unwrap().to_owned());
        }
        assert_eq!(session.cache.len(), MAX_DISK_FRAMES);
        let oldest = file_url_to_path(&urls[0]);
        let newest = file_url_to_path(urls.last().unwrap());
        assert!(!Path::new(&oldest).exists(), "oldest cached png was pruned");
        assert!(Path::new(&newest).exists(), "newest cached png remains");

        let out_dir = session.ensure_out_dir().unwrap();
        let stale_tmp = out_dir.join(".tmp-999-1.png");
        let pending_req = out_dir.join("req-1.json");
        fs::write(&stale_tmp, b"partial").unwrap();
        fs::write(&pending_req, b"{}").unwrap();
        session.clean_stale_files();
        assert!(!stale_tmp.exists());
        assert!(!Path::new(&newest).exists());
        assert!(pending_req.exists(), "in-flight req file must not be removed on startup");
    }

    #[test]
    fn auto_renderer_renders_box_scene() {
        let (_dir, mut session) = test_session(Renderer::Auto, 160);
        let (reply, _) = session.handle_line(
            &json!({
                "op": "render",
                "id": 1,
                "width": 320,
                "height": 180,
                "scene": BOX_SCENE,
            })
            .to_string(),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let backend = reply["backend"].as_str().unwrap();
        assert!(backend == "gpu" || backend == "cpu", "{reply}");
    }
}
