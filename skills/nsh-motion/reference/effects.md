# Effects

Effects in `nsh-motion`: CSS filters, fused WGSL passes, masks, reveals, particle layers on `Canvas`, and full-frame fills. Every
output is a pure function of the composition frame and the props; nothing carries state between frames.

| Export | Signature | Draws |
|---|---|---|
| `Effects` | `<Effects chain={Effect[]} style?>children</Effects>` | its children through the chain, in order; `[]` draws them unchanged |
| `Layer` | `<Layer clip? matte? filters? outline? blend? opacity? style?>children</Layer>` | unified layer applying clip, matte mask, filters, outer outline and blend mode |
| `Fx` | the builders listed below | an `Effect` for `chain` |
| `Effect` | type | what a builder returns |
| `Glass` | `<Glass blur? saturate? radius? tint? edge? style?>` | a panel that blurs what is behind it |
| `Reveal` | `<Reveal kind start? durationInFrames? softness? easing? style?>` | its child, with a soft wipe over `durationInFrames` frames |
| `RevealKind` | type | the 12 kinds below |
| `ClipTo` | `<ClipTo circle \| rounded \| path box? feather? style?>` | its children, masked by a circle, a rounded box or a path |
| `Plasma` | `<Plasma colors? speed? scale? style?>` | a shifting two-dimensional plasma |
| `Starfield` | `<Starfield colors? speed? density? background? seed? style?>` | stars moving in three depth layers |
| `Aurora` | `<Aurora colors? speed? intensity? background? style?>` | curtains of light |
| `Voronoi` | `<Voronoi colors? speed? scale? seed? style?>` | cells whose sites drift |
| `LightRays` | `<LightRays colors? speed? rays? origin? background? style?>` | beams fanning from a point |
| `DotGrid` | `<DotGrid colors? speed? spacing? background? style?>` | a dot grid whose dots swell in a ripple |
| `MeshGradient` | `<MeshGradient colors? speed? style?>` | four colours drifting over the box |
| `AnimatedGradient` | `<AnimatedGradient colors? speed? angle? style?>` | a looping gradient at an angle |
| `Waves` | `<Waves colors? speed? amplitude? frequency? background? style?>` | layered waves |
| `NoiseFill` | `<NoiseFill colors? speed? scale? seed? style?>` | domain-warped noise |
| `Confetti` | `<Confetti count? seed? colors? speed? gravity? style?>` | paper pieces tumbling down |
| `Snow` | `<Snow count? seed? color? speed? wind? style?>` | drifting flakes |
| `Rain` | `<Rain count? seed? color? speed? slant? style?>` | slanted streaks |
| `Sparks` | `<Sparks count? seed? colors? speed? origin? gravity? style?>` | short glowing streaks thrown from a point |
| `Bubbles` | `<Bubbles count? seed? colors? speed? style?>` | rising rings with a highlight |
| `Fireworks` | `<Fireworks count? seed? colors? speed? gravity? period? style?>` | bursts that launch, then fall |
| `Embers` | `<Embers count? seed? colors? speed? style?>` | rising glowing points that flicker |

Types: `LayerProps`, `LayerClip`, `LayerClipLength`, `LayerMatte`, `LayerMatteMode`, `LayerMatteObject`, `LayerImageFit`, `LayerFilters`, `LayerFilter`, `LayerFilterObject`, `LayerDropShadow`, `LayerOutline`, `LayerOutlineStyle`, `LayerBlendMode`, `LayerPoint`, `EffectsProps`, `GlassProps`, `RevealProps`, `ClipToProps`, `FillOptions`, `ParticleOptions` and one `*Props` per
component. Every component takes `style`, which is laid over its default box (the full parent for fills and particles).

## Fx builders

Each builder is one step. Options default to the values in the signature.

| Builder | Signature | Pass |
|---|---|---|
| `Fx.blur` | `(px = 4)` | CSS `blur()` |
| `Fx.brightness` | `(factor = 1.2)` | CSS |
| `Fx.contrast` | `(factor = 1.2)` | CSS |
| `Fx.saturate` | `(factor = 1.4)` | CSS |
| `Fx.hue` | `(degrees = 90)` | CSS `hue-rotate()` |
| `Fx.grayscale` | `(amount = 1)` | CSS |
| `Fx.sepia` | `(amount = 1)` | CSS |
| `Fx.invert` | `(amount = 1)` | CSS |
| `Fx.tint` | `({ color, amount })` | colour (WGSL) |
| `Fx.duotone` | `({ dark, light, amount })` | colour |
| `Fx.temperature` | `(amount = 0.3)`, from -1 to 1 | colour |
| `Fx.vignette` | `({ strength, radius, softness })` | colour, screen position |
| `Fx.chromaKey` | `({ color, tolerance, softness })` | colour, sets alpha |
| `Fx.posterize` | `(levels = 6)` | colour |
| `Fx.dither` | `({ levels })` | colour, ordered 4x4 |
| `Fx.grain` | `({ amount, size })` | colour, changes each frame |
| `Fx.filmGrain` | `({ amount = 0.08, size = 1.5 })` | colour, value-noise grain weighted to midtones, changes each frame |
| `Fx.lut` | `({ cube, intensity = 1 })`, `cube` the text of a `.cube` file | its own pass, 1D or 3D table, trilinear |
| `Fx.levels` | `({ black = 0, white = 1, gamma = 1, outBlack = 0, outWhite = 1 })` | colour |
| `Fx.vibrance` | `({ amount = 0.5 })`, from -1 to 1 | colour, muted colours move most |
| `Fx.scanlines` | `({ opacity, period })` | colour |
| `Fx.lightLeak` | `({ color, intensity, speed, x, y, spread })` | colour, moves with the frame |
| `Fx.wave` | `({ amplitude, wavelength, speed })` | resample |
| `Fx.ripple` | `({ x, y, amplitude, wavelength, speed, decay })` | resample |
| `Fx.swirl` | `({ angle, radius, x, y })` | resample |
| `Fx.fisheye` | `(strength = 0.35)` | resample |
| `Fx.pixelate` | `(size = 16)` | resample |
| `Fx.mirror` | `(axis = "x")`, `"x"`, `"y"` or `"both"` | resample |
| `Fx.kaleidoscope` | `({ segments, rotation })` | resample |
| `Fx.glitch` | `({ amount, shift, split, bands })` | resample, changes each frame |
| `Fx.chromaticAberration` | `(amount = 4)` | resample |
| `Fx.zoomBlur` | `({ strength, x, y })` | resample |
| `Fx.halftone` | `({ size = 14, paper, angle = 0, shape = "circle", invert = false, colorMode = "source", ink = "#000000" })`; `spacing` is another name for `size`; `shape` is `"circle"`, `"square"` or `"line"`; `"solid"` draws in `ink` | resample |
| `Fx.vhs` | `({ burst, jitter, bleed })` | resample, scanlines and grain |
| `Fx.crt` | `({ curvature, scanlines, vignette })` | resample, scanlines and vignette |
| `Fx.edge` | `({ amount })` | kernel |
| `Fx.emboss` | `({ strength, angle })` | kernel |
| `Fx.bloom` | `({ intensity, threshold, radius })` | kernel, the glow spills into transparent pixels |
| `Fx.anamorphicFlare` | `({ threshold = 0.75, intensity = 0.8, length = 0.35, color = "#7fb2ff" })`, `length` a fraction of the width | kernel, horizontal streaks |
| `Fx.tiltShift` | `({ focus = 0.5, range = 0.15, blur = 8, angle = 0 })` | kernel, sharp inside the band through `focus` |
| `Fx.lensBlur` | `({ radius = 8, threshold = 0.8 })` | kernel, highlights above `threshold` weigh more |
| `Fx.sharpen` | `(amount = 0.6)` | kernel |

The chain compiles into passes. Neighbouring CSS filters share one wrapper's `filter`. Neighbouring colour steps share one
WGSL pass. A resample or kernel step starts a pass of its own. `Fx.lut` runs in a pass of its own, with no other step fused into it, and bakes its table into the program at 10 bits a channel, because a program is at most 65536 bytes: a 3D table above 15 points a side is resampled to 15, and a 1D table above 1024 entries to 1024; a 3D lookup is trilinear. Steps that move or blur pixels work on premultiplied colour, so a transparent pixel next to the content takes its fringe or glow. Colour steps see the pixel position of the pass they are in. A fused pass takes at most 4096 bytes of uniforms (about 128
colour steps); a longer run of colour steps starts another pass.

## Animating parameters

Props are read where they are drawn, so a value that reads the frame animates: `Fx` values, `Glass` and `ClipTo` options,
`Reveal` timing, and the options of fills and particle layers. Call `useCurrentFrame()` and read its accessor inside JSX:

```tsx
const frame = useCurrentFrame();
<Effects chain={[Fx.blur(Math.max(0, 6 - frame() / 10)), Fx.invert(Math.min(1, frame() / 30))]}>{children}</Effects>
<ClipTo circle={0.2 + frame() / 100}>{children}</ClipTo>
```

The shape stays as it was at mount: the number, order and builders of an `Effects` chain (a builder's values may change, not
which builder it is), and a `ClipTo`'s mode. A `ClipTo` `path` and `box` may change from frame to frame. A chain with a different number of steps throws
`<Effects>: the chain changed from N to M steps`. A value out of range throws in the frame that reads it.

## Reveal kinds

`left`, `right`, `top`, `bottom` (the edge sweeps from that side), `top-left`, `top-right`, `bottom-left`,
`bottom-right` (diagonal sweeps from a corner), `circle`, `ellipse` (radial growth from the centre), `clock` (a conic sweep
from twelve o'clock) and `split` (opening outwards from the centre line). `softness` is the feather as a fraction of the
sweep; every kind opens gradually from its first frame. The progress is `easing` of `(frame - start) / durationInFrames`, smoothstep by default.

## Layer

`<Layer>` composes clipping, masking, filtering, compositing and outlining in a single layer stack (`inner -> clip -> matte -> filters -> outer`):

- **`clip`**:
  - `{ kind: "inset", top?, right?, bottom?, left?, radius? }` or `"inset(...)"`: CPU Skia `clipPath`.
  - `{ kind: "rect", x, y, width, height, radius?, box? }`: CPU Skia `clipPath` resolved against `box` or layout size.
  - `{ kind: "circle", cx?, cy?, radius, feather?, box? }`: CPU Skia when `feather` is omitted or `0`; WGSL `ShaderEffect` when `feather > 0`.
  - `{ kind: "ellipse", cx?, cy?, rx, ry, feather?, box? }`: CPU Skia two-view affine clip when crisp; WGSL `ShaderEffect` when `feather > 0`.
  - `{ kind: "path", d, fillRule?: "nonzero" | "evenodd", feather?, box? }`, SVG `"M..."` string, or `PathData`: WGSL `ShaderEffect` supporting all SVG path commands and multiple contours (up to 240 flattened segments; `box` defaults to the view's size).
- **`matte`**:
  - CSS gradient string (`linear-gradient`, `radial-gradient`, `conic-gradient`, `"none"`): CPU `maskImage`.
  - JSX element, image path/`ImageAsset`, `{ element, mode?, invert? }`, `{ src, mode?, invert?, fit? }` (`fit`: `"fill" | "contain" | "cover" | "none" | "scale-down"`), or `{ gradient, mode?, invert? }` (`mode`: `"alpha" | "luminance" | "luma"`): stacked WGSL `ShaderEffect` masking content in alpha or BT.709 luminance.
- **`filters`**: CSS filter string, filter object (`blur`, `brightness`, `contrast`, `saturate`, `grayscale`, `sepia`, `invert`, `opacity`, `hueRotate`, `dropShadow`), `Effect` (from `Fx`), or an array of any of them. Pure CSS filters stay on CPU; chains with WGSL `Fx` steps delegate to `<Effects>`.
- **`outline`**: `{ color?, width?, offset?, style?: "solid" | "dashed" | "dotted" | "none" | "hidden" }`, drawn on the outer view outside `clip`, `matte` and `filters`.
- **`blend`**: CSS `mixBlendMode` (`"normal"`, `"multiply"`, `"screen"`, `"overlay"`, `"darken"`, `"lighten"`, `"color-dodge"`, `"color-burn"`, `"hard-light"`, `"soft-light"`, `"difference"`, `"exclusion"`, `"hue"`, `"saturation"`, `"color"`, `"luminosity"`, `"plus-darker"`, `"plus-lighter"`).
- **`opacity`**: finite `number | AnimatedNode`.

Like `Effects` and `ClipTo`, keep the structural mode chosen at mount fixed across frames (`clip` family, `matte` branch, and whether `filters` uses WGSL) while animating parameters, paths, gradients, `opacity`, `outline` and `blend`. When `clip`, `matte` and `filters` are all omitted, `<Layer>` renders one `<View>`.

## ClipTo

Give exactly one of `circle`, `rounded` or `path`. `circle` is a radius from 0 to 1 of half the shorter side, feathered
by `feather` (default 0.01); 0 hides the child. `rounded` is a corner radius in points. `path` is an SVG path in the coordinates of `box`
(default `[100, 100]`), mapped onto the child box. It accepts `M L H V C Q Z` in either case, with one subpath that
starts with `M`. Numbers may carry an exponent (`1e1`). Each curve is split into up to 24 segments by its length against
`box`, and the outline holds at most 128 points. Any other command, a second subpath, a path that does not start with
`M`, and any text that is not a command or a number throw, naming the command or the text.

## Limits

- Shaders output straight colour and the fragment premultiplies it. A transparent pixel stays transparent: an effect cannot
  add light outside the content it wraps.
- Colour effects on a fused pass are computed in float. The separate passes of the same chain round to 8 bits in between,
  so a smooth chain differs by up to two levels. `posterize` and `dither` quantise, so a boundary can shift one step.
- WGSL output is bit-identical across painter counts. It is not promised across GPUs.
- `Canvas` particles run their JavaScript each frame: a glowing spark is three strokes and two discs. Keep `count` near the amounts
  in the examples; the limit is 5000. Colour lists take up to 16 colours.
- Fills take up to four colours; a shorter list repeats to fill four.
- Resample steps clamp their sample positions to the content box, so an effect that reads past an edge takes the edge
  pixel: a wave or a ripple stretches the border instead of leaving a dark sliver. `Fx.kaleidoscope` mirrors the parts of
  its wedges outside the box. `Fx.crt` draws the curved outside black, as a tube does.
- `Glass` blurs only what is behind it: place content under it.
- Time comes from the composition frame. Use `useCurrentFrame()` inside the composition, never `nsh.time`.

## Snippets

A chain over a fill, with a glass panel and a clip, and a confetti layer, run with `nsh-motion still`:

```tsx
import { mount, View, Text } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx, Plasma, Confetti, Glass, Reveal, ClipTo, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Effects chain={[Fx.tint({ color: "#ff8a3d", amount: 0.5 }), Fx.vignette(), Fx.grain({ amount: 0.1 }), Fx.blur(1)]}>
        <View style={{ position: "absolute", left: 200, top: 200, width: 600, height: 400, backgroundColor: "#3b82f6" }} />
        <Text style={{ position: "absolute", left: 220, top: 260, color: "#ffffff", fontSize: 96, fontWeight: 700 }}>{"Effects " + Math.floor(frame())}</Text>
      </Effects>
      <Effects chain={[Fx.wave({ amplitude: 14, wavelength: 180, speed: 0.5 })]} style={{ left: 900, top: 200, width: 600, height: 400 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 600, height: 400, backgroundColor: "#22c55e" }} />
      </Effects>
      <Plasma style={{ position: "absolute", left: 200, top: 700, width: 500, height: 280 }} />
      <ClipTo circle={0.9} style={{ position: "absolute", left: 800, top: 700, width: 500, height: 280 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 500, height: 280, backgroundColor: "#f43f5e" }} />
      </ClipTo>
      <Glass style={{ position: "absolute", left: 1400, top: 700, width: 380, height: 280 }}>
        <Text style={{ color: "#ffffff", fontSize: 40 }}>glass</Text>
      </Glass>
      <Confetti count={80} style={{ position: "absolute", left: 0, top: 0, width: 1920, height: 1080 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="smoke" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />);

```

Fills and particle layers over a starfield, with a reveal:

```tsx
import { mount, View, Text } from "nsh";
import { AbsoluteFill, Composition, Confetti, Embers, Plasma, Reveal, Starfield } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill>
      <Starfield style={{ position: "absolute", left: 0, top: 0, width: 1280, height: 720 }} />
      <Reveal kind="circle" start={0} durationInFrames={30} style={{ position: "absolute", left: 440, top: 160, width: 400, height: 400 }}>
        <Plasma scale={2.5} colors={["#7c3aed", "#f472b6", "#fde68a"]} style={{ position: "absolute", left: 0, top: 0, width: 400, height: 400 }} />
      </Reveal>
      <Embers count={80} />
      <Confetti count={120} seed={7} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="fills" width={1280} height={720} fps={30} durationInFrames={60} component={Scene} />);

```
