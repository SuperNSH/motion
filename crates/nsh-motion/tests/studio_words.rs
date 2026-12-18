use std::{collections::BTreeMap, path::Path};

fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> &'a str {
    let start = text.find(open).unwrap_or_else(|| panic!("{open:?} is not in the text"));
    let body = start + open.len();
    let end = body + text[body..].find(close).unwrap_or_else(|| panic!("{close:?} does not close {open:?}"));
    &text[body..end]
}

fn unquote(text: &str) -> Option<&str> {
    text.trim().strip_prefix('"')?.strip_suffix('"')
}

fn object_literal(body: &str) -> BTreeMap<String, String> {
    body.split(',')
        .filter_map(|entry| {
            let (key, value) = entry.split_once(':')?;
            Some((unquote(key).unwrap_or_else(|| key.trim()).to_owned(), unquote(value)?.to_owned()))
        })
        .collect()
}

fn select_options(page: &str, id: &str) -> BTreeMap<String, String> {
    between(page, &format!("<select id=\"{id}\">"), "</select>")
        .split("<option ")
        .skip(1)
        .filter_map(|option| {
            let (value, rest) = option.strip_prefix("value=\"")?.split_once("\">")?;
            let (text, _) = rest.split_once("</option>")?;
            (!value.is_empty()).then(|| (value.to_owned(), text.to_owned()))
        })
        .collect()
}

#[test]
fn the_windows_captions_and_image_tint_are_the_browser_pages() {
    let page = read("src/exact.html");
    let labels = read("src/studio/10-core.js");
    let timeline = read("src/studio/30-timeline.js");
    let inspector = read("../../tsx/native-studio-inspector.tsx");
    let ui = read("../../tsx/native-studio-ui.tsx");
    let headless = read("tests/studio/inspector.test.tsx");

    let transitions = select_options(&page, "tp-kind");
    assert!(!transitions.is_empty());
    for twin in ["f-transitionIn", "f-transitionOut"] {
        assert_eq!(select_options(&page, twin), transitions, "#{twin} is #tp-kind");
    }
    assert_eq!(object_literal(between(&labels, "const TRANSITION_LABELS = {", "};")), transitions, "TRANSITION_LABELS");
    let easings = select_options(&page, "kp-easing");
    for twin in ["f-transitionInEasing", "f-transitionOutEasing"] {
        assert_eq!(select_options(&page, twin), easings, "#{twin} is #kp-easing");
    }
    for (name, id) in [
        ("TRANSITION_CAPTIONS", "tp-kind"),
        ("EASING_CAPTIONS", "kp-easing"),
        ("FIT_CAPTIONS", "f-fit"),
        ("BLEND_CAPTIONS", "f-blend"),
        ("STYLE_CAPTIONS", "f-fontStyle"),
        ("TRANSFORM_CAPTIONS", "f-textTransform"),
        ("DECORATION_CAPTIONS", "f-textDecoration"),
    ] {
        let declaration = between(&inspector, &format!("const {name}: Record<"), "};");
        let (_, body) = declaration.split_once("= {").unwrap();
        let captions = object_literal(body);
        assert!(!captions.is_empty(), "{name} is not an object literal of captions");
        assert_eq!(captions, select_options(&page, id), "{name} is the page's #{id}");
    }

    let mut shown: Vec<String> = transitions.values().chain(easings.values()).cloned().collect();
    shown.sort();
    let mut listed: Vec<String> =
        between(&headless, "for (const caption of [", "])").split(',').filter_map(unquote).map(str::to_owned).collect();
    listed.sort();
    assert_eq!(listed, shown, "inspector.test.tsx lists the page's transition and easing captions");

    let tint = between(&timeline, "if (kind === \"image\") return \"", "\";");
    assert_eq!(between(&ui, "image: \"", "\""), tint, "INK.image is the page's image tint");
}
