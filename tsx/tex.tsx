import { Canvas, computed, type CanvasRenderingContext2D, type JSX, type ViewStyle } from "nsh";

import { parseColor } from "./color-parse";
import { FrameContext, isAudioPass } from "./host";
import { useKit } from "./kit";
import { Easing } from "./math";
import { parsePath, pathLength, subpath, type PathData } from "./path";

export type TexAlign = "left" | "center" | "right";

export type TexColors = Readonly<Record<string, string>>;

export type TexPath = {
  readonly d: string;
  readonly x: number;
  readonly y: number;
  readonly char: string;
  readonly color: string;
  readonly fill: boolean;
};

export type TexLayout = {
  readonly width: number;
  readonly height: number;
  readonly depth: number;
  readonly paths: readonly TexPath[];
};

export type TexLayoutOptions = {
  display?: boolean;
  color?: string;
  texColors?: TexColors;
};

export type TexStyle = {
  size?: number;
  color?: string;
  display?: boolean;
  texColors?: TexColors;
  width?: number;
  align?: TexAlign;
  style?: ViewStyle;
};

export type TexProps = TexStyle & { children: string };

export type TexWriteProps = TexProps & {
  in?: number;
  stagger?: number;
  duration?: number;
};

export type TexMorphProps = TexStyle & {
  steps: readonly string[];
  at: readonly number[];
  durationInFrames?: number;
};

const DEFAULT_SIZE = 96;
const DEFAULT_COLOR = "#ffffff";
const RULE_STROKE = 0.04;
const WRITE_STROKE = 0.02;
const WRITE_DURATION = 24;
const WRITE_STAGGER = 4;
const FILL_FROM = 0.75;
const MORPH_DURATION = 30;
const GLYPH_MARGIN = 0.06;
const SMOOTH = Easing.inOut(Easing.cubic);

type Typeset = {
  display: boolean;
  color: string;
  texColors: TexColors;
};

type Formula = {
  size: number;
  width: number | undefined;
  placement: number;
  style: ViewStyle | undefined;
  typeset: Typeset;
};

type Stack = { width: number; ascent: number; depth: number };

type Placed = { path: TexPath; x: number; y: number };

type Ink = {
  data: PathData;
  x: number;
  y: number;
  color: string;
  fill: boolean;
  opacity: number;
  progress: number;
  writing: boolean;
};

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function finitePositive(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`${component}: ${name} must be a positive number, got ${value}`);
  }
  return value;
}

function finiteFrom(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || value < 0) {
    throw new Error(`${component}: ${name} must be a finite number from 0, got ${value}`);
  }
  return value;
}

function sourceOf(component: string, source: unknown): string {
  if (typeof source !== "string" || source.trim() === "") {
    throw new Error(`${component}: the TeX source must be a non-empty string, got ${JSON.stringify(source)}`);
  }
  return source;
}

function opaqueHex(component: string, name: string, text: unknown): string {
  if (typeof text !== "string") {
    throw new Error(`${component}: ${name} must be a colour string, got ${String(text)}`);
  }
  const [red, green, blue, alpha] = parseColor(text, component);
  if (alpha < 1) {
    throw new Error(`${component}: ${name} must be opaque, got ${JSON.stringify(text)}; fade the formula with its style opacity`);
  }
  return `#${[red, green, blue].map((channel) => Math.round(channel).toString(16).padStart(2, "0")).join("")}`;
}

function opaqueColors(component: string, colors: TexColors): TexColors {
  return Object.fromEntries(
    Object.entries(colors).map(([token, text]) => [token, opaqueHex(component, `texColors.${token}`, text)]),
  );
}

function displayOf(component: string, display: unknown): boolean {
  if (display === undefined) return true;
  if (typeof display !== "boolean") {
    throw new Error(`${component}: display must be true or false, got ${String(display)}`);
  }
  return display;
}

function typesetOf(component: string, options: TexLayoutOptions): Typeset {
  return {
    display: displayOf(component, options.display),
    color: opaqueHex(component, "color", options.color ?? DEFAULT_COLOR),
    texColors: opaqueColors(component, options.texColors ?? {}),
  };
}

function placementOf(component: string, align: TexAlign | undefined): number {
  if (align === undefined || align === "center") return 0.5;
  if (align === "left") return 0;
  if (align === "right") return 1;
  throw new Error(`${component}: align must be left, center or right, got ${String(align)}`);
}

function formulaOf(component: string, props: TexStyle): Formula {
  return {
    size: finitePositive(component, "size", props.size ?? DEFAULT_SIZE),
    width: props.width === undefined ? undefined : finitePositive(component, "width", props.width),
    placement: placementOf(component, props.align),
    style: props.style,
    typeset: typesetOf(component, props),
  };
}

function isLayout(value: TexLayout | null): value is TexLayout {
  return value !== null;
}

function stackOf(values: readonly TexLayout[], formula: Formula): Stack {
  const natural = Math.max(...values.map((value) => value.width));
  return {
    width: formula.width === undefined ? natural : formula.width / formula.size,
    ascent: Math.max(...values.map((value) => value.height)),
    depth: Math.max(...values.map((value) => value.depth)),
  };
}

function canvasStyle(formula: Formula, stack: Stack): ViewStyle {
  return {
    ...formula.style,
    width: (stack.width + 2 * GLYPH_MARGIN) * formula.size,
    height: (stack.ascent + stack.depth + 2 * GLYPH_MARGIN) * formula.size,
  };
}

function placeOn(value: TexLayout, stack: Stack, placement: number): Placed[] {
  const dx = (stack.width - value.width) * placement + GLYPH_MARGIN;
  const dy = stack.ascent - value.height + GLYPH_MARGIN;
  return value.paths.map((path) => ({ path, x: path.x + dx, y: path.y + dy }));
}

const outlines = new WeakMap<TexPath, PathData>();
const lengths = new WeakMap<PathData, number>();

function outlineOf(path: TexPath): PathData {
  const cached = outlines.get(path);
  if (cached !== undefined) return cached;
  const data = parsePath(path.d);
  outlines.set(path, data);
  return data;
}

function lengthOf(data: PathData): number {
  const cached = lengths.get(data);
  if (cached !== undefined) return cached;
  const length = pathLength(data);
  lengths.set(data, length);
  return length;
}

function glyphInk(glyph: Placed, opacity: number): Ink {
  return {
    data: outlineOf(glyph.path),
    x: glyph.x,
    y: glyph.y,
    color: glyph.path.color,
    fill: glyph.path.fill,
    opacity,
    progress: 1,
    writing: false,
  };
}

function glideAt(start: Placed, end: Placed, t: number): Placed {
  return { path: start.path, x: start.x + (end.x - start.x) * t, y: start.y + (end.y - start.y) * t };
}

function writeProgress(frame: number, start: number, duration: number): number {
  return SMOOTH(clamp01((frame - start) / duration));
}

function fillShare(progress: number): number {
  return clamp01((progress - FILL_FROM) / (1 - FILL_FROM));
}

function emitOutline(cx: CanvasRenderingContext2D, data: PathData): void {
  for (const sub of data) {
    cx.moveTo(sub.x, sub.y);
    for (const curve of sub.curves) cx.bezierCurveTo(curve[0], curve[1], curve[2], curve[3], curve[4], curve[5]);
    if (sub.closed) cx.closePath();
  }
}

function paintInk(cx: CanvasRenderingContext2D, ink: Ink, size: number): void {
  if (ink.opacity <= 0 || ink.progress <= 0) return;
  const filled = ink.fill ? (ink.writing ? fillShare(ink.progress) : 1) : 0;
  const outlined = ink.fill ? (ink.writing ? 1 - filled : 0) : 1;
  const sketch = ink.writing && ink.fill;
  cx.save();
  cx.translate(ink.x * size, ink.y * size);
  cx.scale(size, size);
  cx.fillStyle = ink.color;
  cx.strokeStyle = ink.color;
  if (filled > 0) {
    cx.globalAlpha = ink.opacity * filled;
    cx.beginPath();
    emitOutline(cx, ink.data);
    cx.fill();
  }
  if (outlined > 0) {
    cx.globalAlpha = ink.opacity * outlined;
    cx.lineWidth = sketch ? WRITE_STROKE : RULE_STROKE;
    cx.lineCap = sketch ? "round" : "butt";
    cx.lineJoin = sketch ? "round" : "miter";
    const drawn = ink.progress >= 1 ? ink.data : subpath(ink.data, 0, ink.progress * lengthOf(ink.data));
    cx.beginPath();
    emitOutline(cx, drawn);
    cx.stroke();
  }
  cx.restore();
}

function paintInks(cx: CanvasRenderingContext2D, inks: readonly Ink[], size: number): void {
  for (const ink of inks) paintInk(cx, ink, size);
}

function keyed(placed: readonly Placed[]): Map<string, Placed> {
  const seen = new Map<string, number>();
  const byKey = new Map<string, Placed>();
  for (const item of placed) {
    const count = seen.get(item.path.char) ?? 0;
    seen.set(item.path.char, count + 1);
    byKey.set(`${item.path.char}\u0000${count}`, item);
  }
  return byKey;
}

function between(from: readonly Placed[], to: readonly Placed[], t: number): Ink[] {
  const before = keyed(from);
  const after = keyed(to);
  const inks: Ink[] = [];
  for (const [key, start] of before) {
    const end = after.get(key);
    if (end === undefined) {
      inks.push(glyphInk(start, 1 - t));
    } else if (end.path.d === start.path.d) {
      inks.push(glyphInk(glideAt(start, end, t), 1));
    } else {
      const moved = glideAt(start, end, t);
      inks.push(
        glyphInk({ path: start.path, x: moved.x, y: moved.y }, 1 - t),
        glyphInk({ path: end.path, x: moved.x, y: moved.y }, t),
      );
    }
  }
  for (const [key, end] of after) {
    if (!before.has(key)) inks.push(glyphInk(end, t));
  }
  return inks;
}

function morphInks(steps: readonly (readonly Placed[])[], at: readonly number[], duration: number, frame: number): Ink[] {
  if (frame < at[0]) return [];
  let target = 0;
  for (let i = 1; i < steps.length; i++) {
    if (frame >= at[i]) target = i;
  }
  if (target === 0) return steps[0].map((glyph) => glyphInk(glyph, 1));
  const t = SMOOTH(clamp01((frame - at[target]) / duration));
  return between(steps[target - 1], steps[target], t);
}

function morphSteps(component: string, steps: unknown): readonly string[] {
  if (!Array.isArray(steps) || steps.length < 2) {
    throw new Error(`${component}: steps must be at least two TeX strings, got ${JSON.stringify(steps)}`);
  }
  return steps.map((step) => sourceOf(component, step));
}

function morphTimes(component: string, at: readonly number[], count: number, duration: number): readonly number[] {
  if (!Array.isArray(at) || at.length !== count) {
    throw new Error(`${component}: at must give one frame per step (${count}), got ${JSON.stringify(at)}`);
  }
  at.forEach((frame, index) => {
    finiteFrom(component, `at[${index}]`, frame);
    if (index > 0 && frame - at[index - 1] < duration) {
      throw new Error(
        `${component}: at[${index}] = ${frame} is less than durationInFrames (${duration}) after at[${index - 1}] = ${at[index - 1]}`,
      );
    }
  });
  return at;
}

function layoutOf(
  component: string,
  source: string,
  typeset: Typeset,
  width: number | undefined,
  size: number | undefined,
): () => TexLayout | null {
  return useKit<TexLayout | null>(
    "tex-layout",
    {
      component,
      source,
      display: typeset.display,
      color: typeset.color,
      colors: typeset.texColors,
      width: width ?? null,
      size: size ?? null,
    },
    null,
  );
}

export function texLayout(source: string, options: TexLayoutOptions = {}): () => TexLayout | null {
  return layoutOf("texLayout", sourceOf("texLayout", source), typesetOf("texLayout", options), undefined, undefined);
}

export function Tex(props: TexProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const component = "Tex";
  const source = sourceOf(component, props.children);
  const formula = formulaOf(component, props);
  const layout = layoutOf(component, source, formula.typeset, formula.width, formula.size);
  return (
    <If when={layout() !== null}>
      {() => {
        const value = layout();
        if (value === null) return null;
        const stack = stackOf([value], formula);
        const inks = placeOn(value, stack, formula.placement).map((glyph) => glyphInk(glyph, 1));
        return <Canvas style={canvasStyle(formula, stack)} draw={(cx) => paintInks(cx, inks, formula.size)} />;
      }}
    </If>
  );
}

export function TexWrite(props: TexWriteProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const component = "TexWrite";
  const source = sourceOf(component, props.children);
  const formula = formulaOf(component, props);
  const start = finiteFrom(component, "in", props.in ?? 0);
  const stagger = finiteFrom(component, "stagger", props.stagger ?? WRITE_STAGGER);
  const duration = finitePositive(component, "duration", props.duration ?? WRITE_DURATION);
  const frame = FrameContext().frame;
  const layout = layoutOf(component, source, formula.typeset, formula.width, formula.size);
  return (
    <If when={layout() !== null}>
      {() => {
        const value = layout();
        if (value === null) return null;
        const stack = stackOf([value], formula);
        const inks = placeOn(value, stack, formula.placement).map((glyph) => glyphInk(glyph, 1));
        const end = start + Math.max(0, inks.length - 1) * stagger + duration;
        const clampedFrame = computed(() => Math.min(end, Math.max(start, frame())));
        return (
          <Canvas
            style={canvasStyle(formula, stack)}
            draw={(cx) => {
              const now = clampedFrame();
              inks.forEach((ink, index) => {
                const progress = writeProgress(now, start + index * stagger, duration);
                paintInk(cx, { ...ink, progress, writing: true }, formula.size);
              });
            }}
          />
        );
      }}
    </If>
  );
}

export function TexMorph(props: TexMorphProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const component = "TexMorph";
  const steps = morphSteps(component, props.steps);
  const formula = formulaOf(component, props);
  const duration = finitePositive(component, "durationInFrames", props.durationInFrames ?? MORPH_DURATION);
  const at = morphTimes(component, props.at, steps.length, duration);
  const frame = FrameContext().frame;
  const layouts = steps.map((source) => layoutOf(component, source, formula.typeset, formula.width, formula.size));
  return (
    <If when={layouts.every((layout) => layout() !== null)}>
      {() => {
        const values = layouts.map((layout) => layout()).filter(isLayout);
        if (values.length !== layouts.length) return null;
        const stack = stackOf(values, formula);
        const placed = values.map((value) => placeOn(value, stack, formula.placement));
        const clampedFrame = computed(() => Math.min(at[at.length - 1] + duration, Math.max(at[0] - 1, frame())));
        return (
          <Canvas
            style={canvasStyle(formula, stack)}
            draw={(cx) => paintInks(cx, morphInks(placed, at, duration, clampedFrame()), formula.size)}
          />
        );
      }}
    </If>
  );
}
