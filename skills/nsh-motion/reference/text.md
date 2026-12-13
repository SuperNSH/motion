# Text

Text that is measured and split by the renderer's own shaping, so an animated word lands where the paragraph puts it, and a fitted size never overflows. Measurements and paint share one path: the kit lays text out with the composition's registered fonts.

## Exports

| Export | Signature | Purpose |
|---|---|---|
| `useMeasureText` | `(options: MeasureOptions) => () => TextMeasure` | The width, height, ascent, descent and lines of `text` at a font, optionally wrapped at `maxWidth`. Answered before the frame paints. |
| `textFit` | `(text, maxWidth, style?: TextFont, overflow?: "clip" \| "ellipsis" \| string) => () => TextFitResult` | `{ text, width, truncated }`: the text cut at a character so that it and the suffix (`…` for `ellipsis`, the string itself otherwise) fit one line of `maxWidth`. Answered before the frame paints. |
| `useTextFit` | `(options: TextFitOptions) => () => TextFitResult` | `textFit` with `{ text, maxWidth, overflow, ...font }`. |
| `breakLines` | `(text, maxWidth, style?: TextFont) => () => string[]` | The lines the text wraps to at `maxWidth`. |
| `FitText` | `<FitText within max min lines>` (`FitTextProps`) | The largest size, from `min` to `max`, at which the text fits `within` the width on at most `lines` lines (default 1). |
| `AnimatedText` | `<AnimatedText by preset stagger duration delay maxWidth maxLines>` (`AnimatedTextProps`) | Splits text into characters, words or lines (default `word`) and animates each with a preset (default `rise`). `stagger` is frames between units (default 2 for characters, 5 for words, 12 for lines); `duration` is frames per unit (default 18). `maxWidth` wraps the text at that width and `maxLines` caps its lines. Settled, it is the same text as a plain `Text`. |
| `textPresets` | `readonly ["rise", "fade", "drop", "scale", "blur", "wave", "flip", "slide", "typewriter", "bounce"]` | The presets `AnimatedText` takes. |
| `Typewriter` | `<Typewriter speed cursor delay maxWidth>` (`TypewriterProps`) | Reveals characters at `speed` per second. All characters keep their final place, so the layout never moves. |
| `Counter` | `<Counter from to durationInFrames decimals separators prefix suffix format>` (`CounterProps`) | Counts from `from` to `to` with `easing`, formatted with `decimals` and `separators`. `format` replaces the default formatting. |
| `NumberWheel` | `<NumberWheel from to durationInFrames decimals digitWidth separators>` (`NumberWheelProps`) | Rolls each digit on its own wheel to the value, rounded to `decimals` places. `separators` groups the integer digits (default `,`; `""` for none). Every wheel up to the larger of `from` and `to` is shown, so a count from 0 starts with zeros. |
| `Scramble` | `<Scramble delay durationInFrames charset>` (`ScrambleProps`) | Shows random characters from `charset` that settle, left to right, into the text. |
| `OutlineText` | `<OutlineText strokeColor strokeWidth color>` (`OutlineTextProps`) | Strokes each character with round joins behind its fill. |
| `GradientText` | `<GradientText colors angle shift>` (`GradientTextProps`) | Fills the text with a linear gradient from the first colour to the last across the text. With `shift` other than 0 the colours repeat every text width and move by `shift` points per frame, so the fill loops. |
| `HighlightText` | `<HighlightText highlight delay stagger duration>` (`HighlightTextProps`) | Sweeps a highlight behind each word, one after another. |
| `UnderlineText` | `<UnderlineText lineColor thickness offset delay stagger duration>` (`UnderlineTextProps`) | Draws an underline under each word, from left to right. |
| `RollingText` | `<RollingText from to delay stagger duration>` (`RollingTextProps`) | Rolls each character of `from` up and out, and `to` up and in, one character after another. Characters pair by grapheme; a `from` longer than `to` rolls its extra characters out where they stand. |
| `measureTextUnits` | `measureTextUnits(component, font, text, by) => () => TextLayout` | The renderer's layout of `text` by `"line"`, `"word"` or `"char"`, as an accessor. `component` names the caller in errors. |
| `TextPath` | `<TextPath points width height progress offset>` (`TextPathProps`) | Sets characters along a polyline of `points`, rotated to its direction. `progress` (0 to 1) reveals them along the path; to animate it, pass an accessor (`progress={progressAt}`), since a component runs once. |

Types: `TextBy`, `TextPreset`, `TextFont`, `TextMeasure`, `TextUnit`, `MeasureOptions`, `FitTextProps`, `AnimatedTextProps`, `TypewriterProps`, `CounterProps`, `NumberWheelProps`, `ScrambleProps`, `OutlineTextProps`, `GradientTextProps`, `HighlightTextProps`, `UnderlineTextProps`, `RollingTextProps`, `TextPathProps`.

Every text component takes the font props of `TextFont` directly: `fontFamily`, `fontSize` (default 48), `fontWeight` (number, default 400), `fontStyle`, `letterSpacing`, `lineHeight`, `textAlign` and `color`. Children are a string.

## Snippet

Render it with `nsh-motion still scene.tsx -o scene.png`, or with `render` for a video:

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Composition, Counter, NumberWheel, Scramble } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", padding: 80, justifyContent: "center", gap: 40 }}>
      <Counter to={1234567.89} decimals={2} fontSize={120} fontWeight={700} color="#f8fafc" durationInFrames={60} />
      <NumberWheel to={20260} fontSize={140} color="#38bdf8" durationInFrames={40} />
      <Scramble delay={5} durationInFrames={30} fontSize={80} color="#f472b6">Scramble settles</Scramble>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="demo" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />);
```

## Limits

- `useMeasureText`, `FitText`, `AnimatedText`, `Typewriter`, `OutlineText`, `GradientText`, `HighlightText`, `UnderlineText`, `RollingText` and `TextPath` ask the renderer for layout, so a render waits for it and fails if it is missing. A live preview has no renderer: `AnimatedText` and `Typewriter` show their settled text, `FitText` shows `min`, and the others use estimated widths (about 0.56 em a character); `TextPath` checks its length only against measured widths.
- `FitText` uses `min` when even `min` does not fit; the text then wraps at `within` like a plain `Text`, and an unbreakable word can overflow it.
- Options are checked where they are used: `maxWidth` and `maxLines` of `AnimatedText` and `Typewriter`, and `progress` of `TextPath`. An invalid one throws an error that names the component and the value.
- `textAlign` positions each line inside the measured width of the text, as a plain `Text` does, so `AnimatedText` and `Typewriter` keep the alignment of their settled text.
- Characters are grapheme clusters by Unicode's rules for combining marks, emoji modifiers, joiners, flags, Thai vowels, Hangul jamo and variation selectors; other rules are not implemented. Arabic, Indic, Khmer, Myanmar and Tibetan text splits by word, not by character, so joined forms stay whole.
- A unit is placed in its own box, so a mixed-script line (Latin with CJK, say) can sit a pixel or two off the baseline of a plain `Text`.
- `Scramble` and `Counter` change width while the characters change in a proportional font; use a tabular font or `NumberWheel` where that matters.
- `NumberWheel` takes values of 0 and up and no sign. `decimals` rounds the value, so `to={19.99}` with `decimals={2}` settles on 19.99. A value times 10 to the power of `decimals` must stay below 2^53, or it throws.
- `Counter`'s `format` replaces the default formatting, including `prefix` and `suffix`.
- `TextPath` follows straight segments between `points`; it does not take curves. Two consecutive points may not be equal. The render fails when the measured text is longer than the path; a live preview, which only estimates, does not check.
- `Typewriter`'s cursor blinks for the whole composition, including after the text is typed.
- There is no balanced wrapping: `AnimatedText` and `FitText` wrap where the paragraph does.
