# Paint

How frames are painted: which layers are limited to their content, and what painters share. A bounded layer paints the same pixels as the full-canvas layer it replaces; every case whose pixels could differ stays full-canvas.

## Exports

This feature adds no TSX module. Its public Rust exports are:

| Export | Signature | Purpose |
|---|---|---|
| `ImageStore` | `ImageStore::new(byte_limit: usize)`; `Default` is 512 MiB | One store per render job. Decoded images, SVG images and shadow masks are kept once and shared by every painter. |
| `Painter::set_image_store` | `fn set_image_store(&mut self, store: ImageStore)` | Gives a painter the job's store. A painter without one keeps a private store. |

## Layer bounds

A translucent group (opacity below 1) or a normal-blend group is painted into an offscreen layer. The layer is limited to the device area its content can reach, measured from the canvas origin, when all of these hold:

- the group's transform only translates: no scale, rotation, skew or perspective;
- the clip at the group is at the canvas origin, so the layer's origin is the same as before;
- the content reaches no further than the rules below say.

A layer starts at the canvas origin and ends at its content's far edge, so a bounded layer only shrinks its right and bottom edges. A layer's own box is not used as its origin, because a shifted origin rounds every coordinate inside the layer differently.

The reach of the content is:

- a rectangle, rounded rectangle, image, canvas or path: its box, plus 2 pixels of edge;
- a border stroke: its box, plus half its widest side, plus 2 pixels;
- a box shadow: its offset, spread and blur (the pad of its blur mask).

A group keeps its full-canvas layer when it holds anything whose reach is not bounded: text, shaders, a backdrop filter, a blurred image, an inset shadow, a filter with reach on the group (blur or drop shadow), a blend mode other than `normal` (on the group or nested in it), a perspective transform, a scale or rotation of the group, or a nested blur whose device sigma is above 100 pixels.

## Example

Save as `glow.tsx`. It is the first fixture of `crates/nsh-motion/tests/fixtures/paint/`:

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: 120, height: 80, backgroundColor: "#ffffff", boxShadow: "0 0 24px #ffffff", opacity: 0.5 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="glow" width={320} height={200} fps={30} durationInFrames={1} background="#000000" component={Scene} />);
```

`nsh-motion still glow.tsx -o glow.png` gives, on the 320 by 200 frame, a red channel of 42 six points outside the box's left edge, 7 twenty points outside, 0 at 90 points out, 128 at the centre (white at half opacity over black), and 7 twenty points outside the right edge too. The fixture's test asserts those values and the frame's FNV-1a hash as recorded before the layer bounds.

The fixtures are `glow.tsx`, `blur.tsx` (a blur filter, unbounded), `rotated.tsx` (a non-translating root, unbounded), `photos.tsx` (one decoded photo drawn twice) and `fade.tsx` (a bounded shadow reaching past the right and bottom edges). The `fade.tsx` hash was recorded before the change too.

## Image store and memory

- The store keeps decoded RGBA images up to its byte limit (512 MiB by default) and shadow masks in a quarter of that, each with least-recently-used eviction.
- A key is decoded once per store: a painter that misses a key waits for the decode in progress instead of decoding again or reading the file again. The decode runs outside the store lock.
- Painters keep no decoded image between draws. An evicted image is freed once no draw holds it, so resident decoded memory is about the byte limit plus one image per painter that is drawing.
- An image larger than the limit is decoded at every draw; it is not kept.
- A failed key is remembered by each painter that met it and not decoded again by that painter. The store does not keep failures.
- Preloading decodes every image a list draws, on the thread that calls `Painter::preload`. In a render that is the engine thread, once per key per job, so a slow decode delays the ready gate. There is no decode pool yet.

## Limits

- No timing was taken for this change. The speed targets (fades and glow at least twice as fast, photos at least three times as fast) are not demonstrated. The bounds shrink only the right and bottom of a translucent group, so a box near the top left of the frame gains little.
- Text layers and blur or drop-shadow filter layers stay full-canvas. Every label in a fade, and every glow made with a filter, gets no layer-size gain.
- Pixel identity with the unbounded painter is checked by a property test over generated lists (`crates/nsh-render/src/bounds.rs`): 500 trees for each of three canvas sizes and two seeds, with nested opacity, blur, drop shadows, shadows, clips, rotations, negative scales, perspective, images with blur or tint, SVG images, canvases and non-normal blends. The fixtures' frame hashes are checked by the feature tests. This is evidence, not a proof. A case that changes pixels must stay full-canvas.
- Inset shadows are drawn at each frame, not cached: a cache would change their pixels.
- Not done: blurring only the visible part of a box shadow under an opaque box. Clipping the blur to the visible part changes the edge pixels, so it is not done.
- Not done: text reach (the layout box, the glyph overflow and the text shadow). It would need the same pixel check before it could be bounded.
- A still or frame render of an exact worker shares one store per stage thread; two stages decode an image each.
