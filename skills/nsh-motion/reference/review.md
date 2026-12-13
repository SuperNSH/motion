# Review

These commands check and compare what a composition renders, without opening a browser. `strip`, `check` and `bench` render through the same frame pipeline as `render`; `strip` and `check` default to a quarter of the composition's size. `diff` reads two videos, two directories of PNG frames, or two single PNG files.

## Commands

| Command | Output | Exit status |
|---|---|---|
| `nsh-motion strip ENTRY -o sheet.png [--every 1s \| --count 12 \| --at TIMES] [--frames RANGE] [--crop x,y,w,h] [--cols 4] [--scale 0.25] [--onion]` | Contact sheet, each thumbnail labelled `f<frame>  <seconds>s`; `--onion` composites up to 3 prior sampled frames at decaying alpha onto each tile | 0, or 1 on failure |
| `nsh-motion check ENTRY [--json] [--scale 0.25] [--frames RANGE] [--every DUR\|N] [--fail-on error\|warning] [--safe-area] [--caption-zone [PERCENT]] [--snapshots DIR]` | One line per finding, or one JSON object with `--json` | 1 when any finding is an error, or any finding at all with `--fail-on warning` |
| `nsh-motion timeline ENTRY [--json]` | Size, fps, length, each `<Sequence>` scene with its frame and second range, each `<Audio>` and `<Video>` clip | 0, or 1 on failure |
| `nsh-motion still ENTRY -o out.png --frame TIMES [--crop x,y,w,h] [--ids]` | One image per time; more than one writes `out-00012.png` and so on. `--ids` draws a numbered box over each text and image and prints the list | 0, or 1 on failure |
| `nsh-motion inspect ENTRY.tsx [--frame TIME] [--elements] [--json]` | The frame's tracks, texts, display-list tree and, with `--elements`, each visible text and image box | 0, or 1 on failure |
| `nsh-motion diff A B [--threshold 0.98] [-o diff.png]` | Per-frame similarity; the worst frame, when it differs, as `A \| B \| difference` | 1 when a frame is below the threshold or a frame number is in only one input |
| `nsh-motion bench ENTRY [--concurrency 1,2,4,8] [--scale 1]` | Table of time, fps, painted and held frames per painter count, after one untimed warm-up run | 0, or 1 on failure |

`strip --every` takes `1s`, `500ms`, `2.5s` or a bare number of seconds, and conflicts with `--count`. `check --every` takes a frame count (`5`) or a time (`0.5s`). `--props`, `--composition` and app directories work as in `render`.

## Times

`still --frame`, `strip --at`, `inspect --frame` and the `--frames` ranges of `render`, `frames`, `strip` and `check` share one grammar:

| Form | Means |
|---|---|
| `120`, `3.2s`, `500ms`, `1:05.5` | A frame, or a time rounded to the nearest frame |
| `50%`, `start`, `end` | A share of the last frame, frame 0, the last frame |
| `Intro`, `#2`, `Intro[1]` | A `<Sequence name>` scene, the second scene in start order, the second scene named Intro |
| `Intro@1.2s`, `Intro@12`, `Intro@50%`, `Intro@end` | An offset inside a scene |
| `0s,Intro@50%,end` | A list (`still --frame`, `strip --at`) |
| `30-59`, `1s..2s`, `90..`, `..end`, `Intro`, `Intro..Outro` | A range, both ends included; a scene alone or at the end of a range covers the whole scene |

`timeline` lists the scenes and their numbers. A scene that only mounts inside another scene is found by stepping the frames until it appears.

`diff` pairs frames by the number at the end of each PNG's file name: `frame-00030.png` is frame 30, so a directory rendered with `frames --frames 30-59` pairs with the same frames of a full render. Videos pair by frame index. Files without a trailing number, such as `diff.png`, are ignored. A PNG may be RGB, grey, palette or RGBA at any bit depth, and similarity averages the red, green and blue channels. The worst frame is written only when some frame differs.

## Findings

| Code | Severity | Rule |
|---|---|---|
| `MOTION_E001` | error | Text is still clipped by a frame edge on the last frame of the composition. |
| `MOTION_E002` | error | Audio with an explicit end (`trimEnd` or a Sequence's end) runs past the end of the video. |
| `MOTION_E003` | error | Two different texts at 50% opacity or more overlap by at least a fifth of the smaller box for 0.25 s or longer, seen on at least two checked frames. |
| `MOTION_E004` | error | A translate, transform, clip, box, shadow, image, text box or opacity in the display list is NaN or infinite. |
| `MOTION_E005` | error | An audio source cannot be found or read, or has no audio stream. |
| `MOTION_E006` | error | A view the render does not paint: `<WebView>`, `Video` from `nsh`, a registered native component, a GPU view without a renderer, or a navigation header. |
| `MOTION_W001` | warning | Nothing is drawn but the background for at least 1 s. |
| `MOTION_W002` | warning | The picture does not change for at least 2 s. |
| `MOTION_W003` | warning | A pop or a glitch. The frame is cut into an 8x8 grid (one cell per pixel on a side under 8 pixels): a pop is one or more cells that change at least 2% and over 6x both their neighbouring frames and their local median, while under 75% of the cells change. A glitch is a frame that differs from its two neighbours when they match each other. The finding gives `--crop x,y,w,h` around the cells. A change across 75% of the cells is a hard cut and is not reported. |
| `MOTION_W004` | warning | The first frame is black: under 1% of its pixels are lit. |
| `MOTION_W005` | warning | Text is under 2% of the frame height, measured as its font size times the transform's vertical scale. |
| `MOTION_W006` | warning | Opaque text is under 3:1 against the colour that covers most of its box. |
| `MOTION_W007` | warning | Characters no registered or bundled font draws; one finding per text, listing the code points. |
| `MOTION_W008` | warning | Audio ends at least one frame before the video. |
| `MOTION_W009` | warning | Text is clipped by a frame edge on some frames, but not on the last frame; an entrance or a slide. |
| `MOTION_W010` | warning | Audio without an explicit end runs past the end of the video; the render cuts it. |
| `MOTION_W011` | warning | Two texts overlap as in `MOTION_E003`, for under 0.25 s. |
| `MOTION_W012` | warning | Not checked on a one-frame composition. Text is on screen too briefly to read: under 0.4 s for one or two words, under 0.75 x (0.5 + 0.3 x words) s for more. Text whose next frame is a longer version of it (typing) or the same text with other digits (a counter) is skipped. |
| `MOTION_W013` | warning | With `--safe-area`: text reaches into the outer 5% of a side. |
| `MOTION_W014` | warning | With `--caption-zone`: text reaches into the bottom 20% (or the given percent). |
| `MOTION_W015` | warning | An audio clip's source span peaks below -80 dBFS, or its volume is 0 throughout. |

Each finding names its frames and, for text, the first line of the text. Consecutive checked frames with the same finding are one entry. A video's own audio is checked only when its file has an audio stream. `MOTION_W006` adds `suggestedColor`: the nearest colour of the same hue and saturation, lighter or darker as the text already is, that reaches 3:1. Most findings add `fix`, one concrete change that clears them, such as the font size, trim or frame count to use. A finding with a place has `crop` (`x,y,w,h` in composition pixels), and `--snapshots DIR` writes `finding-NN-CODE.png` for each finding with a frame: the place padded by 24 pixels, or the whole frame, rendered at scale 1.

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
| `Source` | `Source::new(entry: impl Into<PathBuf>) -> Source`; fields `composition`, `props`, `scale` (default `DEFAULT_SCALE`), `extensions`, `renderer`, `system_fonts`, `delay_timeout`, `fps: Option<f64>` (a frame-rate override, as `--fps`) |
| `check` | `check(source: &Source) -> Result<CheckReport, Error>` |
| `check_with` | `check_with(source: &Source, options: &CheckOptions) -> Result<CheckReport, Error>` |
| `CheckOptions` | fields `frames: Option<TimeRange>`, `every: Option<Every>`, `safe_area`, `caption_zone: Option<f32>` (a share of the height), `snapshots: Option<PathBuf>` |
| `CheckReport` | fields `composition`, `width`, `height`, `frames`, `fps`, `checked: FrameRange`, `step`, `findings`; `errors()`, `warnings()` |
| `Finding` | fields `code`, `severity`, `frames: Option<FrameRange>`, `node: Option<String>`, `message`, `region: Option<Crop>`, `suggested_color: Option<String>`, `snapshot: Option<PathBuf>`, `fix: Option<String>` (one change that clears the finding) |
| `overlay_ids` | `overlay_ids(source, frame, png, crop, scale) -> Result<Vec<ElementId>, Error>` draws the numbered boxes of `still --ids` |
| `StripJob` | `StripJob::new(entry, output)`; fields `source`, `output`, `sampling`, `columns`, `frames: Option<TimeRange>`, `crop: Option<Crop>` |
| `StripOptions` | `StripOptions::new().with_onion(true)`; field `onion: bool` (`#[non_exhaustive]`) |
| `Sampling` | `Count(u32)`, `Every(f64)` (seconds), `At(TimeList)` |
| `timespec` | `TimePoint`, `TimeRange`, `TimeList` parse the grammar above; `timespec::timeline(source, fps)` returns the scenes, tracks and audio clips |
| `strip` | `strip(job: &StripJob) -> Result<StripSummary, Error>` |
| `strip_with` | `strip_with(job: &StripJob, options: &StripOptions) -> Result<StripSummary, Error>` |
| `DiffJob` | `DiffJob::new(a, b)`; fields `a`, `b`, `threshold`, `output` |
| `diff` | `diff(job: &DiffJob) -> Result<DiffReport, Error>`; `DiffReport::passed()` is true when every paired frame reaches the threshold and no frame is unpaired |
| `bench` | `bench(source: &Source, levels: &[usize], cancel: &Cancel) -> Result<Vec<BenchRow>, Error>` |
| `DEFAULT_SCALE`, `DEFAULT_THRESHOLD`, `DEFAULT_STRIP_COUNT` | `0.25`, `0.98`, `12` |

## Limits

- Text is read from the display list. Text inside shaders, images or paths is not checked. Safe-area and caption-zone checks look at text only, not images. A text's opacity includes the opacity of the layers around it, and text wholly outside the frame is not visible: neither is checked for overlap, reading time, contrast or the safe area, nor boxed by `still --ids`.
- Clipping and contrast are not checked for text under a clip path or a transform that is not affine.
- A cut that the next frame's motion continues is not a pop: the frame after it has changed too. A scene change that swaps only text, with nothing else moving, is reported as a pop in the text's cells.
- Contrast is reported only for opaque, fully coloured text whose box is at least 60% one colour. Other text is skipped.
- Blank means fewer than one pixel in 10,000 differs by more than 2 levels from the most common colour. A smooth gradient background counts as content.
- `check` paints every checked frame once, so its time grows with the duration; `--frames` and `--every` cut it. With `--every`, the last frame of the range is always checked, and pops and glitches compare samples, not neighbouring frames; a pop then names the two frames it falls between. `--snapshots` renders the composition a second time, at scale 1, up to the last finding. `strip` steps the frames it does not sample without painting them. `strip` refuses a sheet above 50 megapixels.
- `diff` compares decoded frames of equal size. A video cannot be compared with PNG images.
- `bench` times this machine's run. The numbers are not comparable across machines.

## Example

The review reel in `examples/features/check.tsx` shows each command with illustrative output. A single frame of it:

```sh
nsh-motion still examples/features/check.tsx -o frame.png --frame 150
```
