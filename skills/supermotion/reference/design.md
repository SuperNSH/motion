# Design, Art Styles & Genre Playbooks

Plan the story, lock one style system, and storyboard stills before rendering video. Every art style in `supermotion` is a typed `StylePreset` that sets palette, typography, surface elevation, motion physics, background, and captions in one `<ThemeProvider>`.

## 1. Story, Beats & Spec Contract

A video holds attention when each scene answers the question the last one raised. Write the beats table before any TSX: one sentence per beat, each with a frame budget.

### Story Shapes

| Shape | Beats | Fits |
|---|---|---|
| Problem, turn, proof, ask | Pain in one line; product as the turn; one concrete proof (number, demo, quote); one action | Launches, pitches, ads |
| Question, steps, answer | Viewer's question; 3–5 steps with persistent step indicator; finished result | Explainers, tutorials |
| Claim, evidence, meaning | Headline number; chart proving it; takeaway | Data stories, reports |
| Hook, list, payoff | Promise ("5 habits"); one item per beat; save/follow payoff | Vertical clips, listicles |

### Pacing & Reading Time
- **Frame 0 hook:** Put words on frame 0 or within 10 frames (first 1.5 s decides retention). Never open on a black screen.
- **One idea per beat:** Split a beat that carries two claims.
- **Hold time:** At least `2 s + 0.3 s × words`. A 10-word line needs 5 s on screen.
- **Narration pace:** ~2.5 words/s (a 30 s film holds ~75 spoken words, not 150).
- **Ending:** Hold the ask/CTA still for at least 2 s (60 frames at 30 fps) with nothing still entering.
- **Words:** Headlines are 3–7 words. Use concrete nouns and numbers ("40 s per render", "3 days to 40 s") instead of adjectives ("blazing fast", "revolutionary").

| Length | Beats | Typical use |
|---|---|---|
| 6 s | 2 | Bumper, ad pre-roll |
| 15 s | 3–4 | Story, Reel, Short |
| 30 s | 5–6 | Launch teaser, social ad |
| 60 s | 8–10 | Explainer, product tour |
| 90–120 s | 12–16 | Walkthrough, release notes |

### Spec Constants at Top of File
Convert times to frames once at the top and derive every beat's `from` from the previous beat so edits never cause drift:

```tsx
const FPS = 30;
const HOOK = 45;
const STEP = 90;
const STEPS_FROM = HOOK;
const END_FROM = STEPS_FROM + STEP * 3;
const DURATION = END_FROM + 75;

const schema = Schema.object({
  title: Schema.string({ minLength: 1, maxLength: 60, default: "Launch night" }),
  cta: Schema.string({ maxLength: 24, default: "Join the beta" }),
  style: styleSchema({ default: "kinetic-broadcast" }),
});
```

Put viewer-facing copy and `styleSchema()` in `Schema.object(...)`; keep layout constants out of props. Set `maxLength` to the longest string that fits at the chosen font size.

### Storyboarding with `strip`
1. Render one tile per second: `supermotion strip video.tsx -o out/board.png --every 1s --cols 6` (use `--every 500ms` for clips under 15 s; `--every 2s` or `--count 24` past 60 s; 50 MP max).
2. Add `--onion` to inspect motion trajectories across 3 prior frames.
3. Verify each tile: one obvious focal point, readable when scaled to 360 pt wide, consistent style tokens, nothing inside outer margins.
4. Render full-size key stills (`frame 0`, each beat's held frame, transition midpoints, `DURATION - 1`) and run `supermotion check video.tsx`.

## 2. Unified Chrome, Grid & Typography

- **Unified chrome:** Establish one top-left act kicker, one top-right telemetry label, and one thin bottom progress hairline (`4–6 pt`) across the whole film. Keep exact coordinates, tracking, and mono font across acts.
- **Margins:** Keep content at least **96 pt** from every edge of a `1920x1080` frame. On `1080x1920` vertical video, wrap text in `<SafeArea format="reels">` (top `14%` / 269 pt, bottom `22%` / 422 pt, sides `7%` / 76 pt).
- **Type scale at 1920x1080:** Hero `120–180 pt`, title `96+ pt`, subtitle `44–56 pt`, body `36–52 pt`, captions `28+ pt`, chart axis `22+ pt`. Never drop below `22 pt` at 1080p (`38 pt` minimum on 9:16 portrait or `check` warns `MOTION_W005`).
- **Alignment:** Left-aligned blocks read faster than centered paragraphs; center only short headlines. Line height `1.2–1.35×`; max ~8 words per line.
- **Contrast:** Body text at least `4.5:1`, large/highlighted values at least `3:1` (`contrastRatio`, `readableInk`).

## 3. Motion Physics

Numbers assume 30 fps; scale frame counts by `fps / 30` at other frame rates. Read `theme.motion` from `useTheme()` so switching styles retimes the film automatically.

| Move | Frames (30 fps) | Curve |
|---|---|---|
| Text / card entrance | 14–22 | `spring({ ..., config: theme.motion.enterSpring })` or `Easing.out(Easing.cubic)` |
| Exit | ~0.6× entrance (`exitDurationRatio`) | `Easing.in(Easing.cubic)` or `Easing.bezier(...theme.motion.exitEasing)` |
| Sibling stagger | 3–6 (`theme.motion.staggerFrames`) | Same curve as entrance |
| Scene transition | 12–20 | `linearTiming` for fades/blurs; `springTiming` for slides |
| Slow camera push | Entire scene | `interpolate` scale `1 -> 1.03–1.06` |

- **One focal move at a time.** Secondary elements follow 4–8 frames later.
- **No linear motion on visible UI** except tickers, counters, and progress bars.
- **Leave faster than you arrive.** Overlap entrances ~4 frames before the prior spring settles.
- **Distance follows size.** Small labels travel 20–40 pt; full-frame panels travel 80–160 pt.
- **Settle cleanly, stay gently alive.** Primary text and cards settle at full fps (never `posterize` primary card or headline entrances — stepping a 20-frame entrance looks like 10 fps lag). During holds, keep subtle secondary motion alive: gliding `<Code activeLine>`, pulsing status dot, hairline progress bar, or gentle ambient drift.
- **Cut on beats.** With music, align cuts to `useBeats`; trigger entrances on the beat so they land 6–10 frames later.

## 4. Art Styles (`<ThemeProvider>` & 10-Style Matrix)

Mount `<ThemeProvider theme={STYLE}>` once at the root. Blocks, charts, maps, diagrams, `<CodeWindow>`, `<BrowserFrame>`, and `<Captions>` inherit it automatically; explicit props still override.

### Style Exports

| Export | Signature | Notes |
|---|---|---|
| `<ThemeProvider>` | `<ThemeProvider theme={id \| preset}>` | Resolves the style once for the subtree; nest to restyle an act |
| `useTheme` | `() => StylePreset` | Nearest provider's style (`editorial-folio` without one). Read in component body, not inside `<Canvas draw>` |
| `stylePresets` | `Record<StyleId, StylePreset>` | The ten built-in presets below |
| `STYLE_IDS` | `readonly StyleId[]` | All ten ids in canonical order |
| `DEFAULT_STYLE_ID` | `"editorial-folio"` | Fallback for `useTheme` and `styleSchema` |
| `resolveStyle` | `(idOrPreset) => StylePreset` | Validates id or custom preset (`#rrggbb` palette colours) |
| `styleSchema` | `(options?: { default?, description? }) => SchemaType<StyleId>` | Schema enum field for Studio picker and `--props` |
| `toBlockTheme` | `(style) => BlockTheme` | Converts style to block theme |
| `toChartTheme` | `(style) => CustomChartPalette` | Converts style to chart palette (`series` + inks + mode) |
| `toGeoTheme` | `(style) => GeoTheme` | Converts style to map/diagram theme with 5-step ramp |
| `toCaptionTheme` | `(style) => CaptionTheme` | Style's caption config sized at `typography.scale.h2` |
| `contrastRatio` | `(a: string, b: string) => number` | WCAG 2 contrast ratio (`1..21`) for two `#rrggbb` colors |
| `readableInk` | `(background: string, style) => string` | Highest-contrast palette ink on `background` (`>= 4.5:1`, else black/white) |

Types: `StyleId`, `StylePreset` (`MotionTheme`), `StylePalette`, `StyleStatus`, `StyleTypography`, `StyleScale`, `StyleSurface`, `StyleMotion`, `StyleCut`, `CubicBezier`, `StyleBackground`, `StyleBackgroundKind`, `StyleCaption`, `StyleRegister`, `CaptionTheme`, `CustomChartPalette`, `ThemeProviderProps`.

### The Ten Presets (All Fonts Bundled Offline)

All five font families used by the presets (`Inter`, `JetBrains Mono`, `Newsreader`, `Oswald`, `Space Grotesk`) ship inside `nsh-render`, so every style renders identically on any machine.

| Id | Register | Ground / Accent | Display / Body | Motion | Captions |
|---|---|---|---|---|---|
| `editorial-folio` | Broadsheet feature | Warm paper `#f3ede2` / oxblood `#9e2a1f` | Newsreader 600 / Newsreader 400 | Slow spring (110/24), dissolves, 54 f hold | Paper card, oxblood underline |
| `risograph-cobalt` | Two-ink print | Newsprint `#f1ece0` / cobalt + neon pink | Space Grotesk 700 / 500 | Quick spring, slides | Pink highlight boxes, hard offset shadow |
| `atelier-bloom` | Soft studio | Blush `#fbf1ea` / rose `#ba4d69` | Newsreader 400 / Inter | Gentle spring (90/18), long holds | Reveal on rounded card |
| `neobrutal-zine` | Neobrutalist zine | Yellow `#ffe14a` / red `#ff3b21` + 4 pt black border | Space Grotesk 700 uppercase | Stiff spring (420/24), hard cuts | Pills with 6 pt hard shadow |
| `broadside-poster` | Letterpress poster | Bone `#ece3cf` / poster red `#d1241a` | Oswald 700 uppercase / Newsreader | Hard cuts, 0.35 exit ratio | Single word on black |
| `signal-magazine` | Dark magazine | Ink black `#121110` / signal orange `#ff5b1f` | Newsreader 600 / Inter | Match cuts, 48 f holds | Karaoke fill in orange |
| `swiss-precision` | International grid | White / red `#e2001a`, 12-col grid | Inter 700 (-0.035 em) / Inter | Wipes, 34-damping spring | Page, red active word + underline |
| `drafting-vellum` | Technical drawing | Vellum `#e9eeea` / drafting blue + safety orange | Space Grotesk 500 / Inter | Wipes, measured stagger | Orange highlight |
| `kinetic-broadcast` | Sports / news | Black `#0d0d0f` / lime `#c8ff2e` + magenta | Oswald 700 uppercase / Inter 600 | Whip cuts, 2 f stagger | Pop in lime |
| `tactile-candy` | Playful product | Lilac `#f2e8ff` / bubblegum `#ff5fa2` + mint | Space Grotesk 700 | Bouncy spring (220/12), slides | Pills with soft shadow |

Custom house style: spread a preset and override fields:
```tsx
const house = {
  ...stylePresets["swiss-precision"],
  id: "house",
  name: "House",
  palette: { ...stylePresets["swiss-precision"].palette, accent: "#0a7cff" },
};
```

## 5. Genre Playbooks

| Genre | Templates (`init --template`) | Styles | Key Craft Rules |
|---|---|---|---|
| **Launch / Promo** (15–45 s) | `product`, `pitch`, `event` | `signal-magazine`, `editorial-folio`, `kinetic-broadcast` | Hook on f0 -> reveal -> active demo (`BrowserFrame theme="dark"` + `Cursor` click >= 20 f after mount) -> one concrete stat/quote -> 2 s CTA + `QrCode`. One feature per video. |
| **Explainer / Code** (45–120 s) | `explainer`, `code` | `atelier-bloom`, `swiss-precision`, `drafting-vellum` | Show step map first (`Milestones`), walk 3–5 steps changing one thing per step. Code: <= 12 lines, >= 30 pt, glide `<Code theme="auto" activeLine={...} />` smoothly or `<CodeMorph>`. Voice leads picture by ~0.3 s. |
| **Data Story** (20–60 s) | `stats`, `chart`, `bar-race` | `signal-magazine`, `swiss-precision`, `risograph-cobalt` | Title states the claim ("Renders tripled in 6 months", not "Renders by month"). Highlight one series in `palette.accent`; mute the rest. Finish animating data, then hold >= 3 s. Bars start at 0; cite source at `scale.label`. |
| **Vertical 9:16** (15–30 s) | `social`, `listicle`, `quiz`, `lyrics`, `captions` | `neobrutal-zine`, `tactile-candy`, `kinetic-broadcast`, `broadside-poster` | Wrap text in `<SafeArea format="reels">`. Headline on f0. Burn in `<Captions mode="karaoke"\|"pill">` (2 lines max, 64–84 pt). Visual change every 1.5–3 s; loop cleanly where possible. |
| **3D Hero / Studio** (3–8 s shot) | Any + `<Scene3D>` | Match `background` to `palette.ground` (or transparent + `shadowCatcher`) | Elevated 3/4 camera (`EL 16°–22°`, `FOV 34°–36°`), exact floor contact `y` math, ease camera moves with `Easing.inOut(Easing.cubic)`, turn 90°–180° (not endless spin), `antialias={4}` for final render. Full physics in `reference/three.md`. |
| **Editorial / Podcast** | `quote`, `podcast`, `news` | `editorial-folio`, `broadside-poster`, `atelier-bloom` | Uniform hairline KPI cards (never `<CountFlip>`), `preset="glass"` or style-matched captions, generous paper whitespace. |

## 6. Anti-Slop Checklist (Before Final Render)

- [ ] Frame 0 shows the hook in words; last frame holds the ask still for >= 2 s.
- [ ] One `<ThemeProvider>` style and one unified chrome system across the entire film.
- [ ] `<BrowserFrame>` uses `theme="auto"` or `theme="dark"` on dark scenes; `<Effects>` sits **inside** its viewport, never wrapping window chrome.
- [ ] `<Captions>` uses `preset="glass"` or `<ThemeProvider>` styling (never loud yellow `bold` over parchment or dark cinema).
- [ ] Editorial KPI grids use hairline `<StatCard>` / `<Counter>` (never chunky `<CountFlip>` airport tiles).
- [ ] `<Glass>` cards sit over luminous gradients, shaders, or lit 3D — never pitch black.
- [ ] Primary entrances use full-fps springs/eases (never `posterize`); holds retain gentle ambient life.
- [ ] At most one visual effect per scene; zero clipped text, zero overlaps, `supermotion check` reports 0 errors.

## 7. Dissected Production Art-Direction Recipes (6 Proven Visual Worlds)

Six finished films, six repeatable systems. Every token below shipped in a real composition; copy the palette/type/motion triple, keep the structural habit, change the subject.

| World | Ground / ink | Accent | Type | Signature mechanic |
|---|---|---|---|---|
| Botanical Editorial | `#eeeae2` paper / `#152c2b` pine | `#709542` olive, `#d2f87a` lime | Geometric sans, -10 tracking on display | One focal point per act over a persistent hairline |
| Nested Studio Showcase | Slate `#3a4150`→`#0b0d12` / UI `#0d1117` | `#2f81f7` blue | Sans + mono, rasterized into textures | SVG → 3D → SVG → 3D monitor, slow sinusoid yaw |
| Industrial Robotics Lab | Concrete `#c9ccd0` / obsidian `#111113` | Hazard tape, `#ff4a00` status | Mono HUD + heavy extruded display | Spotlight opener → fluorescent flicker → PBR studio |
| Liquid Shader Showcase | Black / off-white `#fffcf2` flash | Refracted blue → amber | Sans 152 / mono 26 / serif italic 300 | SkSL hero surfaces, 1–2 s hard cuts |
| Tactile Thermal Print | Paper `#e1e0db` / ink `#0a0907` | Vermilion `#ff2414`, amber `#ffd155` | Bold sans + serif italic + mono | Thermal scan + print grain over mixed media |
| Obsidian Beat-Grid Launch | `#0b0b0b` / bone `#ece8e1` | `#fb6a22` safety orange | Condensed + Archivo + Plex Mono + serif | Every cut and SFX on a 132 BPM grid |

### 7.1 Botanical Editorial
- **Palette:** `#eeeae2` paper, `#152c2b` ink, `#53645e` sage, `#709542` olive, `#d2f87a` lime, `#b4bdb1` grey, `#29403d` card rows. Lime appears only on status chips and one disc.
- **Type:** DM Sans Medium. Hero 208 pt at -10 tracking, section 108 pt at -4, body 52, labels 30, footer 28. Place text by baseline: `y - lineHeight × 0.762` (ascent 0.992 / line 1.302).
- **Motion:** 0.8 s dissolves on `cubic-bezier(0.16, 1, 0.3, 1)`; springs `mass 1, stiffness 180, damping 20` rising 56 pt; card stagger 0.10–0.12 s.
- **Structure:** four 6 s acts (product, data, process, close) at 30 fps. Each act gets one focal element — a 208 pt word, a 248 pt number, a 3-card row, a 2-line statement — plus an olive 34 pt dot kicker, `01 / 04` counter, and nothing else.
- **Chrome:** 1536 pt hairline at y=945, 2 pt grey track with a 3 pt olive fill driven by elapsed/24 s. Ink cards `#152c2b` with `#29403d` inner rows; bars grey until the last one turns olive.

### 7.2 Nested Studio Showcase
- **Palette:** radial backdrop `#3a4150` at 38% cy → `#0b0d12` at 75% r. UI ground `#0d1117`, chrome `#161b22`, rails `#30363d`, accent `#2f81f7`, text `#e6edf3`, muted `#8b949e`, status `#7ee787` / `#79c0ff` / `#d2a8ff` / `#ffa657`.
- **Type:** DM Sans Medium + JetBrains Mono, rasterized into the SVG texture. Sizes are texture pixels at 1280×800, not frame points.
- **Stack, four levels:** logo SVG texture 256² → `Scene3D` cube (35° fov, 0.7/1.1 rad/s tumble) → composited into the UI SVG via `embeds` → one `svgTexture` on an unlit 1.68×1.05 screen plane inside the outer `Scene3D`.
- **Monitor build:** bezel rounded box 1.84×1.2×0.09 in `#2a2d33`, `metalness 1, roughness 0.35, clearcoat 0.6`; lathe neck; box base; plane floor with `shadowCatcher: 0.55`. Key directional 2.5 at `shadowMapSize 2048`, 4× MSAA, neutral tone mapping.
- **Motion:** camera orbits `12 · sin(0.4 t)` azimuth at 9° elevation, fov 30; body yaws `sin(t / 8 · 2π) · 52°`. The nested cube and UI progress share the same clock, so the inner render reads as live.
- **Reuse when:** the argument is containment — a UI containing a 3D object containing a mark.

### 7.3 Industrial Robotics Lab
- **Palette:** walls `#c9ccd0`, seams `#b9bcc0`, bench `#d7d9dc`, floor paint `#f3f3f0`, hardware `#111113` with `roughness 0.2, clearcoat 1.0`, hazard tape texture, HUD ink `#1c1d20`, status `#ff4a00`, warm light `#ffd6a8`.
- **Set:** 60×60 floor with color + normal + AO/roughness maps (tile 2.4, repeat 25), dashed reach ring r=2.05, tray outline, painted floor labels, 0.14-wide hazard strips, emissive wall strips at 2.2× level.
- **Lighting in three acts:** black + spot at 9.5, 17° angle, dust instances in the beam → four-slice fluorescent flicker (0.06 / 0.06 / 0.08 / 0.07 / 0.14 s, levels 0 → 0.75 → 0.08 → 0.78 → 1) → steady hemisphere `#f2f4f6`/`#8a8680` + key `#fff6ea` at 2.65 with `shadowMapSize 3072`, rim `#cfe0ff`, exp2 fog 0.045, bloom 1.2/0.4/0.025.
- **HUD:** mono only. 14 pt kicker at tracking 3, `04 / 07` counter top-right, five-line rolling terminal typed at 45 chars/s with a 2.5 Hz cursor and `#ff4a00` alerts. Reticle is projected with `projectToScreen` + `pixelSize`, drawn as four corner brackets with `PIECE 04 "m"` and `0.38 M FROM SLOT`.
- **Sound:** music -4 dB, room -18, servos -11, plus story-cued boot, blink, lights, curious, happy, tada hits so flicker and reticle land on audio.

### 7.4 Liquid Shader Showcase
- **Palette:** black ground, warm-white `#fffcf2` flash. Each shot self-colors: chrome warm `(1, .39, .08)` / cool `(.22, .39, .78)`; glass blue vs amber; aurora blue → magenta → orange with green, purple, aqua variants.
- **Type:** DM Sans Medium 152 pt at -6 (titles) and 174 at -7 (wordmark); JetBrains Mono 26–30 at tracking 3–4; Instrument Serif Italic 300 on the outro with three echo copies offset by -0.78 letter widths in `#fb6a22` / `#c4531c` / `#8a3712`.
- **Shot discipline:** 41 shots in 932 frames at 30 fps. Most cuts run 3–24 frames; holds are 68 (liquid chrome), 71 (screen capture), 195 (eclipse). No crossfades — hard cuts plus `scale 1 + 3(1-p)³`, 8× push, -3° skew, 28-row glitch slices, gaussian flash.
- **Hero surfaces:** liquid chrome raymarches 84 steps over a molten sphere with a studio env function; glass bends a flowing gradient through a lens with fresnel and chromatic offset; material cuts seven finishes (chrome, gold, carbon, pixel, ceramic, crystal, prism) from one SDF ring; aurora stacks five filament layers. The catalog shot lays rounded cards on an angled 3D plane with 16-sample shutter blur.
- **Reuse when:** the surface is the subject and type is a caption on it.

### 7.5 Tactile Thermal Print
- **Palette:** paper `#e1e0db`, print black `#0c0c0c`, vermilion `#ff2414`, deep red `#c91c14`, amber `#ffd155`, cream `#fffbea`, ink `#0a0907`, umber `#40220f`.
- **Surface:** one paper shader with three modes (light paper, print black, red field): fbm cloud, ±0.029 grain stepped at 24 fps, vignette. Thermal cut sweeps a hot band from y=970 downward at 134 px/frame, mixing `#ed0501` → `#ffa306` → `#fff0b3` and developing paper over frames 0.9–3.8. A 0.045 print grain sits over every non-live shot.
- **Type:** Inter Bold 54/46/42 at -1.25 tracking, Instrument Serif Italic 35/194 for asides and the wordmark, JetBrains Mono 19/23 for captions.
- **Mixed media:** pixel sprites from one atlas (12 slots, 32 px cells), green-keyed portrait footage through a 30° halftone screen, gzip-streamed vector ink paths (one set per frame), SVG labels and cursors, one radial stack light. Paper and grain unify them; colors do not match on purpose.
- **Cut rhythm:** 18 shots from 48 to 76 frames, a 4-frame thermal cut, then 7 / 8 / 6 / 10-frame M-O-V-E pulses before the signature.

### 7.6 Obsidian Beat-Grid Launch
- **Palette:** two colors only — `#0b0b0b` ground and `#ece8e1` bone. `#fb6a22` orange for alarm and heat, `#8a3712` ember for shading, `#76726c` grey for dimmed HUD.
- **Type:** Anton condensed for labels, Archivo Black for statements, IBM Plex Mono Regular/Medium/SemiBold/Bold for all HUD, Instrument Serif Italic for the closing line.
- **Timing:** 60 fps, `BEAT = 0.454522` s (132 BPM), downbeat at 2.14851 s, 16 sections pinned between beats 32 and 240. Scene windows are `beatFrame(start) → beatFrame(end)`, so re-timing the film means editing constants, not shots.
- **Beat mechanics:** global pump `1 + pulse(beat, 9) · 0.008`; drop flash `exp(-(beat - drop) · 7) · 0.55`; whooshes start 0.18 s before cuts; impacts and braam land on drops. HUD uses `mixBlendMode: "difference"` with corner brackets, BPM/bar, timecode, frame count, and section label.
- **Six reusable shader modules:** contour (fbm + well → lines), develop (ordered-dither duotone with a scan edge), horizon grid, animated grain + vignette, green key + halftone, and an 80-step gyroid tunnel. Palettes arrive as `uInk` / `uHot` / `uBone` uniforms, so one shader serves several scenes.

## 8. Director's 5-Step Workflow for Inventing a Fresh Art Style

Never start from a blank TSX file. Start from a thesis and end at a render.

1. **Moodboard and visual thesis first.** Name 2–4 references or one physical medium ("risograph on newsprint", "cleanroom robotics bay", "chrome sculpture under a strip softbox"). Write the thesis in one sentence. Before TSX, lock at most 4 colors, 2 fonts, 1 unifying surface or shader, and 1 motion feel. A fifth color or third font is a decision to cut something else.
2. **Soundtrack and beat grid first.** Pick or build the track, pull beats, and write the cut sheet on bars: `BEAT`, `DOWNBEAT0`, section starts, scene windows derived from `beatFrame()`. Book 4–6 SFX hits — impact, whoosh, tick, riser, braam — with whooshes 0.18 s before cuts and impacts on drops. If the edit cannot name its beat, it is not cut to music.
3. **One signature mechanic or tiny story.** Choose one: a physical metaphor (print developing), a nested screen, a mechanical reveal (flicker, arm, hatch), or one continuous camera journey. Give it a beginning, a turn or failure, and a resolution. Five generic feature cards are not a story.
4. **Mix real assets with one or two unifying passes.** Real fonts through `loadFontFile`, real footage and stills through `<Video>` / `<Img>`, real vector paths, real textures. Then unify them with a single `RuntimeShader` grain/duotone/light pass or a single `Scene3D` with matched environment, fog, and bloom. Vary subjects, never surface treatment.
5. **Direct in 2–3 visual passes.** Pass 1: `strip --every 1s` plus `check`, fix structure, dead frames, and margins. Pass 2: full-size stills at each beat midpoint and hold, delete clutter until one focal point remains per beat. Pass 3: scrub in Studio, then export with `--renderer gpu`. Do not polish before the structure works.

### Art Direction Brief (fill before writing TSX)

```md
Thesis:     <one sentence: medium + subject + feeling>
Palette:    ground #xxxxxx / ink #xxxxxx / accent #xxxxxx / signal #xxxxxx
Type:       <display + tracking> / <body> / <mono or serif accent>
Surface:    <the one shader, grain, texture, or 3D environment>
Motion:     <ease or spring> + <signature mechanic, one only>
Beat grid:  <BPM, downbeat, section beats, 4-6 SFX cues>
```

## 9. Reverse-Engineering an External Reference Video

Rebuilding a reference clip is a measurement job, not an inspiration job. Measuring frames rebuilt a 29.25 s, 60 fps launch promo (1755 frames, 11 scenes, one `nsh.tsx`) at SSIM 0.90–0.96 on every flat text, UI and logo beat. Reading a 16-tile mosaic instead rebuilt a second clip with every transition wrong: a hard-clipped slot roll (fixed prefix "Another ", masked rolling suffix, zero opacity change) became fade + translate; a ringed iris wipe (a black disc with a grey rim, later a white disc with a grey rim and a center dot) became a crossfade; a three-stage match cut (the disc's center dot splits into three avatars, which fly up-left into the header while "Hi " stays put and only the name rolls) became three unrelated entrances; a kicker and headline that translate and fade up on the same frames became a static kicker over an entering headline. None of it shows in a grid. All of it is plain in three consecutive full-res frames.

**Grids are for boundaries, never for motion.** A 12- or 16-tile contact sheet has one job: finding where beats start and end. Never read an animation, transition, clip mask or text swap off a grid, and never lay a 16-tile mosaic of the render beside one of the reference and call it matched. One tile every 1–2 s shows the holds and skips the 6–20 frames that carry the move, so every move in between collapses to "fade + translate".

### 9.0 Pick a fidelity tier first
Ask for the tier, or confirm it, before the first `ffprobe`: it fixes the crew, the frames opened per window and the acceptance bar.

| Tier | Budget | Matches | Crew | Frames to open |
|---|---|---|---|---|
| `1` Inspired | Low | Palette, typography and pacing for a different product and copy | 1 agent | One full-res still per beat, 2–3 frames across each hero transition. No pixel-matching, no SSIM. |
| `2` Faithful | Medium | Every beat, the type and layout, the major wipes and swaps; 0.93–0.96 SSIM on 1:1 beats | 1 orchestrator + 2–3 chunk workers (3–4 beats each) | Single frames every 4–6 frames across cuts and swaps, plus 1:1 `[nsh \| ref]` pairs at mid-transition. |
| `3` Exact 1:1 (Per-Scene Swarm) | Max | Frame-accurate easing, hard masks, ringed wipes and match cuts that hold at 0.25x and on a single-frame step | 1 orchestrator + 1 worker per beat (`beat-01.tsx` … `beat-N.tsx`) | Single frames every 2–3 frames across its 2–4 s slice, a `--frames START-END` GPU render loop, and 1:1 `[nsh \| ref]` pairs at start, mid-motion, hold and exit. |

Tier 3 is a swarm. Four rules:
- **Orchestrator runs 9.1 once, then writes `tokens.ts` and `timeline.ts` before spawning.** `timeline.ts` holds exact `from`/`to` frame ranges and every match-cut handoff coordinate: "Beat 3 exits with an 8 px orange dot at (960, 540); Beat 4 starts from that exact dot." Workers spawn only after both files exist.
- **Each scene worker owns one `beat-NN.tsx`.** It extracts 15–25 consecutive full-res frames for its 2–4 s window, renders only its own range (`supermotion render nsh.tsx --renderer gpu --frames START-END`) and iterates against the same frames of `ref.mp4`. Workers run in parallel; nobody edits another beat's file.
- **Orchestrator mounts every beat module in `nsh.tsx` and verifies the seams.** 1:1 `[nsh | ref]` pairs at `f_cut - 4`, `f_cut` and `f_cut + 4` for every boundary, then final `check`, `audio analyze` and per-window SSIM as in 9.6.
- **Look-Dev Visual Gate before the swarm fans out.** Build one hero object and one mid-transition frame at 1:1 full res first — the glossy icon, the liquid morph, the ringed wipe — open both PNGs yourself, and only spawn parallel beat workers once those two frames genuinely read as the intended material. A swarm multiplies whatever the look-dev frame gets wrong, budget included.

### Medium routing
Every visual element belongs to one medium. Pick it before writing TSX; the wrong medium is the most expensive mistake in the whole job, because it survives timing and easing fixes.

| Element | Medium | Never |
|---|---|---|
| Type, labels, HUD, captions | Native `Text`/`View`, `<GlassPill>`, `<BlurRevealText>` | Traced glyph outlines, blurred screenshots of text |
| Glossy 3D icon, badge, liquid morph | `<GlossyJelly>` / `<GooeyMorph>` for inflated analytic glass; `<Scene3D>` with PBR materials when real light, contact shadow or camera parallax is on screen | Layered CSS blurs, an `<Img>` cut-out pretending to be 3D |
| Flat logo, glyph, silhouette, map | Clean smooth cubic-Bezier `<Svg>` or a `<Path>` from the vector source | Staircase polygon `<ClipTo path>` traced off a raster frame |
| Photograph, film still, rendered plate | An explicit high-res `<Img>` asset (or `<Video>` for motion) at 1.5–2x its on-screen size | Re-drawing it in vector primitives to "save" an import |

Tracing a flat vector from a reference is legitimate when the source is vector-shaped; tracing a photograph, or rebuilding a 3D object out of clip paths, is not. When the reference itself is the asset (a screen recording, a product photo), say so in the sheet and use the asset.

### 9.1 Probe, then find the windows
- **Probe:** `ffprobe -v error -select_streams v:0 -show_entries stream=r_frame_rate,width,height,nb_frames,duration -of default=nw=1 ref.mp4`. Rebuild at the same fps and frame count, so frame N is the same frame in both files.
- **Contact sheet, boundaries only:** `ffmpeg -i ref.mp4 -vf "select='not(mod(n,110))',scale=320:-1,tile=16x1" -frames:v 1 ref-strip.png` (110 = 1755 / 16). Mark the tiles where the scene changes; each one gives the half-second to search.
- **Cut timestamps:** `ffmpeg -i ref.mp4 -vf "select='gt(scene,0.2)',showinfo" -fps_mode vfr -f null - 2> cuts.log`, then `grep -o 'pts_time:[0-9.]*' cuts.log`. Scene detection trips on hard cuts only; dissolves, wipes and slides do not trip it.
- **Motion windows:** `ffmpeg -i ref.mp4 -vf "select='gte(scene,0)',metadata=print:file=-" -f null - 2>/dev/null | paste - - | awk -F= '$NF+0 > 0.01'` prints `frame`, `pts_time` and a change score for every frame that moved (raise or lower the `0.01` until still frames drop out). A run of moved frames between two still stretches is one animation: text swap, avatar flight, card entrance, dial sweep, price morph, dot wave. Its first and last frame bound the window.
- **Audio:** `ffmpeg -i ref.mp4 -vn ref-audio.wav`, then `supermotion audio beats ref-audio.wav` for BPM, beat times and onsets. Every cut sits on a bar line; one that does not is a misread cut.
- **Zooms:** crop and upscale anything you must read exactly: `ffmpeg -ss 5.5 -i ref.mp4 -frames:v 1 -vf "crop=640:120:0:120,scale=2560:-1" ref-zoom-code.png` for cap heights, hairline positions and icon geometry.
- **Fetch:** take the file from a public syndication API or the page's own CDN. If a host answers with a CAPTCHA or an anti-bot interstitial, use another public mirror or stop. Never script around the gate.

### 9.2 Extract in-between frames for every window
A cut at `t_cut` is a window from `t_cut - 0.35 s` to `t_cut + 0.35 s` (±21 frames at 60 fps). Every intra-beat animation is a window from 3 frames before its first moved frame to 3 frames after it settles. For each window:
- `ffmpeg -ss 1.15 -t 0.7 -i ref.mp4 -vf fps=15 ref-x-%03d.png` (a cut at 1.5 s): 11 full-res frames, one every 4 source frames at 60 fps (every 2 at 30 fps). File `001` is `t0`; file `n` is `t0 + (n - 1)/15 s`. No `scale`: a downscaled frame hides clip edges, rims and weight.
- Read them in order, one per look, or 2–3 per turn, each at full size. Write down per frame what moved, what appeared or vanished, and where. A window whose frames you have not opened is unmeasured and gets no TSX.

### 9.3 Five-question motion forensic check, per window
Answer all five from the 9.2 frames, in writing, before the beat sheet. The parenthetical answers are what the mosaic hid.
1. **Mask/clip or opacity fade?** Does the moving element clip cleanly against an invisible box (`overflow: "hidden"`) at full opacity, or does it crossfade or blur? A glyph sliced flat at a horizontal edge while the rest of the line stays sharp is a mask. ("Another " fixed; the suffix rolls through a clipped slot; zero fade.)
2. **Wipe geometry?** Is the background switch a hard cut, a fade, or an expanding or shrinking shape? For a shape: fill, rim, center dot, and the frame on which it fills the screen. (A black disc with a grey rim; later a white disc with a grey rim and a center dot.)
3. **Element continuity (match cuts)?** Does a shape, dot or avatar from beat N transform, split or fly into its beat N+1 home? Track its `(x, y, scale)` across 5–8 consecutive frames and write the numbers down. (The center dot splits into three avatars, which fly up-left into the header.)
4. **Fixed vs moving spans?** Which words stay pixel-stationary while only a sibling span animates ("Another ", "Hi ")? Which separate elements move on the same frames? (Kicker and headline translated and faded up together; the kicker was no fixture.)
5. **Exact type scale and weight?** Cap height, weight, tracking and baseline `y` measured on a full-res zoom crop, never on a thumbnail. A 2 pt cap-height error or one weight step shows at 1:1 and vanishes in a grid.

### 9.4 Write the brief and the beat sheet before any TSX
Fill the 6-line brief in Section 8 from the stills: sample the palette, measure the type, name the one motion thesis, write down the beat grid. Then write a beat sheet at the reference's fps (60 here) with one row per scene: `#`, time range, frame range, what is on screen, the mechanics (what moves, how, for how many frames) and a **Translates to** column that classifies every beat honestly:
- **1:1:** flat 2D, SVG, SkSL, motion graphics (text, hairlines, pills, ticks, dots, type-on). Rebuilt with `Text`, `View`, `Svg`, `RuntimeShader`.
- **Approximation:** photographed or rendered 3D, shallow optical depth of field, heavy motion blur. A `Scene3D` with PBR materials and a tilt-shift `Fx` band reads the same at speed; it is not pixel-faithful and the sheet says so.
- **Out of scope:** live-action actors, rigged characters, AI-generated footage. Restage or cut the beat.

Every transition and intra-beat animation gets its own row with its frame range and the five answers from 9.3. Name the trickiest shot; it sets the budget. In the promo, ten of eleven beats were 1:1 and the 1.5 s keycap opener was the approximation.

### 9.5 Build one module per beat, pinned to the sheet
Each scene is its own component with `from` and `duration` taken from the sheet's frame ranges; scene constants sit at the top of the file next to `FPS`, so a re-time edits numbers, not shots. Build every element in the medium 9.0 routed it to: type and HUD in native `Text`/`View` with `<GlassPill>` and `<BlurRevealText>`; a glossy 3D or liquid object in `<GlossyJelly>`/`<GooeyMorph>` (analytic inflated glass) or `<Scene3D>` (real lights, contact shadow, parallax); a flat logo or silhouette as a smooth cubic-Bezier `<Svg>`; a photograph or rendered plate as an explicit high-res `<Img>`. A surface that exists only in the reference (a ripple-ring card, a dot matrix) is a `<RuntimeShader>` SkSL shader with uniforms, not a PNG. Build the mechanic the sheet names: a clipped slot is an `overflow: "hidden"` `View` around the rolling span, not a fade; a ringed iris is a `View` disc with `borderWidth` or a `<ClipTo circle>` over the incoming scene, not a crossfade; a match cut is one element keyframed across the cut, not two entrances.

**Visual craft gate — no SSIM-gaming.** A high similarity score never outranks what a 1:1 frame shows. These have been used to lift SSIM and every one of them is a defect:
- a dot-matrix or pixel-grid dump standing in for a gradient, a blur, a glyph or a 3D surface;
- a jagged staircase `<ClipTo path>` polygon traced off a raster silhouette instead of a clean cubic-Bezier or `<GlossyJelly>`;
- a blocky blur dissolve (5–7 quantized opacity steps, or coarse per-cell blur) standing in for a continuous liquid morph;
- a still frame parked through a move the reference animates, timed so the average score stays high;
- a downscaled or re-encoded copy of the reference comped in as a "render".

If a beat only matches by those tricks, it is unbuilt. Rebuild it in the medium from 9.0, then measure again.

### 9.6 Verify 1:1, window by window
Render with `--renderer gpu`, then never judge fidelity from a 16-tile strip. `strip` keeps its Section 8 job (structure, dead frames, margins); matching is done on single frames.
1. **Find the worst frames:** `supermotion diff out/video.mp4 ref.mp4 -o out/diff.png` prints per-frame similarity, names the worst frame and writes that one frame as `[nsh | ref | diff]` at full size; exit 1 when any frame is below `--threshold` (default `0.98`).
2. **One pair per image, full res:** `ffmpeg -ss 1.5 -i out/video.mp4 -ss 1.5 -i ref.mp4 -frames:v 1 -filter_complex "[0:v][1:v]hstack" out/pair-0090.png` (`-ss` is `frame / fps`). Extract these at `f_cut - 4`, `f_cut` and `f_cut + 4` for every transition; at the midpoint of every intra-beat motion (slot roll, avatar fly, wipe, odometer, dot wave); and at each beat's settled hold.
3. **Open every pair, one by one,** and answer the five questions from 9.3 against the render. Fix every mechanic mismatch (a fade where the reference clips, a missing rim, a prefix that moves) before touching timing or easing. Then play both files in a synced dual player at 0.25x (0.15x inside a transition) and single-frame step each window until the move starts, lands and settles on the same frame. A spring that settles 4 frames late, a dissolve that runs 12 frames instead of 6, or a match cut that lands a frame early is invisible at 1x and obvious at a frame step.
4. **Numbers, per window:** `supermotion check nsh.tsx` at 0 errors (read every warning, keep only the intentional ones such as ghosted odometer digits and roll overlaps, report the count). `supermotion audio analyze nsh.tsx` for integrated LUFS, true peak and clipped samples (the reference track used as-is measured −14.7 LUFS, −0.86 dBTP, 0 clipped). Per-window SSIM at the reference's resolution: `ffmpeg -i out/video.mp4 -i ref.mp4 -lavfi "[0:v]scale=640:360[a];[a][1:v]ssim=stats_file=ssim.log" -f null -`, averaged per 2 s window (120 frames) and reported in three groups: transitions, UI/text beats, and 3D/DOF approximations. The single `All:` figure hides the story: in the promo, flat text, UI and logo beats sat at 0.90–0.96, shader surfaces at 0.85–0.86, the keycap opener at 0.77 and the dot ripple at 0.56. Judge 1:1 beats against 0.90, approximations by eye, and name the lowest windows in the report.
5. **Never trade a visible artifact for a score.** SSIM is a regression check on work already cleared by eye at 1:1, not a target to optimise. Dot dumps, staircase clip paths, quantized blur dissolves and parked stills all raise the number while wrecking the frame; a window that needs one of them is a window whose medium is wrong (9.0), not a window whose score needs lifting. Re-check the hero object and one transition frame at 1:1 whenever a "fix" moves SSIM by more than a point — a jump that large is usually an artifact, not an improvement.
