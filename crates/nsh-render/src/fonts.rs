//! The bundled Inter faces and the one FontCollection configuration text layout and painting share.
//!
//! System fonts are off: the collection's only manager is a TypefaceFontProvider holding the faces
//! compiled into this crate, so measurement and painting cannot depend on the host.

use skia_safe::{
    FontMgr,
    textlayout::{FontCollection, TypefaceFontProvider},
};

/// The family every bundled face is registered under, and the default family.
pub const DEFAULT_FONT_FAMILY: &str = "Inter";

const INTER_REGULAR: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../fonts/Inter-Bold.ttf");

pub(crate) fn new_provider() -> TypefaceFontProvider {
    let manager = FontMgr::new();
    let mut provider = TypefaceFontProvider::new();
    for bytes in [INTER_REGULAR, INTER_SEMIBOLD, INTER_BOLD] {
        let typeface = manager.new_from_bytes(bytes, None).expect("bundled Inter face is a valid font");
        provider.register_typeface(typeface, Some(DEFAULT_FONT_FAMILY));
    }
    provider
}

pub(crate) fn collection(provider: &TypefaceFontProvider) -> FontCollection {
    let mut fonts = FontCollection::new();
    fonts.set_default_font_manager(FontMgr::from(provider.clone()), Some(DEFAULT_FONT_FAMILY));
    // Paragraphs are unique per animated frame; Skia's cache would only thrash. We cache by hash.
    fonts.paragraph_cache_mut().turn_on(false);
    fonts
}
