use serde_json::{Value, json};
use supermotion_3d::{FontBook, Text3DOptions, TextAlign, text_contours};

use super::Kit;
use crate::render::resolve_media;

const DEFAULT_LINE_HEIGHT: f32 = 1.25;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    match name {
        "three-scene" => Some(store(args, kit)),
        "three-text" => Some(outline_handle(args, kit)),
        _ => None,
    }
}

fn store(args: &Value, kit: &Kit) -> Result<Value, String> {
    let scene =
        args["scene"].as_str().ok_or_else(|| "Scene3D: the scene must be the JSON text of a scene".to_owned())?;
    kit.three.store(scene).map(Value::from).map_err(|error| error.to_string())
}

fn outline_handle(args: &Value, kit: &Kit) -> Result<Value, String> {
    let contours = outline(args, kit)?;
    let count = contours.len();
    let points = contours
        .into_iter()
        .map(|contour| contour.as_chunks::<2>().0.iter().map(|&[x, y]| glam::Vec2::new(x, y)).collect())
        .collect();
    Ok(json!({ "outline": kit.three.store_outline(points), "count": count }))
}

fn outline(args: &Value, kit: &Kit) -> Result<Vec<Vec<f32>>, String> {
    let text = args["text"].as_str().ok_or_else(|| "Text3D: text must be a string".to_owned())?;
    let weight = args["fontWeight"]
        .as_u64()
        .and_then(|weight| u16::try_from(weight).ok())
        .filter(|weight| (1..=1000).contains(weight))
        .ok_or_else(|| format!("Text3D: fontWeight must be from 1 to 1000, not {}", args["fontWeight"]))?;
    let size = args["size"]
        .as_f64()
        .filter(|size| size.is_finite() && *size > 0.0)
        .ok_or_else(|| format!("Text3D: size must be above 0, not {}", args["size"]))? as f32;
    let line_height = match args.get("lineHeight") {
        None | Some(Value::Null) => DEFAULT_LINE_HEIGHT,
        Some(value) => value
            .as_f64()
            .filter(|height| height.is_finite() && *height > 0.0)
            .ok_or_else(|| format!("Text3D: lineHeight must be above 0, not {value}"))? as f32,
    };
    let align = match args["align"].as_str() {
        Some("left") => TextAlign::Left,
        Some("center") => TextAlign::Center,
        Some("right") => TextAlign::Right,
        other => return Err(format!("Text3D: align must be left, center or right, not {other:?}")),
    };
    let family = match args.get("fontFamily").or_else(|| args.get("font")).filter(|value| !value.is_null()) {
        None => None,
        Some(value) => Some(value.as_str().ok_or_else(|| "Text3D: fontFamily must be a string".to_owned())?),
    };
    let font_path = match args.get("fontPath").or_else(|| args.get("fontSrc")).filter(|value| !value.is_null()) {
        None => None,
        Some(value) => Some(value.as_str().ok_or_else(|| "Text3D: fontPath must be a string".to_owned())?),
    };
    let font_data = match args.get("fontData").filter(|value| !value.is_null()) {
        None => None,
        Some(value) => Some(value.as_str().ok_or_else(|| "Text3D: fontData must be a string".to_owned())?),
    };

    let spec = TextSpec { size, line_height, align, weight, family };
    if font_path.is_some() || font_data.is_some() {
        outline_custom(text, &spec, font_path, font_data, kit)
    } else {
        outline_registered(text, &spec, kit)
    }
}

struct TextSpec<'a> {
    size: f32,
    line_height: f32,
    align: TextAlign,
    weight: u16,
    family: Option<&'a str>,
}

fn outline_custom(
    text: &str,
    spec: &TextSpec<'_>,
    font_path: Option<&str>,
    font_data: Option<&str>,
    kit: &Kit,
) -> Result<Vec<Vec<f32>>, String> {
    let mut book = FontBook::new();
    let mut registered_family = None;
    if let Some(src) = font_path {
        let path = resolve_media(src, &kit.assets, "3D font").map_err(|error| format!("Text3D: {error}"))?;
        let bytes = std::fs::read(&path).map_err(|error| format!("Text3D: reading {}: {error}", path.display()))?;
        registered_family = Some(book.register_bytes(bytes).map_err(|error| error.message().to_owned())?);
    }
    if let Some(encoded) = font_data {
        let bytes = decode_font_data(encoded)?;
        registered_family = Some(book.register_bytes(bytes).map_err(|error| error.message().to_owned())?);
    }
    let mut options = Text3DOptions::default();
    options.size = spec.size;
    options.line_height = spec.line_height;
    options.align = spec.align;
    options.font_weight = spec.weight;
    options.font_family = spec.family.map(str::to_owned).or(registered_family).unwrap_or_else(|| "Inter".to_owned());
    let raw = text_contours(text, &options, &book).map_err(|error| error.message().to_owned())?;
    Ok(raw.into_iter().map(|contour| contour.into_iter().flat_map(|point| [point.x, point.y]).collect()).collect())
}

fn outline_registered(text: &str, spec: &TextSpec<'_>, kit: &Kit) -> Result<Vec<Vec<f32>>, String> {
    let family = spec.family.unwrap_or("Inter");
    let fonts = kit.fonts().ok_or_else(|| "Text3D needs the renderer's fonts, and this run has none".to_owned())?;
    outline_registered_with_fonts(fonts, text, family, spec.weight, spec.size, spec.line_height, spec.align)
}

pub(crate) fn outline_registered_with_fonts(
    fonts: &nsh_render::FontRegistry,
    text: &str,
    family: &str,
    weight: u16,
    size: f32,
    line_height: f32,
    align: TextAlign,
) -> Result<Vec<Vec<f32>>, String> {
    let line_step = size * line_height;
    let mut contours = Vec::new();
    for (line_index, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let glyphs = fonts.text_outline(line, family, weight, size).map_err(|error| format!("Text3D: {error}"))?;
        let shift_x = match align {
            TextAlign::Left => 0.0,
            TextAlign::Center => -glyphs.advance / 2.0,
            TextAlign::Right => -glyphs.advance,
        };
        let shift_y = -(line_index as f32) * line_step;
        contours.extend(
            glyphs
                .contours
                .iter()
                .map(|contour| contour.iter().flat_map(|&[x, y]| [x + shift_x, y + shift_y]).collect()),
        );
    }
    Ok(contours)
}

fn decode_font_data(encoded: &str) -> Result<Vec<u8>, String> {
    use base64::Engine as _;

    let payload = if let Some(rest) = encoded.strip_prefix("data:") {
        let (meta, data) = rest.split_once(',').ok_or_else(|| "Text3D: fontData data URI is missing ','".to_owned())?;
        if !meta.to_ascii_lowercase().ends_with(";base64") {
            return Err("Text3D: fontData data URI must be base64-encoded".to_owned());
        }
        data
    } else {
        encoded
    };
    let compact: String = payload.chars().filter(|ch| !ch.is_ascii_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|error| format!("Text3D: fontData has invalid base64: {error}"))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, OnceLock};

    use base64::Engine as _;
    use nsh_render::FontRegistry;
    use serde_json::json;

    use super::*;
    use crate::{assets::AssetResolver, three::ThreeScenes};

    const CUSTOM_FONT: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fonts/Custom.ttf"));

    fn test_kit(root: &std::path::Path, with_fonts: bool) -> Kit {
        let assets = Arc::new(AssetResolver::new(root, &[]).expect("resolver"));
        let three = Arc::new(ThreeScenes::new(assets.clone()));
        let fonts = OnceLock::new();
        if with_fonts {
            let _ = fonts.set(crate::kit::SharedFonts::from_registry(Arc::new(FontRegistry::new(false))));
        }
        Kit::for_test(assets, three, fonts)
    }

    fn bounds(contours: &[Vec<f32>]) -> (f32, f32, f32, f32) {
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for contour in contours {
            for &[x, y] in contour.as_chunks::<2>().0 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        (min_x, max_x, min_y, max_y)
    }

    #[test]
    fn multiline_registered_text_respects_line_height_and_align() {
        let dir = tempfile::tempdir().expect("temp dir");
        let kit = test_kit(dir.path(), true);

        let compact = outline(
            &json!({
                "text": "II\nWWW",
                "fontFamily": "Inter",
                "fontWeight": 700,
                "size": 1.0,
                "lineHeight": 1.0,
                "align": "left",
            }),
            &kit,
        )
        .expect("compact outlines");
        let spaced = outline(
            &json!({
                "text": "II\nWWW",
                "fontFamily": "Inter",
                "fontWeight": 700,
                "size": 1.0,
                "lineHeight": 2.0,
                "align": "left",
            }),
            &kit,
        )
        .expect("spaced outlines");
        let right = outline(
            &json!({
                "text": "II\nWWW",
                "fontFamily": "Inter",
                "fontWeight": 700,
                "size": 1.0,
                "lineHeight": 1.2,
                "align": "right",
            }),
            &kit,
        )
        .expect("right outlines");

        let (min_x_c, max_x_c, min_y_c, max_y_c) = bounds(&compact);
        let (_, _, min_y_s, max_y_s) = bounds(&spaced);
        let (min_x_r, max_x_r, _, _) = bounds(&right);
        assert!(min_y_s < min_y_c - 0.8, "lineHeight pushes second line lower: {min_y_c} vs {min_y_s}");
        assert!((max_y_c - max_y_s).abs() < 1e-4, "top line stays anchored at origin");
        assert!(min_x_c >= -0.05 && max_x_c > 1.0, "left aligned starts near 0");
        assert!(max_x_r <= 0.05 && min_x_r < -1.0, "right aligned ends near 0");
    }

    #[test]
    fn custom_font_path_and_font_data_outline_multiline_without_font_registry() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("Custom.ttf"), CUSTOM_FONT).expect("write font");
        let kit = test_kit(dir.path(), false);

        let from_path = outline(
            &json!({
                "text": "Hello\nmotion",
                "fontPath": "Custom.ttf",
                "fontWeight": 700,
                "size": 0.9,
                "lineHeight": 1.3,
                "align": "center",
            }),
            &kit,
        )
        .expect("outlines from fontPath");
        assert!(!from_path.is_empty());

        let b64 = base64::engine::general_purpose::STANDARD.encode(CUSTOM_FONT);
        let from_data = outline(
            &json!({
                "text": "Hello\nmotion",
                "fontData": format!("data:font/ttf;base64,{b64}"),
                "fontWeight": 700,
                "size": 0.9,
                "lineHeight": 1.3,
                "align": "center",
            }),
            &kit,
        )
        .expect("outlines from fontData");
        assert_eq!(from_path, from_data);
    }

    #[test]
    fn a_text_outline_is_answered_as_a_handle_the_scene_store_resolves() {
        let dir = tempfile::tempdir().expect("temp dir");
        let kit = test_kit(dir.path(), true);
        let args = json!({ "text": "Hi", "fontFamily": "Inter", "fontWeight": 700, "size": 1.0, "align": "center" });
        let answer = outline_handle(&args, &kit).expect("a handle");
        assert!(answer.get("contours").is_none(), "the contours stay in the renderer");
        assert_eq!(answer["count"].as_u64(), Some(outline(&args, &kit).expect("contours").len() as u64));
        assert_eq!(outline_handle(&args, &kit).expect("a handle"), answer, "equal text has one handle");
    }

    #[test]
    fn unknown_font_error_names_text3d_and_the_missing_family() {
        let dir = tempfile::tempdir().expect("temp dir");
        let kit = test_kit(dir.path(), true);
        let error = outline(
            &json!({ "text": "L", "fontFamily": "Nope", "fontWeight": 700, "size": 1.2, "align": "center" }),
            &kit,
        )
        .expect_err("missing font");
        assert!(error.contains("Text3D") && error.contains("Nope"), "{error}");
    }
}
