use std::ops::Range;
use std::sync::Arc;

use nsh_core::TextAlign;
use nsh_render::{FontRegistry, ShapedBox, TextShape, TextShaper};
use serde_json::{Value, json};

use super::Kit;

const FIT_STEPS: u32 = 20;

pub(super) fn run(name: &str, args: &Value, kit: &Kit) -> Option<Result<Value, String>> {
    match name {
        "measure-text" => Some(measure(args, kit)),
        "text-units" => Some(units(args, kit)),
        "fit-text" => Some(fit(args, kit)),
        "text-fit" => Some(text_fit(args, kit)),
        _ => None,
    }
}

fn registry<'a>(kit: &'a Kit, call: &str) -> Result<&'a FontRegistry, String> {
    kit.fonts.get().map(Arc::as_ref).ok_or_else(|| format!("{call} needs the renderer's fonts, and this run has none"))
}

fn number(args: &Value, call: &str, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{call}: {key} must be a finite number, not {value}")),
    }
}

fn positive(args: &Value, call: &str, key: &str) -> Result<f64, String> {
    let value = number(args, call, key)?.ok_or_else(|| format!("{call}: {key} is required"))?;
    if value > 0.0 { Ok(value) } else { Err(format!("{call}: {key} must be above 0, not {value}")) }
}

fn font_size(args: &Value, call: &str) -> Result<f32, String> {
    positive(args, call, "fontSize").map(|size| size as f32)
}

fn shape_of(args: &Value, call: &str, font_size: f32) -> Result<TextShape, String> {
    let text = args["text"].as_str().ok_or_else(|| format!("{call}: text must be a string"))?;
    let weight = number(args, call, "fontWeight")?.unwrap_or(400.0);
    if !(1.0..=1000.0).contains(&weight) {
        return Err(format!("{call}: fontWeight must be from 1 to 1000, not {weight}"));
    }
    let italic = match args["fontStyle"].as_str() {
        None | Some("normal") => false,
        Some("italic") => true,
        Some(other) => return Err(format!("{call}: fontStyle must be \"normal\" or \"italic\", not \"{other}\"")),
    };
    let line_height = number(args, call, "lineHeight")?.unwrap_or(0.0);
    if line_height < 0.0 {
        return Err(format!("{call}: lineHeight must not be below 0, not {line_height}"));
    }
    let max_width = match number(args, call, "maxWidth")? {
        None => None,
        Some(width) if width > 0.0 => Some(width as f32),
        Some(width) => return Err(format!("{call}: maxWidth must be above 0, not {width}")),
    };
    let align = match args["align"].as_str() {
        None | Some("left") | Some("start") => TextAlign::Left,
        Some("center") => TextAlign::Center,
        Some("right") | Some("end") => TextAlign::Right,
        Some("justify") => TextAlign::Justify,
        Some(other) => return Err(format!("{call}: align must be left, center, right or justify, not \"{other}\"")),
    };
    Ok(TextShape {
        text: text.to_owned(),
        family: args["fontFamily"].as_str().map(str::to_owned),
        font_size,
        font_weight: weight as u16,
        italic,
        letter_spacing: number(args, call, "letterSpacing")?.unwrap_or(0.0) as f32,
        line_height: line_height as f32,
        align,
        max_width,
        max_lines: lines_of(args, call, "maxLines")?,
    })
}

fn lines_of(args: &Value, call: &str, key: &str) -> Result<u32, String> {
    match number(args, call, key)? {
        None => Ok(0),
        Some(count) if count >= 0.0 && count.fract() == 0.0 && count <= f64::from(u32::MAX) => Ok(count as u32),
        Some(count) => Err(format!("{call}: {key} must be a whole number from 0, not {count}")),
    }
}

fn measure(args: &Value, kit: &Kit) -> Result<Value, String> {
    const CALL: &str = "measure-text";
    let fonts = registry(kit, CALL)?;
    let shape = shape_of(args, CALL, font_size(args, CALL)?)?;
    let shaped = TextShaper::new(fonts).shape(&shape, &[]);
    let lines: Vec<Value> = shaped.lines.iter().map(|line| json!({ "text": line.text, "width": line.width })).collect();
    Ok(json!({
        "width": shaped.width,
        "height": shaped.height,
        "ascent": shaped.ascent,
        "descent": shaped.descent,
        "lines": lines,
    }))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Granularity {
    Char,
    Word,
    Line,
}

fn granularity(args: &Value, text: &str) -> Result<Granularity, String> {
    match args["by"].as_str().unwrap_or("char") {
        "char" if joins_across_letters(text) => Ok(Granularity::Word),
        "char" => Ok(Granularity::Char),
        "word" => Ok(Granularity::Word),
        "line" => Ok(Granularity::Line),
        other => Err(format!("text-units: by must be char, word or line, not \"{other}\"")),
    }
}

#[derive(Clone, Debug, Default)]
struct Unit {
    text: String,
    line: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn placed(boxes: &[ShapedBox], ranges: usize) -> Vec<Unit> {
    let mut units = Vec::with_capacity(ranges);
    let mut cells = boxes.iter().peekable();
    for range in 0..ranges {
        let before = units.len();
        while let Some(cell) = cells.next_if(|cell| cell.range == range) {
            units.push(Unit {
                text: cell.text.clone(),
                line: cell.line,
                x: cell.x,
                y: cell.y,
                width: cell.width,
                height: cell.height,
            });
        }
        if units.len() == before {
            let anchor = units.last().cloned().unwrap_or_default();
            units.push(Unit {
                text: String::new(),
                line: anchor.line,
                x: anchor.x + anchor.width,
                y: anchor.y,
                width: 0.0,
                height: anchor.height,
            });
        }
    }
    units
}

fn units(args: &Value, kit: &Kit) -> Result<Value, String> {
    const CALL: &str = "text-units";
    let fonts = registry(kit, CALL)?;
    let shape = shape_of(args, CALL, font_size(args, CALL)?)?;
    let by = granularity(args, &shape.text)?;
    let spans = match by {
        Granularity::Char => grapheme_ranges(&shape.text),
        Granularity::Word => word_ranges(&shape.text),
        Granularity::Line => Vec::new(),
    };
    let ranges = to_utf16(&shape.text, &spans);
    let shaped = TextShaper::new(fonts).shape(&shape, &ranges);
    let units: Vec<Value> = match by {
        Granularity::Line => shaped
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                json!({ "text": line.text, "line": index, "x": line.x, "y": line.y, "width": line.width, "height": line.height })
            })
            .collect(),
        Granularity::Char | Granularity::Word => placed(&shaped.boxes, ranges.len())
            .iter()
            .map(|unit| {
                json!({ "text": unit.text, "line": unit.line, "x": unit.x, "y": unit.y, "width": unit.width, "height": unit.height })
            })
            .collect(),
    };
    let by = match by {
        Granularity::Char => "char",
        Granularity::Word => "word",
        Granularity::Line => "line",
    };
    Ok(json!({
        "by": by,
        "width": shaped.width,
        "height": shaped.height,
        "ascent": shaped.ascent,
        "descent": shaped.descent,
        "units": units,
    }))
}

fn fit(args: &Value, kit: &Kit) -> Result<Value, String> {
    const CALL: &str = "fit-text";
    let fonts = registry(kit, CALL)?;
    let width = positive(args, CALL, "width")? as f32;
    let lines = lines_of(args, CALL, "lines")?;
    let smallest = positive(args, CALL, "minSize")? as f32;
    let largest = positive(args, CALL, "maxSize")? as f32;
    if largest < smallest {
        return Err(format!("{CALL}: maxSize {largest} is below minSize {smallest}"));
    }
    let shape = shape_of(args, CALL, smallest)?;
    let mut shaper = TextShaper::new(fonts);
    let mut fits = |size: f32| fits_at(&mut shaper, &shape, size, width, lines);
    if !fits(smallest) {
        return Ok(json!({ "fontSize": smallest }));
    }
    if fits(largest) {
        return Ok(json!({ "fontSize": largest }));
    }
    let (mut low, mut high) = (smallest, largest);
    for _ in 0..FIT_STEPS {
        let middle = (low + high) / 2.0;
        if fits(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Ok(json!({ "fontSize": (low * 100.0).floor() / 100.0 }))
}

fn fits_at(shaper: &mut TextShaper<'_>, shape: &TextShape, size: f32, width: f32, lines: u32) -> bool {
    let trial = TextShape { font_size: size, max_width: (lines > 1).then_some(width), max_lines: 0, ..shape.clone() };
    let shaped = shaper.shape(&trial, &[]);
    shaped.lines.len() <= lines.max(1) as usize && shaped.lines.iter().all(|line| line.width <= width)
}

fn text_fit(args: &Value, kit: &Kit) -> Result<Value, String> {
    const CALL: &str = "text-fit";
    let fonts = registry(kit, CALL)?;
    let width = positive(args, CALL, "width")? as f32;
    let suffix = args["suffix"].as_str().ok_or_else(|| format!("{CALL}: suffix must be a string"))?;
    let shape = shape_of(args, CALL, font_size(args, CALL)?)?;
    let (text, fitted, truncated) = fit_line(&mut TextShaper::new(fonts), &shape, width, suffix);
    Ok(json!({ "text": text, "width": fitted, "truncated": truncated }))
}

fn line_width(shaper: &mut TextShaper<'_>, shape: &TextShape, text: &str) -> f32 {
    let trial = TextShape { text: text.to_owned(), max_width: None, max_lines: 0, ..shape.clone() };
    shaper.shape(&trial, &[]).lines.iter().map(|line| line.width).fold(0.0, f32::max)
}

fn fit_line(shaper: &mut TextShaper<'_>, shape: &TextShape, width: f32, suffix: &str) -> (String, f32, bool) {
    let full = line_width(shaper, shape, &shape.text);
    if full <= width {
        return (shape.text.clone(), full, false);
    }
    let clusters = grapheme_ranges(&shape.text);
    let cut = |count: usize| {
        let end = if count == 0 { 0 } else { clusters[count - 1].end };
        format!("{}{suffix}", shape.text[..end].trim_end())
    };
    let (mut low, mut high) = (0, clusters.len());
    while high - low > 1 {
        let middle = (low + high) / 2;
        if line_width(shaper, shape, &cut(middle)) <= width {
            low = middle;
        } else {
            high = middle;
        }
    }
    let text = cut(low);
    let fitted = line_width(shaper, shape, &text);
    if fitted <= width { (text, fitted, true) } else { (String::new(), 0.0, true) }
}

fn to_utf16(text: &str, ranges: &[Range<usize>]) -> Vec<(u32, u32)> {
    let mut units = 0u32;
    let mut at = 0usize;
    ranges
        .iter()
        .map(|range| {
            units += text[at..range.start].encode_utf16().count() as u32;
            let start = units;
            units += text[range.start..range.end].encode_utf16().count() as u32;
            at = range.end;
            (start, units)
        })
        .collect()
}

fn word_ranges(text: &str) -> Vec<Range<usize>> {
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut open = false;
    for (index, character) in text.char_indices() {
        if character.is_whitespace() {
            open = false;
        } else if open {
            if let Some(word) = words.last_mut() {
                word.end = index + character.len_utf8();
            }
        } else {
            words.push(index..index + character.len_utf8());
            open = true;
        }
    }
    words
}

fn grapheme_ranges(text: &str) -> Vec<Range<usize>> {
    let mut clusters: Vec<Range<usize>> = Vec::new();
    let mut previous: Option<char> = None;
    for (index, character) in text.char_indices() {
        let joins = previous.is_some_and(|before| {
            is_extender(character)
                || (before == '\u{200d}' && is_pictographic(character))
                || character == '\u{200d}'
                || (before == '\r' && character == '\n')
                || (is_regional(before)
                    && is_regional(character)
                    && clusters.last().is_some_and(|cluster| cluster.len() == before.len_utf8()))
        });
        let end = index + character.len_utf8();
        if joins && let Some(cluster) = clusters.last_mut() {
            cluster.end = end;
        } else {
            clusters.push(index..end);
        }
        previous = Some(character);
    }
    clusters
}

fn is_extender(character: char) -> bool {
    matches!(
        character as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x0E31
            | 0x0E33
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x1160..=0x11FF
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200C
            | 0x20D0..=0x20FF
            | 0x302A..=0x302F
            | 0x3099..=0x309A
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0020..=0xE007F
            | 0xE0100..=0xE01EF
    )
}

fn is_regional(character: char) -> bool {
    matches!(character as u32, 0x1F1E6..=0x1F1FF)
}

fn is_pictographic(character: char) -> bool {
    matches!(
        character as u32,
        0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA | 0x231A..=0x23FA | 0x24C2
            | 0x25AA..=0x25FE | 0x2600..=0x27BF | 0x2934..=0x2935 | 0x2B05..=0x2B55 | 0x3030 | 0x303D | 0x3297
            | 0x3299 | 0x1F000..=0x1FAFF
    )
}

fn joins_across_letters(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(
            character as u32,
            0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0x0900..=0x0DFF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
            | 0x0F00..=0x0FFF
            | 0x1000..=0x109F
            | 0x1780..=0x17FF
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clusters(text: &str) -> Vec<&str> {
        grapheme_ranges(text).into_iter().map(|range| &text[range]).collect()
    }

    #[test]
    fn combining_marks_emoji_sequences_and_flags_stay_whole() {
        assert_eq!(clusters("e\u{301}x"), vec!["e\u{301}", "x"]);
        assert_eq!(clusters("\u{1F44D}\u{1F3FD}!"), vec!["\u{1F44D}\u{1F3FD}", "!"]);
        assert_eq!(clusters("\u{1F469}\u{200D}\u{1F4BB}."), vec!["\u{1F469}\u{200D}\u{1F4BB}", "."]);
        assert_eq!(clusters("\u{1F1FA}\u{1F1F8}\u{1F1EB}\u{1F1F7}"), vec!["\u{1F1FA}\u{1F1F8}", "\u{1F1EB}\u{1F1F7}"]);
        assert_eq!(clusters("a\r\nb"), vec!["a", "\r\n", "b"]);
    }

    #[test]
    fn words_split_on_white_space_only() {
        let text = "ab  cd\te";
        let words: Vec<&str> = word_ranges(text).into_iter().map(|range| &text[range]).collect();
        assert_eq!(words, vec!["ab", "cd", "e"]);
    }

    #[test]
    fn utf16_ranges_count_surrogate_pairs_as_two_units() {
        let text = "a\u{1F600}b";
        assert_eq!(to_utf16(text, &grapheme_ranges(text)), vec![(0, 1), (1, 3), (3, 4)]);
    }

    #[test]
    fn arabic_and_indic_text_is_split_by_word_not_by_character() {
        assert!(joins_across_letters("مرحبا"));
        assert!(joins_across_letters("नमस्ते"));
        assert!(!joins_across_letters("hello 世界"));
    }

    #[test]
    fn a_fit_answer_never_overflows_the_width_it_fits() {
        let registry = FontRegistry::new(false);
        let shape = TextShape {
            text: "Fitting text".to_owned(),
            family: None,
            font_size: 8.0,
            font_weight: 400,
            italic: false,
            letter_spacing: 0.0,
            line_height: 0.0,
            align: TextAlign::Left,
            max_width: None,
            max_lines: 0,
        };
        let mut shaper = TextShaper::new(&registry);
        assert!(fits_at(&mut shaper, &shape, 8.0, 300.0, 1));
        assert!(!fits_at(&mut shaper, &shape, 400.0, 300.0, 1));
    }

    fn plain(text: &str) -> TextShape {
        TextShape {
            text: text.to_owned(),
            family: None,
            font_size: 20.0,
            font_weight: 400,
            italic: false,
            letter_spacing: 0.0,
            line_height: 0.0,
            align: TextAlign::Left,
            max_width: None,
            max_lines: 0,
        }
    }

    #[test]
    fn a_line_too_wide_is_cut_at_a_cluster_and_ends_with_its_suffix() {
        let registry = FontRegistry::new(false);
        let mut shaper = TextShaper::new(&registry);
        let shape = plain("Hello wonderful world");
        let (text, width, truncated) = fit_line(&mut shaper, &shape, 120.0, "…");
        assert!(truncated && text.ends_with('…') && width <= 120.0 && width > 60.0, "{text:?} {width}");
        assert!("Hello wonderful world".starts_with(text.trim_end_matches('…')), "{text:?}");
        let (clipped, clipped_width, _) = fit_line(&mut shaper, &shape, 120.0, "");
        assert!(clipped.len() > text.len() - '…'.len_utf8() && clipped_width <= 120.0, "{clipped:?}");
        let (custom, _, _) = fit_line(&mut shaper, &shape, 120.0, "~");
        assert!(custom.ends_with('~'), "{custom:?}");
        assert_eq!(fit_line(&mut shaper, &plain("Hi"), 120.0, "…").0, "Hi");
        assert!(!fit_line(&mut shaper, &plain("Hi"), 120.0, "…").2);
    }

    #[test]
    fn a_newline_adds_no_repeated_unit() {
        let registry = FontRegistry::new(false);
        let text = "a\nb";
        let ranges = to_utf16(text, &grapheme_ranges(text));
        let shaped = TextShaper::new(&registry).shape(&plain(text), &ranges);
        let units = placed(&shaped.boxes, ranges.len());
        assert_eq!(units.len(), 3, "one unit per character");
        let visible: Vec<String> =
            units.iter().map(|unit| unit.text.trim().to_owned()).filter(|t| !t.is_empty()).collect();
        assert_eq!(visible, ["a", "b"]);
    }

    #[test]
    fn a_range_without_a_box_adds_an_empty_unit_after_the_one_before_it() {
        let cell = |range: usize, x: f32| ShapedBox {
            range,
            text: "a".to_owned(),
            line: 0,
            x,
            y: 0.0,
            width: 10.0,
            height: 20.0,
        };
        let units = placed(&[cell(0, 0.0), cell(2, 20.0)], 3);
        let texts: Vec<&str> = units.iter().map(|unit| unit.text.as_str()).collect();
        assert_eq!(texts, ["a", "", "a"]);
        assert_eq!(units[1].x, 10.0);
        assert_eq!(units[1].width, 0.0);
    }

    #[test]
    fn thai_vowels_and_joiners_keep_their_clusters() {
        assert_eq!(clusters("\u{e01}\u{e33}x"), vec!["\u{e01}\u{e33}", "x"]);
        assert_eq!(clusters("a\u{200d}b"), vec!["a\u{200d}", "b"]);
        assert_eq!(clusters("\u{1100}\u{1161}\u{11a8}"), vec!["\u{1100}\u{1161}\u{11a8}"]);
    }
}
