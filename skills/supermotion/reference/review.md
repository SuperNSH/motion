# Review, Output Codecs, Fonts, LAN Studio & Templates

Headless verification (`check`, `still`, `strip`, `timeline`, `inspect`, `diff`, `bench`), the 7-question director audit, GPU rendering & output codecs, bundled OFL fonts & remote media cache, LAN preview studio, and the 20 starter templates.

## 1. Review Commands & Unified Time Grammar

| Command | Output / Purpose | Exit |
|---|---|---|
| `supermotion check ENTRY [--json] [--scale 0.25] [--frames RANGE] [--every DUR\|N] [--fail-on error\|warning] [--safe-area] [--caption-zone [PCT]] [--snapshots DIR]` | Layout, contrast, pop/glitch, clipping, font, and audio audit. `--snapshots DIR` writes full-res `finding-NN-CODE.png` crops. | 1 on error (or any warning with `--fail-on warning`) |
| `supermotion still ENTRY -o out.png --frame TIMES [--crop x,y,w,h] [--ids] [--renderer gpu]` | Single PNG/JPEG/WebP still(s). `--ids` overlays numbered bounding boxes on every visible text/image and prints the list. | 0 / 1 |
| `supermotion strip ENTRY -o sheet.png [--every 1s \| --count 12 \| --at TIMES] [--frames RANGE] [--crop x,y,w,h] [--cols 4] [--scale 0.25] [--onion]` | Contact sheet (`<= 50 MP`). `--onion` composites up to 3 prior sampled frames at decaying alpha to reveal motion paths. | 0 / 1 |
| `supermotion timeline ENTRY [--json]` | Prints size, fps, duration, every `<Sequence name>`, and every `<Audio>`/`<Video>` track. | 0 / 1 |
| `supermotion inspect ENTRY_OR_VIDEO [--frame TIME] [--elements] [--json]` | For TSX: frame tracks, texts, display-list tree, and `--elements` bounds. For rendered media: streams, duration, fps, size, audio. | 0 / 1 |
| `supermotion diff A B [--threshold 0.98] [-o diff.png]` | Per-frame similarity across two videos, PNG dirs (matched by trailing frame index), or PNGs; writes worst `A \| B \| diff` sheet on mismatch. | 1 below threshold |
| `supermotion bench ENTRY [--concurrency 1,2,4,8] [--scale 1] [--renderer gpu]` | Throughput table (fps, elapsed, painted/held frames) after one warm-up run. | 0 / 1 |
| `supermotion audio analyze\|at\|beats ...` | ITU-R BS.1770 loudness, `--waveform out.png`, clip states at times, and BPM/beats/onsets (see `reference/audio-captions.md`). | 0 / 1 |

**Unified time grammar** (`still --frame`, `strip --at`, `inspect --frame`, `audio at`, `--frames` ranges):
- Single points: `120`, `3.2s`, `500ms`, `1:05.5`, `50%`, `start`, `end`, `Intro`, `#2`, `Intro[1]`, `Intro@1.2s`, `Intro@50%`, `Intro@end`.
- Lists: `0s,Intro@50%,end`.
- Inclusive ranges: `30-59`, `1s..2s`, `90..`, `..end`, `Intro`, `Intro..Outro`.

### `check` Finding Codes

| Code | Sev | Meaning |
|---|---|---|
| `MOTION_E001` | error | Text still clipped by a frame edge on the last frame. |
| `MOTION_E002` | error | Audio with explicit end (`trimEnd` or `<Sequence>`) runs past video end. |
| `MOTION_E003` | error | Two texts (`>= 50%` opacity) overlap by `>= 20%` of smaller box for `>= 0.25 s`. |
| `MOTION_E004` | error | Non-finite (`NaN`/`Infinity`) transform, clip, box, shadow, image, or opacity. |
| `MOTION_E005` | error | Missing/unreadable audio file or no audio stream. |
| `MOTION_E006` | error | Unpaintable view (`<WebView>`, `nsh` `Video`, unregistered native view, GPU view without renderer). |
| `MOTION_W001` | warn | Blank/background-only frame stretch `>= 1 s`. |
| `MOTION_W002` | warn | Frozen identical frames `>= 2 s`. |
| `MOTION_W003` | warn | Visual pop or single-frame glitch (`8x8` grid heuristic; includes `--crop`). |
| `MOTION_W004` | warn | Black first frame (`< 1%` lit pixels). |
| `MOTION_W005` | warn | Text under `2%` of frame height (`< 22 pt` at 1080p, `< 38 pt` at 1920h). |
| `MOTION_W006` | warn | Opaque text under `3:1` contrast (prints `suggestedColor`). |
| `MOTION_W007` | warn | Missing glyph in bundled/registered fonts (lists code points). |
| `MOTION_W008` | warn | Audio ends before video end. |
| `MOTION_W009` | warn | Text clipped mid-composition (entrance/slide, not last frame). |
| `MOTION_W010` | warn | Unbounded audio extends past video end (truncated on render). |
| `MOTION_W011` | warn | Brief text overlap `< 0.25 s`. |
| `MOTION_W012` | warn | Text on screen too briefly to read (skips typing/counters). |
| `MOTION_W013` | warn | `--safe-area`: text inside outer `5%` margin. |
| `MOTION_W014` | warn | `--caption-zone`: text inside bottom `20%` (or custom percent). |
| `MOTION_W015` | warn | Silent audio clip (peaks `< -80 dBFS` or `volume={0}`). |

## 2. Seven-Question Director Audit

After `check` passes, inspect `strip --every 1s` + full-res key stills and score P0 -> P1 -> P2:

1. **Hook:** Does frame 0 (or first 1.5 s) state in words why to keep watching?
2. **One idea:** Does every beat serve one clear sentence?
3. **Focus:** Does every tile have one obvious focal point?
4. **Readability:** Does every line read cleanly at phone size (`360 pt` wide) and hold long enough to read twice?
5. **Motion:** Does each move direct the eye, settle cleanly before reading, stay gently alive during holds, and exit faster than it entered?
6. **Consistency:** Do ground, ink, accent, typography, chrome, and radii belong to ONE `<ThemeProvider>` style across every act?
7. **Ending:** Does the last frame hold one clear action still for at least 2 s?

Triage levels: **P0** (fails its job: clipped/unreadable text, blank opening, missing ask, `check` errors, 3D floor clipping, `<BrowserFrame>` blown out by outer `<Effects>`) -> **P1** (hurts trust: mixed styles, loud yellow captions on parchment, two focal points, visual pops) -> **P2** (polish: timing tweak, label sizing).

## 3. GPU Rendering, Output Formats & Codecs

Always pass **`--renderer gpu`** when a GPU is available (Skia Ganesh Metal/Vulkan + zero-copy `wgpu` 3D & `nsh-webgpu` canvases; `--renderer cpu` forces software Skia).

| Flag | Commands | Values & Notes |
|---|---|---|
| `--renderer` | render, still, frames, strip, check, bench | `auto`, `gpu` (recommended on GPU machines), `cpu` |
| `--encoder` | render | `auto`, `ffmpeg`, `native` (AVFoundation on macOS, Media Foundation on Windows, GStreamer on Linux) |
| `--hardware` | render | `auto`, `software`, `videotoolbox`, etc. (needs ffmpeg; VideoToolbox ignores `--crf`) |
| `--codec` | render | `h264`, `hevc`, `hevc-alpha`, `prores-proxy`, `prores-lt`, `prores-422`, `prores-hq` (`prores`), `prores4444`, `vp9`, `av1`, `webp`, `apng`, `gif` |
| `--crf` / `--preset` / `--tune` | render | Quality (`18` default), software speed (`ultrafast..veryslow`), tune (`film`, `animation`, `grain`, `stillimage`, `fastdecode`, `zerolatency`) |
| `--gop` / `--max-rate` | render | Keyframe interval; VBV max bitrate (`12M`, `8000k`) |
| `--pixel-format` | render | `yuv420p`, `yuv420p10`, `yuv422p10`, `yuv444p` (`yuva420p` for VP9 alpha) |
| `--audio-bitrate` / `--muted` | render | Audio bitrate (`192k` for AAC/Opus/MP3); `--muted` drops audio |
| `--loop-count` | render | `0..65535` plays for GIF/WebP/APNG (`0` = infinite loop) |
| `--segments` | render | `N` (`2..128`) or `auto` for parallel software ffmpeg segment encoding |
| `--draft` / `--size` / `--scale` | render, still, frames | `--draft` = half-size + fastest preset; `--size 720p\|1080p\|4k\|WxH` (conflicts with `--scale`) |
| `--every` / `--image-format` / `--frame-pattern` | frames | Every Nth frame; `png\|jpeg\|webp`; e.g. `shot-%04d.png` |
| `--crop` | still, strip | `x,y,w,h` in composition pixels |

- **Alpha video:** Set `background="transparent"` on `<Composition>` and render with `--codec prores4444 -o out.mov`, `--codec hevc-alpha -o out.mov`, or `--codec vp9 -o out.webm`.
- **Audio-only output:** Passing `-o mix.wav`, `.mp3`, or `.m4a` mixes audio only without painting frames (refuses video flags and `--muted`).
- **NV12 fast path:** Opaque 8-bit 4:2:0 renders stream BT.709 NV12 directly from painters to ffmpeg (`--frame-hashes` stays RGBA).

## 4. Bundled OFL Fonts & Remote Media

Five OFL families ship inside `nsh-render` and render identically offline on every machine (no `fonts/` setup required):

| Family | Bundled Weights | Primary Role |
|---|---|---|
| `Inter` | 400, 600, 700 | Default sans-serif / UI body |
| `JetBrains Mono` | 400, 700 | `fontFamily: "monospace"`, `<Code>`, telemetry HUD |
| `Newsreader` | 400, 400 italic, 600 | `fontFamily: "serif"`, editorial display (`editorial-folio`, `signal-magazine`, `atelier-bloom`) |
| `Oswald` | 700 | Condensed display (`broadside-poster`, `kinetic-broadcast`) |
| `Space Grotesk` | 500, 700 | Geometric display/body (`risograph-cobalt`, `neobrutal-zine`, `drafting-vellum`, `tactile-candy`) |

| Export (`tsx/fonts.ts`) | Signature | Notes |
|---|---|---|
| `loadFont` | `(family: string, options?: FontOptions) => string` | Registers family (`fonts/` -> system fonts -> Google Fonts with `--allow-network`) and returns its name. |
| `useFont` | `(family: string, options?: FontOptions) => () => string` | Reactive accessor form of `loadFont`. |
| `loadFontFile` | `(src: string) => () => string` | Registers a local, `asset:/`, or remote `.ttf`/`.otf` file and returns family name accessor. |
| `FontOptions` | `{ weights?: number[], italic?: boolean }` | Defaults: `weights: [400]`, `italic: false`. |

- **CLI font & cache helpers:** `supermotion fonts list [dir]`, `supermotion fonts add <family> [--weights 400,700] [--italic] [--dir fonts]`, `supermotion cache info`, `supermotion cache clear`.
- **`--allow-network`:** Required for `http(s)` `<Img>`, `<Video>`, `<Audio>`, `<AnimatedImage>`, `useAudioData`, and Google Fonts. Downloads once into `.supermotion/cache/media` (`SUPERMOTION_CACHE` overrides; 512 MB cap; blocks private IPs unless `--allow-private-network`).

## 5. Legacy Web Studio & Embedded Player

- **Legacy and deprecated (no longer maintained) — `supermotion preview --exact ENTRY [--host 0.0.0.0] [--port N] [--no-open] [--system-fonts] [--motion-blur N]`:** Only the native studio (`supermotion preview`) is maintained. The legacy web studio serves exact renderer frames, interactive `<Sequence name>` + audio/video timeline with Studio layer clips, waveform, filmstrip, schema-generated props form, layer inspect (`Y`), console tab, and in-browser export over HTTP (zero external requests). The inspector has Edit, Props & Theme, Layers and QA & Export tabs; `?` lists the keys. Use `--host 0.0.0.0` to inspect on phones/tablets over LAN (anyone on the LAN can trigger renders/save props).
- **Tools:** `V` = select, `T` = text, `R` = shape, `H` = hand, `C` = razor, `Y` = inspect (click the frame to select a composition layer).
- **Transport:** `Space` = play or pause, `J` `K` `L` = shuttle reverse, pause, forward (press again to double the speed), `,` `.` = previous and next frame, `<` `>` = one second back and forward, `Home` `End` = first and last frame.
- **Arrows:** `←` `→` `↑` `↓` = nudge 1 px with a Studio layer selected, otherwise step 1 frame; `Shift` + arrows = nudge 10 px or step 10 frames; `Alt` + arrows = nudge 1 px whatever the focus; `Alt+Shift+↑` `↓` = nudge 10 px (`Alt+Shift+←` `→` steps keyframes).
- **Marks:** `I` `O` = mark in and mark out, `Shift+I` `Shift+O` = go to the in point, to the out point, `\` = clear the marks, `Alt+\` = loop the range.
- **Markers:** `M` = add a marker at the playhead, or remove the one under it, `Shift+M` `Alt+M` = next and previous marker, double-click = label; drag moves one, right-click or `Alt`+click deletes it.
- **Sound:** `U` = mute.
- **View:** `B` `G` = checkerboard and safe areas, `Shift+G` = pixel grid, `N` = snap, `F` = full screen, hold `Space` and drag = pan the canvas, `Shift+0` `Shift+1` `Shift+2` = fit, 100 %, 200 %, `Ctrl/Cmd` + wheel = zoom the canvas around the pointer, pinch = zoom.
- **Timeline zoom:** `+` or `=` `-` `0` = zoom in, out, to fit; `Ctrl/Cmd` + wheel = zoom around the pointer; a click on the markers lane adds a marker at that frame.
- **Selection:** click = select, `Shift`+click = add or remove, drag = marquee on the canvas (`Shift`+drag on the timeline; a plain drag there scrubs), `Ctrl/Cmd+A` = every Studio layer, `Shift+Ctrl/Cmd+A` = none, `Esc` = clear the selection, close popovers, leave the mode.
- **Arrange:** `]` `[` = bring forward, send backward, `Shift+]` `Shift+[` = bring to front, send to back.
- **Edit:** `Ctrl/Cmd+C` `X` `V` = copy, cut, paste (16 px down and right), `Ctrl/Cmd+D` = duplicate, `Ctrl/Cmd+Z` `Shift+Ctrl/Cmd+Z` `Ctrl+Y` = undo, redo, redo, `S` = split the selected Studio layers at the playhead, `Ctrl/Cmd+S` = save the Studio layers to the sidecar, `Ctrl/Cmd+E` = open the render dialog, `Enter` = edit the text of a text or badge layer, `Delete` `Backspace` = delete the selection, or the active keyframe.
- **Align (2 or more layers):** `Ctrl/Cmd+Shift+arrows` = align left, right, top, bottom, `Ctrl/Cmd+Shift+X` `Y` = centre horizontally, vertically, `Ctrl/Cmd+Shift+H` `V` = distribute horizontally, vertically.
- **Keyframes:** `Alt+Shift+←` `→` = previous and next keyframe of the primary layer, click = activate a diamond, drag = move it, `Delete` `Esc` = delete the active keyframe, clear the active diamond.
- **Help:** `?` = show or hide the key list.
- **Studio layers:** The top bar's Text, Shape, Badge and Image buttons add layers over the composition: text, badge, rect, ellipse, triangle, star, line, arrow or an image from the project, with presets (Title, Subtitle, Caption, Lower third, Pill; Card, Glass card, Ellipse, Arrow, Line, Logo). Each takes keyframes on x, y, scale, rotation and opacity (linear, easeIn, easeOut, easeInOut, spring), in and out transitions, blend, blur and shadow. `Ctrl/Cmd+S` saves them to `<entry>.studio.json`; `supermotion render|still|frames <entry> --studio <entry>.studio.json` paints them, and Copy TSX bakes them into a TSX module (`StudioOverlay`).
- **Embedded player (`supermotion/player`):** `<Player component width height fps durationInFrames controller? inputProps? inFrame? outFrame? loop? clickToPlay? spaceKey? onFrame? onEnded? />`, `<Thumbnail frame ... />`, and `createPlayerController()`.

## 6. Templates (`supermotion init`)

`supermotion init [dir] --template NAME --format 16:9|9:16|1:1 --style STYLE` scaffolds one of 20 responsive compositions wrapped in `<ThemeProvider theme={STYLE}>` (`supermotion init --list` prints lengths and descriptions):

| Template | Default Style | Schema Props |
|---|---|---|
| `bar-race` | `risograph-cobalt` | `top` (`2..5`) |
| `blank` | `swiss-precision` | — |
| `captions` | `signal-magazine` | — |
| `changelog` | `drafting-vellum` | `version`, `date`, `changes` (`<= 5`) |
| `chart` | `swiss-precision` | — |
| `code` | `drafting-vellum` | `title` |
| `countdown` | `kinetic-broadcast` | `event`, `when`, `seconds` (`1..5`) |
| `event` | `broadside-poster` | `name`, `date`, `place`, `link` |
| `explainer` | `atelier-bloom` | — |
| `listicle` | `risograph-cobalt` | `title`, `items` (`1..5`) |
| `lyrics` | `neobrutal-zine` | `credit` |
| `news` | `kinetic-broadcast` | `channel`, `clock` |
| `pitch` | `swiss-precision` | `company`, `tagline`, `raise` |
| `podcast` | `atelier-bloom` | `show`, `episode`, `host`, `src` |
| `product` | `signal-magazine` | — |
| `quiz` | `tactile-candy` | `question`, `options` (`2..4`), `answer`, `explanation` |
| `quote` | `editorial-folio` | `quote`, `author`, `role` |
| `showreel` | `neobrutal-zine` | `signature` |
| `social` | `tactile-candy` | — |
| `stats` | `signal-magazine` | `year`, `frames`, `videos`, `templates` |
