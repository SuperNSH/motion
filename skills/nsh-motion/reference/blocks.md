# UI Blocks, Code, Text & TeX Maths

Reusable motion UI blocks, syntax-highlighted code and terminals, renderer-measured typography, and RaTeX maths. Every component is a pure function of its frame and inherits `<ThemeProvider>` automatically unless overridden.

## 1. UI Blocks & Device Frames

Common props (`BlockBase`): `durationInFrames` (fades out over its last 12 frames), `theme` (`{ accent, foreground, background, fontFamily }`, defaulting to `toBlockTheme(useTheme())` or `DEFAULT_BLOCK_THEME`), and `style` (merged onto root). Colors must be `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, or `rgba()`. Text and strokes scale with `min(width, height) / 1080`.

### Taste Rules for Device Frames & KPI Cards
- **`<BrowserFrame theme="auto" | "dark" | "light">`:** Default `"auto"` inspects `useTheme().palette.ground` luminance so dark scenes automatically receive sleek dark macOS chrome (`#0f172a` bar, subtle hairline border) instead of bright white `#e5e7eb`. Pass `theme="dark"` explicitly on dark scenes outside a dark `<ThemeProvider>`. **Never wrap `<BrowserFrame>` inside `<Effects>`** — apply `<Effects split={...}>` inside its children around the viewport media only.
- **`<PhoneFrame theme="auto" | "dark" | "light">`:** Matches scene ground luminance by default.
- **`<StatCard>`:** Respects `useTheme().surface`: on flat/editorial styles (`shadow === "none"`), renders a crisp `1px` hairline card with zero muddy drop shadow and clean `KICKER / BIG NUMERAL / FOOTNOTE` hierarchy. Prefer uniform hairline `<StatCard>` / `<Counter>` rows over `<CountFlip>` split-flap tiles in editorial grids.

### Block Exports

| Export | Key Props | Draws |
|---|---|---|
| `DEFAULT_BLOCK_THEME` | `BlockTheme` | Default fallback block palette. |
| `BrowserFrame` | `url?, theme?: "auto" \| "dark" \| "light", children?` | Browser window with traffic lights and address bar around `children`. |
| `PhoneFrame` | `theme?: "auto" \| "dark" \| "light", children?` | Phone bezel around `children`. |
| `LaptopFrame` | `children?` | Laptop lid and base around `children`. |
| `StatCard` | `value, label, prefix?, suffix?, decimals?, countFrames? = 48, kicker?, footnote?, accentRule?` | Animated KPI card; hairline editorial styling under flat themes, responsive to numeric `style.width`. |
| `TitleCard` | `title, subtitle?, eyebrow?, align?` | Full-frame title with accent rule, eyebrow, and subtitle. |
| `LowerThird` | `name, title?, side?` | Left or right name/role lower third. |
| `QuoteCard` | `quote, author?, role?` | Full-frame pull quote with accent mark and attribution. |
| `ListReveal` | `items, numbered?, stagger? = 10` | Staggered rows (7 items max). |
| `Countdown` | `seconds` (`0.001..99`), `label?, doneLabel? = "Go"` | Ring countdown; `doneLabel` replaces numeral at 0. |
| `CallToAction` | `label, url?` | CTA pill with optional URL line. |
| `ProgressBar` | `position?, height?, color?, markers?, theme?, style?` | Composition progress bar (`markers`: frame numbers). |
| `Cursor` | `path: { frame, x, y }[], clicks?: number[], size?, color?` | Animated pointer in parent box with click ripples. |
| `Connector` | `from, to, bend?, drawFrames?, delay?, color?, width?, arrow?` | Curved connector in parent box. |
| `Watermark` | `text? \| src?, corner?, opacity?` | Subtle corner mark. |
| `SafeArea` | `format: "reels" \| "landscape" \| "square", guides?, children?` | Platform-safe margin container (`guides` overlays boundary lines). |
| `Badge` | `label, tone?: "accent" \| "neutral" \| "success" \| "warning"` | Pill badge. |
| `Milestones` | `items: MilestoneItem[], orientation?, stagger? = 14` | Dated steps (max 6 horizontal, 5 vertical). |
| `Comparison` | `before, after, labels?, split?: Animatable<number>` | Full-frame split-wipe comparison handle. |
| `Testimonial` | `quote, name, role?, avatar?, rating?` | Review card with stars and avatar. |
| `SocialPost` | `name, handle, body, avatar?, image?, likes?, time?` | Social card with optional image and engagement counts. |
| `Chat` | `messages: ChatMessage[], interval? = 40, typing? = 22` | Sequential chat bubbles with typing indicator. |
| `Notification` | `title, body?, app?` | System notification banner near top. |
| `EndScreen` | `title, subtitle?, actions?, logo?` | Closing title with action pills entering ~30 f in. |
| `LogoReveal` | `name, tagline?, markPath?` | Springing mark + word-by-word fitted name. |
| `SplitScreen` | `left, right, ratio?` (`0.05..0.95`) | Side-by-side full-frame split. |
| `PictureInPicture` | `children?, corner?, size? (0.05..0.9), inset?, aspect?` | Rounded PiP inset. |
| `Marquee` | `items, speed? = 4, size?, weight?` | Continuous looping marquee. |
| `Spotlight` | `x, y, radius, dim?, feather?, children?` | Full-frame dim overlay with soft circular cutout (`x`, `y` animatable frame pixels). |
| `Icon` | `path? \| svg?, size?, color?, strokeWidth?, filled?, drawFrames?` | 24-unit SVG path or markup (`drawFrames` traces stroke in). |
| `QrCode` | `value, ecc?: "L"\|"M"\|"Q"\|"H", size?, foreground?, background?, quietZone? = 4` | Byte-mode QR code (versions 1–10). |
| `qrMatrix` | `(value, ecc?) => boolean[][]` | Raw QR boolean matrix. |

Limits: `Icon` takes `path` or `svg` (no icon library is bundled). `ListReveal` caps at 7 rows, `Milestones` at 5 vertical / 6 horizontal, `Countdown` at 99 s, `QrCode` at version 10. Place `Cursor` and `Connector` in the same parent as the targets they point at.

## 2. Code & Terminal

Tokenization runs in the renderer via syntect (`code-tokenize` kit call) over bat's two-face grammars (`ts`, `tsx`, `js`, `rust`, `python`, `go`, `json`, `css`, `html`, `sql`, `bash`, `java`, `c`, `swift`, `kotlin`, `yaml`, `toml`, `diff`; anything else is plain text). Max 500 lines; tabs expand to 4 columns. Default font is bundled `JetBrains Mono` (`charWidth: 0.6` em, ligatures enabled on Latin tokens).

| Export | Key Props / Signature | Notes |
|---|---|---|
| `CodeWindow` | `title?, theme?: CodeTheme \| "auto", badge?, status?, statusRight?, accentColor?, style?, children` | Window chrome with 3 dots, clipping children. `theme="auto"` inherits `<ThemeProvider>` border, shadow, bar, monochrome dots, and accent; optional pulsing status bar. |
| `Code` | `source, lang?, theme? \| "auto", lineNumbers?, highlight?, activeLine?, activeLineSpan? = 1, accentColor?, focus?, diff?, fontSize?, charWidth? = 0.6, lineHeight?, fontFamily?` | All props reactive! Prefer fractional `activeLine={line()}` driven by `Easing.inOut(Easing.cubic)` so the translucent focus band and accent bar glide smoothly between lines instead of snapping `highlight`. |
| `CodeMorph` | `steps: string[], lang?, at: number, theme?, fontSize?, ...` | LCS word-level morph between `steps` (`at` in `0..steps.length - 1`); sized to the largest step so the panel never jumps. |
| `CodeTyping` | `source, lang?, cps? = 28, theme?, fontSize?` | Code-point typing with cursor; panel pre-sized to full source. |
| `Terminal` | `lines: { command, output? }[], prompt? = "$", cps?, outputDelay?, pause?, theme?, fontSize?` | Types commands then prints outputs sequentially. |
| `codeThemes` | `Record<"dark" \| "light" \| "dracula" \| "nord" \| "github" \| "monokai", CodePalette>` | Built-in code palettes. |
| `parseCodeHighlight` | `(spec: string \| undefined, lineCount: number) => Set<number>` | Parses 1-based specs (`"3"`, `"3-5"`, `"1, 4-6"`). |
| `useCodeTokens` | `(source: string, lang: string) => () => CodeLine[]` | Reactive token accessor (plain text in live preview). |

```tsx
<CodeWindow theme="auto" title="render.tsx" badge="GPU" status="Deterministic">
  <Code theme="auto" lang="tsx" source={SRC} lineNumbers activeLine={interpolate(frame(), [20, 80], [2, 6], { easing: Easing.inOut(Easing.cubic), extrapolateLeft: "clamp", extrapolateRight: "clamp" })} fontSize={28} />
</CodeWindow>
```

## 3. Measured & Kinetic Text

Layout and splitting run through the renderer's own font shaping so animated glyphs land exactly where a static paragraph puts them. Every component accepts `TextFont` props (`fontFamily`, `fontSize = 48`, `fontWeight = 400`, `fontStyle`, `letterSpacing`, `lineHeight`, `textAlign`, `color`).

| Export | Signature / Props | Notes |
|---|---|---|
| `useMeasureText` | `(options: MeasureOptions) => () => TextMeasure` | Returns `{ width, height, ascent, descent, lines }`. |
| `measureTextUnits` | `(component, font, text, by: "line" \| "word" \| "char") => () => TextLayout` | Renderer glyph/word/line boxes. |
| `textFit` | `(text, maxWidth, style?, overflow?: "clip" \| "ellipsis" \| string) => () => TextFitResult` | Truncates to fit one line of `maxWidth`. |
| `useTextFit` | `({ text, maxWidth, overflow?, ...font }) => () => TextFitResult` | Object-options form of `textFit`. |
| `breakLines` | `(text, maxWidth, style?) => () => string[]` | Wrapped line strings at `maxWidth`. |
| `FitText` | `<FitText within max min lines? = 1>text</FitText>` | Largest font size in `[min, max]` fitting `within` on `<= lines` lines. |
| `AnimatedText` | `<AnimatedText by? = "word" preset? = "rise" stagger? duration? = 18 delay? maxWidth? maxLines?>text</AnimatedText>` | Splits by `char`, `word`, or `line` (`textPresets`: `rise`, `fade`, `drop`, `scale`, `blur`, `wave`, `flip`, `slide`, `typewriter`, `bounce`). |
| `textPresets` | `readonly TextPreset[]` | The 10 `AnimatedText` presets. |
| `Typewriter` | `<Typewriter speed cursor delay maxWidth>text</Typewriter>` | Fixed-position character reveal (no layout jitter). |
| `Counter` | `<Counter from? to durationInFrames? decimals? separators? prefix? suffix? format? easing? />` | Animated counter (`format` overrides `prefix`/`suffix`). |
| `NumberWheel` | `<NumberWheel from? to durationInFrames? decimals? digitWidth? = 0.62 separators? = "," />` | Rolling digit wheels (`>= 0`, max `value * 10^decimals < 2^53`). **`digitWidth` is an em-multiplier in `(0, 4]` (default `0.62`), NOT pixels!** Passing `digitWidth={60}` throws. |
| `Scramble` | `<Scramble delay? durationInFrames? charset?>text</Scramble>` | Random glyphs settling left-to-right. |
| `OutlineText` | `<OutlineText strokeColor strokeWidth color>text</OutlineText>` | Round-join stroked text behind fill. |
| `GradientText` | `<GradientText colors angle? shift?>text</GradientText>` | Linear gradient fill (`shift` loops in pt/frame). |
| `HighlightText` | `<HighlightText highlight delay? stagger? duration?>text</HighlightText>` | Sweeping highlight behind each word. |
| `UnderlineText` | `<UnderlineText lineColor thickness? offset? delay? stagger? duration?>text</UnderlineText>` | Left-to-right word underlines. |
| `RollingText` | `<RollingText from to delay? stagger? duration? />` | Character-by-character vertical roll from `from` to `to`. |
| `TextPath` | `<TextPath points width height progress offset?>text</TextPath>` | Characters placed along a polyline (`progress` accessor to animate; fails if text exceeds path length). |

Limits: Arabic, Indic, Khmer, Myanmar, and Tibetan split by word rather than character to preserve shaping. Live preview has no renderer layout kit and falls back to ~0.56 em width estimates.

## 4. TeX Maths (`Tex`, `TexWrite`, `TexMorph`)

Uses RaTeX (`ratex-*`) and bundled KaTeX fonts (SIL OFL 1.1) laid out once per distinct formula in the renderer.

| Export | Props / Signature | Notes |
|---|---|---|
| `Tex` | `<Tex size? = 96 color? = "#ffffff" display? = true align? = "center" width? texColors? style?>{"tex"}</Tex>` | Static formula. `texColors` tints single letters, digits, or Greek commands (`\\alpha`, `\\Omega`, `\\infty`, `\\partial`, `\\nabla`, `\\hbar`, `\\ell`, `\\emptyset`). Use `\\color{...}` in TeX for operators. |
| `TexWrite` | `<TexWrite in stagger? = 4 duration? = 24 ...TexProps>{"tex"}</TexWrite>` | Draws each glyph outline then fills it. |
| `TexMorph` | `<TexMorph steps at durationInFrames? = 30 ...TexProps />` | Morphs `>= 2` TeX strings (`at[i+1] - at[i] >= durationInFrames`); matched glyphs glide smoothly. |
| `texLayout` | `(source, { display?, color?, texColors? }) => () => TexLayout \| null` | Reactive layout accessor (`width`, `height`, `depth`, `paths` in ems). |

Types: `TexStyle`, `TexProps`, `TexWriteProps`, `TexMorphProps`, `TexLayoutOptions`, `TexPath`, `TexLayout`, `TexColors`, `TexAlign`.

Limits: `color` and `texColors` must be opaque `#rgb`/`#rrggbb`/`rgb()`/`rgba()` (fade with `style.opacity`). Empty TeX, unsupported commands (e.g. `\hdashline`), or `width` narrower than the formula fail the render naming the command/position.

```tsx
<TexWrite size={140} in={10} stagger={4} texColors={{ a: "#38bdf8", b: "#fbbf24", c: "#a3e635" }}>
  {"x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}"}
</TexWrite>
```
