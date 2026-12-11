import { context, View, type AnimatedNode, type JSX, type ViewStyle } from "nsh";

import { Ease, type EasingFunction } from "./easing";
import { ConfigContext, FrameContext } from "./host";
import { Easing } from "./math";
import { noise2D } from "./noise";

export type AnimatePreset =
  | "fade"
  | "fade-up"
  | "fade-down"
  | "fade-left"
  | "fade-right"
  | "slide-up"
  | "slide-down"
  | "slide-left"
  | "slide-right"
  | "zoom"
  | "zoom-out"
  | "pop"
  | "blur"
  | "flip-x"
  | "flip-y"
  | "rotate"
  | "swing"
  | "drop"
  | "expand"
  | "skew"
  | "roll";

export const animatePresets: readonly AnimatePreset[] = [
  "fade",
  "fade-up",
  "fade-down",
  "fade-left",
  "fade-right",
  "slide-up",
  "slide-down",
  "slide-left",
  "slide-right",
  "zoom",
  "zoom-out",
  "pop",
  "blur",
  "flip-x",
  "flip-y",
  "rotate",
  "swing",
  "drop",
  "expand",
  "skew",
  "roll",
];

export type AnimateProps = {
  in?: AnimatePreset;
  out?: AnimatePreset;
  inFrames?: number;
  outFrames?: number;
  delay?: number;
  distance?: number;
  stagger?: number;
  easing?: EasingFunction;
  style?: ViewStyle;
  children?: JSX.Element | JSX.Element[];
};

export type StaggerProps = {
  each: number;
  children?: JSX.Element | JSX.Element[];
};

export type IdleKind = "pulse" | "float" | "spin" | "shake";

export type IdleProps = {
  kind: IdleKind;
  period?: number;
  amount?: number;
  style?: ViewStyle;
  children?: JSX.Element;
};

export type BakeRange = { from: number; to: number };

type Visual = {
  opacity: number;
  x: number;
  y: number;
  scale: number;
  scaleX: number;
  scaleY: number;
  rotate: number;
  rotateX: number;
  rotateY: number;
  skewX: number;
  blur: number;
};

type Preset = (progress: number, distance: number) => Partial<Visual>;

const REST: Visual = {
  opacity: 1,
  x: 0,
  y: 0,
  scale: 1,
  scaleX: 1,
  scaleY: 1,
  rotate: 0,
  rotateX: 0,
  rotateY: 0,
  skewX: 0,
  blur: 0,
};

const DEFAULT_FRAMES = 15;
const SHAKE_SEED = 7;
const DEFAULT_DISTANCE = 40;
const PERSPECTIVE = 1000;
const BLUR_RADIUS = 20;
const POP_EASE = Easing.out(Ease.back());
const MAX_BAKE_FRAMES = 20000;
const MAX_BAKE_STOPS = 512;

const PRESETS: Record<AnimatePreset, Preset> = {
  fade: (p) => ({ opacity: p }),
  "fade-up": (p, d) => ({ opacity: p, y: (1 - p) * d }),
  "fade-down": (p, d) => ({ opacity: p, y: -(1 - p) * d }),
  "fade-left": (p, d) => ({ opacity: p, x: (1 - p) * d }),
  "fade-right": (p, d) => ({ opacity: p, x: -(1 - p) * d }),
  "slide-up": (p, d) => ({ y: (1 - p) * d }),
  "slide-down": (p, d) => ({ y: -(1 - p) * d }),
  "slide-left": (p, d) => ({ x: (1 - p) * d }),
  "slide-right": (p, d) => ({ x: -(1 - p) * d }),
  zoom: (p) => ({ opacity: p, scale: 0.5 + 0.5 * p }),
  "zoom-out": (p) => ({ opacity: p, scale: 1.5 - 0.5 * p }),
  pop: (p) => ({ opacity: Math.min(1, p * 3), scale: POP_EASE(p) }),
  blur: (p) => ({ opacity: p, blur: (1 - p) * BLUR_RADIUS }),
  "flip-x": (p) => ({ opacity: p, rotateX: (1 - p) * 90 }),
  "flip-y": (p) => ({ opacity: p, rotateY: (1 - p) * 90 }),
  rotate: (p) => ({ opacity: p, scale: 0.5 + 0.5 * p, rotate: -(1 - p) * 90 }),
  swing: (p) => ({ opacity: p, rotate: (1 - p) * 25 * Math.cos(p * Math.PI * 4) }),
  drop: (p, d) => ({ opacity: Math.min(1, p * 3), y: -(1 - Ease.bounce(p)) * d }),
  expand: (p) => ({ opacity: Math.min(1, p * 2), scaleX: p }),
  skew: (p) => ({ opacity: p, skewX: -(1 - p) * 20 }),
  roll: (p, d) => ({ opacity: p, x: -(1 - p) * d, rotate: -(1 - p) * 360 }),
};

const IDLE_DEFAULTS: Record<IdleKind, { period: number; amount: number }> = {
  pulse: { period: 60, amount: 0.05 },
  float: { period: 90, amount: 12 },
  spin: { period: 120, amount: 360 },
  shake: { period: 6, amount: 8 },
};

type StaggerSlots = { each: number; next: number };

const StaggerContext = context<StaggerSlots | null>(null);

function isPreset(name: string): name is AnimatePreset {
  return (animatePresets as readonly string[]).includes(name);
}

function requirePreset(component: string, prop: string, name: string): void {
  if (!isPreset(name)) {
    throw new Error(`${component}: ${prop} "${name}" is not a preset; presets: ${animatePresets.join(", ")}`);
  }
}

function requirePositive(component: string, prop: string, value: number): void {
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`${component}: ${prop} must be a finite number above 0, got ${value}`);
  }
}

function requireFinite(component: string, prop: string, value: number): void {
  if (!Number.isFinite(value)) throw new Error(`${component}: ${prop} must be a finite number, got ${value}`);
}

function requireAtLeast(component: string, prop: string, value: number, minimum: number): void {
  requireFinite(component, prop, value);
  if (value < minimum) throw new Error(`${component}: ${prop} must not be below ${minimum}, got ${value}`);
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function visualOf(preset: Preset, progress: number, distance: number): Visual {
  return { ...REST, ...preset(progress, distance) };
}

function compose(a: Visual, b: Visual): Visual {
  return {
    opacity: a.opacity * b.opacity,
    x: a.x + b.x,
    y: a.y + b.y,
    scale: a.scale * b.scale,
    scaleX: a.scaleX * b.scaleX,
    scaleY: a.scaleY * b.scaleY,
    rotate: a.rotate + b.rotate,
    rotateX: a.rotateX + b.rotateX,
    rotateY: a.rotateY + b.rotateY,
    skewX: a.skewX + b.skewX,
    blur: a.blur + b.blur,
  };
}

function joinStyle(own: string | undefined, animated: string): string {
  const parts = [own, animated].filter((part): part is string => part !== undefined && part !== "none");
  return parts.length === 0 ? "none" : parts.join(" ");
}

function transformOf(visual: Visual): string {
  const steps: string[] = [];
  if (visual.rotateX !== 0 || visual.rotateY !== 0) steps.push(`perspective(${PERSPECTIVE}px)`);
  if (visual.x !== 0 || visual.y !== 0) steps.push(`translate(${visual.x}px, ${visual.y}px)`);
  if (visual.rotate !== 0) steps.push(`rotate(${visual.rotate}deg)`);
  if (visual.rotateX !== 0) steps.push(`rotateX(${visual.rotateX}deg)`);
  if (visual.rotateY !== 0) steps.push(`rotateY(${visual.rotateY}deg)`);
  if (visual.skewX !== 0) steps.push(`skewX(${visual.skewX}deg)`);
  const sx = visual.scale * visual.scaleX;
  const sy = visual.scale * visual.scaleY;
  if (sx !== 1 || sy !== 1) steps.push(`scale(${sx}, ${sy})`);
  return steps.length === 0 ? "none" : steps.join(" ");
}

export function Animate(props: AnimateProps) {
  const enter = props.in;
  const exit = props.out;
  const inFrames = props.inFrames ?? DEFAULT_FRAMES;
  const outFrames = props.outFrames ?? DEFAULT_FRAMES;
  const delay = props.delay ?? 0;
  const distance = props.distance ?? DEFAULT_DISTANCE;
  const stagger = props.stagger ?? 0;
  if (enter !== undefined) requirePreset("Animate", "in", enter);
  if (exit !== undefined) requirePreset("Animate", "out", exit);
  requirePositive("Animate", "inFrames", inFrames);
  requirePositive("Animate", "outFrames", outFrames);
  requireFinite("Animate", "delay", delay);
  requireFinite("Animate", "distance", distance);
  requireAtLeast("Animate", "stagger", stagger, 0);
  const slots = StaggerContext();
  const slotDelay = slots === null ? 0 : slots.each * slots.next;
  if (slots !== null) slots.next++;
  const children = props.children;
  if (Array.isArray(children) && stagger > 0) {
    return (
      <StaggerContext.Provider value={null}>
        <View style={props.style}>
          {children.map((child, index) => (
            <Animate {...props} stagger={0} delay={slotDelay + delay + index * stagger} style={undefined}>
              {child}
            </Animate>
          ))}
        </View>
      </StaggerContext.Provider>
    );
  }
  const info = FrameContext();
  const config = ConfigContext();
  const start = slotDelay + delay;
  const span = Number.isFinite(info.end) ? info.end - info.start : config.durationInFrames - info.start;
  if (exit !== undefined) {
    if (info.looped) {
      throw new Error("Animate: out inside <Loop> has no end to time the exit against; move it outside the loop");
    }
    if (!(span > 0)) {
      throw new Error(
        "Animate: out needs a duration to time the exit against: a <Sequence> with durationInFrames, or a <Composition>",
      );
    }
  }
  const exitStart = span - 1 - outFrames;
  const enterEase: EasingFunction = props.easing ?? Easing.out(Easing.cubic);
  const exitEase: EasingFunction = props.easing ?? Easing.cubic;
  const visualAt = (local: number): Visual => {
    let visual = REST;
    if (enter !== undefined) {
      visual = visualOf(PRESETS[enter], enterEase(clamp01((local - start) / inFrames)), distance);
    }
    if (exit !== undefined) {
      const progress = exitEase(clamp01((local - exitStart) / outFrames));
      visual = compose(visual, visualOf(PRESETS[exit], 1 - progress, distance));
    }
    return visual;
  };
  const frame = info.frame;
  const style = (): ViewStyle => {
    const visual = visualAt(frame());
    return {
      ...props.style,
      opacity: (props.style?.opacity ?? 1) * visual.opacity,
      transform: joinStyle(props.style?.transform, transformOf(visual)),
      filter: joinStyle(props.style?.filter, visual.blur > 0 ? `blur(${visual.blur}px)` : "none"),
    };
  };
  return <View style={style()}>{props.children}</View>;
}

export function Stagger(props: StaggerProps) {
  requireAtLeast("Stagger", "each", props.each, 0);
  const slots: StaggerSlots = { each: props.each, next: 0 };
  return <StaggerContext.Provider value={slots}>{props.children}</StaggerContext.Provider>;
}

function isIdleKind(kind: string): kind is IdleKind {
  return kind === "pulse" || kind === "float" || kind === "spin" || kind === "shake";
}

export function Idle(props: IdleProps) {
  const kind: string = props.kind;
  if (!isIdleKind(kind)) throw new Error(`Idle: kind "${kind}" is not one of pulse, float, spin, shake`);
  const defaults = IDLE_DEFAULTS[kind];
  const period = props.period ?? defaults.period;
  const amount = props.amount ?? defaults.amount;
  requirePositive("Idle", "period", period);
  requireFinite("Idle", "amount", amount);
  const frame = FrameContext().frame;
  const motion = (): string => {
    const now = frame();
    const phase = (2 * Math.PI * now) / period;
    if (kind === "pulse") return `scale(${1 + amount * Math.sin(phase)})`;
    if (kind === "float") return `translateY(${amount * Math.sin(phase)}px)`;
    if (kind === "spin") return `rotate(${(amount * now) / period}deg)`;
    return `translateX(${amount * noise2D(now / period, 0.5, SHAKE_SEED)}px)`;
  };
  return <View style={{ ...props.style, transform: joinStyle(props.style?.transform, motion()) }}>{props.children}</View>;
}


type Span = { from: number; to: number; worst: number; deviation: number };

function worstPoint(values: number[], from: number, to: number): Span {
  let worst = -1;
  let deviation = 0;
  for (let index = from + 1; index < to; index++) {
    const line = values[from] + ((values[to] - values[from]) * (index - from)) / (to - from);
    const distance = Math.abs(values[index] - line);
    if (distance > deviation) {
      worst = index;
      deviation = distance;
    }
  }
  return { from, to, worst, deviation };
}

function bakeStops(values: number[], tolerance: number, maxStops: number): number[] {
  const last = values.length - 1;
  const spans: Span[] = [];
  const add = (from: number, to: number) => {
    const span = worstPoint(values, from, to);
    if (span.worst >= 0) spans.push(span);
  };
  add(0, last);
  const stops = [0, last];
  while (stops.length < maxStops) {
    let widest = -1;
    spans.forEach((span, index) => {
      if (widest < 0 || span.deviation > spans[widest].deviation) widest = index;
    });
    if (widest < 0 || spans[widest].deviation <= tolerance) break;
    const [span] = spans.splice(widest, 1);
    stops.push(span.worst);
    add(span.from, span.worst);
    add(span.worst, span.to);
  }
  return stops.sort((a, b) => a - b);
}

export function useBaked(fn: (frame: number) => number, range: BakeRange): AnimatedNode {
  const animated = FrameContext().animated;
  if (animated === undefined) throw new Error("useBaked() must be called inside a <Composition>");
  const { from, to } = range;
  if (!Number.isInteger(from) || !Number.isInteger(to) || to <= from) {
    throw new Error(`useBaked: range needs whole frames with to after from, got from ${from} and to ${to}`);
  }
  const frames = to - from + 1;
  if (frames > MAX_BAKE_FRAMES) {
    throw new Error(`useBaked: range has ${frames} frames, more than the ${MAX_BAKE_FRAMES} one bake samples; split it into shorter ranges`);
  }
  const samples: number[] = [];
  for (let frame = from; frame <= to; frame++) {
    const value = fn(frame);
    if (!Number.isFinite(value)) throw new Error(`useBaked: fn returned ${value} at frame ${frame}; it must return finite numbers`);
    samples.push(value);
  }
  const scale = samples.reduce((largest, value) => Math.max(largest, Math.abs(value)), 1);
  const stops = bakeStops(samples, 1e-9 * scale, MAX_BAKE_STOPS);
  return animated.interpolate({
    inputRange: stops.map((index) => from + index),
    outputRange: stops.map((index) => samples[index]),
    extrapolate: "clamp",
  });
}
