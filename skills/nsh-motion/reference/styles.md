# Art styles

An art style is one typed object, `StylePreset`, that fixes the palette, type, surfaces, motion, background and
caption look of a video. Pick one of the ten presets, mount it once with `<ThemeProvider>`, and every block, chart,
map, diagram and caption below it takes the style. An explicit `theme` or `preset` prop on a component still wins, and
without a provider every component paints exactly what it painted before.

```tsx
import { mount } from "nsh";
import { AbsoluteFill, BarChart, Composition, Schema, Sequence, styleSchema, stylePresets, ThemeProvider, TitleCard, useTheme } from "nsh-motion";

const schema = Schema.object({ style: styleSchema({ default: "swiss-precision" }) });

function Ground() {
  const theme = useTheme();
  return <AbsoluteFill style={{ backgroundColor: theme.palette.ground }} />;
}

function Scene(props: { style: keyof typeof stylePresets }) {
  return (
    <ThemeProvider theme={props.style}>
      <Ground />
      <Sequence durationInFrames={60}>
        <TitleCard title="Q3 in one number" />
      </Sequence>
      <Sequence from={60}>
        <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
          <BarChart width={1280} height={720} categories={["Jul", "Aug", "Sep"]} series={[{ name: "Revenue", values: [3.1, 3.8, 4.6] }]} />
        </AbsoluteFill>
      </Sequence>
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="report" width={1920} height={1080} fps={30} durationInFrames={150} component={Scene} schema={schema} defaultProps={{ style: "swiss-precision" }} />
));
```

`nsh-motion render report.tsx --props '{"style":"broadside-poster"}'` renders the same video in another style.

## Exports

| Export | Signature | Notes |
|---|---|---|
| `<ThemeProvider>` | `<ThemeProvider theme={id \| preset}>` | Resolves the style once and gives it to every component below. Nest providers to restyle a section. |
| `useTheme` | `() => StylePreset` | The nearest provider's style, or `editorial-folio` without one. Call it in a component body, not inside `<Canvas draw>`. |
| `stylePresets` | `Record<StyleId, StylePreset>` | The ten presets below. |
| `STYLE_IDS` | `readonly StyleId[]` | Their ids, in this page's order. |
| `DEFAULT_STYLE_ID` | `"editorial-folio"` | The fallback of `useTheme` and `styleSchema`. |
| `resolveStyle` | `(idOrPreset) => StylePreset` | Looks up an id; checks a custom preset has every section and `#rrggbb` palette colours. Throws, naming the field. |
| `styleSchema` | `(options?: { default?, description? }) => SchemaType<StyleId>` | An enum field for a composition `schema`, so Studio shows a style picker and `--props` validates the id. |
| `toBlockTheme` | `(style) => BlockTheme` | `accent`, `ink` as foreground, `surface` as background, the display family. |
| `toChartTheme` | `(style) => CustomChartPalette` | Ink, grid, axis, the eight `series` colours, the status colours and the body family. `mode` is `light` when the ground is light. |
| `toGeoTheme` | `(style) => GeoTheme` | Land, ocean, borders, accents and a five-step ramp from `surfaceAlt` to `accent`. |
| `toCaptionTheme` | `(style) => CaptionTheme` | The style's `caption` block with `fontSize` set to its `h2` size. |
| `contrastRatio` | `(a: string, b: string) => number` | The WCAG 2 contrast ratio of two `#rrggbb` colours, from 1 to 21. Throws on any other colour form. |
| `readableInk` | `(background: string, style) => string` | The palette's `ink`, `ground`, `surface` or `accentInk` with the most contrast on `background`, or black or white when none reaches 4.5:1. |

Types: `StyleId`, `StylePreset` (alias `MotionTheme`), `StylePalette`, `StyleStatus`, `StyleTypography`, `StyleScale`,
`StyleSurface`, `StyleMotion`, `StyleCut`, `CubicBezier`, `StyleBackground`, `StyleBackgroundKind`, `StyleCaption`,
`StyleRegister`, `CaptionTheme`, `CustomChartPalette`, `ThemeProviderProps`.

## The contract

| Section | Fields | Units |
|---|---|---|
| `palette` | `ground`, `groundAlt`, `surface`, `surfaceAlt`, `ink`, `inkMuted`, `border`, `accent`, `accentInk`, `status { positive, negative, warning, info }`, `series` (8) | `#rrggbb` only, so charts and maps can mix them. `ink` and `inkMuted` read at 4.5:1 or more on both `ground` and `surface`. |
| `typography` | `displayFamily`, `displayWeight`, `displayTracking`, `displayLineHeight`, `displayCase`, `bodyFamily`, `bodyWeight`, `bodyLineHeight`, `monoFamily`, `monoTracking`, `scale { hero, h1, h2, body, label, caption }` | Tracking in em, line height as a multiple, scale in points at 1080 high. |
| `surface` | `radiusSm`, `radiusMd`, `radiusLg`, `radiusPill`, `borderWidth`, `shadow`, `accentRuleWidth` | Points; `shadow` is a `boxShadow` string or `"none"`. |
| `motion` | `enterSpring`, `exitEasing`, `exitDurationRatio`, `staggerFrames`, `titleHoldMinFrames`, `cutStyle` | `exitEasing` is a cubic bezier for `Easing.bezier(...)`; the ratio is exit length over enter length; frames at 30 fps. |
| `background` | `kind`, `params` | `solid`, `paper`, `grain`, `halftone`, `gradient`, `grid` or `scanlines`, with numbers or colours for your background layer. |
| `caption` | `mode`, `cardBg`, `cardBorder`, `cardShadow`, `cardRadius`, `fontFamily`, `fontWeight`, `uppercase`, `tracking`, `upcomingColor`, `activeColor`, `activeBg`, `activeInk`, `activeUnderlineColor`, `spokenColor` | `activeColor` is the active word on the card; `activeInk` is the active word inside its `activeBg` box in `highlight` and `pill` modes. Each preset keeps both, and `accentInk` on `accent`, at 4.5:1 contrast or more. An empty `activeUnderlineColor` draws no underline. |

Every family in the presets is bundled: Inter, JetBrains Mono (400, 700), Newsreader (400, 400 italic, 600), Oswald (700)
and Space Grotesk (500, 700). `editorial-folio`, `risograph-cobalt`, `swiss-precision`, `kinetic-broadcast` and `drafting-vellum` set
`monoFamily` to JetBrains Mono. A style renders the same on any machine with no font setup.

## The ten presets

| Id | Register | Ground / accent | Display / body | Motion | Captions |
|---|---|---|---|---|---|
| `editorial-folio` | Broadsheet feature | Warm paper `#f3ede2`, oxblood `#9e2a1f` | Newsreader 600 / Newsreader 400 | Slow spring (110/24), dissolves, 54-frame title hold | Page on a paper card, oxblood underline |
| `risograph-cobalt` | Two-ink print | Newsprint `#f1ece0`, cobalt ink, fluorescent pink | Space Grotesk 700 / 500 | Quick spring, slides | Highlight boxes in pink, hard offset shadow |
| `atelier-bloom` | Soft studio | Blush `#fbf1ea`, rose `#ba4d69` | Newsreader 400 / Inter | Gentle spring (90/18), long holds | Reveal on a rounded card |
| `neobrutal-zine` | Neobrutalist zine | Yellow `#ffe14a`, red `#ff3b21`, black 4 pt borders | Space Grotesk 700 uppercase | Stiff spring (420/24), hard cuts | Pills with a 6 pt hard shadow |
| `broadside-poster` | Letterpress poster | Bone `#ece3cf`, poster red `#d1241a` | Oswald 700 uppercase / Newsreader | Hard cuts, 0.35 exit ratio | One word at a time on black |
| `signal-magazine` | Dark magazine | Ink black `#121110`, signal orange `#ff5b1f` | Newsreader 600 / Inter | Match cuts, 48-frame holds | Karaoke fill in orange |
| `swiss-precision` | International style | White, red `#e2001a`, 12-column grid | Inter 700 at -0.035 em / Inter | Wipes, 34-damping spring | Page, red active word and underline |
| `drafting-vellum` | Technical drawing | Vellum `#e9eeea`, drafting blue, safety orange | Space Grotesk 500 / Inter | Wipes, measured stagger | Highlight in orange |
| `kinetic-broadcast` | Sports and news graphics | Black `#0d0d0f`, lime `#c8ff2e`, magenta | Oswald 700 uppercase / Inter 600 | Whip cuts, 2-frame stagger | Pop in lime |
| `tactile-candy` | Playful product | Lilac `#f2e8ff`, bubblegum `#ff5fa2`, mint | Space Grotesk 700 | Bouncy spring (220/12), slides | Pills with a soft drop |

## How components read the style

- Blocks: `toBlockTheme` fills the keys a `theme` prop leaves out.
- Charts: `theme` takes `"light"`, `"dark"`, a `StylePreset` or a `CustomChartPalette` (`mode` picks the base inks;
  colours are `#rrggbb`). Without a prop, the provider's style applies; without either, `"dark"`.
- Maps and diagrams: `theme` also takes a `StylePreset`; without a prop the provider's `toGeoTheme` applies.
- Captions: `stylePreset` takes an id or a preset; without it, the provider's style. A `preset` prop wins over both.
  A styled caption sits on a card in `cardBg` unless the mode is `pill`, whose words are the cards.

A custom style is a full `StylePreset`: spread a preset and change what differs.

```tsx
const house = { ...stylePresets["swiss-precision"], id: "house", name: "House", palette: { ...stylePresets["swiss-precision"].palette, accent: "#0a7cff" } };
```
