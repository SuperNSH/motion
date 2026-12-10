import { Text, View, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext } from "./host";

export type CaptionWord = { text: string; startMs: number; endMs: number };

export type CaptionPage = { startMs: number; endMs: number; words: CaptionWord[] };

export type CaptionsProps = {
  words: CaptionWord[];
  maxWords?: number;
  maxGapMs?: number;
  offsetMs?: number;
  style?: ViewStyle;
  wordStyle?: ViewStyle;
  activeStyle?: ViewStyle;
};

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
  nbsp: "\u00a0",
  lrm: "\u200e",
  rlm: "\u200f",
  quot: '"',
  apos: "'",
};
const VTT_HEADER = /^WEBVTT([ \t].*)?$/;
const VTT_NOT_CUE = /^(NOTE|STYLE|REGION)([ \t]|$)/;
const DIGITS_ONLY = /^\s*\d+\s*$/;
const SENTENCE_END = /[.!?…。！？]["'”’)\]]*$/;
const RIGHT_TO_LEFT = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufefc]/;
const DIGIT = /[0-9\u0660-\u0669\u06f0-\u06f9]/;
const LETTER = /\p{L}/u;

const ACTIVE_STYLE: ViewStyle = { color: "#facc15" };

const ROW: ViewStyle = {
  width: "100%",
  flexDirection: "row",
  flexWrap: "wrap",
  justifyContent: "center",
  alignItems: "center",
};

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

export function captionPages(
  words: CaptionWord[],
  options: { maxWords?: number; maxGapMs?: number } = {},
): CaptionPage[] {
  const maxWords = options.maxWords ?? 4;
  const maxGapMs = options.maxGapMs ?? 600;
  if (!Number.isInteger(maxWords) || maxWords < 1) {
    throw new Error(`captionPages: maxWords must be a whole number of at least 1; got ${maxWords}`);
  }
  if (!(maxGapMs >= 0)) throw new Error(`captionPages: maxGapMs must be 0 or more; got ${maxGapMs}`);
  const sorted = sortedByStart([...words]);
  const pages: CaptionPage[] = [];
  let current: CaptionWord[] = [];
  let end = -Infinity;
  sorted.forEach((word, index) => {
    current.push(word);
    end = Math.max(end, word.endMs);
    const next = sorted[index + 1];
    const ends =
      next === undefined ||
      current.length >= maxWords ||
      SENTENCE_END.test(word.text) ||
      next.startMs - end > maxGapMs;
    if (ends) {
      pages.push({ startMs: current[0].startMs, endMs: end, words: current });
      current = [];
      end = -Infinity;
    }
  });
  for (let index = 0; index + 1 < pages.length; index++) {
    const page = pages[index];
    if (pages[index + 1].startMs - page.endMs <= maxGapMs) page.endMs = pages[index + 1].startMs;
  }
  return pages;
}

export function captionPageAt(pages: CaptionPage[], ms: number): number {
  const index = lastStartedAt(pages, ms);
  return index >= 0 && ms < pages[index].endMs ? index : -1;
}

export function captionWordAt(words: CaptionWord[], ms: number): number {
  return lastStartedAt(words, ms);
}

export function startsRightToLeft(words: CaptionWord[]): boolean {
  for (const word of words) {
    for (const character of word.text) {
      if (DIGIT.test(character)) continue;
      if (RIGHT_TO_LEFT.test(character)) return true;
      if (LETTER.test(character)) return false;
    }
  }
  return false;
}

export function Captions(props: CaptionsProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const pages = captionPages(props.words, { maxWords: props.maxWords, maxGapMs: props.maxGapMs });
  const offset = props.offsetMs ?? 0;
  const clockMs = () => (parent.frame() * 1000) / config.fps - offset;
  const shown = (): CaptionPage | undefined => {
    const index = captionPageAt(pages, clockMs());
    return index < 0 ? undefined : pages[index];
  };
  const active = (): number => {
    const page = shown();
    return page === undefined ? -1 : captionWordAt(page.words, clockMs());
  };
  const rightToLeft = (): boolean => {
    const page = shown();
    return page !== undefined && startsRightToLeft(page.words);
  };
  const scale = Math.min(config.width, config.height);
  const scaled = (points: number) => Math.round((scale * points) / 1080);
  const wordStyle: ViewStyle = {
    color: "#ffffff",
    fontSize: scaled(64),
    fontWeight: "bold",
    maxWidth: "100%",
    textShadow: "0 4px 12px rgba(0, 0, 0, 0.85)",
    ...props.wordStyle,
  };
  const activeWordStyle: ViewStyle = { ...wordStyle, ...ACTIVE_STYLE, ...props.activeStyle };
  const row: ViewStyle = { ...ROW, columnGap: scaled(20), rowGap: scaled(8) };
  const leftToRightRow: ViewStyle = { ...row, direction: "ltr" };
  const rightToLeftRow: ViewStyle = { ...row, direction: "rtl" };
  const pageStyle: ViewStyle = {
    position: "absolute",
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
    justifyContent: "flex-end",
    alignItems: "center",
    paddingLeft: scaled(60),
    paddingRight: scaled(60),
    paddingBottom: scaled(90),
    ...props.style,
  };
  return (
    <View style={pageStyle}>
      <View style={rightToLeft() ? rightToLeftRow : leftToRightRow}>
        <Each of={shown()?.words ?? []} key="index">
          {(word, index) => <Text style={index() === active() ? activeWordStyle : wordStyle}>{word().text}</Text>}
        </Each>
      </View>
    </View>
  );
}

function blocksOf(text: string): Block[] {
  const blocks: Block[] = [];
  let inBlock = false;
  text
    .replace(/^\ufeff/, "")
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
  for (const match of spans.map((span) => span.text).join("").matchAll(/\S+/g)) {
    while (owner + 1 < spans.length && offsets[owner + 1] <= (match.index ?? 0)) owner++;
    groups[owner].push(match[0]);
  }
  const words: CaptionWord[] = [];
  groups.forEach((group, index) => {
    const span = spans[index];
    const lengths = group.map((word) => Array.from(word).length);
    const total = lengths.reduce((sum, count) => sum + count, 0);
    let used = 0;
    group.forEach((word, at) => {
      const startMs = Math.round(span.start + ((span.end - span.start) * used) / total);
      used += lengths[at];
      const endMs = Math.round(span.start + ((span.end - span.start) * used) / total);
      words.push({ text: word, startMs, endMs });
    });
  });
  return words;
}

function plainText(raw: string): string {
  return raw.replace(STYLE_TAG, "").replace(TAG, "").replace(ENTITY, entityText);
}

function entityText(match: string, name?: string, decimal?: string, hex?: string): string {
  if (name !== undefined) return ENTITIES[name];
  const code = decimal !== undefined ? Number.parseInt(decimal, 10) : Number.parseInt(hex ?? "", 16);
  return code <= 0x10ffff ? String.fromCodePoint(code) : match;
}

function sortedByStart(words: CaptionWord[]): CaptionWord[] {
  return words.sort((a, b) => a.startMs - b.startMs);
}

function lastStartedAt(items: { startMs: number }[], ms: number): number {
  let low = 0;
  let high = items.length - 1;
  let found = -1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (items[middle].startMs <= ms) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found;
}
