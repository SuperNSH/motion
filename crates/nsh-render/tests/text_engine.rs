use nsh_core::{
    AttributedText, ResolvedTextStyle, TextAlign, TextEngine, TextSpan,
    geometry::{Points, Size, px},
};
use nsh_render::{SkiaTextEngine, SkiaTextLayout};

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
