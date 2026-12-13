export type CaptionMetadata = Record<string, unknown>;

export type CaptionWord = {
  text: string;
  startMs: number;
  endMs: number;
  confidence?: number;
  speaker?: string;
  metadata?: CaptionMetadata;
  spaceBefore?: boolean;
};

export type CaptionCue = { startMs: number; endMs: number; text: string; speaker?: string; metadata?: CaptionMetadata };

type WordFields = Pick<CaptionWord, "confidence" | "speaker" | "metadata" | "spaceBefore">;

export type ChunkCaptionsOptions = { maxChars?: number; maxMs?: number; gapMs?: number };

type Line = { text: string; line: number };

type Block = { lines: Line[] };

type Cue = { start: number; end: number; line: number; lines: string[] };

type Span = { start: number; end: number; text: string };

const TIME = /^(?:(\d+):)?([0-5]\d):([0-5]\d)[.,](\d{1,3})$/;
const INLINE_TIME = /<((?:\d+:)?[0-5]\d:[0-5]\d[.,]\d{1,3})>/;
const TIME_LINE = /^\s*(\S+)\s*-->\s*(\S+)/;
const STYLE_TAG = /\{\\[^}]*\}/g;
const TAG = /<\/?[a-zA-Z0-9][^<>\n]*>/g;
const ENTITY = /&(?:(amp|lt|gt|nbsp|lrm|rlm|quot|apos)|#(\d+)|#x([0-9a-fA-F]+));/g;
const ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  nbsp: " ",
  lrm: "‎",
  rlm: "‏",
  quot: '"',
  apos: "'",
};
const VTT_HEADER = /^WEBVTT([ \t].*)?$/;
const VTT_NOT_CUE = /^(NOTE|STYLE|REGION)([ \t]|$)/;
const DIGITS_ONLY = /^\s*\d+\s*$/;
const CJK = String.raw`\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}々ー`;
const HANGUL = "\\p{Script=Hangul}";
const OPENING = "(\\[{“‘「『（【《〈¿¡";
const CLOSING = ")\\]}”’」』）】》〉!?,.;:。、，．！？；：…‥";
const UNIT = new RegExp(`[${OPENING}]*(?:[${CJK}]|${HANGUL}+)[${CLOSING}]*|[^\\s${CJK}${HANGUL}]+`, "gu");
const JOINED_BEFORE = new RegExp(`(?:[${CJK}][${CLOSING}]*|[${OPENING}])$`, "u");
const JOINED_AFTER = new RegExp(`^(?:[${CLOSING}]|[${OPENING}]*[${CJK}])`, "u");

export function parseSrt(text: string): CaptionWord[] {
  return wordsOfCues(cuesOf(blocksOf(text), "parseSrt"), "parseSrt");
}

export function parseVtt(text: string): CaptionWord[] {
  const [header, ...blocks] = blocksOf(text);
  if (header === undefined || !VTT_HEADER.test(header.lines[0].text)) {
    throw new Error(`parseVtt: line ${header?.lines[0].line ?? 1}: the file must start with WEBVTT on its first line`);
  }
  const cues = blocks.filter((block) => !VTT_NOT_CUE.test(block.lines[0].text));
  return wordsOfCues(cuesOf(cues, "parseVtt"), "parseVtt");
}

export function chunkCaptions(words: CaptionWord[], options: ChunkCaptionsOptions = {}): CaptionCue[] {
  const maxChars = options.maxChars ?? 42;
  const maxMs = options.maxMs ?? 4000;
  const gapMs = options.gapMs ?? 800;
  if (!Number.isInteger(maxChars) || maxChars < 1) {
    throw new Error(`chunkCaptions: maxChars must be a whole number of at least 1; got ${maxChars}`);
  }
  if (!(maxMs > 0)) throw new Error(`chunkCaptions: maxMs must be above 0; got ${maxMs}`);
  if (!(gapMs >= 0)) throw new Error(`chunkCaptions: gapMs must be 0 or more; got ${gapMs}`);
  const cues: CaptionCue[] = [];
  let group: CaptionWord[] = [];
  for (const word of words) {
    if (group.length > 0 && breaksCue(group, word, maxChars, maxMs, gapMs)) {
      cues.push(cueOf(group));
      group = [];
    }
    group.push(word);
  }
  if (group.length > 0) cues.push(cueOf(group));
  return cues;
}

export function serializeSrt(cues: CaptionCue[]): string {
  return cues
    .map((cue, index) => `${index + 1}\n${timingOf(cue, index, "serializeSrt", ",")}\n${cue.text}\n`)
    .join("\n");
}

export function serializeVtt(cues: CaptionCue[]): string {
  const blocks = cues.map((cue, index) => `\n${timingOf(cue, index, "serializeVtt", ".")}\n${cue.text}\n`);
  return `WEBVTT\n` + blocks.join("");
}

export function captionsFromWhisper(json: unknown): CaptionWord[] {
  const root = recordOf(json, "captionsFromWhisper", "the file");
  if (root.segments === undefined) {
    return timedWords(root.words, "captionsFromWhisper", "words", "word");
  }
  return segmentWords(root.segments, "captionsFromWhisper");
}

export function captionsFromOpenAi(json: unknown): CaptionWord[] {
  const root = recordOf(json, "captionsFromOpenAi", "the response");
  if (root.words === undefined) return segmentWords(root.segments, "captionsFromOpenAi");
  return timedWords(root.words, "captionsFromOpenAi", "words", "word");
}

export function captionsFromElevenLabs(json: unknown): CaptionWord[] {
  const root = recordOf(json, "captionsFromElevenLabs", "the response");
  const entries = listOf(root.words, "captionsFromElevenLabs", "words").filter((item) => {
    const type = recordOf(item, "captionsFromElevenLabs", "a word").type;
    return type === undefined || type === "word";
  });
  return timedWords(entries, "captionsFromElevenLabs", "words", "text");
}

function breaksCue(group: CaptionWord[], word: CaptionWord, maxChars: number, maxMs: number, gapMs: number): boolean {
  const last = group[group.length - 1];
  const groupEnd = Math.max(...group.map((item) => item.endMs));
  return (
    (word.speaker !== undefined && last.speaker !== undefined && word.speaker !== last.speaker) ||
    word.startMs < last.startMs ||
    word.startMs - groupEnd > gapMs ||
    word.endMs - group[0].startMs > maxMs ||
    Array.from(textOf([...group, word])).length > maxChars
  );
}

function cueOf(group: CaptionWord[]): CaptionCue {
  const speaker = group[0].speaker;
  return {
    startMs: group[0].startMs,
    endMs: Math.max(...group.map((word) => word.endMs)),
    text: textOf(group),
    ...(speaker !== undefined && group.every((word) => word.speaker === speaker) ? { speaker } : {}),
  };
}

function textOf(words: CaptionWord[]): string {
  return words.reduce((text, word) => (text === "" ? word.text : joinText(text, word)), "");
}

function joinText(before: string, word: CaptionWord): string {
  const glued = word.spaceBefore === undefined ? JOINED_BEFORE.test(before) && JOINED_AFTER.test(word.text) : !word.spaceBefore;
  return glued ? before + word.text : `${before} ${word.text}`;
}

function timingOf(cue: CaptionCue, index: number, format: string, separator: string): string {
  if (typeof cue.text !== "string") {
    throw new Error(`${format}: cue ${index + 1} needs text as a string; got ${describe(cue.text)}`);
  }
  if (!Number.isFinite(cue.startMs) || !Number.isFinite(cue.endMs) || cue.startMs < 0) {
    throw new Error(`${format}: cue ${index + 1} needs finite start and end times of 0 or more; got ${cue.startMs} and ${cue.endMs}`);
  }
  const startMs = Math.round(cue.startMs);
  const endMs = Math.round(cue.endMs);
  if (endMs <= startMs) {
    throw new Error(`${format}: cue ${index + 1} ends at ${endMs} ms, which is not after its start at ${startMs} ms`);
  }
  if (cue.text.trim() === "" || /\n\s*\n/.test(cue.text)) {
    throw new Error(`${format}: cue ${index + 1} needs text on one block, without a blank line; got ${JSON.stringify(cue.text)}`);
  }
  if (cue.text.includes("-->")) {
    throw new Error(`${format}: cue ${index + 1} text must not contain "-->", which ends a time line`);
  }
  return `${stampOf(startMs, separator)} --> ${stampOf(endMs, separator)}`;
}

function stampOf(ms: number, separator: string): string {
  const total = Math.round(ms);
  const hours = Math.floor(total / 3600000);
  const minutes = Math.floor((total % 3600000) / 60000);
  const seconds = Math.floor((total % 60000) / 1000);
  const millis = total % 1000;
  return `${pad(hours, 2)}:${pad(minutes, 2)}:${pad(seconds, 2)}${separator}${pad(millis, 3)}`;
}

function pad(value: number, width: number): string {
  return String(value).padStart(width, "0");
}

function segmentWords(value: unknown, format: string): CaptionWord[] {
  return listOf(value, format, "segments").flatMap((item, index) => {
    const segment = recordOf(item, format, `segments[${index}]`);
    const path = `segments[${index}]`;
    const fields = fieldsOf(segment, format, path, {});
    if (segment.words !== undefined && segment.words !== null) return timedWords(segment.words, format, `${path}.words`, "word", { speaker: fields.speaker });
    const startMs = millisOf(segment, "start", format, path);
    const endMs = Math.max(startMs, millisOf(segment, "end", format, path));
    return sharedWords(stringOf(segment, "text", format, path), startMs, endMs, fields);
  });
}

function timedWords(value: unknown, format: string, path: string, textKey: string, inherited: WordFields = {}): CaptionWord[] {
  return listOf(value, format, path).flatMap((item, index) => {
    const where = `${path}[${index}]`;
    const entry = recordOf(item, format, where);
    const startMs = millisOf(entry, "start", format, where);
    const endMs = Math.max(startMs, millisOf(entry, "end", format, where));
    return sharedWords(stringOf(entry, textKey, format, where), startMs, endMs, fieldsOf(entry, format, where, inherited));
  });
}

function fieldsOf(entry: Record<string, unknown>, format: string, where: string, inherited: WordFields): WordFields {
  const fields: WordFields = {};
  const logprob = entry.logprob;
  const confidence = entry.confidence ?? entry.probability ?? (typeof logprob === "number" ? Math.exp(logprob) : undefined);
  if (confidence !== undefined) {
    if (typeof confidence !== "number" || !(confidence >= 0 && confidence <= 1)) {
      throw new Error(`${format}: ${where}.confidence must be a number from 0 to 1; got ${describe(confidence)}`);
    }
    fields.confidence = confidence;
  }
  const speaker = entry.speaker ?? entry.speaker_id ?? inherited.speaker;
  if (speaker !== undefined) {
    if (typeof speaker !== "string") throw new Error(`${format}: ${where}.speaker must be a string; got ${describe(speaker)}`);
    fields.speaker = speaker;
  }
  if (entry.metadata !== undefined && entry.metadata !== null) fields.metadata = recordOf(entry.metadata, format, `${where}.metadata`);
  if (entry.spaceBefore !== undefined && entry.spaceBefore !== null) {
    if (typeof entry.spaceBefore !== "boolean") {
      throw new Error(`${format}: ${where}.spaceBefore must be true or false; got ${describe(entry.spaceBefore)}`);
    }
    fields.spaceBefore = entry.spaceBefore;
  }
  return fields;
}

function sharedWords(text: string, startMs: number, endMs: number, fields: WordFields = {}): CaptionWord[] {
  const tokens = Array.from(text.matchAll(UNIT), (match) => match[0]);
  const { spaceBefore, ...shared } = fields;
  return shareTime(tokens, startMs, endMs).map((word, index) =>
    index === 0 && spaceBefore !== undefined ? { ...word, ...shared, spaceBefore } : { ...word, ...shared },
  );
}

function shareTime(tokens: string[], startMs: number, endMs: number): CaptionWord[] {
  const lengths = tokens.map((token) => Array.from(token).length);
  const total = lengths.reduce((sum, count) => sum + count, 0);
  let used = 0;
  return tokens.map((text, index) => {
    const from = Math.round(startMs + ((endMs - startMs) * used) / total);
    used += lengths[index];
    const to = Math.round(startMs + ((endMs - startMs) * used) / total);
    return { text, startMs: from, endMs: to };
  });
}

function recordOf(value: unknown, format: string, what: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${format}: ${what} must be a JSON object; got ${describe(value)}`);
  }
  return value as Record<string, unknown>;
}

function listOf(value: unknown, format: string, path: string): unknown[] {
  if (!Array.isArray(value)) throw new Error(`${format}: ${path} must be a JSON array; got ${describe(value)}`);
  return value;
}

function stringOf(entry: Record<string, unknown>, key: string, format: string, path: string): string {
  const value = entry[key];
  if (typeof value !== "string") throw new Error(`${format}: ${path}.${key} must be a string; got ${describe(value)}`);
  return value;
}

function millisOf(entry: Record<string, unknown>, key: string, format: string, path: string): number {
  const value = entry[key];
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) {
    throw new Error(`${format}: ${path}.${key} must be a number of seconds, 0 or more; got ${describe(value)}`);
  }
  return Math.round(value * 1000);
}

function describe(value: unknown): string {
  return value === undefined ? "nothing" : JSON.stringify(value);
}

function blocksOf(text: string): Block[] {
  const blocks: Block[] = [];
  let inBlock = false;
  text
    .replace(/^﻿/, "")
    .split(/\r\n|\r|\n/)
    .forEach((content, index) => {
      if (content.trim() === "") {
        inBlock = false;
        return;
      }
      if (!inBlock) blocks.push({ lines: [] });
      inBlock = true;
      blocks[blocks.length - 1].lines.push({ text: content, line: index + 1 });
    });
  return blocks;
}

function cuesOf(blocks: Block[], format: string): Cue[] {
  const cues: Cue[] = [];
  for (const block of blocks.flatMap(splitCues)) {
    const timing = block.lines.findIndex((line) => line.text.includes("-->"));
    if (timing < 0) {
      const previous = cues[cues.length - 1];
      if (previous === undefined) {
        throw new Error(`${format}: line ${block.lines[0].line}: this block has no "start --> end" time line`);
      }
      if (!block.lines.every((line) => DIGITS_ONLY.test(line.text))) {
        previous.lines.push(...block.lines.map((line) => line.text));
      }
      continue;
    }
    const { text, line } = block.lines[timing];
    const match = TIME_LINE.exec(text);
    if (match === null) {
      throw new Error(
        `${format}: line ${line}: "${text.trim()}" is not a time line; write "start --> end", such as 00:00:01,000 --> 00:00:02,000`,
      );
    }
    const start = timeMs(match[1], line, format);
    const parsedEnd = timeMs(match[2], line, format);
    cues.push({
      start,
      end: parsedEnd > start ? parsedEnd : start + 1,
      line,
      lines: block.lines.slice(timing + 1).map((content) => content.text),
    });
  }
  return cues;
}

function isTimeLine(text: string): boolean {
  const match = TIME_LINE.exec(text);
  return match !== null && TIME.test(match[1]) && TIME.test(match[2]);
}

function splitCues(block: Block): Block[] {
  const { lines } = block;
  const starts: number[] = [];
  lines.forEach((line, index) => {
    if (!isTimeLine(line.text)) return;
    const numbered = index > 0 && DIGITS_ONLY.test(lines[index - 1].text);
    starts.push(numbered ? index - 1 : index);
  });
  if (starts.length < 2) return [block];
  return starts.map((start, index) => ({ lines: lines.slice(index === 0 ? 0 : start, starts[index + 1]) }));
}

function wordsOfCues(cues: Cue[], format: string): CaptionWord[] {
  return sortedCues(cues).flatMap((cue) => cueWords(cue.lines.join("\n"), cue.start, cue.end, cue.line, format));
}

function sortedCues(cues: Cue[]): Cue[] {
  return cues.sort((a, b) => a.start - b.start);
}

function timeMs(token: string, line: number, format: string): number {
  const match = TIME.exec(token);
  if (match === null) {
    throw new Error(`${format}: line ${line}: "${token}" is not a time; write it as HH:MM:SS,mmm or MM:SS.mmm`);
  }
  const [, hours = "0", minutes, seconds, fraction] = match;
  return ((Number(hours) * 60 + Number(minutes)) * 60 + Number(seconds)) * 1000 + Number(fraction.padEnd(3, "0"));
}

function cueWords(raw: string, start: number, end: number, line: number, format: string): CaptionWord[] {
  const parts = raw.split(INLINE_TIME);
  const spans: Span[] = [];
  let from = start;
  for (let index = 0; index < parts.length; index += 2) {
    const to =
      index + 2 < parts.length ? Math.min(end, Math.max(from, timeMs(parts[index + 1], line, format))) : end;
    spans.push({ start: from, end: to, text: plainText(parts[index]) });
    from = to;
  }
  const offsets: number[] = [];
  let length = 0;
  for (const span of spans) {
    offsets.push(length);
    length += span.text.length;
  }
  const groups: string[][] = spans.map(() => []);
  let owner = 0;
  for (const match of spans.map((span) => span.text).join("").matchAll(UNIT)) {
    while (owner + 1 < spans.length && offsets[owner + 1] <= (match.index ?? 0)) owner++;
    groups[owner].push(match[0]);
  }
  return groups.flatMap((group, index) => shareTime(group, spans[index].start, spans[index].end));
}

function plainText(raw: string): string {
  return raw.replace(STYLE_TAG, "").replace(TAG, "").replace(ENTITY, entityText);
}

function entityText(match: string, name?: string, decimal?: string, hex?: string): string {
  if (name !== undefined) return ENTITIES[name];
  const code = decimal !== undefined ? Number.parseInt(decimal, 10) : Number.parseInt(hex ?? "", 16);
  return code <= 0x10ffff ? String.fromCodePoint(code) : match;
}
