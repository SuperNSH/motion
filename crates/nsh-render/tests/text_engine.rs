use std::sync::Arc;

use nsh_core::{
    AttributedText, FontFamily, ResolvedTextStyle, TextAlign, TextEngine, TextSpan,
    geometry::{Points, Size, px},
};
use nsh_render::{FontRegistry, SkiaTextEngine, SkiaTextLayout};

fn utf16_len(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

fn text(content: &str, font_size: f32) -> AttributedText {
    let style = ResolvedTextStyle { font_size: px(font_size), ..Default::default() };
    AttributedText {
        text: content.to_owned(),
        spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
        ..Default::default()
    }
}

fn measure(engine: &SkiaTextEngine, content: &str, font_size: f32, width: Option<f32>) -> Size<Points> {
    let prepared = engine.prepare(&text(content, font_size));
    engine.measure(&prepared, width.map(px))
}

#[test]
fn measure_grows_with_text_length() {
    let engine = SkiaTextEngine::new();
    let short = measure(&engine, "iiii", 20.0, None);
    let long = measure(&engine, "iiiiiiiiiiiiiiii", 20.0, None);
    assert!(long.width.0 > short.width.0, "short {} long {}", short.width.0, long.width.0);
    assert_eq!(short.height, long.height);
}

#[test]
fn wrapping_at_max_width_produces_more_lines() {
    let engine = SkiaTextEngine::new();
    let content = "the quick brown fox jumps over the lazy dog";
    let natural = measure(&engine, content, 20.0, None);
    let wrapped = measure(&engine, content, 20.0, Some(120.0));
    assert!(wrapped.width.0 <= 120.0);
    assert!(wrapped.height.0 > natural.height.0);

    let prepared = engine.prepare(&text(content, 20.0));
    let layout = engine.layout(&prepared, Size::new(px(120.0), px(400.0)));
    let layout = layout.downcast::<SkiaTextLayout>().expect("our layout");
    assert!(layout.lines().len() > 1, "lines: {}", layout.lines().len());
    assert!(layout.baseline() > 0.0);
    assert!(layout.text_height() >= wrapped.height.0 - 0.001);
}

#[test]
fn two_engines_on_two_threads_measure_and_lay_out_identically() {
    fn run() -> u64 {
        let engine = SkiaTextEngine::new();
        let content = "Deterministic text layout across engine instances, 0123456789.";
        let prepared = engine.prepare(&text(content, 23.0));
        let measured = engine.measure(&prepared, Some(px(180.0)));
        let layout = engine.layout(&prepared, Size::new(px(180.0), px(200.0)));
        let layout = layout.downcast::<SkiaTextLayout>().expect("our layout");
        let mut hash = measured.width.0.to_bits() as u64 ^ (measured.height.0.to_bits() as u64) << 32;
        for line in layout.lines() {
            hash = hash.rotate_left(7) ^ ((line.x.0.to_bits() as u64) << 32 | u64::from(line.y.0.to_bits()));
            hash = hash.rotate_left(7) ^ ((line.width.0.to_bits() as u64) << 32 | u64::from(line.height.0.to_bits()));
        }
        hash ^ u64::from(layout.text_height().to_bits())
    }
    let first = std::thread::spawn(run).join().unwrap();
    let second = std::thread::spawn(run).join().unwrap();
    assert_eq!(first, second);
}

#[test]
fn two_engines_on_two_threads_measure_fallback_text_identically() {
    fn run() -> u32 {
        let engine = SkiaTextEngine::new();
        let prepared = engine.prepare(&text("汉字 mixed with Latin, 😀", 23.0));
        engine.measure(&prepared, Some(px(180.0))).width.0.to_bits()
    }
    let first = std::thread::spawn(run).join().unwrap();
    let second = std::thread::spawn(run).join().unwrap();
    assert_eq!(first, second);
}

#[test]
fn layout_payload_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SkiaTextLayout>();
}

#[test]
fn nowrap_lines_report_box_relative_x() {
    let engine = SkiaTextEngine::new();
    for align in [TextAlign::Center, TextAlign::Right] {
        let mut styled = text("CENTER", 24.0);
        styled.no_wrap = true;
        styled.align = align;
        let prepared = engine.prepare(&styled);
        let layout = engine.layout(&prepared, Size::new(px(300.0), px(60.0)));
        let layout = layout.downcast::<SkiaTextLayout>().expect("our layout");
        let line = &layout.lines()[0];
        assert!(line.x.0.abs() < 0.5, "{align:?} line x {}", line.x.0);
    }
    let mut styled = text("CENTER", 24.0);
    styled.no_wrap = true;
    styled.align = TextAlign::Auto;
    styled.rtl = true;
    let prepared = engine.prepare(&styled);
    let layout = engine.layout(&prepared, Size::new(px(300.0), px(60.0)));
    let layout = layout.downcast::<SkiaTextLayout>().expect("our layout");
    assert!(layout.lines()[0].x.0.abs() < 0.5, "rtl line x {}", layout.lines()[0].x.0);
}

#[test]
fn paragraph_strut_keeps_the_root_line_height() {
    let root = ResolvedTextStyle { font_size: px(20.0), line_height: px(40.0), ..Default::default() };
    let nested = ResolvedTextStyle { font_size: px(10.0), line_height: px(10.0), ..Default::default() };
    let styled = AttributedText {
        text: "ab\ncd".to_owned(),
        spans: vec![TextSpan { start: 0, end: 3, style: root }, TextSpan { start: 3, end: 5, style: nested }],
        paragraph_strut: Some(root),
        ..Default::default()
    };
    let engine = SkiaTextEngine::new();
    let prepared = engine.prepare(&styled);
    let layout = engine.layout(&prepared, Size::new(px(300.0), px(200.0)));
    let layout = layout.downcast::<SkiaTextLayout>().expect("our layout");
    assert_eq!(layout.lines().len(), 2);
    assert!((layout.text_height() - 80.0).abs() < 0.5, "strut height {}", layout.text_height());
    let second = &layout.lines()[1];
    let second_baseline = second.y.0 + second.ascender.0;
    let baseline_gap = second_baseline - layout.baseline();
    assert!((baseline_gap - 40.0).abs() < 0.5, "second line baseline is 40 pt down ({baseline_gap})");
}

const CUSTOM_FONT: &[u8] = include_bytes!("../../supermotion/tests/fixtures/fonts/Custom.ttf");

fn styled(content: &str, family: Option<&str>, weight: u16) -> AttributedText {
    let style = ResolvedTextStyle {
        font_size: px(20.0),
        font_weight: weight,
        font_family: family.map(FontFamily::new),
        ..Default::default()
    };
    AttributedText {
        text: content.to_owned(),
        spans: vec![TextSpan { start: 0, end: utf16_len(content), style }],
        ..Default::default()
    }
}

fn width_of(engine: &SkiaTextEngine, text: &AttributedText) -> f32 {
    let prepared = engine.prepare(text);
    engine.measure(&prepared, None).width.0
}

#[test]
fn a_registered_family_measures_with_the_faces_it_names() {
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(CUSTOM_FONT).expect("a font");
    let engine = SkiaTextEngine::with_fonts(registry);
    let custom = width_of(&engine, &styled("Hello, motion", Some("Custom"), 400));
    let bold = width_of(&engine, &styled("Hello, motion", Some("Inter"), 700));
    let regular = width_of(&engine, &styled("Hello, motion", Some("Inter"), 400));
    assert_eq!(custom, bold, "Custom is Inter Bold");
    assert_ne!(custom, regular, "Custom is not the bundled regular");
}

#[test]
fn a_registration_is_visible_to_every_engine_on_its_registry() {
    let registry = Arc::new(FontRegistry::new(false));
    let writer = SkiaTextEngine::with_fonts(registry.clone());
    let reader = SkiaTextEngine::with_fonts(registry);
    writer.register_font(CUSTOM_FONT).expect("the font registers");
    let custom = width_of(&reader, &styled("Hello, motion", Some("Custom"), 400));
    assert_eq!(custom, width_of(&writer, &styled("Hello, motion", Some("Inter"), 700)));
}

#[test]
fn bad_bytes_are_refused_and_register_nothing() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    let error = engine.register_font(b"not a font").expect_err("not a font");
    assert!(error.contains("TrueType or OpenType"), "{error}");
    assert_eq!(registry.version(), 0);
}

#[test]
fn registering_the_same_bytes_twice_is_harmless() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry.clone());
    engine.register_font(CUSTOM_FONT).expect("first registration");
    engine.register_font(CUSTOM_FONT).expect("second registration");
    assert_eq!(registry.version(), 1);
}

#[test]
fn family_names_match_case_insensitively() {
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(CUSTOM_FONT).expect("a font");
    let engine = SkiaTextEngine::with_fonts(registry);
    let spelled = width_of(&engine, &styled("Hello, motion", Some("Custom"), 400));
    for name in ["custom", "CUSTOM"] {
        assert_eq!(width_of(&engine, &styled("Hello, motion", Some(name), 400)), spelled, "{name}");
    }
}

#[test]
fn an_unknown_or_generic_family_measures_as_inter() {
    let engine = SkiaTextEngine::new();
    let inter = width_of(&engine, &styled("Hello, motion", Some("Inter"), 400));
    assert_eq!(width_of(&engine, &styled("Hello, motion", Some("Nope"), 400)), inter);
    assert_eq!(width_of(&engine, &styled("Hello, motion", None, 400)), inter);
    for generic in ["sans-serif", "system-ui"] {
        assert_eq!(width_of(&engine, &styled("Hello, motion", Some(generic), 400)), inter, "{generic}");
    }
}

#[test]
fn monospace_measures_as_the_bundled_jetbrains_mono() {
    let engine = SkiaTextEngine::new();
    let mono = width_of(&engine, &styled("Hello, motion", Some("JetBrains Mono"), 400));
    assert_eq!(width_of(&engine, &styled("Hello, motion", Some("monospace"), 400)), mono);
    assert_ne!(mono, width_of(&engine, &styled("Hello, motion", Some("Inter"), 400)));
}

#[test]
fn the_bundled_art_families_measure_as_themselves_without_system_fonts() {
    let engine = SkiaTextEngine::new();
    let width = |family: &str, weight: u16| width_of(&engine, &styled("Hello, motion", Some(family), weight));
    let inter = width("Inter", 400);
    let newsreader = width("Newsreader", 400);
    assert_ne!(newsreader, inter);
    assert_eq!(width("serif", 400), newsreader);
    assert_eq!(width("ui-serif", 400), newsreader);
    assert_ne!(width("Newsreader", 600), newsreader);
    assert_ne!(width("Oswald", 700), width("Inter", 700));
    assert_ne!(width("Space Grotesk", 500), inter);
    assert_ne!(width("Space Grotesk", 700), width("Space Grotesk", 500));
    assert_eq!(width("space grotesk", 500), width("Space Grotesk", 500));
}

#[test]
fn the_bundled_art_families_outline_without_registration() {
    let registry = FontRegistry::new(false);
    for (family, weight) in [("Newsreader", 400), ("Newsreader", 600), ("Oswald", 700), ("Space Grotesk", 500)] {
        let outline = registry.text_outline("Mo", family, weight, 100.0).expect(family);
        assert!(!outline.contours.is_empty(), "{family}");
    }
    let regular = registry.text_outline("Mo", "Newsreader", 400, 100.0).unwrap();
    assert_ne!(registry.text_outline("Mo", "Newsreader", 600, 100.0).unwrap(), regular);
}

#[test]
fn bundled_weights_take_the_nearest_face() {
    let engine = SkiaTextEngine::new();
    let width = |weight: u16| width_of(&engine, &styled("Hello, motion", Some("Inter"), weight));
    assert_eq!(width(800), width(700), "800 takes Bold: no face is heavier");
    let (medium, regular, semibold) = (width(500), width(400), width(600));
    assert!(medium == regular || medium == semibold, "500 takes Regular or SemiBold");
}

fn custom_engine() -> SkiaTextEngine {
    let registry = Arc::new(FontRegistry::new(false));
    registry.register(CUSTOM_FONT).expect("a font");
    SkiaTextEngine::with_fonts(registry)
}

#[test]
fn a_font_list_draws_with_the_first_entry_that_resolves() {
    let engine = custom_engine();
    let m = |family: &str| width_of(&engine, &styled("M", Some(family), 400));
    let custom = m("Custom");
    assert_eq!(m("Custom, sans-serif"), custom);
    assert_eq!(m("Nope, Custom"), custom);
    assert_eq!(m("'Nope, Inc', Custom"), custom);
}

#[test]
fn a_generic_entry_before_a_registered_family_draws_inter() {
    let engine = custom_engine();
    let m = |family: &str| width_of(&engine, &styled("M", Some(family), 400));
    let inter = width_of(&SkiaTextEngine::new(), &styled("M", Some("Inter"), 400));
    assert_eq!(m("sans-serif, Custom"), inter);
    assert_ne!(inter, m("Custom"), "the two differ, so the list's order is what is measured");
}

fn inter_bold_as_regular() -> Vec<u8> {
    let mut bytes = include_bytes!("../fonts/Inter-Bold.ttf").to_vec();
    let tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let offset_of = |bytes: &[u8], tag: &[u8; 4]| -> usize {
        (0..tables)
            .map(|index| 12 + index * 16)
            .find(|&record| &bytes[record..record + 4] == tag)
            .map(|record| u32::from_be_bytes(bytes[record + 8..record + 12].try_into().expect("four bytes")) as usize)
            .expect("the table is present")
    };
    // why: OpenType puts usWeightClass at byte 4 of OS/2 and fsSelection at byte 62, with REGULAR in bit 6.
    let os2 = offset_of(&bytes, b"OS/2");
    bytes[os2 + 4..os2 + 6].copy_from_slice(&400u16.to_be_bytes());
    let selection = u16::from_be_bytes([bytes[os2 + 62], bytes[os2 + 63]]) & !(1 << 5) | (1 << 6);
    bytes[os2 + 62..os2 + 64].copy_from_slice(&selection.to_be_bytes());
    // why: OpenType puts head.macStyle at byte 44 of the head table, with bold in bit 0.
    let head = offset_of(&bytes, b"head");
    let style = u16::from_be_bytes([bytes[head + 44], bytes[head + 45]]) & !1;
    bytes[head + 44..head + 46].copy_from_slice(&style.to_be_bytes());
    bytes
}

#[test]
#[cfg_attr(windows, ignore = "DirectWrite measures an edited weight class differently from the face it was made from")]
fn a_registered_face_replaces_the_bundled_face_of_its_weight() {
    let registry = Arc::new(FontRegistry::new(false));
    let engine = SkiaTextEngine::with_fonts(registry);
    let text = |weight: u16| width_of(&engine, &styled("Hello, motion", Some("Inter"), weight));
    let (bundled_regular, bundled_semibold, bundled_bold) = (text(400), text(600), text(700));
    engine.register_font(&inter_bold_as_regular()).expect("the face registers");
    assert_eq!(text(400), bundled_bold, "the registered face is Bold's outlines at weight 400");
    assert_ne!(bundled_regular, bundled_bold);
    assert_eq!(text(600), bundled_semibold, "a weight the registered face does not match keeps its bundled face");
}

#[test]
fn an_inline_attachment_takes_its_width_and_stands_on_the_baseline_between_the_letters() {
    let engine = SkiaTextEngine::new();
    let style = ResolvedTextStyle { font_size: px(20.0), ..Default::default() };
    let mut boxed = AttributedText::default();
    boxed.push("ab", style);
    boxed.push_attachment(Size::new(px(40.0), px(20.0)), style);
    boxed.push("cd", style);
    let mut plain = AttributedText::default();
    plain.push("abcd", style);
    let mut ab = AttributedText::default();
    ab.push("ab", style);
    let prepared = engine.prepare(&boxed);
    let size = engine.measure(&prepared, None);
    assert!((size.width.0 - (width_of(&engine, &plain) + 40.0)).abs() < 0.5, "the box is 40 wide in the line");
    let layout = engine.layout(&prepared, size);
    let placed = engine.attachments(&layout);
    assert_eq!(placed.len(), 1);
    let point = placed[0].expect("the box is on a line");
    assert!((point.x.0 - width_of(&engine, &ab)).abs() < 0.5, "the box starts where \"ab\" ends: {point:?}");
    let baseline = engine.first_baseline(&prepared, size.width).expect("a baseline");
    assert!((point.y.0 + 20.0 - baseline.0).abs() < 0.5, "the box stands on the baseline: {point:?}");
}

fn plain_style(size: f32) -> ResolvedTextStyle {
    ResolvedTextStyle { font_size: px(size), ..Default::default() }
}

#[test]
fn a_centred_no_wrap_attachment_moves_with_its_text() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let mut text = AttributedText { no_wrap: true, align: TextAlign::Center, ..Default::default() };
    text.push("ab", style);
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.push("cd", style);
    let mut ab = AttributedText::default();
    ab.push("ab", style);
    let prepared = engine.prepare(&text);
    let natural = engine.measure(&prepared, None).width.0;
    let layout = engine.layout(&prepared, Size::new(px(300.0), px(30.0)));
    let x = engine.attachments(&layout)[0].expect("the box is placed").x.0;
    let expected = (300.0 - natural) / 2.0 + width_of(&engine, &ab);
    assert!((x - expected).abs() < 0.5, "the box is at {x}, expected {expected}");
}

#[test]
fn a_zero_width_attachment_does_not_move_the_ones_after_it() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let mut text = AttributedText::default();
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.push_attachment(Size::new(px(0.0), px(10.0)), style);
    text.push_attachment(Size::new(px(20.0), px(10.0)), style);
    let prepared = engine.prepare(&text);
    let size = engine.measure(&prepared, None);
    let placed = engine.attachments(&engine.layout(&prepared, size));
    assert_eq!(placed.len(), 3);
    let first = placed[0].expect("the first box is placed");
    let last = placed[2].expect("the last box is placed");
    assert!(first.x.0.abs() < 0.5, "the first box starts the line: {first:?}");
    assert!((last.x.0 - 10.0).abs() < 0.5, "the zero-width box adds nothing: {last:?}");
}

#[test]
fn an_attachment_past_the_last_visible_line_has_no_box() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let mut text = AttributedText::default();
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.push("aaaa bbbb cccc dddd ", style);
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.max_lines = 1;
    text.ellipsize = nsh_core::EllipsizeMode::Tail;
    let prepared = engine.prepare(&text);
    let placed = engine.attachments(&engine.layout(&prepared, Size::new(px(90.0), px(60.0))));
    assert!(placed[0].is_some(), "the leading box is on the visible line");
    assert!(placed[1].is_none(), "the box past the one visible line is cut off");
}

#[test]
fn an_attachment_on_a_wrapped_line_sits_below_the_first_line() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let build = |wrapped: bool| {
        let mut text = AttributedText::default();
        text.push("aaaa bbbb cccc ", style);
        text.push_attachment(Size::new(px(10.0), px(10.0)), style);
        let prepared = engine.prepare(&text);
        let width = if wrapped { 90.0 } else { 1000.0 };
        let placed = engine.attachments(&engine.layout(&prepared, Size::new(px(width), px(200.0))));
        placed[0].expect("the box is placed")
    };
    let single = build(false);
    let wrapped = build(true);
    assert!(wrapped.y.0 > single.y.0 + 10.0, "wrapped box at {wrapped:?}, single line at {single:?}");
}

#[test]
fn a_box_after_a_zero_size_box_keeps_its_index_when_the_last_one_is_cut_off() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let mut text = AttributedText::default();
    text.push_attachment(Size::new(px(0.0), px(0.0)), style);
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.push("aaaa bbbb cccc dddd ", style);
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.max_lines = 1;
    text.ellipsize = nsh_core::EllipsizeMode::Tail;
    let prepared = engine.prepare(&text);
    let placed = engine.attachments(&engine.layout(&prepared, Size::new(px(90.0), px(60.0))));
    assert_eq!(placed.len(), 3);
    assert!(placed[1].is_some(), "the box after the zero-size one is on the visible line");
    assert!(placed[2].is_none(), "the last box is cut off");
}

#[test]
fn an_attachment_in_right_to_left_text_sits_after_the_first_run_on_screen() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let mut text = AttributedText { rtl: true, ..Default::default() };
    text.push("ii", style);
    text.push_attachment(Size::new(px(10.0), px(10.0)), style);
    text.push("ii", style);
    let mut ii = AttributedText::default();
    ii.push("ii", style);
    let prepared = engine.prepare(&text);
    let size = engine.measure(&prepared, None);
    let placed = engine.attachments(&engine.layout(&prepared, size));
    let x = placed[0].expect("the box is placed").x.0;
    let expected = width_of(&engine, &ii);
    assert!((x - expected).abs() < 0.5, "the box is at {x}, expected {expected}");
}

#[test]
fn a_centred_box_on_its_own_wrapped_line_is_centred_on_that_line() {
    let engine = SkiaTextEngine::new();
    let style = plain_style(20.0);
    let mut text = AttributedText { align: TextAlign::Center, ..Default::default() };
    text.push("iiii ", style);
    text.push_attachment(Size::new(px(50.0), px(10.0)), style);
    let prepared = engine.prepare(&text);
    let placed = engine.attachments(&engine.layout(&prepared, Size::new(px(60.0), px(200.0))));
    let x = placed[0].expect("the box is placed").x.0;
    assert!((x - 5.0).abs() < 1.0, "the 50-wide box is centred in 60 points: at {x}");
}

#[test]
fn text_laid_out_at_its_measured_width_keeps_the_lines_it_was_measured_with() {
    let engine = SkiaTextEngine::new();
    for size in [11.0, 13.0, 16.5, 20.0, 33.0] {
        for words in ["aaaa bbbb", "Headless video.", "one two three four", "ii ii"] {
            let mut text = AttributedText::default();
            text.push(words, plain_style(size));
            let prepared = engine.prepare(&text);
            let measured = engine.measure(&prepared, None);
            let lines = engine.lines(&engine.layout(&prepared, measured));
            assert_eq!(lines.len(), 1, "{words:?} at {size} is {measured:?} wide");
        }
    }
}
