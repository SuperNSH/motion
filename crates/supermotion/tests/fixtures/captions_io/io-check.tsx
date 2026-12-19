import { mount, Text } from "nsh";
import { AbsoluteFill, captionPages, Composition } from "supermotion";

import {
  captionsFromElevenLabs,
  captionsFromOpenAi,
  captionsFromWhisper,
  chunkCaptions,
  parseSrt,
  parseVtt,
  serializeSrt,
  serializeVtt,
  type CaptionCue,
} from "../../../../../tsx/caption-io.ts";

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

const hello = [word("Hello", 0, 500), word("world", 500, 1000), word("again", 3000, 3500)];
equal("chunks break at a gap over gapMs", chunkCaptions(hello, { gapMs: 800 }), [
  { startMs: 0, endMs: 1000, text: "Hello world" },
  { startMs: 3000, endMs: 3500, text: "again" },
]);
equal("chunks break before maxChars", chunkCaptions([word("aaaa", 0, 100), word("bbbb", 100, 200)], { maxChars: 6 }), [
  { startMs: 0, endMs: 100, text: "aaaa" },
  { startMs: 100, endMs: 200, text: "bbbb" },
]);
equal("chunks break before maxMs", chunkCaptions([word("a", 0, 600), word("b", 600, 1200)], { maxMs: 1000 }), [
  { startMs: 0, endMs: 600, text: "a" },
  { startMs: 600, endMs: 1200, text: "b" },
]);
equal("a chunk of characters joins without a space", chunkCaptions([word("你", 0, 100), word("好", 100, 200)]), [
  { startMs: 0, endMs: 200, text: "你好" },
]);
equal("closing punctuation joins the word before it", chunkCaptions([word("你", 0, 100), word("。", 100, 200)]), [
  { startMs: 0, endMs: 200, text: "你。" },
]);
equal("no words make no cues", chunkCaptions([]), []);
throwsWith("chunkCaptions names maxChars", "chunkCaptions: maxChars", () => chunkCaptions(hello, { maxChars: 0 }));
throwsWith("chunkCaptions names maxMs", "chunkCaptions: maxMs", () => chunkCaptions(hello, { maxMs: 0 }));

const cue = { startMs: 1000, endMs: 2500, text: "hi" };
equal("srt of one cue", serializeSrt([cue]), "1\n00:00:01,000 --> 00:00:02,500\nhi\n");
equal("vtt of one cue", serializeVtt([cue]), "WEBVTT\n\n00:00:01.000 --> 00:00:02.500\nhi\n");
equal("empty vtt keeps its header", serializeVtt([]), "WEBVTT\n");
equal("empty srt is empty", serializeSrt([]), "");
equal("srt hours and milliseconds", serializeSrt([{ startMs: 3723045, endMs: 3723999, text: "late" }]), "1\n01:02:03,045 --> 01:02:03,999\nlate\n");
throwsWith("serializeSrt rejects an empty cue", "serializeSrt: cue 2", () =>
  serializeSrt([cue, { startMs: 3000, endMs: 4000, text: " " }]),
);
throwsWith("serializeVtt rejects a cue that ends before it starts", "serializeVtt: cue 1", () =>
  serializeVtt([{ startMs: 2000, endMs: 1000, text: "x" }]),
);

const cues = chunkCaptions(parseSrt("1\n00:00:00,000 --> 00:00:02,000\nAlpha beta gamma\n\n2\n00:00:03,000 --> 00:00:04,500\nDelta epsilon\n"), {
  maxChars: 12,
});
equal("srt and vtt of the same cues parse to the same words", parseVtt(serializeVtt(cues)), parseSrt(serializeSrt(cues)));
equal("the words of a cue stay inside its time", parseSrt(serializeSrt(cues)).every((item) => item.startMs >= 0), true);

equal(
  "whisper words with times",
  captionsFromWhisper({
    segments: [
      { start: 0, end: 1, text: " hi there", words: [{ word: " hi", start: 0, end: 0.4 }, { word: " there", start: 0.4, end: 1 }] },
    ],
  }),
  [word("hi", 0, 400), word("there", 400, 1000)],
);
equal("whisper segment without words shares its time by length", captionsFromWhisper({ segments: [{ start: 1, end: 2, text: "plain segment" }] }), [
  word("plain", 1000, 1417),
  word("segment", 1417, 2000),
]);
equal("openai words", captionsFromOpenAi({ text: "Hey", words: [{ word: "Hey", start: 0.1, end: 0.5 }] }), [word("Hey", 100, 500)]);
equal("openai segments fall back to shared times", captionsFromOpenAi({ segments: [{ start: 0, end: 2, text: "ab cd" }] }), [
  word("ab", 0, 1000),
  word("cd", 1000, 2000),
]);
equal(
  "elevenlabs keeps words and drops spacing and audio events",
  captionsFromElevenLabs({
    words: [
      { text: "Yo", start: 0, end: 0.3, type: "word" },
      { text: " ", start: 0.3, end: 0.4, type: "spacing" },
      { text: "(laughs)", start: 0.4, end: 0.6, type: "audio_event" },
      { text: "ok", start: 0.6, end: 0.8, type: "word" },
    ],
  }),
  [word("Yo", 0, 300), word("ok", 600, 800)],
);
throwsWith("openai names the bad word time", "captionsFromOpenAi: words[0].start must be a number of seconds", () =>
  captionsFromOpenAi({ words: [{ word: "a", start: "x", end: 1 }] }),
);
throwsWith("whisper names a missing segments list", "captionsFromWhisper: segments must be a JSON array", () =>
  captionsFromWhisper({ segments: "no" }),
);

const tokens = (texts: string[]) => texts.map((text, index) => word(text, index * 100, index * 100 + 100));
equal(
  "CJK closing and opening marks keep their words together",
  chunkCaptions(tokens(["他", "说", "「你", "好」，", "然", "后", "走了。", "明", "天", "见！"]), { maxMs: 60000 }),
  [{ startMs: 0, endMs: 1000, text: "他说「你好」，然后走了。明天见！" }],
);
equal(
  "Japanese punctuation joins its characters",
  chunkCaptions(parseSrt("1\n00:00:00,000 --> 00:00:04,000\nこんにちは、世界。さようなら。"), { maxMs: 60000 }),
  [{ startMs: 0, endMs: 4000, text: "こんにちは、世界。さようなら。" }],
);
equal(
  "Latin punctuation keeps the space the source had",
  chunkCaptions([word("Hello", 0, 100), word(",", 100, 200)]),
  [{ startMs: 0, endMs: 200, text: "Hello ," }],
);
equal("a Latin word glued to brackets stays one word", parseSrt("1\n00:00:00,000 --> 00:00:03,000\nCall f(x) now").map((item) => item.text), [
  "Call",
  "f(x)",
  "now",
]);
throwsWith("serializeSrt rejects a cue that rounds to zero length", "serializeSrt: cue 1 ends at 0 ms", () =>
  serializeSrt([{ startMs: 0.4, endMs: 0.49, text: "x" }]),
);
throwsWith("serializeVtt rejects an arrow in the text", "must not contain", () =>
  serializeVtt([{ startMs: 0, endMs: 1000, text: "a --> b" }]),
);
throwsWith("serializeSrt names a cue whose text is not a string", "needs text as a string", () =>
  serializeSrt([{ startMs: 0, endMs: 1000, text: 5 } as unknown as CaptionCue]),
);

equal(
  "whisper keeps word probability as confidence and the segment speaker",
  captionsFromWhisper({
    segments: [{ start: 0, end: 1, text: " hi", speaker: "A", words: [{ word: " hi", start: 0, end: 0.4, probability: 0.9 }] }],
  }),
  [{ text: "hi", startMs: 0, endMs: 400, confidence: 0.9, speaker: "A" }],
);
equal(
  "whisper words keep their own speaker, metadata and spaceBefore",
  captionsFromWhisper({ words: [{ word: "n't", start: 0, end: 0.2, speaker: "B", spaceBefore: false, metadata: { id: 7 } }] }),
  [{ text: "n't", startMs: 0, endMs: 200, speaker: "B", metadata: { id: 7 }, spaceBefore: false }],
);
equal(
  "openai words keep an explicit confidence",
  captionsFromOpenAi({ words: [{ word: "Hey", start: 0, end: 0.5, confidence: 0.5 }] }),
  [{ text: "Hey", startMs: 0, endMs: 500, confidence: 0.5 }],
);
equal(
  "elevenlabs speaker_id is the speaker and logprob gives the confidence",
  captionsFromElevenLabs({ words: [{ text: "Yo", start: 0, end: 0.3, type: "word", speaker_id: "speaker_1", logprob: 0 }] }),
  [{ text: "Yo", startMs: 0, endMs: 300, confidence: 1, speaker: "speaker_1" }],
);
equal(
  "a word split in two gives its fields to both and its spaceBefore to the first",
  captionsFromWhisper({ words: [{ word: "你好", start: 0, end: 0.2, speaker: "A", spaceBefore: true }] }),
  [
    { text: "你", startMs: 0, endMs: 100, speaker: "A", spaceBefore: true },
    { text: "好", startMs: 100, endMs: 200, speaker: "A" },
  ],
);
equal(
  "null metadata, spaceBefore, confidence and speaker are absent",
  captionsFromWhisper({ words: [{ word: "hi", start: 0, end: 0.2, metadata: null, spaceBefore: null, confidence: null, speaker: null }] }),
  [{ text: "hi", startMs: 0, endMs: 200 }],
);
equal(
  "a segment with null words shares its text over its time",
  captionsFromWhisper({ segments: [{ start: 0, end: 1, text: " hi there", words: null }] }),
  [{ text: "hi", startMs: 0, endMs: 286 }, { text: "there", startMs: 286, endMs: 1000 }],
);
throwsWith("a confidence outside 0 to 1 names the word", "captionsFromOpenAi: words[0].confidence must be a number from 0 to 1", () =>
  captionsFromOpenAi({ words: [{ word: "a", start: 0, end: 1, confidence: 2 }] }),
);
const spoken = (text: string, startMs: number, speaker: string) => ({ ...word(text, startMs, startMs + 100), speaker });
equal("a cue breaks where the speaker changes and keeps the speaker", chunkCaptions([spoken("hi", 0, "A"), spoken("there", 100, "A"), spoken("yo", 200, "B")]), [
  { startMs: 0, endMs: 200, text: "hi there", speaker: "A" },
  { startMs: 200, endMs: 300, text: "yo", speaker: "B" },
]);
equal(
  "spaceBefore false glues a word to the one before it",
  chunkCaptions([word("do", 0, 100), { ...word("n't", 100, 200), spaceBefore: false }, { ...word("你", 200, 300), spaceBefore: true }]),
  [{ startMs: 0, endMs: 300, text: "don't 你" }],
);
equal(
  "a word glued by spaceBefore does not count toward maxWords",
  captionPages([word("a", 0, 100), { ...word("b", 100, 200), spaceBefore: false }, word("c", 200, 300), word("d", 300, 400), word("e", 400, 500)], { maxWords: 4 }).length,
  1,
);
equal("srt round trips keep speaker-free cues", serializeSrt([{ startMs: 0, endMs: 1000, text: "x", speaker: "A" }]), "1\n00:00:00,000 --> 00:00:01,000\nx\n");

function Scene() {
  return (
    <AbsoluteFill>
      <Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="captions-io" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
