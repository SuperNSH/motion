
import { Ease, type EasingFunction } from "./easing";

export type Extrapolate = "clamp" | "extend" | "identity" | "wrap";

export type EasingFn = (progress: number) => number;

export type InterpolateOptions = {
  easing?: EasingFn | readonly EasingFn[];
  extrapolateLeft?: Extrapolate;
  extrapolateRight?: Extrapolate;
  posterize?: number;
};

export type SpringConfig = {
  mass?: number;
  stiffness?: number;
  damping?: number;
  overshootClamping?: boolean;
};

export type SpringOptions = {
  frame: number;
  fps: number;
  config?: SpringConfig;
  from?: number;
  to?: number;
  durationInFrames?: number;
  delay?: number;
  velocity?: number;
  reverse?: boolean;
  durationRestThreshold?: number;
};

function fail(message: string): never {
  throw new Error(message);
}

function segment(
  input: number,
  inputRange: number[],
  outputRange: number[],
  i: number,
  easing: InterpolateOptions["easing"],
  steps: number | undefined,
): number {
  const a = inputRange[i];
  const b = inputRange[i + 1];
  const progress = (input - a) / (b - a);
  const ease = easing === undefined ? undefined : typeof easing === "function" ? easing : easing[i];
  const eased = ease === undefined ? progress : ease(progress);
  const held = steps === undefined ? eased : Math.floor(eased * steps + 1e-9) / steps;
  return outputRange[i] + (outputRange[i + 1] - outputRange[i]) * held;
}

function wrapped(input: number, first: number, last: number): number {
  const span = last - first;
  return first + ((((input - first) % span) + span) % span);
}

function evaluate(input: number, inputRange: number[], outputRange: number[], options: InterpolateOptions): number {
  const extrapolateLeft = options.extrapolateLeft ?? "extend";
  const extrapolateRight = options.extrapolateRight ?? "extend";
  const easing = options.easing;
  const segments = inputRange.length - 1;
  if (easing !== undefined && typeof easing !== "function" && easing.length !== segments) {
    fail(`interpolate: easing needs one function per segment, ${segments}, not ${easing.length}`);
  }
  const steps = options.posterize;
  const first = inputRange[0];
  const last = inputRange[segments];
  let at = input;
  if (at < first) {
    if (extrapolateLeft === "identity") return at;
    if (extrapolateLeft === "clamp") return outputRange[0];
    if (extrapolateLeft === "wrap") at = wrapped(at, first, last);
    else return segment(at, inputRange, outputRange, 0, easing, steps);
  }
  if (at > last) {
    if (extrapolateRight === "identity") return at;
    if (extrapolateRight === "clamp") return outputRange[segments];
    if (extrapolateRight === "wrap") at = wrapped(at, first, last);
    else return segment(at, inputRange, outputRange, segments - 1, easing, steps);
  }
  let i = 0;
  while (i < segments - 1 && at >= inputRange[i + 1]) i++;
  return segment(at, inputRange, outputRange, i, easing, steps);
}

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
  const steps = options.posterize;
  if (steps !== undefined && !(Number.isInteger(steps) && steps >= 1)) {
    fail(`interpolate: posterize must be a whole number of steps from 1, not ${steps}`);
  }
  return evaluate(input, inputRange, outputRange, options);
}

function bezier(x1: number, y1: number, x2: number, y2: number): EasingFunction {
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

export const Easing = {
  linear: ((t) => t) as EasingFunction,
  quad: ((t) => t * t) as EasingFunction,
  cubic: ((t) => t * t * t) as EasingFunction,
  sin: ((t) => 1 - Math.cos((t * Math.PI) / 2)) as EasingFunction,
  exp: ((t) => (t === 0 ? 0 : Math.pow(2, 10 * (t - 1)))) as EasingFunction,
  circle: ((t) => 1 - Math.sqrt(1 - t * t)) as EasingFunction,
  ...Ease,
  bezier,
  in(ease: EasingFunction): EasingFunction {
    return ease;
  },
  out(ease: EasingFunction): EasingFunction {
    return (t) => 1 - ease(1 - t);
  },
  inOut(ease: EasingFunction): EasingFunction {
    return (t) => (t < 0.5 ? ease(t * 2) / 2 : 1 - ease((1 - t) * 2) / 2);
  },
};

function springValue(zeta: number, omega: number, seconds: number, velocity: number): number {
  if (zeta < 1) {
    const damped = omega * Math.sqrt(1 - zeta * zeta);
    return (
      1 -
      Math.exp(-zeta * omega * seconds) *
        (Math.cos(damped * seconds) + ((zeta * omega - velocity) / damped) * Math.sin(damped * seconds))
    );
  }
  if (zeta === 1) {
    return 1 - Math.exp(-omega * seconds) * (1 + (omega - velocity) * seconds);
  }
  const root = omega * Math.sqrt(zeta * zeta - 1);
  const r2 = -zeta * omega - root;
  const r1 = (omega * omega) / r2;
  return 1 - (-(velocity + r2) * Math.exp(r1 * seconds) + (r1 + velocity) * Math.exp(r2 * seconds)) / (r1 - r2);
}

const SETTLE_THRESHOLD = 0.001;
const SETTLE_LIMIT_SECONDS = 60;
const SETTLE_STEP = 1 / 240;
const settleCache = new Map<string, number>();

function springSettleSeconds(omega: number, zeta: number, threshold: number, velocity: number): number {
  const key = [omega, zeta, threshold, velocity].join(":");
  const hit = settleCache.get(key);
  if (hit !== undefined) return hit;
  const step = SETTLE_STEP;
  let settle = 0;
  for (let t = 0; t < SETTLE_LIMIT_SECONDS; t += step) {
    if (!(Math.abs(1 - springValue(zeta, omega, t, velocity)) <= threshold)) settle = t + step;
  }
  settleCache.set(key, settle);
  return settle;
}

const EMPTY_SPRING: SpringConfig = {};

function springRate(config: SpringConfig): { omega: number; zeta: number } {
  const mass = config.mass ?? 1;
  const stiffness = config.stiffness ?? 100;
  const damping = config.damping ?? 10;
  if (!Number.isFinite(mass) || mass <= 0) fail("spring: config.mass must be finite and positive");
  if (!Number.isFinite(stiffness) || stiffness <= 0) fail("spring: config.stiffness must be finite and positive");
  if (!Number.isFinite(damping) || damping < 0) fail("spring: config.damping must be finite and not negative");
  if (mass === 1) {
    const omega = Math.sqrt(stiffness);
    return { omega, zeta: damping / (2 * omega) };
  }
  return { omega: Math.sqrt(stiffness / mass), zeta: damping / (2 * Math.sqrt(stiffness * mass)) };
}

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
  const delay = options.delay ?? 0;
  if (!Number.isFinite(delay)) fail(`spring: delay must be a finite number, got ${delay}`);
  const velocity = options.velocity ?? 0;
  if (!Number.isFinite(velocity)) fail(`spring: velocity must be a finite number, got ${velocity}`);
  const rest = options.durationRestThreshold ?? SETTLE_THRESHOLD;
  if (!(Number.isFinite(rest) && rest > 0 && rest < 1)) {
    fail(`spring: durationRestThreshold must be between 0 and 1, got ${rest}`);
  }
  const config = options.config ?? EMPTY_SPRING;
  const { omega, zeta } = springRate(config);
  const forward = options.frame - delay;
  let settleSeconds: number | undefined;
  let local = forward;
  if (options.reverse) {
    if (duration !== undefined) {
      local = duration - forward;
    } else {
      settleSeconds = springSettleSeconds(omega, zeta, rest, velocity);
      local = Math.ceil(settleSeconds * options.fps) - forward;
    }
  }
  const elapsed = local > 0 ? local : 0;
  let seconds = elapsed / options.fps;
  if (duration !== undefined) {
    if (settleSeconds === undefined) settleSeconds = springSettleSeconds(omega, zeta, rest, velocity);
    seconds = (elapsed / duration) * settleSeconds;
  }
  let value = duration !== undefined && local >= duration ? 1 : springValue(zeta, omega, seconds, velocity);
  if (config.overshootClamping) value = to >= from ? Math.min(value, 1) : Math.max(value, 1);
  if (!Number.isFinite(value)) value = 1;
  return from + (to - from) * value;
}

export const springPresets: Readonly<Record<"gentle" | "snappy" | "bouncy" | "stiff" | "wobbly", SpringConfig>> = {
  gentle: { mass: 1, stiffness: 120, damping: 20 },
  snappy: { mass: 1, stiffness: 300, damping: 30 },
  bouncy: { mass: 1, stiffness: 200, damping: 10 },
  stiff: { mass: 1, stiffness: 400, damping: 36 },
  wobbly: { mass: 1, stiffness: 180, damping: 12 },
};

export type MeasureSpringOptions = {
  fps: number;
  config?: SpringConfig;
  threshold?: number;
  velocity?: number;
};

export function measureSpring(options: MeasureSpringOptions): number {
  if (!Number.isFinite(options.fps) || options.fps <= 0) fail("measureSpring: fps must be finite and positive");
  const threshold = options.threshold ?? SETTLE_THRESHOLD;
  if (!Number.isFinite(threshold) || threshold <= 0 || threshold >= 1) {
    fail("measureSpring: threshold must be between 0 and 1");
  }
  const velocity = options.velocity ?? 0;
  if (!Number.isFinite(velocity)) fail(`measureSpring: velocity must be a finite number, got ${velocity}`);
  const { omega, zeta } = springRate(options.config ?? {});
  const seconds = springSettleSeconds(omega, zeta, threshold, velocity);
  if (seconds >= SETTLE_LIMIT_SECONDS - SETTLE_STEP / 2) fail("measureSpring: the spring does not settle within 60 s");
  return Math.ceil(seconds * options.fps);
}

export function stagger(index: number, step = 1): number {
  return index * step;
}

export function hashSeed(seed: string | number): number {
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

export function mulberry32(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1) >>> 0;
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function random(seed: string | number): number {
  return mulberry32(hashSeed(seed))();
}

export function noise(x: number, seed: number = 0): number {
  const floor = Math.floor(x);
  const fract = x - floor;
  const smooth = fract * fract * (3 - 2 * fract);
  const at = (i: number) => random(`${seed}:${i}`) * 2 - 1;
  return at(floor) + (at(floor + 1) - at(floor)) * smooth;
}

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
