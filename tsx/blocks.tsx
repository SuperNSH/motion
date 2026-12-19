import { Canvas, Image, Path2D, Text, View, type CanvasRenderingContext2D, type CanvasSize, type JSX, type TextStyle, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext, rootFrame, type VideoConfig } from "./host";
import { Easing, spring, type SpringConfig } from "./math";
import { ambientStyle, toBlockTheme, useTheme } from "./styles";

export type BlockTheme = {
  accent: string;
  foreground: string;
  background: string;
  fontFamily: string;
};

export const DEFAULT_BLOCK_THEME: BlockTheme = {
  accent: "#38bdf8",
  foreground: "#f8fafc",
  background: "#0b1220",
  fontFamily: "Inter, sans-serif",
};

export type BlockBase = {
  durationInFrames?: number;
  theme?: Partial<BlockTheme>;
  style?: ViewStyle;
};

export type Animatable<T> = T | ((frame: number) => T);

export type QrEcc = "L" | "M" | "Q" | "H";

export type CursorPoint = { frame: number; x: number; y: number };

export type ConnectorPoint = { x: number; y: number };

export type MilestoneItem = { label: string; detail?: string; time?: string };

export type ChatMessage = { from: "me" | "them"; text: string };

export type SafeAreaFormat = "reels" | "landscape" | "square";

export type ChromeTheme = "auto" | "dark" | "light";

const EXIT_FRAMES = 12;
const CALM: SpringConfig = { stiffness: 170, damping: 26, overshootClamping: true };
const POP: SpringConfig = { stiffness: 240, damping: 15 };
const HEX = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const RGB = /^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*(\d*\.?\d+)\s*)?\)$/i;

const PATH_STAR = "M12 2.8l2.9 6 6.6.9-4.8 4.6 1.2 6.5L12 17.5l-5.9 3.3 1.2-6.5-4.8-4.6 6.6-.9z";
const PATH_HEART = "M12 20.5C5 16 2.5 12.8 2.5 8.9 2.5 6 4.7 3.8 7.5 3.8c1.9 0 3.4 1 4.5 2.6 1.1-1.6 2.6-2.6 4.5-2.6 2.8 0 5 2.2 5 5.1 0 3.9-2.5 7.1-9.5 11.6z";
const PATH_COMMENT = "M21 11.5c0 4.4-4.2 8-9.3 8-1.2 0-2.3-.2-3.4-.5L3.5 20.5l1.4-3.9C3.7 15.2 3 13.4 3 11.5c0-4.4 4.2-8 9-8s9 3.6 9 8z";
const PATH_SHARE = "M12 3v12M7.5 7.5L12 3l4.5 4.5M5 12v7.5a1.5 1.5 0 0 0 1.5 1.5h11a1.5 1.5 0 0 0 1.5-1.5V12";
const PATH_LOCK = "M5.5 11h13v9.5h-13zM8.5 11V7.8a3.5 3.5 0 0 1 7 0V11";
const PATH_CHECK = "M4.5 12.8l4.6 4.6L19.5 7";
const PATH_SPARKLE = "M12 2.5c.6 5.1 2.4 6.9 9.5 9.5-7.1 2.6-8.9 4.4-9.5 9.5-.6-5.1-2.4-6.9-9.5-9.5 7.1-2.6 8.9-4.4 9.5-9.5z";
const PATH_CURSOR = "M5 3v16.5l4.4-4.2 3 6.2 2.5-1.2-3-6.1h6.1z";

function fail(component: string, message: string): never {
  throw new Error(`${component}: ${message}`);
}

function describe(value: unknown): string {
  return typeof value === "string" || (typeof value === "object" && value !== null) ? JSON.stringify(value) : String(value);
}

function bounds(min: number, max: number): string {
  if (min === -Infinity && max === Infinity) return "a finite number";
  if (max === Infinity) return `a finite number of at least ${min}`;
  if (min === -Infinity) return `a finite number of at most ${max}`;
  return `a finite number from ${min} to ${max}`;
}

function textOf(component: string, prop: string, value: unknown): string {
  if (typeof value !== "string" || value.trim() === "") {
    fail(component, `${prop} must be a non-empty string; got ${describe(value)}`);
  }
  return value;
}

function numberOf(component: string, prop: string, value: unknown, min: number, max: number): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < min || value > max) {
    fail(component, `${prop} must be ${bounds(min, max)}; got ${describe(value)}`);
  }
  return value;
}

function listOf<T>(component: string, prop: string, value: T[]): T[] {
  if (!Array.isArray(value) || value.length === 0) {
    fail(component, `${prop} must be a non-empty array; got ${describe(value)}`);
  }
  return value;
}

function durationOf(component: string, value: number | undefined): number | undefined {
  return value === undefined ? undefined : numberOf(component, "durationInFrames", value, 1, Infinity);
}

type Rgba = { r: number; g: number; b: number; a: number };

function rgbaOf(component: string, prop: string, value: string): Rgba {
  const color = value.trim();
  const hex = HEX.exec(color);
  if (hex !== null) {
    const digits = hex[1].length <= 4 ? Array.from(hex[1], (digit) => digit + digit).join("") : hex[1];
    const channel = (at: number) => Number.parseInt(digits.slice(at, at + 2), 16);
    return { r: channel(0), g: channel(2), b: channel(4), a: digits.length === 8 ? channel(6) / 255 : 1 };
  }
  const rgb = RGB.exec(color);
  if (rgb === null) fail(component, `${prop} must be a #hex or rgb() color; got ${describe(value)}`);
  const channels = [rgb[1], rgb[2], rgb[3]].map(Number);
  if (channels.some((channel) => channel > 255)) {
    fail(component, `${prop} has a channel above 255; got ${describe(value)}`);
  }
  return { r: channels[0], g: channels[1], b: channels[2], a: rgb[4] === undefined ? 1 : Number(rgb[4]) };
}

const CHROME_THEMES: readonly ChromeTheme[] = ["auto", "dark", "light"];

function tint(color: string, opacity: number): string {
  const { r, g, b, a } = rgbaOf("theme", "color", color);
  return `rgba(${r}, ${g}, ${b}, ${Math.round(a * opacity * 10000) / 10000})`;
}

function luminanceOf(color: string): number {
  const { r, g, b } = rgbaOf("theme", "color", color);
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

function resolveChrome(
  component: string,
  themeProp: ChromeTheme | Partial<BlockTheme> | undefined,
): { mode: "dark" | "light"; theme: BlockTheme } {
  if (typeof themeProp === "string") {
    if (!CHROME_THEMES.includes(themeProp)) {
      fail(component, `theme must be "auto", "dark", "light", or a theme object; got ${describe(themeProp)}`);
    }
    const mode =
      themeProp === "auto" ? (luminanceOf(useTheme().palette.ground) > 0.5 ? "light" : "dark") : themeProp;
    return { mode, theme: resolveTheme(component, undefined) };
  }
  if (themeProp !== undefined) {
    const resolved = resolveTheme(component, themeProp);
    const mode = luminanceOf(resolved.background) > 0.5 ? "light" : "dark";
    return { mode, theme: resolved };
  }
  const mode = luminanceOf(useTheme().palette.ground) > 0.5 ? "light" : "dark";
  return { mode, theme: resolveTheme(component, undefined) };
}

function resolveTheme(component: string, theme: Partial<BlockTheme> | undefined): BlockTheme {
  const ambient = ambientStyle();
  const base = ambient === null ? DEFAULT_BLOCK_THEME : toBlockTheme(ambient);
  const merged: BlockTheme = {
    accent: theme?.accent ?? base.accent,
    foreground: theme?.foreground ?? base.foreground,
    background: theme?.background ?? base.background,
    fontFamily: theme?.fontFamily ?? base.fontFamily,
  };
  rgbaOf(component, "theme.accent", merged.accent);
  rgbaOf(component, "theme.foreground", merged.foreground);
  rgbaOf(component, "theme.background", merged.background);
  textOf(component, "theme.fontFamily", merged.fontFamily);
  return merged;
}

function unitOf(config: VideoConfig): (points: number) => number {
  const scale = Math.min(config.width, config.height) / 1080;
  return (points) => Math.round(points * scale);
}

const clamp01 = (value: number): number => Math.min(1, Math.max(0, value));

function ramp(frame: number, start: number, length: number): number {
  return Easing.out(Easing.cubic)(clamp01((frame - start) / length));
}

const GLYPH_EM = 0.62;

function fittedSize(maxSize: number, longest: number, width: number): number {
  return Math.max(1, Math.min(maxSize, Math.floor(width / (Math.max(1, longest) * GLYPH_EM))));
}

function rise(frame: number, fps: number, delay = 0): number {
  return spring({ frame: frame - delay, fps, config: CALM });
}

function pop(frame: number, fps: number, delay = 0): number {
  return spring({ frame: frame - delay, fps, config: POP });
}

function leave(frame: number, duration: number | undefined): number {
  if (duration === undefined) return 1;
  return 1 - Easing.inOut(Easing.cubic)(clamp01((frame - (duration - EXIT_FRAMES)) / EXIT_FRAMES));
}

function surface(theme: BlockTheme, radius: number, lift: number): ViewStyle {
  return {
    backgroundColor: tint(theme.background, 0.86),
    borderRadius: radius,
    borderWidth: 1,
    borderColor: tint(theme.foreground, 0.14),
    boxShadow: `0 ${lift}px ${lift * 2}px rgba(0, 0, 0, 0.45)`,
  };
}

function textStyle(theme: BlockTheme, size: number, weight: number, color: string): TextStyle {
  return { fontFamily: theme.fontFamily, fontSize: size, fontWeight: weight, color, lineHeight: Math.round(size * 1.2) };
}

function wordsOf(component: string, prop: string, value: unknown): string[] {
  return textOf(component, prop, value).trim().split(/\s+/);
}

function positionAt(path: CursorPoint[], frame: number): CursorPoint {
  const first = path[0];
  const last = path[path.length - 1];
  if (frame <= first.frame) return { frame, x: first.x, y: first.y };
  if (frame >= last.frame) return { frame, x: last.x, y: last.y };
  let index = 1;
  while (path[index].frame < frame) index++;
  const from = path[index - 1];
  const to = path[index];
  const t = (frame - from.frame) / (to.frame - from.frame);
  const eased = t * t * (3 - 2 * t);
  return { frame, x: from.x + (to.x - from.x) * eased, y: from.y + (to.y - from.y) * eased };
}

function validatePath(component: string, path: CursorPoint[]): CursorPoint[] {
  listOf(component, "path", path).forEach((point, index) => {
    numberOf(component, `path[${index}].frame`, point.frame, 0, Infinity);
    numberOf(component, `path[${index}].x`, point.x, -Infinity, Infinity);
    numberOf(component, `path[${index}].y`, point.y, -Infinity, Infinity);
    if (index > 0 && point.frame <= path[index - 1].frame) {
      fail(component, `path frames must increase; path[${index}].frame is ${point.frame} after ${path[index - 1].frame}`);
    }
  });
  return path;
}

function formatCount(value: number, decimals: number): string {
  const [whole, fraction] = value.toFixed(decimals).split(".");
  const grouped = whole.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return fraction === undefined ? grouped : `${grouped}.${fraction}`;
}

function WordFlow(props: {
  words: string[];
  style: TextStyle;
  size: number;
  mode: "mask" | "fade";
  start: number;
  step: number;
  align: "center" | "left";
  gap: number;
}) {
  const parent = FrameContext();
  const fps = ConfigContext().fps;
  return (
    <View
      style={{
        width: "100%",
        flexDirection: "row",
        flexWrap: "wrap",
        justifyContent: props.align === "center" ? "center" : "flex-start",
        alignItems: "flex-end",
        columnGap: props.gap,
      }}
    >
      {props.words.map((word, index) => {
        const at = props.start + index * props.step;
        if (props.mode === "mask") {
          return (
            <View style={{ overflow: "hidden", paddingBottom: Math.round(props.size * 0.16) }}>
              <View style={{ transform: `translateY(${(1 - rise(parent.frame(), fps, at)) * props.size * 1.5}px)` }}>
                <Text style={props.style}>{word}</Text>
              </View>
            </View>
          );
        }
        return (
          <View
            style={{
              opacity: ramp(parent.frame(), at, 14),
              transform: `translateY(${(1 - ramp(parent.frame(), at, 14)) * props.size * 0.3}px)`,
            }}
          >
            <Text style={props.style}>{word}</Text>
          </View>
        );
      })}
    </View>
  );
}

function Overlay(props: {
  style?: ViewStyle;
  draw: (context: CanvasRenderingContext2D, size: CanvasSize) => void;
}) {
  return (
    <Canvas
      style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, ...props.style }}
      draw={props.draw}
    />
  );
}

const QR_MAX_VERSION = 10;
const QR_TOTAL_CODEWORDS = [26, 44, 70, 100, 134, 172, 196, 242, 292, 346];
const QR_ECC_CODEWORDS: Record<QrEcc, number[]> = {
  L: [7, 10, 15, 20, 26, 18, 20, 24, 30, 18],
  M: [10, 16, 26, 18, 24, 16, 18, 22, 22, 26],
  Q: [13, 22, 18, 26, 18, 24, 18, 22, 20, 24],
  H: [17, 28, 22, 16, 22, 28, 26, 26, 24, 28],
};
const QR_ECC_BLOCKS: Record<QrEcc, number[]> = {
  L: [1, 1, 1, 1, 1, 2, 2, 2, 2, 4],
  M: [1, 1, 1, 2, 2, 4, 4, 4, 5, 5],
  Q: [1, 1, 2, 2, 4, 4, 6, 6, 8, 8],
  H: [1, 1, 2, 4, 4, 4, 5, 6, 8, 8],
};
const QR_ALIGNMENT: number[][] = [
  [],
  [6, 18],
  [6, 22],
  [6, 26],
  [6, 30],
  [6, 34],
  [6, 22, 38],
  [6, 24, 42],
  [6, 26, 46],
  [6, 28, 50],
];
const QR_FORMAT_ECC: Record<QrEcc, number> = { L: 1, M: 0, Q: 3, H: 2 };
const FINDER_LIKE_LIGHT_DARK = [true, false, true, true, true, false, true, false, false, false, false];
const FINDER_LIKE_DARK_LIGHT = [false, false, false, false, true, false, true, true, true, false, true];

function galoisTables(): { exp: number[]; log: number[] } {
  const exp: number[] = new Array(512).fill(0);
  const log: number[] = new Array(256).fill(0);
  let value = 1;
  for (let power = 0; power < 255; power++) {
    exp[power] = value;
    log[value] = power;
    value <<= 1;
    if (value & 0x100) value ^= 0x11d;
  }
  for (let power = 255; power < 512; power++) exp[power] = exp[power - 255];
  return { exp, log };
}

const GALOIS = galoisTables();

function gfMultiply(a: number, b: number): number {
  return a === 0 || b === 0 ? 0 : GALOIS.exp[GALOIS.log[a] + GALOIS.log[b]];
}

function generatorPolynomial(degree: number): number[] {
  let poly = [1];
  for (let power = 0; power < degree; power++) {
    const next: number[] = new Array(poly.length + 1).fill(0);
    poly.forEach((coefficient, index) => {
      next[index] ^= coefficient;
      next[index + 1] ^= gfMultiply(coefficient, GALOIS.exp[power]);
    });
    poly = next;
  }
  return poly;
}

function reedSolomon(data: number[], degree: number): number[] {
  const generator = generatorPolynomial(degree);
  const remainder: number[] = new Array(degree).fill(0);
  for (const byte of data) {
    const factor = byte ^ remainder[0];
    remainder.shift();
    remainder.push(0);
    for (let index = 0; index < degree; index++) remainder[index] ^= gfMultiply(generator[index + 1], factor);
  }
  return remainder;
}

function utf8Bytes(value: string): number[] {
  const bytes: number[] = [];
  for (const character of value) {
    const code = character.codePointAt(0) ?? 0;
    if (code < 0x80) {
      bytes.push(code);
    } else if (code < 0x800) {
      bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    } else if (code < 0x10000) {
      bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    } else {
      bytes.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 0x3f), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
    }
  }
  return bytes;
}

function qrCountBits(version: number): number {
  return version <= 9 ? 8 : 16;
}

function qrDataCodewords(version: number, ecc: QrEcc): number {
  return QR_TOTAL_CODEWORDS[version - 1] - QR_ECC_CODEWORDS[ecc][version - 1] * QR_ECC_BLOCKS[ecc][version - 1];
}

function qrByteCapacity(version: number, ecc: QrEcc): number {
  return Math.floor((qrDataCodewords(version, ecc) * 8 - 4 - qrCountBits(version)) / 8);
}

function qrVersionFor(byteCount: number, ecc: QrEcc): number {
  for (let version = 1; version <= QR_MAX_VERSION; version++) {
    if (byteCount <= qrByteCapacity(version, ecc)) return version;
  }
  return fail("QrCode", `the value is ${byteCount} bytes; ecc ${ecc} holds at most ${qrByteCapacity(QR_MAX_VERSION, ecc)} bytes (version ${QR_MAX_VERSION})`);
}

function pushBits(bits: number[], value: number, count: number): void {
  for (let shift = count - 1; shift >= 0; shift--) bits.push((value >>> shift) & 1);
}

function dataCodewords(bytes: number[], version: number, ecc: QrEcc): number[] {
  const capacity = qrDataCodewords(version, ecc);
  const bits: number[] = [];
  pushBits(bits, 0b0100, 4);
  pushBits(bits, bytes.length, qrCountBits(version));
  bytes.forEach((byte) => pushBits(bits, byte, 8));
  pushBits(bits, 0, Math.min(4, capacity * 8 - bits.length));
  pushBits(bits, 0, (8 - (bits.length % 8)) % 8);
  const words: number[] = [];
  for (let index = 0; index < bits.length; index += 8) {
    words.push(bits.slice(index, index + 8).reduce((value, bit) => value * 2 + bit, 0));
  }
  for (let pad = 0; words.length < capacity; pad++) words.push(pad % 2 === 0 ? 0xec : 0x11);
  return words;
}

function interleave(data: number[], version: number, ecc: QrEcc): number[] {
  const blocks = QR_ECC_BLOCKS[ecc][version - 1];
  const eccLength = QR_ECC_CODEWORDS[ecc][version - 1];
  const dataTotal = qrDataCodewords(version, ecc);
  const shortLength = Math.floor(dataTotal / blocks);
  const shortBlocks = blocks - (dataTotal % blocks);
  const dataBlocks: number[][] = [];
  let offset = 0;
  for (let index = 0; index < blocks; index++) {
    const length = index < shortBlocks ? shortLength : shortLength + 1;
    dataBlocks.push(data.slice(offset, offset + length));
    offset += length;
  }
  const eccBlocks = dataBlocks.map((block) => reedSolomon(block, eccLength));
  const words: number[] = [];
  for (let index = 0; index <= shortLength; index++) {
    dataBlocks.forEach((block) => {
      if (index < block.length) words.push(block[index]);
    });
  }
  for (let index = 0; index < eccLength; index++) eccBlocks.forEach((block) => words.push(block[index]));
  return words;
}

type QrGrid = { dark: boolean[][]; fixed: boolean[][] };

function qrFunctionGrid(version: number): QrGrid {
  const size = 17 + 4 * version;
  const dark = Array.from({ length: size }, () => new Array<boolean>(size).fill(false));
  const fixed = Array.from({ length: size }, () => new Array<boolean>(size).fill(false));
  const set = (row: number, col: number, value: boolean) => {
    dark[row][col] = value;
    fixed[row][col] = true;
  };
  const reserve = (row: number, col: number) => {
    if (!fixed[row][col]) set(row, col, false);
  };
  for (const [top, left] of [
    [0, 0],
    [0, size - 7],
    [size - 7, 0],
  ]) {
    for (let dy = -1; dy <= 7; dy++) {
      for (let dx = -1; dx <= 7; dx++) {
        const row = top + dy;
        const col = left + dx;
        if (row < 0 || col < 0 || row >= size || col >= size) continue;
        const inside = dy >= 0 && dy <= 6 && dx >= 0 && dx <= 6;
        const ring = dy === 0 || dy === 6 || dx === 0 || dx === 6;
        const core = dy >= 2 && dy <= 4 && dx >= 2 && dx <= 4;
        set(row, col, inside && (ring || core));
      }
    }
  }
  for (let index = 8; index < size - 8; index++) {
    set(6, index, index % 2 === 0);
    set(index, 6, index % 2 === 0);
  }
  const last = size - 7;
  for (const row of QR_ALIGNMENT[version - 1]) {
    for (const col of QR_ALIGNMENT[version - 1]) {
      if ((row === 6 && col === 6) || (row === 6 && col === last) || (row === last && col === 6)) continue;
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) set(row + dy, col + dx, Math.max(Math.abs(dy), Math.abs(dx)) !== 1);
      }
    }
  }
  for (let index = 0; index < 9; index++) {
    reserve(8, index);
    reserve(index, 8);
  }
  for (let index = 0; index < 8; index++) {
    reserve(8, size - 1 - index);
    reserve(size - 1 - index, 8);
  }
  set(size - 8, 8, true);
  if (version >= 7) {
    const bits = qrVersionBits(version);
    for (let index = 0; index < 18; index++) {
      const value = ((bits >>> index) & 1) === 1;
      const a = size - 11 + (index % 3);
      const b = Math.floor(index / 3);
      set(b, a, value);
      set(a, b, value);
    }
  }
  return { dark, fixed };
}

function qrFormatBits(ecc: QrEcc, mask: number): number {
  const data = (QR_FORMAT_ECC[ecc] << 3) | mask;
  let remainder = data;
  for (let round = 0; round < 10; round++) remainder = (remainder << 1) ^ ((remainder >>> 9) * 0x537);
  return ((data << 10) | remainder) ^ 0x5412;
}

function qrVersionBits(version: number): number {
  let remainder = version;
  for (let round = 0; round < 12; round++) remainder = (remainder << 1) ^ ((remainder >>> 11) * 0x1f25);
  return (version << 12) | remainder;
}

function drawFormat(dark: boolean[][], ecc: QrEcc, mask: number): void {
  const size = dark.length;
  const bits = qrFormatBits(ecc, mask);
  const bit = (index: number) => ((bits >>> index) & 1) === 1;
  for (let index = 0; index <= 5; index++) dark[index][8] = bit(index);
  dark[7][8] = bit(6);
  dark[8][8] = bit(7);
  dark[8][7] = bit(8);
  for (let index = 9; index < 15; index++) dark[8][14 - index] = bit(index);
  for (let index = 0; index < 8; index++) dark[8][size - 1 - index] = bit(index);
  for (let index = 8; index < 15; index++) dark[size - 15 + index][8] = bit(index);
}

function placeCodewords(grid: QrGrid, words: number[]): void {
  const size = grid.dark.length;
  const total = words.length * 8;
  let placed = 0;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let vertical = 0; vertical < size; vertical++) {
      for (let offset = 0; offset < 2; offset++) {
        const col = right - offset;
        const upward = ((right + 1) & 2) === 0;
        const row = upward ? size - 1 - vertical : vertical;
        if (!grid.fixed[row][col] && placed < total) {
          grid.dark[row][col] = ((words[placed >>> 3] >>> (7 - (placed & 7))) & 1) === 1;
          placed++;
        }
      }
    }
  }
}

function maskBit(mask: number, row: number, col: number): boolean {
  const product = row * col;
  switch (mask) {
    case 0:
      return (row + col) % 2 === 0;
    case 1:
      return row % 2 === 0;
    case 2:
      return col % 3 === 0;
    case 3:
      return (row + col) % 3 === 0;
    case 4:
      return (Math.floor(col / 3) + Math.floor(row / 2)) % 2 === 0;
    case 5:
      return (product % 2) + (product % 3) === 0;
    case 6:
      return ((product % 2) + (product % 3)) % 2 === 0;
    default:
      return (((row + col) % 2) + (product % 3)) % 2 === 0;
  }
}

function lineScore(line: boolean[]): number {
  let score = 0;
  let run = 1;
  for (let index = 1; index <= line.length; index++) {
    if (index < line.length && line[index] === line[index - 1]) {
      run++;
    } else {
      if (run >= 5) score += 3 + run - 5;
      run = 1;
    }
  }
  for (let start = 0; start + 11 <= line.length; start++) {
    const span = line.slice(start, start + 11);
    const light = span.every((value, at) => value === FINDER_LIKE_LIGHT_DARK[at]);
    const dark = span.every((value, at) => value === FINDER_LIKE_DARK_LIGHT[at]);
    if (light || dark) score += 40;
  }
  return score;
}

function penaltyOf(dark: boolean[][]): number {
  const size = dark.length;
  const columns = Array.from({ length: size }, (_, col) => dark.map((row) => row[col]));
  let score = 0;
  for (const line of [...dark, ...columns]) score += lineScore(line);
  for (let row = 0; row + 1 < size; row++) {
    for (let col = 0; col + 1 < size; col++) {
      const value = dark[row][col];
      if (value === dark[row][col + 1] && value === dark[row + 1][col] && value === dark[row + 1][col + 1]) score += 3;
    }
  }
  const darkCount = dark.reduce((sum, row) => sum + row.filter(Boolean).length, 0);
  const total = size * size;
  return score + 10 * Math.floor(Math.abs(darkCount * 20 - total * 10) / total);
}

export function qrMatrix(value: string, ecc: QrEcc = "M"): boolean[][] {
  if (QR_FORMAT_ECC[ecc] === undefined) fail("QrCode", `ecc must be L, M, Q or H; got ${describe(ecc)}`);
  const bytes = utf8Bytes(textOf("QrCode", "value", value));
  const version = qrVersionFor(bytes.length, ecc);
  const grid = qrFunctionGrid(version);
  placeCodewords(grid, interleave(dataCodewords(bytes, version, ecc), version, ecc));
  let best: boolean[][] = grid.dark;
  let bestScore = Infinity;
  for (let mask = 0; mask < 8; mask++) {
    const candidate = grid.dark.map((row, rowIndex) =>
      row.map((cell, colIndex) => (grid.fixed[rowIndex][colIndex] ? cell : cell !== maskBit(mask, rowIndex, colIndex))),
    );
    drawFormat(candidate, ecc, mask);
    const score = penaltyOf(candidate);
    if (score < bestScore) {
      best = candidate;
      bestScore = score;
    }
  }
  return best;
}

export type IconProps = BlockBase & {
  path?: string;
  svg?: string;
  size?: number;
  color?: string;
  strokeWidth?: number;
  filled?: boolean;
  drawFrames?: number;
};

export function Icon(props: IconProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Icon", props.theme);
  const color = props.color ?? theme.foreground;
  rgbaOf("Icon", "color", color);
  if ((props.path === undefined) === (props.svg === undefined)) {
    fail("Icon", "give exactly one of path (SVG path data in a 24-unit box) or svg (markup)");
  }
  const size = px(numberOf("Icon", "size", props.size ?? 64, 1, Infinity));
  const duration = durationOf("Icon", props.durationInFrames);
  const drawFrames = numberOf("Icon", "drawFrames", props.drawFrames ?? 0, 0, Infinity);
  const strokeWidth = numberOf("Icon", "strokeWidth", props.strokeWidth ?? 2, 0, Infinity);
  if (props.svg !== undefined) {
    const markup = textOf("Icon", "svg", props.svg);
    return (
      <Image
        src={`data:image/svg+xml;utf8,${encodeURIComponent(markup)}`}
        style={{ width: size, height: size, opacity: leave(parent.frame(), duration), ...props.style }}
      />
    );
  }
  const path = textOf("Icon", "path", props.path);
  const progress = () => (drawFrames > 0 ? ramp(parent.frame(), 0, drawFrames) : 1);
  let iconShape: Path2D | null = null;
  return (
    <Canvas
      style={{ width: size, height: size, opacity: leave(parent.frame(), duration), ...props.style }}
      draw={(context, canvas) => {
        const shape = (iconShape ??= new Path2D(path));
        context.save();
        context.scale(canvas.width / 24, canvas.height / 24);
        context.strokeStyle = color;
        context.fillStyle = color;
        context.lineWidth = strokeWidth;
        context.lineCap = "round";
        context.lineJoin = "round";
        if (props.filled === true) {
          context.globalAlpha = progress();
          context.fill(shape);
        } else {
          if (progress() < 1) {
            context.setLineDash([4000, 4000]);
            context.lineDashOffset = 4000 * (1 - progress());
          }
          context.stroke(shape);
        }
        context.restore();
      }}
    />
  );
}

const RIPPLE_FRAMES = 20;

function presence(frame: number, duration: number | undefined): number {
  return ramp(frame, 0, 12) * leave(frame, duration);
}

function pointOf(component: string, prop: string, value: unknown): ConnectorPoint {
  if (typeof value !== "object" || value === null) fail(component, `${prop} must be an {x, y} point; got ${describe(value)}`);
  const point = value as ConnectorPoint;
  return {
    x: numberOf(component, `${prop}.x`, point.x, -Infinity, Infinity),
    y: numberOf(component, `${prop}.y`, point.y, -Infinity, Infinity),
  };
}

function formatPercent(value: number): string {
  return `${Math.round(value * 100) / 100}%`;
}

export type LowerThirdProps = BlockBase & { name: string; title?: string; side?: "left" | "right" };

export function LowerThird(props: LowerThirdProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("LowerThird", props.theme);
  const name = textOf("LowerThird", "name", props.name);
  const title = props.title === undefined ? undefined : textOf("LowerThird", "title", props.title);
  const duration = durationOf("LowerThird", props.durationInFrames);
  const fromLeft = (props.side ?? "left") === "left";
  const direction = fromLeft ? -1 : 1;
  return (
    <View
      style={{
        position: "absolute",
        bottom: px(120),
        maxWidth: "70%",
        ...(fromLeft ? { left: px(120) } : { right: px(120) }),
        flexDirection: fromLeft ? "row" : "row-reverse",
        opacity: presence(parent.frame(), duration),
        transform: `translateX(${(1 - rise(parent.frame(), config.fps)) * direction * px(72)}px)`,
        ...props.style,
      }}
    >
      <View
        style={{
          width: px(8),
          borderRadius: px(4),
          backgroundColor: theme.accent,
          transform: `scaleY(${ramp(parent.frame(), 3, 16)})`,
        }}
      />
      <View
        style={{
          ...surface(theme, px(18), px(14)),
          flexShrink: 1,
          paddingHorizontal: px(34),
          paddingVertical: px(22),
          gap: px(6),
          marginLeft: fromLeft ? px(10) : 0,
          marginRight: fromLeft ? 0 : px(10),
        }}
      >
        <Text style={textStyle(theme, px(46), 700, theme.foreground)}>{name}</Text>
        {title === undefined ? null : (
          <Text style={textStyle(theme, px(28), 500, tint(theme.foreground, 0.74))}>{title}</Text>
        )}
      </View>
    </View>
  );
}

export type TitleCardProps = BlockBase & { title: string; subtitle?: string; eyebrow?: string; align?: "center" | "left" };

export function TitleCard(props: TitleCardProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("TitleCard", props.theme);
  const words = wordsOf("TitleCard", "title", props.title);
  const subtitle = props.subtitle === undefined ? undefined : textOf("TitleCard", "subtitle", props.subtitle);
  const eyebrow = props.eyebrow === undefined ? undefined : textOf("TitleCard", "eyebrow", props.eyebrow);
  const align = props.align ?? "center";
  const duration = durationOf("TitleCard", props.durationInFrames);
  const size = px(128);
  return (
    <View
      style={{
        width: "100%",
        height: "100%",
        alignItems: align === "center" ? "center" : "flex-start",
        justifyContent: "center",
        paddingHorizontal: px(120),
        gap: px(24),
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      {eyebrow === undefined ? null : (
        <Text
          style={{
            color: theme.accent,
            fontFamily: theme.fontFamily,
            fontSize: px(30),
            fontWeight: 700,
            letterSpacing: px(6),
            textTransform: "uppercase",
            opacity: ramp(parent.frame(), 0, 14),
          }}
        >
          {eyebrow}
        </Text>
      )}
      <WordFlow
        words={words}
        size={size}
        mode="mask"
        start={4}
        step={3}
        align={align}
        gap={Math.round(size * 0.22)}
        style={{ ...textStyle(theme, size, 800, theme.foreground), letterSpacing: Math.round(-size * 0.02) }}
      />
      <View
        style={{
          width: px(160) * ramp(parent.frame(), 18, 22),
          height: px(6),
          borderRadius: px(3),
          backgroundColor: theme.accent,
        }}
      />
      {subtitle === undefined ? null : (
        <Text
          style={{
            ...textStyle(theme, px(44), 500, tint(theme.foreground, 0.8)),
            textAlign: align,
            opacity: ramp(parent.frame(), 24, 18),
            transform: `translateY(${(1 - ramp(parent.frame(), 24, 18)) * px(20)}px)`,
          }}
        >
          {subtitle}
        </Text>
      )}
    </View>
  );
}

export type QuoteCardProps = BlockBase & { quote: string; author?: string; role?: string };

export function QuoteCard(props: QuoteCardProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("QuoteCard", props.theme);
  const words = wordsOf("QuoteCard", "quote", props.quote);
  const author = props.author === undefined ? undefined : textOf("QuoteCard", "author", props.author);
  const role = props.role === undefined ? undefined : textOf("QuoteCard", "role", props.role);
  const duration = durationOf("QuoteCard", props.durationInFrames);
  const size = px(68);
  const authorAt = 8 + words.length * 2;
  return (
    <View
      style={{
        width: "100%",
        height: "100%",
        alignItems: "center",
        justifyContent: "center",
        paddingHorizontal: px(200),
        gap: px(20),
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      <Text style={{ ...textStyle(theme, px(240), 800, theme.accent), lineHeight: px(190), opacity: 0.4 + 0.5 * ramp(parent.frame(), 0, 16) }}>“</Text>
      <WordFlow
        words={words}
        size={size}
        mode="fade"
        start={6}
        step={2}
        align="center"
        gap={Math.round(size * 0.26)}
        style={{ ...textStyle(theme, size, 600, theme.foreground), textAlign: "center" }}
      />
      {author === undefined ? null : (
        <View
          style={{
            alignItems: "center",
            gap: px(6),
            opacity: ramp(parent.frame(), authorAt, 16),
            transform: `translateY(${(1 - ramp(parent.frame(), authorAt, 16)) * px(16)}px)`,
          }}
        >
          <Text style={textStyle(theme, px(38), 700, theme.accent)}>{`— ${author}`}</Text>
          {role === undefined ? null : (
            <Text style={textStyle(theme, px(28), 500, tint(theme.foreground, 0.7))}>{role}</Text>
          )}
        </View>
      )}
    </View>
  );
}

export type ListRevealProps = BlockBase & { items: string[]; numbered?: boolean; stagger?: number };

export function ListReveal(props: ListRevealProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("ListReveal", props.theme);
  const items = listOf("ListReveal", "items", props.items).map((item, index) =>
    textOf("ListReveal", `items[${index}]`, item),
  );
  const duration = durationOf("ListReveal", props.durationInFrames);
  const stagger = numberOf("ListReveal", "stagger", props.stagger ?? 10, 0, Infinity);
  const numbered = props.numbered ?? true;
  if (items.length > 7) fail("ListReveal", `items takes at most 7 rows; got ${items.length}`);
  return (
    <View
      style={{
        width: px(960),
        maxWidth: "88%",
        ...surface(theme, px(24), px(20)),
        paddingHorizontal: px(40),
        paddingVertical: px(12),
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      {items.map((item, index) => {
        const at = index * stagger;
        return (
          <View
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: px(28),
              paddingVertical: px(22),
              borderBottomWidth: index === items.length - 1 ? 0 : 1,
              borderColor: tint(theme.foreground, 0.1),
              opacity: ramp(parent.frame(), at, 14),
              transform: `translateX(${(1 - rise(parent.frame(), config.fps, at)) * px(70)}px)`,
            }}
          >
            <View
              style={{
                width: px(64),
                height: px(64),
                borderRadius: px(32),
                alignItems: "center",
                justifyContent: "center",
                backgroundColor: tint(theme.accent, 0.16),
              }}
            >
              {numbered ? (
                <Text style={textStyle(theme, px(30), 700, theme.accent)}>{String(index + 1)}</Text>
              ) : (
                <Icon path={PATH_CHECK} size={34} color={theme.accent} strokeWidth={2.4} />
              )}
            </View>
            <Text style={{ ...textStyle(theme, px(44), 600, theme.foreground), flexShrink: 1 }}>{item}</Text>
          </View>
        );
      })}
    </View>
  );
}

export type CountdownProps = BlockBase & { seconds: number; label?: string; doneLabel?: string };

export function Countdown(props: CountdownProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Countdown", props.theme);
  const seconds = numberOf("Countdown", "seconds", props.seconds, 0.001, 99);
  const total = seconds * config.fps;
  const label = props.label === undefined ? undefined : textOf("Countdown", "label", props.label);
  const doneLabel = textOf("Countdown", "doneLabel", props.doneLabel ?? "Go");
  const duration = durationOf("Countdown", props.durationInFrames);
  const ring = px(340);
  const stroke = px(20);
  const readoutSize = fittedSize(px(150), Math.max(String(Math.ceil(seconds)).length, doneLabel.length), px(280));
  const readout = (): string => (parent.frame() >= total ? doneLabel : String(Math.ceil((total - parent.frame()) / config.fps)));
  const sweep = (): number => clamp01(parent.frame() / total) * 360;
  return (
    <View style={{ alignItems: "center", gap: px(28), opacity: presence(parent.frame(), duration), ...props.style }}>
      <View style={{ width: ring, height: ring }}>
        <View
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
            borderRadius: ring / 2,
            borderWidth: stroke,
            borderColor: tint(theme.foreground, 0.12),
          }}
        />
        <View
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
            borderRadius: ring / 2,
            borderWidth: stroke,
            borderColor: theme.accent,
            maskImage: `conic-gradient(#000 0deg ${sweep()}deg, transparent ${sweep()}deg 360deg)`,
          }}
        />
        <View style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center" }}>
          <Text style={textStyle(theme, readoutSize, 800, theme.foreground)}>{readout()}</Text>
        </View>
      </View>
      {label === undefined ? null : (
        <Text style={{ ...textStyle(theme, px(34), 600, tint(theme.foreground, 0.75)), opacity: 1 - ramp(parent.frame(), total, 8) }}>
          {label}
        </Text>
      )}
    </View>
  );
}

export type CallToActionProps = BlockBase & { label: string; url?: string };

export function CallToAction(props: CallToActionProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("CallToAction", props.theme);
  const label = textOf("CallToAction", "label", props.label);
  const url = props.url === undefined ? undefined : textOf("CallToAction", "url", props.url);
  const duration = durationOf("CallToAction", props.durationInFrames);
  const pulse = (): number => 1 + 0.02 * Math.sin((parent.frame() / config.fps) * Math.PI * 1.8);
  const sheen = (): number => ((parent.frame() % 120) / 120) * 140 - 40;
  return (
    <View
      style={{
        alignItems: "center",
        gap: px(22),
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * px(40)}px)`,
        ...props.style,
      }}
    >
      <View
        style={{
          paddingHorizontal: px(72),
          paddingVertical: px(30),
          borderRadius: px(999),
          backgroundColor: theme.accent,
          overflow: "hidden",
          boxShadow: `0 ${px(18)}px ${px(56)}px ${tint(theme.accent, 0.5)}`,
          transform: `scale(${pulse()})`,
        }}
      >
        <View
          style={{
            position: "absolute",
            top: -px(30),
            bottom: -px(30),
            left: formatPercent(sheen()),
            width: "34%",
            backgroundImage:
              "linear-gradient(100deg, rgba(255, 255, 255, 0) 0%, rgba(255, 255, 255, 0.5) 50%, rgba(255, 255, 255, 0) 100%)",
          }}
        />
        <Text style={textStyle(theme, px(46), 700, theme.background)}>{label}</Text>
      </View>
      {url === undefined ? null : (
        <Text style={{ ...textStyle(theme, px(28), 500, tint(theme.foreground, 0.7)), opacity: ramp(parent.frame(), 14, 18) }}>
          {url}
        </Text>
      )}
    </View>
  );
}

export type ProgressBarProps = {
  position?: "top" | "bottom";
  height?: number;
  color?: string;
  markers?: number[];
  theme?: Partial<BlockTheme>;
  style?: ViewStyle;
};

export function ProgressBar(props: ProgressBarProps) {
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("ProgressBar", props.theme);
  const color = props.color ?? theme.accent;
  rgbaOf("ProgressBar", "color", color);
  const height = px(numberOf("ProgressBar", "height", props.height ?? 10, 1, Infinity));
  const span = Math.max(1, config.durationInFrames - 1);
  const markers = (props.markers ?? []).map((frame, index) =>
    numberOf("ProgressBar", `markers[${index}]`, frame, 0, Infinity),
  );
  const top = props.position === "top";
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        right: 0,
        ...(top ? { top: 0 } : { bottom: 0 }),
        height,
        backgroundColor: tint(theme.foreground, 0.12),
        ...props.style,
      }}
    >
      <View
        style={{
          width: formatPercent(clamp01(rootFrame.frame() / span) * 100),
          height: "100%",
          backgroundColor: color,
        }}
      />
      {markers.map((frame) => (
        <View
          style={{
            position: "absolute",
            top: 0,
            bottom: 0,
            left: formatPercent((frame / span) * 100),
            width: px(4),
            marginLeft: -px(2),
            backgroundColor: theme.foreground,
          }}
        />
      ))}
    </View>
  );
}

export type BrowserFrameProps = Omit<BlockBase, "theme"> & {
  theme?: ChromeTheme | Partial<BlockTheme>;
  url?: string;
  children?: JSX.Element;
};

export function BrowserFrame(props: BrowserFrameProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const { mode, theme } = resolveChrome("BrowserFrame", props.theme);
  const dark = mode === "dark";
  const ambient = ambientStyle();
  const url = props.url === undefined ? "" : textOf("BrowserFrame", "url", props.url);
  const duration = durationOf("BrowserFrame", props.durationInFrames);
  const radius = px(22);
  const shellBg = dark ? "#0f172a" : "#f8fafc";
  const titlebarBg = dark ? "#0f172a" : "#f1f5f9";
  const dividerColor = dark ? "rgba(255, 255, 255, 0.08)" : "rgba(15, 23, 42, 0.08)";
  const borderColor = dark ? "rgba(255, 255, 255, 0.09)" : "rgba(15, 23, 42, 0.12)";
  const pillBg = dark ? "#1e293b" : "#ffffff";
  const pillBorder = dark ? "rgba(255, 255, 255, 0.06)" : "rgba(15, 23, 42, 0.08)";
  const lockColor = dark ? "rgba(226, 232, 240, 0.55)" : "rgba(15, 23, 42, 0.48)";
  const urlColor = dark ? "rgba(226, 232, 240, 0.8)" : "rgba(15, 23, 42, 0.72)";
  const viewportBg = dark
    ? "#0b1120"
    : ambient !== null && luminanceOf(ambient.palette.surface) > 0.5
      ? ambient.palette.surface
      : "#ffffff";
  const shadow = dark
    ? `0 ${px(32)}px ${px(72)}px rgba(0, 0, 0, 0.55)`
    : `0 ${px(24)}px ${px(56)}px rgba(15, 23, 42, 0.16)`;
  return (
    <View
      style={{
        backgroundColor: shellBg,
        borderRadius: radius,
        borderWidth: 1,
        borderColor,
        boxShadow: shadow,
        width: "100%",
        height: "100%",
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * px(60)}px)`,
        ...props.style,
      }}
    >
      <View style={{ flexGrow: 1, borderRadius: radius, overflow: "hidden" }}>
        <View
          style={{
            height: px(64),
            flexDirection: "row",
            alignItems: "center",
            gap: px(18),
            paddingHorizontal: px(24),
            backgroundColor: titlebarBg,
          }}
        >
          <View style={{ flexDirection: "row", gap: px(10), width: px(80) }}>
            {["#ff5f57", "#febc2e", "#28c840"].map((dot) => (
              <View style={{ width: px(18), height: px(18), borderRadius: px(9), backgroundColor: dot }} />
            ))}
          </View>
          <View
            style={{
              flexGrow: 1,
              height: px(40),
              borderRadius: px(20),
              borderWidth: 1,
              borderColor: pillBorder,
              flexDirection: "row",
              alignItems: "center",
              justifyContent: "center",
              gap: px(12),
              backgroundColor: pillBg,
            }}
          >
            <Icon path={PATH_LOCK} size={24} color={lockColor} strokeWidth={2} />
            <Text style={textStyle(theme, px(24), 500, urlColor)}>{url}</Text>
          </View>
          <View style={{ width: px(80) }} />
        </View>
        <View style={{ height: 1, backgroundColor: dividerColor }} />
        <View style={{ flexGrow: 1, backgroundColor: viewportBg, overflow: "hidden" }}>{props.children}</View>
      </View>
    </View>
  );
}

export type PhoneFrameProps = Omit<BlockBase, "theme"> & {
  theme?: ChromeTheme | Partial<BlockTheme>;
  children?: JSX.Element;
};

export function PhoneFrame(props: PhoneFrameProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const { mode } = resolveChrome("PhoneFrame", props.theme);
  const dark = mode === "dark";
  const ambient = ambientStyle();
  const duration = durationOf("PhoneFrame", props.durationInFrames);
  const height = Math.round(config.height * 0.82);
  const width = Math.round(height * (9 / 19.5));
  const bezel = Math.round(width * 0.035);
  const notchWidth = Math.round(width * 0.3);
  const notchHeight = Math.round(width * 0.085);
  const bezelBg = dark ? "#0b0f19" : "#e2e8f0";
  const borderColor = dark ? "rgba(255, 255, 255, 0.12)" : "rgba(15, 23, 42, 0.16)";
  const screenBg = dark
    ? "#090d16"
    : ambient !== null && luminanceOf(ambient.palette.surface) > 0.5
      ? ambient.palette.surface
      : "#ffffff";
  const notchBg = dark ? "#000000" : "#0f172a";
  const shadow = dark
    ? `0 ${Math.round(height * 0.04)}px ${Math.round(height * 0.09)}px rgba(0, 0, 0, 0.55)`
    : `0 ${Math.round(height * 0.03)}px ${Math.round(height * 0.07)}px rgba(15, 23, 42, 0.18)`;
  return (
    <View
      style={{
        width,
        height,
        padding: bezel,
        borderRadius: Math.round(width * 0.15),
        backgroundColor: bezelBg,
        borderWidth: 2,
        borderColor,
        boxShadow: shadow,
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * Math.round(height * 0.05)}px)`,
        ...props.style,
      }}
    >
      <View
        style={{
          flexGrow: 1,
          borderRadius: Math.round(width * 0.12),
          overflow: "hidden",
          backgroundColor: screenBg,
        }}
      >
        {props.children}
      </View>
      <View
        style={{
          position: "absolute",
          top: bezel + Math.round(width * 0.04),
          left: Math.round((width - notchWidth) / 2),
          width: notchWidth,
          height: notchHeight,
          borderRadius: Math.round(notchHeight / 2),
          backgroundColor: notchBg,
        }}
      />
    </View>
  );
}

export type LaptopFrameProps = BlockBase & { children?: JSX.Element };

export function LaptopFrame(props: LaptopFrameProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("LaptopFrame", props.theme);
  const duration = durationOf("LaptopFrame", props.durationInFrames);
  return (
    <View
      style={{
        width: Math.round(config.width * 0.74),
        alignItems: "center",
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * px(50)}px)`,
        ...props.style,
      }}
    >
      <View
        style={{
          width: "88%",
          aspectRatio: 1.6,
          padding: px(16),
          borderRadius: px(26),
          borderWidth: 2,
          borderColor: tint(theme.foreground, 0.22),
          backgroundColor: "#0a0a0c",
          boxShadow: `0 ${px(30)}px ${px(70)}px rgba(0, 0, 0, 0.5)`,
        }}
      >
        <View style={{ flexGrow: 1, borderRadius: px(12), overflow: "hidden", backgroundColor: theme.background }}>
          {props.children}
        </View>
      </View>
      <View
        style={{
          width: "100%",
          height: px(26),
          borderBottomLeftRadius: px(18),
          borderBottomRightRadius: px(18),
          backgroundColor: tint(theme.foreground, 0.28),
          alignItems: "center",
        }}
      >
        <View
          style={{
            width: "16%",
            height: px(8),
            borderBottomLeftRadius: px(6),
            borderBottomRightRadius: px(6),
            backgroundColor: "#0a0a0c",
          }}
        />
      </View>
    </View>
  );
}

export type CursorProps = BlockBase & { path: CursorPoint[]; clicks?: number[]; size?: number; color?: string };

export function Cursor(props: CursorProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Cursor", props.theme);
  const path = validatePath("Cursor", props.path);
  const clicks = (props.clicks ?? []).map((frame, index) => numberOf("Cursor", `clicks[${index}]`, frame, 0, Infinity));
  const size = px(numberOf("Cursor", "size", props.size ?? 44, 1, Infinity));
  const color = props.color ?? "#ffffff";
  rgbaOf("Cursor", "color", color);
  const duration = durationOf("Cursor", props.durationInFrames);
  const origins = clicks.map((clickFrame) => positionAt(path, clickFrame));
  let arrowShape: Path2D | null = null;
  return (
    <Overlay
      style={{ opacity: leave(parent.frame(), duration) }}
      draw={(context) => {
        const frame = parent.frame();
        clicks.forEach((clickFrame, index) => {
          const age = frame - clickFrame;
          if (age < 0 || age > RIPPLE_FRAMES) return;
          const progress = age / RIPPLE_FRAMES;
          const origin = origins[index];
          context.beginPath();
          context.arc(origin.x, origin.y, px(18) + px(60) * Easing.out(Easing.cubic)(progress), 0, Math.PI * 2);
          context.strokeStyle = tint(theme.accent, 1 - progress);
          context.lineWidth = px(5);
          context.stroke();
        });
        const at = positionAt(path, frame);
        context.save();
        context.translate(at.x, at.y);
        context.scale(size / 24, size / 24);
        context.fillStyle = color;
        context.strokeStyle = "#0f172a";
        context.lineWidth = 1.6;
        context.lineJoin = "round";
        const arrow = (arrowShape ??= new Path2D(PATH_CURSOR));
        context.fill(arrow);
        context.stroke(arrow);
        context.restore();
      }}
    />
  );
}

export type ConnectorProps = BlockBase & {
  from: ConnectorPoint;
  to: ConnectorPoint;
  bend?: number;
  drawFrames?: number;
  delay?: number;
  color?: string;
  width?: number;
  arrow?: boolean;
};

export function Connector(props: ConnectorProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Connector", props.theme);
  const from = pointOf("Connector", "from", props.from);
  const to = pointOf("Connector", "to", props.to);
  const bend = numberOf("Connector", "bend", props.bend ?? 0.2, -1, 1);
  const drawFrames = numberOf("Connector", "drawFrames", props.drawFrames ?? 30, 1, Infinity);
  const delay = numberOf("Connector", "delay", props.delay ?? 0, 0, Infinity);
  const lineWidth = px(numberOf("Connector", "width", props.width ?? 4, 0.5, Infinity));
  const color = props.color ?? theme.accent;
  rgbaOf("Connector", "color", color);
  const arrow = props.arrow ?? true;
  const duration = durationOf("Connector", props.durationInFrames);
  const control: ConnectorPoint = {
    x: (from.x + to.x) / 2 - (to.y - from.y) * bend,
    y: (from.y + to.y) / 2 + (to.x - from.x) * bend,
  };
  const curve = (t: number): ConnectorPoint => {
    const u = 1 - t;
    return {
      x: u * u * from.x + 2 * u * t * control.x + t * t * to.x,
      y: u * u * from.y + 2 * u * t * control.y + t * t * to.y,
    };
  };
  const reach = Math.hypot(to.x - control.x, to.y - control.y) || 1;
  const heading = { x: (to.x - control.x) / reach, y: (to.y - control.y) / reach };
  const head = px(26);
  const tip = [
    { x: to.x - heading.x * head - heading.y * head * 0.5, y: to.y - heading.y * head + heading.x * head * 0.5 },
    { x: to.x - heading.x * head + heading.y * head * 0.5, y: to.y - heading.y * head - heading.x * head * 0.5 },
  ];
  return (
    <Overlay
      style={{ opacity: leave(parent.frame(), duration) }}
      draw={(context) => {
        const progress = ramp(parent.frame(), delay, drawFrames);
        context.fillStyle = color;
        context.strokeStyle = color;
        context.lineWidth = lineWidth;
        context.lineCap = "round";
        context.beginPath();
        context.moveTo(from.x, from.y);
        for (let step = 1; step <= 48; step++) {
          const point = curve((progress * step) / 48);
          context.lineTo(point.x, point.y);
        }
        context.stroke();
        context.beginPath();
        context.arc(from.x, from.y, lineWidth * 1.6, 0, Math.PI * 2);
        context.fill();
        if (arrow) {
          context.globalAlpha = ramp(progress, 0.9, 0.1);
          context.beginPath();
          context.moveTo(to.x, to.y);
          context.lineTo(tip[0].x, tip[0].y);
          context.lineTo(tip[1].x, tip[1].y);
          context.closePath();
          context.fill();
          context.globalAlpha = 1;
        }
      }}
    />
  );
}

export type WatermarkProps = BlockBase & {
  text?: string;
  src?: string;
  corner?: "top-left" | "top-right" | "bottom-left" | "bottom-right";
  opacity?: number;
};

export function Watermark(props: WatermarkProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Watermark", props.theme);
  if ((props.text === undefined) === (props.src === undefined)) fail("Watermark", "give exactly one of text or src");
  const opacity = numberOf("Watermark", "opacity", props.opacity ?? 0.7, 0, 1);
  const duration = durationOf("Watermark", props.durationInFrames);
  const corner = props.corner ?? "bottom-right";
  const vertical = corner.startsWith("top") ? { top: px(72) } : { bottom: px(72) };
  const horizontal = corner.endsWith("left") ? { left: px(72) } : { right: px(72) };
  return (
    <View
      style={{
        position: "absolute",
        ...vertical,
        ...horizontal,
        opacity: opacity * presence(parent.frame(), duration),
        ...props.style,
      }}
    >
      {props.text === undefined ? (
        <Image src={textOf("Watermark", "src", props.src)} style={{ width: px(160), height: px(56), objectFit: "contain" }} />
      ) : (
        <Text style={{ ...textStyle(theme, px(30), 700, theme.foreground), letterSpacing: px(2) }}>
          {textOf("Watermark", "text", props.text)}
        </Text>
      )}
    </View>
  );
}

const SAFE_INSETS: Record<SafeAreaFormat, { top: number; bottom: number; side: number }> = {
  reels: { top: 0.14, bottom: 0.22, side: 0.07 },
  landscape: { top: 0.05, bottom: 0.05, side: 0.05 },
  square: { top: 0.06, bottom: 0.06, side: 0.06 },
};

export type SafeAreaProps = {
  format: SafeAreaFormat;
  guides?: boolean;
  children?: JSX.Element;
  theme?: Partial<BlockTheme>;
  style?: ViewStyle;
};

export function SafeArea(props: SafeAreaProps) {
  const config = ConfigContext();
  const theme = resolveTheme("SafeArea", props.theme);
  const insets = SAFE_INSETS[props.format];
  if (insets === undefined) fail("SafeArea", `format must be reels, landscape or square; got ${describe(props.format)}`);
  return (
    <View
      style={{
        position: "absolute",
        left: insets.side * config.width,
        right: insets.side * config.width,
        top: insets.top * config.height,
        bottom: insets.bottom * config.height,
        ...(props.guides === true
          ? { borderWidth: 2, borderStyle: "dashed", borderColor: tint(theme.accent, 0.9) }
          : {}),
        ...props.style,
      }}
    >
      {props.children}
    </View>
  );
}

export type BadgeProps = BlockBase & { label: string; tone?: "accent" | "neutral" | "success" | "warning" };

export function Badge(props: BadgeProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Badge", props.theme);
  const label = textOf("Badge", "label", props.label);
  const tone = props.tone ?? "accent";
  if (!["accent", "neutral", "success", "warning"].includes(tone)) {
    fail("Badge", `tone must be accent, neutral, success or warning; got ${describe(tone)}`);
  }
  const fill = tone === "neutral" ? tint(theme.foreground, 0.14) : tone === "success" ? "#34d399" : tone === "warning" ? "#fbbf24" : theme.accent;
  const text = tone === "neutral" ? theme.foreground : theme.background;
  const duration = durationOf("Badge", props.durationInFrames);
  return (
    <View
      style={{
        alignSelf: "center",
        paddingHorizontal: px(26),
        paddingVertical: px(10),
        borderRadius: px(999),
        backgroundColor: fill,
        opacity: ramp(parent.frame(), 0, 8) * leave(parent.frame(), duration),
        transform: `scale(${Math.max(0, pop(parent.frame(), config.fps))})`,
        ...props.style,
      }}
    >
      <Text style={{ ...textStyle(theme, px(30), 700, text), letterSpacing: px(1) }}>{label}</Text>
    </View>
  );
}

export type MilestonesProps = BlockBase & {
  items: MilestoneItem[];
  orientation?: "vertical" | "horizontal";
  stagger?: number;
};

export function Milestones(props: MilestonesProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Milestones", props.theme);
  const items = listOf("Milestones", "items", props.items).map((item, index) => ({
    label: textOf("Milestones", `items[${index}].label`, item.label),
    detail: item.detail === undefined ? undefined : textOf("Milestones", `items[${index}].detail`, item.detail),
    time: item.time === undefined ? undefined : textOf("Milestones", `items[${index}].time`, item.time),
  }));
  const stagger = numberOf("Milestones", "stagger", props.stagger ?? 14, 0, Infinity);
  const duration = durationOf("Milestones", props.durationInFrames);
  const node = px(30);
  const gap = px(44);
  const count = items.length;
  const horizontal = props.orientation === "horizontal";
  if (count > (horizontal ? 6 : 5)) {
    fail("Milestones", `${horizontal ? "horizontal" : "vertical"} milestone lists take at most ${horizontal ? 6 : 5} items; got ${count}`);
  }
  if (horizontal) {
    const reach = 100 / (2 * count);
    return (
      <View style={{ width: px(1500), maxWidth: "92%", opacity: leave(parent.frame(), duration), ...props.style }}>
        <View style={{ position: "absolute", top: node / 2 - px(2), height: px(4), left: `${reach}%`, right: `${reach}%`, backgroundColor: tint(theme.accent, 0.35), transform: `scaleX(${ramp(parent.frame(), 0, 30 + count * stagger)})`, transformOrigin: "left" }} />
        <View style={{ flexDirection: "row" }}>
          {items.map((item, index) => {
            const at = index * stagger;
            return (
              <View style={{ flexGrow: 1, flexBasis: 0, alignItems: "center", gap: px(18), opacity: ramp(parent.frame(), at, 14) }}>
                <View style={{ width: node, height: node, borderRadius: node / 2, backgroundColor: theme.accent, transform: `scale(${Math.max(0, pop(parent.frame(), config.fps, at))})` }} />
                {item.time === undefined ? null : <Text style={textStyle(theme, px(26), 700, theme.accent)}>{item.time}</Text>}
                <Text style={{ ...textStyle(theme, px(38), 700, theme.foreground), textAlign: "center" }}>{item.label}</Text>
                {item.detail === undefined ? null : <Text style={{ ...textStyle(theme, px(26), 500, tint(theme.foreground, 0.7)), textAlign: "center" }}>{item.detail}</Text>}
              </View>
            );
          })}
        </View>
      </View>
    );
  }
  return (
    <View style={{ width: px(900), maxWidth: "90%", opacity: leave(parent.frame(), duration), ...props.style }}>
      {items.map((item, index) => {
        const at = index * stagger;
        const last = index === count - 1;
        return (
          <View
            style={{
              flexDirection: "row",
              gap: px(34),
              paddingBottom: last ? 0 : gap,
              opacity: ramp(parent.frame(), at, 14),
              transform: `translateX(${(1 - ramp(parent.frame(), at, 14)) * px(-40)}px)`,
            }}
          >
            <View style={{ width: node, position: "relative", alignItems: "center" }}>
              <View style={{ width: node, height: node, borderRadius: node / 2, backgroundColor: theme.accent, transform: `scale(${Math.max(0, pop(parent.frame(), config.fps, at))})` }} />
              {last ? null : (
                <View style={{ position: "absolute", top: node, bottom: -gap, width: px(4), backgroundColor: tint(theme.accent, 0.35), transform: `scaleY(${ramp(parent.frame(), at + 8, 18)})`, transformOrigin: "top" }} />
              )}
            </View>
            <View style={{ flexGrow: 1, gap: px(6) }}>
              {item.time === undefined ? null : <Text style={textStyle(theme, px(26), 700, theme.accent)}>{item.time}</Text>}
              <Text style={textStyle(theme, px(40), 700, theme.foreground)}>{item.label}</Text>
              {item.detail === undefined ? null : <Text style={textStyle(theme, px(28), 500, tint(theme.foreground, 0.7))}>{item.detail}</Text>}
            </View>
          </View>
        );
      })}
    </View>
  );
}

export type ComparisonProps = BlockBase & {
  before: JSX.Element;
  after: JSX.Element;
  labels?: [string, string];
  split?: Animatable<number>;
};

export function Comparison(props: ComparisonProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Comparison", props.theme);
  const duration = durationOf("Comparison", props.durationInFrames);
  const labels = props.labels ?? ["Before", "After"];
  const splitAt = (): number => {
    const value =
      typeof props.split === "function" ? props.split(parent.frame()) : (props.split ?? 0.5 + 0.36 * Math.sin((parent.frame() * Math.PI) / 60));
    return numberOf("Comparison", "split", value, 0, 1);
  };
  return (
    <View
      style={{
        position: "relative",
        overflow: "hidden",
        width: "100%",
        height: "100%",
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      <View style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0 }}>{props.after}</View>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          right: 0,
          bottom: 0,
          clipPath: `inset(0 ${(1 - splitAt()) * 100}% 0 0)`,
        }}
      >
        {props.before}
      </View>
      <View
        style={{
          position: "absolute",
          top: 0,
          bottom: 0,
          left: formatPercent(splitAt() * 100),
          width: px(4),
          marginLeft: -px(2),
          backgroundColor: theme.foreground,
        }}
      >
        <View
          style={{
            position: "absolute",
            top: "50%",
            left: -px(32),
            width: px(64),
            height: px(64),
            marginTop: -px(32),
            borderRadius: px(32),
            backgroundColor: theme.foreground,
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <Icon path="M9.5 7L4.5 12l5 5M14.5 7l5 5-5 5" size={40} color={theme.background} strokeWidth={2.4} />
        </View>
      </View>
      <View
        style={{
          position: "absolute",
          top: px(48),
          left: px(48),
          paddingHorizontal: px(24),
          paddingVertical: px(10),
          borderRadius: px(999),
          backgroundColor: tint(theme.background, 0.8),
          opacity: ramp(parent.frame(), 0, 14),
        }}
      >
        <Text style={textStyle(theme, px(28), 700, theme.foreground)}>{labels[0]}</Text>
      </View>
      <View
        style={{
          position: "absolute",
          top: px(48),
          right: px(48),
          paddingHorizontal: px(24),
          paddingVertical: px(10),
          borderRadius: px(999),
          backgroundColor: tint(theme.background, 0.8),
          opacity: ramp(parent.frame(), 0, 14),
        }}
      >
        <Text style={textStyle(theme, px(28), 700, theme.foreground)}>{labels[1]}</Text>
      </View>
    </View>
  );
}

export type StatCardProps = BlockBase & {
  value: number;
  label: string;
  kicker?: string;
  footnote?: string;
  accentRule?: boolean;
  prefix?: string;
  suffix?: string;
  decimals?: number;
  countFrames?: number;
};

export function StatCard(props: StatCardProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const ambient = ambientStyle();
  const theme = resolveTheme("StatCard", props.theme);
  const value = numberOf("StatCard", "value", props.value, -Infinity, Infinity);
  const label = textOf("StatCard", "label", props.label);
  const kicker = props.kicker === undefined ? undefined : textOf("StatCard", "kicker", props.kicker);
  const footnote = props.footnote === undefined ? undefined : textOf("StatCard", "footnote", props.footnote);
  const showAccentRule = props.accentRule ?? true;
  const prefix = props.prefix ?? "";
  const suffix = props.suffix ?? "";
  const decimals = numberOf("StatCard", "decimals", props.decimals ?? 0, 0, 10);
  const countFrames = numberOf("StatCard", "countFrames", props.countFrames ?? 48, 1, Infinity);
  const duration = durationOf("StatCard", props.durationInFrames);
  const magnitude = (): number => value * ramp(parent.frame(), 4, countFrames);
  const shown = (): string => {
    const current = magnitude();
    return `${current < 0 ? "-" : ""}${prefix}${formatCount(Math.abs(current), decimals)}${suffix}`;
  };
  const defaultWidth = px(560);
  const defaultPad = px(44);
  const styleWidth =
    typeof props.style?.width === "number" && Number.isFinite(props.style.width) && props.style.width > 0
      ? props.style.width
      : defaultWidth;
  const compact = styleWidth < defaultWidth;
  const cardPad = compact ? Math.min(defaultPad, Math.round(styleWidth * 0.1)) : defaultPad;
  const finiteNumber = (candidate: unknown): number | undefined =>
    typeof candidate === "number" && Number.isFinite(candidate) ? candidate : undefined;
  const padX = finiteNumber(props.style?.paddingHorizontal) ?? finiteNumber(props.style?.padding) ?? cardPad;
  const padLeft = finiteNumber(props.style?.paddingLeft) ?? padX;
  const padRight = finiteNumber(props.style?.paddingRight) ?? padX;
  const innerWidth = Math.max(1, styleWidth - padLeft - padRight);
  const finalLength = `${value < 0 ? "-" : ""}${prefix}${formatCount(Math.abs(value), decimals)}${suffix}`.length;
  const maxNumeral = compact ? Math.min(px(116), Math.round(innerWidth * 0.45)) : px(116);
  const numeralSize = fittedSize(maxNumeral, finalLength, compact ? Math.round(innerWidth * 0.88) : innerWidth);
  const labelSize = compact ? Math.min(px(34), Math.max(14, Math.round(numeralSize * 0.52))) : px(34);
  const kickerSize = compact ? Math.max(12, Math.round(labelSize * 0.65)) : Math.max(px(22), Math.round(labelSize * 0.65));
  const footnoteSize = compact ? Math.max(12, Math.round(labelSize * 0.7)) : Math.max(px(22), Math.round(labelSize * 0.7));
  const cardMinHeight =
    typeof props.style?.height === "number" && Number.isFinite(props.style.height)
      ? Math.min(px(280), props.style.height)
      : px(280);
  const flat =
    ambient !== null &&
    (ambient.surface.shadow === "none" ||
      ambient.surface.shadow === "0 0 0 transparent" ||
      ambient.register === "editorial");
  const cardSurface: ViewStyle =
    ambient !== null
      ? {
          backgroundColor: props.theme?.background ?? ambient.palette.surface,
          borderRadius: px(ambient.surface.radiusMd),
          borderWidth: Math.max(1, ambient.surface.borderWidth),
          borderColor: ambient.palette.border,
          ...(flat ? {} : { boxShadow: ambient.surface.shadow }),
        }
      : surface(theme, px(30), px(26));
  const accentHeight =
    ambient !== null
      ? Math.max(2, Math.min(px(8), px(ambient.surface.accentRuleWidth)))
      : px(compact ? 4 : 6);
  const mutedColor = ambient !== null ? ambient.palette.inkMuted : tint(theme.foreground, 0.72);
  const bodyFont = ambient !== null ? ambient.typography.bodyFamily : theme.fontFamily;
  const monoFont = ambient !== null ? ambient.typography.monoFamily : theme.fontFamily;
  return (
    <View
      style={{
        width: defaultWidth,
        maxWidth: "90%",
        minHeight: cardMinHeight,
        justifyContent: "center",
        ...cardSurface,
        padding: cardPad,
        gap: compact ? Math.min(px(10), Math.round(cardPad * 0.45)) : px(10),
        overflow: "hidden",
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * px(40)}px)`,
        ...props.style,
      }}
    >
      {showAccentRule ? (
        <View
          style={{ position: "absolute", left: 0, right: 0, top: 0, height: accentHeight, backgroundColor: theme.accent }}
        />
      ) : null}
      {kicker === undefined ? null : (
        <Text
          style={{
            fontFamily: monoFont,
            fontSize: kickerSize,
            fontWeight: 600,
            color: mutedColor,
            letterSpacing: Math.max(1, Math.round(kickerSize * 0.1)),
            textTransform: "uppercase",
          }}
        >
          {kicker}
        </Text>
      )}
      <Text style={textStyle(theme, numeralSize, 800, theme.foreground)}>{shown()}</Text>
      <Text
        style={{
          fontFamily: bodyFont,
          fontSize: labelSize,
          fontWeight: 500,
          color: mutedColor,
          lineHeight: Math.round(labelSize * 1.2),
        }}
      >
        {label}
      </Text>
      {footnote === undefined ? null : (
        <Text
          style={{
            fontFamily: bodyFont,
            fontSize: footnoteSize,
            fontWeight: 400,
            color: mutedColor,
            lineHeight: Math.round(footnoteSize * 1.3),
          }}
        >
          {footnote}
        </Text>
      )}
    </View>
  );
}

function initialsOf(name: string): string {
  return name
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((word) => word.charAt(0).toUpperCase())
    .join("");
}

export type TestimonialProps = BlockBase & {
  quote: string;
  name: string;
  role?: string;
  avatar?: string;
  rating?: number;
};

export function Testimonial(props: TestimonialProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Testimonial", props.theme);
  const quote = textOf("Testimonial", "quote", props.quote);
  const name = textOf("Testimonial", "name", props.name);
  const role = props.role === undefined ? undefined : textOf("Testimonial", "role", props.role);
  const avatar = props.avatar === undefined ? undefined : textOf("Testimonial", "avatar", props.avatar);
  const rating = numberOf("Testimonial", "rating", props.rating ?? 5, 0, 5);
  const duration = durationOf("Testimonial", props.durationInFrames);
  const avatarSize = px(84);
  return (
    <View
      style={{
        width: px(820),
        maxWidth: "90%",
        ...surface(theme, px(32), px(28)),
        padding: px(52),
        gap: px(26),
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * px(40)}px)`,
        ...props.style,
      }}
    >
      <View style={{ flexDirection: "row", gap: px(12) }}>
        {[0, 1, 2, 3, 4].map((star) => (
          <Icon
            path={PATH_STAR}
            size={40}
            color={star < rating ? theme.accent : tint(theme.foreground, 0.2)}
            filled
          />
        ))}
      </View>
      <Text style={{ ...textStyle(theme, px(44), 500, theme.foreground), lineHeight: px(64) }}>
        {`“${quote}”`}
      </Text>
      <View style={{ flexDirection: "row", alignItems: "center", gap: px(20) }}>
        {avatar === undefined ? (
          <View
            style={{
              width: avatarSize,
              height: avatarSize,
              borderRadius: avatarSize / 2,
              backgroundColor: theme.accent,
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <Text style={textStyle(theme, px(38), 700, theme.background)}>{initialsOf(name)}</Text>
          </View>
        ) : (
          <Image
            src={avatar}
            style={{ width: avatarSize, height: avatarSize, borderRadius: avatarSize / 2, objectFit: "cover" }}
          />
        )}
        <View style={{ gap: px(4) }}>
          <Text style={textStyle(theme, px(36), 700, theme.foreground)}>{name}</Text>
          {role === undefined ? null : (
            <Text style={textStyle(theme, px(28), 500, tint(theme.foreground, 0.7))}>{role}</Text>
          )}
        </View>
      </View>
    </View>
  );
}

export type SocialPostProps = BlockBase & {
  name: string;
  handle: string;
  body: string;
  avatar?: string;
  image?: string;
  likes?: number;
  time?: string;
};

export function SocialPost(props: SocialPostProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("SocialPost", props.theme);
  const name = textOf("SocialPost", "name", props.name);
  const handle = textOf("SocialPost", "handle", props.handle);
  const body = textOf("SocialPost", "body", props.body);
  const avatar = props.avatar === undefined ? undefined : textOf("SocialPost", "avatar", props.avatar);
  const image = props.image === undefined ? undefined : textOf("SocialPost", "image", props.image);
  const time = props.time === undefined ? undefined : textOf("SocialPost", "time", props.time);
  const likes = props.likes === undefined ? undefined : numberOf("SocialPost", "likes", props.likes, 0, Infinity);
  const duration = durationOf("SocialPost", props.durationInFrames);
  const avatarSize = px(84);
  return (
    <View
      style={{
        width: px(820),
        maxWidth: "92%",
        ...surface(theme, px(32), px(28)),
        padding: px(44),
        gap: px(24),
        opacity: presence(parent.frame(), duration),
        transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * px(40)}px)`,
        ...props.style,
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: px(22) }}>
        {avatar === undefined ? (
          <View
            style={{
              width: avatarSize,
              height: avatarSize,
              borderRadius: avatarSize / 2,
              backgroundColor: theme.accent,
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <Text style={textStyle(theme, px(36), 700, theme.background)}>{initialsOf(name)}</Text>
          </View>
        ) : (
          <Image
            src={avatar}
            style={{ width: avatarSize, height: avatarSize, borderRadius: avatarSize / 2, objectFit: "cover" }}
          />
        )}
        <View style={{ flexGrow: 1, gap: px(2) }}>
          <Text style={textStyle(theme, px(38), 700, theme.foreground)}>{name}</Text>
          <Text style={textStyle(theme, px(28), 500, tint(theme.foreground, 0.6))}>
            {time === undefined ? handle : `${handle} · ${time}`}
          </Text>
        </View>
      </View>
      <Text style={{ ...textStyle(theme, px(40), 500, theme.foreground), lineHeight: px(56) }}>{body}</Text>
      {image === undefined ? null : (
        <Image src={image} style={{ width: "100%", height: px(420), borderRadius: px(24), objectFit: "cover" }} />
      )}
      <View style={{ flexDirection: "row", alignItems: "center", gap: px(36) }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: px(12) }}>
          <Icon path={PATH_HEART} size={44} color="#f43f5e" filled />
          {likes === undefined ? null : (
            <Text style={textStyle(theme, px(32), 600, theme.foreground)}>
              {formatCount(likes * ramp(parent.frame(), 10, 40), 0)}
            </Text>
          )}
        </View>
        <Icon path={PATH_COMMENT} size={44} color={tint(theme.foreground, 0.7)} strokeWidth={2} />
        <Icon path={PATH_SHARE} size={44} color={tint(theme.foreground, 0.7)} strokeWidth={2} />
      </View>
    </View>
  );
}

export type ChatProps = BlockBase & { messages: ChatMessage[]; interval?: number; typing?: number };

type ChatEntry = { from: "me" | "them"; text: string; typingAt: number; shownAt: number };

function scheduleOf(messages: ChatMessage[], interval: number, typing: number): ChatEntry[] {
  let cursor = 0;
  return messages.map((message) => {
    const typingAt = cursor;
    const shownAt = message.from === "them" ? cursor + typing : cursor;
    cursor = shownAt + interval;
    return { ...message, typingAt, shownAt };
  });
}

export function Chat(props: ChatProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Chat", props.theme);
  const messages = listOf("Chat", "messages", props.messages).map((message, index) => {
    if (message.from !== "me" && message.from !== "them") {
      fail("Chat", `messages[${index}].from must be me or them; got ${describe(message.from)}`);
    }
    return { from: message.from, text: textOf("Chat", `messages[${index}].text`, message.text) };
  });
  const interval = numberOf("Chat", "interval", props.interval ?? 40, 0, Infinity);
  const typing = numberOf("Chat", "typing", props.typing ?? 22, 0, Infinity);
  const schedule = scheduleOf(messages, interval, typing);
  const duration = durationOf("Chat", props.durationInFrames);
  const shown = (): ChatEntry[] => schedule.filter((entry) => entry.shownAt <= parent.frame());
  const typingNow = (): ChatEntry | undefined =>
    schedule.find((entry) => entry.from === "them" && entry.typingAt <= parent.frame() && parent.frame() < entry.shownAt);
  return (
    <View
      style={{
        width: px(760),
        maxWidth: "92%",
        height: px(860),
        maxHeight: "92%",
        justifyContent: "flex-end",
        overflow: "hidden",
        gap: px(18),
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      <Each of={shown()} key="index">
        {(entry) => (
          <View
            style={{
              alignSelf: entry().from === "me" ? "flex-end" : "flex-start",
              maxWidth: "78%",
              paddingHorizontal: px(32),
              paddingVertical: px(20),
              borderRadius: px(34),
              backgroundColor: entry().from === "me" ? theme.accent : tint(theme.foreground, 0.12),
              opacity: ramp(parent.frame(), entry().shownAt, 12),
              transform: `translateY(${(1 - rise(parent.frame(), config.fps, entry().shownAt)) * px(24)}px)`,
            }}
          >
            <Text
              style={textStyle(
                theme,
                px(38),
                500,
                entry().from === "me" ? theme.background : theme.foreground,
              )}
            >
              {entry().text}
            </Text>
          </View>
        )}
      </Each>
      {typingNow() === undefined ? null : (
        <View
          style={{
            alignSelf: "flex-start",
            flexDirection: "row",
            gap: px(10),
            paddingHorizontal: px(30),
            paddingVertical: px(24),
            borderRadius: px(34),
            backgroundColor: tint(theme.foreground, 0.12),
          }}
        >
          {[0, 1, 2].map((dot) => (
            <View
              style={{
                width: px(16),
                height: px(16),
                borderRadius: px(8),
                backgroundColor: tint(theme.foreground, 0.7),
                transform: `translateY(${-Math.max(0, Math.sin(parent.frame() * 0.35 - dot * 0.9)) * px(10)}px)`,
              }}
            />
          ))}
        </View>
      )}
    </View>
  );
}

export type NotificationProps = BlockBase & { title: string; body?: string; app?: string };

export function Notification(props: NotificationProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Notification", props.theme);
  const title = textOf("Notification", "title", props.title);
  const body = props.body === undefined ? undefined : textOf("Notification", "body", props.body);
  const app = props.app === undefined ? "" : textOf("Notification", "app", props.app);
  const duration = durationOf("Notification", props.durationInFrames);
  const initial = (app === "" ? title : app).charAt(0).toUpperCase();
  return (
    <View style={{ position: "absolute", left: 0, right: 0, top: px(96), alignItems: "center", ...props.style }}>
      <View
        style={{
          width: px(820),
          maxWidth: "92%",
          flexDirection: "row",
          alignItems: "center",
          gap: px(26),
          padding: px(28),
          ...surface(theme, px(36), px(24)),
          backgroundColor: tint(theme.background, 0.94),
          opacity: presence(parent.frame(), duration),
          transform: `translateY(${(1 - rise(parent.frame(), config.fps)) * -px(180)}px)`,
        }}
      >
        <View
          style={{
            width: px(96),
            height: px(96),
            borderRadius: px(24),
            backgroundColor: theme.accent,
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <Text style={textStyle(theme, px(56), 800, theme.background)}>{initial}</Text>
        </View>
        <View style={{ flexGrow: 1, flexShrink: 1, gap: px(6) }}>
          {app === "" ? null : <Text style={textStyle(theme, px(28), 600, tint(theme.foreground, 0.6))}>{app}</Text>}
          <Text style={textStyle(theme, px(38), 700, theme.foreground)}>{title}</Text>
          {body === undefined ? null : (
            <Text style={textStyle(theme, px(30), 500, tint(theme.foreground, 0.75))}>{body}</Text>
          )}
        </View>
      </View>
    </View>
  );
}

export type EndScreenProps = BlockBase & {
  title: string;
  subtitle?: string;
  actions?: string[];
  logo?: string;
};

export function EndScreen(props: EndScreenProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("EndScreen", props.theme);
  const words = wordsOf("EndScreen", "title", props.title);
  const subtitle = props.subtitle === undefined ? undefined : textOf("EndScreen", "subtitle", props.subtitle);
  const actions = (props.actions ?? []).map((label, index) => textOf("EndScreen", `actions[${index}]`, label));
  const logo = props.logo === undefined ? undefined : textOf("EndScreen", "logo", props.logo);
  const duration = durationOf("EndScreen", props.durationInFrames);
  const size = px(104);
  return (
    <View
      style={{
        width: "100%",
        height: "100%",
        alignItems: "center",
        justifyContent: "center",
        gap: px(34),
        paddingHorizontal: px(160),
        backgroundImage: `radial-gradient(circle at 50% 42%, ${tint(theme.accent, 0.22)} 0%, rgba(0, 0, 0, 0) 62%)`,
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      {logo === undefined ? null : (
        <Image src={logo} style={{ width: px(180), height: px(180), objectFit: "contain", opacity: ramp(parent.frame(), 0, 16) }} />
      )}
      <WordFlow
        words={words}
        size={size}
        mode="mask"
        start={6}
        step={3}
        align="center"
        gap={Math.round(size * 0.22)}
        style={{ ...textStyle(theme, size, 800, theme.foreground), textAlign: "center" }}
      />
      {subtitle === undefined ? null : (
        <Text
          style={{
            ...textStyle(theme, px(44), 500, tint(theme.foreground, 0.8)),
            textAlign: "center",
            opacity: ramp(parent.frame(), 22, 18),
          }}
        >
          {subtitle}
        </Text>
      )}
      {actions.length === 0 ? null : (
        <View style={{ flexDirection: "row", flexWrap: "wrap", justifyContent: "center", gap: px(24), marginTop: px(20) }}>
          {actions.map((label, index) => (
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: px(16),
                paddingHorizontal: px(40),
                paddingVertical: px(24),
                ...surface(theme, px(999), px(16)),
                opacity: ramp(parent.frame(), 30 + index * 6, 16),
                transform: `translateY(${(1 - ramp(parent.frame(), 30 + index * 6, 16)) * px(24)}px)`,
              }}
            >
              <View style={{ width: px(16), height: px(16), borderRadius: px(8), backgroundColor: theme.accent }} />
              <Text style={textStyle(theme, px(38), 600, theme.foreground)}>{label}</Text>
            </View>
          ))}
        </View>
      )}
    </View>
  );
}

export type LogoRevealProps = BlockBase & { name: string; tagline?: string; markPath?: string };

export function LogoReveal(props: LogoRevealProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("LogoReveal", props.theme);
  const name = textOf("LogoReveal", "name", props.name);
  const tagline = props.tagline === undefined ? undefined : textOf("LogoReveal", "tagline", props.tagline);
  const markPath = props.markPath === undefined ? PATH_SPARKLE : textOf("LogoReveal", "markPath", props.markPath);
  const duration = durationOf("LogoReveal", props.durationInFrames);
  const words = wordsOf("LogoReveal", "name", name);
  const size = fittedSize(px(150), Math.max(...words.map((word) => word.length)), config.width * 0.8);
  const markSize = px(210);
  return (
    <View
      style={{
        width: "100%",
        height: "100%",
        alignItems: "center",
        justifyContent: "center",
        gap: px(36),
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      <View
        style={{
          width: markSize,
          height: markSize,
          borderRadius: px(60),
          alignItems: "center",
          justifyContent: "center",
          backgroundImage: `linear-gradient(135deg, ${theme.accent} 0%, ${tint(theme.accent, 0.35)} 100%)`,
          boxShadow: `0 ${px(30)}px ${px(80)}px ${tint(theme.accent, 0.4)}`,
          transform: `scale(${0.3 + 0.7 * Math.max(0, pop(parent.frame(), config.fps))}) rotate(${(1 - rise(parent.frame(), config.fps)) * -120}deg)`,
        }}
      >
        <Icon path={markPath} size={130} color={theme.background} filled />
      </View>
      <WordFlow
        words={words}
        size={size}
        mode="mask"
        start={8}
        step={6}
        align="center"
        gap={Math.round(size * 0.22)}
        style={textStyle(theme, size, 800, theme.foreground)}
      />
      {tagline === undefined ? null : (
        <Text style={{ ...textStyle(theme, px(44), 500, tint(theme.foreground, 0.75)), opacity: ramp(parent.frame(), 30, 20) }}>
          {tagline}
        </Text>
      )}
    </View>
  );
}

export type SplitScreenProps = BlockBase & { left: JSX.Element; right: JSX.Element; ratio?: number };

export function SplitScreen(props: SplitScreenProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("SplitScreen", props.theme);
  const ratio = numberOf("SplitScreen", "ratio", props.ratio ?? 0.5, 0.05, 0.95);
  const duration = durationOf("SplitScreen", props.durationInFrames);
  const landscape = config.width >= config.height;
  const offset = (): number => (1 - rise(parent.frame(), config.fps)) * px(120);
  const panel = (side: number): string => (landscape ? `translateX(${side * offset()}px)` : `translateY(${side * offset()}px)`);
  return (
    <View
      style={{
        position: "relative",
        width: "100%",
        height: "100%",
        flexDirection: landscape ? "row" : "column",
        overflow: "hidden",
        opacity: leave(parent.frame(), duration),
        ...props.style,
      }}
    >
      <View style={{ flexGrow: ratio, flexBasis: 0, overflow: "hidden", transform: panel(-1) }}>{props.left}</View>
      <View style={{ flexGrow: 1 - ratio, flexBasis: 0, overflow: "hidden", transform: panel(1) }}>{props.right}</View>
      <View
        style={
          landscape
            ? {
                position: "absolute",
                top: 0,
                bottom: 0,
                left: formatPercent(ratio * 100),
                width: px(6),
                marginLeft: -px(3),
                backgroundColor: theme.accent,
                transform: `scaleY(${ramp(parent.frame(), 4, 24)})`,
              }
            : {
                position: "absolute",
                left: 0,
                right: 0,
                top: formatPercent(ratio * 100),
                height: px(6),
                marginTop: -px(3),
                backgroundColor: theme.accent,
                transform: `scaleX(${ramp(parent.frame(), 4, 24)})`,
              }
        }
      />
    </View>
  );
}

export type PictureInPictureProps = BlockBase & {
  children?: JSX.Element;
  corner?: "top-left" | "top-right" | "bottom-left" | "bottom-right";
  size?: number;
  inset?: number;
  aspect?: number;
};

export function PictureInPicture(props: PictureInPictureProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("PictureInPicture", props.theme);
  const duration = durationOf("PictureInPicture", props.durationInFrames);
  const share = numberOf("PictureInPicture", "size", props.size ?? 0.3, 0.05, 0.9);
  const aspect = numberOf("PictureInPicture", "aspect", props.aspect ?? 16 / 9, 0.1, 10);
  const inset = px(numberOf("PictureInPicture", "inset", props.inset ?? 72, 0, Infinity));
  const width = Math.round(config.width * share);
  const height = Math.round(width / aspect);
  const corner = props.corner ?? "bottom-right";
  const vertical = corner.startsWith("top") ? { top: inset } : { bottom: inset };
  const horizontal = corner.endsWith("left") ? { left: inset } : { right: inset };
  return (
    <View
      style={{
        position: "absolute",
        ...vertical,
        ...horizontal,
        width,
        height,
        borderRadius: px(28),
        borderWidth: 2,
        borderColor: tint(theme.foreground, 0.2),
        backgroundColor: theme.background,
        boxShadow: `0 ${px(24)}px ${px(60)}px rgba(0, 0, 0, 0.5)`,
        opacity: presence(parent.frame(), duration),
        transform: `scale(${0.9 + 0.1 * rise(parent.frame(), config.fps)})`,
        ...props.style,
      }}
    >
      <View style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, borderRadius: px(28), overflow: "hidden" }}>
        {props.children}
      </View>
    </View>
  );
}

export type MarqueeProps = BlockBase & { items: string[]; speed?: number; size?: number; weight?: number };

export function Marquee(props: MarqueeProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const theme = resolveTheme("Marquee", props.theme);
  const items = listOf("Marquee", "items", props.items).map((item, index) =>
    textOf("Marquee", `items[${index}]`, item),
  );
  const speed = px(numberOf("Marquee", "speed", props.speed ?? 4, 0, Infinity));
  const size = px(numberOf("Marquee", "size", props.size ?? 64, 1, Infinity));
  const weight = numberOf("Marquee", "weight", props.weight ?? 700, 100, 900);
  const duration = durationOf("Marquee", props.durationInFrames);
  const segments = items.flatMap((item) => [item, "•"]);
  const gap = size * 0.45;
  let advances: number[] | null = null;
  return (
    <Canvas
      style={{ width: "100%", height: Math.round(size * 1.7), opacity: leave(parent.frame(), duration), ...props.style }}
      draw={(context, canvas) => {
        context.font = `${weight} ${size}px ${theme.fontFamily}`;
        context.textBaseline = "middle";
        const widths = (advances ??= segments.map((segment) => context.measureText(segment).width + gap));
        const cycle = Math.max(1, widths.reduce((sum, value) => sum + value, 0));
        const offset = (parent.frame() * speed) % cycle;
        for (let base = -offset; base < canvas.width; base += cycle) {
          let x = base;
          segments.forEach((segment, index) => {
            context.fillStyle = index % 2 === 0 ? theme.foreground : theme.accent;
            context.fillText(segment, x, canvas.height / 2);
            x += widths[index];
          });
        }
        const fade = canvas.width * 0.14;
        context.globalCompositeOperation = "destination-out";
        const left = context.createLinearGradient(0, 0, fade, 0);
        left.addColorStop(0, "rgba(0, 0, 0, 1)");
        left.addColorStop(1, "rgba(0, 0, 0, 0)");
        context.fillStyle = left;
        context.fillRect(0, 0, fade, canvas.height);
        const right = context.createLinearGradient(canvas.width - fade, 0, canvas.width, 0);
        right.addColorStop(0, "rgba(0, 0, 0, 0)");
        right.addColorStop(1, "rgba(0, 0, 0, 1)");
        context.fillStyle = right;
        context.fillRect(canvas.width - fade, 0, fade, canvas.height);
        context.globalCompositeOperation = "source-over";
      }}
    />
  );
}

export type SpotlightProps = BlockBase & {
  x: Animatable<number>;
  y: Animatable<number>;
  radius: number;
  dim?: number;
  feather?: number;
  children?: JSX.Element;
};

export function Spotlight(props: SpotlightProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const radius = px(numberOf("Spotlight", "radius", props.radius, 1, Infinity));
  const feather = props.feather === undefined ? radius * 0.4 : px(numberOf("Spotlight", "feather", props.feather, 0, Infinity));
  const dim = numberOf("Spotlight", "dim", props.dim ?? 0.72, 0, 1);
  const duration = durationOf("Spotlight", props.durationInFrames);
  const at = (value: Animatable<number>, name: string): number =>
    numberOf("Spotlight", name, typeof value === "function" ? value(parent.frame()) : value, -Infinity, Infinity);
  const hole = (): string => {
    const x = formatPercent((at(props.x, "x") / config.width) * 100);
    const y = formatPercent((at(props.y, "y") / config.height) * 100);
    return `radial-gradient(circle at ${x} ${y}, rgba(0, 0, 0, 0) ${radius}px, rgba(0, 0, 0, ${dim}) ${radius + feather}px)`;
  };
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
        opacity: presence(parent.frame(), duration),
        ...props.style,
      }}
    >
      {props.children}
      <View style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, backgroundImage: hole() }} />
    </View>
  );
}

export type QrCodeProps = BlockBase & {
  value: string;
  ecc?: QrEcc;
  size?: number;
  foreground?: string;
  background?: string;
  quietZone?: number;
};

export function QrCode(props: QrCodeProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const px = unitOf(config);
  const matrix = qrMatrix(props.value, props.ecc ?? "M");
  const foreground = props.foreground ?? "#000000";
  const background = props.background ?? "#ffffff";
  rgbaOf("QrCode", "foreground", foreground);
  rgbaOf("QrCode", "background", background);
  const quiet = numberOf("QrCode", "quietZone", props.quietZone ?? 4, 0, 16);
  const requested = props.size ?? 360;
  const size = px(numberOf("QrCode", "size", requested, 1, Infinity));
  const modules = matrix.length + quiet * 2;
  if (size < modules) fail("QrCode", `size must be at least ${modules} pixels, one per module; got ${describe(requested)}`);
  const duration = durationOf("QrCode", props.durationInFrames);
  const dark = matrix.flatMap((row, rowIndex) => row.flatMap((on, colIndex) => (on ? [[colIndex, rowIndex] as const] : [])));
  return (
    <Canvas
      style={{ width: size, height: size, opacity: presence(parent.frame(), duration), ...props.style }}
      draw={(context, canvas) => {
        const cell = Math.floor(canvas.width / modules);
        const origin = (canvas.width - cell * modules) / 2 + quiet * cell;
        context.fillStyle = background;
        context.fillRect(0, 0, canvas.width, canvas.height);
        context.fillStyle = foreground;
        context.beginPath();
        for (const [colIndex, rowIndex] of dark) context.rect(origin + colIndex * cell, origin + rowIndex * cell, cell, cell);
        context.fill();
      }}
    />
  );
}
