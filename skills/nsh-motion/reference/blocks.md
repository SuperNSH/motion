# Blocks

Ready-made components from `nsh-motion` for the parts a video keeps reusing: titles, lower thirds, data cards, social posts, chat, device frames and end screens. Each block is a pure function of its frame: it keeps no state and runs no timers, so the same frame paints the same pixels at any painter count.

## Common props

- `durationInFrames` (`BlockBase`): the block's own length; it fades out over the last 12 frames.
- `theme`: `accent`, `foreground`, `background`, `fontFamily`. Missing keys come from the `<ThemeProvider>` style (`toBlockTheme`), or from `DEFAULT_BLOCK_THEME` (`BlockTheme`) without one.
- `style`: a `ViewStyle` merged over the block's root, for position and size. Full-frame blocks (`TitleCard`, `QuoteCard`, `EndScreen`, `LogoReveal`, `Comparison`, `SplitScreen`, `Spotlight`) fill their parent; the others size to their content or a fixed width until `style` sizes them.
- Colors are `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()` or `rgba()`. Any other value throws, naming the block and the prop.
- Lengths in props are points; text and strokes scale with `min(width, height) / 1080`. `Cursor` and `Connector` points are in the parent's box. `Spotlight` `x` and `y` are frame pixels, and it must sit directly in the frame because it covers its parent.
- `Animatable<T>` props (`Comparison.split`, `Spotlight.x`, `Spotlight.y`) take a number or a `(frame) => number`. Every other prop is read when the block mounts: text that must change over time needs one block per state inside a `Sequence`.

## Exports

| Export | Props | What it draws |
| --- | --- | --- |
| `DEFAULT_BLOCK_THEME` | `BlockTheme` | The theme every block falls back to. |
| `qrMatrix` | `(value, ecc?) => boolean[][]` | The QR module grid that `QrCode` paints. |
| `Icon` | `path?` or `svg?`, `size?`, `color?`, `strokeWidth?`, `filled?`, `drawFrames?` | An SVG path in a 24-unit box, or SVG markup; `drawFrames` traces the stroke in. |
| `LowerThird` | `name`, `title?`, `side?` | A name and title card on the left or right side. |
| `TitleCard` | `title`, `subtitle?`, `eyebrow?`, `align?` | A large title with an accent rule and optional eyebrow and subtitle. |
| `QuoteCard` | `quote`, `author?`, `role?` | A quotation with a large accent mark and the author line. |
| `ListReveal` | `items`, `numbered?`, `stagger?` | Rows that appear one after another, `stagger` frames apart (default 10); 7 rows at most. |
| `Countdown` | `seconds` (0.001 to 99), `label?`, `doneLabel?` | A ring with the seconds left; `doneLabel` (default `Go`) replaces the number at zero, and `label` fades out there. |
| `CallToAction` | `label`, `url?` | A button-shaped call to action with an optional URL line. |
| `ProgressBar` | `position?`, `height?`, `color?`, `markers?`, `theme?`, `style?` | A bar that fills across the composition; `markers` are frame numbers. |
| `BrowserFrame` | `url?`, `children?` | A browser window around its children, with the address bar. |
| `PhoneFrame` | `children?` | A phone bezel around its children. |
| `LaptopFrame` | `children?` | A laptop lid and base around its children. |
| `Cursor` | `path` (`{ frame, x, y }[]`), `clicks?` (frames), `size?`, `color?` | A pointer that follows `path` and ripples at each click. |
| `Connector` | `from`, `to`, `bend?`, `drawFrames?`, `delay?`, `color?`, `width?`, `arrow?` | A curved line between two points, drawn over `drawFrames` frames. |
| `Watermark` | `text?` or `src?`, `corner?`, `opacity?` | A small text or image mark in a corner. |
| `SafeArea` | `format` (`reels`, `landscape`, `square`), `guides?`, `children?` | Positions its children inside the platform's safe margins; `guides` draws the edge. |
| `Badge` | `label`, `tone?` (`accent`, `neutral`, `success`, `warning`) | A pill label. |
| `Milestones` | `items` (`MilestoneItem[]`), `orientation?`, `stagger?` | Dated steps in a row (6 at most) or a column (5 at most); `stagger` frames apart (default 14). |
| `Comparison` | `before`, `after`, `labels?`, `split?` | Two elements with a wipe handle; `split` is the fraction shown on the left. |
| `StatCard` | `value`, `label`, `prefix?`, `suffix?`, `decimals?`, `countFrames?` | A number that counts up over `countFrames` frames (default 48). |
| `Testimonial` | `quote`, `name`, `role?`, `avatar?`, `rating?` | A review card with stars and an avatar. |
| `SocialPost` | `name`, `handle`, `body`, `avatar?`, `image?`, `likes?`, `time?` | A post card with avatar, body text, optional image and counts. |
| `Chat` | `messages` (`ChatMessage[]`), `interval?`, `typing?` | Messages that appear in turn after a typing indicator (frames, defaults 40 and 22). |
| `Notification` | `title`, `body?`, `app?` | A system-style notification banner near the top. |
| `EndScreen` | `title`, `subtitle?`, `actions?`, `logo?` | A closing title with action pills; the pills appear about 30 frames in. |
| `LogoReveal` | `name`, `tagline?`, `markPath?` | A mark that springs in, then the name word by word; the name shrinks to fit the frame. |
| `SplitScreen` | `left`, `right`, `ratio?` | Two panels side by side; `ratio` is the left share, 0.05 to 0.95. |
| `PictureInPicture` | `children?`, `corner?`, `size?`, `inset?`, `aspect?` | A rounded inset; `size` is a fraction of the width (0.05 to 0.9), `inset` points from the edge. |
| `Marquee` | `items`, `speed?`, `size?`, `weight?` | A looping row of items; `speed` is points per frame (default 4). |
| `Spotlight` | `x`, `y`, `radius`, `dim?`, `feather?`, `children?` | Dims everything except a soft circle at `x`, `y` (frame pixels). `radius` and `feather` are points. |
| `QrCode` | `value`, `ecc?` (`L`, `M`, `Q`, `H`), `size?`, `foreground?`, `background?`, `quietZone?` | A QR code of `value` (UTF-8) with a quiet zone of `quietZone` modules (default 4); `size` gives at least one pixel per module. |

Types: `BlockBase`, `BlockTheme`, `Animatable`, `QrEcc`, `CursorPoint`, `ConnectorPoint`, `MilestoneItem`, `ChatMessage`, `SafeAreaFormat`. Each component also has a `<Name>Props` type.

## Limits

- `Icon` takes `path` or `svg`, exactly one. No icon set is bundled: pass the path data or markup yourself.
- `QrCode` encodes byte mode in versions 1 to 10. A value that needs more throws.
- `ListReveal` takes 7 items at most, `Milestones` 5 in a column and 6 in a row, and `Countdown` 99 seconds at most. Longer lists run off the frame, so the block throws instead; split them across scenes.
- `Cursor` and `Connector` take points in their parent's box, which they fill. Place them in the same parent as the elements they point at.
- Easings and spring settings are fixed. Shape timing with `durationInFrames`, `delay`, `stagger`, `countFrames`, `interval`, `typing` and `drawFrames`.

## Example

A lower third and a badge, with a watermark (rendered with `nsh-motion still --frame 40`):

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Badge, Composition, LowerThird, Watermark } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <Badge label="NEW" tone="accent" style={{ position: "absolute", left: 96, top: 96 }} />
      <LowerThird name="Ada Lovelace" title="Analytical engine, 1843" durationInFrames={90} />
      <Watermark text="nsh.dev" corner="top-right" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />);
```

A browser with a click, a QR code in the corner (rendered at frames 60 and 100):

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, BrowserFrame, Composition, Cursor, QrCode, useVideoConfig } from "nsh-motion";

function Scene() {
  const { width, height } = useVideoConfig();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", alignItems: "center", justifyContent: "center" }}>
      <BrowserFrame url="app.example.com/checkout" style={{ width: width * 0.6, height: height * 0.6 }} durationInFrames={120}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", backgroundColor: "#111c31" }}>
          <View style={{ width: 360, height: 96, borderRadius: 48, backgroundColor: "#38bdf8", alignItems: "center", justifyContent: "center" }}>
            <Text style={{ color: "#0b1220", fontSize: 34, fontWeight: 700 }}>Pay now</Text>
          </View>
        </AbsoluteFill>
      </BrowserFrame>
      <Cursor
        path={[
          { frame: 0, x: width * 0.2, y: height * 0.8 },
          { frame: 30, x: width * 0.5, y: height * 0.55 },
        ]}
        clicks={[40]}
        durationInFrames={120}
      />
      <QrCode value="https://nsh.dev/motion" size={240} style={{ position: "absolute", right: 96, bottom: 96 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={120} component={Scene} />);
```

The full reel, `examples/features/blocks.tsx`, shows every block in 14.8 seconds at 1920 by 1080 and 30 fps.
