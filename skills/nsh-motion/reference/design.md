# Design, Art Styles & Genre Playbooks

Plan the story, lock one style system, and storyboard stills before rendering video. Every art style in `nsh-motion` is a typed `StylePreset` that sets palette, typography, surface elevation, motion physics, background, and captions in one `<ThemeProvider>`.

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
1. Render one tile per second: `nsh-motion strip video.tsx -o out/board.png --every 1s --cols 6` (use `--every 500ms` for clips under 15 s; `--every 2s` or `--count 24` past 60 s; 50 MP max).
2. Add `--onion` to inspect motion trajectories across 3 prior frames.
3. Verify each tile: one obvious focal point, readable when scaled to 360 pt wide, consistent style tokens, nothing inside outer margins.
4. Render full-size key stills (`frame 0`, each beat's held frame, transition midpoints, `DURATION - 1`) and run `nsh-motion check video.tsx`.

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
- [ ] At most one visual effect per scene; zero clipped text, zero overlaps, `nsh-motion check` reports 0 errors.
