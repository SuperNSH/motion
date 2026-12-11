# Morph

Motion between states, in `tsx/morph.tsx`: boxes that move, resize and recolour; text whose shared glyphs glide to their new places; a tree that passes into another; cards that flip; digits that roll; words that slide; hand-drawn marks that draw on; camera pushes, focus boxes, scrolls, parallax, logo grids and tilted screens.

Every export is a pure function of its frame: it keeps no state and runs no timers, so a frame paints the same pixels at any painter count. Durations are frames. `easing` is `"spring"` (the default: a fixed spring, stiffness 170 and damping 26) or a function from progress 0 to 1. The first state of `MagicMove`, `TextMorph` and `FocusBox` is shown from frame 0; a later state starts at its `at`. Each export reads the frame of the subtree it sits in, so it works inside `<Sequence>`, `<Loop>` and `<Freeze>` and in portrait compositions. Import from `nsh-motion`. The example reel `examples/features/morph.tsx` shows every export in one 400-frame composition.

## Exports

| Export | Signature | What it does |
| --- | --- | --- |
| `<MagicMove>` | `{ steps: MagicStep[], render: (id) => JSX, durationInFrames? = 30, easing?, stagger? = 0, style? }` | Moves, resizes, rounds, recolours and rotates the boxes named by id between `steps`. The first step is shown from frame 0; an id that a later step adds fades in, and one a step leaves out fades out. `stagger` (default 0) delays the item at index `i` of a step by `i × stagger` frames. |
| `<TextMorph>` | `{ texts: string[], at: number[], durationInFrames? = 36, match? = "char", stagger? = min(0.6, durationInFrames / glyphs) for "char", 0 for "word", fadeBlur? = 12, easing?, style? } & font` | Shows `texts` one after another: `at[i]` is the frame text `i` starts to take its place, and `at[0]` is 0 because the first text is shown from frame 0. Glyphs (`match="char"`) or words (`match="word"`) that both texts share glide to their new place; the others blur and fade. Font: `fontFamily`, `fontSize` (96), `fontWeight` (700), `fontStyle`, `letterSpacing`, `lineHeight`, `color`. |
| `<CrossMorph>` | `{ from: JSX, to: JSX, at, durationInFrames? = 30, scale? = 1.12, blur? = 24, easing?, style? }` | Cross-fades `from` into `to` inside the box `style` sets, full frame by default. `from` grows by `scale` while it blurs and fades out; `to` shrinks from `scale` to 1 while it sharpens and fades in. |
| `<Flip>` | `{ front: JSX, back: JSX, at: number[], durationInFrames? = 30, axis? = "y", perspective? = 1200, radius? = 0, easing?, style? }` | Turns a card by 180 degrees per entry in `at`, in perspective, about its `"x"` or `"y"` axis. Each face is clipped to `radius`, so a rounded card keeps its corners while it turns. |
| `<CountFlip>` | `{ to: number, from? = 0, at? = 0, durationInFrames? = 60, decimals? = 0, easing?, cardColor? = "#1e293b", style? } & font` | A split-flap display: each digit card folds through the digits between the old and new value. Font size defaults to 160. |
| `<Ticker>` | `{ words: string[], start? = 0, hold? = 40, slide? = 14, easing?, style? } & font` | Holds each word for `hold` frames, then slides the next one up over `slide` frames, and loops. |
| `<Marker>` | `{ kind: MarkerKind, box: MarkerBox, at? = 0, durationInFrames? = 24, color? = "#fbbf24", strokeWidth? = 6, padding? = 16, seed? = 1, easing? }` | Draws a hand-drawn `circle` (an ellipse through the corners of `box`, grown by `padding`), `box`, `arrow`, `strike` or `highlight` around `box`, over `durationInFrames`. A `highlight` is a translucent bar across the lower part of `box`, drawn over its content. |
| `<ZoomTo>` | `{ rect: MarkerBox, children: JSX, at? = 0, durationInFrames? = 120, easing? }` | Zooms `children` into `rect` until it fills the frame, holds, and zooms back out. 35% of the duration zooms in, 30% holds, the rest zooms out. |
| `<FocusBox>` | `{ steps: FocusStep[], dim? = 0.72, ring?, durationInFrames? = 24, easing? }` | Dims the whole frame except a rounded rectangle that moves between `steps`; `ring` outlines it. The first step is shown from frame 0. |
| `<Scrolly>` | `{ anchors: ScrollAnchor[], height, children: JSX, easing?, style? }` | Shows a window `height` tall onto `children` and moves the content to each anchor's `y` at its `at`, eased between anchors and held outside them. |
| `<Parallax>` | `{ layers: ParallaxLayer[], pan: { x, y }, at? = 0, durationInFrames? = 120, easing?, style? }` | Pans layers in pixels: a layer at `depth` moves by `-pan * depth`, so depth 0 stays and depth 1 moves the full pan. |
| `<LogoGrid>` | `{ items: JSX[], cellWidth, cellHeight, columns? = min(items, 4), gap? = 24, radius? = 24, cardColor? = "rgba(255, 255, 255, 0.06)", at? = 0, stagger? = 4, durationInFrames? = 24, easing?, style? }` | Lays `items` out in a grid of cards that fade and rise in order, `stagger` frames apart. |
| `<DeviceShowcase>` | `{ width, height, children: JSX, tilt? = { x: 12, y: -20 }, at? = 0, durationInFrames? = 48, perspective? = 1600, radius? = width × 0.05, color? = "#0f172a", easing? }` | A rounded screen with a bezel that rises and tilts into perspective, with a glint across it. |
| types | `MorphEasing`, `MagicBox`, `MagicStep`, `MagicMoveProps`, `TextMatch`, `TextMorphProps`, `CrossMorphProps`, `FlipProps`, `CountFlipProps`, `TickerProps`, `MarkerKind`, `MarkerBox`, `MarkerProps`, `ZoomToProps`, `FocusStep`, `FocusBoxProps`, `ScrollAnchor`, `ScrollyProps`, `ParallaxLayer`, `ParallaxProps`, `LogoGridProps`, `DeviceShowcaseProps` | The prop and step shapes above. `MagicBox` is `{ x, y, width, height, rotate?, opacity?, radius?, color?, zIndex? }`; `MarkerKind` is `"circle" \| "arrow" \| "box" \| "strike" \| "highlight"`; `MarkerBox` is `{ x, y, width, height }`; `FocusStep` is `{ at, x, y, width, height, radius? }`. |

Positions and sizes are composition pixels. Invalid props throw at mount with the component's name and the value.

## Example

`MagicMove` and `TextMorph`, rendered with `nsh-motion strip` at 1920x1080, 30 fps:

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, MagicMove, TextMorph } from "nsh-motion";

function Launch() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <MagicMove
        steps={[
          { at: 0, items: { card: { x: 120, y: 120, width: 420, height: 220, color: "#1e293b", radius: 24 } } },
          { at: 20, items: { card: { x: 760, y: 120, width: 1040, height: 320, color: "#0ea5e9", radius: 56 } } },
        ]}
        render={() => (
          <View style={{ width: "100%", height: "100%", alignItems: "center", justifyContent: "center" }}>
            <Text style={{ color: "#f8fafc", fontSize: 48, fontWeight: 700 }}>Shared element</Text>
          </View>
        )}
      />
      <View style={{ position: "absolute", left: 0, top: 600, width: "100%", alignItems: "center" }}>
        <TextMorph texts={["Native", "Motion"]} at={[0, 70]} durationInFrames={36} fontSize={180} fontWeight={800} color="#f8fafc" />
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="launch" width={1920} height={1080} fps={30} durationInFrames={150} component={Launch} />);
```

`CrossMorph`, `CountFlip` and `Marker`, rendered the same way:

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, CountFlip, CrossMorph, Marker } from "nsh-motion";

function Panel(props: { color: string; label: string }) {
  return (
    <View style={{ width: "100%", height: "100%", backgroundColor: props.color, alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#f8fafc", fontSize: 96, fontWeight: 800 }}>{props.label}</Text>
    </View>
  );
}

function Results() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <CrossMorph
        style={{ left: 120, top: 180, width: 760, height: 420, borderRadius: 32 }}
        from={<Panel color="#1e293b" label="Draft" />}
        to={<Panel color="#0c4a6e" label="Shipped" />}
        at={10}
        durationInFrames={24}
      />
      <CountFlip to={12480} fontSize={200} durationInFrames={60} style={{ left: 1000, top: 240, width: 800, height: 300 }} />
      <Marker kind="circle" box={{ x: 1100, y: 280, width: 600, height: 220 }} at={40} durationInFrames={24} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="results" width={1920} height={1080} fps={30} durationInFrames={150} component={Results} />);
```

## Limits

- `MagicMove` has no layout pass: boxes are the numbers you give. Each `render(id)` is clipped to its box and turns with it. The first step's `at` must be 0, and later step `at` values must not decrease.
- `TextMorph` texts are single lines; a newline throws. By `char`, the default `stagger` is 0.6 frames per glyph, lowered for long texts so that the last glyph starts within `durationInFrames` of the first. Glyph positions come from the renderer's text layout, the one `tsx/text.tsx` uses. Outside a render (a live app) an estimate is used. Matching is the longest common run of glyphs or words between neighbouring texts, so a repeated letter can be matched to the wrong copy. Texts are centred on the widest one.
- `CrossMorph` layers are blurred past the box by three times `blur`; the box clips them.
- `Flip` faces should fill the box; the back face shows from 90 degrees on.
- `CountFlip` formats the value with `toFixed(decimals)`; a column that is not a digit in either value shows its character without a card. A negative range reserves a sign cell to the left of the digits, which stay centred; blank leading digit cards take no space. The magnitude is limited to 1e15.
- Color props (`color`, `cardColor`, `ring`) take any CSS color string the renderer paints. `MagicMove` item `color` is blended between steps, so it must be hex, `rgb()`, `rgba()` or `transparent`; other forms throw at mount.
- `Ticker` wraps from the last word to the first, so repeated words show twice in a row.
- `Marker` `circle` is an ellipse fitted to the box, so a wide box gets a wide ellipse: keep `padding` small when labels sit next to the box.
- `Marker` boxes are not measured from content: place them with the numbers of the layout. An arrow's tail may leave the frame.
- `ZoomTo` and `FocusBox` fit to the composition's size, so put them full-frame. Their children are drawn at composition scale.
- `DeviceShowcase` draws a rounded screen with a bezel, not a device outline. Its tilt eases in with the entrance.
- Blur, perspective and `FocusBox` redraw whole frames; long compositions with many of them render slower.
