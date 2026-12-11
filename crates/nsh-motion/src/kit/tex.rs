use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use nsh_base::MATH_FONTS;
use ratex_font::{FontId, katex_ttf_glyph_char};
use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_parser::ParseError;
use ratex_types::{Color, DisplayItem, MathStyle, PathCommand};
use serde_json::{Value, json};
use skrifa::{
    FontRef, MetadataProvider as _, OutlineGlyphCollection,
    charmap::Charmap,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
    raw::TableProvider as _,
};

use super::Kit;

const TEX_LAYOUT: &str = "tex-layout";
const CACHE_LIMIT: usize = 256;
const PACKED_FONTS: [FontId; 19] = [
    FontId::AmsRegular,
    FontId::CaligraphicRegular,
    FontId::FrakturRegular,
    FontId::FrakturBold,
    FontId::MainBold,
    FontId::MainBoldItalic,
    FontId::MainItalic,
    FontId::MainRegular,
    FontId::MathBoldItalic,
    FontId::MathItalic,
    FontId::SansSerifBold,
    FontId::SansSerifItalic,
    FontId::SansSerifRegular,
    FontId::ScriptRegular,
    FontId::Size1Regular,
    FontId::Size2Regular,
    FontId::Size3Regular,
    FontId::Size4Regular,
    FontId::TypewriterRegular,
];
const TINTABLE_COMMANDS: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "delta",
    "epsilon",
    "varepsilon",
    "zeta",
    "eta",
    "theta",
    "vartheta",
    "iota",
    "kappa",
    "lambda",
    "mu",
    "nu",
    "xi",
    "omicron",
    "pi",
    "varpi",
    "rho",
    "varrho",
    "sigma",
    "varsigma",
    "tau",
    "upsilon",
    "phi",
    "varphi",
    "chi",
    "psi",
    "omega",
    "Gamma",
    "Delta",
    "Theta",
    "Lambda",
    "Xi",
    "Pi",
    "Sigma",
    "Upsilon",
    "Phi",
    "Psi",
    "Omega",
    "infty",
    "partial",
    "nabla",
    "hbar",
    "ell",
    "emptyset",
];
const VERBATIM_COMMANDS: &[&str] = &[
    "\\text",
    "\\textrm",
    "\\textbf",
    "\\textit",
    "\\mbox",
    "\\operatorname",
    "\\begin",
    "\\end",
    "\\color",
    "\\textcolor",
];

pub(super) fn run(name: &str, args: &Value, _kit: &Kit) -> Option<Result<Value, String>> {
    (name == TEX_LAYOUT).then(|| layout_request(args))
}

fn layout_request(args: &Value) -> Result<Value, String> {
    let key = args.to_string();
    let cache = CACHE.get_or_init(Mutex::default);
    if let Some(hit) = lock(cache).get(&key) {
        return Ok(hit.clone());
    }
    let value = Request::parse(args)?.typeset()?;
    let mut cache = lock(cache);
    if cache.len() >= CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(key, value.clone());
    Ok(value)
}

static CACHE: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Request {
    component: String,
    source: String,
    display: bool,
    color: Color,
    tints: Vec<(String, Color)>,
    fit: Option<(f64, f64)>,
}

impl Request {
    fn parse(args: &Value) -> Result<Self, String> {
        let source =
            args.get("source").and_then(Value::as_str).ok_or("tex-layout: the source must be a string")?.to_owned();
        let display = args.get("display").and_then(Value::as_bool).unwrap_or(true);
        let color_name = args.get("color").and_then(Value::as_str).unwrap_or("#ffffff");
        let color = Color::parse(color_name).ok_or_else(|| {
            format!("tex: color {color_name:?} is not a colour TeX reads; use #rrggbb or a CSS colour name")
        })?;
        let mut tints = Vec::new();
        if let Some(map) = args.get("colors").and_then(Value::as_object) {
            for (token, value) in map {
                if !is_ord_token(token) {
                    return Err(format!(
                        "texColors: {token:?} is not a letter, a digit or a Greek letter; colour other atoms with \\color in the TeX"
                    ));
                }
                let text = value.as_str().unwrap_or_default();
                let tint = Color::parse(text)
                    .ok_or_else(|| format!("texColors: {text:?} for {token:?} is not a colour TeX reads"))?;
                tints.push((token.clone(), tint));
            }
        }
        let component = args.get("component").and_then(Value::as_str).unwrap_or("tex").to_owned();
        let fit = args.get("width").and_then(Value::as_f64).zip(args.get("size").and_then(Value::as_f64));
        Ok(Self { component, source, display, color, tints, fit })
    }

    fn typeset(&self) -> Result<Value, String> {
        let checked = ratex_parser::parse(&self.source).map_err(|error| parse_failure(&self.source, &error))?;
        let nodes = if self.tints.is_empty() {
            checked
        } else {
            let tinted = tint(&self.source, &self.tints, &hex(self.color));
            ratex_parser::parse(&tinted).map_err(|error| parse_failure(&tinted, &error))?
        };
        let options = LayoutOptions {
            style: if self.display { MathStyle::Display } else { MathStyle::Text },
            color: self.color,
            ..LayoutOptions::default()
        };
        let root = layout(&nodes, &options);
        validate_layout(&root).map_err(|_| "tex: the layout is malformed or too large".to_owned())?;
        let list = to_display_list(&root);
        if let Some((width, size)) = self.fit {
            let natural = list.width * size;
            if natural > width + 1e-6 {
                return Err(format!(
                    "{}: width {width}px is narrower than the formula, which is {natural:.1}px wide",
                    self.component
                ));
            }
        }
        let paths = list.items.iter().map(item_value).collect::<Result<Vec<_>, _>>()?;
        Ok(json!({ "width": list.width, "height": list.height, "depth": list.depth, "paths": paths }))
    }
}

fn parse_failure(source: &str, error: &ParseError) -> String {
    match &error.loc {
        Some(loc) => format!("tex: {} at position {} in {source:?}", error.message, loc.start),
        None => format!("tex: {} in {source:?}", error.message),
    }
}

fn is_ord_token(token: &str) -> bool {
    let mut chars = token.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c.is_ascii_alphanumeric(),
        _ => token.strip_prefix('\\').is_some_and(|name| TINTABLE_COMMANDS.contains(&name)),
    }
}

fn tint(source: &str, tints: &[(String, Color)], base: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len() + 32 * tints.len());
    let mut at = 0;
    while at < chars.len() {
        let (token, end) = if chars[at] == '\\' {
            let end = control_end(&chars, at);
            (chars[at..end].iter().collect::<String>(), end)
        } else {
            (chars[at].to_string(), at + 1)
        };
        at = end;
        match tints.iter().find(|(key, _)| *key == token) {
            Some((_, color)) if is_ord_token(&token) => {
                out.push_str(&format!("{{\\color{{{}}}{token}\\color{{{base}}}}}", hex(*color)));
            }
            _ => {
                out.push_str(&token);
                if VERBATIM_COMMANDS.contains(&token.as_str()) {
                    let stop = group_end(&chars, at);
                    out.extend(chars[at..stop].iter());
                    at = stop;
                }
            }
        }
    }
    out
}

fn control_end(chars: &[char], at: usize) -> usize {
    let mut end = at + 1;
    if chars.get(end).is_some_and(char::is_ascii_alphabetic) {
        while chars.get(end).is_some_and(char::is_ascii_alphabetic) {
            end += 1;
        }
    } else if end < chars.len() {
        end += 1;
    }
    end
}

fn group_end(chars: &[char], at: usize) -> usize {
    let mut start = at;
    while chars.get(start) == Some(&' ') {
        start += 1;
    }
    if chars.get(start) != Some(&'{') {
        return at;
    }
    let mut depth = 0usize;
    let mut i = start;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

fn hex(color: Color) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(color.r), channel(color.g), channel(color.b))
}

fn item_value(item: &DisplayItem) -> Result<Value, String> {
    match item {
        DisplayItem::GlyphPath { x, y, scale, font, char_code, color } => {
            let (d, glyph) = glyph_path(font, *char_code, *scale)?;
            Ok(path_value(&d, *x, *y, &glyph.to_string(), *color, true))
        }
        DisplayItem::Line { x, y, width, thickness, color, dashed } => {
            if *dashed {
                return Err("tex: \\hdashline is not supported".to_owned());
            }
            Ok(path_value(&rectangle(*width, *thickness), *x, y - thickness / 2.0, "", *color, true))
        }
        DisplayItem::Rect { x, y, width, height, color } => {
            Ok(path_value(&rectangle(*width, *height), *x, *y, "", *color, true))
        }
        DisplayItem::Path { x, y, commands, fill, color } => {
            Ok(path_value(&commands_d(commands), *x, *y, "", *color, *fill))
        }
    }
}

fn path_value(d: &str, x: f64, y: f64, glyph: &str, color: Color, fill: bool) -> Value {
    json!({ "d": d, "x": x, "y": y, "char": glyph, "color": hex(color), "fill": fill })
}

fn rectangle(width: f64, height: f64) -> String {
    format!("M0 0L{} 0L{} {}L0 {}Z", number(width), number(width), number(height), number(height))
}

fn commands_d(commands: &[PathCommand]) -> String {
    let mut d = String::new();
    for command in commands {
        let segment = match *command {
            PathCommand::MoveTo { x, y } => format!("M{} {}", number(x), number(y)),
            PathCommand::LineTo { x, y } => format!("L{} {}", number(x), number(y)),
            PathCommand::QuadTo { x1, y1, x, y } => {
                format!("Q{} {} {} {}", number(x1), number(y1), number(x), number(y))
            }
            PathCommand::CubicTo { x1, y1, x2, y2, x, y } => {
                format!("C{} {} {} {} {} {}", number(x1), number(y1), number(x2), number(y2), number(x), number(y))
            }
            PathCommand::Close => "Z".to_owned(),
        };
        d.push_str(&segment);
    }
    d
}

fn number(value: f64) -> String {
    let text = format!("{value:.5}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" { "0".to_owned() } else { trimmed.to_owned() }
}

fn glyph_path(font: &str, char_code: u32, scale: f64) -> Result<(String, char), String> {
    let id = FontId::parse(font).ok_or_else(|| format!("tex: no KaTeX font is named {font:?}"))?;
    let glyph = katex_ttf_glyph_char(id, char_code);
    let face = faces()?.get(&id).ok_or_else(|| format!("tex: the KaTeX font {font} is not in the pack"))?;
    let index = face.charmap.map(glyph).ok_or_else(|| format!("tex: the KaTeX font {font} has no glyph {glyph:?}"))?;
    let mut pen = Pen { scale: scale / face.units_per_em, commands: Vec::new() };
    if let Some(outline) = face.outlines.get(index) {
        outline
            .draw(DrawSettings::unhinted(Size::unscaled(), LocationRef::default()), &mut pen)
            .map_err(|error| format!("tex: a glyph of {font} does not draw: {error}"))?;
    }
    Ok((commands_d(&pen.commands), glyph))
}

struct Pen {
    scale: f64,
    commands: Vec<PathCommand>,
}

impl Pen {
    fn point(&self, x: f32, y: f32) -> (f64, f64) {
        (f64::from(x) * self.scale, -f64::from(y) * self.scale)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.commands.push(PathCommand::MoveTo { x, y });
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.commands.push(PathCommand::LineTo { x, y });
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.point(x1, y1);
        let (x, y) = self.point(x, y);
        self.commands.push(PathCommand::QuadTo { x1, y1, x, y });
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.point(x1, y1);
        let (x2, y2) = self.point(x2, y2);
        let (x, y) = self.point(x, y);
        self.commands.push(PathCommand::CubicTo { x1, y1, x2, y2, x, y });
    }

    fn close(&mut self) {
        self.commands.push(PathCommand::Close);
    }
}

struct Face {
    charmap: Charmap<'static>,
    outlines: OutlineGlyphCollection<'static>,
    units_per_em: f64,
}

impl Face {
    fn parse(bytes: &'static [u8]) -> Option<Self> {
        let font = FontRef::new(bytes).ok()?;
        Some(Self {
            charmap: font.charmap(),
            outlines: font.outline_glyphs(),
            units_per_em: f64::from(font.head().ok()?.units_per_em()),
        })
    }
}

fn faces() -> Result<&'static HashMap<FontId, Face>, String> {
    static FACES: OnceLock<Result<HashMap<FontId, Face>, String>> = OnceLock::new();
    FACES.get_or_init(unpack).as_ref().map_err(Clone::clone)
}

fn unpack() -> Result<HashMap<FontId, Face>, String> {
    let bytes = zstd::decode_all(MATH_FONTS).map_err(|error| format!("tex: the KaTeX fonts do not unpack: {error}"))?;
    let mut rest: &'static [u8] = Vec::leak(bytes);
    let mut faces = HashMap::new();
    for id in PACKED_FONTS {
        let (length, tail) =
            rest.split_first_chunk::<4>().ok_or_else(|| "tex: the KaTeX pack ends before its last font".to_owned())?;
        let length = u32::from_le_bytes(*length) as usize;
        if length > tail.len() {
            return Err("tex: the KaTeX pack ends before its last font".to_owned());
        }
        let (font, after) = tail.split_at(length);
        rest = after;
        let face = Face::parse(font).ok_or_else(|| "tex: a packed KaTeX font does not parse".to_owned())?;
        faces.insert(id, face);
    }
    Ok(faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_of(source: &str) -> Result<Value, String> {
        layout_request(&json!({ "source": source, "display": true, "color": "#ffffff" }))
    }

    fn formula(source: &str) -> Value {
        layout_of(source).expect("the formula lays out")
    }

    fn paths(value: &Value) -> Vec<&Value> {
        value["paths"].as_array().expect("paths").iter().collect()
    }

    fn glyphs(value: &Value) -> Vec<&Value> {
        paths(value).into_iter().filter(|path| path["char"] != "").collect()
    }

    fn rules(value: &Value) -> Vec<&Value> {
        paths(value).into_iter().filter(|path| path["char"] == "").collect()
    }

    fn bounds(path: &Value) -> [f64; 4] {
        let d = path["d"].as_str().expect("d");
        let numbers: Vec<f64> = d
            .split(|c: char| c.is_ascii_alphabetic())
            .flat_map(str::split_whitespace)
            .filter_map(|text| text.parse().ok())
            .collect();
        let (x, y) = (path["x"].as_f64().expect("x"), path["y"].as_f64().expect("y"));
        let mut box_ = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for pair in numbers.chunks(2) {
            box_[0] = box_[0].min(x + pair[0]);
            box_[1] = box_[1].min(y + pair[1]);
            box_[2] = box_[2].max(x + pair[0]);
            box_[3] = box_[3].max(y + pair[1]);
        }
        box_
    }

    fn height(glyph: [f64; 4]) -> f64 {
        glyph[3] - glyph[1]
    }

    fn sorted_by(mut list: Vec<&Value>, key: impl Fn(&Value) -> f64) -> Vec<&Value> {
        list.sort_by(|a, b| key(a).total_cmp(&key(b)));
        list
    }

    #[test]
    fn a_fraction_centres_its_parts_on_the_bar() {
        let value = formula("\\frac{a}{b}");
        let bar = bounds(rules(&value).into_iter().next().expect("the bar"));
        let parts = sorted_by(glyphs(&value), |path| bounds(path)[1]);
        assert_eq!(parts.len(), 2, "the numerator and the denominator");
        let centre = (bar[0] + bar[2]) / 2.0;
        for part in parts.iter().map(|path| bounds(path)) {
            assert!(((part[0] + part[2]) / 2.0 - centre).abs() < 0.03, "{part:?} is not centred on {bar:?}");
        }
        assert!(bounds(parts[0])[3] < bar[1], "the numerator sits above the bar");
        assert!(bounds(parts[1])[1] > bar[3], "the denominator sits below the bar");
    }

    #[test]
    fn a_superscript_is_smaller_and_sits_above_the_base() {
        let two = formula("2");
        let alone = height(bounds(glyphs(&two)[0]));
        let value = formula("x^2");
        let parts = sorted_by(glyphs(&value), |path| bounds(path)[0]);
        let (base, sup) = (bounds(parts[0]), bounds(parts[1]));
        let ratio = height(sup) / alone;
        assert!((0.6..0.8).contains(&ratio), "a script is about 70 percent of the size: {ratio}");
        assert!((sup[1] + sup[3]) / 2.0 < (base[1] + base[3]) / 2.0, "the script is higher than the base");
    }

    #[test]
    fn a_radical_rule_covers_its_content() {
        let value = formula("\\sqrt{x}");
        let content = sorted_by(glyphs(&value), |path| bounds(path)[0]).pop().expect("the content");
        let content = bounds(content);
        let rule = rules(&value)
            .into_iter()
            .map(bounds)
            .find(|rule| rule[0] <= content[0] + 0.01 && rule[2] >= content[2] - 0.01 && rule[3] <= content[1]);
        assert!(rule.is_some(), "a rule above the content spans it: {content:?}");
    }

    #[test]
    fn an_unknown_command_names_itself_and_its_position() {
        let error = layout_of("a + \\foo").expect_err("\\foo is not a command");
        assert!(error.contains("\\foo"), "{error}");
        assert!(error.contains("position"), "{error}");
    }

    #[test]
    fn euler_and_a_matrix_lay_out() {
        assert!(paths(&formula("e^{i\\pi}+1=0")).len() > 5);
        let matrix = formula("\\begin{pmatrix}a&b\\\\c&d\\end{pmatrix}");
        assert!(glyphs(&matrix).len() >= 6, "four entries and two parentheses");
    }

    #[test]
    fn texcolors_tint_only_their_token() {
        let value = layout_request(&json!({
            "source": "x+y",
            "display": true,
            "color": "#ffffff",
            "colors": { "x": "#ff0000" }
        }))
        .expect("lays out");
        let colours: Vec<&str> = glyphs(&value).iter().filter_map(|path| path["color"].as_str()).collect();
        assert!(colours.contains(&"#ff0000"), "{colours:?}");
        assert!(colours.contains(&"#ffffff"), "{colours:?}");
    }

    #[test]
    fn a_tint_wraps_the_token_and_restores_the_base_colour() {
        let red = [("x".to_owned(), Color::rgb(1.0, 0.0, 0.0))];
        assert_eq!(tint("x^2 + y", &red, "#ffffff"), "{\\color{#ff0000}x\\color{#ffffff}}^2 + y");
        assert_eq!(tint("\\text{x} x", &red, "#ffffff"), "\\text{x} {\\color{#ff0000}x\\color{#ffffff}}");
    }

    #[test]
    fn a_tint_key_must_be_an_ordinary_atom() {
        let error = layout_request(&json!({ "source": "a+b", "colors": { "+": "#ff0000" } }))
            .expect_err("an operator is not tinted");
        assert!(error.contains("texColors"), "{error}");
    }

    #[test]
    fn a_width_narrower_than_the_formula_is_rejected() {
        let error = layout_request(&json!({ "source": "abcdef", "component": "Tex", "width": 120.0, "size": 100.0 }))
            .expect_err("six letters do not fit in 120 px at 100 px an em");
        assert!(error.starts_with("Tex: width 120px is narrower"), "{error}");
    }

    #[test]
    fn numbers_print_without_trailing_zeros() {
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(2.0), "2");
        assert_eq!(number(-0.000001), "0");
    }
}
