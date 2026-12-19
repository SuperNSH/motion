use std::path::{Path, PathBuf};

use supermotion::{FrameRange, FramesJob, StillJob, compositions, render_frames, render_still};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/timeline").join(name)
}

#[derive(Debug)]
struct Picture {
    width: usize,
    pixels: Vec<u8>,
}

impl Picture {
    fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let at = (y * self.width + x) * 4;
        [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2], self.pixels[at + 3]]
    }

    fn lit_in_row(&self, y: usize) -> usize {
        (0..self.width).filter(|&x| self.pixel(x, y)[0] > 128).count()
    }

    fn first_lit_in_row(&self, y: usize) -> Option<usize> {
        (0..self.width).find(|&x| self.pixel(x, y)[0] > 128)
    }

    fn bar(&self, row: usize) -> usize {
        self.lit_in_row(row * 8 + 3)
    }
}

fn picture_of(path: &Path) -> Picture {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).expect("the still")));
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0u8; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("pixels");
    Picture { width: info.width as usize, pixels }
}

fn still(name: &str, frame: u32) -> Result<Picture, supermotion::Error> {
    let dir = tempfile::tempdir().expect("a temp dir");
    let out = dir.path().join("timeline.png");
    let mut job = StillJob::new(fixture(name), &out);
    job.frame = frame;
    render_still(&job)?;
    Ok(picture_of(&out))
}

#[test]
fn a_tween_holds_its_value_between_the_frames_it_names() {
    let at_20 = still("bars.tsx", 20).expect("the fixture renders");
    assert_eq!(at_20.lit_in_row(8), 200, "the bar's first tween ends at 200 px on frame 20");
    let at_40 = still("bars.tsx", 40).expect("the fixture renders");
    assert_eq!(at_40.lit_in_row(8), 150, "the second tween runs frames 30 to 50 and is halfway at 40");
    let at_59 = still("bars.tsx", 59).expect("the fixture renders");
    assert_eq!(at_59.lit_in_row(8), 100, "the bar holds 100 px after its last tween");
}

#[test]
fn any_cancels_the_losers_where_the_first_finisher_ends() {
    let picture = still("bars.tsx", 40).expect("the fixture renders");
    assert_eq!(picture.lit_in_row(32), 160, "the first finisher ends on frame 16 at 160 px");
    assert_eq!(picture.lit_in_row(56), 80, "the loser is cut on frame 16 at 80 px and holds there");
}

#[test]
fn a_color_interpolates_and_an_animated_value_moves_the_view() {
    let early = still("bars.tsx", 5).expect("the fixture renders");
    let gray = early.pixel(100, 80)[0];
    assert!((i32::from(gray) - 128).abs() <= 3, "a black to white tween is mid gray halfway, got {gray}");
    let moved = still("bars.tsx", 30).expect("the fixture renders");
    assert_eq!(moved.first_lit_in_row(104), Some(100), "the box moves 200 px in 60 frames, so frame 30 is at 100 px");
}

#[test]
fn the_composition_length_is_the_timeline_duration() {
    let metas = compositions(&fixture("length.tsx")).expect("the fixture compiles");
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].duration_in_frames, 12, "7 frames of tween, then a 5 frame wait");
}

#[test]
fn a_fractional_frame_count_fails_the_render() {
    let error = still("bad-frames.tsx", 0).expect_err("2.5 frames is not a whole number of frames");
    assert!(error.to_string().contains("whole number of frames"), "{error}");
}

#[test]
fn frames_are_the_same_at_any_painter_count() {
    let dirs: Vec<tempfile::TempDir> = (0..2).map(|_| tempfile::tempdir().expect("a temp dir")).collect();
    for (dir, concurrency) in dirs.iter().zip([1usize, 4]) {
        let mut job = FramesJob::new(fixture("bars.tsx"), dir.path());
        job.frames = Some(FrameRange::new(18, 22).expect("a range").into());
        job.concurrency = Some(concurrency);
        render_frames(&job, |_| {}).expect("the frames render");
    }
    for frame in 18..=22 {
        let name = format!("frame-{frame:05}.png");
        let one = std::fs::read(dirs[0].path().join(&name)).expect("a frame from one painter");
        let four = std::fs::read(dirs[1].path().join(&name)).expect("a frame from four painters");
        assert!(one == four, "frame {frame} differs between one painter and four");
    }
}

#[test]
fn a_cancelled_tween_leaves_a_later_tween_on_its_lane_to_finish() {
    let at_10 = still("cancel.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(0), 20, "the first tween reaches 20 px on frame 10 before it is overwritten");
    let at_20 = still("cancel.tsx", 20).expect("the fixture renders");
    assert_eq!(at_20.bar(0), 15, "the overwrite runs frames 10 to 50 from 20 px, so frame 20 is 15 px");
    let at_30 = still("cancel.tsx", 30).expect("the fixture renders");
    assert_eq!(at_30.bar(0), 10, "cancelling the first tween on frame 20 does not cut the overwrite");
    let at_50 = still("cancel.tsx", 50).expect("the fixture renders");
    assert_eq!(at_50.bar(0), 0, "the overwrite still ends at 0 px on frame 50");
}

#[test]
fn a_cancel_in_the_frame_of_an_overwrite_keeps_the_overwrite() {
    let at_15 = still("cancel.tsx", 15).expect("the fixture renders");
    assert_eq!(at_15.bar(1), 10, "the overwrite runs from 20 px on frame 10 to 0 on frame 20, so frame 15 is 10 px");
    let at_20 = still("cancel.tsx", 20).expect("the fixture renders");
    assert_eq!(at_20.bar(1), 0, "the overwrite ends at 0 px on frame 20 when the cancel shares its frame");
}

#[test]
fn a_cancelled_tween_holds_the_value_it_reached() {
    let at_10 = still("cancel.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(2), 25, "the held tween is 25 px on frame 10");
    let at_40 = still("cancel.tsx", 40).expect("the fixture renders");
    assert_eq!(at_40.bar(2), 50, "the held tween was cut at 50 px on frame 20 and holds there");
}

#[test]
fn stagger_starts_each_track_one_step_after_the_last() {
    let at_4 = still("verbs.tsx", 4).expect("the fixture renders");
    assert_eq!(
        [at_4.bar(0), at_4.bar(1), at_4.bar(2)],
        [16, 0, 0],
        "frame 4: the first track is at 16 px, the rest not started"
    );
    let at_12 = still("verbs.tsx", 12).expect("the fixture renders");
    assert_eq!([at_12.bar(0), at_12.bar(1), at_12.bar(2)], [40, 28, 8], "frame 12: the tracks start at 0, 5 and 10");
}

#[test]
fn sequence_holds_a_step_value_through_its_gap() {
    let at_2 = still("verbs.tsx", 2).expect("the fixture renders");
    assert_eq!(at_2.bar(3), 8, "the first step runs frames 0 to 5 to 20 px");
    let at_6 = still("verbs.tsx", 6).expect("the fixture renders");
    assert_eq!(at_6.bar(3), 20, "the 3 frame gap holds the first step's 20 px");
    let at_10 = still("verbs.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(3), 28, "the second step starts on frame 8 from 20 px");
    let at_13 = still("verbs.tsx", 13).expect("the fixture renders");
    assert_eq!(at_13.bar(3), 40, "the second step ends on frame 13 at 40 px");
}

#[test]
fn loop_runs_its_body_twice_and_then_stops() {
    let at_5 = still("verbs.tsx", 5).expect("the fixture renders");
    assert_eq!(at_5.bar(4), 60, "the first pass is at its peak on frame 5");
    let at_12 = still("verbs.tsx", 12).expect("the fixture renders");
    assert_eq!(at_12.bar(4), 24, "the second pass is 2 of 5 frames in on frame 12");
    let at_20 = still("verbs.tsx", 20).expect("the fixture renders");
    assert_eq!(at_20.bar(4), 0, "after the second pass the bar stays at 0 px");
}

#[test]
fn loop_for_cuts_the_pass_running_at_the_window_end_and_holds_it() {
    let at_12 = still("verbs.tsx", 12).expect("the fixture renders");
    assert_eq!(at_12.bar(5), 30, "the window of 20 frames is open on frame 12, halfway down a pass");
    let at_20 = still("verbs.tsx", 20).expect("the fixture renders");
    assert_eq!(at_20.bar(5), 30, "the pass running on frame 20 is cut there at 30 px");
    let at_30 = still("verbs.tsx", 30).expect("the fixture renders");
    assert_eq!(at_30.bar(5), 30, "the cut pass holds its value after the window ends");
}

#[test]
fn every_retriggers_overlapping_passes_on_the_same_track() {
    let at_2 = still("verbs.tsx", 2).expect("the fixture renders");
    assert_eq!(at_2.bar(6), 10, "the first pass is a quarter of the way to 40 px on frame 2");
    let at_6 = still("verbs.tsx", 6).expect("the fixture renders");
    assert_eq!(at_6.bar(6), 25, "the second pass starts on frame 4 from 20 px and is 2 of 8 frames in");
    let at_12 = still("verbs.tsx", 12).expect("the fixture renders");
    assert_eq!(at_12.bar(6), 35, "the third pass starts on frame 8 from 30 px and is halfway on frame 12");
    let at_20 = still("verbs.tsx", 20).expect("the fixture renders");
    assert_eq!(at_20.bar(6), 40, "every pass has ended by frame 16 at 40 px");
}

#[test]
fn wait_until_a_marker_already_past_continues_at_once() {
    let at_12 = still("verbs.tsx", 12).expect("the fixture renders");
    assert_eq!(at_12.bar(7), 6, "the marker is at frame 5, so the tween starts on frame 10 and is 2 of 10 frames in");
    let at_15 = still("verbs.tsx", 15).expect("the fixture renders");
    assert_eq!(at_15.bar(7), 15, "the tween is halfway on frame 15");
}

#[test]
fn wait_until_a_future_marker_waits_for_it() {
    let at_25 = still("verbs.tsx", 25).expect("the fixture renders");
    assert_eq!(at_25.bar(8), 0, "the marker is at frame 30, so nothing moves before it");
    let at_35 = still("verbs.tsx", 35).expect("the fixture renders");
    assert_eq!(at_35.bar(8), 15, "the tween starts on frame 30 and is halfway on frame 35");
}

#[test]
fn delay_runs_its_step_after_the_given_frames() {
    let at_4 = still("verbs.tsx", 4).expect("the fixture renders");
    assert_eq!(at_4.bar(9), 0, "the delayed tween starts on frame 5");
    let at_10 = still("verbs.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(9), 15, "the delayed tween is halfway on frame 10");
}

#[test]
fn join_waits_for_the_spawned_task_before_the_next_step() {
    let at_5 = still("verbs.tsx", 5).expect("the fixture renders");
    assert_eq!(at_5.bar(10), 15, "the spawned tween is halfway on frame 5");
    let at_10 = still("verbs.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(10), 30, "the join returns on frame 10, where the spawned tween ends");
    let at_15 = still("verbs.tsx", 15).expect("the fixture renders");
    assert_eq!(at_15.bar(10), 45, "the next tween starts from 30 px and is halfway on frame 15");
}

#[test]
fn markers_set_the_length_of_a_timeline_outside_a_component() {
    let metas = compositions(&fixture("markers.tsx")).expect("the fixture compiles");
    assert_eq!(metas[0].duration_in_frames, 35, "the wait ends at marker 30, then a 5 frame tween");
}

#[test]
fn a_timeline_in_a_late_sequence_starts_at_its_own_frame_zero() {
    let at_25 = still("late.tsx", 25).expect("the fixture renders");
    assert_eq!(at_25.bar(0), 0, "frame 25 is the sequence's frame 5, where the tween begins");
    let at_30 = still("late.tsx", 30).expect("the fixture renders");
    assert_eq!(at_30.bar(0), 20, "frame 30 is the sequence's frame 10, halfway through the tween");
    let at_40 = still("late.tsx", 40).expect("the fixture renders");
    assert_eq!(at_40.bar(0), 40, "the tween ends at 40 px");
}

#[test]
fn a_frame_rendered_in_a_range_matches_the_same_frame_rendered_alone() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut job = FramesJob::new(fixture("late.tsx"), dir.path());
    job.frames = Some(FrameRange::new(28, 32).expect("a range").into());
    job.concurrency = Some(1);
    render_frames(&job, |_| {}).expect("the frames render");
    let in_range = picture_of(&dir.path().join("frame-00030.png"));
    let alone = still("late.tsx", 30).expect("the fixture renders");
    assert_eq!(in_range.width, alone.width);
    assert!(in_range.pixels == alone.pixels, "frame 30 differs between a range and a single still");
}

#[test]
fn reads_at_a_frame_are_the_same_whichever_order_they_run_in() {
    let at_10 = still("seek.tsx", 10).expect("the fixture renders, so backward reads match forward ones");
    assert_eq!(at_10.bar(0), 24, "the first tween is 6 of 20 frames in on frame 10");
    let at_14 = still("seek.tsx", 14).expect("the fixture renders");
    assert_eq!(at_14.bar(0), 40, "the first tween is halfway on frame 14");
}

#[test]
fn a_track_named_proto_is_an_ordinary_track() {
    let at_10 = still("proto.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(0), 30, "the track named __proto__ tweens like any other");
    let at_5 = still("proto.tsx", 5).expect("the fixture renders");
    assert_eq!(at_5.bar(0), 15, "halfway through the tween is 15 px");
}

#[test]
fn a_loop_for_longer_than_one_hundred_thousand_steps_renders() {
    let metas = compositions(&fixture("long-loop.tsx")).expect("the fixture compiles");
    assert_eq!(metas[0].duration_in_frames, 40000, "the window is 40000 frames of 1 frame passes");

    let dir = tempfile::tempdir().expect("a temp dir");
    let entry = dir.path().join("over-100k-steps.tsx");
    std::fs::write(
        &entry,
        r#"import { mount, View } from "nsh";
import { Composition, Tl, makeTimeline } from "supermotion";

const TIMING = makeTimeline(function* () {
  yield* Tl.loop(105000, () => Tl.wait(1));
});

function Scene() {
  return <View style={{ width: 10, height: 10 }} />;
}

mount(() => <Composition id="over-100k" width={320} height={180} fps={30} durationInFrames={TIMING.duration} component={Scene} />);
"#,
    )
    .expect("write temp fixture");
    let metas = compositions(&entry).expect("105000 multi-frame steps compile");
    assert_eq!(metas[0].duration_in_frames, 105000, "the per-frame step budget resets across frames");
}

#[test]
fn an_easing_that_returns_nan_fails_the_render() {
    let error = still("bad-easing.tsx", 3).expect_err("NaN is not a finite easing value");
    assert!(error.to_string().contains("finite number"), "{error}");
}

#[test]
fn a_track_without_initial_values_fails_the_render() {
    let error = still("bad-initial.tsx", 0).expect_err("a track needs an object of initial values");
    assert!(error.to_string().contains("takes an object of initial values"), "{error}");
}

#[test]
fn a_marker_that_is_not_declared_fails_the_render() {
    let error = still("bad-marker.tsx", 0).expect_err("the marker nope is not declared");
    assert!(error.to_string().contains("names no marker"), "{error}");
}

#[test]
fn a_loop_that_takes_no_time_fails_instead_of_hanging() {
    let error = still("zero-time.tsx", 0).expect_err("200000 passes at frame 0 exceed the per-frame budget");
    assert!(error.to_string().contains("without time passing"), "{error}");
}

#[test]
fn a_spawned_step_runs_in_code_order_against_the_steps_after_it() {
    let at_5 = still("spawn-order.tsx", 5).expect("the fixture renders");
    assert_eq!(at_5.bar(0), 25, "the inline tween written after the spawned one replaces it on frame 0");
    assert_eq!(at_5.bar(2), 0, "a spawned tween cancelled on the frame it starts never moves its property");
    let at_10 = still("spawn-order.tsx", 10).expect("the fixture renders");
    assert_eq!(at_10.bar(0), 50, "the inline tween ends at 50 px on frame 10");
    let at_15 = still("spawn-order.tsx", 15).expect("the fixture renders");
    assert_eq!(at_15.bar(1), 25, "the delay of 0 frames is written first, so the inline tween after it wins");
}

#[test]
fn a_cancel_stops_the_tasks_that_a_finished_task_spawned() {
    let at_6 = still("cancel-cascade.tsx", 6).expect("the fixture renders");
    assert_eq!([at_6.bar(0), at_6.bar(1)], [30, 20], "both tweens are running on frame 6");
    let at_12 = still("cancel-cascade.tsx", 12).expect("the fixture renders");
    assert_eq!(
        [at_12.bar(0), at_12.bar(1)],
        [40, 60],
        "the cancel on frame 8 holds the tween of the task and the one spawned by its finished delay"
    );
}

#[test]
fn a_bare_yield_of_a_step_fails_the_render() {
    let error = still("bad-yield.tsx", 0).expect_err("a step needs yield*");
    assert!(error.to_string().contains("use yield*"), "{error}");
}

#[test]
fn a_spawn_chain_that_takes_no_time_fails_instead_of_overflowing() {
    let error = still("spawn-chain.tsx", 0).expect_err("a task that spawns itself at frame 0 never ends");
    assert!(error.to_string().contains("without time passing"), "{error}");
}
