# Super Motion

Headless video for [Native Shell](https://github.com/SuperNSH/nsh) (NSH) apps, authored in TSX. Website: [supermotion.fyi](https://supermotion.fyi).

```sh
supermotion init demo
cd demo
supermotion render video.tsx -o out.mp4
```

A render compiles the TSX to QuickJS bytecode, steps the composition on an NSH engine with a pinned
clock, paints its view tree with Skia (on the CPU, or with Ganesh on the GPU; see `--renderer`), and
pipes straight RGBA frames to ffmpeg or the platform encoder. The worker count never changes a pixel.

Status: **in development**, with no release yet. It is tested on macOS; the Linux and Windows builds are tested by CI only.

## What it does

Each area has a page in [skills/supermotion/reference](skills/supermotion/reference).

| area | what is in it |
|---|---|
| Animation | springs, keyframes, easing, seeded noise, colour spaces, a generator timeline, motion blur ([animation](skills/supermotion/reference/api.md), [timeline](skills/supermotion/reference/api.md)) |
| Text | split and kinetic text, fit to a box, text on a path, highlighted code and terminals ([text](skills/supermotion/reference/blocks.md), [code](skills/supermotion/reference/blocks.md)) |
| Captions and voice | seven caption modes, SRT, VTT, Whisper and ElevenLabs input, speech synthesis and transcription with local tools ([captions](skills/supermotion/reference/audio-captions.md), [voice](skills/supermotion/reference/audio-captions.md)) |
| Shapes and morphs | SVG paths, hand-drawn marks, shared-element and text morphs ([shapes](skills/supermotion/reference/media-fx.md), [morph](skills/supermotion/reference/api.md)) |
| Charts, maps and diagrams | animated charts, a world map and globe, flow, org, Sankey and Gantt diagrams ([charts](skills/supermotion/reference/charts-geo.md), [geo](skills/supermotion/reference/charts-geo.md)) |
| 3D, Lottie and maths | lit 3D scenes with glTF models (animation clips and skins included) and extruded text, Lottie files, TeX formulas ([three](skills/supermotion/reference/three.md), [lottie](skills/supermotion/reference/media-fx.md), [tex](skills/supermotion/reference/blocks.md)) |
| Effects and transitions | `<Layer>` compositing, filters, WGSL effects, masks, particles, transitions and a camera ([effects](skills/supermotion/reference/media-fx.md), [transitions](skills/supermotion/reference/api.md)) |
| Media | video clips with speed, reverse and loop, animated images, mixing, spectrum and beat analysis, remote files and Google Fonts ([video](skills/supermotion/reference/media-fx.md), [audio](skills/supermotion/reference/audio-captions.md), [fonts](skills/supermotion/reference/review.md)) |
| Output | H.264, HEVC, ProRes, VP9, AV1, GIF, WebP, APNG, audio only, stills and sequences ([output](skills/supermotion/reference/review.md)) |
| Workflow | 20 templates, a browser studio with a timeline, checkpointed seek and a props form, one video per data row, layout checks, visual diffs, a 12-tool MCP server ([studio](skills/supermotion/reference/review.md), [data](skills/supermotion/reference/api.md), [review](skills/supermotion/reference/review.md)) |

## Speed

600 frames at 1920×1080, the time of the whole command, on a 16-core M3 Max with the default settings:

| composition | supermotion | Remotion 4 |
|---|---|---|
| a few moving boxes and a title | 1.1 s | 11.8 s |
| kinetic type, many moving parts | 2.2 s | 7.1 s |

The same two scenes were written for each tool; a different scene or machine gives a different ratio. A 3D scene with
shadows renders at about 50 fps. The painter count never changes a frame: CI compares the hashes of 1 and 4 painters.
To run a reproducible suite across scenes (`simple`, `kinetic`, `hold`, `blur16`, `4k`, `webgpu`, `three3d`) on each renderer (`--renderer cpu,auto,gpu`) with `--concurrency 1` vs default scaling, frame-hash verification and GPU-vs-CPU parity, see [bench/README.md](bench/README.md) (`python3 bench/run.py`) or `supermotion bench`.

## Install

```sh
cargo install --locked --git https://github.com/SuperNSH/supermotion supermotion
```

`--locked` builds with the repository's `Cargo.lock`. The NSH crates are pinned to 0.10.1 from crates.io, so a newer NSH does
not change this build until the pin is moved on purpose.

`ffmpeg` and `ffprobe` are runtime dependencies (not linked). They must be on `PATH`, or point `FFMPEG` and `FFPROBE` at the
binaries. macOS: `brew install ffmpeg`. Windows: `choco install ffmpeg`. They are needed for:

- `inspect` (ffprobe, or a composition frame's display list);
- `timeline` (scenes and clips);
- `capture` (a web page into `page.png`, `tokens.json` and `visible-text.txt`);
- `<Video>` clips, which are decoded with ffmpeg and ffprobe whichever encoder writes the video;
- `--encoder ffmpeg`, and `--encoder auto` while ffmpeg is installed;
- Opus audio clips on every platform, and Ogg audio clips on macOS;
- the audio of `preview --exact`, which ffmpeg muxes.

Without ffmpeg, `--encoder auto` writes with the platform's own encoder when it takes the codec: AVFoundation on macOS
(H.264, HEVC, HEVC with alpha to `.mov` only, and ProRes, with AAC audio), Media Foundation on Windows (H.264 and HEVC, MP4 only), or GStreamer on Linux
(H.264 and HEVC in MP4, VP9 in WebM with Opus audio, through `gst-launch-1.0`; it needs `gstreamer1.0-tools`,
`-plugins-good`, `-plugins-bad`, `-plugins-ugly` and `gstreamer1.0-libav`). On Windows and Linux the audio is decoded and
mixed in Rust at 48 kHz. Windows and Linux read Ogg Vorbis.

CI builds, tests and renders on Linux, macOS and Windows.

## Commands

### `supermotion init [dir] [--force] [--template NAME] [--format FRAME] [--style NAME] [--list]`

Writes `video.tsx`, `nsh.json`, `README.md` and `.gitignore` into `dir` (default `.`). Existing files
are refused unless `--force`. `--template` picks the starting composition: `blank` (default) or one of 19 more, which
[docs/templates.md](docs/templates.md) describes. `--list` prints each name with its length and a line on what it shows, and writes nothing. `--format` sets the frame: `16:9` (default, 1920 by 1080), `9:16` (1080 by 1920) or `1:1`
(1080 by 1080). `--style` starts the template in one of the ten art styles (`editorial-folio`, `risograph-cobalt`,
`atelier-bloom`, `neobrutal-zine`, `broadside-poster`, `signal-magazine`, `swiss-precision`, `drafting-vellum`,
`kinetic-broadcast`, `tactile-candy`); without it each template keeps its own default.

The starting compositions, as `supermotion init --list` prints them:

| Template | Length | What it shows |
|---|---|---|
| `blank` | 5 s | A title, six cards, a progress bar and an overlay scene |
| `captions` | 11 s | Timed captions read from an SRT script |
| `explainer` | 14 s | A title, a three-step timeline, a browser with a click and an end screen |
| `chart` | 12 s | Bars that grow in turn, with a stat and an end screen |
| `social` | 14 s | A post, a chat, a notification and a testimonial in the safe margins |
| `product` | 13 s | A logo, a device with a click, a quote and an end screen |
| `podcast` | 16 s | An audiogram from src, or a procedural wave, with karaoke captions |
| `quote` | 7 s | A pull quote that rises word by word, with its author |
| `countdown` | 8 s | A launch countdown ring that turns into a live title |
| `listicle` | 18 s | A top-five list whose rows reveal and fill in turn |
| `news` | 16 s | A channel bug, lower thirds for three stories and a ticker |
| `quiz` | 15 s | A question with a draining timer, then the answer and why |
| `code` | 16 s | A code walkthrough: a morphing listing, a terminal and an outro |
| `changelog` | 14 s | Release notes: a version, dated changes and a call to action |
| `stats` | 14 s | A year in review: three counting numbers and a closing line |
| `bar-race` | 10 s | A race chart whose leaders re-rank as their values cross |
| `lyrics` | 12 s | Kinetic type: lines on hard colour cuts, each with its own motion |
| `event` | 12 s | An invitation with the name, date, place and a QR code |
| `pitch` | 18 s | A five-slide startup deck with push transitions |
| `showreel` | 15.4 s | Fifteen cuts, each with its own transition and backdrop |

### `supermotion render <entry> -o <out>`

| flag | default | meaning |
|---|---|---|
| `-o, --out` | required | Output file; `.mp4`, `.mov`, `.mkv`, `.webm`, `.gif`, `.webp` or `.apng` for video, or `.wav`, `.mp3` or `.m4a` for sound alone. |
| `--composition ID` | first | Which `<Composition>` to render. |
| `--codec` | `h264` (`gif`/`webp`/`apng` from extension) | `h264`, `hevc`, `hevc-alpha` (macOS, keeps transparency: `.mov` with either encoder, `.mp4` with ffmpeg only), `prores-proxy`, `prores-lt`, `prores-422`, `prores`, `prores4444`, `vp9`, `av1`, `webp`, `apng`, `gif`. |
| `--crf N` | codec default | Quality for x264, x265, VP9 and AV1. VideoToolbox ignores it (see Limits). |
| `--bitrate 12M` | - | Bitrate; wins over `--crf`. `12M`, `8000k` or bps. |
| `--hardware` | `auto` | `auto`, `software`, `videotoolbox` (ffmpeg on macOS). `auto` takes x264 for H.264 on 8 or more cores, where it is faster, and VideoToolbox for HEVC and on smaller Macs. The native Windows and Linux encoders take `auto` and `software`. `hevc-alpha` takes `auto` or `videotoolbox` only. |
| `--encoder` | `auto` | `auto` uses ffmpeg when it is installed, else the native encoder if `FFMPEG` is unset, the codec has one on this platform and `--hardware` is `auto` (otherwise the render fails and asks for ffmpeg). `ffmpeg` and `native` (macOS: H.264, HEVC, ProRes 422 HQ and 4444, and HEVC with alpha to `.mov`; Windows: H.264, HEVC; Linux: H.264, HEVC, VP9); `null` (hidden) drains frames without invoking an encoder to benchmark render throughput. |
| `--frames SPAN` | whole | Render only these frames, both ends included: `A-B` (frames), `1.5s..4s` (seconds), `10%..50%` (percent), `90..` (to the end) or `..end` (from the start). See `skills/supermotion/reference/api.md`. |
| `--timeout SECONDS` | `30` | How long a `delayRender` may hold a frame, and a `calculateMetadata` may take to resolve, before the render fails. |
| `--concurrency N` | `min(8, cores)` | Painter threads, 1–256. |
| `--scale F` | `1` | Device pixels per point; `0.5` is a half-resolution preview. |
| `--size SPEC` | - | Output size `720p`, `1080p`, `4k` or `WxH` keeping proportions; conflicts with `--scale`. |
| `--draft` | off | Half size (rounded to even pixels for 4:2:0) and fastest software encoder settings. |
| `--fps N` | composition's | Overrides the composition's fps. The number of frames stays, so the video gets shorter or longer, and `useVideoConfig().fps` is N. |
| `--props JSON` | - | A JSON object merged over the composition's `defaultProps`, or `@file.json` to read it from a file. |
| `--frame-hashes PATH` | - | Write a blake3 hash of every frame's RGBA, for determinism checks. |
| `--timings PATH` | - | Write JSON stage timings (`bundle_ms`, `audio_prepass_ms`, `step_ms`, `paint_ms`, `encode_ms`, `total_ms`) and frame/cache counts to `PATH`. |
| `--cache [DIR]` | `.supermotion/cache/segments` | Reuse and store blake3-keyed encoded segments across `--segments` renders in `DIR`. |
| `--motion-blur N` | off | Average N sub-frames per frame, 1–64. Overrides the composition's `motionBlur`. |
| `--shutter DEG` | `180` | Shutter angle for `--motion-blur`: above 0, at most 360. Needs `--motion-blur`. |
| `--segments N\|auto` | off | Encode N segments concurrently via ffmpeg and join with stream copy (software H.264, HEVC, VP9, AV1). |
| `--preset`, `--tune`, `--gop`, `--max-rate`, `--pixel-format`, `--audio-bitrate`, `--loop-count`, `--muted`, `--system-fonts` | codec defaults / off | Fine-grained encoder tuning, pixel formats, looping, muted video and installed fallback fonts. See `skills/supermotion/reference/review.md`. |
| `--allow-network` | off | Downloads `http(s)` media (images, clips, sounds, animated images, font files and kit file reads) and Google Fonts into the content cache, once per URL. Also on `still`, `frames`, `strip`, `check`, `bench`, `preview`, `batch`, `timeline`, `inspect`, `compositions` and `audio analyze|at`. See `skills/supermotion/reference/review.md`. |
| `--allow-private-network` | off | Lets remote sources reach private, loopback and link-local addresses. Needs `--allow-network`. |
| `--quiet`, `--json` | off | Suppress progress output, or print one NDJSON status/result object per line to stdout. |

The final line is always a summary: frames, painted/held counts, wall time and output fps.

Video renders are written to `out.partial-<pid>.mp4` (the process id keeps two renders apart) and renamed to
`-o` only when the render completes, so a failed or interrupted render leaves an existing file untouched. A
finished video whose rename fails is kept under the partial name, which the error names.

Ctrl-C stops `render`, `still`, `frames` and `preview --video` between frames. It removes the partial video, prints
`interrupted` and exits with status 130; PNGs already written by `frames` stay. SIGTERM and SIGHUP stop a render the
same way. The first Ctrl-C prints a hint; a second one exits at once. Ctrl-C in the terminal running `preview` (no
`--video`) also closes the preview window.
A Ctrl-C that arrives after the render has handed its last frame to ffmpeg does not stop it: the video
finishes and is kept, unless ffmpeg stalls while finishing. A process killed with SIGKILL can leave an
`out.partial-<pid>.mp4` behind; that file is safe to delete.

### `supermotion still <entry> -o out.png|out.jpg|out.webp [--frame TIMES] [--scale F] [--crop x,y,w,h] [--ids]`

`--frame` takes a frame, a time, a percent, `end`, a `<Sequence>` scene or a scene offset (`120`, `3.2s`, `1:05.5`, `50%`, `Intro`, `#2`, `Intro@1.2s`); a comma-separated list writes `out-00012.png` and so on, one per frame. Without `--scale`, `--size` or `--draft`, `--crop` is in composition pixels and renders zoomed to about 960 pixels wide. `--ids` draws a numbered box over each text and image of a PNG and prints what each number is. The grammar is in [review](skills/supermotion/reference/review.md).

Renders one composition frame: a lossless PNG (alpha kept), a JPEG for `.jpg`/`.jpeg`, or a WebP for `.webp` (other extensions are refused). `--quality 1–100`
(default 90) sets JPEG and WebP quality and is ignored for PNG. `--crop x,y,w,h`, `--size`, `--draft`, `--motion-blur`, `--shutter`,
`--composition`, `--props`, `--fps`, `--timeout`, `--system-fonts` and `--json` work as expected.

### `supermotion frames <entry> -o <dir> [--frames SPAN] [--scale F]`

Renders a frame sequence (`frame-00000.png` by default, zero-padded, named by composition frame). `--image-format jpeg|webp` (alias `--format`) `--quality N`
writes JPEG (composited over black) or WebP instead; `--every N` samples every Nth frame and `--frame-pattern` customizes file names (`shot-%04d.png`). `--frames`, `--timeout`, `--size`, `--draft`, `--motion-blur`, `--shutter`, `--composition`, `--props`, `--fps`, `--system-fonts` and `--json` are supported.

### `supermotion strip <entry> -o sheet.png [--every SPAN | --count N | --at TIMES] [--frames RANGE] [--crop x,y,w,h] [--cols N] [--scale F] [--onion]`

Writes a PNG contact sheet labelled with each frame number and timestamp (up to 256 frames, 1–16 columns, default `--count 12 --cols 4 --scale 0.25`). `--onion` (`review::strip_with` and MCP `strip` `onion: true`) composites up to 3 prior sampled frames at decaying alpha onto each tile to show motion across frames. `--frames Intro` samples one scene; `--at 0s,Intro@50%,end` shows exact times; `--crop` keeps one part of each thumbnail.

### `supermotion check <entry> [--scale F] [--json] [--frames RANGE] [--every DUR|N] [--fail-on warning] [--safe-area] [--caption-zone [PCT]] [--snapshots DIR]`

Renders at reduced scale (default `0.25`) and flags clipped, tiny or overlapping text, low contrast (with a `suggestedColor` that passes), text shown too briefly to read, NaN or infinite values in the display list, blank or frozen spans, localized pops and one-frame glitches (with `--crop x,y,w,h`), missing glyphs, audio that is unreadable, silent or off the video's length, and native views the render leaves unpainted (`MOTION_E*` / `MOTION_W*`). Most findings carry a `fix` line naming the change that clears them. `--safe-area` and `--caption-zone` add the title-safe and caption checks; `--snapshots DIR` writes a cropped PNG of each finding. `--renderer`, `--system-fonts` and `--timeout` work as in `render`. Exits 1 when any error is found, or any finding with `--fail-on warning`.

### `supermotion timeline <entry> [--composition ID] [--props JSON] [--json]`

Prints the size, frame rate and length, each `<Sequence>` scene (number, name, frame and second range) and each `<Audio>` and `<Video>` clip (path, range, gain, pan, rate).

### `supermotion capture <url|file.html> -o <dir> [--width 1440] [--height 2600] [--browser PATH] [--timeout 30]`

Loads the page in headless Chrome, Chromium or Edge (`CHROME`, then the search path, then the usual install places), or in `agent-browser` when no browser is found, stops any browser step that runs past `--timeout` seconds, and writes `page.png` (the viewport, clamped to 320–3840 by 240–8192), `tokens.json` (title, URL, colours, font families, h1–h3 headings, button and link labels) and `visible-text.txt`. Colours and fonts come from the page's `<style>` blocks, `style` attributes, `theme-color` and Google Fonts links, not from external stylesheets.

### `supermotion diff <a> <b> [--threshold F] [-o diff.png]`

Compares two video files, two directories of numbered PNG frames, or two single `.png` stills frame by frame. Exits 1 when any frame drops below `--threshold` (default `0.98`) or has no pair, and writes `A | B | difference` to `diff.png` when differing frames exist.

### `supermotion bench <entry> [--concurrency 1,2,4,8] [--scale F]`

Renders a composition across multiple painter counts after one warm-up run and reports elapsed time, output fps, painted frames and held frames. For the cross-scene benchmark harness (`simple`, `kinetic`, `hold`, `blur16`, `4k`, `webgpu`, `three3d`), run `python3 bench/run.py` ([bench/README.md](bench/README.md)).

### `supermotion compositions <entry> [--json]`

Lists each composition's id, size, fps, duration and seconds, and a `props:` line for each props schema.

### `supermotion batch <entry> --data rows.jsonl|rows.json|rows.csv -o "out/{id}.mp4" [--skip-existing] [--keep-going] [--composition ID] [--scale F] [--json]`

Renders one video per data row, each row's fields as the props of one composition render. `-o` names the output: the
directory stays, and `{id}` (the row's `id`, or its position) and `{index}` (its position) fill the file name. Rows
render one after another; the batch stops at the first failed row unless `--keep-going` is given, and `--skip-existing`
leaves out a row whose video exists. Exit status is 0 when every row rendered or was skipped, 1 when a row failed, and
130 when interrupted. The data formats, the file-name rules and the `--json` lines are in `skills/supermotion/reference/api.md`.

### `supermotion doctor [--json]`

Checks ffmpeg and ffprobe, the encoders the renders use, the platform's native encoder, the fonts, a GPU adapter, the
painter count, the speech engines and the transcribers. A failed check exits 1; a warning does not.

### `supermotion voice SCRIPT -o voice.wav`

Synthesises a `.txt`, `.md` or `.json` script into one 48 kHz mono 16-bit WAV and the timings JSON that `<Narration>` reads. Options: `--voice NAME`, `--rate WPM`, `--engine auto|say|espeak|piper|powershell|command`, `--command "tool {text} {out}"` (run without a shell) and `--timings voice.json`. Each scene uses the platform's tool (`say` on macOS, `espeak-ng`, PowerShell on Windows) and is cached in `.supermotion/voice-cache`. The word times are estimates. The skill page `reference/voice.md` has the details.

### `supermotion voices`

Lists the voices of each speech engine found on this machine.

### `supermotion transcribe AUDIO -o captions.json|.srt|.vtt`

Writes word-timed captions from an audio file with whisper.cpp (`whisper-cli`, with `--model PATH` to a ggml model), openai `whisper`, or `--command "tool {audio} {out}"`, which writes whisper-style JSON to `{out}`. `.json` keeps the words; `.srt` and `.vtt` write cues.

### `supermotion fonts list [dir] [--json]` and `supermotion fonts add <family> [--json]`

`fonts list` prints each font file's family and path in `fonts/` (or `dir`). `fonts add <family> [--weights 400,700] [--italic] [--dir fonts]` downloads a Google Font's TrueType files into `fonts/` and prints the page that shows its licence; `--italic` also downloads the italic faces. Both accept `--json` (`dir`/`fonts` for `list`, `family`/`dir`/`files`/`licence` for `add`). See `skills/supermotion/reference/review.md`.

### `supermotion cache info [--json]` and `supermotion cache clear [--json]`

The content cache holds the downloaded remote files, in `.supermotion/cache/media` (or the folder `SUPERMOTION_CACHE` names); `--cache` on `render` stores encoded video segments separately under `.supermotion/cache/segments`. `info` prints the media cache folder, file count and size; `clear` deletes the downloaded media files. Both accept `--json`.

### `supermotion mcp`

Serves twelve tools as JSON-RPC 2.0 over stdin and stdout, for an AI agent:

- `compositions`, `still`, `render`, `skill`
- `strip` (contact sheet PNG, with optional `onion: true` for prior-frame onion-skin trails)
- `check` (layout, overlap, contrast with `suggestedColor`, reading time, safe area, blank/frozen spans, pops, glyphs and audio diagnostics; `frames`, `every`, `failOn`, `safeArea`, `captionZone`, `snapshots`)
- `timeline` (scenes with frame and second ranges, audio and video clips)
- `diff` (compares two `.png` stills, PNG directories, or videos)
- `inspect` (returns composition metadata, studio `tracks`, `texts`, `displayListHash`, `itemCount`, the nested display-list tree and, with `elements: true`, element boxes at a frame; `frame` takes a time or scene such as `Intro@end`)
- `doctor` (checks ffmpeg, encoders, fonts, GPU, painters, speech and transcription)
- `audio_analyze` (EBU R128 loudness, peaks, clipping, silences and per-sequence loudness of a mix or file, with an optional waveform PNG) and `audio_at` (the clips playing at given times)

Paths must stay inside the working directory. Unknown arguments are refused (`additionalProperties: false`).

`--json` on `render`, `still`, `frames`, `compositions`, `inspect`, `timeline`, `capture`, `batch`, `check`, `doctor`, `fonts list|add`, `cache info|clear` and `audio analyze|at|beats` prints one JSON object per line on
stdout, each result with `"type": "result"` and its `command` (`check` adds `passed`), as the MCP tools return it; a failure prints an `error` line with its `code`. Other messages go to stderr.

### `supermotion audio analyze|at|beats`

`audio analyze <entry-or-file>` reports integrated loudness, loudness range, momentary and short-term maxima, sample and true peak, clipped samples, silent ranges and each `<Sequence>`'s loudness; `--waveform out.png` draws the mix. `audio at <entry> Intro@50%,1:05.5,90,end` lists the clips playing at those times (the same time grammar as `still`) with their file time, gain, duck, rate and pan. `audio beats <file>` prints tempo, beats and onsets. All take `--json`. See `skills/supermotion/reference/audio-captions.md`.

### `supermotion skill [AREA] [-o SKILL.md] [--force]`

Prints the guide that teaches an AI coding agent to make videos, or writes it to a file, such as
`.claude/skills/supermotion/SKILL.md` in your project.

### `supermotion inspect <video|entry.tsx>`

For a video, prints ffprobe's codec, size, pixel format, frame rate, decoded frame count, BT.709 tags and whether
there is audio. For a `.tsx`, `.ts`, `.jsx` or `.js` entry (or an app directory), prints one frame's tracks, texts and
display-list tree; `--frame` takes a time or scene, `--elements` adds each visible text and image box, and `--json`
prints the same object as the MCP `inspect` tool.

### `supermotion preview <entry>`

Opens the composition in a native window that plays it live, through `nsh run`. The `nsh` command is the one the
`NSH` variable names, or the newest by `nsh --version` among `~/.local/bin`, `~/.nsh/bin` and `PATH`, in that order
for a tie, so a Homebrew 0.4.0 no longer shadows a 0.9.0 in `~/.local/bin`. Without one, the command stops and prints
the install line.

- Play, pause, scrub, previous and next frame, jump to start and end, in and out points, loop, rates of 0.25, 0.5,
  1 and 2, and a composition picker when the entry has more than one.
- Keys: Space plays or pauses; Left and Right step a frame (Shift: ten), or nudge the selected layers by a pixel
  (Shift: ten) when there is a selection; Up and Down nudge the selected layers by a pixel (Shift: ten); Home and End;
  `i` and `o` set the in and out points; `l` toggles loop; the studio adds `v` `t` `r` `b` `h` `c` for the tools, `m` for
  a marker, `Cmd/Ctrl+Z` for undo and `Cmd/Ctrl+Shift+Z` or `Cmd/Ctrl+Y` for redo, `Cmd/Ctrl+D`, `C`, `V`, `A`, `S`,
  `Cmd/Ctrl+Shift+K` to split at the playhead, `Backspace` or `Delete` to delete the selection, `Escape` to deselect and
  pick the Select tool, `[` `]` to reorder, `1`–`4` for the sidebar tabs, `f` Fit, `Cmd/Ctrl+0` and `Cmd/Ctrl+1` to
  zoom to 100% and 50%, `g` grid, `s` safe areas, and `?` (`Shift+/`) for the shortcuts overlay.
- Saving a file reloads the window and keeps the playhead. The preview lives inside your app: `.supermotion/` holds
  its modules and one `preview-<hash>.tsx` entry per preview, and the app's `nsh.json` gets two aliases the first
  time (or is created) plus the capabilities the studio and the preview run under: `fs` read and write `.` in the
  app, `process.execute` `supermotion`, and `clipboard` and `audio` (declaring any capability drops the rest). An existing `capabilities` keeps its entries and layout and gains only the
  missing ones. The `preview-<hash>.tsx` entry opens with `globalThis.__superMotionStudioPaths = { entry, sidecar, fontsDir }`,
  the paths of the entry, of its `<entry>.studio.json` and of `.supermotion/fonts/`, where the preview writes the renderer's
  bundled fonts (Inter, JetBrains Mono, Newsreader, Oswald, Space Grotesk) for the studio to register, so the stage sets text in
  the fonts the render uses. The `nsh run` child gets the directory of the running `supermotion` first in `PATH`, so Export MP4
  finds `supermotion` by name however the preview was launched. The preview writes a `.gitignore` into
  `.supermotion/`, so git ignores that directory; `init` also lists it in the project's `.gitignore`.
- Audible composition tracks are pre-mixed into `.supermotion/audio/preview-<hash>-<idx>.wav` (via ffmpeg when installed, or the built-in 48 kHz WAV mixer) and played in sync through NSH's `AudioPlayer`, with a Sound/Muted button and volume slider in the transport (0.5x–2x playback rates; outside that range audio pauses). Host-side `PreviewAudioPlayer` also supports `afplay` and `ffplay`.
- The window is the native studio. A two-row top bar holds the composition picker, Undo and Redo, Fit / 50% / 100%
  zoom, Grid, Safe, Save, Copy TSX and the shortcuts overlay, then the tools (`V` Select, `T` Text, `R` Shape, `B`
  Badge, `H` Hand, `C` Razor) and the Add strip (Title, Subtitle, Lower third, Pill, Shape, Arrow: one click drops a
  styled layer at the playhead, one undo step removes it), beside the sidecar status. The stage shows the composition
  live with the overlay layers drawn over it in composition pixels, their keyframes, easings and in/out transitions
  evaluated at the playhead, images by their project path and fit, gradient fills, blend modes, blur and backdrop blur
  included; layers are selected by click (Shift extends), moved and resized with the 8-handle gizmo,
  rotated from its stem, snapped by their drawn edges (scaled or rotated) to the stage centre, edges and the other
  layers (Alt bypasses), placed by a click with the Text, Shape or Badge tool, and panned with the Hand tool;
  Ctrl-wheel zooms around the pointer. The dock holds the transport in two rows (Start, steps, Play, End, Loop, rates,
  in and out points, Split at the playhead, markers; then the timeline zoom with Fit, sound when the composition has
  audio, and the tabular timecode, which never leaves the window at any width from 960 up), a ruler with the amber
  in/out range and clickable markers (`+ Marker` and `M` toggle one at the playhead, Alt-click deletes one), and a
  track per composition, `<Sequence name>` and overlay layer with eye and lock toggles, clips colour-coded by kind
  (text amber, shapes violet, badges green, images mint, sequences teal): a clip drags to move, its edges trim, the Razor tool or
  Split splits at the playhead, transition strips (amber in, cyan out) and per-property keyframe diamonds show on the
  clip. The sidebar has Style (text and presets, fonts, weight, style, transform, decoration and max width, shape,
  fill, or the stroke a line or arrow draws with, radius, padding, shadow, transform, timing, an image's file, fit,
  radius and stroke, then blend, blur and backdrop blur), Motion (keyframes per property with easings, in and out
  transitions, every control disabled for a locked layer), Layers (topmost first: reorder, lock, hide, align) and
  Project (composition, frame metadata, sidecar path and status, Save, Copy TSX, Export MP4, a TSX preview, preview
  toggles). A gradient fill is the one field the window shows but does not edit: it reads as a gradient with its
  angle and stops, and "Use a colour instead" or any swatch replaces it. Layers and markers are saved to
  `<entry>.studio.json` beside the entry, the file `render --studio` reads, under the same limits as the browser
  Studio's (1024 layers, 512 keyframes per property, keyframes inside the clip, 2 MiB per composition, the size of the
  edit the browser Studio accepts); a sidecar the browser Studio wrote opens as it is (images, gradients, blend, blur,
  backdrop blur, text style, markers) and Save keeps every field. While a sidecar is still loading or fails to load,
  Save and Export MP4 are off and the status line says so, so the file that could not be read is never written over;
  Copy TSX still works. Save and Export MP4 are off while a Save is writing too, and `Cmd/Ctrl+S` does nothing
  then, so one Save is in flight at a time; Export waits for the one in flight, then saves and renders. A
  composition past 2 MiB, counted in UTF-8 bytes, fails to load the same way, and Save refuses an edit that would
  push a composition past it: nothing is written, and the status line names the composition.
  An edit made while a Save is writing is not marked saved, and neither is an undo, a delete or a marker removed
  meanwhile: the window is judged against the file the Save wrote, so the status line reads `Saved <sidecar file>,
  except the changes made while it was saving` while the two differ and no edit has followed, `Unsaved changes`
  after the next edit, `Saved` once an undo brings the window back to the file's content, and the next Save writes
  the window.
  Export MP4 runs `supermotion render --studio --renderer gpu` into `out/<composition>.mp4` beside the entry. The
  stage, that painter and the copied TSX draw a layer the same way (a badge grown to its text, one clip formula per
  transition edge on both edges of a clip, a line's or arrow's caps flush with the box under a clip transition, an
  image clipped to its box and border, a gradient's angle and stops, a layer's blur added to its blur transition) and
  differ only in anti-aliasing, except a badge's slide: the painter measures the grown plate and slides over it, the
  stage and the copied TSX grow the plate by layout and slide over the stored box.
  Copy TSX writes what the Rust `to_tsx` writes for the same sidecar, byte for byte
  (`crates/supermotion/tests/fixtures/studio/export-parity.tsx` is both exporters' output for `export-parity.studio.json`),
  except a badge, whose plate it grows by layout (`minWidth`/`minHeight`) where the Rust export writes the measured size.
  Every edit is one undo step: a drag, a preset, a split, or a typing session in any
  text field (Enter or the next edit ends it). The window is at most 1280×800 points, the stage taking the room a
  300-point sidebar, an 84-point top bar and a 286-point dock (two transport rows, six track rows) leave it; a
  1920×1080 entry opens at 1015×800. The sidecar takes the `easeIn` easing and the `slideDown` and `slideRight`
  transitions beside the others. The state machine is `tsx/native-studio-state.ts` (pure), modelled in
  `docs/specs/native_studio.tla` and checked after every transition by `crates/supermotion/tests/studio/state.test.tsx`.

`supermotion preview <entry> --target <macos|linux|windows|web>` opens the preview in NSH's host for that platform (`nsh run
--target`) instead of a window on this desktop; without `--target` nothing changes. `--window-size` goes to the desktop
targets only. `--target web` serves the preview as a page, at the address nsh prints; `--port N` picks its port (`0`
picks a free one). The page is reachable from the local network while it runs, not only from this machine, since nsh
prints a network address as well. The first run installs NSH's web component, which nsh does itself. `--target` cannot
be combined with `--video`, and `--port` goes with `--target web` or `--exact`. Ctrl-C stops it, and saving a file
reloads the page.

`supermotion/player` resolves through those aliases (`.supermotion/supermotion/player.tsx`) or, in an app that installs
the `supermotion` package, through its `exports`. A project from `supermotion init` names module files that exist only
after the first `supermotion preview`: renders are unaffected (they use their own copies), but `nsh run` on the entry
needs that preview first.

`supermotion preview <entry> --video [--watch] [--scale F] [--composition ID] [--props JSON] [--quiet] [--system-fonts] [--motion-blur N]` renders a
half-scale H.264 MP4 instead (VideoToolbox when available) to the system temp directory and opens it with `open` (macOS),
`xdg-open` (Linux) or `start` (Windows). `--watch` polls the entry's directory and re-renders when a file changes.

**Legacy and deprecated (no longer maintained):** `supermotion preview <entry> --exact [--port N] [--host ADDR] [--no-open] [--composition ID] [--scale F] [--props JSON]
[--system-fonts] [--motion-blur N]` serves the old web studio on 127.0.0.1 and prints a deprecation warning to stderr.
Only the native studio (`supermotion preview`) is maintained going forward. Every frame the page shows is painted by the same
engine, scene and painter as a render, so it is the video's picture; fonts, shadows and gradients in the native window
above can differ slightly. It needs no `nsh` binary.

- Saving a source file rebuilds it (after 100 ms without changes) and keeps the playhead. A failed build shows its code
  and message over the last good frames.
- The page has the window's controls: play, scrub, steps, in and out points, loop, rates, a composition picker and a
  zoom picker (Fit, 50, 100, 200 %). `?` opens the page's own key list.
- The page is also a Studio editor. The top bar's tools are Select (`V`), Text (`T`), Shape (`R`), Hand (`H`) and Razor
  (`C`); its Text, Shape, Badge and Image buttons add Studio layers (text, badge, rect, ellipse, triangle, star, line,
  arrow, and images from the project), and the Text and Shape menus hold presets: Title, Subtitle, Caption, Lower third,
  Pill, and Card, Glass card, Ellipse, Arrow, Line, Logo. A selected layer gets an 8-handle gizmo on the canvas, and
  `Enter` edits a text or badge layer in place. The Edit tab has its fields: fill, stroke and gradient (rect and badge),
  blend, blur, backdrop blur, shadow, transform, timing, keyframes with five easings, and in and out transitions (fade,
  slides, scale pop, blur, wipe, circle iris).
- Studio layers are clips in the timeline, above the TSX tracks and tinted by kind: drag to move, drag between rows to
  reorder, drag an edge to trim, `S` or the razor splits at the playhead, with snapping, markers (`M`), keyframe lanes
  and transition badges. The inspector's tabs are Edit, Props & Theme, Layers (the Studio layers, a history list and the
  paused frame's display list) and QA & Export.
- Every edit is posted to `/api/edits`, which keeps a document per composition and holds its undo and redo stacks
  (`/api/edits/undo`, `/api/edits/redo`). Save writes them to `<entry>.studio.json` next to the entry; `render`, `still`
  and `frames` paint those layers when given `--studio <entry>.studio.json`. Copy TSX puts the same layers on the
  clipboard as a TSX module. The QA & Export tab's check paints with the Studio layers, and its render dialog goes
  through the same document.
- The server refuses a request whose Host, Origin or `Sec-Fetch-Site` names another site (403), a POST that is not
  JSON (415), a body over 2 MiB on the edit routes or 64 KB on the others (400, before it is read), and an image source
  (400) or output path (403) outside the project. A frame request that a newer one supersedes, or that a rebuild leaves on an old version or a retired stage, is answered with 204 and `Retry-After`.
- Frames are JPEG (quality 85), or PNG for a composition with a translucent background. `?format=png` asks for PNG.
- The server accepts only the Host names `127.0.0.1` and `localhost` on its port, and sends no CORS headers.
  `--host 0.0.0.0` (or a LAN address) serves the network: it prints the LAN URL too and also accepts an IP address as
  the Host, never a name. Anyone who can reach the port can render and save props into the project.
- `--system-fonts` and `--motion-blur N` (1 to 64 sub-frames at a 180 degree shutter) paint the frames, the inspector
  and the studio's renders the way `render` paints with the same flags.
- Sound bars in the timeline draw the mixed audio's waveform (`/api/waveform`), and Filmstrip shows twelve thumbnails
  painted at 0.15 scale along the ruler.
- The Layers tab lists the display list of the paused frame (`/api/inspect`). Inspect (`Y`) turns a click on the
  frame into a pick: the last-painted layer under the pointer is highlighted, listed, and posted to `/api/selection`,
  where a tool can read it with a GET.
- Save props writes the form's props as JSON to `<entry dir>/<composition>.props.json`, or to the `--props @file`
  file. Render renders the composition to a path inside the project (`out/<id>.mp4` by default) as H.264, HEVC,
  ProRes 4444, GIF or WebP, at full, half or quarter size, draft or not, all frames or the in-to-out range; the page
  shows its progress and offers the file. One render runs at a time. Paths that leave the entry's directory, through
  `..`, an absolute path or a symlink, are refused.
- The stage keeps a pool of up to 8 engine checkpoints (built incrementally while idle for compositions longer than
  32 frames) and an in-memory cache of recently stepped display lists (64 MiB / 512 entries, capturing a 16-frame
  lookbehind window on backward seeks), so scrubbing backwards seeks from the nearest checkpoint or repaints the cached
  display list directly rather than restarting from frame 0, while remaining bit-identical to forward playback. While the
  page is idle, the server prefetches the 30 frames after the last one.
- One tab at a time is meant. Two pages on one composition take turns: each one's newest request supersedes the
  other's, so both can see frames answered with 503 for as long as both are open.
- Audio is mixed once per version by ffmpeg and played by the page at 1x; other speeds are muted.
- Ctrl-C stops the server and exits with status 130.

### `supermotion dev <entry> [--frames N] [--select ID]`

Prints the registered compositions and the texts each frame commits, as JSON. The driver's debug
view; it does not paint.

## Errors

A failed command prints `supermotion:` and the error's code and message, such as `ERR_MOTION_INVALID: ...`. A flag the command
does not take is a usage error (exit 2). Other failures exit 1, and an interrupt exits 130.

| code | when |
|---|---|
| `ERR_MOTION_BUNDLE` | the TSX entry does not bundle or compile |
| `ERR_MOTION_ENGINE` | the engine fails to start, step or settle, or the app reports an error |
| `ERR_MOTION_COMPOSITION` | no composition, a duplicate or unknown id, or an invalid composition prop (a bad `background`, an `<Audio>` clip that fails) |
| `ERR_MOTION_FRAME_ORDER` | frames are stepped out of order instead of from 0 |
| `ERR_MOTION_METADATA` | a `calculateMetadata` throws or returns a value that breaks its rules, or does not resolve within `--timeout` |
| `ERR_MOTION_DELAY_RENDER` | a `delayRender` handle, or the ready hook, is still open after `--timeout` (30 s by default) |
| `ERR_MOTION_IO` | reading or writing a file failed |
| `ERR_MOTION_INVALID` | a render job cannot run as given: a bad scale, frame range or audio source |
| `ERR_MOTION_CANCELLED` | the render was stopped (Ctrl-C, SIGTERM, SIGHUP or a cancel handle) |
| `ERR_MOTION_RUNNER` | an app's Rust runner cannot be written, built or started |
| `ERR_MOTION_BATCH` | one or more rows of a `batch` failed; the rows that rendered are kept |
| `ERR_MEDIA_FFMPEG_NOT_FOUND` | ffmpeg is not found; set `FFMPEG` or put it on `PATH` |
| `ERR_MEDIA_FFMPEG_FAILED` | ffmpeg exited with an error; the message carries its status and the end of its stderr |
| `ERR_MEDIA_FFPROBE_NOT_FOUND` | ffprobe is not found; set `FFPROBE` or put it on `PATH` |
| `ERR_MEDIA_FFPROBE_FAILED` | ffprobe failed on a file |
| `ERR_MEDIA_INVALID_CONFIG` | the encoder configuration cannot run, such as a codec the native encoder lacks |
| `ERR_MEDIA_INVALID_FRAME` | a frame does not match the encoder's size |
| `ERR_MEDIA_IO` | a file or pipe of the encoder failed |
| `ERR_MEDIA_WRITER` | the frame writer was given a frame out of order, or it stopped |
| `ERR_MEDIA_PNG` | a PNG could not be encoded |
| `ERR_MEDIA_JPEG` | a JPEG could not be encoded |
| `ERR_MEDIA_NATIVE` | the platform's native encoder failed or stalled (on macOS, no input for 120 s) |
| `ERR_MEDIA_NO_VIDEO_STREAM` | a `<Video>` file has no video stream |
| `ERR_MEDIA_AUDIO` | an audio clip cannot be read; the message names the file |
| `ERR_RENDER_IMAGE_DECODE` | an image could not be read or decoded |
| `ERR_RENDER_FRAME_SIZE` | a frame buffer does not match the display list's size |
| `ERR_RENDER_FRAME_TOO_LARGE` | a frame is too large for this machine's memory |
| `ERR_RENDER_SURFACE` | Skia could not create a surface of that size |
| `ERR_RENDER_READBACK` | Skia could not copy the painted frame out |
| `ERR_RENDER_FONTS` | the display list uses more fonts than the painter has registered |
| `ERR_RENDER_SHADER` | a shader could not draw: no GPU adapter, or the GPU refused the program |
| `ERR_RENDER_GPU_VIEW` | a GPU view could not draw: no GPU adapter, or its renderer refused or panicked |

`preview --exact` answers a failed request with these codes in its body:

| code | status | when |
|---|---|---|
| `ERR_EXACT_BAD_REQUEST` | 400 | a malformed request, a body on a route that takes none or none on a route that needs one, a body over its route's limit (64 KB; 2 MiB on `/api/edits` and `/api/edits/export-tsx`), props that are not a JSON object, a Studio document or check request that does not parse, a `format` other than png or jpeg, a `hide` list that is not up to 16 layer ids, a bucket count outside 1 to 4096, or a render request with a codec, extension, size, scale or frame range it cannot take |
| `ERR_EXACT_METHOD` | 405 | a method the route does not take: only GET, and POST to `/api/props`, `/api/props/save`, `/api/selection`, `/api/render`, `/api/render/cancel`, `/api/edits`, `/api/edits/undo`, `/api/edits/redo`, `/api/edits/save`, `/api/edits/export-tsx`, `/api/check` and `/api/check/cancel`, are served |
| `ERR_EXACT_FORBIDDEN_HOST` | 403 | the Host header is not `127.0.0.1` or `localhost`, or, with `--host` on the network, an IP address |
| `ERR_EXACT_OUTSIDE_PROJECT` | 403 | a render output or a props file is outside the entry's directory |
| `ERR_EXACT_BUSY` | 409 | a render or a check is already running, or the render output exists and the request did not pass `overwrite` |
| `ERR_EXACT_CONTENT_TYPE` | 415 | a POST is not sent as `application/json` |
| `ERR_EXACT_FORBIDDEN_SITE` | 403 | the request comes from another site, or its Origin header names another host |
| `ERR_EXACT_NOT_FOUND` | 404 | no route, composition or version |
| `ERR_EXACT_FRAME_RANGE` | 404 | the frame is outside the composition |
| `ERR_EXACT_NO_AUDIO` | 404 | the composition has no audio |
| `ERR_EXACT_RANGE` | 416 | the requested audio range cannot be served |
| `ERR_EXACT_STALE_VERSION` | 410 | the version is no longer current on a route other than the frame route (a frame answers 204), or `/api/render/file?id=` names a render that is not the latest |
| `ERR_EXACT_UNAVAILABLE` | 503 or 500 | the stage stopped, no build has succeeded, too many connections, or a read or start failed |
| `ERR_EXACT_HEAD_TOO_LARGE` | 431 | the request head is larger than 8 KB |

## Apps with Rust crates

An app whose `nsh.json` lists Rust crates (`"rust": "native"`, or a list of paths) can import their native components
and modules in a composition, as `nsh run` does. The binary knows only nsh/base, so for such an app `supermotion` builds a
runner: a small cargo project in `<app>/.supermotion/runner` that links supermotion as a library with the app's crates.
The command runs in the runner with the same arguments, and its exit status is the command's.

```sh
supermotion render my-app/video.tsx -o out.mp4   # builds the runner first, then renders
```

- `cargo` must be on PATH. The runner is built in release mode into `<app>/.supermotion/runner/target`, unless
  `CARGO_TARGET_DIR` is set. The first build compiles Skia and takes several minutes.
- supermotion's source is the checkout in `SUPERMOTION_PATH` (a clone of this repository), else the checkout this binary was
  built from. A binary built elsewhere needs `SUPERMOTION_PATH`.
- `preview` opens its window through the runner too, so an entry that imports the app's crates opens there. `preview --exact`
  renders its frames through the runner as well.

- The example `examples/rust-badge` has a `Badge` component and a GPU view (`Quad`), both from one crate:
  `supermotion render examples/rust-badge/video.tsx -o badge.mp4`.
- A `rust-toolchain.toml` in the app's directory, or in a parent of it, applies to the runner's build: cargo runs in
  `.supermotion/runner` below the app, and rustup looks for the file from there upwards.

Not supported:

- Packages with Rust that come through `nsh.json` `"dependencies"`: only the crates listed in `"rust"` are linked.
- Crates that use another nsh-core than the one supermotion builds with: they must ask for NSH crates at 0.10.1 from
  crates.io (a `longbridge/nsh` git pin in supermotion's `Cargo.toml` is patched into their build).

## Authoring

A composition is plain NSH TSX:

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, spring, useCurrentFrame, useVideoConfig } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();          // an accessor, not a number
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 30 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d", padding: 96 }}>
      <Text style={{ color: "#f8fafc", fontSize: 96, opacity: enter() }}>
        {`frame ${frame()}`}
      </Text>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: interpolate(frame(), [0, 149], [900, 0], { extrapolateRight: "clamp" }),
          width: 8,
          height: 1080,
          backgroundColor: "#38bdf8",
        }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={150} component={Scene} />);
```

Components are called **untracked** by NSH: read `useCurrentFrame()` inside JSX expressions, never
once at the top of a component. `<Sequence>` mounts its children only inside its range and gives
them a rebased frame through `useCurrentFrame()`. JSX children are evaluated in the parent's scope,
so an inline expression inside `<Sequence>` still reads the parent frame; put the expression in a
component to get the local frame (same as Remotion):

```tsx
function Caption() {
  const frame = useCurrentFrame();
  return <Text>{`local ${frame()}`}</Text>; // rebased by the Sequence
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <Sequence from={30}>
      <Caption />
      <Text>{`composition ${frame()}`}</Text> {/* parent scope: not rebased */}
    </Sequence>
  );
}
```

`<Audio>` muxes a file (path relative to the app directory — the entry's nearest `nsh.json` — or
an imported asset). `<Img>` accepts imported image assets. The full reference, including
`interpolate`, `Easing`, `spring`, `random`, `noise`, `delayRender`, is in
[docs/api.md](docs/api.md).

For continuous styles, use `useAnimatedFrame()`: `frame.interpolate({ ... })` in a style is evaluated natively,
so a frame costs no JS. Text that shows the frame number still reads `useCurrentFrame()`.

`examples/hello` is the init template; `examples/showcase` exercises text, a bundled image,
gradients, borders, shadows, transforms, opacity, a Sequence and audio.

## Fonts

Text uses the bundled faces (Inter, JetBrains Mono, Newsreader, Oswald and Space Grotesk) and the fonts the composition registers. An imported font file
(`import Brand from "./fonts/Brand.ttf"`) evaluates to its family name, and `registerFont(url)` registers
one while the composition runs; a frame sees exactly the fonts registered before it. Family names match
case-insensitively. `monospace` draws JetBrains Mono and `serif` draws Newsreader; the other generic names (`sans-serif`, `system-ui`) and
unset families draw Inter. An unknown family also draws Inter, with one warning per family on stderr. A character the family lacks
comes from the next registered family, then Inter, then the machine's own fonts. A weight with no face takes the nearest one.

That last step is how emoji, Chinese or Arabic show without any setup. Those characters depend on the machine, so the
first one prints a warning; register a font that has them to get the same video everywhere. `--system-fonts` on `render`,
`still` and `frames` also lets `fontFamily` name an installed font.

## Shaders

`<Shader>`, `<ShaderEffect>`, `<ShaderTransition>`, `<ScreenEffect>` and `<ScreenTransition>` (from `nsh`) draw WGSL
programs: a box's fill, what its children look like through a filter, a change between two pictures, and the same
for the whole frame. The programs are the NSH shader language (`fn shade(uv: vec2f) -> vec4f`, `nsh.time`,
`nsh.progress`, `struct Uniforms`). Rendering is offscreen with wgpu and takes the GPU of the machine it runs on.

Not drawn: `NavShader` (page and dialog transitions), and the `ShaderInput` items the engine sends. See
[the shader API](docs/api.md#shaders) for the components and an example.

## GPU views

An app's Rust crate can register a renderer written with wgpu (`nsh-gpu`'s `GpuRenderer`), and a composition shows it
with `gpuView("name", { props: [...] })` from `nsh`. The renderer draws the view's box on the GPU when a prop, the size or
the scale changed, and on every frame while its `animating()` says so. Props bound to animated values reach it without
JavaScript. Its frames are composited under the view's children, clipped to its corner radii. Views draw on the device
Skia's GPU painter uses: the GPU painter draws a frame from its texture, and `--renderer auto` takes the GPU painter for
a frame that shows one. The CPU painter reads each frame it paints back once. A frame's
time counts from the composition's clock, so the same composition draws the same pixels for any worker count or range.
A view without a renderer draws nothing, and the render names it as left out.

## Determinism

The same input produces byte-identical frames for any worker count:

```sh
supermotion render video.tsx -o a.mp4 --concurrency 1 --hardware software --frame-hashes a.txt
supermotion render video.tsx -o b.mp4 --concurrency 8 --hardware software --frame-hashes b.txt
cmp a.txt b.txt
ffmpeg -v error -i a.mp4 -f framemd5 a.md5
ffmpeg -v error -i b.mp4 -f framemd5 b.md5
cmp a.md5 b.md5
```

The RGBA frames are identical at any worker count and with either encoder; `--frame-hashes` proves
it without touching ffmpeg. The *video bitstream* is bit-stable with the software encoder. VideoToolbox
is a hardware media engine and its output can vary under CPU/GPU load, so use `--hardware software`
when you need byte-identical MP4 files.

The engine uses a manual clock, a fixed seed for `Math.random` (`<Composition seed>` overrides it),
`Date.now()` starts at `1700000000000` and follows the video's clock, `en-US`/`UTC`, reduced motion off,
light appearance and the bundled faces and the fonts the composition registers (the machine's fonts draw only the
characters those lack, unless `--system-fonts` is given). Frames are pure functions of the frame index; a
counter (`n += 1` per frame) is not frame-pure and will differ when a render starts elsewhere.

## How it works

```
engine (one LocalEngine, manual clock) → nsh-scene display list → N painter threads (Skia CPU, SIMD NV12)
     → frame pump (reorder, repeat held frames) → nsh-media OrderedWriter → ffmpeg / native encoder
```

A frame is painted on whichever painter is free and written by index, so the worker count cannot
reorder or alter pixels. Silent compositions (whose tree-shaken bundle retains no `"supermotion:audio"` emission) skip
the audio pre-pass. Painters output BT.709 NV12 directly (NEON on aarch64, runtime-dispatched AVX2 on x86_64) for
opaque 4:2:0 video, Apple native encoding uses NEON RGBA-to-BGRA conversion into `CVPixelBuffer`s, painters snapshot
unchanged balanced item prefixes in `nsh-render` (`PrefixSnapshot`), reuse decoded images and tight layer bounds, and
repeat held stretches via the writer; `--segments` with `--cache` reuses blake3-keyed encoded segments on disk.
[docs/architecture.md](docs/architecture.md) has the crate roles, threads and bounded channels.

## Workspace

| crate | role |
|---|---|
| `crates/nsh-scene` | Retained view tree, display list, animation evaluation, stable hash |
| `crates/nsh-render` | Skia text engine and painter (tight layer bounds, static-prefix snapshot cache, shared image store); wgpu for shader programs |
| `crates/supermotion-3d` | PBR 3D renderer on the CPU and, with its `gpu` feature, on wgpu (multi-light PCF shadow maps, MSAA, ACES tone map); glTF model loader with animation clips and skins, PNG/JPEG/WebP texture and Radiance HDR/equirectangular environment map loaders, extruded `skrifa` Text3D |
| `crates/nsh-media` | PNG/JPEG/WebP stills, SIMD NV12 and Apple NEON BGRA conversion, ffmpeg and native encoders, audio mixer, ordered writer, ffprobe |
| `crates/supermotion` | TSX bundling, `<Layer>`, frame driver, render pipeline, review/studio/MCP, CLI |

## Development

Local builds and tests are allowed in this repo: the output has to be verified locally.

```sh
just check    # cargo fmt --check + clippy -D warnings
just test     # cargo test --workspace
```

Skia comes from the vendored `nsh-skia-safe = "=0.158.0"` with `textlayout`, `svg` and `webp`, plus `ganesh`
and `metal` on macOS and `ganesh` and `vulkan` on Linux and Windows. It moves back to upstream `skia-safe` once the
fixes it carries are released; see [docs/plans/upstream-switches.md](docs/plans/upstream-switches.md).

## Limits (v1)

- `--renderer cpu` paints with CPU Skia; `--renderer gpu` (and `auto`, frame by frame, for heavy frames) paints with Skia Ganesh on the shared wgpu
  device. On the GPU painter, shader frames and their input pictures, motion-blur sub-frames and Scene3D pictures stay on the
  GPU, and on macOS `--encoder native` receives the painted IOSurface pixel buffer. The CPU painter reads shader frames back
  and draws Scene3D with the CPU rasterizer. GPU and CPU frames are close, not byte-identical. These GPU paths were run on
  macOS (Metal); the Vulkan code for Linux and Windows compiles but has not been run.
- An nsh-webgpu `<Canvas>` (`import { Canvas } from "nsh-webgpu"`) renders headlessly. On macOS it draws on the device Ganesh
  uses, and the GPU painter draws an `rgba8unorm` canvas from its texture with no readback; the CPU painter reads each frame
  back once. On Vulkan the canvas gets its own device and is read back. See [docs/api.md](docs/api.md#webgpu-canvases).
- A composition that uses a shader needs a GPU adapter; without one its render fails with `ERR_RENDER_SHADER` and the
  message `this composition uses a shader, and no GPU adapter was found`. A software adapter (lavapipe, WARP) counts.
  Shader output can differ by a rounding step between GPUs; it does not differ between runs or worker counts.
- A composition that draws a GPU view needs a GPU adapter too. Without one its render fails with `ERR_RENDER_GPU_VIEW` and
  the message `this composition draws a GPU view, and no GPU adapter was found`. A renderer that panics fails its render the same way.
- One engine per render; N painters. The engine is not parallelized.
- PNG stills/sequences always paint; held-frame dedupe applies to video only.
- `--crf` has no effect with VideoToolbox (`h264`, `hevc` and `hevc-alpha` on macOS), which encodes at a fixed bitrate (12 Mbps
  unless `--bitrate` is given). `render` prints a note when that applies; use `--hardware software` for CRF, except for
  `hevc-alpha`, which has no software path and takes `--bitrate` only.
- A GIF loops forever, has no sound, plays at most 50 fps and needs ffmpeg. `--scale 0.5` keeps it small: up to about 1 GB of
  raw frames (130 at 1080p) share one palette, and a longer one gets a palette per frame, which makes a much larger file.
- Sound with `lowpass`, `highpass` or a composition `audio.loudness` needs ffmpeg: every native encoder refuses it with an error that names `--encoder ffmpeg`. The macOS native encoder also refuses `playbackRate`, `pitch`, `duckUnderVoice`, `audioStreamIndex`, a repeating loop volume curve, `pan` and a gain above 1 (`volume`, or a fade, duck or volume curve that reaches above 1), with the same hint.
- `--encoder native` has no VP9 on macOS or Windows, no ProRes outside macOS, no HEVC with alpha outside macOS or to `.mp4`, and no Opus audio clips on any platform. On macOS the CRF maps to a quality setting that only Apple silicon honours. On Windows the CRF maps to a bit rate
  (12 Mbit/s at CRF 18, halved for every 6 steps higher). On Linux x264, x265 and VP9 take the CRF, and hardware encoders
  use a default bit rate. ProRes ignores `--crf` and `--bitrate`, as the ffmpeg path does.
- The native encoder (macOS) fails with `ERR_MEDIA_NATIVE` when neither input accepts data for 120 s, which a loaded
  machine or a slow disk can reach with 8K or ProRes. A cancel during its final write waits up to 3 s for AVFoundation,
  then returns; the output is removed when AVFoundation finishes.
- A `delayRender` that is never released holds the frame for up to 30 s. Ctrl-C ends that wait and the render
  stops with `ERR_MOTION_CANCELLED`.
- H.264, plain HEVC (`hevc`), ProRes 422 and JPEG have no alpha: each frame is composited over opaque black. A transparent
  background shows as black, and a translucent one shows its colour at its alpha over black. See [backgrounds and alpha](docs/api.md#backgrounds-and-alpha).
- Motion blur runs one engine step and one display list per sub-frame. Each distinct sub-frame list is painted
  once, so a moving scene costs about its sample count in paint time.
- Audio sources are local files or imported assets; `data:` audio is rejected, and `http(s)` audio downloads only with `--allow-network`.
- Remote downloads ignore proxy variables (`HTTPS_PROXY`, `ALL_PROXY` and the like): the address check must see the address the connection uses.
- `<Video>` decodes with ffmpeg and ffprobe, also when the output is written with `--encoder native`: the native encoder
  needs no ffmpeg, decoding does. A clip is decoded at its own size, so a 4K clip in a small box is scaled by the painter
  at full decode cost.
- `<Video>` sound: a clip without an audio track is silent; `reverse`, `freezeAt` and `muted` have no sound, and a `playbackRate` function needs `muted`. Sound with `lowpass`, `highpass` or a composition `loudness` needs ffmpeg, and the macOS native encoder also refuses a `playbackRate` other than 1 and `pitch` (see the encoder limits).
- `<AnimatedImage>` plays GIF, WebP and APNG files with their frame delays; pass `.apng` as a path string, since the bundler does not import it.
- `<Video>` converts HDR and full-range sources to 8-bit sRGB with ffmpeg's default conversion, with no tone mapping.
- `<Video>` needs ffmpeg 5.1 or newer (it passes `-fps_mode`). Each clip is probed once for the times of its frames. A
  clip whose packets carry no times is timed by decoding it once, which takes as long as a decode of the clip.
- `<Player>` runs inside an NSH app (`nsh run`) and is never imported by a render; `<Audio>` renders no view of its own,
  while `<Player>` plays audio from `audioSrc` or the preview's pre-mixed `.supermotion/audio/*.wav` track (supporting
  0.5x–2x rates; outside that range audio pauses). In the preview window `<Video>` frames still step and seek on NSH's
  `Video` component while audible clips play from the mixed preview track.
- Video renders with audio (when `--muted` is off and the tree-shaken bundle retains audio emission) make a cheap
  engine-only pre-pass over the whole duration to collect `<Audio>` and `<Video>` sound clips before ffmpeg or the native
  encoder starts; silent compositions skip that pre-pass.
- Views inside `<Text>` sit on the baseline, with their bottom edge on it. `verticalAlign` and a view's own baseline are
  not applied: the display list does not hash them, so they cannot move the text. Not painted (nsh-scene counts them):
  glass and native backdrop materials, and `borderCurve: "continuous"` on borders, box shadows
  and image clips (circular there).
- Native content is not painted: `<WebView>`, NSH's own `Video` from `nsh` (supermotion's `<Video>` is painted),
  registered native components, and a GPU view without a renderer. Shaders and GPU views with a renderer are painted
  (see [Shaders](#shaders) and [GPU views](#gpu-views)). `render` prints one note naming what it left out when a video has any.
- Scroll views paint at their offset, clipped to their box, with no scroll bars or pull-to-refresh spinner.
  An animated `scrollTo` eases out over 300 ms, as NSH's scroll does. Text inputs paint their text, placeholder and bullets
  with no caret or selection.
