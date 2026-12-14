# Code

Syntax-highlighted listings, morphs between them, typed code and terminal sessions, on a
character grid. The components are in `tsx/code.tsx` and exported from `nsh-motion`.

Highlighting runs in the renderer: a `useKit` call (`code-tokenize`) asks `kit/code.rs`, which
tokenises the source with syntect over the grammars two-face bundles (bat's set, the same grammars
and engine as the text blocks of nsh-base). The answer is in place before the frame that asks paints.
A listing takes at most 500 lines (a longer one fails the render); tabs stop every four columns;
CRLF reads as LF.

| export | signature | behaviour |
|---|---|---|
| `Code` | `Code(props: CodeProps)` | A listing: `source` (a string), `lang` (ts, tsx, js, rust, python, go, json, css, html, sql, bash, java, c, swift, kotlin, yaml, toml or diff; anything else is plain text), `theme` (`CodeTheme` or `"auto"` to follow `<ThemeProvider>`), `lineNumbers`, `highlight` (`"3"`, `"3-5"`, `"1, 4-6"`, 1-based; a line outside the source throws), `activeLine` (1-based number, fractional values glide a translucent highlight band and left accent bar smoothly between lines), `activeLineSpan` (lines spanned by `activeLine`, default 1, fractional supported), `accentColor`, `focus` (dims lines outside `highlight`), `diff` (lines starting with `+` and `-` take the added and removed colours; the `+++` and `---` headers do not), `fontSize`, `charWidth` (em per column, default 0.6), `lineHeight` (a factor), `fontFamily` (default `monospace`, the bundled JetBrains Mono), `style`. Every prop is read when the listing draws, so `activeLine={expr()}` and `highlight={expr()}` animate smoothly. |
| `CodeMorph` | `CodeMorph(props: CodeMorphProps)` | Morphs between `steps` at `at` (0 is `steps[0]`, the last index is the last step, fractions blend neighbours). Words (runs of non-space characters within one token) with the same text glide, words that leave fade, words that arrive rise. At 0 and at the last step it shows the same tokens `Code` shows for that step; the panel is sized for the largest step, so it stays the same size across the morph. |
| `CodeTyping` | `CodeTyping(props: CodeTypingProps)` | Types `source` from the frame it mounts at, at `cps` characters a second (default 28), counting code points, with a cursor. The panel is sized for the whole source from the first frame. |
| `Terminal` | `Terminal(props: TerminalProps)` | Types each `lines[i].command` after the previous output, then prints its `output` lines. Props: `prompt` (default `$`), `cps`, `outputDelay` and `pause` in seconds; the typed text counts code points, so an emoji is never split. |
| `CodeWindow` | `CodeWindow(props: CodeWindowProps)` | A window frame with three dots and a `title`; the children sit below the bar in the theme's background and are clipped to the window, whatever `style` sets for `overflow`. Set `theme="auto"` under `<ThemeProvider>` to inherit the style's border, shadow, chrome bar, monochrome dots and accent; optional `badge` (right-aligned pill), `status` and `statusRight` (bottom status bar with pulsing dot) and `accentColor` animate with the frame. |
| `codeThemes` | `Record<CodeTheme, CodePalette>` | The palettes: `dark` (default), `light`, `dracula`, `nord`, `github`, `monokai`. Each palette has a colour per token kind, `background`, `gutter`, `activeLine`, `addedLine`, `removedLine`, `chrome` and `chromeText`. |
| `parseCodeHighlight` | `parseCodeHighlight(spec: string \| undefined, lineCount: number): Set<number>` | The 1-based lines a `highlight` spec names; throws for a line outside `1..lineCount` or a backwards range. |
| `useCodeTokens` | `useCodeTokens(source: string, lang: string): () => CodeLine[]` | The tokens of a listing as an accessor, read in JSX. A live preview has no renderer, so it keeps the plain text. |

Types: `CodeTheme`, `CodeThemeName`, `CodeTokenKind` (plain, keyword, string, comment, number, type, function, constant,
punctuation), `CodeToken`, `CodeLine`, `CodePalette`, `CodeProps`, `CodeMorphProps`, `CodeTypingProps`,
`TerminalEntry`, `TerminalProps`, `CodeWindowProps`.

`steps`, `at`, `source`, `theme`, `title`, `lines` and the other props are read when the component draws, so an expression of the frame animates them. `style` takes a style object or a function returning one.

Props are checked when the component draws. A `source`, a `steps` entry, a `lang`, a `prompt`, a
`command` or an `output` line that is not a string throws, naming the component, the prop and the value.

## Layout

Every character takes a column. A column is `charWidth` em (default 0.6) times `fontSize`, and a wide character
(CJK, Hangul, fullwidth forms, and the common emoji) takes two columns. Each character starts on its column, so indentation, line numbers, `=` signs in neighbouring lines and the caret all sit on the same grid, and no token
pushes the text after it. Spaces are columns too, so a line indented by four spaces starts four columns in, whatever its
first token is.

The default family, `monospace`, is the bundled JetBrains Mono, whose advance is 0.6 em. With it and the default
`charWidth`, each word of a token is drawn as one text run, so its ligatures form (`->`, `=>` and `!=` join) and a
listing has one text node per word rather than one per character. Characters past Latin Extended-B (U+024F) are
still drawn one per column, since JetBrains Mono lacks most of them.

With another `fontFamily` or `charWidth`, each character is drawn on its own at the start of its column, so no ligature
forms. A registered monospace face fills the grid when `charWidth` is its advance. The family must be registered (see the
fonts section of the API).

Combining marks and zero-width joiners take a column each, so a multi-part emoji sequence (such as a family) takes more
columns than it shows. Tabs stop every four columns in listings, `Terminal` commands and output alike.

Morphs align words by text with a longest-common-subsequence pass. The pass is exact up to 4 million cells per pair of
steps; past that the changed middle crossfades. Steps of several thousand words each are past the limit.

## Snippets

The scenes of `examples/features/code.tsx` (a 1920x1080, 30 fps, 12 s composition), trimmed:

```tsx
import { Code, CodeMorph, CodeTyping, CodeWindow, Terminal, interpolate, useCurrentFrame } from "nsh-motion";

function Morphing() {
  const frame = useCurrentFrame();
  const at = () => interpolate(frame(), [0, 84], [0, 2], { extrapolateRight: "clamp" });
  return (
    <CodeWindow title="pricing.ts" theme="github">
      <CodeMorph steps={MORPH_STEPS} lang="ts" theme="github" fontSize={34} at={at()} />
    </CodeWindow>
  );
}

<CodeWindow title="scan.tsx" theme="dark">
  <Code source={SCAN} lang="tsx" theme="dark" lineNumbers highlight="3-4" focus fontSize={30} />
</CodeWindow>;
```

```tsx
<CodeTyping source={TYPED} lang="ts" theme="monokai" cps={54} fontSize={26} />;

<Terminal
  theme="nord"
  fontSize={26}
  lines={[
    { command: "nsh-motion render hero.tsx", output: ["rendering 360 frames", "wrote hero.mp4"] },
    { command: "nsh-motion check hero.tsx", output: ["0 findings"] },
  ]}
/>;
```

## Limits

- A listing is at most 500 lines; `code-tokenize` fails the render past that.
- Languages are the grammars two-face bundles for the names in the table above; an unknown or missing one is plain text.
- Live previews (the Studio, `Player`) show the plain text: highlighting needs the renderer.
- Colours come from syntect's scopes, mapped to the nine token kinds; a theme changes the palette, never the grammar.
- `CodeMorph` and `CodeTyping` are pure functions of the frame; `Terminal` takes its times from `fps`.
