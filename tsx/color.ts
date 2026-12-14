import { parseColor, type Rgba } from "./color-parse";
import { interpolate, type InterpolateOptions } from "./math";

export type ColorSpace = "rgb" | "oklab" | "oklch" | "hsl";

export type InterpolateColorOptions = InterpolateOptions & { space?: ColorSpace };

type Triple = [number, number, number];
type PerceptualSpace = Exclude<ColorSpace, "rgb">;

const COLOR_SPACES: readonly ColorSpace[] = ["rgb", "oklab", "oklch", "hsl"];

function fail(message: string): never {
  throw new Error(message);
}

const ACHROMATIC_CHROMA = 0.0001;
const STOP_CACHE_LIMIT = 512;
type ParsedStops = { colors: Rgba[]; alphas: number[]; allOpaque: boolean };
const parsedStops = new Map<string, ParsedStops>();
const spacedStops = new Map<string, Triple[]>();

function colorsKey(colors: string[]): string {
  const len = colors.length;
  if (len === 2) return `${colors[0]}\0${colors[1]}`;
  if (len === 3) return `${colors[0]}\0${colors[1]}\0${colors[2]}`;
  return colors.join("\0");
}

function remembered<T>(cache: Map<string, T>, key: string, make: () => T): T {
  const hit = cache.get(key);
  if (hit !== undefined) return hit;
  const made = make();
  if (cache.size >= STOP_CACHE_LIMIT) cache.clear();
  cache.set(key, made);
  return made;
}

function clamp01(value: number): number {
  return value <= 0 ? 0 : value >= 1 ? 1 : value;
}

function interpolatePremultiplied(
  input: number,
  inputRange: number[],
  parsed: ParsedStops,
  options: InterpolateOptions,
): string {
  const colors = parsed.colors;
  const alpha = parsed.allOpaque ? 1 : clamp01(interpolate(input, inputRange, parsed.alphas, options));
  if (alpha === 0) return "rgba(0, 0, 0, 0)";
  const len = colors.length;
  const rs = new Array<number>(len);
  const gs = new Array<number>(len);
  const bs = new Array<number>(len);
  for (let i = 0; i < len; i++) {
    const c = colors[i];
    const a = c[3];
    rs[i] = c[0] * a;
    gs[i] = c[1] * a;
    bs[i] = c[2] * a;
  }
  const r = Math.round(Math.min(255, Math.max(0, interpolate(input, inputRange, rs, options) / alpha)));
  const g = Math.round(Math.min(255, Math.max(0, interpolate(input, inputRange, gs, options) / alpha)));
  const b = Math.round(Math.min(255, Math.max(0, interpolate(input, inputRange, bs, options) / alpha)));
  return `rgba(${r}, ${g}, ${b}, ${Math.round(alpha * 10000) / 10000})`;
}

function fillTransparent(colors: Rgba[]): Rgba[] {
  return colors.map((color, index) => {
    if (color[3] > 0) return color;
    for (let distance = 1; distance < colors.length; distance++) {
      const donor = [colors[index - distance], colors[index + distance]].find(
        (candidate) => candidate !== undefined && candidate[3] > 0,
      );
      if (donor !== undefined) return [donor[0], donor[1], donor[2], 0];
    }
    return color;
  });
}

function linearize(channel: number): number {
  const value = channel / 255;
  return value <= 0.04045 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
}

function encode(linear: number): number {
  const value = linear <= 0.0031308 ? 12.92 * linear : 1.055 * Math.pow(linear, 1 / 2.4) - 0.055;
  return clamp01(value);
}

function toOklab(color: Rgba): Triple {
  const r = linearize(color[0]);
  const g = linearize(color[1]);
  const b = linearize(color[2]);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

function oklabToSrgb([lightness, a, b]: Triple): Triple {
  const l = Math.pow(lightness + 0.3963377774 * a + 0.2158037573 * b, 3);
  const m = Math.pow(lightness - 0.1055613458 * a - 0.0638541728 * b, 3);
  const s = Math.pow(lightness - 0.0894841775 * a - 1.291485548 * b, 3);
  return [
    encode(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
    encode(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
    encode(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
  ];
}

function rgbToHsl(color: Rgba): Triple {
  const r = color[0] / 255;
  const g = color[1] / 255;
  const b = color[2] / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const lightness = (max + min) / 2;
  const chroma = max - min;
  if (chroma === 0) return [Number.NaN, 0, lightness];
  const saturation = chroma / (1 - Math.abs(2 * lightness - 1));
  const sector =
    max === r ? ((g - b) / chroma + 6) % 6 : max === g ? (b - r) / chroma + 2 : (r - g) / chroma + 4;
  return [sector * 60, saturation, lightness];
}

function hslToSrgb([hue, saturation, lightness]: Triple): Triple {
  const chroma = (1 - Math.abs(2 * lightness - 1)) * saturation;
  const sector = ((((hue % 360) + 360) % 360) / 60);
  const x = chroma * (1 - Math.abs((sector % 2) - 1));
  const [r, g, b] =
    sector < 1
      ? [chroma, x, 0]
      : sector < 2
        ? [x, chroma, 0]
        : sector < 3
          ? [0, chroma, x]
          : sector < 4
            ? [0, x, chroma]
            : sector < 5
              ? [x, 0, chroma]
              : [chroma, 0, x];
  const offset = lightness - chroma / 2;
  return [clamp01(r + offset), clamp01(g + offset), clamp01(b + offset)];
}

function toSpace(color: Rgba, space: PerceptualSpace): Triple {
  if (space === "hsl") return rgbToHsl(color);
  const lab = toOklab(color);
  if (space === "oklab") return lab;
  const chroma = Math.hypot(lab[1], lab[2]);
  const hue = chroma < ACHROMATIC_CHROMA ? Number.NaN : (Math.atan2(lab[2], lab[1]) * 180) / Math.PI;
  return [lab[0], chroma, hue];
}

function fromSpace(values: Triple, space: PerceptualSpace): Triple {
  if (space === "hsl") return hslToSrgb(values);
  if (space === "oklab") return oklabToSrgb(values);
  const radians = (values[2] * Math.PI) / 180;
  return oklabToSrgb([values[0], values[1] * Math.cos(radians), values[1] * Math.sin(radians)]);
}

function segmentOf(input: number, inputRange: number[]): number {
  let segment = 0;
  while (segment < inputRange.length - 2 && input >= inputRange[segment + 1]) segment++;
  return segment;
}

function hueSweep(from: Triple, to: Triple, index: number): [number, number] {
  const start = Number.isNaN(from[index]) ? to[index] : from[index];
  if (Number.isNaN(start)) return [0, 0];
  const end = Number.isNaN(to[index]) ? start : to[index];
  let sweep = end - start;
  while (sweep > 180) sweep -= 360;
  while (sweep <= -180) sweep += 360;
  return [start, sweep];
}

function interpolateInSpace(
  input: number,
  inputRange: number[],
  parsed: ParsedStops,
  points: Triple[],
  space: PerceptualSpace,
  options: InterpolateOptions,
): string {
  const rangeLen = inputRange.length;
  if (!Number.isFinite(input)) fail("interpolate: input must be a finite number");
  if (rangeLen < 2) fail("interpolate: inputRange needs at least two values");
  if (rangeLen !== parsed.colors.length) fail("interpolate: inputRange and outputRange differ in length");
  for (let i = 0; i < rangeLen; i++) {
    if (!Number.isFinite(inputRange[i])) fail("interpolate: inputRange values must be finite");
  }
  for (let i = 1; i < rangeLen; i++) {
    if (!(inputRange[i] > inputRange[i - 1])) fail("interpolate: inputRange must be strictly increasing");
  }
  const steps = options.posterize;
  if (steps !== undefined && !(Number.isInteger(steps) && steps >= 1)) {
    fail(`interpolate: posterize must be a whole number of steps from 1, not ${steps}`);
  }
  const easing = options.easing;
  if (easing !== undefined && typeof easing !== "function" && easing.length !== rangeLen - 1) {
    fail(`interpolate: easing needs one function per segment, ${rangeLen - 1}, not ${easing.length}`);
  }

  const alpha = parsed.allOpaque ? 1 : clamp01(interpolate(input, inputRange, parsed.alphas, options));
  const first = inputRange[0];
  const last = inputRange[rangeLen - 1];
  const left = options.extrapolateLeft ?? "extend";
  const right = options.extrapolateRight ?? "extend";
  let at = input;
  let segment = 0;
  let progress: number;
  if (at < first && left === "clamp") {
    segment = 0;
    progress = 0;
  } else if (at > last && right === "clamp") {
    segment = rangeLen - 2;
    progress = 1;
  } else {
    if (at < first && left === "wrap") {
      const span = last - first;
      at = first + ((((at - first) % span) + span) % span);
    } else if (at > last && right === "wrap") {
      const span = last - first;
      at = first + ((((at - first) % span) + span) % span);
    }
    if (at >= first && at <= last) {
      segment = segmentOf(at, inputRange);
    } else if (at > last) {
      segment = rangeLen - 2;
    }
    const a = inputRange[segment];
    const b = inputRange[segment + 1];
    let p = (at - a) / (b - a);
    if (easing !== undefined) {
      const ease = typeof easing === "function" ? easing : easing[segment];
      if (ease !== undefined) p = ease(p);
    }
    if (steps !== undefined) p = Math.floor(p * steps + 1e-9) / steps;
    progress = p;
  }
  const from = points[segment];
  const to = points[segment + 1];
  let v0: number;
  let v1: number;
  let v2: number;
  if (space === "oklab") {
    v0 = from[0] + (to[0] - from[0]) * progress;
    v1 = from[1] + (to[1] - from[1]) * progress;
    v2 = from[2] + (to[2] - from[2]) * progress;
  } else if (space === "hsl") {
    const hue = hueSweep(from, to, 0);
    v0 = hue[0] + hue[1] * progress;
    v1 = from[1] + (to[1] - from[1]) * progress;
    v2 = from[2] + (to[2] - from[2]) * progress;
  } else {
    const hue = hueSweep(from, to, 2);
    v0 = from[0] + (to[0] - from[0]) * progress;
    v1 = from[1] + (to[1] - from[1]) * progress;
    v2 = hue[0] + hue[1] * progress;
  }
  const rgb = fromSpace([v0, v1, v2], space);
  const r = Math.round(rgb[0] * 255);
  const g = Math.round(rgb[1] * 255);
  const b = Math.round(rgb[2] * 255);
  return `rgba(${r}, ${g}, ${b}, ${Math.round(alpha * 10000) / 10000})`;
}

export function interpolateColors(
  input: number,
  inputRange: number[],
  colors: string[],
  options: InterpolateColorOptions = {},
): string {
  if (options.extrapolateLeft === "identity" || options.extrapolateRight === "identity") {
    fail('interpolateColors: extrapolate "identity" is not supported: it would return the input as a color channel');
  }
  const space = options.space ?? "rgb";
  if (!COLOR_SPACES.includes(space)) {
    fail(`interpolateColors: unknown space "${space}"; supported: rgb, oklab, oklch, hsl`);
  }
  const key = colorsKey(colors);
  const parsed = remembered(parsedStops, key, () => {
    const list = colors.map((text) => parseColor(text, "interpolateColors"));
    const alphas = list.map((color) => color[3]);
    const allOpaque = alphas.every((a) => a === 1);
    return { colors: list, alphas, allOpaque };
  });
  if (space === "rgb") return interpolatePremultiplied(input, inputRange, parsed, options);
  const points = remembered(spacedStops, space + "\0" + key, () =>
    fillTransparent(parsed.colors).map((color) => toSpace(color, space)),
  );
  return interpolateInSpace(input, inputRange, parsed, points, space, options);
}

export function blendColors(from: string, to: string, t: number, space: ColorSpace = "rgb"): string {
  if (!Number.isFinite(t)) fail(`blendColors: t must be a finite number, got ${t}`);
  return interpolateColors(t, [0, 1], [from, to], { space, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
}
