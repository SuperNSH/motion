use std::io::Write;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;

use super::Kit;
use crate::render::resolve_media;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    (name == "lottie-load").then(|| load(args, kit))
}

fn load(args: &Value, kit: &Kit) -> Result<Value, String> {
    let src = args["src"].as_str().ok_or("lottie-load needs a `src`")?;
    let path = resolve_media(src, &kit.assets, "Lottie").map_err(|error| error.to_string())?;
    let mut animation = read_animation(src, &path)?;
    embed_images(&mut animation, src, kit.assets.root())?;
    Ok(animation)
}

pub(crate) fn read_animation(src: &str, path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("Lottie {src:?}: {error}"))?;
    if bytes.starts_with(b"PK") {
        return Err(format!(
            "Lottie {src:?} is a .lottie archive, which is not supported: unzip it and pass its animation JSON"
        ));
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("Lottie {src:?} is not valid JSON: {error}"))?;
    let is_animation = value.as_object().is_some_and(|object| object.get("layers").is_some_and(Value::is_array));
    if !is_animation {
        return Err(format!("Lottie {src:?} is not an animation: its top level needs a `layers` list"));
    }
    Ok(value)
}

fn embed_images(animation: &mut Value, src: &str, root: &Path) -> Result<(), String> {
    let Some(assets) = animation.get_mut("assets").and_then(Value::as_array_mut) else {
        return Ok(());
    };
    for asset in assets {
        let Some(object) = asset.as_object_mut() else {
            continue;
        };
        let Some(uri) = object.get("p").and_then(Value::as_str).filter(|p| p.starts_with("data:")).map(str::to_owned)
        else {
            continue;
        };
        let asset = write_data_uri(&uri, src, root)?;
        object.insert("p".to_owned(), Value::String(asset));
        object.insert("u".to_owned(), Value::String(String::new()));
    }
    Ok(())
}

fn write_data_uri(uri: &str, src: &str, root: &Path) -> Result<String, String> {
    let (header, payload) = uri
        .split_once(',')
        .ok_or_else(|| format!("Lottie {src:?} has an embedded image with no data after its comma"))?;
    let mime = header.strip_prefix("data:").and_then(|rest| rest.strip_suffix(";base64")).ok_or_else(|| {
        format!("Lottie {src:?} has an embedded image that is not base64: only base64 data URIs are read")
    })?;
    let extension = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        other => return Err(format!("Lottie {src:?} embeds a {other} image, which is not supported")),
    };
    let bytes = STANDARD
        .decode(payload)
        .map_err(|error| format!("Lottie {src:?} has an embedded image that is not valid base64: {error}"))?;
    let name = format!("{}.{extension}", blake3::hash(&bytes).to_hex());
    let dir = root.join(".nsh").join("motion").join("lottie");
    std::fs::create_dir_all(&dir).map_err(|error| format!("Lottie {src:?}: creating {}: {error}", dir.display()))?;
    let path = dir.join(&name);
    if !path.is_file() {
        write_staged(&path, &bytes).map_err(|error| format!("Lottie {src:?}: saving {}: {error}", path.display()))?;
    }
    Ok(format!("asset:/.nsh/motion/lottie/{name}"))
}

fn write_staged(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    staged.write_all(bytes)?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{embed_images, read_animation};

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lottie").join(name)
    }

    #[test]
    fn reads_an_animation_as_its_json() {
        let value = read_animation("bounce.json", &fixture("bounce.json")).expect("the fixture is an animation");
        assert_eq!(value["fr"].as_f64(), Some(30.0));
        assert_eq!(value["layers"].as_array().map(Vec::len), Some(3));
    }

    #[test]
    fn refuses_a_lottie_archive_by_name() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("anim.lottie");
        std::fs::write(&path, b"PK\x03\x04 not read").expect("the archive");
        let error = read_animation("anim.lottie", &path).expect_err("archives are not read");
        assert!(error.contains(".lottie archive") && error.contains("anim.lottie"), "{error}");
    }

    #[test]
    fn refuses_json_that_is_not_an_animation() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("plain.json");
        std::fs::write(&path, br#"{"w": 10}"#).expect("the file");
        let error = read_animation("plain.json", &path).expect_err("no layers");
        assert!(error.contains("layers"), "{error}");
    }

    #[test]
    fn refuses_a_file_that_is_not_json() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("broken.json");
        std::fs::write(&path, b"{ nope").expect("the file");
        let error = read_animation("broken.json", &path).expect_err("not JSON");
        assert!(error.contains("not valid JSON"), "{error}");
    }

    #[test]
    fn embedded_images_are_written_out_and_pointed_at() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("pic.json");
        std::fs::write(
            &path,
            br#"{"layers": [], "assets": [{"id": "a", "w": 1, "h": 1, "u": "", "p": "data:image/png;base64,iVBORw0KGgo="}]}"#,
        )
        .expect("the file");
        let mut animation = read_animation("pic.json", &path).expect("an animation");
        embed_images(&mut animation, "pic.json", dir.path()).expect("the image is written");
        let asset = animation["assets"][0]["p"].as_str().expect("an asset path").to_owned();
        let name = asset.strip_prefix("asset:/.nsh/motion/lottie/").expect("an asset under .nsh/motion/lottie");
        assert!(name.ends_with(".png"), "{asset}");
        let written = dir.path().join(".nsh/motion/lottie").join(name);
        assert_eq!(std::fs::read(&written).expect("the image"), b"\x89PNG\r\n\x1a\n");
        assert_eq!(animation["assets"][0]["u"].as_str(), Some(""));
    }

    #[test]
    fn refuses_an_embedded_image_that_is_not_base64() {
        let mut animation =
            serde_json::json!({"layers": [], "assets": [{"id": "a", "p": "data:image/svg+xml,%3Csvg%3E"}]});
        let dir = tempfile::tempdir().expect("a temp dir");
        let error = embed_images(&mut animation, "pic.json", dir.path()).expect_err("only base64 is read");
        assert!(error.contains("base64") && error.contains("pic.json"), "{error}");
    }
}
