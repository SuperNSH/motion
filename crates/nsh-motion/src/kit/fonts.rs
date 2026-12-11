use std::sync::Arc;

use nsh_render::FontRegistry;
use serde_json::{Value, json};

use super::Kit;
use crate::Error;
use crate::remote::{self, LocalFont};
use crate::render::resolve_media;

const FONTS_DIR: &str = "fonts";

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    match name {
        "font-load" => Some(load(args, kit).map_err(|error| error.to_string())),
        "font-file" => Some(load_file(args, kit).map_err(|error| error.to_string())),
        _ => None,
    }
}

struct Request<'a> {
    family: &'a str,
    weights: Vec<u16>,
    italic: bool,
}

fn request(args: &Value) -> Result<Request<'_>, Error> {
    let family = args["family"]
        .as_str()
        .map(str::trim)
        .filter(|family| !family.is_empty())
        .ok_or_else(|| Error::invalid("font-load: family must be a non-empty string"))?;
    let weights = match args.get("weights") {
        None | Some(Value::Null) => vec![400],
        Some(Value::Array(values)) if !values.is_empty() => values
            .iter()
            .map(|value| {
                value.as_u64().filter(|weight| (1..=1000).contains(weight)).map(|weight| weight as u16).ok_or_else(
                    || Error::invalid(format!("font-load: weights must be whole numbers from 1 to 1000, not {value}")),
                )
            })
            .collect::<Result<Vec<u16>, Error>>()?,
        Some(other) => return Err(Error::invalid(format!("font-load: weights must be a non-empty list, not {other}"))),
    };
    Ok(Request {
        family,
        weights,
        italic: match args.get("italic") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(italic)) => *italic,
            Some(other) => return Err(Error::invalid(format!("font-load: italic must be true or false, not {other}"))),
        },
    })
}

fn registry(kit: &Kit) -> Result<&FontRegistry, Error> {
    kit.fonts
        .get()
        .map(Arc::as_ref)
        .ok_or_else(|| Error::engine("fonts need the renderer's font registry, and this run has none"))
}

fn register(registry: &FontRegistry, font: &LocalFont) -> Result<(), Error> {
    registry.register(&font.bytes).map_err(|error| Error::invalid(format!("{}: {error}", font.path.display())))
}

fn load(args: &Value, kit: &Kit) -> Result<Value, Error> {
    let request = request(args)?;
    let registry = registry(kit)?;
    let dir = kit.assets.root().join(FONTS_DIR);
    let local: Vec<LocalFont> = remote::local_fonts(&dir)?
        .into_iter()
        .filter(|font| font.family.eq_ignore_ascii_case(request.family))
        .collect();
    if !local.is_empty() {
        for font in &local {
            register(registry, font)?;
        }
        return Ok(json!({ "family": request.family, "source": "fonts", "files": local.len() }));
    }
    let installed = remote::installed_fonts(request.family);
    if !installed.is_empty() {
        for font in &installed {
            register(registry, font)?;
        }
        return Ok(json!({ "family": request.family, "source": "installed", "files": installed.len() }));
    }
    let looked = format!("looked in {}, among the fonts installed on this machine", dir.display());
    let not_found =
        |tail: &str| Error::invalid(format!("font {:?} was not found: {looked}, and {tail}", request.family));
    if !remote::current().network() {
        return Err(not_found("on Google Fonts (pass --allow-network to look there)"));
    }
    let files = remote::google_font_files(request.family, &request.weights, request.italic)
        .map_err(|error| not_found(&format!("on Google Fonts ({error})")))?;
    for file in &files {
        let path = remote::fetch(&file.url)?;
        let bytes = std::fs::read(&path).map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
        registry.register(&bytes).map_err(|error| Error::invalid(format!("{}: {error}", path.display())))?;
    }
    Ok(json!({ "family": request.family, "source": "google", "files": files.len() }))
}

fn load_file(args: &Value, kit: &Kit) -> Result<Value, Error> {
    let src =
        args["src"].as_str().filter(|src| !src.is_empty()).ok_or_else(|| Error::invalid("font-file needs a src"))?;
    let path = resolve_media(src, &kit.assets, "font")?;
    let bytes = std::fs::read(&path).map_err(|error| Error::io(format!("reading {}", path.display()), error))?;
    let family = nsh_core::font_family(&bytes).map_err(|error| Error::invalid(format!("{src}: {error}")))?;
    registry(kit)?.register(&bytes).map_err(|error| Error::invalid(format!("{src}: {error}")))?;
    Ok(json!({ "family": family, "source": "file" }))
}
