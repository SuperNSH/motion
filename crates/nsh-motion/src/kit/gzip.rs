use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::Kit;
use crate::assets::AssetResolver;

const MAX_GZIP_BYTES: usize = 32 << 20;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    (name == "read-gzip-text").then(|| read_gzip_text(args, kit))
}

fn read_gzip_text(args: &Value, kit: &Kit) -> Result<Value, String> {
    let src = args["src"]
        .as_str()
        .or_else(|| args["path"].as_str())
        .filter(|value| !value.is_empty())
        .ok_or("readGzipText needs a non-empty `src`")?;
    let path = resolve_confined(src, &kit.assets)?;
    let bytes = decompress_gzip_file(src, &path)?;
    let text =
        String::from_utf8(bytes).map_err(|_| format!("readGzipText {src:?}: decompressed bytes are not UTF-8 text"))?;
    Ok(Value::String(text))
}

fn resolve_confined(src: &str, assets: &AssetResolver) -> Result<PathBuf, String> {
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") {
        return Err(format!("readGzipText {src:?}: remote and data URIs are not supported"));
    }
    if let Some(rest) = src.strip_prefix("asset:/") {
        let rest = rest.trim_start_matches('/');
        if let Some(registered) = assets.files().get(rest) {
            return verify_file(src, registered.clone());
        }
        return confine_under_root(src, assets.root(), assets.root().join(rest));
    }
    let candidate = if Path::new(src).is_absolute() { PathBuf::from(src) } else { assets.root().join(src) };
    confine_under_root(src, assets.root(), candidate)
}

fn confine_under_root(src: &str, root: &Path, candidate: PathBuf) -> Result<PathBuf, String> {
    let canonical_root =
        root.canonicalize().map_err(|error| format!("readGzipText: asset root {}: {error}", root.display()))?;
    let canonical_path = candidate.canonicalize().map_err(|error| {
        if has_parent_escape(src) {
            format!("readGzipText {src:?}: path escapes the asset root {}", canonical_root.display())
        } else {
            format!("readGzipText {src:?}: {error}")
        }
    })?;
    if !canonical_path.starts_with(&canonical_root) {
        return Err(format!("readGzipText {src:?}: path is outside the asset root {}", canonical_root.display()));
    }
    verify_file(src, canonical_path)
}

fn has_parent_escape(src: &str) -> bool {
    Path::new(src).components().any(|component| matches!(component, std::path::Component::ParentDir))
}

fn verify_file(src: &str, path: PathBuf) -> Result<PathBuf, String> {
    let metadata = std::fs::metadata(&path).map_err(|error| format!("readGzipText {src:?}: {error}"))?;
    if !metadata.is_file() {
        return Err(format!("readGzipText {src:?}: {} is not a file", path.display()));
    }
    Ok(path)
}

fn decompress_gzip_file(src: &str, path: &Path) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|error| format!("readGzipText {src:?}: {error}"))?;
    let mut header = [0u8; 2];
    if file.read_exact(&mut header).is_err() || header != [0x1f, 0x8b] {
        return Err(format!("readGzipText {src:?}: file is not valid gzip data"));
    }
    let chained = std::io::Read::chain(&header[..], file);
    let mut decoder = flate2::read::GzDecoder::new(chained).take(MAX_GZIP_BYTES as u64 + 1);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(|error| format!("readGzipText {src:?}: invalid gzip data: {error}"))?;
    if out.len() > MAX_GZIP_BYTES {
        return Err(format!("readGzipText {src:?}: decompressed size exceeds the {MAX_GZIP_BYTES} byte limit"));
    }
    Ok(out)
}
