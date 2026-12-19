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

fn attribute<'a>(tag: &'a str, name: &str) -> &'a str {
    let at = tag.find(&format!(" {name}=")).unwrap_or_else(|| panic!("no {name}= in {tag}"));
    let value = &tag[at + name.len() + 2..];
    if let Some(literal) = value.strip_prefix('"') {
        let end = literal.find('"').unwrap_or_else(|| panic!("{name}= is not closed in {tag}"));
        return &literal[..end];
    }
    let template =
        value.strip_prefix("{`").unwrap_or_else(|| panic!("{name}= is neither a string nor a template in {tag}"));
    let end = template.find("`}").unwrap_or_else(|| panic!("{name}='s template is not closed in {tag}"));
    &template[..end]
}

fn field_labels(inspector: &str) -> BTreeMap<String, String> {
    let titles: Vec<&str> = between(inspector, "const title = edge === \"in\" ? \"", ";")
        .split("\" : \"")
        .map(|title| title.trim_matches('"'))
        .collect();
    assert_eq!(titles, ["In", "Out"], "the transition cards' titles");
    let mut labels = BTreeMap::new();
    for (at, _) in inspector.match_indices("<Field ") {
        let close = inspector[at..].find("/>").unwrap_or_else(|| panic!("the <Field at {at} is not closed"));
        let tag = &inspector[at..at + close + 2];
        let (id, label) = (attribute(tag, "id"), attribute(tag, "label"));
        let spellings: Vec<(String, String)> = if id.contains("${edge}") {
            ["in", "out"]
                .iter()
                .enumerate()
                .map(|(index, edge)| {
                    (
                        id.replace("${edge}", edge).replace("${title}", titles[index]),
                        label.replace("${edge}", edge).replace("${title}", titles[index]),
                    )
                })
                .collect()
        } else {
            vec![(id.to_owned(), label.to_owned())]
        };
        for (id, label) in spellings {
            if let Some(seen) = labels.insert(id.clone(), label.clone()) {
                assert_eq!(seen, label, "#{id} has one label");
            }
        }
    }
    labels
}

fn page_label<'a>(page: &'a str, control: &str) -> &'a str {
    let input = page.find(&format!("<input id=\"{control}\"")).unwrap_or_else(|| panic!("the page has no #{control}"));
    let label = page[..input].rfind("<label").unwrap_or_else(|| panic!("#{control} is not inside a <label>"));
    let open = label + page[label..input].find('>').unwrap();
    page[open + 1..input].split('<').next().unwrap().trim()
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

// why: the shadow fields are the one place the window qualifies a page word, with the fieldset's own legend, since its Transform already answers to label:X and label:Y.
#[test]
fn the_windows_field_labels_are_the_browser_pages() {
    let page = read("src/exact.html");
    let inspector = read("../../tsx/native-studio-inspector.tsx");
    let labels = field_labels(&inspector);
    let legend = |section: &str| {
        between(
            between(&page, &format!("<fieldset class=\"edit-section\" data-section=\"{section}\">"), "</fieldset>"),
            "<legend>",
            "</legend>",
        )
    };
    let table = [
        ("backdrop-blur", "f-backdropBlur", ""),
        ("blur", "f-blur", ""),
        ("duration", "f-duration", ""),
        ("font-size", "f-fontSize", ""),
        ("h", "f-height", ""),
        ("in-duration", "f-transitionInDuration", ""),
        ("letter-spacing", "f-letterSpacing", ""),
        ("line-height", "f-lineHeight", ""),
        ("opacity", "f-opacity", ""),
        ("out-duration", "f-transitionOutDuration", ""),
        ("padding", "f-padding", ""),
        ("radius", "f-radius", ""),
        ("rotation", "f-rotation", ""),
        ("scale", "f-scale", ""),
        ("shadow-blur", "f-shadowBlur", "shadow"),
        ("shadow-x", "f-shadowX", "shadow"),
        ("shadow-y", "f-shadowY", "shadow"),
        ("start", "f-from", ""),
        ("stroke", "f-strokeWidth", ""),
        ("w", "f-width", ""),
        ("x", "f-x", ""),
        ("y", "f-y", ""),
    ];
    let ids: Vec<&str> = table.iter().map(|(id, _, _)| *id).collect();
    assert_eq!(
        labels.keys().map(String::as_str).collect::<Vec<_>>(),
        ids,
        "every Field is in the table and every row is a Field"
    );
    for (id, control, section) in table {
        let word = page_label(&page, control);
        let expected = if section.is_empty() { word.to_owned() } else { format!("{} {word}", legend(section)) };
        assert_eq!(labels[id], expected, "the window's {id} is the page's #{control}");
    }
}
