use serde_json::{Value, json};

use super::Kit;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    match name {
        "three-scene" => Some(store(args, kit)),
        "three-text" => Some(outline(args, kit)),
        _ => None,
    }
}

fn store(args: &Value, kit: &Kit) -> Result<Value, String> {
    let scene =
        args["scene"].as_str().ok_or_else(|| "Scene3D: the scene must be the JSON text of a scene".to_owned())?;
    kit.three.store(scene).map(Value::from).map_err(|error| error.to_string())
}

fn outline(args: &Value, kit: &Kit) -> Result<Value, String> {
    let text = args["text"].as_str().ok_or_else(|| "Text3D: text must be a string".to_owned())?;
    let family = args["fontFamily"].as_str().ok_or_else(|| "Text3D: fontFamily must be a string".to_owned())?;
    let weight = args["fontWeight"]
        .as_u64()
        .and_then(|weight| u16::try_from(weight).ok())
        .filter(|weight| (1..=1000).contains(weight))
        .ok_or_else(|| format!("Text3D: fontWeight must be from 1 to 1000, not {}", args["fontWeight"]))?;
    let size = args["size"]
        .as_f64()
        .filter(|size| size.is_finite() && *size > 0.0)
        .ok_or_else(|| format!("Text3D: size must be above 0, not {}", args["size"]))? as f32;
    let fonts = kit.fonts.get().ok_or_else(|| "Text3D needs the renderer's fonts, and this run has none".to_owned())?;
    let glyphs = fonts.text_outline(text, family, weight, size).map_err(|error| format!("Text3D: {error}"))?;
    let shift = match args["align"].as_str() {
        Some("left") => 0.0,
        Some("center") => -glyphs.advance / 2.0,
        Some("right") => -glyphs.advance,
        other => return Err(format!("Text3D: align must be left, center or right, not {other:?}")),
    };
    let contours: Vec<Vec<f32>> =
        glyphs.contours.iter().map(|contour| contour.iter().flat_map(|&[x, y]| [x + shift, y]).collect()).collect();
    Ok(json!({ "contours": contours }))
}
