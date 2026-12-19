---
name: supermotion
description: Makes, edits and renders launch, promo and explainer videos, social videos, animated charts, 3D shots, intros, lower thirds, captions or subtitles, GIFs and motion graphics from TSX with supermotion, a Remotion-style renderer, including vertical 9:16 clips for Reels, TikTok and Shorts. Use when asked for any of these, or when a project has a video.tsx that imports supermotion.
---

# supermotion

supermotion renders a TSX composition to MP4, MOV, WebM, GIF, WebP, APNG, or PNG/JPEG stills. Every frame is a pure function of its frame number, so the same file produces bit-identical frames at any worker count. Run `supermotion skill` to print this guide, or `supermotion skill <page>` for any reference page in Section 4.

## 1. Creative Direction & Hard Anti-Slop Bans

Plan the film before writing a single line of TSX. Read `reference/design.md` for the full 10-style token matrix, typography scale, motion physics, and genre playbooks. For a new look, read Sections 7–8 there: six dissected style recipes and the 5-step art-direction workflow with a fill-in brief. To rebuild a reference video, pick a fidelity tier first (Section 9.0): `1` Inspired borrows palette, type and pacing; `2` Faithful matches every beat and major transition at 0.93–0.96 SSIM; `3` Exact 1:1 runs a Per-Scene Swarm (one worker per `beat-NN.tsx`) for frame-accurate masks, wipes and match cuts. Then follow Section 9 exactly: in-between frames per window, the 5-question motion forensic check, and 1:1 `[nsh | ref]` frame pairs at every transition, motion midpoint and hold. A 12/16-tile grid finds scene boundaries only; never read or match motion on one.

### Plan First
1. **Lock the beat sheet and audio sync.** One idea per beat, concrete numbers instead of adjectives ("40 s per render" beats "blazing fast"), hook words visible on frame 0 (or within 10 frames), and a final ask held still for at least 2 s. When cutting to music or voice, pull beat times with `useBeats` or drive scene windows from `<Narration>`.
2. **Design one unified chrome system.** Define one consistent top-left act kicker, top-right telemetry readout, and bottom thin progress hairline at the root and keep its margins, font, and tracking across every act. Never invent ad-hoc HUD shapes mid-film.
3. **Pick ONE `<ThemeProvider theme={STYLE}>` preset per film or act.** Read `palette`, `typography`, `surface`, and `motion` from `useTheme()` or `stylePresets[STYLE]`. Never mix clashing light/dark chrome or ad-hoc hex colors.
   - Editorial / broadsheet: `editorial-folio`, `signal-magazine`, `broadside-poster`
   - Technical / explainer / data: `swiss-precision`, `drafting-vellum`, `atelier-bloom`
   - High-energy / vertical / print: `kinetic-broadcast`, `risograph-cobalt`, `neobrutal-zine`, `tactile-candy`
4. **Keep holds gently alive.** Primary headlines and cards settle cleanly at full fps with `spring({ ..., config: theme.motion.enterSpring })` or `Easing.out(Easing.cubic)` — never `posterize` on primary entrances. Once settled, keep subtle secondary life running (gliding `<Code activeLine>`, pulsing status dot, thin progress hairline, ticking counter, or slow ambient float).

### Never Ship This

- **Never wrap `<BrowserFrame>` or window chrome inside `<Effects>` bloom or chromatic aberration.** Outer chrome blooms into red/white halos. Apply `<Effects split={...}>` **inside the viewport** around the media content only.
- **Never put a light-mode `<BrowserFrame>` on a dark scene.** Use `theme="auto"` (default, inspects `useTheme()` ground luminance) or `theme="dark"`.
- **Never put loud yellow `<Captions preset="bold">` pills on editorial parchment or dark cinematic scenes.** Use `preset="glass"` (translucent scrim + crisp border + accent active word) or let `<ThemeProvider>` supply its matched style caption.
- **Never put `<CountFlip>` split-flap airport tiles inside editorial KPI grids.** Use uniform hairline `<StatCard>` or `<Counter>` cards with tabular figures and zero muddy shadows.
- **Never put `<Glass>` cards over a pitch-black void (`#000`–`#080c16`).** Frosted glass needs light to scatter — paint a luminous atmospheric gradient, nebula, WebGPU field, or lit 3D scene behind it.
- **Never leave orphaned `projectToScreen` leader lines or clipped callouts.** Always guard `!Number.isNaN(pt.depth)`, clamp 2-line spec callouts (`TITLE` + `METRIC / ROUGHNESS`) inside safe margins (`96 pt` at 1080p), and connect each leader to a visible anchor.
- **Never shoot 3D product or gallery scenes from flat eye-level (`EL < 12°`) or let meshes sink through floors.** Frame from `EL 16°–22°`, `FOV 34°–36°`, and compute every resting `y` from exact surface-contact math (`torus` lies flat in XZ by default — rotate `[90, 0, 0]` to stand upright; see `reference/three.md`).
- **Never ship stock filler.** No "Lorem ipsum", "Welcome to", "Revolutionary", spinning logos without story reason, all-`fade-up` entrances, dead-frozen holds, or stacked blur + glow + particles (at most one effect per scene).
- **Never game a similarity score.** Dot-grid dumps, staircase polygon clip paths, quantized blur dissolves and parked stills lift SSIM while wrecking the 1:1 frame; route the element to its real medium (`reference/design.md` 9.0) instead, and gate the look on one hero object and one transition frame at full res before fanning out.

### Safe Margins & Type Scale (at 1920x1080)
- Outer margin: **96 pt** on all four edges (`<SafeArea format="reels">` at 1080x1920).
- Minimum sizes: hero `120–180 pt`, title `96+ pt`, body `36+ pt`, captions `28+ pt`, chart axes `22+ pt`.
- Hold text at least `2 s + 0.3 s` per word; transitions `12–20` frames; exits shorter than entrances (`theme.motion.exitDurationRatio`).

## 2. Five High-Craft Composition Blueprints

### 1. Editorial 2D + Transparent 3D Hybrid
Warm parchment (`editorial-folio`) with subtle edge vignette, 2-line Newsreader headline (italic accent second line), `1px` hairline vertical divider, 3 uniform hairline `<StatCard>` / `<Counter>` KPIs (no drop shadows), transparent 4× MSAA `<Scene3D>` with `shadowCatcher` floor (`rotation={[-90, 0, 0]}`), and clamped 2-line frosted `projectToScreen` callouts.

```tsx
<Scene3D width={900} height={820} camera={cam} environment="studio" shadows antialias={4}>
  <Light type="directional" intensity={2.4} position={[4, 7, 5]} />
  <Mesh geometry="plane" args={[10, 10]} rotation={[-90, 0, 0]} material={{ shadowCatcher: 0.38 }} />
  <Mesh geometry="roundedBox" args={[1.6, 1.0, 1.1, 0.14]} position={[0, 0.5, 0]} material={materials.chrome} />
</Scene3D>
```

### 2. Atmospheric WebGPU / Shader + Frosted `<Glass>` HUD
Full-frame luminous `nsh-webgpu` `<Canvas>` nebula/ribbon field (or `<MeshGradient>` / `<Aurora>` with bright mid-frame energy), three evenly balanced `<Glass blur={24} radius={20}>` telemetry cards with `1px` specular rim, and a full-width color-graded `<Spectrum bands={48} kind="bars">` anchored above the bottom chrome hairline.

```tsx
<AbsoluteFill>
  <MeshGradient colors={["#0f172a", "#1d4ed8", "#7c3aed", "#0891b2"]} speed={0.4} />
  <View style={{ flexDirection: "row", gap: 24, paddingHorizontal: 96, marginTop: 140 }}>
    <Glass blur={24} radius={20} style={{ flex: 1, padding: 28 }}>{/* mono kicker + aligned KPI */}</Glass>
  </View>
  <Spectrum src="assets/track.wav" bands={48} kind="bars" style={{ position: "absolute", left: 96, bottom: 84, width: 1728, height: 220 }} />
</AbsoluteFill>
```

### 3. Dark Browser Video + Inner-Viewport `<Effects split>` + `<Loupe>`
Dark `<BrowserFrame theme="dark">` containing a single `<Video>` wrapped inside `<Effects split={splitAt}>` (single decode, crisp chrome, glowing vertical split handle), a circular 2.2× `<Loupe focusX focusY contentWidth contentHeight>` callout, and a right-side active-passes spec card.

```tsx
<BrowserFrame theme="dark" url="app.example.com/grade" style={{ width: 1120, height: 680 }}>
  <Effects split={splitAt} chain={[Fx.bloom({ intensity: 0.45, threshold: 0.78 }), Fx.chromaticAberration(3), Fx.filmGrain({ amount: 0.05 })]}>
    <Video src={clip} muted style={{ width: "100%", height: "100%" }} />
  </Effects>
</BrowserFrame>
```

### 4. Architectural 3D PBR Studio
Elevated 3/4 camera (`EL 16°–22°`, `FOV 34°–36°`) framing a floating dark plinth island cleanly surrounded by studio space. Compute every resting `y` from `plinthTop` (`sphere: +r`, `box/cyl: +h/2`, `flat torus: +tube`, `upright torus [90,0,0]: +R+tube`). Pair one directional shadow key (`2.2–2.8`) with inverse-square colored rim point lights (`intensity 12–20` at distance `3–4`), clamped `projectToScreen` material callouts, and a live sun-sweep HUD bar.

```tsx
const PLINTH_TOP = 0.25;
<Scene3D width={1920} height={1080} camera={cam} environment="studio" shadows antialias={4} toneMapping="aces">
  <Light type="directional" intensity={2.5} position={[4, 7, 4]} />
  <Light type="point" color="#38bdf8" intensity={16} position={[-3.2, 2.4, -2.5]} />
  <Mesh geometry="roundedBox" args={[5.2, 0.5, 3.6, 0.06]} position={[0, 0, 0]} material={{ color: "#151922", roughness: 0.72 }} />
  <Mesh geometry="torus" args={[0.55, 0.14]} rotation={[90, 0, 0]} position={[1.1, PLINTH_TOP + 0.55 + 0.14, 0]} material={materials.gold} />
</Scene3D>
```

### 5. Code Walkthrough + Compact Data Viz
`<CodeWindow theme="auto" badge="..." status="...">` wrapping `<Code theme="auto" lineNumbers activeLine={line()} />` driven smoothly with `Easing.inOut(Easing.cubic)`, paired beside a compact responsive `<BarChart>`, `<LineChart>`, `<WorldMap>` (microstates `SG`, `HK`, `MT`, `BH`, `MC` supported), or `<TexWrite>` that finishes drawing before the hold.

```tsx
<CodeWindow theme="auto" title="pipeline.tsx" badge="60 FPS" status="Deterministic">
  <Code theme="auto" lang="tsx" source={SRC} lineNumbers activeLine={line()} fontSize={28} />
</CodeWindow>
```

## 3. The Loop, Six Hard TSX Rules & Key Gotchas

### The Loop
1. **Scaffold:** `supermotion init my-video [--template NAME] [--format 16:9|9:16|1:1] [--style STYLE]`. (`supermotion init --list` lists all 20 templates.)
2. **Verify mount:** `supermotion compositions my-video/video.tsx` must print your composition id (it does not run component bodies).
3. **Check & storyboard:** Run `supermotion check my-video/video.tsx` (fix all `MOTION_E*` errors) and `supermotion strip my-video/video.tsx -o out/board.png --every 1s --cols 6`.
4. **Inspect key stills:** Run `mkdir -p out` first (renders never create parent folders), then:
   `supermotion still my-video/video.tsx --frame 0,45,end -o out/still.png --renderer gpu`
   Read every PNG. Check margins, contrast, overlap, and 3D floor contact before rendering video.
5. **Final render:** Always pass `--renderer gpu` when a GPU is available:
   `supermotion render my-video/video.tsx -o out/video.mp4 --renderer gpu`
   Alpha: `--codec prores4444 -o out/x.mov` or `--codec vp9 -o out/x.webm` (`background="transparent"`). GIF: `--scale 0.5 --fps 30` (50 fps max).
6. **Verify output:** `supermotion inspect out/video.mp4` and `supermotion audio analyze my-video/video.tsx`. When matching a reference, `supermotion diff out/video.mp4 ref.mp4` names the worst frame; judge only on individual full-res `[nsh | ref]` pairs (Section 9.6), never a 16-tile strip.

### Six Hard TSX Rules
1. **`frame()` is an accessor, not a number.** Components execute once at mount. Call `frame()` inside JSX or inside functions JSX reads. `const f = frame()` at the top of a component freezes at frame 0 forever.
2. **Pure frame determinism.** Drive motion from `frame()`, `useAnimatedFrame()`, `spring()`, `interpolate()`, or `useTimeline()`. Never use `Date.now()`, `crypto`, `requestAnimationFrame`, or mutable JS counters. Use `random("seed")` or `createRandom(seed)`.
3. **Solid single-instance JSX pitfall.** `const el = <Video src={clip} />` creates ONE live node: mounting `{el}` twice moves it to the second parent instead of cloning. Wrap reusable subtrees in a component function (`<Clip />`), and use single-pass `<Effects split={...}>` for before/after comparisons.
4. **Import local assets; gate remote URLs.** Use `import clip from "./assets/clip.mp4"` and `import img from "./assets/photo.png"` (a plain string in `<Img src="./photo.png" />` draws nothing). `<Audio src="assets/tone.wav" />` is relative to the `nsh.json` folder. Remote `http(s)` URLs require `--allow-network`.
5. **Voice ducking defaults.** `<Narration>` defaults `voice={true}`, so `<Audio duckUnderVoice />` ducks under it automatically. Exact `VoiceDuck` keys: `{ depthDb, attack, hold, release, mergeGap }`.
6. **Points, ems, and NSH tags.** Layout lengths are numbers in points (`width: 400`, never `"400px"`); percentages are strings (`"50%"`). `<NumberWheel digitWidth>` is an **em multiplier** (default `0.62`, range `(0, 4]`, not pixels). HTML tags (`<div>`, `<span>`) and `className` fail to bundle — use `View`, `Text`, `Img`, `style`, and `class`.

### Common Errors

| Code | Cause | Fix |
|---|---|---|
| `ERR_MOTION_COMPOSITION` | Missing `mount(() => <Composition ... />)` or duplicate `id` | Mount one composition per unique `id` |
| `ERR_MOTION_BUNDLE` | Lowercase HTML tag (`<div>`), missing import, or TSX syntax error | Use `View`/`Text`/`Img` and fix the reported line |
| `ERR_MOTION_ENGINE` | Component threw while rendering a frame (bad prop, sound rate, etc.) | Fix the element named in the error |
| `ERR_MEDIA_IO` / `ERR_MEDIA_FFMPEG_FAILED` | Missing output folder or missing `ffmpeg` | Run `mkdir -p` first; install `ffmpeg` or set `FFMPEG` |
| `remote media needs --allow-network` | Unflagged `http(s)` media or font URL | Pass `--allow-network` or import the file locally |

## 4. Reference Router

Run `supermotion skill <page>` or read `skills/supermotion/reference/<page>.md`. Legacy names (`story`, `styles`, `code`, `charts`, `geo`, `effects`, `video`, `shapes`, `audio`, `voice`, `captions`, `fonts`, `templates`, `studio`, `output`, `animation`, `timing`, `transitions`, `morph`, `tex`, `text`, `lottie`, `data`, `timeline`, `spec`, `craft-motion`, `storyboard`, `genre-*`) resolve automatically as aliases.

| Page | Read when you need |
|---|---|
| `design` | Story beats, spec constants, 10-style token matrix (`STYLE_IDS`), grid/margins, typography scale, motion physics, genre playbooks, anti-slop checklist, reverse-engineering a reference video (in-between frames per window, 5-question motion check, 1:1 frame pairs; grids are for boundaries only) |
| `three` | 3D scenes (`Scene3D`, `Mesh`, `Text3D`, glTF), primitive axes (`torus` XZ!), resting-on-plinth `y` contact math, `EL 16°–22°` camera framing, physical lights, `projectToScreen` callouts; §7 external assets: Sculta CAD `.glb` + blueprint `.svg`, Baku headless Blender `.glb` + Cycles RGBA passes, glTF transmission → opacity |
| `api` | Full index API & types, `Composition`, `Sequence`, `Loop`, `Freeze`, `series`, `transitionSeries`, `spring`, `interpolate`, `keyframes`, `useTimeline`, `Camera`, `MagicMove`/`TextMorph`, `Schema`, `batch`, `mcp`, Remotion migration |
| `blocks` | `<BrowserFrame theme>`, `<PhoneFrame>`, hairline `<StatCard>`, `<CodeWindow>`/`<Code activeLine>`, `<Terminal>`, `<Tex>`/`<TexWrite>`, `<NumberWheel>`, `<FitText>`, `<AnimatedText>`, `<RollingText>`, all UI blocks |
| `charts-geo` | Compact responsive `<BarChart>`, `<LineChart>`, `<AreaChart>`, `<PieChart>`, `<RaceChart>`, `<Gauge>`, `<WorldMap>` (incl. microstates `SG`/`HK`), `<Globe>`, `<MapRoute>`, `<FlowChart>`, `<Sankey>`, `<Gantt>`, diagrams |
| `media-fx` | `<Video>`, `<Img>`, `<AnimatedImage>`, `<Effects split>`, `<Fx.*>` (incl. `.cube` LUT), `<Glass>`, `<Loupe>`, `<Layer>`, `<Reveal>`, `<ClipTo>`, `<GlossyJelly>`, `<GooeyMorph>`, `<GlassPill>`, `<BlurRevealText>`, `<Svg>` (reactive `src` + Skia `svg::Dom`), `<Path>`, `<Morph>`, `nsh-webgpu` `<Canvas>`, `<Lottie>` |
| `audio-captions` | `<Audio duckUnderVoice>`, `<Narration>`, `supermotion voice`/`transcribe`, `useAudioData`/`useWaveform`/`useBeats`, `<Spectrum>`, `<Waveform>`, `<Captions preset="glass">`, SRT/VTT/Whisper/ElevenLabs |
| `review` | `check` (`MOTION_E/W` codes), `still`, `strip --onion`, `timeline`, `inspect`, `diff`, `audio analyze\|at\|beats`, 7-question director audit, `--renderer gpu`, codecs/output, 5 bundled OFL fonts, LAN Studio, 20 templates |
