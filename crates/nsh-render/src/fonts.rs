use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use nsh_core::{FamilyName, for_each_font_family};
use skia_safe::{
    Data, Font, FontMgr, FontStyle, FourByteTag, Path, PathVerb, Point, Typeface, Unichar,
    font_style::{Slant, Weight},
    textlayout::{FontCollection, TypefaceFontProvider},
};

pub const DEFAULT_FONT_FAMILY: &str = "Inter";
pub const MONOSPACE_FONT_FAMILY: &str = "JetBrains Mono";
pub const SERIF_FONT_FAMILY: &str = "Newsreader";

const BUNDLED: [(&str, &[u8]); 11] = [
    (DEFAULT_FONT_FAMILY, include_bytes!("../fonts/Inter-Regular.ttf")),
    (DEFAULT_FONT_FAMILY, include_bytes!("../fonts/Inter-SemiBold.ttf")),
    (DEFAULT_FONT_FAMILY, include_bytes!("../fonts/Inter-Bold.ttf")),
    (MONOSPACE_FONT_FAMILY, include_bytes!("../fonts/JetBrainsMono-400.ttf")),
    (MONOSPACE_FONT_FAMILY, include_bytes!("../fonts/JetBrainsMono-700.ttf")),
    (SERIF_FONT_FAMILY, include_bytes!("../fonts/Newsreader-400.ttf")),
    (SERIF_FONT_FAMILY, include_bytes!("../fonts/Newsreader-400-Italic.ttf")),
    (SERIF_FONT_FAMILY, include_bytes!("../fonts/Newsreader-600.ttf")),
    ("Oswald", include_bytes!("../fonts/Oswald-700.ttf")),
    ("Space Grotesk", include_bytes!("../fonts/SpaceGrotesk-500.ttf")),
    ("Space Grotesk", include_bytes!("../fonts/SpaceGrotesk-700.ttf")),
];

const BUNDLED_FILES: [&str; 11] = [
    "Inter-Regular.ttf",
    "Inter-SemiBold.ttf",
    "Inter-Bold.ttf",
    "JetBrainsMono-400.ttf",
    "JetBrainsMono-700.ttf",
    "Newsreader-400.ttf",
    "Newsreader-400-Italic.ttf",
    "Newsreader-600.ttf",
    "Oswald-700.ttf",
    "SpaceGrotesk-500.ttf",
    "SpaceGrotesk-700.ttf",
];

/// The bundled font files as `(file name, bytes)`, for a preview that registers them with its host.
pub fn bundled_font_files() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    BUNDLED_FILES.iter().zip(BUNDLED.iter()).map(|(name, (_, bytes))| (*name, *bytes))
}

#[derive(Clone)]
pub(crate) struct RegisteredFont {
    pub(crate) family: Arc<str>,
    pub(crate) data: Data,
    pub(crate) typeface: Typeface,
}

pub struct FontRegistry {
    system_fonts: bool,
    fonts: Mutex<Vec<RegisteredFont>>,
}

impl FontRegistry {
    pub fn new(system_fonts: bool) -> Self {
        Self { system_fonts, fonts: Mutex::new(Vec::new()) }
    }

    pub fn system_fonts(&self) -> bool {
        self.system_fonts
    }

    pub fn draws(&self, c: char) -> bool {
        is_ignorable(c)
            || self.system_fonts
            || self.lock().iter().any(|font| font.typeface.unichar_to_glyph(c as Unichar) != 0)
            || bundled_faces().iter().any(|(_, face)| face.unichar_to_glyph(c as Unichar) != 0)
    }

    pub fn version(&self) -> u32 {
        self.lock().len() as u32
    }

    pub fn register(&self, data: &[u8]) -> Result<(), String> {
        if self.lock().iter().any(|font| &*font.data == data) {
            return Ok(());
        }
        let shared = Data::new_copy(data);
        let Some(typeface) = FontMgr::new().new_from_data(shared.clone(), None) else {
            return Err("not a TrueType or OpenType font".to_owned());
        };
        let family = nsh_core::font_family(data)?;
        self.lock().push(RegisteredFont { family: family.into(), data: shared, typeface });
        Ok(())
    }

    pub fn svg_font_mgr_for(&self, svg_bytes: &[u8]) -> FontMgr {
        let registered: Vec<(Arc<str>, Typeface)> =
            self.lock().iter().map(|font| (font.family.clone(), font.typeface.clone())).collect();
        let bundled = bundled_faces();
        let mut prov = svg_provider_for(&registered, &bundled);
        if self.system_fonts
            && let Ok(text) = std::str::from_utf8(svg_bytes)
        {
            let installed = FontMgr::new();
            for family in svg_font_families(text) {
                if registered.iter().any(|(name, _)| name.eq_ignore_ascii_case(&family))
                    || bundled.iter().any(|(name, _)| name.eq_ignore_ascii_case(&family))
                {
                    continue;
                }
                let mut set = installed.match_family(&family);
                for index in 0..set.count() {
                    if let Some(face) = set.new_typeface(index) {
                        prov.register_typeface(face, Some(family.as_str()));
                    }
                }
            }
        }
        FontMgr::from(prov)
    }

    pub(crate) fn range(&self, from: usize, to: usize) -> Vec<RegisteredFont> {
        self.lock()[from..to].to_vec()
    }

    pub(crate) fn svg_font_mgr(&self, svg_bytes: &[u8]) -> FontMgr {
        let mut set = FontSet::new(self.system_fonts);
        set.sync(self, self.version());
        set.svg_font_mgr_for(svg_bytes)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<RegisteredFont>> {
        self.fonts.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextOutline {
    pub contours: Vec<Vec<[f32; 2]>>,
    pub advance: f32,
}

const CURVE_STEPS: u32 = 8;
const OUTLINE_EM: f32 = 1000.0;

impl FontRegistry {
    pub fn text_outline(&self, text: &str, family: &str, weight: u16, size: f32) -> Result<TextOutline, String> {
        let font = Font::from_typeface(self.outline_face(family, weight)?, OUTLINE_EM);
        let scale = size / OUTLINE_EM;
        let mut outline = TextOutline { contours: Vec::new(), advance: 0.0 };
        for character in text.chars() {
            let glyph = font.unichar_to_glyph(character as Unichar);
            if glyph == 0 {
                return Err(format!("no glyph for {character:?} in {family}: the font must have every character"));
            }
            let mut width = [0.0f32];
            font.get_widths(&[glyph], &mut width);
            if let Some(path) = font.get_path(glyph) {
                flatten(&path, outline.advance, scale, &mut outline.contours);
            }
            outline.advance += width[0] * scale;
        }
        Ok(outline)
    }

    fn outline_face(&self, family: &str, weight: u16) -> Result<Typeface, String> {
        let registered =
            self.lock().iter().find(|font| font.family.eq_ignore_ascii_case(family)).map(|font| font.typeface.clone());
        if let Some(typeface) = registered {
            return Ok(typeface);
        }
        bundled_upright_face(family, weight)
            .ok_or_else(|| format!("no font named {family}: register it, or use {DEFAULT_FONT_FAMILY}"))
    }
}

fn flatten(path: &Path, pen: f32, scale: f32, contours: &mut Vec<Vec<[f32; 2]>>) {
    let mut current: Vec<[f32; 2]> = Vec::new();
    let mut start = [0.0f32; 2];
    let mut last = [0.0f32; 2];
    for record in path.iter() {
        let points = record.points();
        match record.verb() {
            PathVerb::Move => {
                finish_contour(&mut current, contours);
                start = place(points[0], pen, scale);
                last = start;
                current.push(start);
            }
            PathVerb::Line => {
                last = place(points[1], pen, scale);
                current.push(last);
            }
            PathVerb::Quad | PathVerb::Conic => {
                let (control, end) = (place(points[1], pen, scale), place(points[2], pen, scale));
                for step in 1..=CURVE_STEPS {
                    let t = step as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    current.push(blend(&[(u * u, last), (2.0 * u * t, control), (t * t, end)]));
                }
                last = end;
            }
            PathVerb::Cubic => {
                let (first, second, end) =
                    (place(points[1], pen, scale), place(points[2], pen, scale), place(points[3], pen, scale));
                for step in 1..=CURVE_STEPS {
                    let t = step as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    current.push(blend(&[
                        (u * u * u, last),
                        (3.0 * u * u * t, first),
                        (3.0 * u * t * t, second),
                        (t * t * t, end),
                    ]));
                }
                last = end;
            }
            PathVerb::Close => {
                finish_contour(&mut current, contours);
                last = start;
            }
        }
    }
    finish_contour(&mut current, contours);
}

fn finish_contour(current: &mut Vec<[f32; 2]>, contours: &mut Vec<Vec<[f32; 2]>>) {
    if current.len() >= 2 {
        contours.push(std::mem::take(current));
    } else {
        current.clear();
    }
}

fn place(point: Point, pen: f32, scale: f32) -> [f32; 2] {
    [point.x * scale + pen, -point.y * scale]
}

fn blend(terms: &[(f32, [f32; 2])]) -> [f32; 2] {
    terms.iter().fold([0.0f32; 2], |sum, (weight, point)| [sum[0] + weight * point[0], sum[1] + weight * point[1]])
}

pub(crate) struct Resolved {
    pub(crate) families: Vec<Arc<str>>,
    pub(crate) unknown: Vec<Arc<str>>,
}

enum Entry {
    Found(Arc<str>),
    Missing(Arc<str>),
}

pub(crate) struct FontSet {
    collection: FontCollection,
    version: u32,
    registered: Vec<Arc<str>>,
    faces: Vec<(Arc<str>, Typeface)>,
    bundled: Vec<(Arc<str>, Typeface)>,
    weight_axis: Vec<(Arc<str>, Weight)>,
    installed: Option<FontMgr>,
    inter: Arc<str>,
    mono: Arc<str>,
    serif: Arc<str>,
    resolved: RefCell<HashMap<String, Arc<Resolved>>>,
    // why: Skia's FontMgr is neither Send nor Sync, so each FontSet makes its own system manager.
    system_fallback: OnceCell<FontMgr>,
    fallback: OnceCell<FontCollection>,
    svg_mgr: OnceCell<FontMgr>,
    covered: RefCell<HashMap<char, bool>>,
}

impl FontSet {
    pub(crate) fn new(system: bool) -> Self {
        Self::with_installed(system.then(FontMgr::new))
    }

    fn with_installed(installed: Option<FontMgr>) -> Self {
        let bundled = bundled_faces();
        let collection = collection(&provider(&[], &bundled), installed.as_ref());
        Self {
            collection,
            version: 0,
            registered: Vec::new(),
            faces: Vec::new(),
            bundled,
            weight_axis: Vec::new(),
            installed,
            inter: Arc::from(DEFAULT_FONT_FAMILY),
            mono: Arc::from(MONOSPACE_FONT_FAMILY),
            serif: Arc::from(SERIF_FONT_FAMILY),
            resolved: RefCell::new(HashMap::new()),
            system_fallback: OnceCell::new(),
            fallback: OnceCell::new(),
            svg_mgr: OnceCell::new(),
            covered: RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn collection(&self) -> &FontCollection {
        &self.collection
    }

    pub(crate) fn svg_font_mgr_for(&self, svg_bytes: &[u8]) -> FontMgr {
        let Some(installed) = &self.installed else {
            return self.svg_mgr.get_or_init(|| FontMgr::from(self.svg_provider())).clone();
        };
        let mut prov = self.svg_provider();
        if let Ok(text) = std::str::from_utf8(svg_bytes) {
            for family in svg_font_families(text) {
                if self.faces.iter().any(|(name, _)| name.eq_ignore_ascii_case(&family))
                    || self.bundled.iter().any(|(name, _)| name.eq_ignore_ascii_case(&family))
                {
                    continue;
                }
                let mut set = installed.match_family(&family);
                for index in 0..set.count() {
                    if let Some(face) = set.new_typeface(index) {
                        prov.register_typeface(face, Some(family.as_str()));
                    }
                }
            }
        }
        FontMgr::from(prov)
    }

    fn svg_provider(&self) -> TypefaceFontProvider {
        svg_provider_for(&self.faces, &self.bundled)
    }

    pub(crate) fn fallback_collection(&self) -> &FontCollection {
        self.fallback.get_or_init(|| {
            let system = self.system_fallback.get_or_init(FontMgr::new);
            collection(&provider(&self.faces, &self.bundled), Some(system))
        })
    }

    pub(crate) fn uncovered_char(&self, text: &str) -> Option<char> {
        if self.installed.is_some() || text.is_ascii() {
            return None;
        }
        text.chars().find(|&c| !is_ignorable(c) && !self.covers(c))
    }

    pub(crate) fn system_draws(&self, c: char) -> bool {
        let system = self.system_fallback.get_or_init(FontMgr::new);
        system.match_family_style_character(DEFAULT_FONT_FAMILY, FontStyle::normal(), &[], c as Unichar).is_some()
    }

    fn covers(&self, c: char) -> bool {
        let cached = self.covered.borrow().get(&c).copied();
        if let Some(covers) = cached {
            return covers;
        }
        let covers = self.faces.iter().chain(&self.bundled).any(|(_, face)| face.unichar_to_glyph(c as Unichar) != 0);
        self.covered.borrow_mut().insert(c, covers);
        covers
    }

    pub(crate) fn sync(&mut self, registry: &FontRegistry, version: u32) -> bool {
        if version == self.version {
            return false;
        }
        if version < self.version {
            *self = Self::with_installed(self.installed.clone());
        }
        for font in registry.range(self.version as usize, version as usize) {
            let typeface = font.typeface;
            let name = match self.registered.iter().find(|name| name.eq_ignore_ascii_case(&font.family)) {
                Some(name) => name.clone(),
                None => {
                    self.registered.push(font.family.clone());
                    font.family.clone()
                }
            };
            if typeface.variation_design_parameters().is_some_and(|axes| axes.iter().any(|axis| axis.tag == WGHT)) {
                self.weight_axis.push((name.clone(), typeface.font_style().weight()));
            }
            self.faces.push((name, typeface));
        }
        self.version = version;
        self.resolved.get_mut().clear();
        self.fallback.take();
        self.svg_mgr.take();
        self.covered.get_mut().clear();
        self.collection = collection(&provider(&self.faces, &self.bundled), self.installed.as_ref());
        true
    }

    pub(crate) fn variable_face_weight(&self, families: &[Arc<str>]) -> Option<Weight> {
        let first = families.first()?;
        self.weight_axis.iter().find(|(name, _)| name == first).map(|(_, weight)| *weight)
    }

    pub(crate) fn resolved(&self, requested: Option<&str>) -> Arc<Resolved> {
        let key = requested.unwrap_or("");
        let hit = self.resolved.borrow().get(key).cloned();
        if let Some(hit) = hit {
            return hit;
        }
        let resolved = Arc::new(self.resolve_list(key));
        self.resolved.borrow_mut().insert(key.to_owned(), resolved.clone());
        resolved
    }

    fn resolve_list(&self, text: &str) -> Resolved {
        let mut entries = Vec::new();
        for_each_font_family(text, |family| {
            entries.push(match family {
                FamilyName::Named(name) => match self.resolve(name) {
                    Some(found) => Entry::Found(found),
                    None => Entry::Missing(Arc::from(name)),
                },
                FamilyName::Monospace => Entry::Found(self.mono.clone()),
                FamilyName::Serif => Entry::Found(self.serif.clone()),
                _ => Entry::Found(self.inter.clone()),
            });
        });
        let resolves = |entry: &Entry| matches!(entry, Entry::Found(_));
        let mut families = Vec::new();
        let mut unknown = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            match entry {
                Entry::Found(family) => push_unique(&mut families, family),
                Entry::Missing(name) => {
                    if !entries[..index].iter().any(resolves) && !entries[index + 1..].iter().any(resolves) {
                        unknown.push(name.clone());
                    }
                }
            }
        }
        if families.is_empty() {
            push_unique(&mut families, &self.inter);
        }
        for family in self.registered.iter().chain([&self.inter]).chain(self.bundled.iter().map(|(family, _)| family)) {
            push_unique(&mut families, family);
        }
        Resolved { families, unknown }
    }

    fn resolve(&self, name: &str) -> Option<Arc<str>> {
        if let Some(family) = self.registered.iter().find(|family| family.eq_ignore_ascii_case(name)) {
            return Some(family.clone());
        }
        if let Some((family, _)) = self.bundled.iter().find(|(family, _)| family.eq_ignore_ascii_case(name)) {
            return Some(family.clone());
        }
        if name.eq_ignore_ascii_case(MONOSPACE_FONT_FAMILY) {
            return Some(self.mono.clone());
        }
        let face = self.installed.as_ref()?.match_family_style(name, FontStyle::normal())?;
        let family = face.family_name();
        // why: Skia's system manager answers an unknown name with a substitute family.
        if family.eq_ignore_ascii_case(name) { Some(Arc::from(family)) } else { None }
    }
}

pub(crate) const WGHT: FourByteTag = FourByteTag::new(u32::from_be_bytes(*b"wght"));

fn is_ignorable(c: char) -> bool {
    c.is_control() || is_invisible(c) || c == OBJECT_REPLACEMENT
}

const OBJECT_REPLACEMENT: char = '\u{FFFC}';

// why: Unicode's Default_Ignorable_Code_Point characters and line separators draw nothing, so fonts rarely have them.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{E0000}'..='\u{E0FFF}')
}

fn svg_font_families(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find("font-family") {
        rest = &rest[pos + "font-family".len()..];
        let trimmed = rest.trim_start();
        let value = if let Some(after_eq) = trimmed.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            let Some(quote) = after_eq.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                continue;
            };
            let after_quote = &after_eq[1..];
            let Some(end) = after_quote.find(quote) else {
                continue;
            };
            rest = &after_quote[end + 1..];
            &after_quote[..end]
        } else if let Some(after_colon) = trimmed.strip_prefix(':') {
            let end = after_colon.find([';', '"', '\'', '}', '<']).unwrap_or(after_colon.len());
            rest = &after_colon[end..];
            &after_colon[..end]
        } else {
            continue;
        };
        for_each_font_family(value, |family| {
            if let FamilyName::Named(name) = family
                && !out.iter().any(|known: &String| known.eq_ignore_ascii_case(name))
            {
                out.push(name.to_owned());
            }
        });
    }
    out
}

fn push_unique(families: &mut Vec<Arc<str>>, family: &Arc<str>) {
    if !families.contains(family) {
        families.push(family.clone());
    }
}

fn bundled_faces() -> Vec<(Arc<str>, Typeface)> {
    static FACES: std::sync::OnceLock<Vec<(Arc<str>, Typeface)>> = std::sync::OnceLock::new();
    FACES
        .get_or_init(|| {
            let manager = FontMgr::new();
            BUNDLED
                .into_iter()
                .map(|(family, bytes)| {
                    let face = manager.new_from_bytes(bytes, None).expect("bundled face is a valid font");
                    (Arc::from(family), face)
                })
                .collect()
        })
        .clone()
}

fn bundled_upright_face(family: &str, weight: u16) -> Option<Typeface> {
    let mut upright: Vec<(i32, Typeface)> = bundled_faces()
        .into_iter()
        .filter(|(name, face)| name.eq_ignore_ascii_case(family) && face.font_style().slant() == Slant::Upright)
        .map(|(_, face)| (*face.font_style().weight(), face))
        .collect();
    upright.sort_by_key(|(face_weight, _)| *face_weight);
    let lightest = upright.first()?.1.clone();
    Some(
        upright
            .into_iter()
            .rev()
            .find(|(face_weight, _)| *face_weight <= i32::from(weight))
            .map_or(lightest, |(_, face)| face),
    )
}

fn svg_provider_for(faces: &[(Arc<str>, Typeface)], bundled: &[(Arc<str>, Typeface)]) -> TypefaceFontProvider {
    let mut prov = provider(faces, bundled);
    for (alias, target) in [
        ("", DEFAULT_FONT_FAMILY),
        ("sans-serif", DEFAULT_FONT_FAMILY),
        ("monospace", MONOSPACE_FONT_FAMILY),
        ("serif", SERIF_FONT_FAMILY),
    ] {
        for (family, typeface) in bundled {
            if family.eq_ignore_ascii_case(target) {
                prov.register_typeface(typeface.clone(), Some(alias));
            }
        }
    }
    prov
}

fn provider(faces: &[(Arc<str>, Typeface)], bundled: &[(Arc<str>, Typeface)]) -> TypefaceFontProvider {
    let mut provider = TypefaceFontProvider::new();
    // why: Skia keeps the first face among equal matches, so registered faces must precede the bundled ones they replace.
    for (family, typeface) in faces.iter().chain(bundled) {
        provider.register_typeface(typeface.clone(), Some(&**family));
    }
    provider
}

fn collection(provider: &TypefaceFontProvider, installed: Option<&FontMgr>) -> FontCollection {
    let mut fonts = FontCollection::new();
    if let Some(installed) = installed {
        fonts.set_asset_font_manager(FontMgr::from(provider.clone()));
        fonts.set_default_font_manager(installed.clone(), Some(DEFAULT_FONT_FAMILY));
    } else {
        fonts.set_default_font_manager(FontMgr::from(provider.clone()), Some(DEFAULT_FONT_FAMILY));
    }
    // why: Skia's paragraph cache keys on the whole paragraph, and animated frames rarely repeat one.
    fonts.paragraph_cache_mut().turn_on(false);
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_faces_are_parsed_once_and_shared() {
        let ids = |faces: Vec<(Arc<str>, Typeface)>| faces.iter().map(|(_, face)| face.unique_id()).collect::<Vec<_>>();
        assert_eq!(ids(bundled_faces()), ids(bundled_faces()));
    }

    #[test]
    fn font_sets_synced_to_one_registry_share_its_registered_typeface() {
        let registry = FontRegistry::new(false);
        registry
            .register(include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf"))
            .expect("Custom is a font");
        let mut first = FontSet::new(false);
        let mut second = FontSet::new(false);
        first.sync(&registry, 1);
        second.sync(&registry, 1);
        assert_eq!(first.faces[0].1.unique_id(), second.faces[0].1.unique_id());
    }

    #[test]
    fn a_font_set_taken_back_to_an_earlier_version_keeps_its_system_fonts() {
        let registry = FontRegistry::new(true);
        registry
            .register(include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf"))
            .expect("Custom is a font");
        let mut set = FontSet::new(true);
        set.sync(&registry, 1);
        set.sync(&registry, 0);
        assert!(set.faces.is_empty());
        assert!(set.registered.is_empty());
        assert!(set.installed.is_some());
        set.sync(&registry, 1);
        assert_eq!(set.faces.len(), 1);
        assert!(set.installed.is_some());
    }

    #[test]
    fn latin_text_builds_no_fallback_collection() {
        use crate::text::{ParagraphSpec, paragraph_from_spec};
        use nsh_core::{AttributedText, ResolvedTextStyle};
        let registry = FontRegistry::new(false);
        let mut set = FontSet::new(false);
        set.sync(&registry, 0);
        let mut text = AttributedText::default();
        text.push("Café – naïve", ResolvedTextStyle::default());
        assert_eq!(set.uncovered_char("Café – naïve"), None);
        let _paragraph = paragraph_from_spec(&set, &ParagraphSpec::from_attributed(&text));
        assert!(set.fallback.get().is_none());
        assert!(set.system_fallback.get().is_none());
    }

    #[test]
    fn the_first_character_no_face_draws_is_named_and_joiners_are_not() {
        let registry = FontRegistry::new(false);
        let mut set = FontSet::new(false);
        set.sync(&registry, 0);
        assert_eq!(set.uncovered_char("ok 漢 😀"), Some('漢'));
        assert_eq!(set.uncovered_char("a\u{200D}\u{FE0F}\u{FFFC}é"), None);
        assert_eq!(set.uncovered_char("co\u{AD}operate\u{200E}\u{2028}\u{2060}"), None);
    }

    #[test]
    fn the_bundled_art_families_resolve_by_name_and_serif_takes_newsreader() {
        let set = FontSet::new(false);
        for (requested, family) in [
            ("Newsreader", "Newsreader"),
            ("serif", "Newsreader"),
            ("Oswald", "Oswald"),
            ("'Space Grotesk'", "Space Grotesk"),
            ("monospace", "JetBrains Mono"),
            ("sans-serif", "Inter"),
        ] {
            let resolved = set.resolved(Some(requested));
            assert_eq!(&*resolved.families[0], family, "{requested}");
            assert!(resolved.unknown.is_empty(), "{requested}");
        }
    }

    #[test]
    fn the_registry_draws_with_every_bundled_family() {
        let faces = bundled_faces();
        let families: Vec<&str> = faces.iter().map(|(family, _)| &**family).collect();
        for family in ["Inter", "Newsreader", "Oswald", "Space Grotesk"] {
            assert!(families.contains(&family), "{family}");
        }
        let registry = FontRegistry::new(false);
        assert!(registry.draws('⟨'), "Newsreader draws it and Inter does not");
        assert!(registry.draws('Ҟ'), "Oswald draws it and Inter does not");
        assert_eq!(FontSet::new(false).uncovered_char("⟨ Ҟ"), None);
    }

    #[test]
    fn system_fonts_never_need_the_fallback() {
        assert_eq!(FontSet::new(true).uncovered_char("漢"), None);
    }

    #[test]
    fn a_registered_font_that_draws_a_character_stops_its_fallback() {
        use crate::text::{ParagraphSpec, paragraph_from_spec};
        use nsh_core::{AttributedText, ResolvedTextStyle};
        let registry = FontRegistry::new(false);
        let mut set = FontSet::new(false);
        set.sync(&registry, 0);
        let mut text = AttributedText::default();
        text.push("漢", ResolvedTextStyle::default());
        let spec = ParagraphSpec::from_attributed(&text);
        let _paragraph = paragraph_from_spec(&set, &spec);
        assert!(set.fallback.get().is_some(), "Inter draws none of it, so the fallback is built");
        registry
            .register(include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf"))
            .expect("Custom is a font");
        set.sync(&registry, 1);
        assert_eq!(set.uncovered_char("漢"), None);
        let _paragraph = paragraph_from_spec(&set, &spec);
        assert!(set.fallback.get().is_none(), "Custom draws it, so no fallback is built");
    }
    fn width_of(set: &FontSet, family: &str, text: &str) -> f32 {
        use crate::text::{ParagraphSpec, paragraph_from_spec};
        use nsh_core::{AttributedText, FontFamily, ResolvedTextStyle};
        let mut attributed = AttributedText::default();
        attributed.push(text, ResolvedTextStyle { font_family: Some(FontFamily::new(family)), ..Default::default() });
        let mut paragraph = paragraph_from_spec(set, &ParagraphSpec::from_attributed(&attributed));
        paragraph.layout(10_000.0);
        paragraph.max_intrinsic_width()
    }

    #[test]
    fn monospace_resolves_to_the_bundled_jetbrains_mono_and_sans_serif_to_inter() {
        let set = FontSet::new(false);
        for generic in ["monospace", "ui-monospace", "'JetBrains Mono'"] {
            assert_eq!(&*set.resolved(Some(generic)).families[0], MONOSPACE_FONT_FAMILY, "{generic}");
        }
        assert_eq!(&*set.resolved(Some("sans-serif")).families[0], DEFAULT_FONT_FAMILY);
        assert_eq!(&*set.resolved(None).families[0], DEFAULT_FONT_FAMILY);
    }

    #[test]
    fn monospace_text_lays_out_with_equal_advances() {
        let set = FontSet::new(false);
        let (narrow, wide) = (width_of(&set, "monospace", "iiii"), width_of(&set, "monospace", "WWWW"));
        assert!(narrow > 0.0);
        assert_eq!(narrow, wide);
        assert!(width_of(&set, "Inter", "iiii") < width_of(&set, "Inter", "WWWW"));
    }

    #[test]
    fn jetbrains_mono_outlines_at_both_bundled_weights() {
        let registry = FontRegistry::new(false);
        let regular = registry.text_outline("m", MONOSPACE_FONT_FAMILY, 400, 10.0).expect("regular");
        let bold = registry.text_outline("m", MONOSPACE_FONT_FAMILY, 700, 10.0).expect("bold");
        assert_eq!(regular.advance, bold.advance);
        assert_ne!(regular.contours, bold.contours);
    }
}
