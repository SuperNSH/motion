# Captions

Captions are word-timed text laid over a frame. `Captions` shows the words in pages (a row of up to four words by
default; a run of joined Han or Kana characters counts as one word) and lights them in one of seven modes. The parsers
and converters turn subtitle files and speech-to-text JSON into words, and the serializers write SRT and WebVTT back
out. Everything is a pure function of the frame.

## Exports

| Export | Signature | Notes |
|---|---|---|
| `Captions` | `<Captions words mode? preset? stylePreset? placement? safeArea? maxLines? maxWords? maxGapMs? offsetMs? style? wordStyle? activeStyle? spokenStyle? upcomingStyle? renderWord? />` | The captions element. Counts time from its `<Sequence>`. |
| `captionPages` | `(words: CaptionWord[], options?: { maxWords?, maxGapMs?, maxEm? }) => CaptionPage[]` | Groups words into pages: 4 words, a 600 ms gap and no em limit by default. Keeps the words' order. |
| `parseSrt` | `(text: string) => CaptionWord[]` | Reads SRT cues. Inline text is split by character class; times are shared by character count. |
| `parseVtt` | `(text: string) => CaptionWord[]` | Reads WebVTT. The first line must be `WEBVTT`; `NOTE`, `STYLE` and `REGION` blocks are skipped; inline word times are exact. |
| `chunkCaptions` | `(words: CaptionWord[], options?: { maxChars?, maxMs?, gapMs? }) => CaptionCue[]` | Groups words into cues: 42 characters, 4000 ms and an 800 ms gap by default. A new cue starts where the speaker changes; a cue whose words share a speaker keeps it. |
| `serializeSrt` | `(cues: CaptionCue[]) => string` | SRT text with `HH:MM:SS,mmm` times. Throws for an empty cue, text that is not a string or contains `-->`, or a cue that does not end after it starts once rounded to milliseconds. |
| `serializeVtt` | `(cues: CaptionCue[]) => string` | WebVTT text with `HH:MM:SS.mmm` times, starting with `WEBVTT`. The same checks as `serializeSrt`. |
| `captionsFromWhisper` | `(json: unknown) => CaptionWord[]` | Whisper JSON: `segments[].words` (`word`, `start`, `end` in seconds), or segments without words, whose text shares the segment's time. A word's `probability` becomes `confidence`; a segment's `speaker` passes to its words. |
| `captionsFromOpenAi` | `(json: unknown) => CaptionWord[]` | The transcription `verbose_json` with `words`, or with `segments` when no words are given. |
| `captionsFromElevenLabs` | `(json: unknown) => CaptionWord[]` | Speech-to-text `words` (`text`, `start`, `end`). Spacing and audio events are dropped. `speaker_id` becomes `speaker` and `exp(logprob)` becomes `confidence`. |
| `captionPageAt` | `(pages: CaptionPage[], ms: number) => number` | The index of the page shown at `ms`, or -1. Used by the tests. |
| `captionWordAt` | `(words: CaptionWord[], ms: number) => number` | The index of the last word that has started by `ms`, or -1. |
| `startsRightToLeft` | `(words: CaptionWord[]) => boolean` | Whether the first letter of a page is in a right-to-left script. |

Types: `CaptionWord` (`{ text, startMs, endMs, confidence?, speaker?, metadata?, spaceBefore? }`), `CaptionCue`
(`{ startMs, endMs, text, speaker?, metadata? }`), `CaptionMetadata`, `CaptionPage`, `CaptionsProps`, `CaptionMode`, `CaptionPreset`, `CaptionPlacement`, `CaptionWordState`, `ChunkCaptionsOptions`.

## Word fields

Every importer keeps the optional fields it finds on a word, and the explicit `confidence`, `speaker`, `metadata`
and `spaceBefore` keys of any of the three formats. A word that the importer splits (a run of Han characters, say)
gives every part its fields and only the first part its `spaceBefore`. `confidence` outside 0 to 1, a speaker that
is not a string or a `spaceBefore` that is not a boolean throws, naming the word.

`spaceBefore: false` glues a word to the one before it (`do` + `n't`), in cue text and on screen, and the glued word
does not count toward `maxWords`; `true` always keeps the space. Without it, the CJK and punctuation rules decide.

## Modes

`mode` is `page` unless set. In every mode a word stays where it is while the active word moves: emphasis changes
colour and transform, the accent box and the reveal also fade in opacity, and `word` mode shows only the active word,
centred on its own. No mode reflows a line as its active word changes.

| Mode | What the active word does |
|---|---|
| `page` | Takes `activeStyle`'s colour (yellow by the bold preset). Today's look. |
| `word` | Only the active word is shown, 1.2 times the preset size, scaling from 90% to 100% in 150 ms. |
| `highlight` | Its text takes the accent text colour on a rounded accent box that fades in over 120 ms. |
| `karaoke` | Each word is the upcoming colour, and a second copy in the active colour is masked with a linear gradient that moves across it. |
| `reveal` | Words appear in place, fading in over 200 ms and rising 0.3 em, once they start. |
| `pop` | The active word swells to 115% of its size and settles back over 300 ms. |
| `pill` | Every word sits on a dark rounded box; the active word's box takes the accent colour. |

## Presets

| Preset | Look |
|---|---|
| `bold` (default) | White 64 px bold with a soft shadow; yellow active word. |
| `clean` | 600 weight, light blue active word, subtle shadow; boxes take a deeper blue accent. |
| `news` | Uppercase 800 weight with 1 px tracking and a red accent. |
| `neon` | Magenta glow, cyan active word. |
| `tiktok` | 900 weight with a dark halo, yellow active word on a pink accent. NSH draws one text shadow layer, so the halo is a single blur, not an outline. |

## Props

- `stylePreset`: a style id or `StylePreset` (see `reference/styles.md`). It sets the font, colours, case, tracking and
  default `mode`, and puts the words on a card in `cardBg` (in `pill` mode each word is a card). Without it the
  `<ThemeProvider>` style applies; a `preset` prop wins over both.
- `placement`: `"bottom"` (default), `"top"` or `"center"`.
- `safeArea`: `true` (default) keeps 60 points from the sides and 90 from the top or bottom edge, scaled to the shorter
  side at 1080; `false` keeps 24.
- `maxLines`: 2 by default. A page holds no more text than that many lines, estimated per word (see Limits).
- `spokenStyle` and `upcomingStyle` restyle words that have finished or not yet started. In `karaoke`,
  `upcomingStyle` restyles the base copy of words not yet started and `spokenStyle` the fill of words already spoken.
- `renderWord(word, state)` returns the element for each word. `state` has `index`, `active()`, `spoken()`,
  `upcoming()`, `progress()` (0 to 1 over the word's own time) and `elapsedMs()` (milliseconds since the word
  started; negative before), all read inside JSX, and the word's `speaker` and `metadata`.
- `wordStyle`, `activeStyle`, `style`, `offsetMs`, `maxWords` and `maxGapMs` work as before. The default
  `mode="page"` with `preset="bold"` paints the same pixels as before these modes were added.

## Snippets

Highlight mode with a parsed VTT track (run as a 1920x1080 still):

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Captions, Composition, parseVtt } from "nsh-motion";

const WORDS = parseVtt(`WEBVTT

00:00.500 --> 00:03.000
Each word lights up in turn, and the page holds four.`);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      <Captions words={WORDS} mode="highlight" preset="clean" placement="bottom" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />);
```

Cues from SRT text, written back out as SRT (run as a still; the Chinese line keeps its punctuation attached):

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, chunkCaptions, parseSrt, serializeSrt } from "nsh-motion";

const cues = chunkCaptions(
  parseSrt(`1
00:00:00,000 --> 00:00:03,000
你好，世界。「日本語」です`),
  { maxChars: 12 },
);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a", padding: 40 }}>
      <Text style={{ color: "#e2e8f0", fontSize: 30, fontFamily: "monospace" }}>{serializeSrt(cues)}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={1280} height={720} fps={30} durationInFrames={30} component={Scene} />);
```

## Limits

- Line breaks come from the flex layout. `maxLines` estimates each word at 0.6 em per character, 0.85 em for capitals,
  1 em for Han, Kana and Hangul characters and 0.3 em per space, and fills 90% of the line, less one box's padding per line in `highlight` and `pill`. The estimate ignores the
  real font: a page of wide capitals can wrap onto more lines than `maxLines`, and a page of narrow text onto fewer. It
  is an estimate, not a guarantee.
- Words are used in the order they are given. A word that starts before the one before it begins a new page. A page
  that starts before the previous page ends waits for it: its words move by the same delay, so overlapping cues never
  interleave, and each word keeps its time within its page. A waiting page is shown late.
- Chinese, Japanese and Korean text: a Han or Kana character is one word. Closing punctuation stays with the character
  before it, and opening punctuation with the one after. A run of joined characters counts as one word for `maxWords`,
  so pages of Chinese or Japanese are bounded by `maxEm` (`<Captions>` sets it from `maxLines`) and by sentence ends;
  `captionPages` without `maxEm` does not bound a long run. A joined run wraps between its characters like any other
  text, and in `highlight` and `pill` the box pads the whole run once (the highlight stays on each character). Hangul
  words follow the spaces. There are no line-breaking rules beyond that.
- Karaoke's fill edge is hard (a 1.2% gradient). Right-to-left pages flip the fill's direction.
- Converters read times in seconds and round to milliseconds. They keep a word's confidence and speaker where the
  format has them, as described under the word fields above. They do not read ElevenLabs alignment (text-to-speech)
  data.
- Captions are drawn as text, so a font the machine lacks is replaced by a system font.
