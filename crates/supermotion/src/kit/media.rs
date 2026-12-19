use serde_json::{Value, json};

use super::Kit;
use crate::render::resolve_media;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    (name == "media-info").then(|| media_info(args, kit))
}

fn media_info(args: &Value, kit: &Kit) -> Result<Value, String> {
    let src = args["src"].as_str().ok_or("media-info needs a `src`")?;
    let path = resolve_media(src, &kit.assets, "media").map_err(|error| error.to_string())?;
    let info = nsh_media::media_info(path).map_err(|error| error.to_string())?;
    Ok(json!({
        "duration": info.duration,
        "hasAudio": info.has_audio,
        "hasVideo": info.has_video,
        "width": info.width,
        "height": info.height,
        "fps": info.fps,
    }))
}
