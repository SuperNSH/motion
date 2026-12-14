import { Canvas, computed, OffscreenCanvas } from "nsh";
import type { CanvasRenderingContext2D } from "nsh";
import { FrameContext, isAudioPass } from "./host";
import { ambientStyle, isStylePreset, toChartTheme, type CustomChartPalette, type StylePreset } from "./styles";

export type ChartTheme = "light" | "dark" | StylePreset | CustomChartPalette;
export type ChartProgress = number | (() => number);
export type NumberFormat = {
  decimals?: number;
  compact?: boolean;
  prefix?: string;
  suffix?: string;
  percent?: boolean;
};
export type ChartSeries = { name: string; values: number[]; color?: string };
export type ChartDatum = { label: string; value: number; color?: string };
export type ChartPoint = { x: number; y: number };
export type ChartScatterSeries = { name: string; points: ChartPoint[]; color?: string };
export type ChartBaseProps = {
  width?: number;
  height?: number;
  title?: string;
  subtitle?: string;
  caption?: string;
  theme?: ChartTheme;
  progress?: ChartProgress;
  valueFormat?: NumberFormat;
  legend?: boolean;
};

type Box = { width: number; height: number };
type Point = { x: number; y: number };
type Rect = { left: number; top: number; right: number; bottom: number };
type Range = [number, number];
type Ticks = { min: number; max: number; step: number; values: number[] };
type ValueScale = { domain: Range | undefined; values: number[]; includeZero: boolean };
type LegendEntry = { name: string; color: string };
type Chrome = { title: string; subtitle: string; caption: string; legend: LegendEntry[] };
type Ink = {
  light: boolean;
  font: string;
  primary: string;
  secondary: string;
  grid: string;
  axis: string;
  surface: string;
  neutral: string;
  categorical: string[];
  negative: string;
  positive: string;
};
type TextStyle = {
  size: number;
  color: string;
  weight?: number;
  align?: "left" | "center" | "right";
  baseline?: "alphabetic" | "top" | "middle" | "bottom";
  alpha?: number;
  tabular?: boolean;
};
type SeriesModel = { name: string; values: number[]; color: string };

const FONT = 'system-ui, -apple-system, "Segoe UI", sans-serif';
const PAD = 40;
const TITLE_SIZE = 30;
const SUBTITLE_SIZE = 20;
const LABEL_SIZE = 20;
const TICK_SIZE = 18;
const VALUE_SIZE = 18;
const CAPTION_SIZE = 16;
const LEGEND_SIZE = 18;
const CATEGORY_LINE = 24;
const CATEGORY_LINES = 2;
const LINE_WIDTH = 3;
const MARKER_RADIUS = 6;
const GAP = 2;
const RADIUS = 4;
const DEFAULT_FRAMES = 45;
const STAGGER = 0.4;
const MAX_DEPTH = 7;
const MIN_DIAMETER = 120;
const PIE_LEGEND_LABEL_MAX = 220;
const RAMP = [
  "#cce3fd",
  "#b6d5f8",
  "#9dc8f7",
  "#84b9f3",
  "#6aabf1",
  "#519ced",
  "#338ced",
  "#257de0",
  "#2370cd",
  "#1b64be",
  "#1757ac",
  "#0f4a96",
  "#0e3d7e",
];
const INKS: Record<"light" | "dark", Ink> = {
  light: {
    light: true,
    font: FONT,
    primary: "#191919",
    secondary: "#666666",
    grid: "#e7e7e7",
    axis: "#c2c2c2",
    surface: "#ffffff",
    neutral: "#efefef",
    categorical: ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"],
    negative: "#257de0",
    positive: "#ec4647",
  },
  dark: {
    light: false,
    font: FONT,
    primary: "#efefef",
    secondary: "#9c9c9c",
    grid: "#303030",
    axis: "#474747",
    surface: "#191919",
    neutral: "#383838",
    categorical: ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"],
    negative: "#338ced",
    positive: "#eb6263",
  },
};

function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value;
}

function lerp(from: number, to: number, t: number): number {
  return from + (to - from) * t;
}

function easeOut(t: number): number {
  const u = 1 - t;
  return 1 - u * u * u;
}

function part(progress: number, index: number, count: number): number {
  if (count <= 1) return clamp01(progress);
  const start = (index / (count - 1)) * STAGGER;
  return clamp01((progress - start) / (1 - STAGGER));
}

function fail(name: string, message: string): never {
  throw new Error(name + ": " + message);
}

function numberOf(name: string, where: string, value: unknown): number {
  if (typeof value !== "number" || value === Infinity || value === -Infinity) {
    fail(name, where + " must be a number, or NaN for a gap, not " + String(value));
  }
  return value as number;
}

function finiteOf(name: string, where: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    fail(name, where + " must be a finite number, not " + String(value));
  }
  return value as number;
}

function sizeOf(name: string, prop: string, value: number | undefined, fallback: number): number {
  const size = value ?? fallback;
  if (!Number.isFinite(size) || size <= 0) fail(name, prop + " must be a positive number, not " + String(value));
  return size;
}

let painting: { ambient: StylePreset | null } | null = null;
let chartFont = FONT;
const customInks = new WeakMap<object, Ink>();

function inkOf(name: string, theme: ChartTheme | undefined): Ink {
  const value = theme ?? (painting === null ? ambientStyle() : painting.ambient) ?? "dark";
  const ink = value === "light" || value === "dark" ? INKS[value] : customInk(name, value);
  chartFont = ink.font;
  return ink;
}

function customInk(name: string, value: unknown): Ink {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    fail(name, 'theme must be "light", "dark", a style preset or a chart palette, not ' + JSON.stringify(value));
  }
  const known = customInks.get(value);
  if (known !== undefined) return known;
  const palette: CustomChartPalette = isStylePreset(value) ? toChartTheme(value) : (value as CustomChartPalette);
  const mode = palette.mode ?? "dark";
  if (mode !== "light" && mode !== "dark") fail(name, 'theme.mode must be "light" or "dark", not ' + JSON.stringify(mode));
  const base = INKS[mode];
  const color = (field: keyof Omit<Ink, "light" | "font" | "categorical">) =>
    palette[field] === undefined ? base[field] : hexOf(name, "theme." + field, palette[field] as string);
  const categorical = palette.categorical ?? base.categorical;
  if (!Array.isArray(categorical) || categorical.length === 0) fail(name, "theme.categorical must list at least one #rrggbb color");
  const font = palette.fontFamily ?? base.font;
  if (typeof font !== "string" || font.trim() === "") fail(name, "theme.fontFamily must be a font family name");
  const ink: Ink = {
    light: mode === "light",
    font,
    primary: color("primary"),
    secondary: color("secondary"),
    grid: color("grid"),
    axis: color("axis"),
    surface: color("surface"),
    neutral: color("neutral"),
    categorical: categorical.map((entry, at) => hexOf(name, "theme.categorical[" + at + "]", entry)),
    negative: color("negative"),
    positive: color("positive"),
  };
  customInks.set(value, ink);
  return ink;
}

const HEX_COLOR = /^#[0-9a-fA-F]{6}$/;

function hexOf(name: string, where: string, value: string): string {
  if (typeof value !== "string" || !HEX_COLOR.test(value)) {
    fail(name, where + " must be a #rrggbb hex color, not " + String(value));
  }
  return value;
}

function colorOf(name: string, ink: Ink, index: number, explicit: string | undefined, owner: string): string {
  if (explicit !== undefined) return hexOf(name, owner + " color", explicit);
  const color = ink.categorical[index];
  if (color === undefined) {
    fail(
      name,
      owner + " has no color: the categorical palette has " + ink.categorical.length + " slots, so set its color",
    );
  }
  return color;
}

function checkedProgress(name: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    fail(name, "progress must be a finite number, not " + String(value));
  }
  return clamp01(value as number);
}

function progressOf(name: string, read: () => ChartProgress | undefined, frames: () => number): () => number {
  const frame = FrameContext().frame;
  return computed(() => {
    const input = read();
    if (input === undefined) return easeOut(clamp01(frame() / frames()));
    if (typeof input === "number") return checkedProgress(name, input);
    if (typeof input !== "function") fail(name, "progress must be a number or an accessor, not " + String(input));
    return checkedProgress(name, input());
  });
}

function chartCanvas(width: number, height: number, paint: (cx: CanvasRenderingContext2D, box: Box) => void) {
  if (isAudioPass()) return null;
  const ambient = ambientStyle();
  const draw = (cx: CanvasRenderingContext2D) => {
    const outer = painting;
    painting = { ambient };
    chartFont = FONT;
    try {
      paint(cx, { width, height });
    } finally {
      painting = outer;
    }
  };
  return <Canvas style={{ width, height }} draw={draw} />;
}

let measuring: CanvasRenderingContext2D | null = null;

// why: nsh's computed runs once at creation, before any Canvas context exists; OffscreenCanvas shares the text engine.
function layoutCache<T extends { ink: Ink }>(box: Box, build: (cx: CanvasRenderingContext2D, box: Box) => T): () => T {
  if (isAudioPass()) return () => null as unknown as T;
  const value = computed(() => build((measuring ??= new OffscreenCanvas(1, 1).getContext("2d")), box));
  return () => {
    const layout = value();
    chartFont = layout.ink.font;
    return layout;
  };
}

function hexRgb(hex: string): [number, number, number] {
  const value = parseInt(hex.slice(1), 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

function rgbHex(red: number, green: number, blue: number): string {
  return "#" + [red, green, blue].map((channel) => Math.round(channel).toString(16).padStart(2, "0")).join("");
}

function mixColor(from: string, to: string, t: number): string {
  const [ar, ag, ab] = hexRgb(from);
  const [br, bg, bb] = hexRgb(to);
  return rgbHex(lerp(ar, br, t), lerp(ag, bg, t), lerp(ab, bb, t));
}

function rampColor(position: number): string {
  const top = RAMP.length - 1;
  const at = clamp01(position / top) * top;
  const low = Math.min(Math.floor(at), top - 1);
  return mixColor(RAMP[low], RAMP[low + 1], at - low);
}

function shareText(share: number): string {
  const decimals = share < 1 && Math.round(share * 100) === 100 ? 1 : 0;
  return formatNumber(share, { percent: true, decimals });
}

function inkOnFill(color: string): string {
  const [red, green, blue] = hexRgb(color);
  const luminance = (0.2126 * red + 0.7152 * green + 0.0722 * blue) / 255;
  return luminance > 0.6 ? "#0b0b0b" : "#ffffff";
}

function measure(cx: CanvasRenderingContext2D, value: string, size: number, weight = 400): number {
  cx.font = weight + " " + size + "px " + chartFont;
  return cx.measureText(value).width;
}

function widestOf(cx: CanvasRenderingContext2D, values: string[], size: number): number {
  let widest = 0;
  for (const value of values) widest = Math.max(widest, measure(cx, value, size));
  return widest;
}

function drawText(cx: CanvasRenderingContext2D, value: string, x: number, y: number, style: TextStyle): void {
  cx.font = (style.weight ?? 400) + " " + style.size + "px " + chartFont;
  cx.fillStyle = style.color;
  cx.globalAlpha = style.alpha ?? 1;
  cx.textAlign = style.align ?? "left";
  cx.textBaseline = style.baseline ?? "alphabetic";
  cx.fontVariantNumeric = style.tabular ? "tabular-nums" : "normal";
  cx.fillText(value, x, y);
}

function fitText(cx: CanvasRenderingContext2D, value: string, maxWidth: number, size: number, weight = 400): string {
  if (measure(cx, value, size, weight) <= maxWidth) return value;
  let low = 0;
  let high = value.length;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (measure(cx, value.slice(0, middle) + "…", size, weight) <= maxWidth) low = middle;
    else high = middle - 1;
  }
  return value.slice(0, low) + "…";
}

function wrapText(
  cx: CanvasRenderingContext2D,
  value: string,
  maxWidth: number,
  size: number,
  maxLines: number,
): string[] {
  const lines: string[] = [];
  let current = "";
  for (const word of value.split(" ")) {
    const candidate = current === "" ? word : current + " " + word;
    if (current === "" || measure(cx, candidate, size) <= maxWidth) current = candidate;
    else {
      lines.push(current);
      current = word;
    }
  }
  if (current !== "") lines.push(current);
  if (lines.length > maxLines) {
    const rest = lines.slice(maxLines - 1).join(" ");
    lines.length = maxLines - 1;
    lines.push(rest);
  }
  return lines.map((line) => fitText(cx, line, maxWidth, size));
}

const UNITS: [number, string][] = [[1, ""], [1e3, "K"], [1e6, "M"], [1e9, "B"], [1e12, "T"]];

export function formatNumber(value: number, format: NumberFormat = {}): string {
  if (!Number.isFinite(value)) return "–";
  const scaled = format.percent ? value * 100 : value;
  const decimals = format.decimals ?? (format.compact ? 1 : 2);
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 12) {
    fail("formatNumber", "decimals must be an integer from 0 to 12, not " + String(format.decimals));
  }
  let unit = 0;
  if (format.compact) {
    while (unit + 1 < UNITS.length && Math.abs(scaled) >= UNITS[unit + 1][0]) unit += 1;
    while (unit + 1 < UNITS.length && Number((Math.abs(scaled) / UNITS[unit][0]).toFixed(decimals)) >= 1000) unit += 1;
  }
  const divided = scaled / UNITS[unit][0];
  const magnitude = Math.abs(divided);
  let digits = magnitude >= 1e21 ? BigInt(magnitude).toString() : magnitude.toFixed(decimals);
  if (format.decimals === undefined && digits.indexOf(".") >= 0) digits = digits.replace(/\.?0+$/, "");
  const parts = digits.split(".");
  const whole = parts[0].replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const sign = divided < 0 && Number(digits) !== 0 ? "-" : "";
  return sign + (format.prefix ?? "") + whole + (parts.length > 1 ? "." + parts[1] : "") + UNITS[unit][1] +
    (format.percent ? "%" : "") + (format.suffix ?? "");
}

function niceTicks(low: number, high: number, count: number): Ticks {
  let min = Math.min(low, high);
  let max = Math.max(low, high);
  if (max - min <= 1e-12 * Math.max(1, Math.abs(min), Math.abs(max))) {
    const pad = min === 0 ? 1 : Math.abs(min) * 0.5;
    min -= pad;
    max += pad;
  }
  const raw = (max - min) / Math.max(1, count);
  const magnitude = Math.pow(10, Math.floor(Math.log10(raw)));
  const fraction = raw / magnitude;
  const unit = fraction < 1.5 ? 1 : fraction < 3 ? 2 : fraction < 7 ? 5 : 10;
  const step = unit * magnitude;
  const digits = Math.max(0, 2 - Math.floor(Math.log10(step)));
  const first = Math.floor(min / step + 1e-9);
  const last = Math.ceil(max / step - 1e-9);
  const values: number[] = [];
  for (let k = first; k <= last; k++) values.push(Number((k * step).toFixed(digits)) + 0);
  return { min: values[0], max: values[values.length - 1], step, values };
}

function autoTicks(values: number[], includeZero: boolean, count: number): Ticks {
  let low = includeZero ? 0 : Infinity;
  let high = includeZero ? 0 : -Infinity;
  for (const value of values) {
    if (!Number.isFinite(value)) continue;
    if (value < low) low = value;
    if (value > high) high = value;
  }
  if (low > high) return niceTicks(0, 1, count);
  return niceTicks(low, high, count);
}

function explicitTicks(name: string, prop: string, domain: Range, count: number): Ticks {
  if (!Array.isArray(domain) || domain.length !== 2) fail(name, prop + " must be [low, high], not " + String(domain));
  const [low, high] = domain;
  if (!Number.isFinite(low) || !Number.isFinite(high) || !(low < high)) {
    fail(name, prop + " must be [low, high] with low below high, not [" + low + ", " + high + "]");
  }
  const nice = niceTicks(low, high, count);
  return { min: low, max: high, step: nice.step, values: nice.values.filter((value) => value >= low && value <= high) };
}

function tickText(value: number, ticks: Ticks, format: NumberFormat | undefined): string {
  const shown = format?.percent ? ticks.step * 100 : ticks.step;
  const decimals = format?.compact ? 1 : shown >= 1 ? 0 : Math.min(6, Math.ceil(-Math.log10(shown)));
  return formatNumber(value, { decimals, ...format });
}

function scale(domain: Range, range: Range): (value: number) => number {
  const [d0, d1] = domain;
  const [r0, r1] = range;
  const factor = (r1 - r0) / (d1 - d0);
  return (value: number) => r0 + (value - d0) * factor;
}

function lineCountOf(cx: CanvasRenderingContext2D, value: string, maxWidth: number, size: number): number {
  let lines = 1;
  let current = "";
  for (const word of value.split(" ")) {
    if (measure(cx, word, size) > maxWidth) return Infinity;
    const candidate = current === "" ? word : current + " " + word;
    if (current === "" || measure(cx, candidate, size) <= maxWidth) current = candidate;
    else {
      lines += 1;
      current = word;
    }
  }
  return lines;
}

function labelIndices(count: number, stride: number): number[] {
  const shown: number[] = [];
  for (let c = 0; c < count; c++) {
    if (c === 0 || c === count - 1 || (c % stride === 0 && count - 1 - c >= stride)) shown.push(c);
  }
  return shown;
}

function strideFor(count: number, fits: (stride: number) => boolean): number {
  for (let stride = 1; stride < count; stride++) {
    if (fits(stride)) return stride;
  }
  return Math.max(1, count - 1);
}

function overlaps(a: Rect, b: Rect): boolean {
  return a.left < b.right + 4 && b.left < a.right + 4 && a.top < b.bottom + 4 && b.top < a.bottom + 4;
}

function claimLabel(boxes: Rect[], box: Rect): boolean {
  if (boxes.some((other) => overlaps(other, box))) return false;
  boxes.push(box);
  return true;
}

function tickLabelsFit(cx: CanvasRenderingContext2D, ticks: Ticks, span: number, format: NumberFormat | undefined): boolean {
  const widest = widestOf(cx, ticks.values.map((value) => tickText(value, ticks, format)), TICK_SIZE);
  return widest + 16 <= span / Math.max(1, ticks.values.length - 1);
}

function fitTicks(
  cx: CanvasRenderingContext2D,
  build: (count: number) => Ticks,
  count: number,
  span: number,
  format: NumberFormat | undefined,
): Ticks {
  let ticks = build(count);
  for (let n = count; n > 2 && !tickLabelsFit(cx, ticks, span, format); n--) ticks = build(n - 1);
  return ticks;
}

function checkRect(name: string, rect: Rect, box: Box): void {
  if (rect.right - rect.left < 40 || rect.bottom - rect.top < 40) {
    fail(
      name,
      "a " + box.width + "x" + box.height +
        " chart leaves no room for its plot; make it larger or drop the title and legend",
    );
  }
}

type ChartMetrics = {
  pad: number;
  title: number;
  subtitle: number;
  label: number;
  tick: number;
  value: number;
  caption: number;
  legend: number;
  legendRow: number;
  legendGap: number;
  chromeBottomGap: number;
  categoryLine: number;
  categoryLines: number;
  endLabelRoom: number;
  barValueRoom: number;
  tickGap: number;
};

const DEFAULT_METRICS: ChartMetrics = {
  pad: PAD,
  title: TITLE_SIZE,
  subtitle: SUBTITLE_SIZE,
  label: LABEL_SIZE,
  tick: TICK_SIZE,
  value: VALUE_SIZE,
  caption: CAPTION_SIZE,
  legend: LEGEND_SIZE,
  legendRow: 30,
  legendGap: 16,
  chromeBottomGap: 12,
  categoryLine: CATEGORY_LINE,
  categoryLines: CATEGORY_LINES,
  endLabelRoom: 200,
  barValueRoom: 90,
  tickGap: 16,
};

function metricsOf(box: Box): ChartMetrics {
  if (box.width >= 500 && box.height >= 320) return DEFAULT_METRICS;
  const s = Math.max(0.55, Math.min(1, box.width / 520, box.height / 340));
  return {
    pad: Math.max(12, Math.round(PAD * s * 0.55)),
    title: Math.max(14, Math.round(TITLE_SIZE * s * 0.78)),
    subtitle: Math.max(12, Math.round(SUBTITLE_SIZE * s * 0.8)),
    label: Math.max(12, Math.round(LABEL_SIZE * s * 0.78)),
    tick: Math.max(11, Math.round(TICK_SIZE * s * 0.78)),
    value: Math.max(11, Math.round(VALUE_SIZE * s * 0.78)),
    caption: Math.max(11, Math.round(CAPTION_SIZE * s * 0.8)),
    legend: Math.max(11, Math.round(LEGEND_SIZE * s * 0.78)),
    legendRow: Math.max(18, Math.round(30 * s * 0.72)),
    legendGap: Math.max(6, Math.round(16 * s * 0.55)),
    chromeBottomGap: Math.max(4, Math.round(12 * s * 0.55)),
    categoryLine: Math.max(14, Math.round(CATEGORY_LINE * s * 0.75)),
    categoryLines: box.height < 320 ? 1 : CATEGORY_LINES,
    endLabelRoom: box.width < 500 ? Math.min(96, Math.round(box.width * 0.22)) : 200,
    barValueRoom: box.width < 500 ? Math.min(54, Math.round(box.width * 0.14)) : 90,
    tickGap: Math.max(8, Math.round(16 * s * 0.7)),
  };
}

function drawLegend(
  cx: CanvasRenderingContext2D,
  ink: Ink,
  entries: LegendEntry[],
  x: number,
  y: number,
  maxWidth: number,
  m: ChartMetrics = DEFAULT_METRICS,
): number {
  const compact = m !== DEFAULT_METRICS;
  const swatch = compact ? 10 : 14;
  const swatchGap = compact ? 6 : 8;
  const itemGap = compact ? 16 : 28;
  const row = m.legendRow;
  let cursor = x;
  let line = 0;
  for (const entry of entries) {
    const label = fitText(cx, entry.name, maxWidth, m.legend);
    const width = swatch + swatchGap + measure(cx, label, m.legend);
    if (cursor > x && cursor + width > x + maxWidth) {
      line += 1;
      cursor = x;
    }
    const middle = y + line * row + row / 2;
    cx.globalAlpha = 1;
    cx.fillStyle = entry.color;
    cx.beginPath();
    cx.roundRect(cursor, middle - swatch / 2, swatch, swatch, RADIUS);
    cx.fill();
    drawText(cx, label, cursor + swatch + swatchGap, middle, {
      size: m.legend,
      color: ink.secondary,
      baseline: "middle",
    });
    cursor += width + itemGap;
  }
  return (line + 1) * row;
}

function drawChrome(cx: CanvasRenderingContext2D, box: Box, ink: Ink, chrome: Chrome, m: ChartMetrics = DEFAULT_METRICS): Range {
  const pad = m.pad;
  const width = box.width - 2 * pad;
  let top = pad;
  if (chrome.title !== "") {
    drawText(cx, fitText(cx, chrome.title, width, m.title, 600), pad, top, {
      size: m.title,
      weight: 600,
      color: ink.primary,
      baseline: "top",
    });
    top += m.title + (m === DEFAULT_METRICS ? 10 : 6);
  }
  if (chrome.subtitle !== "") {
    drawText(cx, fitText(cx, chrome.subtitle, width, m.subtitle), pad, top, {
      size: m.subtitle,
      color: ink.secondary,
      baseline: "top",
    });
    top += m.subtitle + (m === DEFAULT_METRICS ? 12 : 6);
  }
  if (chrome.legend.length > 0) top += drawLegend(cx, ink, chrome.legend, pad, top, width, m) + m.legendGap;
  let bottom = box.height - pad;
  if (chrome.caption !== "") {
    drawText(cx, fitText(cx, chrome.caption, width, m.caption), pad, box.height - pad - m.caption, {
      size: m.caption,
      color: ink.secondary,
      baseline: "top",
    });
    bottom -= m.caption + (m === DEFAULT_METRICS ? 14 : 8);
  }
  return [top + m.chromeBottomGap, bottom];
}

function ticksOf(name: string, scale: ValueScale, count: number): Ticks {
  if (scale.domain !== undefined) return explicitTicks(name, "domain", scale.domain, count);
  return autoTicks(scale.values, scale.includeZero, count);
}

function ticksFittingHeight(name: string, scale: ValueScale, plotHeight: number, tickSize: number = TICK_SIZE): Ticks {
  const intervals = plotHeight / (tickSize * 2.2);
  let count = 7;
  let ticks = ticksOf(name, scale, count);
  while (count > 1 && ticks.values.length - 1 > intervals) {
    count -= 1;
    ticks = ticksOf(name, scale, count);
  }
  return ticks;
}

function chromeOf(props: ChartBaseProps, legend: LegendEntry[]): Chrome {
  return { title: props.title ?? "", subtitle: props.subtitle ?? "", caption: props.caption ?? "", legend };
}

function checkInDomain(name: string, domain: Range, values: number[]): void {
  values.forEach((value) => {
    if (!Number.isNaN(value) && (value < domain[0] || value > domain[1])) {
      fail(name, "value " + value + " is outside the domain " + domain[0] + ".." + domain[1]);
    }
  });
}

function stackedYs(ys: number[], gap: number): number[] {
  const order = ys.map((_, index) => index).sort((a, b) => ys[a] - ys[b]);
  const out: number[] = new Array<number>(ys.length).fill(0);
  let floor = -Infinity;
  for (const index of order) {
    const y = Math.max(ys[index], floor);
    out[index] = y;
    floor = y + gap;
  }
  return out;
}

function seriesOf(name: string, ink: Ink, series: ChartSeries[], count: number): SeriesModel[] {
  if (!Array.isArray(series) || series.length === 0) fail(name, "needs at least one series");
  return series.map((item, index) => {
    if (!Array.isArray(item.values)) fail(name, "series " + index + " needs an array of values");
    if (item.values.length !== count) {
      fail(name, 'series "' + item.name + '" has ' + item.values.length + " values for " + count + " categories");
    }
    return {
      name: item.name,
      values: item.values.map((value, at) => numberOf(name, 'series "' + item.name + '" value ' + at, value)),
      color: colorOf(name, ink, index, item.color, "series " + (index + 1)),
    };
  });
}

function categoriesOf(name: string, categories: string[]): string[] {
  if (!Array.isArray(categories) || categories.length === 0) fail(name, "needs at least one category");
  if (!categories.every((category) => typeof category === "string" || typeof category === "number")) {
    fail(name, "categories must be text or numbers");
  }
  return categories.map(String);
}

function drawBar(
  cx: CanvasRenderingContext2D,
  horizontal: boolean,
  center: number,
  thickness: number,
  from: number,
  to: number,
  color: string,
  alpha: number,
  positive: boolean,
  round: boolean,
  inset: number,
): void {
  const low = Math.min(from, to) + inset;
  const high = Math.max(from, to) - inset;
  const length = high - low;
  if (length <= 0 || thickness <= 0) return;
  const x = horizontal ? low : center - thickness / 2;
  const y = horizontal ? center - thickness / 2 : low;
  const width = horizontal ? length : thickness;
  const height = horizontal ? thickness : length;
  cx.globalAlpha = alpha;
  cx.fillStyle = color;
  if (!round) {
    cx.fillRect(x, y, width, height);
    return;
  }
  const radius = Math.min(RADIUS, thickness / 2, length / 2);
  const radii = horizontal
    ? positive ? [0, radius, radius, 0] : [radius, 0, 0, radius]
    : positive
    ? [radius, radius, 0, 0]
    : [0, 0, radius, radius];
  cx.beginPath();
  cx.roundRect(x, y, width, height, radii);
  cx.fill();
}

function strokePath(cx: CanvasRenderingContext2D, points: Point[], color: string, width: number, alpha: number): void {
  if (points.length < 2) return;
  cx.globalAlpha = alpha;
  cx.strokeStyle = color;
  cx.lineWidth = width;
  cx.lineJoin = "round";
  cx.lineCap = "round";
  cx.beginPath();
  cx.moveTo(points[0].x, points[0].y);
  for (let k = 1; k < points.length; k++) cx.lineTo(points[k].x, points[k].y);
  cx.stroke();
}

function fillPath(cx: CanvasRenderingContext2D, points: Point[], color: string, alpha: number): void {
  if (points.length < 3) return;
  cx.globalAlpha = alpha;
  cx.fillStyle = color;
  cx.beginPath();
  cx.moveTo(points[0].x, points[0].y);
  for (let k = 1; k < points.length; k++) cx.lineTo(points[k].x, points[k].y);
  cx.closePath();
  cx.fill();
}

function dot(
  cx: CanvasRenderingContext2D,
  x: number,
  y: number,
  radius: number,
  color: string,
  alpha: number,
  ring: string,
): void {
  if (radius <= 0 || alpha <= 0) return;
  cx.globalAlpha = alpha;
  cx.fillStyle = color;
  cx.beginPath();
  cx.arc(x, y, radius, 0, Math.PI * 2);
  cx.fill();
  cx.strokeStyle = ring;
  cx.lineWidth = GAP;
  cx.stroke();
}

function gridX(
  cx: CanvasRenderingContext2D,
  ink: Ink,
  ticks: Ticks,
  at: (value: number) => number,
  rect: Rect,
  format: NumberFormat | undefined,
  tickSize: number = TICK_SIZE,
): void {
  cx.save();
  for (const tick of ticks.values) {
    cx.globalAlpha = 1;
    cx.strokeStyle = ink.grid;
    cx.lineWidth = 1.5;
    cx.beginPath();
    cx.moveTo(at(tick), rect.top);
    cx.lineTo(at(tick), rect.bottom);
    cx.stroke();
    drawText(cx, tickText(tick, ticks, format), at(tick), rect.bottom + 12, {
      size: tickSize,
      color: ink.secondary,
      align: "center",
      baseline: "top",
      tabular: true,
    });
  }
  cx.restore();
}

function gridY(
  cx: CanvasRenderingContext2D,
  ink: Ink,
  ticks: Ticks,
  at: (value: number) => number,
  rect: Rect,
  format: NumberFormat | undefined,
  tickSize: number = TICK_SIZE,
): void {
  cx.save();
  for (const tick of ticks.values) {
    cx.globalAlpha = 1;
    cx.strokeStyle = ink.grid;
    cx.lineWidth = 1.5;
    cx.beginPath();
    cx.moveTo(rect.left, at(tick));
    cx.lineTo(rect.right, at(tick));
    cx.stroke();
    drawText(cx, tickText(tick, ticks, format), rect.left - 12, at(tick), {
      size: tickSize,
      color: ink.secondary,
      align: "right",
      baseline: "middle",
      tabular: true,
    });
  }
  cx.restore();
}

function clipTo(cx: CanvasRenderingContext2D, rect: Rect): void {
  cx.beginPath();
  cx.rect(rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top);
  cx.clip();
}

function runsOf(points: (Point | null)[]): Point[][] {
  const runs: Point[][] = [];
  let run: Point[] = [];
  for (const point of points) {
    if (point === null) {
      if (run.length > 0) runs.push(run);
      run = [];
    } else run.push(point);
  }
  if (run.length > 0) runs.push(run);
  return runs;
}

function smoothRun(points: Point[], steps: number): Point[] {
  const count = points.length;
  if (count < 3) return points;
  const slope: number[] = [];
  for (let k = 0; k < count - 1; k++) slope.push((points[k + 1].y - points[k].y) / (points[k + 1].x - points[k].x));
  const tangent: number[] = [slope[0]];
  for (let k = 1; k < count - 1; k++) {
    const before = slope[k - 1];
    const after = slope[k];
    tangent.push(before * after <= 0 ? 0 : (2 * before * after) / (before + after));
  }
  tangent.push(slope[count - 2]);
  for (let k = 0; k < count - 1; k++) {
    const d = slope[k];
    if (d === 0) {
      tangent[k] = 0;
      tangent[k + 1] = 0;
      continue;
    }
    const a = tangent[k] / d;
    const b = tangent[k + 1] / d;
    const squared = a * a + b * b;
    if (squared > 9) {
      const reduce = 3 / Math.sqrt(squared);
      tangent[k] = reduce * a * d;
      tangent[k + 1] = reduce * b * d;
    }
  }
  const out: Point[] = [points[0]];
  for (let k = 0; k < count - 1; k++) {
    const p0 = points[k];
    const p1 = points[k + 1];
    const h = p1.x - p0.x;
    for (let j = 1; j <= steps; j++) {
      const t = j / steps;
      const t2 = t * t;
      const t3 = t2 * t;
      const y = (2 * t3 - 3 * t2 + 1) * p0.y + (t3 - 2 * t2 + t) * h * tangent[k] + (-2 * t3 + 3 * t2) * p1.y +
        (t3 - t2) * h * tangent[k + 1];
      out.push({ x: lerp(p0.x, p1.x, t), y });
    }
  }
  return out;
}

function xSpan(a: Point, b: Point): number {
  return Math.abs(b.x - a.x);
}

function lengthSpan(a: Point, b: Point): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  return Math.sqrt(dx * dx + dy * dy);
}

function totalSpan(points: Point[], span: (a: Point, b: Point) => number): number {
  let total = 0;
  for (let k = 1; k < points.length; k++) total += span(points[k - 1], points[k]);
  return total;
}

function prefixOf(points: Point[], budget: number, span: (a: Point, b: Point) => number): Point[] {
  const out: Point[] = [points[0]];
  let used = 0;
  for (let k = 1; k < points.length; k++) {
    const step = span(points[k - 1], points[k]);
    if (used + step <= budget) {
      out.push(points[k]);
      used += step;
      continue;
    }
    const fraction = step > 0 ? clamp01((budget - used) / step) : 0;
    out.push({ x: lerp(points[k - 1].x, points[k].x, fraction), y: lerp(points[k - 1].y, points[k].y, fraction) });
    break;
  }
  return out;
}

function revealed(points: Point[], progress: number, span: (a: Point, b: Point) => number): Point[] {
  if (points.length < 2) return points;
  return prefixOf(points, progress * totalSpan(points, span), span);
}

function cumulativeOf(series: SeriesModel[], count: number): { lower: number[][]; upper: number[][] } {
  const lower: number[][] = series.map(() => new Array<number>(count).fill(0));
  const upper: number[][] = series.map(() => new Array<number>(count).fill(0));
  for (let c = 0; c < count; c++) {
    let running = 0;
    series.forEach((item, s) => {
      const value = Number.isNaN(item.values[c]) ? 0 : item.values[c];
      lower[s][c] = running;
      running += value;
      upper[s][c] = running;
    });
  }
  return { lower, upper };
}

export type BarChartProps = ChartBaseProps & {
  categories: string[];
  series: ChartSeries[];
  orientation?: "vertical" | "horizontal";
  layout?: "grouped" | "stacked";
  domain?: [number, number];
  valueLabels?: boolean;
};

type BarModel = {
  name: string;
  ink: Ink;
  chrome: Chrome;
  categories: string[];
  series: SeriesModel[];
  horizontal: boolean;
  stacked: boolean;
  scale: ValueScale;
  format: NumberFormat | undefined;
  valueLabels: boolean;
};

function stackedExtents(series: SeriesModel[], count: number): number[] {
  const extents: number[] = [];
  for (let c = 0; c < count; c++) {
    let positive = 0;
    let negative = 0;
    for (const item of series) {
      const value = item.values[c];
      if (Number.isNaN(value)) continue;
      if (value >= 0) positive += value;
      else negative += value;
    }
    extents.push(positive, negative);
  }
  return extents;
}

function barModel(props: BarChartProps): BarModel {
  const name = "BarChart";
  const ink = inkOf(name, props.theme);
  const categories = categoriesOf(name, props.categories);
  const series = seriesOf(name, ink, props.series, categories.length);
  const layout = props.layout ?? "grouped";
  if (layout !== "grouped" && layout !== "stacked") {
    fail(name, 'layout must be "grouped" or "stacked", not ' + JSON.stringify(layout));
  }
  const orientation = props.orientation ?? "vertical";
  if (orientation !== "vertical" && orientation !== "horizontal") {
    fail(name, 'orientation must be "vertical" or "horizontal", not ' + JSON.stringify(orientation));
  }
  const stacked = layout === "stacked";
  const scale: ValueScale = {
    domain: props.domain,
    values: stacked ? stackedExtents(series, categories.length) : series.flatMap((item) => item.values),
    includeZero: true,
  };
  if (props.domain !== undefined) {
    checkInDomain(name, props.domain, stacked ? cumulativeOf(series, categories.length).upper.flat() : series.flatMap((item) => item.values));
  }
  const showLegend = props.legend ?? series.length >= 2;
  return {
    name,
    ink,
    chrome: chromeOf(props, showLegend ? series.map((item) => ({ name: item.name, color: item.color })) : []),
    categories,
    series,
    horizontal: orientation === "horizontal",
    stacked,
    scale,
    format: props.valueFormat,
    valueLabels: props.valueLabels ?? (stacked ? categories.length : categories.length * series.length) <= 24,
  };
}

function paintBars(cx: CanvasRenderingContext2D, box: Box, model: BarModel, progress: number): void {
  const { ink, series, categories, format, horizontal, stacked } = model;
  const m = metricsOf(box);
  const header = drawChrome(cx, box, ink, model.chrome, m);
  const count = categories.length;
  const categoryWidth = horizontal ? Math.min(box.width * 0.3, widestOf(cx, categories, m.label) + 4) : 0;
  const negativeRoom = model.valueLabels && series.some((item) => item.values.some((value) => value < 0))
    ? m.value + 12
    : 0;
  const plotTop = header[0];
  const plotBottom = horizontal ? header[1] - (m.tick + 18) : header[1] - m.categoryLines * m.categoryLine - 8 - negativeRoom;
  const categoryRight = m.pad + categoryWidth;
  const valueRight = box.width - m.pad - m.barValueRoom;
  const valueTicks = (reserve: number) =>
    fitTicks(cx, (n) => ticksOf(model.name, model.scale, n), 7, valueRight - categoryRight - m.tickGap - reserve, format);
  const negativeReserve = (ticks: Ticks) =>
    model.valueLabels && ticks.min < 0 ? measure(cx, tickText(ticks.min, ticks, format), m.value) + 8 : 0;
  const ticks = horizontal
    ? valueTicks(negativeReserve(valueTicks(0)))
    : ticksFittingHeight(model.name, model.scale, plotBottom - plotTop, m.tick);
  const rect: Rect = horizontal
    ? { left: categoryRight + m.tickGap + negativeReserve(ticks), top: plotTop, right: valueRight, bottom: plotBottom }
    : {
      left: m.pad + widestOf(cx, ticks.values.map((value) => tickText(value, ticks, format)), m.tick) + m.tickGap,
      top: plotTop,
      right: box.width - m.pad,
      bottom: plotBottom,
    };
  checkRect(model.name, rect, box);
  const toPixel = horizontal
    ? scale([ticks.min, ticks.max], [rect.left, rect.right])
    : scale([ticks.min, ticks.max], [rect.bottom, rect.top]);
  const band = horizontal ? (rect.bottom - rect.top) / count : (rect.right - rect.left) / count;
  const slot = (c: number) => (horizontal ? rect.top : rect.left) + (c + 0.5) * band;
  const thickness = stacked ? Math.min(band * 0.64, 160) : Math.min(band * 0.72, 120);
  const gridPaint = horizontal ? gridX : gridY;
  gridPaint(cx, ink, ticks, toPixel, rect, format, m.tick);
  const labels: (() => void)[] = [];
  const labelBoxes: Rect[] = [];
  const labelAt = (value: number, end: number, center: number, alpha: number) => {
    const above = value >= 0;
    const label = tickText(value, ticks, format);
    const width = measure(cx, label, m.value);
    const box: Rect = horizontal
      ? above
        ? { left: end + 8, right: end + 8 + width, top: center - m.value / 2, bottom: center + m.value / 2 }
        : { left: end - 8 - width, right: end - 8, top: center - m.value / 2, bottom: center + m.value / 2 }
      : above
      ? { left: center - width / 2, right: center + width / 2, top: end - 8 - m.value, bottom: end - 8 }
      : { left: center - width / 2, right: center + width / 2, top: end + 8, bottom: end + 8 + m.value };
    if (!claimLabel(labelBoxes, box)) return;
    const style: TextStyle = { size: m.value, color: ink.primary, baseline: "middle", tabular: true, alpha };
    if (horizontal) drawText(cx, label, end + (above ? 8 : -8), center, { ...style, align: above ? "left" : "right" });
    else {
      drawText(cx, label, center, end + (above ? -8 : 8), {
        ...style,
        align: "center",
        baseline: above ? "bottom" : "top",
      });
    }
  };
  cx.save();
  clipTo(cx, rect);
  categories.forEach((_, c) => {
    const local = part(progress, c, count);
    const center = slot(c);
    if (stacked) {
      let positive = 0;
      let negative = 0;
      let lastPositive = -1;
      let lastNegative = -1;
      series.forEach((item, s) => {
        const value = item.values[c];
        if (Number.isNaN(value) || value === 0) return;
        if (value > 0) lastPositive = s;
        else lastNegative = s;
      });
      let netTotal = 0;
      series.forEach((item, s) => {
        const value = item.values[c];
        if (Number.isNaN(value) || value === 0) return;
        const base = value >= 0 ? positive : negative;
        const top = base + value;
        if (value >= 0) positive = top;
        else negative = top;
        netTotal += value;
        const outer = s === (value >= 0 ? lastPositive : lastNegative);
        drawBar(
          cx,
          horizontal,
          center,
          thickness,
          toPixel(base * local),
          toPixel(top * local),
          item.color,
          local,
          value >= 0,
          outer,
          1,
        );
      });
      if (model.valueLabels && netTotal !== 0) {
        const end = netTotal >= 0 ? positive : negative;
        labels.push(() => labelAt(netTotal, toPixel(end * local), center, local));
      }
      return;
    }
    const barWidth = (thickness - (series.length - 1) * GAP) / series.length;
    series.forEach((item, s) => {
      const value = item.values[c];
      if (Number.isNaN(value)) return;
      const at = center - thickness / 2 + s * (barWidth + GAP) + barWidth / 2;
      drawBar(
        cx,
        horizontal,
        at,
        barWidth,
        toPixel(0),
        toPixel(value * local),
        item.color,
        1,
        value >= 0,
        value !== 0,
        0,
      );
      if (model.valueLabels) labels.push(() => labelAt(value, toPixel(value * local), at, local));
    });
  });
  cx.restore();
  const stride = strideFor(count, (candidate) =>
    horizontal
      ? candidate * band >= m.label + 6
      : labelIndices(count, candidate).every((c) => lineCountOf(cx, categories[c], candidate * band - 8, m.label) <= m.categoryLines));
  const shown = labelIndices(count, stride);
  if (horizontal) {
    shown.forEach((c) => {
      const center = slot(c);
      const width = measure(cx, fitText(cx, categories[c], categoryWidth, m.label), m.label);
      labelBoxes.push({
        left: categoryRight - width,
        right: categoryRight,
        top: center - m.label / 2,
        bottom: center + m.label / 2,
      });
    });
  }
  labels.forEach((draw) => draw());
  if (horizontal) strokeLine(cx, toPixel(0), rect.top, toPixel(0), rect.bottom, ink.axis, 2);
  else strokeLine(cx, rect.left, toPixel(0), rect.right, toPixel(0), ink.axis, 2);
  if (stride > 1) {
    categories.forEach((_, c) => {
      const at = slot(c);
      if (horizontal) strokeLine(cx, rect.left - 6, at, rect.left, at, ink.axis, 2);
      else strokeLine(cx, at, rect.bottom, at, rect.bottom + 6, ink.axis, 2);
    });
  }
  shown.forEach((c) => {
    const center = slot(c);
    if (horizontal) {
      drawText(cx, fitText(cx, categories[c], categoryWidth, m.label), categoryRight, center, {
        size: m.label,
        color: ink.primary,
        align: "right",
        baseline: "middle",
      });
    } else {
      wrapText(cx, categories[c], stride * band - 8, m.label, m.categoryLines).forEach((line, at) => {
        drawText(cx, line, center, rect.bottom + 10 + negativeRoom + at * m.categoryLine, {
          size: m.label,
          color: ink.primary,
          align: "center",
          baseline: "top",
        });
      });
    }
  });
}

function strokeLine(
  cx: CanvasRenderingContext2D,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  color: string,
  width: number,
): void {
  cx.globalAlpha = 1;
  cx.strokeStyle = color;
  cx.lineWidth = width;
  cx.beginPath();
  cx.moveTo(x0, y0);
  cx.lineTo(x1, y1);
  cx.stroke();
}

export function BarChart(props: BarChartProps) {
  const name = "BarChart";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, () => barModel(props));
  return chartCanvas(width, height, (cx, box) => paintBars(cx, box, layout(), progress()));
}

export type LineChartProps = ChartBaseProps & {
  categories: string[];
  series: ChartSeries[];
  curve?: "linear" | "smooth";
  domain?: [number, number];
  valueLabels?: boolean;
  endLabels?: boolean;
};

export type AreaChartProps = LineChartProps & { stacked?: boolean };

type LineModel = {
  name: string;
  ink: Ink;
  chrome: Chrome;
  categories: string[];
  series: SeriesModel[];
  area: boolean;
  stacked: boolean;
  smooth: boolean;
  scale: ValueScale;
  format: NumberFormat | undefined;
  valueLabels: boolean;
  endLabels: boolean;
};

function lineModel(name: string, props: LineChartProps, area: boolean, stacked: boolean): LineModel {
  const ink = inkOf(name, props.theme);
  const categories = categoriesOf(name, props.categories);
  const series = seriesOf(name, ink, props.series, categories.length);
  const curve = props.curve ?? "linear";
  if (curve !== "linear" && curve !== "smooth") {
    fail(name, 'curve must be "linear" or "smooth", not ' + JSON.stringify(curve));
  }
  const scale: ValueScale = {
    domain: props.domain,
    values: stacked ? cumulativeOf(series, categories.length).upper.flat() : series.flatMap((item) => item.values),
    includeZero: stacked || area,
  };
  if (props.domain !== undefined) {
    checkInDomain(name, props.domain, stacked ? cumulativeOf(series, categories.length).upper.flat() : series.flatMap((item) => item.values));
  }
  const showLegend = props.legend ?? series.length >= 2;
  return {
    name,
    ink,
    chrome: chromeOf(props, showLegend ? series.map((item) => ({ name: item.name, color: item.color })) : []),
    categories,
    series,
    area,
    stacked,
    smooth: curve === "smooth",
    scale,
    format: props.valueFormat,
    valueLabels: props.valueLabels ?? false,
    endLabels: props.endLabels ?? series.length <= 4,
  };
}

function paintLines(cx: CanvasRenderingContext2D, box: Box, model: LineModel, progress: number): void {
  const { ink, series, categories, format, area, stacked, smooth } = model;
  const m = metricsOf(box);
  const header = drawChrome(cx, box, ink, model.chrome, m);
  const count = categories.length;
  const plotBottom = header[1] - m.categoryLines * m.categoryLine - 8;
  const ticks = ticksFittingHeight(model.name, model.scale, plotBottom - header[0], m.tick);
  const tickRoom = widestOf(cx, ticks.values.map((value) => tickText(value, ticks, format)), m.tick);
  const rightRoom = model.endLabels ? m.endLabelRoom : 0;
  const rect: Rect = {
    left: m.pad + tickRoom + m.tickGap,
    top: header[0],
    right: box.width - m.pad - rightRoom,
    bottom: plotBottom,
  };
  checkRect(model.name, rect, box);
  const toY = scale([ticks.min, ticks.max], [rect.bottom, rect.top]);
  const xAt = (
    c: number,
  ) => (count > 1 ? rect.left + (c / (count - 1)) * (rect.right - rect.left) : (rect.left + rect.right) / 2);
  const band = count > 1 ? (rect.right - rect.left) / (count - 1) : rect.right - rect.left;
  gridY(cx, ink, ticks, toY, rect, format, m.tick);
  const cumulative = cumulativeOf(series, count);
  const lines: (Point | null)[][] = series.map((item, s) => {
    const values = stacked ? cumulative.upper[s] : item.values;
    return values.map((value, c) => (Number.isNaN(value) ? null : { x: xAt(c), y: toY(value) }));
  });
  const shape = (points: Point[]) => (smooth ? smoothRun(points, 12) : points);
  const baseline = toY(Math.min(Math.max(0, ticks.min), ticks.max));
  cx.save();
  clipTo(cx, rect);
  series.forEach((item, s) => {
    const runs = runsOf(lines[s]).map(shape);
    const drawn = runs.map((run) => revealed(run, progress, xSpan));
    if (area) {
      if (stacked) {
        const lowerPoints = categories.map((_, c) => ({ x: xAt(c), y: toY(cumulative.lower[s][c]) }));
        const lower = revealed(shape(lowerPoints), progress, xSpan);
        const upper = drawn[0] ?? [];
        fillPath(cx, upper.concat(lower.slice().reverse()), item.color, 0.22);
      } else {
        drawn.forEach((run) => {
          if (run.length < 2) return;
          const last = run[run.length - 1];
          const first = run[0];
          fillPath(cx, run.concat([{ x: last.x, y: baseline }, { x: first.x, y: baseline }]), item.color, 0.22);
        });
      }
    }
    drawn.forEach((run) => strokePath(cx, run, item.color, LINE_WIDTH, 1));
  });
  cx.restore();
  const labelBoxes: Rect[] = [];
  series.forEach((item, s) => {
    lines[s].forEach((point) => {
      if (point === null || count > 40) return;
      if (rect.left + progress * (rect.right - rect.left) < point.x - 0.5) return;
      dot(cx, point.x, point.y, MARKER_RADIUS, item.color, 1, ink.surface);
    });
    if (model.valueLabels) {
      const finite = lines[s].map((point, c) => ({ point, c })).filter((entry) => entry.point !== null);
      const shown = count <= 12 ? finite : finite.slice(-1);
      shown.forEach((entry) => {
        const point = entry.point as Point;
        if (rect.left + progress * (rect.right - rect.left) < point.x - 0.5) return;
        const value = series[s].values[entry.c];
        const above = s % 2 === 0;
        const text = tickText(value, ticks, format);
        const width = measure(cx, text, m.value);
        const top = above ? point.y - 14 - m.value : point.y + 14;
        const box: Rect = { left: point.x - width / 2, right: point.x + width / 2, top, bottom: top + m.value };
        if (!claimLabel(labelBoxes, box)) return;
        drawText(cx, text, point.x, above ? point.y - 14 : point.y + 14, {
          size: m.value,
          color: ink.primary,
          align: "center",
          baseline: above ? "bottom" : "top",
          tabular: true,
        });
      });
    }
  });
  if (model.endLabels) {
    const ends = series.flatMap((item, s) => {
      const finite = lines[s].filter((point): point is Point => point !== null);
      const last = finite[finite.length - 1];
      return last === undefined ? [] : [{ name: item.name, x: last.x + (m === DEFAULT_METRICS ? 16 : 8), y: last.y }];
    });
    const ys = stackedYs(ends.map((end) => end.y), m.label + 6);
    const maxEndWidth = m === DEFAULT_METRICS ? 160 : Math.max(32, m.endLabelRoom - 12);
    ends.forEach((end, at) => {
      drawText(cx, fitText(cx, end.name, maxEndWidth, m.label), end.x, ys[at], {
        size: m.label,
        color: ink.primary,
        baseline: "middle",
        alpha: progress,
      });
    });
  }
  strokeLine(cx, rect.left, baseline, rect.right, baseline, ink.axis, 2);
  const stride = strideFor(count, (candidate) =>
    labelIndices(count, candidate).every((c) => lineCountOf(cx, categories[c], candidate * band - 8, m.label) <= m.categoryLines));
  if (stride > 1) {
    categories.forEach((_, c) => strokeLine(cx, xAt(c), rect.bottom, xAt(c), rect.bottom + 6, ink.axis, 2));
  }
  labelIndices(count, stride).forEach((c) => {
    wrapText(cx, categories[c], stride * band - 8, m.label, m.categoryLines).forEach((line, at) => {
      drawText(cx, line, xAt(c), rect.bottom + 10 + at * m.categoryLine, {
        size: m.label,
        color: ink.primary,
        align: "center",
        baseline: "top",
      });
    });
  });
}

export function LineChart(props: LineChartProps) {
  const name = "LineChart";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, () => lineModel(name, props, false, false));
  return chartCanvas(width, height, (cx, box) => paintLines(cx, box, layout(), progress()));
}

export function AreaChart(props: AreaChartProps) {
  const name = "AreaChart";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, () => lineModel(name, props, true, props.stacked === true));
  return chartCanvas(width, height, (cx, box) => paintLines(cx, box, layout(), progress()));
}

export type SparklineProps = {
  values: number[];
  width?: number;
  height?: number;
  color?: string;
  theme?: ChartTheme;
  progress?: ChartProgress;
  area?: boolean;
};

export function Sparkline(props: SparklineProps) {
  const name = "Sparkline";
  const width = sizeOf(name, "width", props.width, 240);
  const height = sizeOf(name, "height", props.height, 64);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  return chartCanvas(width, height, (cx) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.values) || props.values.length === 0) fail(name, "needs at least one value");
    const values = props.values.map((value, at) => numberOf(name, "value " + at, value));
    const color = hexOf(name, "color", props.color ?? ink.categorical[0]);
    const finite = values.filter((value) => Number.isFinite(value));
    const ticks = autoTicks(finite, false, 4);
    const pad = 6;
    const rect: Rect = { left: pad, top: pad, right: width - pad, bottom: height - pad };
    const count = values.length;
    const toY = scale([ticks.min, ticks.max], [rect.bottom, rect.top]);
    const points: (Point | null)[] = values.map((value, c) => {
      if (Number.isNaN(value)) return null;
      const x = count > 1 ? rect.left + (c / (count - 1)) * (rect.right - rect.left) : (rect.left + rect.right) / 2;
      return { x, y: toY(value) };
    });
    const area = props.area ?? false;
    const amount = progress();
    const runs = runsOf(points).map((run) => revealed(run, amount, xSpan));
    const base = Math.min(Math.max(ticks.min, 0), ticks.max);
    const baseline = toY(base);
    runs.forEach((run) => {
      if (area && run.length > 1) {
        fillPath(
          cx,
          run.concat([{ x: run[run.length - 1].x, y: baseline }, { x: run[0].x, y: baseline }]),
          color,
          0.18,
        );
      }
    });
    runs.forEach((run) => strokePath(cx, run, color, LINE_WIDTH, 1));
    const last = runs[runs.length - 1];
    if (last !== undefined) dot(cx, last[last.length - 1].x, last[last.length - 1].y, 5, color, 1, ink.surface);
  });
}

export type ScatterChartProps = ChartBaseProps & {
  series: ChartScatterSeries[];
  xDomain?: [number, number];
  yDomain?: [number, number];
};

export function ScatterChart(props: ScatterChartProps) {
  const name = "ScatterChart";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.series) || props.series.length === 0) fail(name, "needs at least one series");
    const series = props.series.map((item, index) => {
      if (!Array.isArray(item.points)) fail(name, 'series "' + item.name + '" needs an array of points');
      return {
        name: item.name,
        color: colorOf(name, ink, index, item.color, "series " + (index + 1)),
        points: item.points.map((point) => ({
          x: numberOf(name, 'series "' + item.name + '" x', point.x),
          y: numberOf(name, 'series "' + item.name + '" y', point.y),
        })),
      };
    });
    const xs = series.flatMap((item) => item.points.map((point) => point.x));
    const ys = series.flatMap((item) => item.points.map((point) => point.y));
    const yTicks = props.yDomain !== undefined
      ? explicitTicks(name, "yDomain", props.yDomain, 5)
      : autoTicks(ys, false, 5);
    const showLegend = props.legend ?? series.length >= 2;
    const chrome = chromeOf(props, showLegend ? series.map((item) => ({ name: item.name, color: item.color })) : []);
    return { ink, series, xs, yTicks, chrome };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, series, xs, yTicks, chrome } = layout();
    const header = drawChrome(cx, box, ink, chrome);
    const tickRoom = widestOf(cx, yTicks.values.map((value) => tickText(value, yTicks, props.valueFormat)), TICK_SIZE);
    const rect: Rect = {
      left: PAD + tickRoom + 16,
      top: header[0],
      right: box.width - PAD - 10,
      bottom: header[1] - TICK_SIZE - 16,
    };
    checkRect(name, rect, box);
    const xTicks = fitTicks(
      cx,
      (count) => props.xDomain !== undefined ? explicitTicks(name, "xDomain", props.xDomain, count) : autoTicks(xs, false, count),
      6,
      rect.right - rect.left,
      props.valueFormat,
    );
    const toX = scale([xTicks.min, xTicks.max], [rect.left, rect.right]);
    const toY = scale([yTicks.min, yTicks.max], [rect.bottom, rect.top]);
    gridY(cx, ink, yTicks, toY, rect, props.valueFormat);
    xTicks.values.forEach((tick) => {
      drawText(cx, tickText(tick, xTicks, props.valueFormat), toX(tick), rect.bottom + 12, {
        size: TICK_SIZE,
        color: ink.secondary,
        align: "center",
        baseline: "top",
        tabular: true,
      });
    });
    strokeLine(cx, rect.left, rect.bottom, rect.right, rect.bottom, ink.axis, 2);
    const amount = progress();
    series.forEach((item, s) => {
      const local = part(amount, s, series.length);
      item.points.forEach((point) => {
        if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) return;
        dot(cx, toX(point.x), toY(point.y), (MARKER_RADIUS + 1) * local, item.color, 1, ink.surface);
      });
    });
  });
}

export type PieChartProps = ChartBaseProps & {
  data: ChartDatum[];
  donut?: boolean | number;
};

export function PieChart(props: PieChartProps) {
  const name = "PieChart";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.data) || props.data.length === 0) fail(name, "needs at least one slice");
    const slices = props.data.map((datum, index) => {
      if (typeof datum.label !== "string") fail(name, "slice " + index + " needs a text label, not " + String(datum.label));
      const value = numberOf(name, 'slice "' + datum.label + '" value', datum.value);
      if (value < 0) {
        fail(name, 'slice "' + datum.label + '" value ' + value + " is negative; pie slices need zero or more");
      }
      return {
        label: datum.label,
        value: Number.isNaN(value) ? 0 : value,
        color: colorOf(name, ink, index, datum.color, "slice " + (index + 1)),
      };
    });
    const total = slices.reduce((sum, slice) => sum + slice.value, 0);
    if (!(total > 0)) fail(name, "the slice values sum to " + total + "; at least one must be above zero");
    const donut = props.donut === true ? 0.6 : typeof props.donut === "number" ? props.donut : 0;
    if (!(donut >= 0 && donut < 1)) {
      fail(name, "donut must be true or a fraction from 0 up to 1, not " + String(props.donut));
    }
    const chrome = chromeOf(props, []);
    return { ink, slices, total, donut, chrome };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, slices, total, donut, chrome } = layout();
    const header = drawChrome(cx, box, ink, chrome);
    const legendRow = 44;
    const legendHeight = slices.length * legendRow + 16;
    const span = header[1] - header[0];
    const legendFont = LEGEND_SIZE + 4;
    const percentTexts = slices.map((slice) => formatNumber(slice.value / total, { percent: true, decimals: 1 }));
    const valueTexts = slices.map((slice) => formatNumber(slice.value, props.valueFormat));
    const legendPercentWidth = widestOf(cx, percentTexts, legendFont);
    const legendValueWidth = widestOf(cx, valueTexts, legendFont);
    const legendLabelWidth = Math.min(
      PIE_LEGEND_LABEL_MAX,
      widestOf(cx, slices.map((slice) => slice.label), legendFont),
    );
    const legendWidth = 26 + legendLabelWidth + 24 + legendPercentWidth + 24 + legendValueWidth;
    const sideLegendLeft = box.width - PAD - legendWidth;
    const sideRadius = Math.min(span / 2 - 8, (sideLegendLeft - PAD - 48) / 2);
    const underRadius = Math.min((span - legendHeight) / 2 - 8, (box.width - 2 * PAD) * 0.35);
    const wide = box.width >= 900;
    const beside = wide || sideRadius >= underRadius;
    const radius = wide ? Math.min(span / 2 - 8, (box.width - 2 * PAD) * 0.3) : beside ? sideRadius : underRadius;
    if (radius * 2 < MIN_DIAMETER) {
      fail(name, "the pie has room for " + Math.max(0, Math.round(radius * 2)) + " points across in a " + box.width + "x" + box.height +
        " chart; the minimum is " + MIN_DIAMETER + ", so make the chart larger or drop the title");
    }
    const cx0 = beside ? PAD + radius + 8 : box.width / 2;
    const cy0 = header[0] + radius + 8;
    const labelRadius = donut > 0 ? (radius + radius * donut) / 2 : radius * 0.62;
    const amount = progress();
    const outer = radius;
    const inner = radius * donut;
    const sweepEnd = -Math.PI / 2 + Math.PI * 2 * amount;
    let angle = -Math.PI / 2;
    slices.forEach((slice) => {
      const share = slice.value / total;
      const start = angle;
      const end = Math.min(angle + share * Math.PI * 2, sweepEnd);
      angle += share * Math.PI * 2;
      if (share <= 0 || end <= start) return;
      cx.globalAlpha = 1;
      cx.fillStyle = slice.color;
      cx.strokeStyle = ink.surface;
      cx.lineWidth = GAP;
      const full = end - start >= Math.PI * 2 - 1e-9;
      cx.beginPath();
      cx.arc(cx0, cy0, outer, start, end);
      if (inner > 0) cx.arc(cx0, cy0, inner, end, start, true);
      else if (!full) cx.lineTo(cx0, cy0);
      cx.closePath();
      cx.fill();
      if (!full) cx.stroke();
      const percent = shareText(share);
      const arc = share * Math.PI * 2 * labelRadius;
      const textWidth = measure(cx, percent, VALUE_SIZE, 600);
      const ringRoom = inner > 0 ? outer - inner >= textWidth : true;
      if (share >= 0.08 && amount >= 1 && ringRoom && arc >= textWidth + 8) {
        const middle = (start + end) / 2;
        drawText(cx, percent, cx0 + Math.cos(middle) * labelRadius, cy0 + Math.sin(middle) * labelRadius, {
          size: VALUE_SIZE,
          weight: 600,
          color: inkOnFill(slice.color),
          align: "center",
          baseline: "middle",
          tabular: true,
        });
      }
    });
    if (inner >= 56) {
      const totalSize = Math.min(40, inner * 0.5);
      drawText(cx, "Total", cx0, cy0 - totalSize * 0.5, {
        size: TICK_SIZE,
        color: ink.secondary,
        align: "center",
        baseline: "bottom",
        alpha: amount,
      });
      drawText(cx, formatNumber(total, props.valueFormat), cx0, cy0 - totalSize * 0.4, {
        size: totalSize,
        weight: 700,
        color: ink.primary,
        align: "center",
        baseline: "top",
        tabular: true,
        alpha: amount,
      });
    }
    const legendLeft = wide ? Math.max(cx0 + outer + 40, box.width * 0.5) : beside ? sideLegendLeft : PAD;
    const legendRight = box.width - PAD;
    const percentRight = legendRight - legendValueWidth - 24;
    const labelRoom = percentRight - legendPercentWidth - 24 - (legendLeft + 26);
    if (labelRoom < Math.min(120, legendLabelWidth)) {
      fail(name, "the legend has " + Math.round(labelRoom) + " points for its labels; make the chart wider");
    }
    const top = beside ? cy0 - (slices.length * legendRow) / 2 : cy0 + radius + 24;
    slices.forEach((slice, index) => {
      const middle = top + index * legendRow + legendRow / 2;
      cx.globalAlpha = 1;
      cx.fillStyle = slice.color;
      cx.beginPath();
      cx.roundRect(legendLeft, middle - 7, 14, 14, RADIUS);
      cx.fill();
      drawText(cx, fitText(cx, slice.label, labelRoom, legendFont), legendLeft + 26, middle, {
        size: legendFont,
        color: ink.secondary,
        baseline: "middle",
      });
      drawText(cx, percentTexts[index], percentRight, middle, {
        size: legendFont,
        color: ink.primary,
        align: "right",
        baseline: "middle",
        tabular: true,
      });
      drawText(cx, valueTexts[index], legendRight, middle, {
        size: legendFont,
        color: ink.primary,
        align: "right",
        baseline: "middle",
        tabular: true,
      });
    });
  });
}

export type RaceChartProps = ChartBaseProps & {
  keyframes: Record<string, number>[];
  periods?: string[];
  top?: number;
  stepFrames?: number;
  colors?: Record<string, string>;
};

export function RaceChart(props: RaceChartProps) {
  const name = "RaceChart";
  const width = sizeOf(name, "width", props.width, 1280);
  const height = sizeOf(name, "height", props.height, 720);
  const progress = progressOf(name, () => props.progress, () => Math.max(1, props.keyframes.length - 1) * (props.stepFrames ?? DEFAULT_FRAMES));
  return chartCanvas(width, height, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.keyframes) || props.keyframes.length === 0) fail(name, "needs at least one keyframe");
    const frames = props.keyframes.length;
    const names: string[] = [];
    for (const frame of props.keyframes) {
      for (const key of Object.keys(frame)) if (names.indexOf(key) < 0) names.push(key);
    }
    if (names.length === 0) fail(name, "the keyframes name no entities");
    const values = props.keyframes.map((frame) =>
      names.map((key) => {
        const value = frame[key];
        if (value === undefined || Number.isNaN(value)) return 0;
        const checked = numberOf(name, 'value of "' + key + '"', value);
        if (checked < 0) fail(name, 'value of "' + key + '" is negative: ' + checked);
        return checked;
      })
    );
    const top = props.top ?? Math.min(8, names.length);
    if (!Number.isInteger(top) || top < 1) {
      fail(name, "top must be a whole number of at least 1, not " + String(props.top));
    }
    const everRanked = names.map(() => false);
    const peaks = names.map(() => 0);
    values.forEach((row) => {
      row.forEach((value, e) => {
        peaks[e] = Math.max(peaks[e], value);
      });
      row
        .map((value, e) => ({ value, e }))
        .sort((a, b) => b.value - a.value || a.e - b.e)
        .slice(0, top)
        .forEach(({ e }) => {
          everRanked[e] = true;
        });
    });
    const palette = names
      .map((_, e) => e)
      .filter((e) => everRanked[e] && props.colors?.[names[e]] === undefined)
      .sort((a, b) => peaks[b] - peaks[a] || a - b)
      .slice(0, ink.categorical.length);
    const colors = names.map((key, e) => {
      const explicit = props.colors?.[key];
      if (explicit !== undefined) return hexOf(name, 'color of "' + key + '"', explicit);
      const slot = palette.indexOf(e);
      return slot < 0 ? ink.neutral : ink.categorical[slot];
    });
    const periods = props.periods ?? [];
    if (periods.length > 0 && periods.length !== frames) {
      fail(name, "periods has " + periods.length + " labels for " + frames + " keyframes");
    }
    const stepFrames = props.stepFrames ?? DEFAULT_FRAMES;
    if (!Number.isInteger(stepFrames) || stepFrames < 1) {
      fail(name, "stepFrames must be a whole number of at least 1, not " + String(props.stepFrames));
    }
    const maxValue = Math.max(1e-9, ...values.map((row) => Math.max(...row)));
    const chrome = chromeOf(props, []);
    const valueFormat: NumberFormat = props.valueFormat ?? { decimals: 0 };
    const epsilon = maxValue * 0.004;
    const header = drawChrome(cx, box, ink, chrome);
    const periodRoom = periods.length > 0 ? 110 : 0;
    const nameWidth = Math.min(300, widestOf(cx, names, LABEL_SIZE) + 4);
    const rect: Rect = {
      left: PAD + nameWidth + 18,
      top: header[0],
      right: box.width - PAD - 130,
      bottom: header[1] - periodRoom,
    };
    checkRect(name, rect, box);
    const toX = scale([0, maxValue], [rect.left, rect.right]);
    const rowHeight = (rect.bottom - rect.top) / top;
    const amount = progress();
    const spread = Math.max(0, frames - 1) * amount;
    const at = Math.min(Math.floor(spread), Math.max(0, frames - 2));
    const fraction = frames > 1 ? spread - at : 0;
    const current = names.map((_, e) => (frames > 1 ? lerp(values[at][e], values[at + 1][e], fraction) : values[0][e]));
    const position = current.map((value, e) => {
      let rank = 0;
      current.forEach((other, j) => {
        if (j === e) return;
        rank += 1 / (1 + Math.exp(-(other - value) / epsilon));
      });
      return rank;
    });
    names.forEach((key, e) => {
      const alpha = clamp01(top - position[e]);
      if (alpha <= 0) return;
      const center = rect.top + (position[e] + 0.5) * rowHeight;
      const end = toX(current[e]);
      drawBar(cx, true, center, rowHeight * 0.8, rect.left, end, colors[e], alpha, true, true, 0);
      drawText(cx, fitText(cx, key, nameWidth, LABEL_SIZE), rect.left - 14, center, {
        size: LABEL_SIZE,
        color: ink.primary,
        align: "right",
        baseline: "middle",
        alpha,
      });
      drawText(cx, formatNumber(current[e], valueFormat), end + 10, center, {
        size: VALUE_SIZE + 4,
        weight: 600,
        color: ink.primary,
        baseline: "middle",
        tabular: true,
        alpha,
      });
    });
    if (periods.length > 0) {
      const index = Math.min(periods.length - 1, Math.round(spread));
      drawText(cx, periods[index], box.width - PAD, box.height - PAD, {
        size: 96,
        weight: 700,
        color: ink.secondary,
        align: "right",
        baseline: "bottom",
        tabular: true,
      });
    }
  });
}

export type GaugeProps = ChartBaseProps & {
  value: number;
  min?: number;
  max?: number;
  color?: string;
  label?: string;
};

export function Gauge(props: GaugeProps) {
  const name = "Gauge";
  const width = sizeOf(name, "width", props.width, 480);
  const height = sizeOf(name, "height", props.height, 340);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  return chartCanvas(width, height, (cx, box) => {
    const ink = inkOf(name, props.theme);
    const value = finiteOf(name, "value", props.value);
    const min = finiteOf(name, "min", props.min ?? 0);
    const max = finiteOf(name, "max", props.max ?? 100);
    if (!(min < max)) fail(name, "min must be below max, not " + min + " and " + max);
    if (value < min || value > max) fail(name, "value " + value + " is outside " + min + ".." + max);
    const color = hexOf(name, "color", props.color ?? ink.categorical[0]);
    const chrome = chromeOf(props, []);
    const label = props.label ?? "";
    const valueFormat: NumberFormat = props.valueFormat ?? { decimals: 0 };
    const header = drawChrome(cx, box, ink, chrome);
    const span = header[1] - header[0];
    const radius = Math.min(box.width * 0.4, (span - 60) * 0.95);
    checkRect(name, { left: 0, top: 0, right: radius * 2, bottom: radius * 2 }, box);
    const thickness = radius * 0.16;
    const centerX = box.width / 2;
    const centerY = header[0] + radius + thickness / 2 + 6;
    const amount = progress();
    const shown = min + (value - min) * amount;
    const fraction = (shown - min) / (max - min);
    cx.globalAlpha = 1;
    cx.lineCap = "round";
    cx.lineWidth = thickness;
    cx.strokeStyle = ink.grid;
    cx.beginPath();
    cx.arc(centerX, centerY, radius, Math.PI, Math.PI * 2);
    cx.stroke();
    if (fraction > 0) {
      cx.strokeStyle = color;
      cx.beginPath();
      cx.arc(centerX, centerY, radius, Math.PI, Math.PI + Math.PI * fraction);
      cx.stroke();
    }
    drawText(cx, formatNumber(shown, valueFormat), centerX, centerY - radius * 0.12, {
      size: radius * 0.42,
      weight: 700,
      color: ink.primary,
      align: "center",
      baseline: "alphabetic",
      tabular: true,
    });
    if (label !== "") {
      drawText(cx, fitText(cx, label, radius * 1.6, LABEL_SIZE), centerX, centerY + radius * 0.22, {
        size: LABEL_SIZE,
        color: ink.secondary,
        align: "center",
        baseline: "top",
      });
    }
    drawText(cx, formatNumber(min, props.valueFormat), centerX - radius, centerY + thickness / 2 + 14, {
      size: TICK_SIZE,
      color: ink.secondary,
      align: "center",
      baseline: "top",
      tabular: true,
    });
    drawText(cx, formatNumber(max, props.valueFormat), centerX + radius, centerY + thickness / 2 + 14, {
      size: TICK_SIZE,
      color: ink.secondary,
      align: "center",
      baseline: "top",
      tabular: true,
    });
  });
}

export type ProgressRingProps = {
  value: number;
  size?: number;
  thickness?: number;
  color?: string;
  label?: string;
  theme?: ChartTheme;
  progress?: ChartProgress;
  valueFormat?: NumberFormat;
};

export function ProgressRing(props: ProgressRingProps) {
  const name = "ProgressRing";
  const size = sizeOf(name, "size", props.size, 240);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  return chartCanvas(size, size, (cx) => {
    const ink = inkOf(name, props.theme);
    const value = finiteOf(name, "value", props.value);
    if (value < 0 || value > 1) fail(name, "value is a fraction from 0 to 1, not " + value);
    const thickness = sizeOf(name, "thickness", props.thickness, size * 0.08);
    if (thickness >= size / 2) fail(name, "thickness " + thickness + " leaves no ring in a " + size + " square");
    const color = hexOf(name, "color", props.color ?? ink.categorical[0]);
    const radius = size / 2 - thickness / 2 - 4;
    const label = props.label;
    const format: NumberFormat = props.valueFormat ?? { percent: true, decimals: 0 };
    const amount = progress();
    const shown = value * amount;
    cx.globalAlpha = 1;
    cx.lineCap = "round";
    cx.lineWidth = thickness;
    cx.strokeStyle = ink.grid;
    cx.beginPath();
    cx.arc(size / 2, size / 2, radius, 0, Math.PI * 2);
    cx.stroke();
    if (shown > 0) {
      cx.strokeStyle = color;
      cx.beginPath();
      cx.arc(size / 2, size / 2, radius, -Math.PI / 2, -Math.PI / 2 + Math.PI * 2 * shown);
      cx.stroke();
    }
    drawText(cx, label ?? formatNumber(shown, format), size / 2, size / 2, {
      size: size * 0.2,
      weight: 700,
      color: ink.primary,
      align: "center",
      baseline: "middle",
      tabular: true,
    });
  });
}

export type RadarChartProps = ChartBaseProps & {
  axes: string[];
  series: ChartSeries[];
  max?: number;
};

export function RadarChart(props: RadarChartProps) {
  const name = "RadarChart";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 640);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.axes) || props.axes.length < 3) {
      fail(name, "needs at least three axes, not " + (props.axes ?? []).length);
    }
    const axes = props.axes.map(String);
    const series = seriesOf(name, ink, props.series, axes.length);
    const values = series.flatMap((item) => item.values);
    const lowest = Math.min(0, ...values.filter((value) => !Number.isNaN(value)));
    if (lowest < 0) fail(name, "values need zero or more, not " + lowest);
    if (props.max !== undefined) checkInDomain(name, [0, props.max], values);
    const peak = Math.max(0, ...series.flatMap((item) => item.values.map((value) => (Number.isNaN(value) ? 0 : value))));
    const ticks = props.max !== undefined
      ? explicitTicks(name, "max", [0, finiteOf(name, "max", props.max)], 4)
      : niceTicks(0, Math.max(peak, 1e-9), 4);
    const showLegend = props.legend ?? series.length >= 2;
    const chrome = chromeOf(props, showLegend ? series.map((item) => ({ name: item.name, color: item.color })) : []);
    const top = ticks.max;
    return { ink, axes, series, values, ticks, chrome, top };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, axes, series, values, ticks, chrome, top } = layout();
    const header = drawChrome(cx, box, ink, chrome);
    const centerX = box.width / 2;
    const centerY = (header[0] + header[1]) / 2;
    const radius = Math.min((header[1] - header[0]) / 2 - 50, box.width / 2 - 120);
    if (radius * 2 < MIN_DIAMETER) {
      fail(name, "the radar is " + Math.round(radius * 2) + " points across in a " + box.width + "x" + box.height +
        " chart; the minimum is " + MIN_DIAMETER + ", so make the chart larger or drop the title and legend");
    }
    const vertex = (index: number, fraction: number) => {
      const angle = -Math.PI / 2 + (index * Math.PI * 2) / axes.length;
      return { x: centerX + Math.cos(angle) * radius * fraction, y: centerY + Math.sin(angle) * radius * fraction };
    };
    const ring = (fraction: number) => axes.map((_, index) => vertex(index, fraction));
    ticks.values.filter((value) => value > 0).forEach((value) => {
      strokeClosed(cx, ring(value / top), ink.grid, 1.5);
    });
    axes.forEach((axis, index) => {
      const outer = vertex(index, 1);
      strokeLine(cx, centerX, centerY, outer.x, outer.y, ink.grid, 1.5);
      const angle = -Math.PI / 2 + (index * Math.PI * 2) / axes.length;
      const side = Math.cos(angle);
      const label = vertex(index, 1 + 26 / radius);
      drawText(cx, fitText(cx, axis, 220, LABEL_SIZE), label.x, label.y, {
        size: LABEL_SIZE,
        color: ink.primary,
        align: side > 0.2 ? "left" : side < -0.2 ? "right" : "center",
        baseline: Math.sin(angle) > 0.5 ? "top" : Math.sin(angle) < -0.5 ? "bottom" : "middle",
      });
    });
    const amount = progress();
    series.forEach((item) => {
      const points = item.values.map((value, index) => vertex(index, (Number.isNaN(value) ? 0 : value / top) * amount));
      fillPath(cx, points, item.color, 0.18);
      strokeClosed(cx, points, item.color, LINE_WIDTH);
      points.forEach((point) => dot(cx, point.x, point.y, 4, item.color, 1, ink.surface));
    });
  });
}

function strokeClosed(cx: CanvasRenderingContext2D, points: Point[], color: string, width: number): void {
  strokePath(cx, points.concat([points[0]]), color, width, 1);
}

export type HeatmapProps = ChartBaseProps & {
  rows: string[];
  columns: string[];
  values: number[][];
  mode?: "sequential" | "diverging";
  domain?: [number, number];
  center?: number;
  cellLabels?: boolean;
};

export function Heatmap(props: HeatmapProps) {
  const name = "Heatmap";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 640);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.rows) || !Array.isArray(props.columns) || !Array.isArray(props.values)) {
      fail(name, "rows, columns and values must be arrays");
    }
    const rows = props.rows.map(String);
    const columns = props.columns.map(String);
    if (rows.length === 0 || columns.length === 0) fail(name, "needs at least one row and one column");
    if (props.values.length !== rows.length) {
      fail(name, props.values.length + " value rows for " + rows.length + " row labels");
    }
    const values = props.values.map((row, r) => {
      if (row.length !== columns.length) {
        fail(name, "row " + rows[r] + " has " + row.length + " values for " + columns.length + " columns");
      }
      return row.map((value) => numberOf(name, "cell in row " + rows[r], value));
    });
    const mode = props.mode ?? "sequential";
    if (mode !== "sequential" && mode !== "diverging") {
      fail(name, 'mode must be "sequential" or "diverging", not ' + JSON.stringify(mode));
    }
    const finite = values.flat().filter((value) => Number.isFinite(value));
    const center = mode === "diverging" ? (props.center ?? 0) : 0;
    let low = finite.length > 0 ? Math.min(...finite) : 0;
    let high = finite.length > 0 ? Math.max(...finite) : 1;
    if (mode === "diverging") {
      const reach = Math.max(Math.abs(low - center), Math.abs(high - center), 1e-9);
      low = center - reach;
      high = center + reach;
    }
    if (props.domain !== undefined) {
      low = finiteOf(name, "domain low", props.domain[0]);
      high = finiteOf(name, "domain high", props.domain[1]);
      checkInDomain(name, [low, high], values.flat());
    }
    if (!(low < high)) {
      high = low + 1;
    }
    if (mode === "diverging" && !(low <= center && center <= high)) {
      fail(name, "center " + center + " is outside the domain " + low + ".." + high);
    }
    const colorOfCell = (value: number): string => {
      if (mode === "sequential") return rampColor(clamp01((value - low) / (high - low)) * (RAMP.length - 1));
      if (value < center) {
        return mixColor(ink.neutral, ink.negative, center === low ? 0 : clamp01((center - value) / (center - low)));
      }
      return mixColor(ink.neutral, ink.positive, center === high ? 0 : clamp01((value - center) / (high - center)));
    };
    const showCells = props.cellLabels ?? rows.length * columns.length <= 60;
    const chrome = chromeOf(props, []);
    return { ink, rows, columns, values, center, colorOfCell, showCells, chrome, low, high };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, rows, columns, values, center, colorOfCell, showCells, chrome, low, high } = layout();
    const header = drawChrome(cx, box, ink, chrome);
    const rowRoom = Math.min(260, widestOf(cx, rows, LABEL_SIZE) + 4);
    const rect: Rect = {
      left: PAD + rowRoom + 18,
      top: header[0] + 34,
      right: box.width - PAD,
      bottom: header[1] - 64,
    };
    checkRect(name, rect, box);
    const cellWidth = (rect.right - rect.left) / columns.length;
    const cellHeight = (rect.bottom - rect.top) / rows.length;
    const count = rows.length + columns.length - 1;
    const rowStride = strideFor(rows.length, (candidate) => candidate * cellHeight >= LABEL_SIZE + 6);
    const columnStride = strideFor(columns.length, (candidate) =>
      labelIndices(columns.length, candidate).every((c) => measure(cx, columns[c], LABEL_SIZE) <= candidate * cellWidth - 6));
    const amount = progress();
    labelIndices(rows.length, rowStride).forEach((r) => {
      const middle = rect.top + (r + 0.5) * cellHeight;
      drawText(cx, fitText(cx, rows[r], rowRoom, LABEL_SIZE), rect.left - 14, middle, {
        size: LABEL_SIZE,
        color: ink.primary,
        align: "right",
        baseline: "middle",
      });
    });
    rows.forEach((_, r) => {
      columns.forEach((_column, c) => {
        const local = part(amount, r + c, count);
        const value = values[r][c];
        const x = rect.left + c * cellWidth + GAP / 2;
        const y = rect.top + r * cellHeight + GAP / 2;
        const w = cellWidth - GAP;
        const h = cellHeight - GAP;
        if (Number.isNaN(value)) {
          cx.globalAlpha = local;
          cx.strokeStyle = ink.grid;
          cx.lineWidth = 1.5;
          cx.setLineDash([4, 4]);
          cx.strokeRect(x, y, w, h);
          cx.setLineDash([]);
          return;
        }
        const fill = colorOfCell(value);
        drawShape(cx, x + (w * (1 - local)) / 2, y + (h * (1 - local)) / 2, w * local, h * local, RADIUS, fill, 1);
        if (showCells && local >= 1) {
          drawText(cx, formatNumber(value, props.valueFormat), x + w / 2, y + h / 2, {
            size: VALUE_SIZE,
            color: inkOnFill(fill),
            align: "center",
            baseline: "middle",
            tabular: true,
          });
        }
      });
    });
    labelIndices(columns.length, columnStride).forEach((c) => {
      drawText(cx, fitText(cx, columns[c], columnStride * cellWidth - 6, LABEL_SIZE), rect.left + (c + 0.5) * cellWidth, rect.top - 12, {
        size: LABEL_SIZE,
        color: ink.primary,
        align: "center",
        baseline: "bottom",
      });
    });
    const keyLeft = rect.left;
    const keyTop = header[1] - 30;
    const keySteps = 24;
    const keyWidth = Math.min(240, box.width - PAD - keyLeft);
    for (let step = 0; step < keySteps; step++) {
      const t = (step + 0.5) / keySteps;
      drawShape(
        cx,
        keyLeft + (step * keyWidth) / keySteps,
        keyTop,
        keyWidth / keySteps + 0.5,
        14,
        0,
        colorOfCell(lerp(low, high, t)),
        1,
      );
    }
    drawText(cx, formatNumber(low, props.valueFormat), keyLeft, keyTop + 22, {
      size: TICK_SIZE,
      color: ink.secondary,
      baseline: "top",
      tabular: true,
    });
    drawText(cx, formatNumber(high, props.valueFormat), keyLeft + keyWidth, keyTop + 22, {
      size: TICK_SIZE,
      color: ink.secondary,
      align: "right",
      baseline: "top",
      tabular: true,
    });
  });
}

function drawShape(
  cx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
  color: string,
  alpha: number,
): void {
  if (width <= 0 || height <= 0) return;
  cx.globalAlpha = alpha;
  cx.fillStyle = color;
  cx.beginPath();
  if (radius > 0) cx.roundRect(x, y, width, height, Math.min(radius, width / 2, height / 2));
  else cx.rect(x, y, width, height);
  cx.fill();
}

export type TreemapProps = ChartBaseProps & { data: ChartDatum[] };

type Cell = { index: number; area: number };
type Placed = { index: number; rect: Rect };

function worstRatio(row: Cell[], side: number): number {
  const sum = row.reduce((total, cell) => total + cell.area, 0);
  const largest = Math.max(...row.map((cell) => cell.area));
  const smallest = Math.min(...row.map((cell) => cell.area));
  return Math.max((side * side * largest) / (sum * sum), (sum * sum) / (side * side * smallest));
}

function layoutRow(row: Cell[], box: Rect, placed: Placed[]): Rect {
  const sum = row.reduce((total, cell) => total + cell.area, 0);
  const width = box.right - box.left;
  const height = box.bottom - box.top;
  if (width >= height) {
    const column = sum / height;
    let y = box.top;
    for (const cell of row) {
      const cellHeight = cell.area / column;
      placed.push({
        index: cell.index,
        rect: { left: box.left, top: y, right: box.left + column, bottom: y + cellHeight },
      });
      y += cellHeight;
    }
    return { left: box.left + column, top: box.top, right: box.right, bottom: box.bottom };
  }
  const strip = sum / width;
  let x = box.left;
  for (const cell of row) {
    const cellWidth = cell.area / strip;
    placed.push({ index: cell.index, rect: { left: x, top: box.top, right: x + cellWidth, bottom: box.top + strip } });
    x += cellWidth;
  }
  return { left: box.left, top: box.top + strip, right: box.right, bottom: box.bottom };
}

function squarify(cells: Cell[], rect: Rect): Placed[] {
  const placed: Placed[] = [];
  let box = rect;
  let row: Cell[] = [];
  let next = 0;
  while (next < cells.length) {
    const side = Math.min(box.right - box.left, box.bottom - box.top);
    const candidate = row.concat([cells[next]]);
    if (row.length === 0 || worstRatio(candidate, side) <= worstRatio(row, side)) {
      row = candidate;
      next += 1;
    } else {
      box = layoutRow(row, box, placed);
      row = [];
    }
  }
  if (row.length > 0) layoutRow(row, box, placed);
  return placed;
}

export function Treemap(props: TreemapProps) {
  const name = "Treemap";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.data) || props.data.length === 0) fail(name, "needs at least one item");
    const items = props.data.map((datum, index) => {
      const value = finiteOf(name, 'item "' + datum.label + '" value', datum.value);
      if (value < 0) fail(name, 'item "' + datum.label + '" value ' + value + " is negative");
      return { label: datum.label, value, index, color: colorOf(name, ink, index, datum.color, "item " + (index + 1)) };
    });
    const total = items.reduce((sum, item) => sum + item.value, 0);
    const chrome = chromeOf(props, []);
    const sorted = items.filter((item) => item.value > 0).sort((a, b) => b.value - a.value);
    return { ink, items, total, chrome, sorted };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, items, total, chrome, sorted } = layout();
    const header = drawChrome(cx, box, ink, chrome);
    const area = { left: PAD, top: header[0], right: box.width - PAD, bottom: header[1] };
    checkRect(name, area, box);
    const scaleArea = ((area.right - area.left) * (area.bottom - area.top)) / (total > 0 ? total : 1);
    const placed = squarify(sorted.map((item) => ({ index: item.index, area: item.value * scaleArea })), area);
    const amount = progress();
    placed.forEach((entry, order) => {
      const item = items[entry.index];
      const local = part(amount, order, placed.length);
      if (local <= 0) return;
      const full = entry.rect;
      const middleX = (full.left + full.right) / 2;
      const middleY = (full.top + full.bottom) / 2;
      const inset = GAP / 2;
      const w = (full.right - full.left - 2 * inset) * local;
      const h = (full.bottom - full.top - 2 * inset) * local;
      drawShape(cx, middleX - w / 2, middleY - h / 2, w, h, RADIUS, item.color, 1);
      const cellWidth = full.right - full.left;
      const cellHeight = full.bottom - full.top;
      if (cellWidth > 90 && cellHeight > 56 && local >= 1) {
        const textColor = inkOnFill(item.color);
        drawText(cx, fitText(cx, item.label, cellWidth - 20, LABEL_SIZE, 600), full.left + 12, full.top + 12, {
          size: LABEL_SIZE,
          weight: 600,
          color: textColor,
          baseline: "top",
        });
        drawText(cx, formatNumber(item.value, props.valueFormat), full.left + 12, full.top + 42, {
          size: VALUE_SIZE,
          color: textColor,
          baseline: "top",
          tabular: true,
        });
      }
    });
  });
}

export type FunnelProps = ChartBaseProps & { stages: ChartDatum[] };

export function Funnel(props: FunnelProps) {
  const name = "Funnel";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 540);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.stages) || props.stages.length === 0) fail(name, "needs at least one stage");
    const stages = props.stages.map((stage, index) => {
      const value = finiteOf(name, 'stage "' + stage.label + '" value', stage.value);
      if (value < 0) fail(name, 'stage "' + stage.label + '" value ' + value + " is negative");
      return { label: stage.label, value, index };
    });
    const peak = Math.max(...stages.map((stage) => stage.value));
    if (!(peak > 0)) fail(name, "every stage is zero; at least one needs a value above zero");
    const ramp = ink.light ? [3, 11] : [2, 10];
    const chrome = chromeOf(props, []);
    return { ink, stages, peak, ramp, chrome };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, stages, peak, ramp, chrome } = layout();
    const header = drawChrome(cx, box, ink, chrome);
    const labelWidth = box.width * 0.24;
    const notes = stages.map((stage, row) =>
      row > 0 && stages[row - 1].value > 0
        ? formatNumber(stage.value / stages[row - 1].value, { percent: true, decimals: 0 }) + " of previous"
        : ""
    );
    const valueWidth = Math.max(
      box.width * 0.18,
      widestOf(cx, notes, TICK_SIZE) + 24,
      widestOf(cx, stages.map((stage) => formatNumber(stage.value, props.valueFormat)), VALUE_SIZE + 4) + 24,
    );
    const regionLeft = PAD + labelWidth;
    const regionRight = box.width - PAD - valueWidth;
    const rect: Rect = { left: PAD, top: header[0], right: box.width - PAD, bottom: header[1] };
    checkRect(name, rect, box);
    const rowHeight = (rect.bottom - rect.top) / stages.length;
    const barHeight = Math.min(rowHeight * 0.78, 110);
    const middleX = (regionLeft + regionRight) / 2;
    const amount = progress();
    stages.forEach((stage, row) => {
      const local = part(amount, row, stages.length);
      const center = rect.top + (row + 0.5) * rowHeight;
      const t = stages.length > 1 ? row / (stages.length - 1) : 0;
      const fill = rampColor(lerp(ramp[0], ramp[1], t));
      const fullWidth = (stage.value / peak) * (regionRight - regionLeft);
      const barWidth = Math.max(0, fullWidth * local);
      drawShape(cx, middleX - barWidth / 2, center - barHeight / 2, barWidth, barHeight, RADIUS + 2, fill, 1);
      drawText(cx, fitText(cx, stage.label, labelWidth - 20, LABEL_SIZE), PAD, center, {
        size: LABEL_SIZE,
        color: ink.primary,
        baseline: "middle",
        alpha: local,
      });
      drawText(
        cx,
        formatNumber(stage.value, props.valueFormat),
        box.width - PAD,
        row > 0 && stages[row - 1].value > 0 ? center - 11 : center,
        {
          size: VALUE_SIZE + 4,
          weight: 600,
          color: ink.primary,
          align: "right",
          baseline: "middle",
          tabular: true,
          alpha: local,
        },
      );
      if (row > 0 && stages[row - 1].value > 0) {
        drawText(
          cx,
          formatNumber(stage.value / stages[row - 1].value, { percent: true, decimals: 0 }) + " of previous",
          box.width - PAD,
          center + 13,
          { size: TICK_SIZE, color: ink.secondary, align: "right", baseline: "middle", tabular: true, alpha: local },
        );
      }
    });
  });
}

export type AnimatedTableColumn = {
  label: string;
  align?: "left" | "right";
  format?: NumberFormat;
};

export type AnimatedTableProps = Omit<ChartBaseProps, "height"> & {
  columns: AnimatedTableColumn[];
  rows: (string | number)[][];
  rowHeight?: number;
};

export function AnimatedTable(props: AnimatedTableProps) {
  if (isAudioPass()) return null;
  const name = "AnimatedTable";
  const ink = inkOf(name, props.theme);
  if (!Array.isArray(props.columns) || props.columns.length === 0) fail(name, "needs at least one column");
  if (!Array.isArray(props.rows)) fail(name, "rows must be an array");
  const columns = props.columns.length;
  props.rows.forEach((row, r) => {
    if (row.length !== columns) fail(name, "row " + r + " has " + row.length + " cells for " + columns + " columns");
    row.forEach((cell, c) => {
      if (typeof cell === "number") numberOf(name, "row " + r + " column " + c, cell);
      else if (typeof cell !== "string") {
        fail(name, "row " + r + " column " + c + " must be text or a number, not " + String(cell));
      }
    });
  });
  const rowHeight = sizeOf(name, "rowHeight", props.rowHeight, 64);
  const width = sizeOf(name, "width", props.width, 960);
  const headerHeight = 56;
  const chromeHeight = (props.title ? TITLE_SIZE + 10 : 0) + (props.subtitle ? SUBTITLE_SIZE + 12 : 0) +
    (props.caption ? CAPTION_SIZE + 14 : 0);
  const height = PAD + chromeHeight + 16 + headerHeight + props.rows.length * rowHeight + PAD;
  const chrome = chromeOf(props, []);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const weights = props.columns.map((_, c) => (c === 0 ? 1.6 : 1));
  const weightSum = weights.reduce((total, weight) => total + weight, 0);
  const aligns = props.columns.map((column, c) =>
    column.align ?? (props.rows.some((row) => typeof row[c] === "number") ? "right" : "left")
  );
  return chartCanvas(width, height, (cx, box) => {
    chartFont = ink.font;
    const header = drawChrome(cx, box, ink, chrome);
    const left = PAD;
    const right = box.width - PAD;
    const usable = right - left;
    const starts: number[] = [];
    let cursor = left;
    weights.forEach((weight) => {
      starts.push(cursor);
      cursor += (usable * weight) / weightSum;
    });
    const widths = weights.map((weight) => (usable * weight) / weightSum);
    const top = header[0] + 16;
    const textX = (c: number) => (aligns[c] === "right" ? starts[c] + widths[c] - 16 : starts[c] + 16);
    props.columns.forEach((column, c) => {
      drawText(cx, fitText(cx, column.label, widths[c] - 32, TICK_SIZE, 600), textX(c), top + headerHeight / 2, {
        size: TICK_SIZE,
        weight: 600,
        color: ink.secondary,
        align: aligns[c],
        baseline: "middle",
      });
    });
    strokeLine(cx, left, top + headerHeight, right, top + headerHeight, ink.axis, 2);
    const amount = progress();
    props.rows.forEach((row, r) => {
      const local = part(amount, r, props.rows.length);
      const middle = top + headerHeight + r * rowHeight + rowHeight / 2 + (1 - local) * 14;
      row.forEach((cell, c) => {
        const text = typeof cell === "number"
          ? formatNumber(cell * local, props.columns[c].format)
          : fitText(cx, cell, widths[c] - 32, LABEL_SIZE);
        drawText(cx, text, textX(c), middle, {
          size: LABEL_SIZE,
          color: ink.primary,
          align: aligns[c],
          baseline: "middle",
          tabular: typeof cell === "number",
          alpha: local,
        });
      });
      strokeLine(
        cx,
        left,
        top + headerHeight + (r + 1) * rowHeight,
        right,
        top + headerHeight + (r + 1) * rowHeight,
        ink.grid,
        1.5,
      );
    });
  });
}

type Plane = {
  rect: Rect;
  xTicks: Ticks;
  yTicks: Ticks;
  toX: (value: number) => number;
  toY: (value: number) => number;
};

function clampTo(value: number, low: number, high: number): number {
  return value < low ? low : value > high ? high : value;
}

function chromeFrame(props: ChartBaseProps, height: number): Range {
  const top = PAD + (props.title ? TITLE_SIZE + 10 : 0) + (props.subtitle ? SUBTITLE_SIZE + 12 : 0);
  const bottom = height - PAD - (props.caption ? CAPTION_SIZE + 14 : 0);
  return [top, bottom];
}

function planeOf(cx: CanvasRenderingContext2D, name: string, props: ChartBaseProps, box: Box, x: Range, y: Range): Plane {
  const [top, bottom] = chromeFrame(props, box.height);
  const yTicks = fitTicks(cx, (count) => explicitTicks(name, "y", y, count), 6, bottom - top - 48, undefined);
  const yWidest = widestOf(cx, yTicks.values.map((value) => tickText(value, yTicks, undefined)), TICK_SIZE);
  const rect: Rect = {
    left: PAD + Math.max(64, yWidest + 18),
    top: top + 8,
    right: box.width - PAD - 10,
    bottom: bottom - 40,
  };
  checkRect(name, rect, box);
  const xTicks = fitTicks(cx, (count) => explicitTicks(name, "x", x, count), 8, rect.right - rect.left, undefined);
  return {
    rect,
    xTicks,
    yTicks,
    toX: scale(x, [rect.left, rect.right]),
    toY: scale(y, [rect.bottom, rect.top]),
  };
}

function paintPlane(cx: CanvasRenderingContext2D, ink: Ink, plane: Plane, reveal: number, grid: boolean): void {
  const { rect, xTicks, yTicks, toX, toY } = plane;
  if (grid) {
    cx.save();
    xTicks.values.forEach((tick) => strokeLine(cx, toX(tick), rect.top, toX(tick), rect.bottom, ink.grid, 1.5));
    yTicks.values.forEach((tick) => strokeLine(cx, rect.left, toY(tick), rect.right, toY(tick), ink.grid, 1.5));
    cx.restore();
  }
  const axisY = clampTo(toY(0), rect.top, rect.bottom);
  const axisX = clampTo(toX(0), rect.left, rect.right);
  strokeLine(cx, rect.left, axisY, rect.left + (rect.right - rect.left) * reveal, axisY, ink.axis, 2);
  strokeLine(cx, axisX, rect.bottom, axisX, rect.bottom - (rect.bottom - rect.top) * reveal, ink.axis, 2);
  xTicks.values.forEach((tick) => {
    drawText(cx, tickText(tick, xTicks, undefined), toX(tick), rect.bottom + 12, {
      size: TICK_SIZE,
      color: ink.secondary,
      align: "center",
      baseline: "top",
      tabular: true,
      alpha: reveal,
    });
  });
  yTicks.values.forEach((tick) => {
    drawText(cx, tickText(tick, yTicks, undefined), rect.left - 12, toY(tick), {
      size: TICK_SIZE,
      color: ink.secondary,
      align: "right",
      baseline: "middle",
      tabular: true,
      alpha: reveal,
    });
  });
}

function sampleCurve(
  at: (t: number) => Point | null,
  t0: number,
  t1: number,
  count: number,
  toPixel: (point: Point) => Point,
  jump: number,
): (Point | null)[] {
  const pixelAt = (t: number): Point | null => {
    const point = at(t);
    return point === null ? null : toPixel(point);
  };
  const out: (Point | null)[] = [];
  const refine = (ta: number, tb: number, pa: Point, pb: Point, depth: number): void => {
    const tm = (ta + tb) / 2;
    const pm = pixelAt(tm);
    if (pm === null) {
      out.push(null);
      return;
    }
    const span = Math.hypot(pb.x - pa.x, pb.y - pa.y);
    const deviation = Math.hypot(pm.x - (pa.x + pb.x) / 2, pm.y - (pa.y + pb.y) / 2);
    if (depth < MAX_DEPTH && (deviation > 0.3 || span > jump)) {
      refine(ta, tm, pa, pm, depth + 1);
      out.push(pm);
      refine(tm, tb, pm, pb, depth + 1);
    } else if (span > jump) out.push(null);
  };
  let ta = t0;
  let pa = pixelAt(t0);
  if (pa !== null) out.push(pa);
  for (let i = 1; i <= count; i++) {
    const tb = t0 + ((t1 - t0) * i) / count;
    const pb = pixelAt(tb);
    if (pa !== null && pb !== null) {
      refine(ta, tb, pa, pb, 0);
      out.push(pb);
    } else if (pb !== null) {
      out.push(null);
      out.push(pb);
    } else if (pa !== null) out.push(null);
    ta = tb;
    pa = pb;
  }
  return out;
}

function quantileRange(values: number[]): Range {
  const sorted = values.filter((value) => Number.isFinite(value)).sort((a, b) => a - b);
  if (sorted.length === 0) return [-1, 1];
  const at = (fraction: number) => sorted[Math.min(sorted.length - 1, Math.floor(fraction * (sorted.length - 1)))];
  let low = at(0.02);
  let high = at(0.98);
  if (!(low < high)) {
    low -= 1;
    high += 1;
  }
  const pad = (high - low) * 0.08;
  const ticks = niceTicks(low - pad, high + pad, 6);
  return [ticks.min, ticks.max];
}

function paintCurve(
  cx: CanvasRenderingContext2D,
  runs: Point[][],
  color: string,
  progress: number,
  span: (a: Point, b: Point) => number,
): void {
  cx.save();
  runs.forEach((run) => strokePath(cx, revealed(run, progress, span), color, LINE_WIDTH, 1));
  cx.restore();
}

export type AxesProps = ChartBaseProps & {
  x: [number, number];
  y: [number, number];
  grid?: boolean;
};

export function Axes(props: AxesProps) {
  const name = "Axes";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 640);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  return chartCanvas(width, height, (cx, box) => {
    const ink = inkOf(name, props.theme);
    const plane = planeOf(cx, name, props, box, props.x, props.y);
    const chrome = chromeOf(props, []);
    const grid = props.grid ?? true;
    drawChrome(cx, box, ink, chrome);
    paintPlane(cx, ink, plane, progress(), grid);
  });
}

export type FunctionPlotProps = ChartBaseProps & {
  fn: (x: number) => number;
  x?: [number, number];
  y?: [number, number];
  draw?: boolean;
  color?: string;
  grid?: boolean;
  samples?: number;
};

export function FunctionPlot(props: FunctionPlotProps) {
  const name = "FunctionPlot";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 640);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (typeof props.fn !== "function") fail(name, "fn must be a function of x, not " + String(props.fn));
    const x = props.x ?? [-5, 5];
    const samples = props.samples ?? 240;
    if (!Number.isInteger(samples) || samples < 8 || samples > 4096) {
      fail(name, "samples must be a whole number from 8 to 4096, not " + String(props.samples));
    }
    const sample = (at: number): Point | null => {
      const value = props.fn(at);
      if (typeof value !== "number") {
        fail(name, "fn returned " + String(value) + " at x = " + at + "; it must return a number");
      }
      return Number.isFinite(value) ? { x: at, y: value } : null;
    };
    const yRange: Range = props.y ?? quantileRange(Array.from({ length: 512 }, (_, i) => {
      const point = sample(x[0] + ((x[1] - x[0]) * i) / 511);
      return point === null ? NaN : point.y;
    }));
    const plane = planeOf(cx, name, props, box, x, yRange);
    const rect = plane.rect;
    const toPixel = (point: Point): Point => ({ x: plane.toX(point.x), y: plane.toY(point.y) });
    const jump = 2 * (rect.right - rect.left + rect.bottom - rect.top);
    const runs = runsOf(sampleCurve(sample, x[0], x[1], samples, toPixel, jump));
    const chrome = chromeOf(props, []);
    const draw = props.draw ?? true;
    const color = hexOf(name, "color", props.color ?? ink.categorical[0]);
    const grid = props.grid ?? true;
    return { ink, x, samples, plane, rect, runs, chrome, draw, color, grid };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, x, samples, plane, rect, runs, chrome, draw, color, grid } = layout();
    drawChrome(cx, box, ink, chrome);
    const amount = progress();
    paintPlane(cx, ink, plane, amount, grid);
    cx.save();
    clipTo(cx, rect);
    paintCurve(cx, runs, color, draw ? amount : 1, xSpan);
    cx.restore();
  });
}

export type ParametricPlotProps = ChartBaseProps & {
  fn: (t: number) => [number, number];
  t?: [number, number];
  x?: [number, number];
  y?: [number, number];
  color?: string;
  grid?: boolean;
  samples?: number;
};

export function ParametricPlot(props: ParametricPlotProps) {
  const name = "ParametricPlot";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 640);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (typeof props.fn !== "function") fail(name, "fn must be a function of t, not " + String(props.fn));
    const range = props.t ?? [0, Math.PI * 2];
    if (!(range[0] < range[1])) fail(name, "t must be [from, to] with from below to, not [" + range + "]");
    const samples = props.samples ?? 320;
    if (!Number.isInteger(samples) || samples < 8 || samples > 4096) {
      fail(name, "samples must be a whole number from 8 to 4096, not " + String(props.samples));
    }
    const sample = (t: number): Point | null => {
      const pair = props.fn(t);
      if (!Array.isArray(pair) || pair.length !== 2) fail(name, "fn must return [x, y], not " + String(pair));
      const [px, py] = pair;
      return Number.isFinite(px) && Number.isFinite(py) ? { x: px, y: py } : null;
    };
    const probe = Array.from({ length: 512 }, (_, i) => sample(range[0] + ((range[1] - range[0]) * i) / 511));
    const xRange: Range = props.x ?? quantileRange(probe.map((point) => (point === null ? NaN : point.x)));
    const yRange: Range = props.y ?? quantileRange(probe.map((point) => (point === null ? NaN : point.y)));
    const plane = planeOf(cx, name, props, box, xRange, yRange);
    const rect = plane.rect;
    const toPixel = (point: Point): Point => ({ x: plane.toX(point.x), y: plane.toY(point.y) });
    const jump = 2 * (rect.right - rect.left + rect.bottom - rect.top);
    const runs = runsOf(sampleCurve(sample, range[0], range[1], samples, toPixel, jump));
    const chrome = chromeOf(props, []);
    const color = hexOf(name, "color", props.color ?? ink.categorical[0]);
    const showGrid = props.grid ?? true;
    return { ink, plane, rect, runs, chrome, color, showGrid };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, plane, rect, runs, chrome, color, showGrid } = layout();
    drawChrome(cx, box, ink, chrome);
    const amount = progress();
    paintPlane(cx, ink, plane, amount, showGrid);
    cx.save();
    clipTo(cx, rect);
    paintCurve(cx, runs, color, amount, lengthSpan);
    cx.restore();
  });
}

export type VectorFieldProps = ChartBaseProps & {
  field: (x: number, y: number) => [number, number];
  x?: [number, number];
  y?: [number, number];
  columns?: number;
  rows?: number;
};

export function VectorField(props: VectorFieldProps) {
  const name = "VectorField";
  const width = sizeOf(name, "width", props.width, 960);
  const height = sizeOf(name, "height", props.height, 640);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (typeof props.field !== "function") fail(name, "field must be a function of (x, y), not " + String(props.field));
    const x = props.x ?? [-5, 5];
    const y = props.y ?? [-5, 5];
    const plane = planeOf(cx, name, props, box, x, y);
    const columns = props.columns ?? 16;
    const rows = props.rows ?? 10;
    if (!Number.isInteger(columns) || columns < 1 || !Number.isInteger(rows) || rows < 1) {
      fail(name, "columns and rows must be whole numbers of at least 1");
    }
    const cellWidth = (plane.rect.right - plane.rect.left) / columns;
    const cellHeight = (plane.rect.bottom - plane.rect.top) / rows;
    const samples: { cx: number; cy: number; dx: number; dy: number; magnitude: number }[] = [];
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < columns; c++) {
        const gx = x[0] + ((c + 0.5) / columns) * (x[1] - x[0]);
        const gy = y[0] + ((r + 0.5) / rows) * (y[1] - y[0]);
        const vector = props.field(gx, gy);
        if (!Array.isArray(vector) || vector.length !== 2) fail(name, "field must return [u, v], not " + String(vector));
        const [u, v] = vector;
        if (!Number.isFinite(u) || !Number.isFinite(v)) continue;
        samples.push({
          cx: plane.rect.left + (c + 0.5) * cellWidth,
          cy: plane.rect.top + (r + 0.5) * cellHeight,
          dx: u,
          dy: -v,
          magnitude: Math.hypot(u, v),
        });
      }
    }
    const peak = Math.max(1e-12, ...samples.map((sample) => sample.magnitude));
    const longest = Math.min(cellWidth, cellHeight) * 0.9;
    const chrome = chromeOf(props, []);
    return { ink, plane, samples, peak, longest, chrome };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, plane, samples, peak, longest, chrome } = layout();
    drawChrome(cx, box, ink, chrome);
    const amount = progress();
    paintPlane(cx, ink, plane, amount, false);
    samples.forEach((sample, index) => {
      const local = part(amount, index, samples.length);
      if (local <= 0 || sample.magnitude === 0) return;
      const length = longest * (sample.magnitude / peak) * local;
      const ux = sample.dx / sample.magnitude;
      const uy = sample.dy / sample.magnitude;
      const tipX = sample.cx + (ux * length) / 2;
      const tipY = sample.cy + (uy * length) / 2;
      const tailX = sample.cx - (ux * length) / 2;
      const tailY = sample.cy - (uy * length) / 2;
      const head = Math.min(length * 0.3, 14);
      const color = rampColor((sample.magnitude / peak) * (RAMP.length - 1));
      cx.globalAlpha = 1;
      cx.strokeStyle = color;
      cx.fillStyle = color;
      cx.lineWidth = 2.5;
      cx.lineCap = "round";
      cx.beginPath();
      cx.moveTo(tailX, tailY);
      cx.lineTo(tipX, tipY);
      cx.stroke();
      if (local >= 1) {
        cx.beginPath();
        cx.moveTo(tipX, tipY);
        const heading = Math.atan2(uy, ux);
        cx.lineTo(tipX - head * Math.cos(heading - 0.45), tipY - head * Math.sin(heading - 0.45));
        cx.lineTo(tipX - head * Math.cos(heading + 0.45), tipY - head * Math.sin(heading + 0.45));
        cx.closePath();
        cx.fill();
      }
    });
  });
}

export type NumberLinePoint = {
  value: number;
  label?: string;
  color?: string;
  open?: boolean;
};

export type NumberLineProps = ChartBaseProps & {
  min: number;
  max: number;
  points?: NumberLinePoint[];
  interval?: [number, number];
  color?: string;
};

export function NumberLine(props: NumberLineProps) {
  const name = "NumberLine";
  const width = sizeOf(name, "width", props.width, 1280);
  const height = sizeOf(name, "height", props.height, 240);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  return chartCanvas(width, height, (cx, box) => {
    const ink = inkOf(name, props.theme);
    const low = finiteOf(name, "min", props.min);
    const high = finiteOf(name, "max", props.max);
    if (!(low < high)) fail(name, "min must be below max, not " + low + " and " + high);
    const points = props.points ?? [];
    if (!Array.isArray(points)) fail(name, "points must be an array, not " + String(props.points));
    points.forEach((point) => {
      finiteOf(name, "point", point.value);
      if (point.value < low || point.value > high) {
        fail(name, "point " + point.value + " is outside " + low + ".." + high);
      }
    });
    if (props.interval !== undefined && !(props.interval[0] <= props.interval[1])) {
      fail(name, "interval must be [from, to] with from at most to, not [" + props.interval + "]");
    }
    const chrome = chromeOf(props, []);
    const color = hexOf(name, "color", props.color ?? ink.axis);
    const [top, bottom] = chromeFrame(props, height);
    drawChrome(cx, box, ink, chrome);
    const left = PAD + 30;
    const right = box.width - PAD - 30;
    const ticks = fitTicks(cx, (count) => explicitTicks(name, "min and max", [low, high], count), 10, right - left, props.valueFormat);
    const lineY = (top + bottom) / 2 + 10;
    const toX = scale([low, high], [left, right]);
    const amount = progress();
    const reach = left + (right - left) * amount;
    strokeLine(cx, left, lineY, reach, lineY, color, 3);
    ticks.values.forEach((tick) => {
      strokeLine(cx, toX(tick), lineY - 8, toX(tick), lineY + 8, color, 2);
      drawText(cx, tickText(tick, ticks, props.valueFormat), toX(tick), lineY + 18, {
        size: TICK_SIZE,
        color: ink.secondary,
        align: "center",
        baseline: "top",
        tabular: true,
        alpha: amount,
      });
    });
    if (props.interval !== undefined) {
      const [from, to] = props.interval;
      cx.globalAlpha = 0.9;
      cx.strokeStyle = ink.categorical[0];
      cx.lineWidth = 12;
      cx.lineCap = "butt";
      cx.beginPath();
      cx.moveTo(toX(from), lineY);
      cx.lineTo(Math.min(toX(to), reach), lineY);
      cx.stroke();
    }
    points.forEach((point, index) => {
      const x = toX(point.value);
      if (x > reach + 0.5) return;
      const fill = point.color ?? ink.categorical[index % ink.categorical.length];
      if (point.open === true) dot(cx, x, lineY, 10, ink.surface, 1, fill);
      else dot(cx, x, lineY, 10, fill, 1, ink.surface);
      if (point.label !== undefined) {
        drawText(cx, fitText(cx, point.label, 240, LABEL_SIZE), x, lineY - 26, {
          size: LABEL_SIZE,
          color: ink.primary,
          align: "center",
          baseline: "bottom",
        });
      }
    });
  });
}

export type MatrixProps = Omit<ChartBaseProps, "width" | "height"> & {
  rows: (number | string)[][];
  cellWidth?: number;
  cellHeight?: number;
  cellFormat?: NumberFormat;
};

export function Matrix(props: MatrixProps) {
  const name = "Matrix";
  const ink = inkOf(name, props.theme);
  if (
    !Array.isArray(props.rows) || props.rows.length === 0 || !Array.isArray(props.rows[0]) || props.rows[0].length === 0
  ) {
    fail(name, "needs at least one row with at least one entry");
  }
  const columns = props.rows[0].length;
  props.rows.forEach((row, r) => {
    if (!Array.isArray(row) || row.length !== columns) {
      fail(name, "row " + r + " has " + (row as unknown[]).length + " entries for " + columns + " columns");
    }
    row.forEach((cell) => {
      if (typeof cell === "number") finiteOf(name, "entry", cell);
      else if (typeof cell !== "string") fail(name, "entries must be numbers or text, not " + String(cell));
    });
  });
  const cellWidth = sizeOf(name, "cellWidth", props.cellWidth, 120);
  const cellHeight = sizeOf(name, "cellHeight", props.cellHeight, 96);
  const width = columns * cellWidth + 2 * PAD;
  const height = props.rows.length * cellHeight + 2 * PAD;
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const count = props.rows.length * columns;
  return chartCanvas(width, height, (cx) => {
    chartFont = ink.font;
    const amount = progress();
    const left = PAD + 8;
    const right = width - PAD - 8;
    const top = PAD;
    const bottom = height - PAD;
    const bracket = (x: number, direction: number) => {
      cx.globalAlpha = 1;
      cx.strokeStyle = ink.primary;
      cx.lineWidth = 3;
      cx.lineCap = "square";
      cx.beginPath();
      cx.moveTo(x + direction * 12, top);
      cx.lineTo(x, top);
      cx.lineTo(x, bottom);
      cx.lineTo(x + direction * 12, bottom);
      cx.stroke();
    };
    bracket(left, 1);
    bracket(right, -1);
    props.rows.forEach((row, r) => {
      row.forEach((cell, c) => {
        const local = part(amount, r * columns + c, count);
        const x = PAD + c * cellWidth + cellWidth / 2;
        const y = PAD + r * cellHeight + cellHeight / 2 + (1 - local) * 12;
        const text = typeof cell === "number"
          ? formatNumber(cell, props.cellFormat)
          : fitText(cx, cell, cellWidth - 16, LABEL_SIZE);
        drawText(cx, text, x, y, {
          size: LABEL_SIZE + 4,
          color: ink.primary,
          align: "center",
          baseline: "middle",
          tabular: typeof cell === "number",
          alpha: local,
        });
      });
    });
  });
}

export type FlowNode = { id: string; label: string; color?: string };
export type FlowEdge = { from: string; to: string; label?: string };

export type FlowDiagramProps = ChartBaseProps & {
  nodes: FlowNode[];
  edges: FlowEdge[];
  direction?: "horizontal" | "vertical";
  nodeWidth?: number;
  nodeHeight?: number;
};

export function FlowDiagram(props: FlowDiagramProps) {
  const name = "FlowDiagram";
  const width = sizeOf(name, "width", props.width, 1280);
  const height = sizeOf(name, "height", props.height, 640);
  const nodeWidth = sizeOf(name, "nodeWidth", props.nodeWidth, 200);
  const nodeHeight = sizeOf(name, "nodeHeight", props.nodeHeight, 84);
  const progress = progressOf(name, () => props.progress, () => DEFAULT_FRAMES);
  const layout = layoutCache({ width, height }, (cx, box) => {
    const ink = inkOf(name, props.theme);
    if (!Array.isArray(props.nodes) || props.nodes.length === 0) fail(name, "needs at least one node");
    const direction = props.direction ?? "horizontal";
    if (direction !== "horizontal" && direction !== "vertical") {
      fail(name, 'direction must be "horizontal" or "vertical", not ' + JSON.stringify(direction));
    }
    const index = new Map<string, number>();
    props.nodes.forEach((node, at) => {
      if (index.has(node.id)) fail(name, "node id " + node.id + " appears twice");
      index.set(node.id, at);
    });
    const edges = (props.edges ?? []).map((edge) => {
      const from = index.get(edge.from);
      const to = index.get(edge.to);
      if (from === undefined) fail(name, "edge starts at unknown node " + edge.from);
      if (to === undefined) fail(name, "edge ends at unknown node " + edge.to);
      if (from === to) fail(name, "edge " + edge.from + " loops back to itself");
      return { from: from as number, to: to as number, label: edge.label };
    });
    const count = props.nodes.length;
    const state: number[] = new Array(count).fill(0);
    const back = new Set<number>();
    const visit = (u: number): void => {
      state[u] = 1;
      edges.forEach((edge, e) => {
        if (edge.from !== u) return;
        if (state[edge.to] === 1) back.add(e);
        else if (state[edge.to] === 0) visit(edge.to);
      });
      state[u] = 2;
    };
    for (let u = 0; u < count; u++) if (state[u] === 0) visit(u);
    const forward = edges.filter((_, e) => !back.has(e));
    const layer: number[] = new Array(count).fill(0);
    for (let pass = 0; pass < count; pass++) {
      forward.forEach((edge) => {
        layer[edge.to] = Math.max(layer[edge.to], layer[edge.from] + 1);
      });
    }
    const layers = Math.max(...layer) + 1;
    const columns: number[][] = Array.from({ length: layers }, () => []);
    props.nodes.forEach((_, n) => columns[layer[n]].push(n));
    const position = new Array<number>(count).fill(0);
    columns.forEach((column) => column.forEach((n, at) => (position[n] = at)));
    for (let sweep = 0; sweep < 3; sweep++) {
      for (let l = 1; l < layers; l++) {
        const barycenter = (n: number) => {
          const sources = forward.filter((edge) => edge.to === n).map((edge) => position[edge.from]);
          return sources.length === 0 ? position[n] : sources.reduce((total, value) => total + value, 0) / sources.length;
        };
        columns[l].sort((a, b) => barycenter(a) - barycenter(b));
        columns[l].forEach((n, at) => (position[n] = at));
      }
    }
    const frame = chromeFrame(props, height);
    const top = frame[0];
    const bottom = frame[1];
    const horizontal = direction === "horizontal";
    const mainLength = horizontal ? width - 2 * PAD - nodeWidth : bottom - top - nodeHeight;
    const crossLength = horizontal ? bottom - top : width - 2 * PAD;
    const chromeHeight = height - (bottom - top);
    const along = horizontal ? nodeWidth : nodeHeight;
    const across = horizontal ? nodeHeight : nodeWidth;
    if (layers > 1 && mainLength / (layers - 1) < along + 24) {
      const need = (horizontal ? 2 * PAD : chromeHeight) + along + (layers - 1) * (along + 24);
      fail(
        name,
        layers + " layers need a " + (horizontal ? "width" : "height") + " of " + need + " points, but the chart is " +
          (horizontal ? width : height) + "; make the diagram larger or pass a smaller " +
          (horizontal ? "nodeWidth" : "nodeHeight"),
      );
    }
    const widest = Math.max(...columns.map((column) => column.length));
    if (widest > 1 && crossLength / widest < across + 12) {
      const need = (horizontal ? chromeHeight : 2 * PAD) + widest * (across + 12);
      fail(
        name,
        widest + " nodes in one layer need a " + (horizontal ? "height" : "width") + " of " + need +
          " points, but the chart is " + (horizontal ? height : width) + "; make the diagram larger or pass a smaller " +
          (horizontal ? "nodeHeight" : "nodeWidth"),
      );
    }
    const centers = props.nodes.map((_, n) => {
      const l = layer[n];
      const main = layers > 1
        ? (horizontal ? PAD + nodeWidth / 2 : top + nodeHeight / 2) + (l * mainLength) / (layers - 1)
        : (horizontal ? width / 2 : (top + bottom) / 2);
      const slots = columns[l].length;
      const slot = position[n];
      const cross = (horizontal ? top : PAD) + ((slot + 0.5) * crossLength) / slots;
      return horizontal ? { x: main, y: cross } : { x: cross, y: main };
    });
    const routes = edges.map((edge, e) => {
      const a = centers[edge.from];
      const b = centers[edge.to];
      const reverse = back.has(e);
      const side = 120;
      const start = reverse
        ? horizontal ? { x: a.x, y: a.y + nodeHeight / 2 } : { x: a.x + nodeWidth / 2, y: a.y }
        : horizontal
        ? { x: a.x + nodeWidth / 2, y: a.y }
        : { x: a.x, y: a.y + nodeHeight / 2 };
      const end = reverse
        ? horizontal ? { x: b.x, y: b.y + nodeHeight / 2 } : { x: b.x + nodeWidth / 2, y: b.y }
        : horizontal
        ? { x: b.x - nodeWidth / 2, y: b.y }
        : { x: b.x, y: b.y - nodeHeight / 2 };
      const c1 = reverse
        ? horizontal ? { x: a.x, y: a.y + side } : { x: a.x + side, y: a.y }
        : horizontal
        ? { x: (start.x + end.x) / 2, y: start.y }
        : { x: start.x, y: (start.y + end.y) / 2 };
      const c2 = reverse
        ? horizontal ? { x: b.x, y: b.y + side } : { x: b.x + side, y: b.y }
        : horizontal
        ? { x: (start.x + end.x) / 2, y: end.y }
        : { x: end.x, y: (start.y + end.y) / 2 };
      const curve: Point[] = [];
      for (let j = 0; j <= 32; j++) {
        const t = j / 32;
        const u = 1 - t;
        curve.push({
          x: u * u * u * start.x + 3 * u * u * t * c1.x + 3 * u * t * t * c2.x + t * t * t * end.x,
          y: u * u * u * start.y + 3 * u * u * t * c1.y + 3 * u * t * t * c2.y + t * t * t * end.y,
        });
      }
      return { start, end, c1, c2, curve, length: totalSpan(curve, lengthSpan) };
    });
    const chrome = chromeOf(props, []);
    return { ink, edges, layer, layers, bottom, horizontal, mainLength, centers, routes, chrome };
  });
  return chartCanvas(width, height, (cx, box) => {
    const { ink, edges, layer, layers, bottom, horizontal, mainLength, centers, routes, chrome } = layout();
    drawChrome(cx, box, ink, chrome);
    const amount = progress();
    const labelRoom = Math.max(60, layers > 1 ? mainLength / (layers - 1) - (horizontal ? nodeWidth : nodeHeight) - 16 : 220);
    routes.forEach((route, e) => {
      const local = part(amount, e, routes.length);
      if (local <= 0) return;
      const edge = edges[e];
      cx.globalAlpha = 1;
      cx.strokeStyle = ink.axis;
      cx.lineWidth = 2.5;
      cx.lineCap = "round";
      cx.setLineDash([route.length, route.length]);
      cx.lineDashOffset = route.length * (1 - local);
      cx.beginPath();
      cx.moveTo(route.start.x, route.start.y);
      cx.bezierCurveTo(route.c1.x, route.c1.y, route.c2.x, route.c2.y, route.end.x, route.end.y);
      cx.stroke();
      cx.setLineDash([]);
      if (local >= 1) {
        const before = route.curve[route.curve.length - 2];
        const angle = Math.atan2(route.end.y - before.y, route.end.x - before.x);
        cx.fillStyle = ink.axis;
        cx.beginPath();
        cx.moveTo(route.end.x, route.end.y);
        cx.lineTo(route.end.x - 14 * Math.cos(angle - 0.42), route.end.y - 14 * Math.sin(angle - 0.42));
        cx.lineTo(route.end.x - 14 * Math.cos(angle + 0.42), route.end.y - 14 * Math.sin(angle + 0.42));
        cx.closePath();
        cx.fill();
        if (edge.label !== undefined) {
          const middle = route.curve[16];
          drawText(cx, fitText(cx, edge.label, labelRoom, TICK_SIZE), middle.x, middle.y - 14, {
            size: TICK_SIZE,
            color: ink.secondary,
            align: "center",
            baseline: "bottom",
          });
        }
      }
    });
    props.nodes.forEach((node, n) => {
      const local = part(amount, layer[n], layers);
      if (local <= 0) return;
      const at = centers[n];
      const color = node.color === undefined ? undefined : hexOf(name, "node color", node.color);
      const stroke = color ?? ink.axis;
      const fill = color ?? ink.neutral;
      const w = nodeWidth * local;
      const h = nodeHeight * local;
      cx.globalAlpha = 1;
      cx.fillStyle = fill;
      cx.globalAlpha = color === undefined ? 1 : 0.18;
      cx.beginPath();
      cx.roundRect(at.x - w / 2, at.y - h / 2, w, h, 14);
      cx.fill();
      cx.globalAlpha = 1;
      cx.strokeStyle = stroke;
      cx.lineWidth = 2.5;
      cx.stroke();
      if (local >= 1) {
        const lines = wrapText(cx, node.label, nodeWidth - 24, LABEL_SIZE, 2);
        const lineHeight = LABEL_SIZE + 6;
        const startY = at.y - ((lines.length - 1) * lineHeight) / 2;
        lines.forEach((line, row) => {
          drawText(cx, line, at.x, startY + row * lineHeight, {
            size: LABEL_SIZE,
            color: ink.primary,
            align: "center",
            baseline: "middle",
          });
        });
      }
    });
  });
}
