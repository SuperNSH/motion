// Deterministic math for motion: interpolation, easing, springs and seeded
// randomness. Nothing here reads time or a global, so a frame is a pure
// function of its inputs.

/** How a value outside `inputRange` is treated. */
export type Extrapolate = "clamp" | "extend" | "identity";

export type InterpolateOptions = {
  easing?: (progress: number) => number;
  extrapolateLeft?: Extrapolate;
  extrapolateRight?: Extrapolate;
};

export type SpringConfig = {
  mass?: number;
  stiffness?: number;
  damping?: number;
  /** Stop at `to` instead of passing it and settling back. */
  overshootClamping?: boolean;
};

export type SpringOptions = {
  frame: number;
  fps: number;
  config?: SpringConfig;
  from?: number;
  to?: number;
  /** Stretch the spring so it settles at this frame. */
  durationInFrames?: number;
};

function fail(message: string): never {
  throw new Error(message);
}

function segment(
  input: number,
  inputRange: number[],
  outputRange: number[],
  where: "left" | "right",
  easing: ((progress: number) => number) | undefined,
): number {
  const last = inputRange.length - 2;
  const i = where === "left" ? 0 : last;
  const a = inputRange[i];
  const b = inputRange[i + 1];
  const progress = (input - a) / (b - a);
  const eased = easing ? easing(progress) : progress;
  return outputRange[i] + (outputRange[i + 1] - outputRange[i]) * eased;
}

/**
 * Maps `input` from `inputRange` onto `outputRange`, linearly between
 * the range's values and with `easing` applied to each segment's progress.
 */
export function interpolate(
  input: number,
  inputRange: number[],
  outputRange: number[],
  options: InterpolateOptions = {},
): number {
  if (!Number.isFinite(input)) fail("interpolate: input must be a finite number");
  if (inputRange.length < 2) fail("interpolate: inputRange needs at least two values");
  if (inputRange.length !== outputRange.length) fail("interpolate: inputRange and outputRange differ in length");
  for (let i = 0; i < inputRange.length; i++) {
    if (!Number.isFinite(inputRange[i])) fail("interpolate: inputRange values must be finite");
    if (!Number.isFinite(outputRange[i])) fail("interpolate: outputRange values must be finite");
  }
  for (let i = 1; i < inputRange.length; i++) {
    if (!(inputRange[i] > inputRange[i - 1])) fail("interpolate: inputRange must be strictly increasing");
  }
  const { easing, extrapolateLeft = "extend", extrapolateRight = "extend" } = options;
  const first = inputRange[0];
  const last = inputRange[inputRange.length - 1];
  if (input < first) {
    if (extrapolateLeft === "identity") return input;
    if (extrapolateLeft === "clamp") return outputRange[0];
    return segment(input, inputRange, outputRange, "left", easing);
  }
  if (input > last) {
    if (extrapolateRight === "identity") return input;
    if (extrapolateRight === "clamp") return outputRange[outputRange.length - 1];
    return segment(input, inputRange, outputRange, "right", easing);
  }
  let i = 0;
  while (i < inputRange.length - 2 && input >= inputRange[i + 1]) i++;
  const a = inputRange[i];
  const b = inputRange[i + 1];
  const progress = (input - a) / (b - a);
  return outputRange[i] + (outputRange[i + 1] - outputRange[i]) * (easing ? easing(progress) : progress);
}

/** An sRGB color: channels in 0..255, alpha in 0..1. */
type Rgba = [number, number, number, number];

const HEX_COLOR = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/;
const FUNCTION_COLOR = /^rgba?\((.*)\)$/;
const NUMBER_TEXT = /^[+-]?(\d+\.?\d*|\.\d+)$/;

function parseColor(text: string): Rgba {
  const value = text.trim().toLowerCase();
  if (value === "transparent") return [0, 0, 0, 0];
  const hex = HEX_COLOR.exec(value);
  if (hex) {
    const digits = hex[1].length <= 4 ? [...hex[1]].map((digit) => digit + digit).join("") : hex[1];
    const byte = (at: number) => parseInt(digits.slice(at, at + 2), 16);
    return [byte(0), byte(2), byte(4), digits.length === 8 ? byte(6) / 255 : 1];
  }
  const functional = FUNCTION_COLOR.exec(value);
  if (functional) {
    const parts = functional[1].split(",").map((part) => part.trim());
    if ((parts.length === 3 || parts.length === 4) && parts.every((part) => NUMBER_TEXT.test(part))) {
      const [r, g, b] = parts.slice(0, 3).map(Number);
      const a = parts.length === 4 ? Number(parts[3]) : 1;
      if ([r, g, b].every((channel) => channel >= 0 && channel <= 255) && a >= 0 && a <= 1) return [r, g, b, a];
    }
  }
  return fail('interpolateColors: unknown color "' + text + '"; supported: #rgb, #rgba, #rrggbb, #rrggbbaa, rgb(r, g, b), rgba(r, g, b, a), transparent');
}

/**
 * Interpolates CSS colors (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `transparent`)
 * and returns an `rgba()` string. Channels are interpolated premultiplied by alpha, so a fade from
 * `transparent` keeps the hue instead of passing through black.
 */
export function interpolateColors(
  input: number,
  inputRange: number[],
  colors: string[],
  options: InterpolateOptions = {},
): string {
  if (options.extrapolateLeft === "identity" || options.extrapolateRight === "identity") {
    fail('interpolateColors: extrapolate "identity" is not supported: it would return the input as a color channel');
  }
  const parsed = colors.map(parseColor);
  const along = (pick: (color: Rgba) => number) => interpolate(input, inputRange, parsed.map(pick), options);
  const alpha = Math.min(1, Math.max(0, along((color) => color[3])));
  const channel = (index: 0 | 1 | 2) => {
    if (alpha === 0) return 0;
    const premultiplied = along((color) => color[index] * color[3]);
    return Math.min(255, Math.max(0, premultiplied / alpha));
  };
  const [r, g, b] = [channel(0), channel(1), channel(2)].map(Math.round);
  return `rgba(${r}, ${g}, ${b}, ${Math.round(alpha * 10000) / 10000})`;
}

type Ease = (progress: number) => number;

function bezier(x1: number, y1: number, x2: number, y2: number): Ease {
  // The solver inverts x(t), which is only monotone while both x control
  // points are in 0..1.
  if (!Number.isFinite(x1) || !Number.isFinite(x2) || x1 < 0 || x1 > 1 || x2 < 0 || x2 > 1) {
    fail("Easing.bezier: x1 and x2 must be finite and between 0 and 1");
  }
  if (!Number.isFinite(y1) || !Number.isFinite(y2)) fail("Easing.bezier: y1 and y2 must be finite");
  const cx = 3 * x1;
  const bx = 3 * (x2 - x1) - cx;
  const ax = 1 - cx - bx;
  const cy = 3 * y1;
  const by = 3 * (y2 - y1) - cy;
  const ay = 1 - cy - by;
  const sampleX = (t: number) => ((ax * t + bx) * t + cx) * t;
  const sampleY = (t: number) => ((ay * t + by) * t + cy) * t;
  const slopeX = (t: number) => (3 * ax * t + 2 * bx) * t + cx;
  const solve = (x: number) => {
    let t = x;
    for (let i = 0; i < 8; i++) {
      const error = sampleX(t) - x;
      if (Math.abs(error) < 1e-7) return t;
      const slope = slopeX(t);
      if (Math.abs(slope) < 1e-6) break;
      t -= error / slope;
    }
    let low = 0;
    let high = 1;
    t = x;
    for (let i = 0; i < 32; i++) {
      if (Math.abs(sampleX(t) - x) < 1e-7) return t;
      if (sampleX(t) < x) low = t;
      else high = t;
      t = (low + high) / 2;
    }
    return t;
  };
  return (t) => (t <= 0 ? 0 : t >= 1 ? 1 : sampleY(solve(t)));
}

/** CSS-like easings, each taking a progress in `0..=1`. */
export const Easing = {
  linear: ((t) => t) as Ease,
  quad: ((t) => t * t) as Ease,
  cubic: ((t) => t * t * t) as Ease,
  sin: ((t) => 1 - Math.cos((t * Math.PI) / 2)) as Ease,
  exp: ((t) => (t === 0 ? 0 : Math.pow(2, 10 * (t - 1)))) as Ease,
  circle: ((t) => 1 - Math.sqrt(1 - t * t)) as Ease,
  bezier,
  in(ease: Ease): Ease {
    return ease;
  },
  out(ease: Ease): Ease {
    return (t) => 1 - ease(1 - t);
  },
  inOut(ease: Ease): Ease {
    return (t) => (t < 0.5 ? ease(t * 2) / 2 : 1 - ease((1 - t) * 2) / 2);
  },
};

/** The spring's progress at `seconds`, from rest at 0 to 1. */
function springValue(zeta: number, omega: number, seconds: number): number {
  if (zeta < 1) {
    const damped = omega * Math.sqrt(1 - zeta * zeta);
    return 1 - Math.exp(-zeta * omega * seconds) * (Math.cos(damped * seconds) + ((zeta * omega) / damped) * Math.sin(damped * seconds));
  }
  if (zeta === 1) {
    return 1 - Math.exp(-omega * seconds) * (1 + omega * seconds);
  }
  // Two negative real roots with r1 * r2 = omega^2. r1 comes from r2: subtracting in r1 cancels for large zeta.
  const root = omega * Math.sqrt(zeta * zeta - 1);
  const r2 = -zeta * omega - root;
  const r1 = (omega * omega) / r2;
  return 1 - (r2 * Math.exp(r1 * seconds) - r1 * Math.exp(r2 * seconds)) / (r2 - r1);
}

const SETTLE_THRESHOLD = 0.001;
const SETTLE_LIMIT_SECONDS = 60;
const SETTLE_STEP = 1 / 240;
const settleCache = new Map<string, number>();

/** The time after which the spring stays within `threshold` of its target (sampled every 1/240 s). */
function springSettleSeconds(omega: number, zeta: number, threshold: number): number {
  const key = omega + ":" + zeta + ":" + threshold;
  const hit = settleCache.get(key);
  if (hit !== undefined) return hit;
  const step = SETTLE_STEP;
  let settle = 0;
  for (let t = 0; t < SETTLE_LIMIT_SECONDS; t += step) {
    // NaN counts as unsettled: a NaN comparison is false, so it must not read as "within".
    if (!(Math.abs(1 - springValue(zeta, omega, t)) <= threshold)) settle = t + step;
  }
  settleCache.set(key, settle);
  return settle;
}

/** The natural frequency and damping ratio of a spring config, checked. */
function springRate(config: SpringConfig): { omega: number; zeta: number } {
  const mass = config.mass ?? 1;
  const stiffness = config.stiffness ?? 100;
  const damping = config.damping ?? 10;
  if (!Number.isFinite(mass) || mass <= 0) fail("spring: config.mass must be finite and positive");
  if (!Number.isFinite(stiffness) || stiffness <= 0) fail("spring: config.stiffness must be finite and positive");
  if (!Number.isFinite(damping) || damping < 0) fail("spring: config.damping must be finite and not negative");
  return { omega: Math.sqrt(stiffness / mass), zeta: damping / (2 * Math.sqrt(stiffness * mass)) };
}

/**
 * A closed-form damped spring: the frame's value between `from` and `to`.
 * It is a pure function of the frame, so every worker computes the same value.
 */
export function spring(options: SpringOptions): number {
  if (!Number.isFinite(options.frame)) fail("spring: frame must be a finite number");
  if (!Number.isFinite(options.fps) || options.fps <= 0) fail("spring: fps must be finite and positive");
  const from = options.from ?? 0;
  const to = options.to ?? 1;
  if (!Number.isFinite(from) || !Number.isFinite(to)) fail("spring: from and to must be finite");
  const duration = options.durationInFrames;
  if (duration !== undefined && (!Number.isFinite(duration) || duration <= 0)) {
    fail("spring: durationInFrames must be finite and positive");
  }
  const config = options.config ?? {};
  const { omega, zeta } = springRate(config);
  const fps = options.fps;
  const frame = Math.max(0, options.frame);
  let seconds = frame / fps;
  if (duration !== undefined) seconds = (frame / duration) * springSettleSeconds(omega, zeta, SETTLE_THRESHOLD);
  // The stretched spring is over at the end: the target exactly, not within
  // the settle tolerance.
  let value = duration !== undefined && frame >= duration ? 1 : springValue(zeta, omega, seconds);
  if (config.overshootClamping) value = to >= from ? Math.min(value, 1) : Math.max(value, 1);
  // A finite but huge configuration overflows the closed form: the envelope
  // has decayed long before it, so the spring is at rest.
  if (!Number.isFinite(value)) value = 1;
  return from + (to - from) * value;
}

export type MeasureSpringOptions = {
  fps: number;
  config?: SpringConfig;
  /** How close to the target counts as settled; 0.001 unless set. */
  threshold?: number;
};

/**
 * The frame from which `spring()` (with the same config) stays within `threshold` of its target.
 * Throws for a spring that does not settle within 60 s, such as one with no damping.
 */
export function measureSpring(options: MeasureSpringOptions): number {
  if (!Number.isFinite(options.fps) || options.fps <= 0) fail("measureSpring: fps must be finite and positive");
  const threshold = options.threshold ?? SETTLE_THRESHOLD;
  if (!Number.isFinite(threshold) || threshold <= 0 || threshold >= 1) {
    fail("measureSpring: threshold must be between 0 and 1");
  }
  const { omega, zeta } = springRate(options.config ?? {});
  const seconds = springSettleSeconds(omega, zeta, threshold);
  if (seconds >= SETTLE_LIMIT_SECONDS - SETTLE_STEP / 2) fail("measureSpring: the spring does not settle within 60 s");
  return Math.ceil(seconds * options.fps);
}

/** The start frame of a staggered item: `index * step`. */
export function stagger(index: number, step = 1): number {
  return index * step;
}

/** FNV-1a over a string, or a bit mix of a number, as a 32-bit seed. */
function hashSeed(seed: string | number): number {
  if (typeof seed === "number") {
    let h = seed >>> 0;
    h = Math.imul(h ^ (h >>> 16), 0x85ebca6b) >>> 0;
    h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35) >>> 0;
    return (h ^ (h >>> 16)) >>> 0;
  }
  let h = 0x811c9dc5;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

function mulberry32(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1) >>> 0;
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** A deterministic value in `0..1` for `seed`. */
export function random(seed: string | number): number {
  return mulberry32(hashSeed(seed))();
}

/** Smooth 1-D value noise in `-1..1`; a pure function of `x` and `seed`. */
export function noise(x: number, seed: number = 0): number {
  const floor = Math.floor(x);
  const fract = x - floor;
  const smooth = fract * fract * (3 - 2 * fract);
  const at = (i: number) => random(`${seed}:${i}`) * 2 - 1;
  return at(floor) + (at(floor + 1) - at(floor)) * smooth;
}

/** The global `Math.random` this file's `random` shares the algorithm with. */
export function seedMathRandom(seed: number): void {
  let state = seed === 0 ? 1 : seed >>> 0;
  const next = () => {
    state ^= state << 13;
    state >>>= 0;
    state ^= state >>> 17;
    state ^= state << 5;
    state >>>= 0;
    return state;
  };
  Math.random = () => (next() * 0x200000 + (next() >>> 11)) / 9007199254740992;
}
