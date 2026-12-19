import { computed, Text, View, type JSX } from "nsh";
import { parseColor } from "./color-parse";
import { ConfigContext, FrameContext, isAudioPass } from "./host";
import { useKit } from "./kit";
import { styleOf, type StyleProp } from "./style";
import { ambientStyle, contrastRatio, readableInk, useTheme, type StylePreset } from "./styles";

export type CodeTheme = "dark" | "light" | "dracula" | "nord" | "github" | "monokai";

export type CodeThemeName = CodeTheme | "auto";

export type CodeTokenKind =
  | "plain"
  | "keyword"
  | "string"
  | "comment"
  | "number"
  | "type"
  | "function"
  | "constant"
  | "punctuation";

export type CodeToken = { text: string; kind: CodeTokenKind };

export type CodeLine = CodeToken[];

export type CodePalette = {
  background: string;
  foreground: string;
  gutter: string;
  activeLine: string;
  addedLine: string;
  removedLine: string;
  chrome: string;
  chromeText: string;
} & Record<CodeTokenKind, string>;

export const codeThemes: Record<CodeTheme, CodePalette> = {
  dark: {
    background: "#111827", foreground: "#e5e7eb", gutter: "#4b5563", activeLine: "#1e293b",
    addedLine: "#14372a", removedLine: "#3b1620", chrome: "#1f2937", chromeText: "#9ca3af",
    plain: "#e5e7eb", keyword: "#c084fc", string: "#86efac", comment: "#6b7280", number: "#fdba74",
    type: "#7dd3fc", function: "#93c5fd", constant: "#fca5a5", punctuation: "#9ca3af",
  },
  light: {
    background: "#fbfbfd", foreground: "#1e1b2e", gutter: "#a3a3b8", activeLine: "#ebe9f7",
    addedLine: "#dcf5e3", removedLine: "#fde2e2", chrome: "#ececf1", chromeText: "#6b6b7b",
    plain: "#1e1b2e", keyword: "#7c3aed", string: "#15803d", comment: "#9ca3af", number: "#c2410c",
    type: "#0369a1", function: "#1d4ed8", constant: "#be123c", punctuation: "#6b7280",
  },
  dracula: {
    background: "#282a36", foreground: "#f8f8f2", gutter: "#6272a4", activeLine: "#34374a",
    addedLine: "#20402f", removedLine: "#4a2430", chrome: "#21222c", chromeText: "#6272a4",
    plain: "#f8f8f2", keyword: "#ff79c6", string: "#f1fa8c", comment: "#6272a4", number: "#bd93f9",
    type: "#8be9fd", function: "#50fa7b", constant: "#bd93f9", punctuation: "#c0c4d6",
  },
  nord: {
    background: "#2e3440", foreground: "#d8dee9", gutter: "#4c566a", activeLine: "#3b4252",
    addedLine: "#2f4a3e", removedLine: "#4c3038", chrome: "#3b4252", chromeText: "#d8dee9",
    plain: "#d8dee9", keyword: "#81a1c1", string: "#a3be8c", comment: "#616e88", number: "#b48ead",
    type: "#8fbcbb", function: "#88c0d0", constant: "#d08770", punctuation: "#eceff4",
  },
  github: {
    background: "#ffffff", foreground: "#24292f", gutter: "#8c959f", activeLine: "#f6f8fa",
    addedLine: "#e6ffec", removedLine: "#ffebe9", chrome: "#f6f8fa", chromeText: "#57606a",
    plain: "#24292f", keyword: "#cf222e", string: "#0a3069", comment: "#6e7781", number: "#0550ae",
    type: "#953800", function: "#8250df", constant: "#0550ae", punctuation: "#24292f",
  },
  monokai: {
    background: "#272822", foreground: "#f8f8f2", gutter: "#90908a", activeLine: "#3e3d32",
    addedLine: "#2b3d1f", removedLine: "#4a1f2a", chrome: "#1e1f1c", chromeText: "#90908a",
    plain: "#f8f8f2", keyword: "#f92672", string: "#e6db74", comment: "#75715e", number: "#ae81ff",
    type: "#66d9ef", function: "#a6e22e", constant: "#ae81ff", punctuation: "#f8f8f2",
  },
};

const DEFAULT_CELL_EM = 0.6;

const DEFAULT_FONT_FAMILY = "monospace";

const BUNDLED_MONOSPACE = ["monospace", "ui-monospace", "jetbrains mono"];

const WIDE_RANGES: readonly (readonly [number, number])[] = [
  [0x1100, 0x115f], [0x231a, 0x231b], [0x23e9, 0x23ec], [0x23f0, 0x23f0], [0x23f3, 0x23f3], [0x25fd, 0x25fe],
  [0x2614, 0x2615], [0x2648, 0x2653], [0x267f, 0x267f], [0x2693, 0x2693], [0x26a1, 0x26a1], [0x26aa, 0x26ab],
  [0x26bd, 0x26be], [0x26c4, 0x26c5], [0x26ce, 0x26ce], [0x26d4, 0x26d4], [0x26ea, 0x26ea], [0x26f2, 0x26f3],
  [0x26f5, 0x26f5], [0x26fa, 0x26fa], [0x26fd, 0x26fd], [0x2705, 0x2705], [0x270a, 0x270b], [0x2728, 0x2728],
  [0x274c, 0x274c], [0x274e, 0x274e], [0x2753, 0x2755], [0x2757, 0x2757], [0x2795, 0x2797], [0x27b0, 0x27b0],
  [0x27bf, 0x27bf], [0x2b1b, 0x2b1c], [0x2b50, 0x2b50], [0x2b55, 0x2b55], [0x2e80, 0x303e], [0x3041, 0x33ff],
  [0x3400, 0x4dbf], [0x4e00, 0x9fff], [0xa000, 0xa4cf], [0xac00, 0xd7a3], [0xf900, 0xfaff], [0xfe10, 0xfe19],
  [0xfe30, 0xfe6f], [0xff00, 0xff60], [0xffe0, 0xffe6], [0x1f300, 0x1f64f], [0x1f680, 0x1f6ff],
  [0x1f7e0, 0x1f7eb], [0x1f90c, 0x1f9ff], [0x1fa70, 0x1faff], [0x20000, 0x3fffd],
];

const TOKEN_KINDS: readonly CodeTokenKind[] = [
  "plain", "keyword", "string", "comment", "number", "type", "function", "constant", "punctuation",
];

const TAB_WIDTH = 4;

const OUTPUT_LEAD_SECONDS = 0.25;

const CURSOR_WIDTH_EM = 0.09;

const MORPH_ALIGN_LIMIT = 4_000_000;

const MORPH_RISE = 0.6;

const DIMMED_ALPHA = 0.32;

type WireToken = [string, string];

type CodeTokenization = { lines: WireToken[][] };

type CodeStyle = {
  theme?: CodeThemeName;
  fontSize?: number;
  charWidth?: number;
  lineHeight?: number;
  fontFamily?: string;
};

type Layout = {
  palette: CodePalette;
  fontSize: number;
  lineHeight: number;
  pad: number;
  fontFamily: string;
  unit: number;
  runs: boolean;
};

type Word = { text: string; kind: CodeTokenKind; line: number; column: number };

function isCodeTheme(value: unknown): value is CodeTheme {
  return typeof value === "string" && Object.keys(codeThemes).includes(value);
}

function isTokenKind(value: string): value is CodeTokenKind {
  return (TOKEN_KINDS as readonly string[]).includes(value);
}

function positive(name: string, prop: string, value: number): number {
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`${name}: ${prop} must be a positive number, not ${value}`);
  }
  return value;
}

function describe(value: unknown): string {
  if (value === null || value === undefined) return String(value);
  if (typeof value === "string") return JSON.stringify(value);
  if (Array.isArray(value)) return "an array";
  if (typeof value === "function") return "a function";
  if (typeof value === "object") return "an object";
  return String(value);
}

function textOf(name: string, prop: string, value: unknown): string {
  if (typeof value !== "string") throw new Error(`${name}: ${prop} must be a string, not ${describe(value)}`);
  return value;
}

function textList(name: string, prop: string, value: unknown): string[] {
  if (!Array.isArray(value)) throw new Error(`${name}: ${prop} must be an array of strings, not ${describe(value)}`);
  return value.map((item: unknown, index) => textOf(name, `${prop}[${index}]`, item));
}

function langOf(name: string, lang: unknown): string {
  return lang === undefined ? "plain" : textOf(name, "lang", lang);
}

function entriesOf(lines: unknown): TerminalEntry[] {
  if (!Array.isArray(lines)) {
    throw new Error(`Terminal: lines must be an array of { command, output? }, not ${describe(lines)}`);
  }
  return lines.map((entry: unknown, index): TerminalEntry => {
    if (typeof entry !== "object" || entry === null || !("command" in entry)) {
      throw new Error(`Terminal: lines[${index}] must be { command, output? }, not ${describe(entry)}`);
    }
    const command = expandTabs(textOf("Terminal", `lines[${index}].command`, entry.command));
    if (!("output" in entry) || entry.output === undefined) return { command };
    const output = textList("Terminal", `lines[${index}].output`, entry.output).map(expandTabs);
    return { command, output };
  });
}

function columnOf(character: string): number {
  const code = character.codePointAt(0) ?? 0;
  if (code < WIDE_RANGES[0][0]) return 1;
  return WIDE_RANGES.some(([first, last]) => code >= first && code <= last) ? 2 : 1;
}

function columnsOf(text: string): number {
  let columns = 0;
  for (const character of text) columns += columnOf(character);
  return columns;
}

function isDarkSurface(hex: string): boolean {
  return contrastRatio("#ffffff", hex) > contrastRatio("#000000", hex);
}

function autoPaletteOf(style: StylePreset): CodePalette {
  const dark = isDarkSurface(style.palette.surface);
  const base = dark ? codeThemes.dark : codeThemes.github;
  const chrome = dark ? style.palette.groundAlt : style.palette.ink;
  const chromeText = readableInk(chrome, style);
  const gutter =
    contrastRatio(style.palette.inkMuted, style.palette.surface) >= 4.5
      ? style.palette.inkMuted
      : readableInk(style.palette.surface, style);
  const comment = contrastRatio(base.comment, style.palette.surface) >= 4.5 ? base.comment : gutter;
  return {
    ...base,
    background: style.palette.surface,
    gutter,
    comment,
    chrome,
    chromeText,
    activeLine: withAlpha(style.palette.accent, dark ? 0.16 : 0.11),
  };
}

function paletteOf(name: string, theme: unknown): CodePalette {
  const chosen = theme ?? "dark";
  if (chosen === "auto") return autoPaletteOf(useTheme());
  if (!isCodeTheme(chosen)) {
    throw new Error(`${name}: theme must be one of ${Object.keys(codeThemes).join(", ")} or auto, not ${String(chosen)}`);
  }
  return codeThemes[chosen];
}

function isBundledMonospace(family: string): boolean {
  return BUNDLED_MONOSPACE.includes(family.trim().replace(/^["']|["']$/g, "").toLowerCase());
}

function layoutOf(name: string, style: CodeStyle): Layout {
  const palette = paletteOf(name, style.theme);
  const fontSize = positive(name, "fontSize", style.fontSize ?? 26);
  const lineFactor = positive(name, "lineHeight", style.lineHeight ?? 1.5);
  const cell = positive(name, "charWidth", style.charWidth ?? DEFAULT_CELL_EM);
  const styleMono = style.theme === "auto" ? useTheme().typography.monoFamily : DEFAULT_FONT_FAMILY;
  const fontFamily = style.fontFamily ?? (isBundledMonospace(styleMono) ? styleMono : DEFAULT_FONT_FAMILY);
  return {
    palette,
    fontSize,
    lineHeight: fontSize * lineFactor,
    pad: fontSize,
    fontFamily,
    unit: cell * fontSize,
    runs: cell === DEFAULT_CELL_EM && isBundledMonospace(fontFamily),
  };
}

function fitsGrid(character: string): boolean {
  const code = character.codePointAt(0) ?? 0;
  return (code > 0x20 && code < 0x7f) || (code > 0xa0 && code < 0x250);
}

function expandTabs(line: string): string {
  let out = "";
  let column = 0;
  for (const character of line) {
    if (character === "\t") {
      const width = TAB_WIDTH - (column % TAB_WIDTH);
      out += " ".repeat(width);
      column += width;
    } else {
      out += character;
      column += columnOf(character);
    }
  }
  return out;
}

function sourceLines(source: string): string[] {
  const lines = source.split("\n").map((line) => expandTabs(line.endsWith("\r") ? line.slice(0, -1) : line));
  if (lines.length > 0 && lines[lines.length - 1] === "") lines.pop();
  return lines;
}

function plainWire(source: string): WireToken[][] {
  return sourceLines(source).map((line): WireToken[] => (line === "" ? [] : [[line, "plain"]]));
}

function decodeLines(wire: WireToken[][]): CodeLine[] {
  return wire.map((line) =>
    line.map(([text, kind]) => {
      if (!isTokenKind(kind)) throw new Error(`code-tokenize returned the kind ${kind}, which no token kind names`);
      return { text, kind };
    }),
  );
}

const decoded = new WeakMap<CodeTokenization, CodeLine[]>();

function codeTokens(source: string, lang: string): CodeLine[] {
  const wire = useKit<CodeTokenization | null>("code-tokenize", { source, lang }, null)();
  if (wire === null) return decodeLines(plainWire(source));
  let lines = decoded.get(wire);
  if (lines === undefined) {
    lines = decodeLines(wire.lines);
    decoded.set(wire, lines);
  }
  return lines;
}

export function useCodeTokens(source: string, lang: string): () => CodeLine[] {
  return () => codeTokens(source, lang);
}

function lineText(line: CodeLine): string {
  return line.map((token) => token.text).join("");
}

function codePointsOf(line: CodeLine): number {
  return line.reduce((total, token) => total + Array.from(token.text).length, 0);
}

function charCount(lines: CodeLine[]): number {
  return lines.reduce((total, line) => total + codePointsOf(line), 0) + Math.max(0, lines.length - 1);
}

function cursorLine(lines: CodeLine[], typed: number): number {
  let start = 0;
  for (let index = 0; index < lines.length; index++) {
    const end = start + codePointsOf(lines[index]);
    if (typed <= end || index === lines.length - 1) return index;
    start = end + 1;
  }
  return 0;
}

function clipLines(lines: CodeLine[], typed: number): CodeLine[] {
  let remaining = typed;
  return lines.map((line) => {
    const clipped: CodeLine = [];
    for (const token of line) {
      if (remaining <= 0) break;
      const characters = Array.from(token.text);
      const kept = characters.slice(0, remaining).join("");
      if (kept.length > 0) clipped.push({ text: kept, kind: token.kind });
      remaining -= Math.min(remaining, characters.length);
    }
    remaining -= 1;
    return clipped;
  });
}

export function parseCodeHighlight(spec: string | undefined, lineCount: number): Set<number> {
  const selected = new Set<number>();
  if (spec === undefined || spec.trim() === "") return selected;
  for (const part of spec.split(",")) {
    const match = /^\s*(\d+)(?:\s*-\s*(\d+))?\s*$/.exec(part);
    if (match === null) throw new Error(`Code: highlight "${spec}" is not a list of lines such as "3" or "3-5"`);
    const first = Number(match[1]);
    const last = match[2] === undefined ? first : Number(match[2]);
    if (first < 1 || last < first || last > lineCount) {
      throw new Error(`Code: highlight "${spec}" must name lines within 1..${lineCount}, first to last`);
    }
    for (let line = first; line <= last; line++) selected.add(line);
  }
  return selected;
}

function wordsOf(lines: CodeLine[]): Word[] {
  const words: Word[] = [];
  lines.forEach((line, index) => {
    let column = 0;
    for (const token of line) {
      let word: Word | null = null;
      for (const character of token.text) {
        if (character.trim() === "") {
          word = null;
        } else {
          if (word === null) {
            word = { text: "", kind: token.kind, line: index, column };
            words.push(word);
          }
          word.text += character;
        }
        column += columnOf(character);
      }
    }
  });
  return words;
}

function hexByte(value: number): string {
  return Math.round(Math.min(255, Math.max(0, value))).toString(16).padStart(2, "0");
}

function withAlpha(color: string, alpha: number): string {
  const [red, green, blue, base] = parseColor(color, "Code");
  return `#${hexByte(red)}${hexByte(green)}${hexByte(blue)}${hexByte(base * Math.min(1, Math.max(0, alpha)) * 255)}`;
}

function token(layout: Layout, left: number, top: number, text: string, color: string, alpha: number): JSX.Element {
  const fill = alpha < 1 ? withAlpha(color, alpha) : color;
  return (
    <Text
      style={{
        position: "absolute",
        left,
        top,
        width: columnsOf(text) * layout.unit + layout.fontSize,
        height: layout.lineHeight,
        lineHeight: layout.lineHeight,
        fontSize: layout.fontSize,
        fontFamily: layout.fontFamily,
        color: fill,
      }}
    >
      {text}
    </Text>
  );
}

function glyphNodes(layout: Layout, text: string, left: number, top: number, color: string, alpha = 1): JSX.Element[] {
  const nodes: JSX.Element[] = [];
  let column = 0;
  let run = "";
  let runColumn = 0;
  const flush = (): void => {
    if (run !== "") nodes.push(token(layout, left + runColumn * layout.unit, top, run, color, alpha));
    run = "";
  };
  for (const character of text) {
    const slot = columnOf(character);
    if (character.trim() === "") {
      flush();
    } else if (layout.runs && fitsGrid(character)) {
      if (run === "") runColumn = column;
      run += character;
    } else {
      flush();
      nodes.push(token(layout, left + column * layout.unit, top, character, color, alpha));
    }
    column += slot;
  }
  flush();
  return nodes;
}

type PanelProps = {
  layout: Layout;
  width: number;
  height: number;
  children: JSX.Element | JSX.Element[] | (() => JSX.Element[]);
};

function Panel(props: PanelProps): JSX.Element {
  const { layout } = props;
  return (
    <View
      style={{
        width: props.width,
        height: props.height,
        backgroundColor: layout.palette.background,
        borderRadius: layout.fontSize * 0.6,
        overflow: "hidden",
      }}
    >
      {props.children}
    </View>
  );
}

function Caret(layout: Layout, left: number, top: number): JSX.Element {
  return (
    <View
      style={{
        position: "absolute",
        left,
        top: top + layout.lineHeight * 0.18,
        width: Math.max(2, layout.fontSize * CURSOR_WIDTH_EM),
        height: layout.lineHeight * 0.64,
        backgroundColor: layout.palette.foreground,
      }}
    />
  );
}

type ListingProps = {
  layout: Layout;
  lines: CodeLine[];
  size: CodeLine[];
  lineNumbers: boolean;
  highlight: Set<number>;
  activeLine?: () => number | undefined;
  activeLineSpan?: () => number | undefined;
  accentColor?: () => string | undefined;
  focus: boolean;
  diff: boolean;
  cursor?: number;
};

function ActiveBand(props: {
  layout: Layout;
  width: number;
  activeLine: () => number | undefined;
  activeLineSpan: () => number | undefined;
  accentColor: () => string | undefined;
}): JSX.Element {
  const { layout, width } = props;
  const { palette, lineHeight, pad } = layout;
  const style = ambientStyle();
  const dark = isDarkSurface(palette.background);
  const band = computed(() => {
    const line = props.activeLine();
    if (line === undefined) return null;
    if (!Number.isFinite(line) || line < 1) {
      throw new Error(`Code: activeLine must be a finite number >= 1, not ${line}`);
    }
    const span = props.activeLineSpan() ?? 1;
    if (!Number.isFinite(span) || span <= 0) {
      throw new Error(`Code: activeLineSpan must be a positive number, not ${span}`);
    }
    const accent = props.accentColor() ?? style?.palette.accent ?? palette.keyword;
    return {
      top: pad + (line - 1) * lineHeight,
      height: span * lineHeight,
      tint: withAlpha(accent, dark ? 0.16 : 0.11),
      accent,
    };
  });
  const tintStyle = () => {
    const current = band();
    if (current === null) return { display: "none" as const };
    return {
      position: "absolute" as const,
      left: 0,
      top: current.top,
      width,
      height: current.height,
      backgroundColor: current.tint,
    };
  };
  const barStyle = () => {
    const current = band();
    if (current === null) return { display: "none" as const };
    return {
      position: "absolute" as const,
      left: 0,
      top: current.top,
      width: 6,
      height: current.height,
      backgroundColor: current.accent,
    };
  };
  return (
    <>
      <View style={tintStyle()} />
      <View style={barStyle()} />
    </>
  );
}

function lineBackground(props: ListingProps, line: CodeLine, number: number): string | null {
  const { palette } = props.layout;
  if (props.diff) {
    const text = lineText(line);
    if (text.startsWith("+") && !text.startsWith("+++")) return palette.addedLine;
    if (text.startsWith("-") && !text.startsWith("---")) return palette.removedLine;
  }
  return props.highlight.has(number) ? palette.activeLine : null;
}

function Listing(props: ListingProps): JSX.Element {
  const { layout, size } = props;
  const { palette, lineHeight, pad, unit } = layout;
  const digits = String(Math.max(size.length, 1)).length;
  const numberWidth = props.lineNumbers ? (digits + 2) * unit : 0;
  const columns = size.reduce((widest, line) => Math.max(widest, columnsOf(lineText(line))), 0);
  const width = pad * 2 + numberWidth + columns * unit;
  const height = pad * 2 + size.length * lineHeight;
  const nodes: JSX.Element[] = [];
  props.lines.forEach((line, index) => {
    const number = index + 1;
    const top = pad + index * lineHeight;
    const background = lineBackground(props, line, number);
    if (background !== null) {
      nodes.push(
        <View style={{ position: "absolute", left: 0, top, width, height: lineHeight, backgroundColor: background }} />,
      );
    }
    if (props.lineNumbers) {
      const label = String(number);
      nodes.push(...glyphNodes(layout, label, pad + (digits - label.length) * unit, top, palette.gutter));
    }
  });
  const focusing = props.focus && props.highlight.size > 0;
  for (const word of wordsOf(props.lines)) {
    const dimmed = focusing && !props.highlight.has(word.line + 1);
    nodes.push(
      ...glyphNodes(
        layout,
        word.text,
        pad + numberWidth + word.column * unit,
        pad + word.line * lineHeight,
        palette[word.kind],
        dimmed ? DIMMED_ALPHA : 1,
      ),
    );
  }
  if (props.cursor !== undefined) {
    const line = props.lines[props.cursor] ?? [];
    nodes.push(Caret(layout, pad + numberWidth + columnsOf(lineText(line)) * unit, pad + props.cursor * lineHeight));
  }
  return (
    <Panel layout={layout} width={width} height={height}>
      <>
        {props.activeLine !== undefined ? (
          <ActiveBand
            layout={layout}
            width={width}
            activeLine={props.activeLine}
            activeLineSpan={props.activeLineSpan ?? (() => undefined)}
            accentColor={props.accentColor ?? (() => undefined)}
          />
        ) : null}
        {nodes}
      </>
    </Panel>
  );
}

export type CodeProps = CodeStyle & {
  source: string;
  lang?: string;
  lineNumbers?: boolean;
  highlight?: string;
  activeLine?: number;
  activeLineSpan?: number;
  accentColor?: string;
  focus?: boolean;
  diff?: boolean;
  style?: StyleProp;
};

export function Code(props: CodeProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const activeLine = (): number | undefined => props.activeLine;
  const activeLineSpan = (): number | undefined => props.activeLineSpan;
  const accentColor = (): string | undefined => props.accentColor;
  return (
    <View style={styleOf(props.style)}>
      {() => {
        const source = textOf("Code", "source", props.source);
        const layout = layoutOf("Code", props);
        const highlight = parseCodeHighlight(props.highlight, sourceLines(source).length);
        const lines = codeTokens(source, langOf("Code", props.lang));
        const lineNumbers = props.lineNumbers ?? false;
        const focus = props.focus ?? false;
        const diff = props.diff ?? false;
        return (
          <Listing
            layout={layout}
            lines={lines}
            size={lines}
            lineNumbers={lineNumbers}
            highlight={highlight}
            activeLine={activeLine}
            activeLineSpan={activeLineSpan}
            accentColor={accentColor}
            focus={focus}
            diff={diff}
          />
        );
      }}
    </View>
  );
}

type Alignment = { fromMatch: number[]; toMatch: number[] };

function alignWords(from: Word[], to: Word[]): Alignment {
  const fromMatch = from.map((): number => -1);
  const toMatch = to.map((): number => -1);
  const pair = (a: number, b: number): void => {
    fromMatch[a] = b;
    toMatch[b] = a;
  };
  let head = 0;
  while (head < from.length && head < to.length && from[head].text === to[head].text) {
    pair(head, head);
    head++;
  }
  let tailFrom = from.length;
  let tailTo = to.length;
  while (tailFrom > head && tailTo > head && from[tailFrom - 1].text === to[tailTo - 1].text) {
    tailFrom--;
    tailTo--;
    pair(tailFrom, tailTo);
  }
  const n = tailFrom - head;
  const m = tailTo - head;
  if (n === 0 || m === 0 || n * m > MORPH_ALIGN_LIMIT) return { fromMatch, toMatch };
  const width = m + 1;
  const table = new Uint32Array((n + 1) * width);
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      table[i * width + j] =
        from[head + i].text === to[head + j].text
          ? table[(i + 1) * width + j + 1] + 1
          : Math.max(table[(i + 1) * width + j], table[i * width + j + 1]);
    }
  }
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (from[head + i].text === to[head + j].text) {
      pair(head + i, head + j);
      i++;
      j++;
    } else if (table[(i + 1) * width + j] >= table[i * width + j + 1]) {
      i++;
    } else {
      j++;
    }
  }
  return { fromMatch, toMatch };
}

function morphWords(from: Word[], to: Word[], alignment: Alignment, t: number, layout: Layout): JSX.Element[] {
  const { lineHeight, pad, unit, palette } = layout;
  const origin = (word: Word, lift: number): { left: number; top: number } => ({
    left: pad + word.column * unit,
    top: pad + word.line * lineHeight + lift,
  });
  const nodes: JSX.Element[] = [];
  from.forEach((word, index) => {
    const start = origin(word, 0);
    const target = alignment.fromMatch[index];
    if (target < 0) {
      if (t < 1) nodes.push(...glyphNodes(layout, word.text, start.left, start.top, palette[word.kind], 1 - t));
      return;
    }
    const finish = origin(to[target], 0);
    const kind = t < 0.5 ? word.kind : to[target].kind;
    nodes.push(
      ...glyphNodes(
        layout,
        word.text,
        start.left + (finish.left - start.left) * t,
        start.top + (finish.top - start.top) * t,
        palette[kind],
      ),
    );
  });
  to.forEach((word, index) => {
    if (alignment.toMatch[index] >= 0 || t <= 0) return;
    const { left, top } = origin(word, (1 - t) * lineHeight * MORPH_RISE);
    nodes.push(...glyphNodes(layout, word.text, left, top, palette[word.kind], t));
  });
  return nodes;
}

export type CodeMorphProps = CodeStyle & {
  steps: string[];
  at: number;
  lang?: string;
  style?: StyleProp;
};

function stepsOf(steps: unknown): string[] {
  if (!Array.isArray(steps) || steps.length === 0) throw new Error("CodeMorph: steps needs at least one listing");
  return steps.map((step: unknown, index) => textOf("CodeMorph", `steps[${index}]`, step));
}

const morphWordCache = new WeakMap<CodeLine[], Word[]>();

function morphWordsOf(lines: CodeLine[]): Word[] {
  let words = morphWordCache.get(lines);
  if (words === undefined) {
    words = wordsOf(lines);
    morphWordCache.set(lines, words);
  }
  return words;
}

const alignmentCache = new WeakMap<Word[], WeakMap<Word[], Alignment>>();

function alignmentOf(from: Word[], to: Word[]): Alignment {
  let targets = alignmentCache.get(from);
  if (targets === undefined) {
    targets = new WeakMap();
    alignmentCache.set(from, targets);
  }
  let alignment = targets.get(to);
  if (alignment === undefined) {
    alignment = alignWords(from, to);
    targets.set(to, alignment);
  }
  return alignment;
}

export function CodeMorph(props: CodeMorphProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  return (
    <View style={styleOf(props.style)}>
      {() => {
        const steps = stepsOf(props.steps);
        const layout = layoutOf("CodeMorph", props);
        const lang = langOf("CodeMorph", props.lang);
        const listings = steps.map((source) => codeTokens(source, lang));
        const columns = listings.reduce(
          (widest, lines) => lines.reduce((inner, line) => Math.max(inner, columnsOf(lineText(line))), widest),
          0,
        );
        const rows = listings.reduce((most, lines) => Math.max(most, lines.length), 1);
        const last = listings.length - 1;
        return (
          <Panel
            layout={layout}
            width={layout.pad * 2 + columns * layout.unit}
            height={layout.pad * 2 + rows * layout.lineHeight}
          >
            {() => {
              const position = props.at;
              if (!Number.isFinite(position)) throw new Error(`CodeMorph: at must be a finite number, not ${position}`);
              const index = Math.max(0, Math.min(Math.floor(position), last - 1));
              const next = Math.min(index + 1, last);
              const local = Math.min(1, Math.max(0, position - index));
              const t = local * local * (3 - 2 * local);
              const from = morphWordsOf(listings[index]);
              const to = morphWordsOf(listings[next]);
              return morphWords(from, to, alignmentOf(from, to), t, layout);
            }}
          </Panel>
        );
      }}
    </View>
  );
}

export type CodeTypingProps = CodeStyle & {
  source: string;
  lang?: string;
  cps?: number;
  lineNumbers?: boolean;
  style?: StyleProp;
};

export function CodeTyping(props: CodeTypingProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const frame = FrameContext();
  const fps = positive("CodeTyping", "fps", ConfigContext().fps);
  return (
    <View style={styleOf(props.style)}>
      {() => {
        const source = textOf("CodeTyping", "source", props.source);
        const layout = layoutOf("CodeTyping", props);
        const cps = positive("CodeTyping", "cps", props.cps ?? 28);
        const all = codeTokens(source, langOf("CodeTyping", props.lang));
        const lineNumbers = props.lineNumbers ?? false;
        const total = charCount(all);
        const elapsed = frame.frame();
        const typed = Math.min(total, Math.floor((elapsed / fps) * cps));
        const blinkOn = Math.floor((elapsed * 2) / fps) % 2 === 0;
        const cursor = typed < total || blinkOn ? cursorLine(all, typed) : undefined;
        return (
          <Listing
            layout={layout}
            lines={clipLines(all, typed)}
            size={all}
            lineNumbers={lineNumbers}
            highlight={new Set<number>()}
            focus={false}
            diff={false}
            cursor={cursor}
          />
        );
      }}
    </View>
  );
}

export type TerminalEntry = {
  command: string;
  output?: string[];
};

export type TerminalProps = CodeStyle & {
  lines: TerminalEntry[];
  prompt?: string;
  cps?: number;
  outputDelay?: number;
  pause?: number;
  style?: StyleProp;
};

type TerminalRow = {
  kind: "command" | "output" | "idle";
  text: string;
  length: number;
  start: number;
  typeEnd: number;
};

function planTerminal(
  entries: TerminalEntry[],
  fps: number,
  cps: number,
  outputDelay: number,
  pause: number,
): TerminalRow[] {
  const rows: TerminalRow[] = [];
  let cursor = 0;
  for (const entry of entries) {
    const length = Array.from(entry.command).length;
    const typeEnd = cursor + Math.ceil((length / cps) * fps);
    rows.push({ kind: "command", text: entry.command, length, start: cursor, typeEnd });
    let at = typeEnd + Math.round(OUTPUT_LEAD_SECONDS * fps);
    for (const line of entry.output ?? []) {
      rows.push({ kind: "output", text: line, length: 0, start: at, typeEnd: at });
      at += Math.round(outputDelay * fps);
    }
    cursor = at + Math.round(pause * fps);
  }
  rows.push({ kind: "idle", text: "", length: 0, start: cursor, typeEnd: cursor });
  return rows;
}

function terminalNodes(
  layout: Layout,
  rows: TerminalRow[],
  prompt: string,
  promptColumns: number,
  elapsed: number,
  fps: number,
  cps: number,
): JSX.Element[] {
  const blinkOn = Math.floor((elapsed * 2) / fps) % 2 === 0;
  const nodes: JSX.Element[] = [];
  rows.forEach((row, index) => {
    if (elapsed < row.start) return;
    const top = layout.pad + index * layout.lineHeight;
    if (row.kind === "output") {
      nodes.push(...glyphNodes(layout, row.text, layout.pad, top, layout.palette.plain));
      return;
    }
    nodes.push(...glyphNodes(layout, prompt, layout.pad, top, layout.palette.function));
    const typed = row.kind === "command" ? Math.min(row.length, Math.floor(((elapsed - row.start) * cps) / fps)) : 0;
    const typedText = Array.from(row.text).slice(0, typed).join("");
    const typedLeft = layout.pad + promptColumns * layout.unit;
    nodes.push(...glyphNodes(layout, typedText, typedLeft, top, layout.palette.plain));
    const typing = row.kind === "command" && elapsed < row.typeEnd;
    if (typing || (row.kind === "idle" && blinkOn)) {
      nodes.push(Caret(layout, typedLeft + columnsOf(typedText) * layout.unit, top));
    }
  });
  return nodes;
}

export function Terminal(props: TerminalProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const fps = positive("Terminal", "fps", ConfigContext().fps);
  const frame = FrameContext();
  return (
    <View style={styleOf(props.style)}>
      {() => {
        const entries = entriesOf(props.lines);
        const prompt = expandTabs(textOf("Terminal", "prompt", props.prompt ?? "$"));
        const layout = layoutOf("Terminal", props);
        const cps = positive("Terminal", "cps", props.cps ?? 28);
        const outputDelay = positive("Terminal", "outputDelay", props.outputDelay ?? 0.12);
        const pause = props.pause ?? 0.6;
        if (!Number.isFinite(pause) || pause < 0) throw new Error(`Terminal: pause must not be negative, not ${pause}`);
        const rows = planTerminal(entries, fps, cps, outputDelay, pause);
        const promptColumns = columnsOf(`${prompt} `);
        const columns = rows.reduce(
          (widest, row) =>
            Math.max(widest, row.kind === "command" ? promptColumns + columnsOf(row.text) : columnsOf(row.text)),
          promptColumns,
        );
        const width = layout.pad * 2 + columns * layout.unit;
        const height = layout.pad * 2 + rows.length * layout.lineHeight;
        return (
          <Panel layout={layout} width={width} height={height}>
            {() => terminalNodes(layout, rows, prompt, promptColumns, frame.frame(), fps, cps)}
          </Panel>
        );
      }}
    </View>
  );
}

export type CodeWindowProps = {
  title?: string;
  theme?: CodeThemeName;
  badge?: string;
  status?: string;
  statusRight?: string;
  accentColor?: string;
  style?: StyleProp;
  children?: JSX.Element;
};

const TRAFFIC_LIGHTS = ["#ff5f57", "#febc2e", "#28c840"];

const MONO_DOT_ALPHAS = [1, 0.6, 0.35];

const TITLE_FONT_SIZE = 22;

const TITLE_BAR_HEIGHT = 56;

const STATUS_BAR_HEIGHT = 50;

export function CodeWindow(props: CodeWindowProps): JSX.Element {
  if (isAudioPass()) return <View>{props.children}</View>;
  const frame = FrameContext();
  const isAuto = computed((): boolean => props.theme === "auto");
  const palette = (): CodePalette => paletteOf("CodeWindow", props.theme);
  const title = (): string => (props.title === undefined ? "" : textOf("CodeWindow", "title", props.title));
  const badge = (): string | undefined =>
    props.badge === undefined ? undefined : textOf("CodeWindow", "badge", props.badge);
  const hasBadge = computed((): boolean => badge() !== undefined);
  const status = (): string | undefined =>
    props.status === undefined ? undefined : textOf("CodeWindow", "status", props.status);
  const statusRight = (): string | undefined =>
    props.statusRight === undefined ? undefined : textOf("CodeWindow", "statusRight", props.statusRight);
  const hasFooter = computed((): boolean => status() !== undefined || statusRight() !== undefined);
  const hasStatusRight = computed((): boolean => statusRight() !== undefined);
  const accent = (): string => props.accentColor ?? (isAuto() ? useTheme().palette.accent : palette().keyword);
  const badgeInk = (): string => {
    const bg = accent();
    if (isAuto()) return readableInk(bg, useTheme());
    return contrastRatio("#ffffff", bg) >= contrastRatio("#000000", bg) ? "#ffffff" : "#000000";
  };
  const windowChrome = (): Record<string, unknown> => {
    if (!isAuto()) return { borderRadius: 20 };
    const style = useTheme();
    return {
      borderRadius: Math.max(10, style.surface.radiusMd * 2),
      borderWidth: Math.max(2, style.surface.borderWidth),
      borderColor: style.palette.ink,
      boxShadow: `10px 10px 0 ${withAlpha(style.palette.ink, 0.18)}`,
    };
  };
  const dotPulse = (): number => 0.45 + 0.55 * Math.sin(frame.frame() * 0.26);
  return (
    <View
      style={{
        backgroundColor: palette().background,
        ...windowChrome(),
        ...styleOf(props.style),
        flexDirection: "column",
        overflow: "hidden",
      }}
    >
      <View
        style={{
          height: TITLE_BAR_HEIGHT,
          flexShrink: 0,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: hasBadge() || isAuto() ? "space-between" : "center",
          paddingLeft: 24,
          paddingRight: 24,
          backgroundColor: palette().chrome,
          overflow: "hidden",
        }}
      >
        {() => {
          const auto = isAuto();
          const showBadge = hasBadge();
          const p = palette();
          if (!auto && !showBadge) {
            return (
              <>
                {TRAFFIC_LIGHTS.map((color, index) => (
                  <View
                    style={{
                      position: "absolute",
                      left: 24 + index * 26,
                      top: TITLE_BAR_HEIGHT / 2 - 8,
                      width: 16,
                      height: 16,
                      borderRadius: 8,
                      backgroundColor: color,
                    }}
                  />
                ))}
                <Text style={{ fontSize: TITLE_FONT_SIZE, color: p.chromeText }}>{title()}</Text>
              </>
            );
          }
          const monoFamily = auto ? useTheme().typography.monoFamily : DEFAULT_FONT_FAMILY;
          return (
            <>
              <View style={{ flexDirection: "row", alignItems: "center", gap: 18 }}>
                <View style={{ flexDirection: "row", gap: 10, alignItems: "center" }}>
                  {MONO_DOT_ALPHAS.map((alpha, index) => (
                    <View
                      style={{
                        width: 14,
                        height: 14,
                        borderRadius: 7,
                        backgroundColor: auto ? p.chromeText : TRAFFIC_LIGHTS[index],
                        opacity: auto ? alpha : 1,
                      }}
                    />
                  ))}
                </View>
                <Text
                  style={{
                    fontFamily: monoFamily,
                    fontSize: TITLE_FONT_SIZE,
                    fontWeight: 700,
                    color: p.chromeText,
                  }}
                >
                  {title()}
                </Text>
              </View>
              {showBadge ? (
                <View
                  style={{
                    backgroundColor: accent(),
                    borderRadius: 5,
                    paddingLeft: 14,
                    paddingRight: 14,
                    paddingTop: 5,
                    paddingBottom: 5,
                  }}
                >
                  <Text
                    style={{
                      fontFamily: monoFamily,
                      fontSize: 18,
                      fontWeight: 700,
                      color: badgeInk(),
                    }}
                  >
                    {badge() ?? ""}
                  </Text>
                </View>
              ) : null}
            </>
          );
        }}
      </View>
      <View style={{ flexGrow: 1, flexShrink: 1, overflow: "hidden" }}>{props.children}</View>
      {() => {
        if (!hasFooter()) return null;
        const p = palette();
        const auto = isAuto();
        const style = auto ? useTheme() : null;
        const monoFamily = style?.typography.monoFamily ?? DEFAULT_FONT_FAMILY;
        const ink = style?.palette.ink ?? p.foreground;
        const muted = style?.palette.inkMuted ?? p.chromeText;
        return (
          <View
            style={{
              height: STATUS_BAR_HEIGHT,
              flexShrink: 0,
              borderTopWidth: 1.5,
              borderColor: withAlpha(ink, 0.22),
              paddingLeft: 24,
              paddingRight: 24,
              flexDirection: "row",
              justifyContent: "space-between",
              alignItems: "center",
              backgroundColor: p.background,
            }}
          >
            <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
              <View
                style={{
                  width: 10,
                  height: 10,
                  borderRadius: 5,
                  backgroundColor: accent(),
                  opacity: dotPulse(),
                }}
              />
              <Text style={{ fontFamily: monoFamily, fontSize: 19, fontWeight: 700, color: ink }}>
                {status() ?? ""}
              </Text>
            </View>
            {hasStatusRight() ? (
              <Text style={{ fontFamily: monoFamily, fontSize: 18, fontWeight: 400, color: muted }}>
                {statusRight()}
              </Text>
            ) : null}
          </View>
        );
      }}
    </View>
  );
}
