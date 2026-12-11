# Tex

TeX maths in a composition: `<Tex>` lays a formula out with RaTeX, the maths layout engine of the `ratex-*` crates (MIT), and draws each glyph from the KaTeX fonts (SIL OFL 1.1, packed by nsh-base; licence in `crates/nsh-motion/assets/tex/KATEX-LICENSE.txt`). Layout runs in the renderer, once per distinct formula; the frames are pure functions of the frame number.

| Export | Signature | Notes |
|---|---|---|
| `Tex` | `<Tex size color display align width texColors style>{"tex"}</Tex>` | Static formula. `size` is the em in pixels (default 96), `color` default `#ffffff`, `display` default `true` (limits above and below operators, full-size fractions). |
| `TexWrite` | `<TexWrite in stagger duration ...Tex props>{"tex"}</TexWrite>` | Write-on: each glyph's outline draws in, then it fills. `in` is the first frame, `stagger` frames between glyphs (default 4), `duration` frames per glyph outline (default 24). |
| `TexMorph` | `<TexMorph steps at durationInFrames ...Tex props />` | `steps` are TeX strings, at least two. `at[i]` is the frame step `i` starts to appear (`at[0]`) or to morph in; each `at[i+1] - at[i]` must be at least `durationInFrames` (default 30). Glyphs match by character and occurrence and glide; a glyph whose size changes cross-dissolves as it moves; the rest fade. |
| `texLayout` | `texLayout(source, { display, color, texColors }): () => TexLayout \| null` | The accessor the components read, as `useKit` returns. Reads `null` until the renderer answers. |
| `TexLayout` | `{ width, height, depth, paths: TexPath[] }` | Ems. `height` is above the baseline, `depth` below. |
| `TexPath` | `{ d, x, y, char, color, fill }` | `d` is SVG path data relative to the origin `(x, y)`, y down from the top of the box. `fill: false` is a stroke, as RaTeX draws the ring of `\\oiint`. |
| `TexColors` | `Record<string, string>` | `texColors`: letters, digits and Greek letters, by token. |
| `TexAlign` | `"left" \| "center" \| "right"` | Places the formula in `width`. Center by default. Without `width` the box is the formula. |

Types: `TexStyle`, `TexProps`, `TexWriteProps`, `TexMorphProps`, `TexLayoutOptions`, `TexPath`, `TexLayout`, `TexColors`, `TexAlign`.

## Input

- Errors are thrown as the render fails, with the TeX message and the character position: `tex: Undefined control sequence: \\foo at position 4 in "a + \\foo"`. A bad `size`, `width`, `at` or `steps` throws at mount, naming the component.
- `texColors` keys must be a letter, a digit or a Greek letter command (`\\alpha`, `\\Omega`, `\\infty`, `\\partial`, `\\nabla`, `\\hbar`, `\\ell`, `\\emptyset`). Operators, relations and delimiters keep their spacing, and wrapping them in a group would change it; colour them in the TeX with `\\color{red}`.
- `color` and `texColors` values are colours read by the same parser as the rest of the motion library: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()` and `rgba()`. They must be opaque, so fade a formula with its style's `opacity`. CSS colour names are not read. `\\color{...}` in the TeX is literal: `\\color{black}` is black, whatever the component's `color` is.
- An empty or blank TeX source throws at mount, naming the component. A `width` narrower than the formula ends the render, naming the component and both widths in pixels.
- The canvas is the formula box plus a 0.06 em margin on each side, so the overshoot of round glyphs and the write-on stroke are not clipped.
- Commands outside the RaTeX subset, such as `\\hdashline`, fail the render.

## Snippets

Write-on of a quadratic formula, with its variables tinted by token:

```tsx
<TexWrite size={170} in={0} stagger={4} texColors={{ a: "#38bdf8", b: "#fbbf24", c: "#a3e635" }}>
  {"x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}"}
</TexWrite>
```

A morph between three steps, each step's glyphs gliding into the next:

```tsx
<TexMorph size={180} steps={["a^2", "a^2 + b^2", "c^2"]} at={[0, 20, 40]} durationInFrames={20} />
```

The demo `examples/features/tex.tsx` shows every export with labels: Euler's identity, the quadratic formula, sums and limits, Maxwell's equations, a matrix and the morph.
