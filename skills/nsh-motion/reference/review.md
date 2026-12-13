# Review

Four commands check and compare what a composition renders, without opening a browser. `strip`, `check` and `bench` render through the same frame pipeline as `render`; `strip` and `check` default to a quarter of the composition's size. `diff` reads two videos, two directories of PNG frames, or two single PNG files.

## Commands

| Command | Output | Exit status |
|---|---|---|
| `nsh-motion strip ENTRY -o sheet.png [--every 1s \| --count 12] [--cols 4] [--scale 0.25] [--onion]` | Contact sheet, each thumbnail labelled `f<frame>  <seconds>s`; `--onion` composites up to 3 prior sampled frames at decaying alpha onto each tile | 0, or 1 on failure |
| `nsh-motion check ENTRY [--json] [--scale 0.25]` | One line per finding, or one JSON object with `--json` | 1 when any finding is an error |
| `nsh-motion diff A B [--threshold 0.98] [-o diff.png]` | Per-frame similarity; the worst frame, when it differs, as `A \| B \| difference` | 1 when a frame is below the threshold or a frame number is in only one input |
| `nsh-motion bench ENTRY [--concurrency 1,2,4,8] [--scale 1]` | Table of time, fps, painted and held frames per painter count, after one untimed warm-up run | 0, or 1 on failure |

`--every` takes `1s`, `500ms`, `2.5s` or a bare number of seconds, and conflicts with `--count`. `--props`, `--composition` and app directories work as in `render`.

`diff` pairs frames by the number at the end of each PNG's file name: `frame-00030.png` is frame 30, so a directory rendered with `frames --frames 30-59` pairs with the same frames of a full render. Videos pair by frame index. Files without a trailing number, such as `diff.png`, are ignored. A PNG may be RGB, grey, palette or RGBA at any bit depth, and similarity averages the red, green and blue channels. The worst frame is written only when some frame differs.

## Findings

| Code | Severity | Rule |
|---|---|---|
| `MOTION_E001` | error | Text is still clipped by a frame edge on the last frame of the composition. |
| `MOTION_E002` | error | Audio with an explicit end (`trimEnd` or a Sequence's end) runs past the end of the video. |
| `MOTION_W001` | warning | Nothing is drawn but the background for at least 1 s. |
| `MOTION_W002` | warning | The picture does not change for at least 2 s. |
| `MOTION_W003` | warning | One frame changes over 6x the local median and over 6x the larger of its two neighbouring frames, and at least 1% of the picture. |
| `MOTION_W004` | warning | The first frame is black: under 1% of its pixels are lit. |
| `MOTION_W005` | warning | Text is under 2% of the frame height, measured as its font size times the transform's vertical scale. |
| `MOTION_W006` | warning | Opaque text is under 3:1 against the colour that covers most of its box. |
| `MOTION_W007` | warning | Characters no registered or bundled font draws; one finding per text, listing the code points. |
| `MOTION_W008` | warning | Audio ends at least one frame before the video. |
| `MOTION_W009` | warning | Text is clipped by a frame edge on some frames, but not on the last frame; an entrance or a slide. |
| `MOTION_W010` | warning | Audio without an explicit end runs past the end of the video; the render cuts it. |

Each finding names its frames and, for text, the first line of the text. Consecutive frames with the same finding are one entry. A video's own audio is checked only when its file has an audio stream.

## Director audit

`check` finds mechanical faults. The audit finds the ones a viewer notices. Render a contact sheet
(`strip --every 1s`) and the key stills, then answer these seven questions for the whole video:

1. **Hook.** Does frame 0, or a frame within the first 1.5 s, say in words why to keep watching?
2. **One idea.** Can you say what the video is about in one sentence, and does every beat serve that sentence?
3. **Focus.** In every tile of the sheet, is there one obvious thing to look at?
4. **Readability.** Does every line hold long enough to read twice, at phone size, against its background?
5. **Motion.** Does each move lead the eye somewhere, settle before the words are read, and leave faster than it came?
6. **Consistency.** Are the ground, ink, accent, type families and corner radii from one style in every scene?
7. **Ending.** Does the last frame hold one clear action for at least 2 s?

Report what you find in three levels and fix them in order:

| Level | Meaning | Examples |
|---|---|---|
| P0 | The video fails its job; fix before anyone sees it | Clipped or unreadable text, wrong product name, blank opening, missing ask, `check` errors |
| P1 | A viewer notices and trusts it less | Text that leaves before it can be read, two focal points, a second style mixed in, a pop between frames |
| P2 | Polish | Stagger 2 frames off, a transition 5 frames long, a label 4 points small |

Write each finding as one line: level, frame or range, what is wrong, the fix.

```text
P0 f0-f44     hook text enters at f30; first frame is empty -> start the title at f0, entrance 14 frames
P1 f210-f300  chart still growing during the hold -> finish the draw by f250, hold to f300
P2 f300       end card CTA 30 pt -> 44 pt
```

Re-render the stills a finding names and answer the question again before closing it.

## Rust API

Module `nsh_motion::review`.

| Item | Signature |
|---|---|
| `Source` | `Source::new(entry: impl Into<PathBuf>) -> Source`; fields `composition`, `props`, `scale` (default `DEFAULT_SCALE`), `extensions` |
| `check` | `check(source: &Source) -> Result<CheckReport, Error>` |
| `CheckReport` | fields `composition`, `width`, `height`, `frames`, `fps`, `findings`; `errors()`, `warnings()` |
| `Finding` | fields `code`, `severity`, `frames: Option<FrameRange>`, `node: Option<String>`, `message` |
| `StripJob` | `StripJob::new(entry, output)`; fields `source`, `output`, `sampling`, `columns` |
| `StripOptions` | `StripOptions::new().with_onion(true)`; field `onion: bool` (`#[non_exhaustive]`) |
| `Sampling` | `Count(u32)`, `Every(f64)` (seconds) |
| `strip` | `strip(job: &StripJob) -> Result<StripSummary, Error>` |
| `strip_with` | `strip_with(job: &StripJob, options: &StripOptions) -> Result<StripSummary, Error>` |
| `DiffJob` | `DiffJob::new(a, b)`; fields `a`, `b`, `threshold`, `output` |
| `diff` | `diff(job: &DiffJob) -> Result<DiffReport, Error>`; `DiffReport::passed()` is true when every paired frame reaches the threshold and no frame is unpaired |
| `bench` | `bench(source: &Source, levels: &[usize], cancel: &Cancel) -> Result<Vec<BenchRow>, Error>` |
| `DEFAULT_SCALE`, `DEFAULT_THRESHOLD`, `DEFAULT_STRIP_COUNT` | `0.25`, `0.98`, `12` |

## Limits

- Text is read from the display list. Text inside shaders, images or paths is not checked.
- Clipping and contrast are not checked for text under a clip path or a transform that is not affine.
- A cut that the next frame's motion continues is not a pop: the frame after it has changed too.
- Contrast is reported only for opaque, fully coloured text whose box is at least 60% one colour. Other text is skipped.
- Blank means fewer than one pixel in 10,000 differs by more than 2 levels from the most common colour. A smooth gradient background counts as content.
- `check` paints every frame once, so its time grows with the duration. `strip` steps the frames it does not sample without painting them. `strip` refuses a sheet above 50 megapixels.
- `diff` compares decoded frames of equal size. A video cannot be compared with PNG images.
- `bench` times this machine's run. The numbers are not comparable across machines.

## Example

The review reel in `examples/features/check.tsx` shows each command with illustrative output. A single frame of it:

```sh
nsh-motion still examples/features/check.tsx -o frame.png --frame 150
```
