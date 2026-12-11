//! The fonts text is laid out and painted with: the bundled Inter faces, the registered fonts, and the
//! order a font list falls back through them. The engine registers into one shared `FontRegistry`.

use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use nsh_core::{FamilyName, for_each_font_family};
use skia_safe::{
    Data, Font, FontMgr, FontStyle, FourByteTag, Path, PathVerb, Point, Typeface, Unichar,
    font_style::Weight,
    textlayout::{FontCollection, TypefaceFontProvider},
};

/// The family every bundled face is registered under, and the default family.
pub const DEFAULT_FONT_FAMILY: &str = "Inter";

const INTER_REGULAR: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../fonts/Inter-Bold.ttf");

/// One registered font file: the family its name table gives, its bytes (for the duplicate check), and the
/// typeface parsed from them, which every painter shares.
#[derive(Clone)]
pub(crate) struct RegisteredFont {
    pub(crate) family: Arc<str>,
    pub(crate) data: Data,
    pub(crate) typeface: Typeface,
}

/// The fonts an app registers, shared by the engine (the only writer) and every painter.
///
/// Append-only: version `n` is the first `n` fonts, so a painter paints the prefix a display list names.
pub struct FontRegistry {
    system_fonts: bool,
    fonts: Mutex<Vec<RegisteredFont>>,
}

impl FontRegistry {
    /// An empty registry. With `system_fonts`, installed system families follow the registered and
    /// bundled ones; renders then depend on the machine they run on.
    pub fn new(system_fonts: bool) -> Self {
        Self { system_fonts, fonts: Mutex::new(Vec::new()) }
    }

    /// Whether the system's installed fonts are a fallback.
    pub fn system_fonts(&self) -> bool {
        self.system_fonts
    }

    pub fn draws(&self, c: char) -> bool {
        is_ignorable(c)
            || self.system_fonts
            || self.lock().iter().any(|font| font.typeface.unichar_to_glyph(c as Unichar) != 0)
            || bundled_faces().iter().any(|face| face.unichar_to_glyph(c as Unichar) != 0)
    }

    /// How many fonts are registered: the version a display list is built with.
    pub fn version(&self) -> u32 {
        self.lock().len() as u32
    }

    /// Registers the TrueType or OpenType file `data` under the family its name table gives. Bytes
    /// already registered change nothing; bytes that are no font are an error.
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

    /// The fonts from index `from` up to `to`; `to` must not exceed the version.
    pub(crate) fn range(&self, from: usize, to: usize) -> Vec<RegisteredFont> {
        self.lock()[from..to].to_vec()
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
        if family.eq_ignore_ascii_case(DEFAULT_FONT_FAMILY) {
            let face = match weight {
                0..600 => 0,
                600..700 => 1,
                _ => 2,
            };
            return Ok(bundled_faces().swap_remove(face));
        }
        Err(format!("no font named {family}: register it, or use {DEFAULT_FONT_FAMILY}"))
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

/// What a `fontFamily` value resolves to.
pub(crate) struct Resolved {
    /// The families a run draws with, in order, without repeats.
    pub(crate) families: Vec<Arc<str>>,
    /// Named entries to warn about: none of the list resolved, or none before or after them did.
    pub(crate) unknown: Vec<Arc<str>>,
}

enum Entry {
    Found(Arc<str>),
    Missing(Arc<str>),
}

/// One thread's FontCollection: the bundled faces plus the first `version` registered fonts.
pub(crate) struct FontSet {
    collection: FontCollection,
    version: u32,
    /// Registered family names in registration order, each spelled as first registered.
    registered: Vec<Arc<str>>,
    /// The registered faces with the family each registers under, in registration order.
    faces: Vec<(Arc<str>, Typeface)>,
    /// The bundled Inter faces, parsed once.
    bundled: Vec<Typeface>,
    /// The registered families whose face has a `wght` axis, with the face's own weight.
    weight_axis: Vec<(Arc<str>, Weight)>,
    /// The system's font manager, when system fonts are on.
    installed: Option<FontMgr>,
    inter: Arc<str>,
    /// Resolved font lists by their text; cleared when the fonts change.
    resolved: RefCell<HashMap<String, Arc<Resolved>>>,
    // why: Skia's FontMgr is neither Send nor Sync, so each FontSet makes its own system manager.
    system_fallback: OnceCell<FontMgr>,
    fallback: OnceCell<FontCollection>,
    covered: RefCell<HashMap<char, bool>>,
}

impl FontSet {
    /// The bundled faces, and the system's installed families when `system` is set.
    pub(crate) fn new(system: bool) -> Self {
        Self::with_installed(system.then(FontMgr::new))
    }

    /// The bundled faces, with the system font manager that answers the families they lack, if any.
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
            resolved: RefCell::new(HashMap::new()),
            system_fallback: OnceCell::new(),
            fallback: OnceCell::new(),
            covered: RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn collection(&self) -> &FontCollection {
        &self.collection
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
        let covers = self
            .faces
            .iter()
            .map(|(_, face)| face)
            .chain(&self.bundled)
            .any(|face| face.unichar_to_glyph(c as Unichar) != 0);
        self.covered.borrow_mut().insert(c, covers);
        covers
    }

    /// Brings the set to the registry's first `version` fonts. True when that changed it.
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
        self.covered.get_mut().clear();
        self.collection = collection(&provider(&self.faces, &self.bundled), self.installed.as_ref());
        true
    }

    /// The face's own weight when the first of `families`, the one a run draws with, is a registered variable font.
    pub(crate) fn variable_face_weight(&self, families: &[Arc<str>]) -> Option<Weight> {
        let first = families.first()?;
        self.weight_axis.iter().find(|(name, _)| name == first).map(|(_, weight)| *weight)
    }

    /// The families and warnings of the font list `requested`, computed once per list text.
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

    /// The list's resolved entries in order, then Inter's fallbacks: the registered families, then Inter.
    fn resolve_list(&self, text: &str) -> Resolved {
        let mut entries = Vec::new();
        for_each_font_family(text, |family| {
            entries.push(match family {
                FamilyName::Named(name) => match self.resolve(name) {
                    Some(found) => Entry::Found(found),
                    None => Entry::Missing(Arc::from(name)),
                },
                // The generic families stand for Inter, in the place they hold in the list.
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
            // Nothing resolved: the text is Inter, and the registered fonts fill in its missing characters.
            push_unique(&mut families, &self.inter);
        }
        for family in self.registered.iter().chain([&self.inter]) {
            push_unique(&mut families, family);
        }
        Resolved { families, unknown }
    }

    /// The registered family a name spells, or Inter, or an installed system family when system
    /// fonts are on. `None` when the name is none of these.
    fn resolve(&self, name: &str) -> Option<Arc<str>> {
        if let Some(family) = self.registered.iter().find(|family| family.eq_ignore_ascii_case(name)) {
            return Some(family.clone());
        }
        if name.eq_ignore_ascii_case(DEFAULT_FONT_FAMILY) {
            return Some(self.inter.clone());
        }
        let face = self.installed.as_ref()?.match_family_style(name, FontStyle::normal())?;
        let family = face.family_name();
        // The system may answer an unknown name with a substitute; only its own family counts.
        if family.eq_ignore_ascii_case(name) { Some(Arc::from(family)) } else { None }
    }
}

/// The OpenType weight axis tag.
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

fn push_unique(families: &mut Vec<Arc<str>>, family: &Arc<str>) {
    if !families.contains(family) {
        families.push(family.clone());
    }
}

/// The bundled faces, parsed once per process: making the font manager that parses them is slow.
/// Typefaces are thread-safe, so every painter shares these.
fn bundled_faces() -> Vec<Typeface> {
    static FACES: std::sync::OnceLock<Vec<Typeface>> = std::sync::OnceLock::new();
    FACES
        .get_or_init(|| {
            let manager = FontMgr::new();
            [INTER_REGULAR, INTER_SEMIBOLD, INTER_BOLD]
                .into_iter()
                .map(|bytes| manager.new_from_bytes(bytes, None).expect("bundled Inter face is a valid font"))
                .collect()
        })
        .clone()
}

/// Skia keeps the first face among equal matches, so registered faces come first: they replace bundled
/// faces of the same weight and slant, and the first registered face wins among themselves.
fn provider(faces: &[(Arc<str>, Typeface)], bundled: &[Typeface]) -> TypefaceFontProvider {
    let mut provider = TypefaceFontProvider::new();
    for (family, typeface) in faces {
        provider.register_typeface(typeface.clone(), Some(&**family));
    }
    for typeface in bundled {
        provider.register_typeface(typeface.clone(), Some(DEFAULT_FONT_FAMILY));
    }
    provider
}

fn collection(provider: &TypefaceFontProvider, installed: Option<&FontMgr>) -> FontCollection {
    let mut fonts = FontCollection::new();
    if let Some(installed) = installed {
        // Registered and bundled families are matched first; the system manager answers the names they
        // lack and the characters no family of a run has.
        fonts.set_asset_font_manager(FontMgr::from(provider.clone()));
        fonts.set_default_font_manager(installed.clone(), Some(DEFAULT_FONT_FAMILY));
    } else {
        fonts.set_default_font_manager(FontMgr::from(provider.clone()), Some(DEFAULT_FONT_FAMILY));
    }
    // Paragraphs are unique per animated frame; Skia's cache would only thrash. We cache by hash.
    fonts.paragraph_cache_mut().turn_on(false);
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_faces_are_parsed_once_and_shared() {
        let ids = |faces: Vec<Typeface>| faces.iter().map(Typeface::unique_id).collect::<Vec<_>>();
        assert_eq!(ids(bundled_faces()), ids(bundled_faces()));
    }

    #[test]
    fn font_sets_synced_to_one_registry_share_its_registered_typeface() {
        let registry = FontRegistry::new(false);
        registry
            .register(include_bytes!("../../nsh-motion/tests/fixtures/fonts/Custom.ttf"))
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
            .register(include_bytes!("../../nsh-motion/tests/fixtures/fonts/Custom.ttf"))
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
            .register(include_bytes!("../../nsh-motion/tests/fixtures/fonts/Custom.ttf"))
            .expect("Custom is a font");
        set.sync(&registry, 1);
        assert_eq!(set.uncovered_char("漢"), None);
        let _paragraph = paragraph_from_spec(&set, &spec);
        assert!(set.fallback.get().is_none(), "Custom draws it, so no fallback is built");
    }
}
