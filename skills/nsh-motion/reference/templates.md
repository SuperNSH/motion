# Templates

`nsh-motion init` writes a `video.tsx` from one of 20 starter compositions. `--template NAME` picks it and `--format 16:9|9:16|1:1` picks the frame. `nsh-motion init --list` prints every name with its length and a line on what it shows, and writes nothing. `--style NAME` starts it in one of the ten art styles from `stylePresets`; each template has its own default, set by the `const STYLE` line near its top.

Every template reads its colours and fonts from `const S = stylePresets[STYLE]` and wraps its root in `<ThemeProvider theme={STYLE}>`, so blocks, charts and captions follow the same style. Change the `STYLE` line, or scaffold with `--style`, to restyle the whole video. The defaults:

| Template | Default style |
|---|---|
| `bar-race` | `risograph-cobalt` |
| `blank` | `swiss-precision` |
| `captions` | `signal-magazine` |
| `changelog` | `drafting-vellum` |
| `chart` | `swiss-precision` |
| `code` | `drafting-vellum` |
| `countdown` | `kinetic-broadcast` |
| `event` | `broadside-poster` |
| `explainer` | `atelier-bloom` |
| `listicle` | `risograph-cobalt` |
| `lyrics` | `neobrutal-zine` |
| `news` | `kinetic-broadcast` |
| `pitch` | `swiss-precision` |
| `podcast` | `atelier-bloom` |
| `product` | `signal-magazine` |
| `quiz` | `tactile-candy` |
| `quote` | `editorial-folio` |
| `showreel` | `neobrutal-zine` |
| `social` | `tactile-candy` |
| `stats` | `signal-magazine` |

Every template renders its middle frame in all three frame shapes (`crates/nsh-motion/tests/features/templates.rs`). Each sets its size in two `const` lines at the top and reads its text and colours from constants; the 14 newer templates also validate their props with a `Schema`. Each one mounts a single `<Composition>`.

## Exports

| Export | Signature | Notes |
|---|---|---|
| `init --template` | `--template blank\|captions\|…\|showreel` (default `blank`) | one of the 20 names below |
| `init --format` | `--format 16:9\|9:16\|1:1` (default `16:9`) | 1920 by 1080, 1080 by 1920, 1080 by 1080 |
| `init --style` | `--style editorial-folio\|…\|tactile-candy` (default: the template's own) | rewrites the template's `const STYLE` line; the ten names are `STYLE_IDS` |
| `init --list` | flag | prints `name  length  description`, one template per line |
| `Template::ALL` | `[Template; 20]` | the Rust catalogue; `info()` gives name, `frames` and description |
| `scaffold_with` | `(dir, force, Template, Aspect) -> Result<Scaffold, Error>` | writes the four project files in the template's default style |
| `Style::ALL` | `[Style; 10]` | the art styles; `name()` gives the id `--style` takes |
| `scaffold_styled` | `(dir, force, Template, Aspect, Option<Style>) -> Result<Scaffold, Error>` | as `scaffold_with`; `Some(style)` replaces the `STYLE` line |

### Props

Each template's `Schema` gives its props, with defaults, so `--props` and the props of a live preview take the same names. Strings and counts are checked at mount; an out-of-range value fails the render with the composition's name.

| Template | Props (default) |
|---|---|
| `podcast` | `show` ("THE NATIVE HOUR"), `episode`, `host`, `src` (""; a sound file gives a spectrum and plays as the video's sound, "" a silent procedural wave) |
| `quote` | `quote` (up to 160 characters, sized to fit the frame), `author`, `role` |
| `countdown` | `event` (up to 60 characters, wrapped and sized to fit), `when` (up to 40 characters), `seconds` (integer 1 to 5, default 5) |
| `listicle` | `title` (up to 80 characters, sized to fit), `items` (1 to 5 strings) |
| `news` | `channel` ("NSH NEWS"), `clock` ("18:04") |
| `quiz` | `question`, `options` (2 to 4 strings), `answer` (integer 0 to 3, the index of the right option; it must name one of the options), `explanation` (the line under the answer) |
| `code` | `title` |
| `changelog` | `version` (sized to fit the frame), `date`, `changes` (up to 5 strings of up to 60 characters, each "Kind: text") |
| `stats` | `year`, `frames`, `videos`, `templates` (counts that count up) |
| `bar-race` | `top` (integer 2 to 5, the number of rows) |
| `lyrics` | `credit` |
| `event` | `name`, `date`, `place`, `link` (the QR code's value) |
| `pitch` | `company`, `tagline`, `raise` |
| `showreel` | `signature` |

The other six (`blank`, `captions`, `explainer`, `chart`, `social`, `product`) take no props.

## Example

The countdown template, as written in `crates/nsh-motion/templates/countdown.tsx` (rendered at 16:9 and 9:16):

```tsx
import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Composition,
  Countdown,
  ProgressBar,
  Schema,
  Starfield,
  Watermark,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "nsh-motion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 240;

const STYLE: StyleId = "kinetic-broadcast";
const S = stylePresets[STYLE];

const BACKGROUND = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const SIGNAL = S.palette.accent;
const COUNT_LABEL = "Going live in";
const DONE_LABEL = "Live now";
const EYEBROW = "LAUNCH DAY";
const EYEBROW_SIZE = 30;
const WHEN_SIZE = 36;
const RING_SCALE = 0.46;
const TITLE_LARGEST = 96;
const TITLE_SMALLEST = 40;
const GLYPH_EM = 0.6;
const SPACE_EM = 0.3;
const LINE_EM = 1.2;
const STACK_GAP = 56;
const TITLE_GAP = 14;

const countdownSchema = Schema.object({
  event: Schema.string({ maxLength: 60, default: "nsh-motion 1.0 release" }),
  when: Schema.string({ maxLength: 40, default: "Thursday 18:00 UTC" }),
  seconds: Schema.number({ min: 1, max: 5, integer: true, default: 5 }),
});

type Props = ReturnType<typeof countdownSchema.parse>;

function wrappedHeight(text: string, size: number, width: number): number {
  let lines = 1;
  let filled = 0;
  for (const word of text.split(" ")) {
    const advance = word.length * GLYPH_EM * size;
    if (filled > 0 && filled + SPACE_EM * size + advance > width) {
      lines += 1;
      filled = advance;
    } else {
      filled = filled > 0 ? filled + SPACE_EM * size + advance : advance;
    }
  }
  return lines * size * LINE_EM;
}

function fittedSize(text: string, width: number, height: number): number {
  for (let size = TITLE_LARGEST; size >= TITLE_SMALLEST; size -= 1) {
    if (wrappedHeight(text, size, width) <= height) return size;
  }
  throw new Error(`countdown: event "${text}" does not fit ${Math.round(width)}x${Math.round(height)} px at ${TITLE_SMALLEST} px`);
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const pad = Math.round(Math.min(width, height) * 0.06);
  const ring = Math.round(Math.min(width, height) * RING_SCALE);
  const textWidth = width - pad * 2;
  const titleHeight = height - pad * 2 - ring - EYEBROW_SIZE * LINE_EM - WHEN_SIZE * LINE_EM - TITLE_GAP - STACK_GAP * 2;
  const titleSize = fittedSize(props.event, textWidth, titleHeight);
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND, padding: pad, justifyContent: "center", alignItems: "center", gap: STACK_GAP }}>
      <Starfield colors={[INK, SIGNAL]} density={0.5} background={BACKGROUND} seed={7} />
      <Animate in="fade-up" inFrames={18}>
        <Text style={{ color: SIGNAL, fontSize: EYEBROW_SIZE, fontWeight: 700, letterSpacing: 8 }}>{EYEBROW}</Text>
      </Animate>
      <Countdown
        seconds={props.seconds}
        label={COUNT_LABEL}
        doneLabel={DONE_LABEL}
        theme={{ accent: SIGNAL }}
        durationInFrames={DURATION}
        style={{ width: ring, height: ring }}
      />
      <Animate in="fade-up" inFrames={20} delay={10} style={{ alignItems: "center", gap: TITLE_GAP }}>
        <View style={{ alignItems: "center", gap: TITLE_GAP, width: textWidth }}>
          <Text style={{ color: INK, fontSize: titleSize, fontWeight: 700, letterSpacing: -2, textAlign: "center", width: textWidth }}>
            {props.event}
          </Text>
          <Text style={{ color: MUTED, fontSize: WHEN_SIZE, fontWeight: 500, textAlign: "center", width: textWidth }}>{props.when}</Text>
        </View>
      </Animate>
      <ProgressBar position="bottom" height={8} color={SIGNAL} />
      <Watermark text="nsh.dev" corner="top-right" />
    </AbsoluteFill>
  );
}

function Styled(props: Props) {
  return (
    <ThemeProvider theme={STYLE}>
      <Video {...props} />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={countdownSchema} component={Styled} />
));
```

## Limits

- The templates draw with the four bundled families (Inter, Newsreader, Oswald, Space Grotesk) through their style's `typography`; a family from `fonts/` needs its own `fontFamily`.
- `podcast` with an empty `src` draws a procedural wave and the video has no sound. A real `src` needs a readable audio file: it draws the spectrum and is mixed into the video as its sound.
- `pitch`, `showreel` and `lyrics` change scenes on hard cuts or transitions, so `nsh-motion check` reports pops and text that slides off the frame during them.
- The sample names, numbers and quotes are placeholders; no template contains a real person's claim.
