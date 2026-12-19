use std::path::PathBuf;

use serde_json::{Value, json};
use supermotion::{FrameRange, FramesJob, StillJob, render_frames, render_still};

type Region = (usize, usize, usize, usize);

struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn whole(&self) -> Region {
        (0, 0, self.width - 1, self.height - 1)
    }

    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let index = (y * self.width + x) * 4;
        [self.pixels[index], self.pixels[index + 1], self.pixels[index + 2]]
    }

    fn cells((left, top, right, bottom): Region) -> impl Iterator<Item = (usize, usize)> {
        (top..=bottom).flat_map(move |y| (left..=right).map(move |x| (x, y)))
    }

    fn count_in(&self, region: Region, matches: impl Fn([u8; 3]) -> bool) -> usize {
        Self::cells(region).filter(|&(x, y)| matches(self.at(x, y))).count()
    }

    fn bounds_in(&self, region: Region, matches: impl Fn([u8; 3]) -> bool) -> Option<Region> {
        Self::cells(region).filter(|&(x, y)| matches(self.at(x, y))).fold(None, |found, (x, y)| match found {
            None => Some((x, y, x, y)),
            Some((left, top, right, bottom)) => Some((left.min(x), top.min(y), right.max(x), bottom.max(y))),
        })
    }

    fn top_in_column(&self, x: usize, matches: impl Fn([u8; 3]) -> bool) -> Option<usize> {
        (0..self.height).find(|&y| matches(self.at(x, y)))
    }

    fn differing(&self, other: &Picture) -> usize {
        assert_eq!(self.pixels.len(), other.pixels.len(), "the stills differ in size");
        self.pixels
            .chunks(4)
            .zip(other.pixels.chunks(4))
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 2))
            .count()
    }
}

fn red(pixel: [u8; 3]) -> bool {
    pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60
}

fn blue(pixel: [u8; 3]) -> bool {
    pixel[2] > 200 && pixel[0] < 60 && pixel[1] < 60
}

fn green(pixel: [u8; 3]) -> bool {
    pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60
}

fn yellow(pixel: [u8; 3]) -> bool {
    pixel[0] > 60 && pixel[1] > 60 && pixel[2] < 40
}

fn ink(pixel: [u8; 3]) -> bool {
    pixel.into_iter().max().unwrap_or(0) > 96
}

fn card(pixel: [u8; 3]) -> bool {
    (20..=40).contains(&pixel[0]) && (35..=50).contains(&pixel[1]) && (50..=70).contains(&pixel[2])
}

fn still(file: &str, composition: &str, props: Option<Value>, frame: u32) -> Result<Picture, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("morph.png");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/morph").join(file);
    let mut job = StillJob::new(entry, &out);
    job.composition = Some(composition.to_owned());
    job.props = props;
    job.frame = frame;
    render_still(&job)?;
    Ok(read(&out))
}

fn read(path: &std::path::Path) -> Picture {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let (width, height) = {
        let info = reader.info();
        (info.width as usize, info.height as usize)
    };
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    reader.next_frame(&mut pixels).expect("pixels");
    Picture { width, height, pixels }
}

fn picture(file: &str, composition: &str, frame: u32) -> Picture {
    still(file, composition, None, frame).expect("the still renders")
}

fn assert_box(actual: Option<Region>, expected: Region, tolerance: usize, what: &str) {
    let actual = actual.unwrap_or_else(|| panic!("{what}: nothing is lit"));
    let close = |a: usize, b: usize| a.abs_diff(b) <= tolerance;
    assert!(
        close(actual.0, expected.0)
            && close(actual.1, expected.1)
            && close(actual.2, expected.2)
            && close(actual.3, expected.3),
        "{what}: lit from {actual:?}, expected {expected:?} (tolerance {tolerance})"
    );
}

#[test]
fn the_example_reel_is_full_hd_and_labels_its_first_scene() {
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/features/morph.tsx");
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("reel.png");
    let mut job = StillJob::new(example, &out);
    job.composition = Some("morph".to_owned());
    job.frame = 30;
    render_still(&job).expect("the reel renders");
    let reel = read(&out);
    assert_eq!((reel.width, reel.height), (1920, 1080));
    let label = reel.count_in((120, 90, 700, 130), |pixel| pixel[2] > 200 && pixel[1] > 150 && pixel[0] < 120);
    assert!(label > 100, "the first scene's accent label is shown: {label} pixels");
}

#[test]
fn magic_move_moves_resizes_and_removes_items() {
    let settled = picture("moves.tsx", "magic", 20);
    assert_box(settled.bounds_in(settled.whole(), red), (20, 40, 79, 99), 1, "the first step's red box");
    assert_box(settled.bounds_in(settled.whole(), blue), (120, 40, 179, 99), 1, "the first step's blue box");

    let middle = picture("moves.tsx", "magic", 40);
    let (left, _, _, _) = middle.bounds_in(middle.whole(), red).expect("the red box is moving");
    assert!(left > 20 && left < 200, "the red box is between its two steps at frame 40, lit from x {left}");

    let moved = picture("moves.tsx", "magic", 50);
    assert_box(moved.bounds_in(moved.whole(), red), (200, 60, 299, 139), 1, "the moved and resized red box");
    assert_box(moved.bounds_in(moved.whole(), green), (20, 120, 79, 159), 1, "the box that appears in the second step");
    assert_eq!(moved.count_in(moved.whole(), blue), 0, "the box the second step leaves out fades away");
}

#[test]
fn magic_move_shows_its_first_step_from_frame_zero() {
    let start = picture("moves.tsx", "magic", 0);
    assert_box(start.bounds_in(start.whole(), red), (20, 40, 79, 99), 1, "the first step's red box at frame 0");
    assert_box(start.bounds_in(start.whole(), blue), (120, 40, 179, 99), 1, "the first step's blue box at frame 0");
}

#[test]
fn magic_move_keeps_its_timeline_inside_sequences_loops_and_freezes() {
    let plain = picture("moves.tsx", "magic", 20);
    assert_eq!(picture("moves.tsx", "magic-sequence", 50).differing(&plain), 0, "a sequence from frame 30");
    assert_eq!(picture("moves.tsx", "magic-loop", 80).differing(&plain), 0, "the second pass of a 60-frame loop");
    assert_eq!(picture("moves.tsx", "magic-freeze", 100).differing(&plain), 0, "a freeze at frame 20");
}

#[test]
fn magic_move_is_the_same_picture_when_a_frame_is_rendered_twice() {
    let first = picture("moves.tsx", "magic", 40);
    let second = picture("moves.tsx", "magic", 40);
    assert_eq!(first.differing(&second), 0);
}

#[test]
fn the_painter_count_does_not_change_a_frame() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/morph/moves.tsx");
    let render_at = |painters: usize| {
        let output = dir.path().join(format!("painters-{painters}"));
        let mut job = FramesJob::new(&entry, &output);
        job.composition = Some("magic".to_owned());
        job.frames = Some(FrameRange::new(0, 59).expect("a range").into());
        job.concurrency = Some(painters);
        render_frames(&job, |_| {}).expect("renders");
        output
    };
    let one = render_at(1);
    let four = render_at(4);
    for frame in 0..60 {
        let name = format!("frame-{frame:05}.png");
        let single = std::fs::read(one.join(&name)).expect("a frame");
        let parallel = std::fs::read(four.join(&name)).expect("a frame");
        assert!(single == parallel, "{name} differs between one and four painters");
    }
}

#[test]
fn cross_morph_passes_from_one_tree_to_the_other() {
    let from = picture("moves.tsx", "cross", 0);
    assert_eq!(from.at(160, 90), [255, 0, 0], "the first tree at the start");
    let middle = picture("moves.tsx", "cross", 15);
    let [r, _, b] = middle.at(160, 90);
    assert!(r > 0 && b > 0, "both trees show part way through, the centre is {:?}", middle.at(160, 90));
    let to = picture("moves.tsx", "cross", 60);
    assert_eq!(to.at(160, 90), [0, 0, 255], "the second tree at the end");
}

#[test]
fn flip_keeps_rounded_corners_while_it_turns() {
    let turning = picture("moves.tsx", "flip-round", 8);
    assert_eq!(turning.at(310, 1), [255, 255, 255], "the corner outside the rounded face shows the backdrop");
    assert!(blue(turning.at(160, 90)), "the back face is drawn in the middle: {:?}", turning.at(160, 90));
}

#[test]
fn flip_turns_the_front_face_into_the_back_face() {
    let front = picture("moves.tsx", "flip", 0);
    assert_eq!(front.at(160, 90), [255, 0, 0]);
    assert_eq!(front.count_in(front.whole(), blue), 0, "the back face is turned away at the start");
    let back = picture("moves.tsx", "flip", 40);
    assert_eq!(back.at(160, 90), [0, 0, 255]);
    assert_eq!(back.count_in(back.whole(), red), 0, "the front face is turned away at the end");
}

#[test]
fn zoom_to_pushes_into_the_rect_and_back_out() {
    let start = picture("moves.tsx", "zoom", 0);
    assert_box(start.bounds_in(start.whole(), red), (100, 60, 179, 119), 1, "the scene before the zoom");
    let held = picture("moves.tsx", "zoom", 15);
    assert_box(held.bounds_in(held.whole(), red), (40, 0, 279, 179), 1, "the rect filling the height while held");
    let back = picture("moves.tsx", "zoom", 30);
    assert_box(back.bounds_in(back.whole(), red), (100, 60, 179, 119), 1, "the scene after the zoom");
}

#[test]
fn zoom_to_fits_the_rect_in_a_portrait_frame() {
    let held = picture("moves.tsx", "zoom-portrait", 15);
    assert_box(held.bounds_in(held.whole(), red), (0, 93, 179, 226), 2, "the rect filling the width while held");
}

#[test]
fn focus_box_is_lit_from_frame_zero() {
    let first = picture("moves.tsx", "focus", 0);
    assert!((127..=129).contains(&first.at(5, 5)[0]), "outside is dimmed at frame 0: {:?}", first.at(5, 5));
    assert_eq!(first.at(100, 70), [255, 255, 255], "the first rect is not dimmed at frame 0");
}

#[test]
fn focus_box_dims_everything_outside_the_rect_and_moves_between_steps() {
    let first = picture("moves.tsx", "focus", 30);
    assert!((127..=129).contains(&first.at(5, 5)[0]), "outside is dimmed: {:?}", first.at(5, 5));
    assert_eq!(first.at(100, 70), [255, 255, 255], "inside the rect is not dimmed");
    let second = picture("moves.tsx", "focus", 80);
    assert!((127..=129).contains(&second.at(100, 70)[0]), "the first rect is dimmed after the move");
    assert_eq!(second.at(230, 70), [255, 255, 255], "the second rect is not dimmed");
}

#[test]
fn scrolly_moves_the_tall_child_between_its_anchors() {
    let top = picture("moves.tsx", "scroll", 0);
    assert_eq!(top.top_in_column(60, red), Some(50));
    let scrolled = picture("moves.tsx", "scroll", 30);
    assert_eq!(scrolled.top_in_column(60, red), Some(10), "the child moved up by the second anchor's offset");
}

#[test]
fn parallax_layers_drift_by_their_depth() {
    let start = picture("moves.tsx", "parallax", 0);
    assert_box(start.bounds_in(start.whole(), red), (40, 60, 99, 119), 1, "the near layer before the pan");
    assert_box(start.bounds_in(start.whole(), green), (160, 60, 219, 119), 1, "the middle layer before the pan");
    let panned = picture("moves.tsx", "parallax", 30);
    assert_box(panned.bounds_in(panned.whole(), red), (140, 60, 199, 119), 1, "the near layer moves by the full pan");
    assert_box(panned.bounds_in(panned.whole(), green), (210, 60, 269, 119), 1, "the middle layer moves by half of it");
}

#[test]
fn logo_grid_reveals_its_cells_in_sequence() {
    let early = picture("moves.tsx", "logos", 6);
    assert!(early.count_in((95, 45, 154, 84), red) > 0, "the first cell is already shown");
    assert_eq!(early.count_in((165, 95, 224, 134), red), 0, "the last cell waits for its stagger");
    let done = picture("moves.tsx", "logos", 30);
    assert_box(
        done.bounds_in(done.whole(), red),
        (95, 45, 224, 134),
        1,
        "the grid is centred once every cell is shown",
    );
}

#[test]
fn device_showcase_lays_its_screen_flat_and_tilts_it_in_perspective() {
    let flat = picture("moves.tsx", "device", 30);
    assert_box(flat.bounds_in(flat.whole(), red), (65, 35, 254, 144), 2, "the flat screen inside its bezel");
    let tilted = picture("moves.tsx", "device-tilt", 30);
    let (left, _, right, _) = tilted.bounds_in(tilted.whole(), red).expect("the tilted screen is lit");
    assert!(right - left < 150, "the screen turns away from the viewer, it spans {} px", right - left);
    let near = tilted.top_in_column(left + 3, red).expect("the left edge is lit");
    let far = tilted.top_in_column(right - 3, red).expect("the right edge is lit");
    assert!(near.abs_diff(far) >= 2, "the top edge is not level: {near} against {far}");
}

#[test]
fn text_morph_settles_where_plain_text_does() {
    let plain = picture("text.tsx", "plain", 0);
    let settled = picture("text.tsx", "text-settled", 30);
    let plain_box = plain.bounds_in(plain.whole(), ink);
    assert_box(
        settled.bounds_in(settled.whole(), ink),
        plain_box.expect("the plain text is lit"),
        2,
        "the settled glyphs",
    );
    let changing = picture("text.tsx", "text-changing", 10);
    assert!(changing.count_in(changing.whole(), ink) > 0, "the words are visible mid-change");
    let arrived = picture("text.tsx", "text-changing", 40);
    assert_box(
        arrived.bounds_in(arrived.whole(), ink),
        plain_box.expect("the plain text is lit"),
        2,
        "the second word",
    );
}

#[test]
fn text_morph_shows_its_first_text_from_frame_zero() {
    let first = picture("text.tsx", "text-settled", 0);
    let settled = picture("text.tsx", "text-settled", 30);
    assert_eq!(first.differing(&settled), 0, "the first text is in place before its start frame");
}

#[test]
fn text_morph_takes_a_css_color_name() {
    let named = picture("text.tsx", "text-named-color", 30);
    let hex = picture("text.tsx", "text-settled", 30);
    assert_eq!(named.differing(&hex), 0, "color=\"white\" paints as #ffffff does");
}

#[test]
fn text_morph_by_char_settles_within_one_duration_when_the_text_is_long() {
    let settling = picture("text.tsx", "text-long", 100);
    let settled = picture("text.tsx", "text-long", 119);
    assert_eq!(settling.differing(&settled), 0, "the last of 120 glyphs has settled by frame 100");
}

#[test]
fn text_morph_by_word_keeps_each_word_whole_and_settles_centred() {
    let plain = picture("text.tsx", "plain-there", 0);
    let plain_box = plain.bounds_in(plain.whole(), ink).expect("the plain text is lit");
    let settled = picture("text.tsx", "word-there", 40);
    let settled_box = settled.bounds_in(settled.whole(), ink).expect("the words are lit");
    let width = |(left, _, right, _): Region| right - left;
    assert!(
        width(settled_box).abs_diff(width(plain_box)) <= 2,
        "the second word is as wide as plain text: {settled_box:?} against {plain_box:?}"
    );
    assert!(settled_box.1.abs_diff(plain_box.1) <= 1 && settled_box.3.abs_diff(plain_box.3) <= 1, "the baseline holds");
}

#[test]
fn count_flip_lands_on_its_target_digits() {
    let rolling = picture("text.tsx", "count-up", 5);
    let landed = picture("text.tsx", "count-up", 40);
    let static_digits = picture("text.tsx", "count-static", 40);
    assert!(rolling.differing(&landed) > 0, "the digits roll before they land");
    assert_eq!(landed.differing(&static_digits), 0, "the landed digits look like the same digits shown still");
}

#[test]
fn count_flip_keeps_its_sign_beside_the_digits() {
    for frame in [0, 30] {
        let shown = picture("text.tsx", "count-negative", frame);
        let digits = shown.bounds_in(shown.whole(), card).expect("the digit card is lit");
        let sign = shown.bounds_in((0, 0, digits.0 - 1, shown.height - 1), ink).expect("the sign is lit");
        let gap = digits.0 - sign.2;
        assert!((2..=12).contains(&gap), "the sign is {gap} px from the digits at frame {frame}");
    }
}

#[test]
fn ticker_swaps_words_and_loops_back_to_the_first() {
    let first = picture("text.tsx", "ticker", 5);
    let second = picture("text.tsx", "ticker", 25);
    let looped = picture("text.tsx", "ticker", 45);
    assert!(first.differing(&second) > 0, "the second word replaces the first");
    assert_eq!(first.differing(&looped), 0, "the cycle returns to the first word");
}

#[test]
fn marker_circle_is_an_ellipse_around_its_box() {
    let done = still("marks.tsx", "marker", Some(json!({ "kind": "circle" })), 40).expect("renders");
    assert_box(
        done.bounds_in(done.whole(), yellow),
        (59, 31, 261, 149),
        5,
        "the circle around the 120x60 box with its 16 px padding",
    );
}

#[test]
fn marker_draws_on_each_kind_over_its_frames() {
    for kind in ["circle", "box", "arrow", "strike", "highlight"] {
        let props = Some(json!({ "kind": kind }));
        let before = still("marks.tsx", "marker", props.clone(), 5).expect("renders");
        let early = still("marks.tsx", "marker", props.clone(), 16).expect("renders");
        let done = still("marks.tsx", "marker", props, 40).expect("renders");
        assert_eq!(before.count_in(before.whole(), yellow), 0, "{kind} is not drawn before its start");
        let early_ink = early.count_in(early.whole(), yellow);
        let done_ink = done.count_in(done.whole(), yellow);
        assert!(early_ink > 0, "{kind} has begun to draw");
        assert!(done_ink > early_ink, "{kind} keeps drawing: {early_ink} then {done_ink} pixels");
    }
}

#[test]
fn invalid_props_fail_the_render_and_name_the_component() {
    let cases = [
        ("steps", "MagicMove: steps[2].at is 10, before the step before it at 30"),
        ("first", "MagicMove: steps[0].at must be 0, got 5"),
        ("render", "MagicMove: render must be a function of the item id returning JSX, got undefined"),
        ("color", "MagicMove: unknown color \"nope\""),
        ("match", "TextMorph: match must be \"char\" or \"word\", got \"line\""),
        ("count", "TextMorph: at must list one start frame per text: 2 expected, got [0]"),
        ("first-text", "TextMorph: at[0] must be 0, got 3"),
        ("element", "CrossMorph: from must be a JSX element, got undefined"),
        ("entry", "FocusBox: steps[0] must be an object, got null"),
        ("count-limit", "CountFlip: to must be a finite number from -1000000000000000 to 1000000000000000, got 1e+21"),
        ("kind", "Marker: kind must be one of circle, arrow, box, strike, highlight, got \"circel\""),
        ("anchors", "Scrolly: anchors must be a non-empty array, got []"),
    ];
    for (case, message) in cases {
        let error = match still("invalid.tsx", "invalid", Some(json!({ "case": case })), 5) {
            Ok(_) => panic!("the {case} case renders"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains(message), "the {case} case says: {error}");
    }
}
