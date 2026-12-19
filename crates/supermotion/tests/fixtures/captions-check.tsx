import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

import { parseSrt, parseVtt } from "../../../../tsx/caption-io.ts";
import { captionPageAt, captionPages, captionWordAt, startsRightToLeft } from "../../../../tsx/captions.tsx";

const failures: string[] = [];
const equal = (name: string, actual: unknown, expected: unknown) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    failures.push(name + ": " + JSON.stringify(actual) + " != " + JSON.stringify(expected));
  }
};
const throwsWith = (name: string, fragment: string, run: () => unknown) => {
  try {
    run();
    failures.push(name + ": accepted");
  } catch (error) {
    const message = String(error);
    if (!message.includes(fragment)) failures.push(name + ": " + message);
  }
};
const word = (text: string, startMs: number, endMs: number) => ({ text, startMs, endMs });
const texts = (words: { text: string }[]) => words.map((item) => item.text);

equal(
  "srt with a BOM, CRLF, cue numbers, a two-line cue and no final newline",
  parseSrt("﻿1\r\n00:00:01,000 --> 00:00:02,000\r\nab cd\r\nef gh\r\n\r\n2\r\n00:00:03.000 --> 00:00:04.000\r\nxy"),
  [word("ab", 1000, 1250), word("cd", 1250, 1500), word("ef", 1500, 1750), word("gh", 1750, 2000), word("xy", 3000, 4000)],
);
equal(
  "srt with bare CR line endings",
  parseSrt("1\r00:00:01,000 --> 00:00:02,000\rab\r\r2\r00:00:02,000 --> 00:00:03,000\rcd"),
  [word("ab", 1000, 2000), word("cd", 2000, 3000)],
);
equal(
  "srt tags are removed and entities decoded",
  parseSrt("1\n00:00:01,000 --> 00:00:02,000\n<i>a</i> <c.red>&amp;</c> <v Ann>&lt;i&gt;"),
  [word("a", 1000, 1200), word("&", 1200, 1400), word("<i>", 1400, 2000)],
);
equal("lrm stays inside its word", parseSrt("1\n00:00:01,000 --> 00:00:02,000\nx&lrm;y z"), [
  word("x‎y", 1000, 1750),
  word("z", 1750, 2000),
]);
equal(
  "a cue without text is skipped",
  parseSrt("1\n00:00:01,000 --> 00:00:02,000\n\n2\n00:00:03,000 --> 00:00:04,000\nhi"),
  [word("hi", 3000, 4000)],
);
equal(
  "srt is sorted by start",
  parseSrt("2\n00:00:05,000 --> 00:00:06,000\nlate\n\n1\n00:00:01,000 --> 00:00:02,000\nearly"),
  [word("early", 1000, 2000), word("late", 5000, 6000)],
);
equal(
  "cues with no blank line between them",
  parseSrt("1\n00:00:01,000 --> 00:00:02,000\nhi\n2\n00:00:03,000 --> 00:00:04,000\nyou"),
  [word("hi", 1000, 2000), word("you", 3000, 4000)],
);
equal(
  "cues with no blank line and no number between them",
  parseVtt("WEBVTT\n\n00:01.000 --> 00:02.000\nhi\n00:03.000 --> 00:04.000\nyou"),
  [word("hi", 1000, 2000), word("you", 3000, 4000)],
);
equal("srt hours", parseSrt("1\n01:00:00,000 --> 01:00:01,000\nhour"), [word("hour", 3600000, 3601000)]);
throwsWith("srt malformed time names its line", "line 2", () => parseSrt("1\n00:00:0x,000 --> 00:00:02,000\nx"));
throwsWith("srt malformed time names the token", '"00:00:0x,000"', () => parseSrt("1\n00:00:0x,000 --> 00:00:02,000\nx"));
equal("a cue ending before its start lasts 1 ms", parseSrt("1\n00:00:02,000 --> 00:00:01,000\nx"), [word("x", 2000, 2001)]);
equal("a zero-length cue lasts 1 ms", parseSrt("1\n00:00:02,000 --> 00:00:02,000\nx"), [word("x", 2000, 2001)]);
throwsWith("text before any cue throws", 'no "start --> end" time line', () =>
  parseSrt("hello\n\n1\n00:00:01,000 --> 00:00:02,000\nx"),
);
throwsWith("srt block without a time line", 'no "start --> end" time line', () => parseSrt("1\nhello"));
equal(
  "a blank line inside a cue continues it",
  parseSrt("1\n00:00:01,000 --> 00:00:02,000\nab\n\ncd"),
  [word("ab", 1000, 1500), word("cd", 1500, 2000)],
);
equal(
  "a digits-only block after a cue is a stray cue number",
  parseSrt("1\n00:00:01,000 --> 00:00:02,000\nab\n\n3\n\ncd"),
  [word("ab", 1000, 1500), word("cd", 1500, 2000)],
);
equal("a fraction of one digit is tenths", parseSrt("1\n00:00:01,5 --> 00:00:02,25\nab"), [word("ab", 1500, 2250)]);
equal("ASS style tags are removed", parseSrt("1\n00:00:01,000 --> 00:00:02,000\n{\\an8}{\\pos(10,20)}top words"), [
  word("top", 1000, 1375),
  word("words", 1375, 2000),
]);
equal("a lone < is text", parseSrt("1\n00:00:01,000 --> 00:00:02,000\na < b"), [
  word("a", 1000, 1333),
  word("<", 1333, 1667),
  word("b", 1667, 2000),
]);
equal("a tag cannot cross a line", parseSrt("1\n00:00:01,000 --> 00:00:02,000\na <b\nc> d"), [
  word("a", 1000, 1167),
  word("<b", 1167, 1500),
  word("c>", 1500, 1833),
  word("d", 1833, 2000),
]);
equal(
  "quotes, apostrophes and numeric entities are decoded",
  parseSrt("1\n00:00:01,000 --> 00:00:02,000\n&quot;x&apos; &#39;y&#8217; &#x2019;z"),
  [word('"x\'', 1000, 1375), word("'y’", 1375, 1750), word("’z", 1750, 2000)],
);
equal(
  "overlapping cues stay grouped in start order",
  texts(parseSrt("1\n00:00:00,000 --> 00:00:04,000\nlong one\n\n2\n00:00:01,000 --> 00:00:02,000\nshort")),
  ["long", "one", "short"],
);
equal(
  "an inline word time after the cue's end is clamped into it",
  parseVtt("WEBVTT\n\n00:00.000 --> 00:01.000\na <00:02.000>b"),
  [word("a", 0, 1000), word("b", 1000, 1000)],
);

equal(
  "vtt header, NOTE, STYLE, REGION, cue ids and settings",
  parseVtt("﻿WEBVTT - title\r\nKind: captions\r\n\r\nNOTE\r\nnote text\r\n\r\nSTYLE\r\n::cue { color: red }\r\n\r\nREGION\r\nid:top\r\n\r\nintro\r\n00:01.000 --> 00:02.000 align:start position:10%\r\nhello world\r\n\r\n00:03.000 --> 00:04.000\r\nnext"),
  [word("hello", 1000, 1500), word("world", 1500, 2000), word("next", 3000, 4000)],
);
equal(
  "vtt inline word times give the following words their start",
  parseVtt("WEBVTT\n\n00:00.000 --> 00:02.000\n<00:00.500>Hello <00:01.000>big <00:01.500>world"),
  [word("Hello", 500, 1000), word("big", 1000, 1500), word("world", 1500, 2000)],
);
equal("vtt words without times share the cue by length", parseVtt("WEBVTT\n\n00:00.000 --> 00:01.000\na bb ccc"), [
  word("a", 0, 167),
  word("bb", 167, 500),
  word("ccc", 500, 1000),
]);
equal("a script without spaces splits into one word per character", parseVtt("WEBVTT\n\n00:00.000 --> 00:02.000\n你好世界"), [
  word("你", 0, 500),
  word("好", 500, 1000),
  word("世", 1000, 1500),
  word("界", 1500, 2000),
]);
equal("closing punctuation stays with the character before it", parseVtt("WEBVTT\n\n00:00.000 --> 00:02.000\n你好。「世」"), [
  word("你", 0, 333),
  word("好。", 333, 1000),
  word("「世」", 1000, 2000),
]);
throwsWith("vtt needs its header", "must start with WEBVTT", () => parseVtt("00:00.000 --> 00:01.000\nhi"));

const words = [
  word("a", 0, 100),
  word("b", 100, 200),
  word("c", 200, 300),
  word("d", 300, 400),
  word("e", 1001, 1100),
  word("f", 1100, 1200),
];
equal("pages break after maxWords and at a gap over maxGapMs", captionPages(words), [
  { startMs: 0, endMs: 400, words: words.slice(0, 4) },
  { startMs: 1001, endMs: 1200, words: words.slice(4) },
]);
equal("a gap of exactly maxGapMs keeps the page", captionPages([word("a", 0, 100), word("b", 700, 800)]), [
  { startMs: 0, endMs: 800, words: [word("a", 0, 100), word("b", 700, 800)] },
]);
equal("a sentence end starts a page", captionPages([word("Hi.", 0, 100), word("there", 100, 200)]), [
  { startMs: 0, endMs: 100, words: [word("Hi.", 0, 100)] },
  { startMs: 100, endMs: 200, words: [word("there", 100, 200)] },
]);
equal("a closing quote after the sentence end still ends it", captionPages([word('said."', 0, 100), word("then", 100, 200)]), [
  { startMs: 0, endMs: 100, words: [word('said."', 0, 100)] },
  { startMs: 100, endMs: 200, words: [word("then", 100, 200)] },
]);
equal(
  "a gap of exactly maxGapMs is extended when a page ends there",
  captionPages([word("x", 0, 100), word("y", 700, 800)], { maxWords: 1 }),
  [
    { startMs: 0, endMs: 700, words: [word("x", 0, 100)] },
    { startMs: 700, endMs: 800, words: [word("y", 700, 800)] },
  ],
);
equal("a short gap extends the page to the next start", captionPages([word("x", 0, 100), word("y", 600, 700)], { maxWords: 1 }), [
  { startMs: 0, endMs: 600, words: [word("x", 0, 100)] },
  { startMs: 600, endMs: 700, words: [word("y", 600, 700)] },
]);
equal("a page ends at its longest word, not its last", captionPages([word("a", 0, 1000), word("b", 100, 300)]), [
  { startMs: 0, endMs: 1000, words: [word("a", 0, 1000), word("b", 100, 300)] },
]);
equal(
  "overlapping words wait for the page before them",
  captionPages([word("a", 0, 1000), word("b", 100, 300), word("c", 400, 500)], { maxWords: 1 }),
  [
    { startMs: 0, endMs: 1000, words: [word("a", 0, 1000)] },
    { startMs: 1000, endMs: 1200, words: [word("b", 1000, 1200)] },
    { startMs: 1200, endMs: 1300, words: [word("c", 1200, 1300)] },
  ],
);
equal("pages keep the order their words are given in", captionPages([word("b", 100, 200), word("a", 0, 100)], { maxWords: 1 }), [
  { startMs: 100, endMs: 200, words: [word("b", 100, 200)] },
  { startMs: 200, endMs: 300, words: [word("a", 200, 300)] },
]);
equal(
  "a page holds no more em than maxEm, with 0.3 em between words",
  captionPages([word("ab", 0, 100), word("cd", 100, 200), word("ef", 200, 300)], { maxEm: 1.5 }).map((page) => page.words.length),
  [1, 1, 1],
);
equal(
  "maxEm lets words share a page while they fit",
  captionPages([word("ab", 0, 100), word("cd", 100, 200), word("ef", 200, 300)], { maxEm: 2.8 }).map((page) => page.words.length),
  [2, 1],
);
equal(
  "joined CJK characters add no gap and count as one word",
  captionPages([word("一", 0, 100), word("二", 100, 200), word("三", 200, 300), word("四", 300, 400), word("五", 400, 500)], {
    maxWords: 2,
  }).map((page) => page.words.length),
  [5],
);
equal("no words make no pages", captionPages([]), []);
throwsWith("maxWords below one", "maxWords", () => captionPages(words, { maxWords: 0 }));

const pages = captionPages(words);
equal("page before the first", captionPageAt(pages, -1), -1);
equal("page exactly at its start", captionPageAt(pages, 0), 0);
equal("page just before its end", captionPageAt(pages, 399), 0);
equal("page exactly at its end", captionPageAt(pages, 400), -1);
equal("gap between pages", captionPageAt(pages, 700), -1);
equal("second page exactly at its start", captionPageAt(pages, 1001), 1);
equal("second page exactly at its end", captionPageAt(pages, 1200), -1);
equal("after the last page", captionPageAt(pages, 5000), -1);
equal("no pages", captionPageAt([], 0), -1);
const extended = captionPages([word("x", 0, 100), word("y", 600, 700)], { maxWords: 1 });
equal("extended page ends where the next starts", [captionPageAt(extended, 599), captionPageAt(extended, 600)], [0, 1]);

const spoken = [word("a", 0, 100), word("b", 100, 200), word("c", 300, 400)];
equal("word before the first", captionWordAt(spoken, -1), -1);
equal("word exactly at its start", captionWordAt(spoken, 0), 0);
equal("word just before the next start", captionWordAt(spoken, 99), 0);
equal("word exactly at the next start", captionWordAt(spoken, 100), 1);
equal("previous word stays active until the next starts", [captionWordAt(spoken, 200), captionWordAt(spoken, 250)], [1, 1]);
equal("word exactly at a later start", captionWordAt(spoken, 300), 2);
equal("last word stays active after its end", captionWordAt(spoken, 5000), 2);
equal("no words", captionWordAt([], 0), -1);

equal("hebrew first is right to left", startsRightToLeft([word("שלום", 0, 1)]), true);
equal("latin first is left to right", startsRightToLeft([word("hi", 0, 1), word("ש", 1, 2)]), false);
equal("digits do not decide the direction", startsRightToLeft([word("2", 0, 1), word("م", 1, 2)]), true);
equal("arabic-indic digits do not decide the direction", startsRightToLeft([word("١", 0, 1), word("hi", 1, 2)]), false);
equal("arabic-indic digits before an arabic letter", startsRightToLeft([word("١", 0, 1), word("م", 1, 2)]), true);
equal("no words is left to right", startsRightToLeft([]), false);

function Scene() {
  return (
    <AbsoluteFill>
      <Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="captions-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
