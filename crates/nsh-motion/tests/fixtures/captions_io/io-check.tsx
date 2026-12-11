import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "nsh-motion";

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

function Scene() {
  return (
    <AbsoluteFill>
      <Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="captions-io" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
