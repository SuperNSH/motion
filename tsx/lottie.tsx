import { Canvas, type CanvasRenderingContext2D, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext } from "./host";
import { useKit } from "./kit";

export type LottieData = Record<string, unknown>;

export type LottieMarker = { name: string; frame: number; durationInFrames: number };

export type LottieInfo = {
  width: number;
  height: number;
  fps: number;
  frames: number;
  duration: number;
  markers: LottieMarker[];
};

export type LottieDirection = "forward" | "reverse" | "alternate";

export type LottieResizeMode = "contain" | "cover" | "fill" | "none";

export type LottieProps = {
  src?: string;
  data?: LottieData;
  playbackRate?: number;
  loop?: boolean;
  direction?: LottieDirection;
  from?: number;
  to?: number;
  segment?: readonly [number, number];
  style?: ViewStyle;
  resizeMode?: LottieResizeMode;
  colors?: Readonly<Record<string, string>>;
};

type Rec = Record<string, unknown>;
type Vec = readonly number[];
type Pt = readonly [number, number];
type Mat = readonly [number, number, number, number, number, number];
type Cubic = readonly [number, number, number, number, number, number];
type Sub = { readonly x: number; readonly y: number; readonly curves: readonly Cubic[]; readonly closed: boolean };
type Geom = readonly Sub[];

type Key<T> = {
  readonly t: number;
  readonly s: T;
  readonly hold: boolean;
  readonly ox: Vec;
  readonly oy: Vec;
  readonly ix: Vec;
  readonly iy: Vec;
  readonly to: Vec | null;
  readonly ti: Vec | null;
};
type Prop<T> = { readonly keys: readonly Key<T>[] };
type PathValue = { readonly closed: boolean; readonly v: readonly Pt[]; readonly i: readonly Pt[]; readonly o: readonly Pt[] };

type Position = { readonly split: false; readonly p: Prop<Vec> } | { readonly split: true; readonly x: Prop<Vec>; readonly y: Prop<Vec> };
type Transform = {
  readonly anchor: Prop<Vec>;
  readonly position: Position;
  readonly scale: Prop<Vec>;
  readonly rotation: Prop<Vec>;
  readonly skew: Prop<Vec>;
  readonly skewAxis: Prop<Vec>;
  readonly opacity: Prop<Vec>;
};
type Placement = { readonly matrix: Mat; readonly opacity: number };

type GradientColor = {
  readonly kind: "gradient";
  readonly radial: boolean;
  readonly count: number;
  readonly stops: Prop<Vec>;
  readonly start: Prop<Vec>;
  readonly end: Prop<Vec>;
};
type Color = { readonly kind: "solid"; readonly rgb: Prop<Vec> } | GradientColor;
type LineCap = "butt" | "round" | "square";
type LineJoin = "miter" | "round" | "bevel";
type Dash = { readonly name: "d" | "g" | "o"; readonly value: Prop<Vec> };
type Stroke = {
  readonly width: Prop<Vec>;
  readonly cap: LineCap;
  readonly join: LineJoin;
  readonly miter: number;
  readonly dashes: readonly Dash[];
};
type Repeat = {
  readonly copies: Prop<Vec>;
  readonly offset: Prop<Vec>;
  readonly above: boolean;
  readonly anchor: Prop<Vec>;
  readonly position: Prop<Vec>;
  readonly scale: Prop<Vec>;
  readonly rotation: Prop<Vec>;
  readonly start: Prop<Vec>;
  readonly end: Prop<Vec>;
};

type ShapeItem =
  | { readonly kind: "group"; readonly items: readonly ShapeItem[]; readonly transform: Transform }
  | { readonly kind: "path"; readonly path: Prop<PathValue> }
  | { readonly kind: "rect"; readonly position: Prop<Vec>; readonly size: Prop<Vec>; readonly roundness: Prop<Vec>; readonly reversed: boolean }
  | { readonly kind: "ellipse"; readonly position: Prop<Vec>; readonly size: Prop<Vec>; readonly reversed: boolean }
  | {
      readonly kind: "polystar";
      readonly star: boolean;
      readonly position: Prop<Vec>;
      readonly outer: Prop<Vec>;
      readonly inner: Prop<Vec>;
      readonly points: Prop<Vec>;
      readonly rotation: Prop<Vec>;
    }
  | { readonly kind: "fill"; readonly color: Color; readonly opacity: Prop<Vec>; readonly evenOdd: boolean }
  | { readonly kind: "stroke"; readonly color: Color; readonly opacity: Prop<Vec>; readonly stroke: Stroke }
  | { readonly kind: "trim"; readonly start: Prop<Vec>; readonly end: Prop<Vec>; readonly offset: Prop<Vec>; readonly joined: boolean }
  | { readonly kind: "round"; readonly radius: Prop<Vec> }
  | { readonly kind: "merge" }
  | ({ readonly kind: "repeat" } & Repeat);

type FillStyle =
  | { readonly kind: "solid"; readonly css: string; readonly luma: number }
  | {
      readonly kind: "linear" | "radial";
      readonly from: Pt;
      readonly to: Pt;
      readonly stops: readonly (readonly [number, string])[];
      readonly luma: number;
    };

type StrokeStyle = {
  readonly width: number;
  readonly cap: LineCap;
  readonly join: LineJoin;
  readonly miter: number;
  readonly dash: readonly number[];
  readonly offset: number;
};

type Paint = {
  readonly fill: boolean;
  readonly geoms: readonly Geom[];
  readonly matrix: Mat;
  readonly alpha: number;
  readonly style: FillStyle;
  readonly evenOdd: boolean;
  readonly stroke: StrokeStyle | null;
};

type Mask = { readonly mode: "add" | "subtract" | "intersect"; readonly inverted: boolean; readonly path: Prop<PathValue> };
type Matte = "alpha" | "alphaInverted" | "luma" | "lumaInverted";
type TextDoc = {
  readonly time: number;
  readonly text: string;
  readonly font: string;
  readonly size: number;
  readonly color: Vec;
  readonly justify: number;
  readonly tracking: number;
  readonly leading: number;
};
type Content =
  | { readonly kind: "none" }
  | { readonly kind: "shapes"; readonly items: readonly ShapeItem[] }
  | { readonly kind: "solid"; readonly rgb: Vec; readonly width: number; readonly height: number }
  | { readonly kind: "image"; readonly uri: string; readonly width: number; readonly height: number }
  | { readonly kind: "precomp"; readonly comp: Comp; readonly width: number | null; readonly height: number | null }
  | { readonly kind: "text"; readonly docs: readonly TextDoc[] };

type Layer = {
  readonly name: string;
  readonly index: number;
  readonly parent: number | null;
  readonly inPoint: number;
  readonly outPoint: number;
  readonly startTime: number;
  readonly stretch: number;
  readonly timeRemap: Prop<Vec> | null;
  readonly transform: Transform;
  readonly masks: readonly Mask[];
  readonly matte: Matte | null;
  readonly matteSource: boolean;
  readonly hidden: boolean;
  readonly content: Content;
};
type Comp = { readonly layers: readonly Layer[]; readonly byIndex: ReadonlyMap<number, Layer> };
type Model = {
  readonly width: number;
  readonly height: number;
  readonly fps: number;
  readonly inPoint: number;
  readonly outPoint: number;
  readonly markers: readonly LottieMarker[];
  readonly root: Comp;
};

type Loader = {
  readonly dir: string | null;
  readonly assets: ReadonlyMap<string, Rec>;
  readonly comps: Map<string, Comp>;
  readonly active: Set<string>;
};

type Options = {
  readonly playbackRate: number;
  readonly loop: boolean;
  readonly direction: LottieDirection;
  readonly from: number | null;
  readonly to: number | null;
  readonly resizeMode: LottieResizeMode;
  readonly colors: ReadonlyMap<string, string>;
};

type Scene = {
  readonly cx: CanvasRenderingContext2D;
  readonly model: Model;
  readonly root: Mat;
  readonly colors: ReadonlyMap<string, string>;
};

const IDENTITY: Mat = [1, 0, 0, 1, 0, 0];
const KAPPA = 0.5522847498;
const LINEAR_OUT = 1 / 3;
const LINEAR_IN = 2 / 3;
const BISECTIONS = 48;
const ARC_SAMPLES = 64;
const CURVE_SAMPLES = 16;
const MAX_COPIES = 1000;
const BIG = 1e6;
const CAPS: readonly LineCap[] = ["butt", "round", "square"];
const JOINS: readonly LineJoin[] = ["miter", "round", "bevel"];
const MASK_MODES: Readonly<Record<string, "add" | "subtract" | "intersect">> = { a: "add", s: "subtract", i: "intersect" };
const MATTES: Readonly<Record<number, Matte>> = { 1: "alpha", 2: "alphaInverted", 3: "luma", 4: "lumaInverted" };
const EXPRESSION_PROPERTIES: Readonly<Record<string, string>> = {
  o: "opacity",
  r: "rotation",
  p: "position",
  a: "anchor point",
  s: "scale",
  sk: "skew",
  sa: "skew axis",
};
const ANIMATIONS = new WeakMap<object, Model>();
const COLOR_KEY = /^#[0-9a-fA-F]{6}$/;

function isRec(value: unknown): value is Rec {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function describe(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "an array";
  if (typeof value === "object") return "an object";
  return typeof value === "string" ? JSON.stringify(value) : String(value);
}

function recOf(value: unknown, where: string): Rec {
  if (!isRec(value)) throw new Error(`Lottie: ${where} must be an object, got ${describe(value)}`);
  return value;
}

function numbersOf(value: unknown, where: string): number[] {
  const list: unknown[] = Array.isArray(value) ? value : [value];
  const out: number[] = [];
  for (const entry of list) {
    if (typeof entry !== "number" || !Number.isFinite(entry)) {
      throw new Error(`Lottie: ${where} must hold finite numbers, got ${describe(entry)}`);
    }
    out.push(entry);
  }
  if (out.length === 0) throw new Error(`Lottie: ${where} must hold at least one number`);
  return out;
}

function numberOf(value: unknown, where: string, fallback: number): number {
  return value === undefined ? fallback : (numbersOf(value, where)[0] ?? fallback);
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function mod(value: number, divisor: number): number {
  return value - divisor * Math.floor(value / divisor);
}

function tangentOf(value: unknown, dimension: number, fallback: number, where: string): number[] {
  if (value === undefined) return new Array<number>(dimension).fill(fallback);
  const list = numbersOf(value, where);
  return Array.from({ length: dimension }, (_, index) => list[index] ?? list[0] ?? fallback);
}

function easingOf(frame: Rec, dimension: number, where: string): Pick<Key<Vec>, "ox" | "oy" | "ix" | "iy"> {
  const out = isRec(frame.o) ? frame.o : {};
  const inn = isRec(frame.i) ? frame.i : {};
  return {
    ox: tangentOf(out.x, dimension, LINEAR_OUT, where),
    oy: tangentOf(out.y, dimension, LINEAR_OUT, where),
    ix: tangentOf(inn.x, dimension, LINEAR_IN, where),
    iy: tangentOf(inn.y, dimension, LINEAR_IN, where),
  };
}

function pairOf(value: unknown, where: string): Vec | null {
  if (value === undefined) return null;
  const list = numbersOf(value, where);
  return list.length >= 2 ? [list[0] ?? 0, list[1] ?? 0] : null;
}

function constantProp<T>(value: T): Prop<T> {
  return { keys: [{ t: 0, s: value, hold: true, ox: [], oy: [], ix: [], iy: [], to: null, ti: null }] };
}

function frameEntries(list: readonly unknown[], where: string): { frame: Rec; time: number; value: unknown }[] {
  if (list.length === 0) throw new Error(`Lottie: ${where} is animated but has no keyframes`);
  const entries: { frame: Rec; time: number; value: unknown }[] = [];
  list.forEach((entry, index) => {
    const frame = recOf(entry, `${where} keyframe ${index}`);
    const previous = entries[entries.length - 1];
    const value = frame.s !== undefined ? frame.s : previous?.frame.e;
    if (value === undefined) throw new Error(`Lottie: ${where} keyframe ${index} has no value`);
    entries.push({ frame, time: numberOf(frame.t, `${where} keyframe ${index} time`, 0), value });
  });
  return entries;
}

function propOf(raw: unknown, where: string): Prop<Vec> {
  const prop = recOf(raw, where);
  if (prop.a !== 1) return constantProp(numbersOf(prop.k, where));
  const entries = frameEntries(Array.isArray(prop.k) ? prop.k : [], where);
  const dimension = numbersOf(entries[0]?.value, where).length;
  return {
    keys: entries.map((entry) => ({
      t: entry.time,
      s: numbersOf(entry.value, where),
      hold: entry.frame.h === 1,
      ...easingOf(entry.frame, dimension, where),
      to: pairOf(entry.frame.to, where),
      ti: pairOf(entry.frame.ti, where),
    })),
  };
}

function pointsOf(value: unknown, where: string): Pt[] {
  if (!Array.isArray(value)) throw new Error(`Lottie: ${where} must be a list of points, got ${describe(value)}`);
  return value.map((point) => {
    const pair = numbersOf(point, where);
    return [pair[0] ?? 0, pair[1] ?? 0];
  });
}

// why: Bodymovin wraps each animated path value in a one-element list.
function pathValueOf(value: unknown, where: string): PathValue {
  const shape = recOf(Array.isArray(value) && value.length === 1 ? value[0] : value, where);
  const v = pointsOf(shape.v, where);
  const i = pointsOf(shape.i, where);
  const o = pointsOf(shape.o, where);
  if (i.length !== v.length || o.length !== v.length) {
    throw new Error(`Lottie: ${where} has vertices and tangents of different lengths`);
  }
  return { closed: shape.c === true, v, i, o };
}

function pathProp(raw: unknown, where: string): Prop<PathValue> {
  const prop = recOf(raw, where);
  if (prop.a !== 1) return constantProp(pathValueOf(prop.k, where));
  const entries = frameEntries(Array.isArray(prop.k) ? prop.k : [], where);
  return {
    keys: entries.map((entry) => ({
      t: entry.time,
      s: pathValueOf(entry.value, where),
      hold: entry.frame.h === 1,
      ...easingOf(entry.frame, 1, where),
      to: null,
      ti: null,
    })),
  };
}

function propOr(raw: Rec, key: string, where: string, fallback: number[]): Prop<Vec> {
  return raw[key] === undefined ? constantProp(fallback) : propOf(raw[key], `${where} ${key}`);
}

function isStaticZero(value: unknown): boolean {
  if (value === undefined) return true;
  if (isRec(value) && value.a === 1) return false;
  return numbersOf(isRec(value) ? value.k : value, "value").every((entry) => entry === 0);
}

function locate<T>(keys: readonly Key<T>[], time: number): number {
  let low = 0;
  let high = keys.length - 1;
  while (high - low > 1) {
    const middle = (low + high) >> 1;
    if ((keys[middle]?.t ?? Infinity) <= time) low = middle;
    else high = middle;
  }
  return low;
}

function bezierAxis(p1: number, p2: number, t: number): number {
  const u = 1 - t;
  return 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t;
}

function easeAt(x1: number, y1: number, x2: number, y2: number, progress: number): number {
  if (progress <= 0) return 0;
  if (progress >= 1) return 1;
  const cx1 = clamp01(x1);
  const cx2 = clamp01(x2);
  let low = 0;
  let high = 1;
  for (let step = 0; step < BISECTIONS; step++) {
    const middle = (low + high) / 2;
    if (bezierAxis(cx1, cx2, middle) < progress) low = middle;
    else high = middle;
  }
  return bezierAxis(y1, y2, (low + high) / 2);
}

// why: Bodymovin stores a segment's easing handles and spatial tangents on its start keyframe.
function easeOf(key: Key<unknown>, dimension: number, progress: number): number[] {
  return Array.from({ length: dimension }, (_, j) =>
    easeAt(key.ox[j] ?? LINEAR_OUT, key.oy[j] ?? LINEAR_OUT, key.ix[j] ?? LINEAR_IN, key.iy[j] ?? LINEAR_IN, progress),
  );
}

function cubicAt(p0: Pt, c1: Pt, c2: Pt, p3: Pt, t: number): Pt {
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return [a * p0[0] + b * c1[0] + c * c2[0] + d * p3[0], a * p0[1] + b * c1[1] + c * c2[1] + d * p3[1]];
}

function spatialPoint(a: Key<Vec>, b: Key<Vec>, progress: number): Vec {
  const out = a.to ?? [0, 0];
  const inn = a.ti ?? [0, 0];
  const p0: Pt = [a.s[0] ?? 0, a.s[1] ?? 0];
  const c1: Pt = [p0[0] + (out[0] ?? 0), p0[1] + (out[1] ?? 0)];
  const p3: Pt = [b.s[0] ?? 0, b.s[1] ?? 0];
  const c2: Pt = [p3[0] + (inn[0] ?? 0), p3[1] + (inn[1] ?? 0)];
  const lengths = [0];
  let previous = p0;
  for (let step = 1; step <= ARC_SAMPLES; step++) {
    const point = cubicAt(p0, c1, c2, p3, step / ARC_SAMPLES);
    lengths.push((lengths[step - 1] ?? 0) + Math.hypot(point[0] - previous[0], point[1] - previous[1]));
    previous = point;
  }
  const total = lengths[ARC_SAMPLES] ?? 0;
  if (total <= 0) return p0;
  const target = (easeOf(a, 1, progress)[0] ?? progress) * total;
  let step = 1;
  while (step < ARC_SAMPLES && (lengths[step] ?? 0) < target) step++;
  const before = lengths[step - 1] ?? 0;
  const span = (lengths[step] ?? 0) - before;
  const fraction = span > 0 ? (target - before) / span : 0;
  return cubicAt(p0, c1, c2, p3, (step - 1 + fraction) / ARC_SAMPLES);
}

function sampleVec(prop: Prop<Vec>, time: number): Vec {
  const keys = prop.keys;
  const first = keys[0];
  const last = keys[keys.length - 1];
  if (first === undefined || last === undefined) return [];
  if (keys.length === 1 || time <= first.t) return first.s;
  if (time >= last.t) return last.s;
  const index = locate(keys, time);
  const a = keys[index];
  const b = keys[index + 1];
  if (a === undefined || b === undefined || a.hold || b.t <= a.t) return a?.s ?? [];
  const progress = (time - a.t) / (b.t - a.t);
  if (a.to !== null && a.ti !== null && a.s.length >= 2 && b.s.length >= 2) return spatialPoint(a, b, progress);
  const eased = easeOf(a, a.s.length, progress);
  return a.s.map((from, j) => from + ((b.s[j] ?? from) - from) * (eased[j] ?? progress));
}

function sampleScalar(prop: Prop<Vec>, time: number): number {
  return sampleVec(prop, time)[0] ?? 0;
}

function samplePath(prop: Prop<PathValue>, time: number): PathValue {
  const keys = prop.keys;
  const first = keys[0];
  const last = keys[keys.length - 1];
  if (first === undefined || last === undefined) throw new Error("Lottie: a path property has no keyframes");
  if (keys.length === 1 || time <= first.t) return first.s;
  if (time >= last.t) return last.s;
  const index = locate(keys, time);
  const a = keys[index];
  const b = keys[index + 1];
  if (a === undefined || b === undefined || a.hold || b.t <= a.t || a.s.v.length !== b.s.v.length) return first.s;
  const eased = easeOf(a, 1, (time - a.t) / (b.t - a.t))[0] ?? 0;
  const blend = (from: readonly Pt[], to: readonly Pt[]): Pt[] =>
    from.map((point, k) => {
      const end = to[k] ?? point;
      return [point[0] + (end[0] - point[0]) * eased, point[1] + (end[1] - point[1]) * eased];
    });
  return { closed: a.s.closed, v: blend(a.s.v, b.s.v), i: blend(a.s.i, b.s.i), o: blend(a.s.o, b.s.o) };
}

function isConstantAt(value: unknown, expected: number): boolean {
  if (value === undefined) return true;
  if (isRec(value) && value.a === 1) return false;
  return numbersOf(isRec(value) ? value.k : value, "value").every((entry) => entry === expected);
}

type Expression = { readonly owner: string; readonly key: string };

function expressionOf(value: unknown, key: string, owner: string): Expression | null {
  if (Array.isArray(value)) {
    for (const entry of value) {
      const found = expressionOf(entry, key, owner);
      if (found !== null) return found;
    }
    return null;
  }
  if (!isRec(value)) return null;
  if (typeof value.x === "string" && value.x.trim() !== "") return { owner, key };
  const scope = typeof value.ty === "string" ? value.ty : owner;
  for (const [child, entry] of Object.entries(value)) {
    const found = expressionOf(entry, child, scope);
    if (found !== null) return found;
  }
  return null;
}

function expressionName(found: Expression): string {
  if (found.owner === "layer" || found.owner === "tr") return EXPRESSION_PROPERTIES[found.key] ?? `"${found.key}"`;
  return `"${found.key}" of a ${found.owner} shape`;
}

function rejectUnsupported(raw: Rec, name: string): void {
  const where = `Lottie layer "${name}"`;
  if (Array.isArray(raw.ef) && raw.ef.length > 0) {
    const first = raw.ef[0];
    const effect = isRec(first) && typeof first.nm === "string" ? first.nm : "effect";
    throw new Error(`${where}: effect "${effect}" is not supported`);
  }
  if (Array.isArray(raw.sy) && raw.sy.length > 0) {
    const first = raw.sy[0];
    const style = isRec(first) && typeof first.nm === "string" ? first.nm : "layer style";
    throw new Error(`${where}: layer style "${style}" is not supported`);
  }
  const ks = isRec(raw.ks) ? raw.ks : {};
  const zOffset = isRec(ks.p) && Array.isArray(ks.p.k) && typeof ks.p.k[2] === "number" && ks.p.k[2] !== 0;
  if (raw.ddd === 1 && (["rx", "ry", "rz"].some((key) => !isStaticZero(ks[key])) || zOffset)) {
    throw new Error(`${where}: 3D layers are not supported`);
  }
  if (typeof raw.bm === "number" && raw.bm !== 0) throw new Error(`${where}: blend mode ${raw.bm} is not supported`);
  if (raw.ao === 1) throw new Error(`${where}: auto-orient is not supported`);
  const found = expressionOf(raw, "", "layer");
  if (found !== null) throw new Error(`${where}: an expression on ${expressionName(found)} is not supported`);
}

function positiveOf(value: unknown, key: string): number {
  const number = numberOf(value, key, Number.NaN);
  if (!(number > 0)) throw new Error(`Lottie: ${key} must be a positive number, got ${describe(value)}`);
  return number;
}

function transformOf(raw: unknown, where: string): Transform {
  const ks: Rec = raw === undefined ? {} : recOf(raw, `${where} transform`);
  const position: Position =
    isRec(ks.p) && ks.p.s === true
      ? { split: true, x: propOf(ks.p.x, `${where} position x`), y: propOf(ks.p.y, `${where} position y`) }
      : { split: false, p: ks.p === undefined ? constantProp([0, 0]) : propOf(ks.p, `${where} position`) };
  return {
    anchor: propOr(ks, "a", where, [0, 0]),
    position,
    scale: propOr(ks, "s", where, [100, 100]),
    rotation: propOr(ks, ks.r === undefined && ks.rz !== undefined ? "rz" : "r", where, [0]),
    skew: propOr(ks, "sk", where, [0]),
    skewAxis: propOr(ks, "sa", where, [0]),
    opacity: propOr(ks, "o", where, [100]),
  };
}

function hexRgb(hex: string): Vec {
  return [parseInt(hex.slice(1, 3), 16) / 255, parseInt(hex.slice(3, 5), 16) / 255, parseInt(hex.slice(5, 7), 16) / 255];
}

function colorOf(raw: Rec, gradient: boolean, where: string): Color {
  if (!gradient) return { kind: "solid", rgb: propOr(raw, "c", where, [0, 0, 0]) };
  const fill = recOf(raw.g, `${where} gradient`);
  if (!isStaticZero(raw.h) || !isStaticZero(raw.a)) throw new Error(`Lottie: ${where} uses a gradient highlight, which is not supported`);
  const count = numberOf(fill.p, `${where} gradient stops`, 0);
  if (!Number.isInteger(count) || count < 1) throw new Error(`Lottie: ${where} gradient needs at least one colour stop`);
  return {
    kind: "gradient",
    radial: numberOf(raw.t, `${where} gradient type`, 1) === 2,
    count,
    stops: propOf(fill.k, `${where} gradient stops`),
    start: propOr(raw, "s", where, [0, 0]),
    end: propOr(raw, "e", where, [0, 0]),
  };
}

function strokeOf(raw: Rec, where: string): Stroke {
  const dashes: Dash[] = Array.isArray(raw.d)
    ? raw.d.map((entry) => {
        const dash = recOf(entry, `${where} dash`);
        if (dash.n !== "d" && dash.n !== "g" && dash.n !== "o") {
          throw new Error(`Lottie: ${where} dash kind ${describe(dash.n)} is not supported`);
        }
        return { name: dash.n, value: propOr(dash, "v", where, [0]) };
      })
    : [];
  const cap = CAPS[numberOf(raw.lc, `${where} line cap`, 2) - 1];
  const join = JOINS[numberOf(raw.lj, `${where} line join`, 2) - 1];
  if (cap === undefined || join === undefined) throw new Error(`Lottie: ${where} has an unknown line cap or join`);
  return { width: propOr(raw, "w", where, [1]), cap, join, miter: numberOf(raw.ml, where, 4), dashes };
}

function reversedOf(raw: Rec, where: string): boolean {
  return numberOf(raw.d, `${where} direction`, 1) === 3;
}

function shapesOf(list: unknown, where: string): ShapeItem[] {
  if (list === undefined) return [];
  if (!Array.isArray(list)) throw new Error(`Lottie: ${where} shapes must be a list, got ${describe(list)}`);
  const items: ShapeItem[] = [];
  list.forEach((entry) => {
    const raw = recOf(entry, `${where} shape`);
    if (raw.hd === true || raw.ty === "tr") return;
    const type = typeof raw.ty === "string" ? raw.ty : describe(raw.ty);
    switch (raw.ty) {
      case "gr": {
        const contents: unknown[] = Array.isArray(raw.it) ? raw.it : [];
        const transform = contents.filter((item) => isRec(item) && item.ty === "tr").pop();
        items.push({
          kind: "group",
          items: shapesOf(contents.filter((item) => !(isRec(item) && item.ty === "tr")), where),
          transform: transformOf(transform, where),
        });
        return;
      }
      case "sh":
        items.push({ kind: "path", path: pathProp(raw.ks, `${where} path`) });
        return;
      case "rc":
        items.push({
          kind: "rect",
          position: propOr(raw, "p", where, [0, 0]),
          size: propOr(raw, "s", where, [100, 100]),
          roundness: propOr(raw, "r", where, [0]),
          reversed: reversedOf(raw, where),
        });
        return;
      case "el":
        items.push({
          kind: "ellipse",
          position: propOr(raw, "p", where, [0, 0]),
          size: propOr(raw, "s", where, [100, 100]),
          reversed: reversedOf(raw, where),
        });
        return;
      case "sr": {
        if (!isStaticZero(raw.os) || !isStaticZero(raw.is)) {
          throw new Error(`Lottie: ${where} star roundness is not supported`);
        }
        items.push({
          kind: "polystar",
          star: numberOf(raw.sy, `${where} star type`, 1) === 1,
          position: propOr(raw, "p", where, [0, 0]),
          outer: propOr(raw, "or", where, [100]),
          inner: propOr(raw, "ir", where, [50]),
          points: propOr(raw, "pt", where, [5]),
          rotation: propOr(raw, "r", where, [0]),
        });
        return;
      }
      case "fl":
      case "gf":
        items.push({
          kind: "fill",
          color: colorOf(raw, raw.ty === "gf", where),
          opacity: propOr(raw, "o", where, [100]),
          evenOdd: numberOf(raw.r, `${where} fill rule`, 1) === 2,
        });
        return;
      case "st":
      case "gs":
        items.push({
          kind: "stroke",
          color: colorOf(raw, raw.ty === "gs", where),
          opacity: propOr(raw, "o", where, [100]),
          stroke: strokeOf(raw, where),
        });
        return;
      case "tm":
        items.push({
          kind: "trim",
          start: propOr(raw, "s", where, [0]),
          end: propOr(raw, "e", where, [100]),
          offset: propOr(raw, "o", where, [0]),
          joined: numberOf(raw.m, `${where} trim mode`, 1) === 2,
        });
        return;
      case "rd":
        items.push({ kind: "round", radius: propOr(raw, "r", where, [0]) });
        return;
      case "mm":
        if (numberOf(raw.mm, `${where} merge mode`, 1) !== 1) {
          throw new Error(`Lottie: ${where} merge mode ${describe(raw.mm)} is not supported, only merge`);
        }
        items.push({ kind: "merge" });
        return;
      case "rp": {
        const transform = isRec(raw.tr) ? raw.tr : {};
        items.push({
          kind: "repeat",
          copies: propOr(raw, "c", where, [3]),
          offset: propOr(raw, "o", where, [0]),
          above: numberOf(raw.m, `${where} repeater order`, 1) !== 2,
          anchor: propOr(transform, "a", where, [0, 0]),
          position: propOr(transform, "p", where, [0, 0]),
          scale: propOr(transform, "s", where, [100, 100]),
          rotation: propOr(transform, "r", where, [0]),
          start: propOr(transform, "so", where, [100]),
          end: propOr(transform, "eo", where, [100]),
        });
        return;
      }
      default:
        throw new Error(`Lottie: ${where} shape "${type}" is not supported`);
    }
  });
  return items;
}

function masksOf(raw: unknown, where: string): Mask[] {
  if (raw === undefined) return [];
  if (!Array.isArray(raw)) throw new Error(`Lottie: ${where} masks must be a list`);
  const masks: Mask[] = [];
  raw.forEach((entry) => {
    const mask = recOf(entry, `${where} mask`);
    const mode = typeof mask.mode === "string" ? mask.mode : "a";
    if (mode === "n") return;
    const kind = MASK_MODES[mode];
    if (kind === undefined) throw new Error(`Lottie: ${where} mask mode "${mode}" is not supported`);
    if (!isConstantAt(mask.o, 100)) throw new Error(`Lottie: ${where} mask opacity below 100 is not supported`);
    if (!isStaticZero(mask.x)) throw new Error(`Lottie: ${where} mask expansion is not supported`);
    masks.push({ mode: kind, inverted: mask.inv === true, path: pathProp(mask.pt, `${where} mask path`) });
  });
  return masks;
}

function textOf(raw: unknown, where: string): TextDoc[] {
  const text = recOf(raw, `${where} text`);
  if (Array.isArray(text.a) && text.a.length > 0) throw new Error(`Lottie: ${where} text animators are not supported`);
  if (isRec(text.p) && Object.keys(text.p).length > 0) throw new Error(`Lottie: ${where} text on a path is not supported`);
  const source = recOf(text.d, `${where} text document`);
  const list: unknown[] = Array.isArray(source.k) ? source.k : [source.k];
  return list
    .map((entry) => {
      const holder = recOf(entry, `${where} text keyframe`);
      const doc = isRec(holder.s) ? holder.s : holder;
      if (doc.sc !== undefined && numberOf(doc.sw, `${where} text stroke`, 0) > 0) {
        throw new Error(`Lottie: ${where} text stroke is not supported`);
      }
      const size = numberOf(doc.s, `${where} text size`, 12);
      return {
        time: isRec(holder.s) && typeof holder.t === "number" ? holder.t : 0,
        text: typeof doc.t === "string" ? doc.t : "",
        font: typeof doc.f === "string" ? doc.f : "sans-serif",
        size,
        color: doc.fc === undefined ? [1, 1, 1] : numbersOf(doc.fc, `${where} text colour`),
        justify: numberOf(doc.j, `${where} text justification`, 0),
        tracking: numberOf(doc.tr, `${where} text tracking`, 0),
        leading: numberOf(doc.lh, `${where} text leading`, size * 1.2),
      };
    })
    .sort((a, b) => a.time - b.time);
}

function assetOf(id: string, loader: Loader, where: string): Rec {
  const asset = loader.assets.get(id);
  if (asset === undefined) throw new Error(`Lottie: ${where} uses asset ${id}, which the animation does not have`);
  return asset;
}

function refOf(raw: Rec, where: string): string {
  if (typeof raw.refId !== "string" && typeof raw.refId !== "number") {
    throw new Error(`Lottie: ${where} has no refId`);
  }
  return String(raw.refId);
}

function joinPath(...parts: string[]): string {
  return parts
    .filter((part) => part.length > 0)
    .join("/")
    .replace(/\/+/g, "/");
}

function imageUri(asset: Rec, dir: string | null, where: string): string {
  if (typeof asset.p !== "string") throw new Error(`Lottie: ${where} image asset has no file`);
  if (asset.p.startsWith("data:")) {
    throw new Error(`Lottie: ${where} embeds its image as a data URI: pass the animation with src, which writes the image out`);
  }
  if (asset.p.startsWith("asset:/")) return asset.p;
  if (dir === null) {
    throw new Error(`Lottie: ${where} image ${asset.p} is a file: pass src so it is found beside the JSON`);
  }
  return `asset:/${joinPath(dir, typeof asset.u === "string" ? asset.u : "", asset.p)}`;
}

function contentOf(raw: Rec, type: number, name: string, loader: Loader): Content {
  const where = `layer "${name}"`;
  switch (type) {
    case 0: {
      const id = refOf(raw, where);
      return {
        kind: "precomp",
        comp: compOf(id, loader, name),
        width: raw.w === undefined ? null : numberOf(raw.w, `${where} width`, 0),
        height: raw.h === undefined ? null : numberOf(raw.h, `${where} height`, 0),
      };
    }
    case 1: {
      if (typeof raw.sc !== "string" || !COLOR_KEY.test(raw.sc)) {
        throw new Error(`Lottie: ${where} solid colour must be #rrggbb, got ${describe(raw.sc)}`);
      }
      return {
        kind: "solid",
        rgb: hexRgb(raw.sc),
        width: numberOf(raw.sw, `${where} solid width`, 0),
        height: numberOf(raw.sh, `${where} solid height`, 0),
      };
    }
    case 2: {
      const asset = assetOf(refOf(raw, where), loader, name);
      return {
        kind: "image",
        uri: imageUri(asset, loader.dir, where),
        width: numberOf(asset.w, `${where} image width`, 0),
        height: numberOf(asset.h, `${where} image height`, 0),
      };
    }
    case 3:
    case 6:
      return { kind: "none" };
    case 4:
      return { kind: "shapes", items: shapesOf(raw.shapes, where) };
    case 5:
      return { kind: "text", docs: textOf(raw.t, where) };
    default:
      throw new Error(`Lottie: ${where} is a layer of type ${type}, which is not supported`);
  }
}

function layerOf(raw: Rec, position: number, loader: Loader, defaultOut: number): Layer {
  const name = typeof raw.nm === "string" ? raw.nm : `layer ${position + 1}`;
  const where = `layer "${name}"`;
  rejectUnsupported(raw, name);
  const tt = raw.tt === undefined ? 0 : numberOf(raw.tt, `${where} matte`, 0);
  const matte = tt === 0 ? null : (MATTES[tt] ?? null);
  if (tt !== 0 && matte === null) throw new Error(`Lottie: ${where} track matte type ${tt} is not supported`);
  if (matte !== null && position === 0) {
    throw new Error(`Lottie: ${where} has a track matte, but no layer above it to be the matte`);
  }
  const stretch = numberOf(raw.sr, `${where} stretch`, 1);
  if (!(stretch > 0)) throw new Error(`Lottie: ${where} stretch must be above 0, got ${stretch}`);
  return {
    name,
    index: numberOf(raw.ind, where, position + 1),
    parent: raw.parent === undefined ? null : numberOf(raw.parent, `${where} parent`, 0),
    inPoint: numberOf(raw.ip, `${where} in point`, 0),
    outPoint: numberOf(raw.op, `${where} out point`, defaultOut),
    startTime: numberOf(raw.st, `${where} start time`, 0),
    stretch,
    timeRemap: raw.tm === undefined ? null : propOf(raw.tm, `${where} time remap`),
    transform: transformOf(raw.ks, where),
    masks: masksOf(raw.masksProperties, where),
    matte,
    matteSource: raw.td === 1,
    hidden: raw.hd === true,
    content: contentOf(raw, numberOf(raw.ty, `${where} type`, -1), name, loader),
  };
}

function layersOf(list: unknown, loader: Loader, where: string, defaultOut: number): Comp {
  if (!Array.isArray(list)) throw new Error(`Lottie: ${where} has no layer list`);
  const layers = list.map((entry, position) =>
    layerOf(recOf(entry, `${where} layer ${position + 1}`), position, loader, defaultOut),
  );
  return { layers, byIndex: new Map(layers.map((layer) => [layer.index, layer] as const)) };
}

function compOf(id: string, loader: Loader, name: string): Comp {
  const known = loader.comps.get(id);
  if (known !== undefined) return known;
  if (loader.active.has(id)) throw new Error(`Lottie layer "${name}": precomposition ${id} contains itself`);
  const asset = assetOf(id, loader, `layer "${name}"`);
  loader.active.add(id);
  const comp = layersOf(asset.layers, loader, `precomposition ${id}`, Infinity);
  loader.active.delete(id);
  loader.comps.set(id, comp);
  return comp;
}

function markersOf(list: unknown, inPoint: number): LottieMarker[] {
  if (!Array.isArray(list)) return [];
  return list.map((entry) => {
    const marker = recOf(entry, "marker");
    return {
      name: typeof marker.cm === "string" ? marker.cm : "",
      frame: numberOf(marker.tm, "marker time", 0) - inPoint,
      durationInFrames: numberOf(marker.dr, "marker duration", 0),
    };
  });
}

function modelOf(data: LottieData, dir: string | null): Model {
  const known = ANIMATIONS.get(data);
  if (known !== undefined) return known;
  const root = recOf(data, "the animation");
  const inPoint = numberOf(root.ip, "ip", 0);
  const outPoint = numberOf(root.op, "op", Number.NaN);
  if (!(outPoint > inPoint)) throw new Error(`Lottie: op must come after ip, got ${outPoint} after ${inPoint}`);
  const assets = new Map<string, Rec>();
  if (Array.isArray(root.assets)) {
    for (const entry of root.assets) {
      const asset = recOf(entry, "asset");
      if (typeof asset.id === "string" || typeof asset.id === "number") assets.set(String(asset.id), asset);
    }
  }
  const loader: Loader = { dir, assets, comps: new Map(), active: new Set() };
  const model: Model = {
    width: positiveOf(root.w, "w"),
    height: positiveOf(root.h, "h"),
    fps: positiveOf(root.fr, "fr"),
    inPoint,
    outPoint,
    markers: markersOf(root.markers, inPoint),
    root: layersOf(root.layers, loader, "the animation", outPoint),
  };
  ANIMATIONS.set(data, model);
  return model;
}

export function getLottieInfo(data: LottieData): LottieInfo {
  const root = recOf(data, "the animation");
  const fps = positiveOf(root.fr, "fr");
  const inPoint = numberOf(root.ip, "ip", 0);
  const frames = numberOf(root.op, "op", Number.NaN) - inPoint;
  if (!(frames > 0)) throw new Error(`Lottie: op must come after ip`);
  return {
    width: positiveOf(root.w, "w"),
    height: positiveOf(root.h, "h"),
    fps,
    frames,
    duration: frames / fps,
    markers: markersOf(root.markers, inPoint),
  };
}

function pt(x: number, y: number): Pt {
  return [x, y];
}

function cubicOf(c1: Pt, c2: Pt, end: Pt): Cubic {
  return [c1[0], c1[1], c2[0], c2[1], end[0], end[1]];
}

function mul(a: Mat, b: Mat): Mat {
  return [
    a[0] * b[0] + a[2] * b[1],
    a[1] * b[0] + a[3] * b[1],
    a[0] * b[2] + a[2] * b[3],
    a[1] * b[2] + a[3] * b[3],
    a[0] * b[4] + a[2] * b[5] + a[4],
    a[1] * b[4] + a[3] * b[5] + a[5],
  ];
}

function translation(x: number, y: number): Mat {
  return [1, 0, 0, 1, x, y];
}

function rotation(radians: number): Mat {
  const cos = Math.cos(radians);
  const sin = Math.sin(radians);
  return [cos, sin, -sin, cos, 0, 0];
}

function scaling(x: number, y: number): Mat {
  return [x, 0, 0, y, 0, 0];
}

function shearX(radians: number): Mat {
  return [1, 0, Math.tan(radians), 1, 0, 0];
}

function applyMat(m: Mat, p: Pt): Pt {
  return pt(m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]);
}

function transformSub(sub: Sub, m: Mat): Sub {
  const start = applyMat(m, pt(sub.x, sub.y));
  return {
    x: start[0],
    y: start[1],
    closed: sub.closed,
    curves: sub.curves.map((c) => cubicOf(applyMat(m, pt(c[0], c[1])), applyMat(m, pt(c[2], c[3])), applyMat(m, pt(c[4], c[5])))),
  };
}

function degrees(value: number): number {
  return (value * Math.PI) / 180;
}

function placementOf(transform: Transform, time: number): Placement {
  const anchor = sampleVec(transform.anchor, time);
  const position: Vec =
    transform.position.split
      ? [sampleScalar(transform.position.x, time), sampleScalar(transform.position.y, time)]
      : sampleVec(transform.position.p, time);
  const scale = sampleVec(transform.scale, time);
  const sx = (scale[0] ?? 100) / 100;
  const sy = (scale[1] ?? scale[0] ?? 100) / 100;
  const turn = degrees(sampleScalar(transform.rotation, time));
  const skew = degrees(sampleScalar(transform.skew, time));
  const axis = degrees(sampleScalar(transform.skewAxis, time));
  const opacity = clamp01(sampleScalar(transform.opacity, time) / 100);
  const skewing = mul(rotation(axis), mul(shearX(-skew), rotation(-axis)));
  const ax = anchor[0] ?? 0;
  const ay = anchor[1] ?? 0;
  const matrix = mul(
    translation(position[0] ?? 0, position[1] ?? 0),
    mul(rotation(turn), mul(skewing, mul(scaling(sx, sy), translation(-ax, -ay)))),
  );
  return { matrix, opacity };
}

function reverseSub(sub: Sub): Sub {
  const starts: Pt[] = [];
  let at = pt(sub.x, sub.y);
  for (const c of sub.curves) {
    starts.push(at);
    at = pt(c[4], c[5]);
  }
  const curves: Cubic[] = [];
  for (let index = sub.curves.length - 1; index >= 0; index--) {
    const c = sub.curves[index];
    const from = starts[index];
    if (c !== undefined && from !== undefined) curves.push(cubicOf(pt(c[2], c[3]), pt(c[0], c[1]), from));
  }
  return { x: at[0], y: at[1], curves, closed: sub.closed };
}

function directed(geom: Geom, reversed: boolean): Geom {
  return reversed ? geom.map((sub) => reverseSub(sub)) : geom;
}

function rectGeom(x: number, y: number, width: number, height: number, radius: number, reversed: boolean): Geom {
  const r = Math.max(0, Math.min(radius, width / 2, height / 2));
  const x0 = x;
  const y0 = y;
  const x1 = x + width;
  const y1 = y + height;
  const k = KAPPA * r;
  const pen = penAt(pt(x1, y0 + r));
  pen.line(pt(x1, y1 - r));
  if (r > 0) pen.bend(pt(x1, y1 - r + k), pt(x1 - r + k, y1), pt(x1 - r, y1));
  pen.line(pt(x0 + r, y1));
  if (r > 0) pen.bend(pt(x0 + r - k, y1), pt(x0, y1 - r + k), pt(x0, y1 - r));
  pen.line(pt(x0, y0 + r));
  if (r > 0) pen.bend(pt(x0, y0 + r - k), pt(x0 + r - k, y0), pt(x0 + r, y0));
  pen.line(pt(x1 - r, y0));
  if (r > 0) pen.bend(pt(x1 - r + k, y0), pt(x1, y0 + r - k), pt(x1, y0 + r));
  return directed([pen.done(true)], reversed);
}

function ellipseGeom(cx: number, cy: number, rx: number, ry: number, reversed: boolean): Geom {
  const kx = KAPPA * rx;
  const ky = KAPPA * ry;
  const pen = penAt(pt(cx, cy - ry));
  pen.bend(pt(cx + kx, cy - ry), pt(cx + rx, cy - ky), pt(cx + rx, cy));
  pen.bend(pt(cx + rx, cy + ky), pt(cx + kx, cy + ry), pt(cx, cy + ry));
  pen.bend(pt(cx - kx, cy + ry), pt(cx - rx, cy + ky), pt(cx - rx, cy));
  pen.bend(pt(cx - rx, cy - ky), pt(cx - kx, cy - ry), pt(cx, cy - ry));
  return directed([pen.done(true)], reversed);
}

function starGeom(star: boolean, cx: number, cy: number, outer: number, inner: number, points: number, turn: number): Geom {
  const count = Math.max(3, Math.floor(points));
  const vertices = star ? count * 2 : count;
  const first = degrees(turn - 90);
  const corners = Array.from({ length: vertices }, (_, index) => {
    const radius = star && index % 2 === 1 ? inner : outer;
    const angle = first + (index * 2 * Math.PI) / vertices;
    return pt(cx + radius * Math.cos(angle), cy + radius * Math.sin(angle));
  });
  const start = corners[0] ?? pt(cx, cy);
  const pen = penAt(start);
  corners.slice(1).forEach((corner) => pen.line(corner));
  pen.line(start);
  return [pen.done(true)];
}

function pathGeom(value: PathValue): Geom {
  const count = value.v.length;
  const start = value.v[0];
  if (count === 0 || start === undefined) return [];
  const pen = penAt(start);
  const segments = value.closed ? count : count - 1;
  for (let k = 0; k < segments; k++) {
    const next = (k + 1) % count;
    const from = value.v[k] ?? start;
    const to = value.v[next] ?? start;
    const out = value.o[k] ?? pt(0, 0);
    const into = value.i[next] ?? pt(0, 0);
    pen.bend(pt(from[0] + out[0], from[1] + out[1]), pt(to[0] + into[0], to[1] + into[1]), to);
  }
  return [pen.done(value.closed)];
}

function penAt(start: Pt) {
  const curves: Cubic[] = [];
  let at = start;
  return {
    line(to: Pt): void {
      curves.push(cubicOf(at, to, to));
      at = to;
    },
    bend(c1: Pt, c2: Pt, to: Pt): void {
      curves.push(cubicOf(c1, c2, to));
      at = to;
    },
    done(closed: boolean): Sub {
      return { x: start[0], y: start[1], curves, closed };
    },
  };
}

function curveTable(start: Pt, c: Cubic): number[] {
  const table = [0];
  const c1 = pt(c[0], c[1]);
  const c2 = pt(c[2], c[3]);
  const end = pt(c[4], c[5]);
  let previous = start;
  let total = 0;
  for (let step = 1; step <= CURVE_SAMPLES; step++) {
    const point = cubicAt(start, c1, c2, end, step / CURVE_SAMPLES);
    total += Math.hypot(point[0] - previous[0], point[1] - previous[1]);
    table.push(total);
    previous = point;
  }
  return table;
}

function subLength(sub: Sub): number {
  let at = pt(sub.x, sub.y);
  let total = 0;
  for (const c of sub.curves) {
    total += curveTable(at, c)[CURVE_SAMPLES] ?? 0;
    at = pt(c[4], c[5]);
  }
  return total;
}

function paramAt(table: readonly number[], length: number): number {
  let step = 0;
  while (step < CURVE_SAMPLES - 1 && (table[step + 1] ?? 0) < length) step++;
  const before = table[step] ?? 0;
  const after = table[step + 1] ?? before;
  const fraction = after > before ? (length - before) / (after - before) : 0;
  return (step + fraction) / CURVE_SAMPLES;
}

function splitAt(p: readonly Pt[], t: number): [Pt[], Pt[]] {
  const lerp = (a: Pt, b: Pt): Pt => pt(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
  const q0 = lerp(p[0] ?? pt(0, 0), p[1] ?? pt(0, 0));
  const q1 = lerp(p[1] ?? pt(0, 0), p[2] ?? pt(0, 0));
  const q2 = lerp(p[2] ?? pt(0, 0), p[3] ?? pt(0, 0));
  const r0 = lerp(q0, q1);
  const r1 = lerp(q1, q2);
  const s = lerp(r0, r1);
  return [
    [p[0] ?? s, q0, r0, s],
    [s, r1, q2, p[3] ?? s],
  ];
}

function sliceCubic(start: Pt, c: Cubic, from: number, to: number): { start: Pt; curve: Cubic } {
  const points = [start, pt(c[0], c[1]), pt(c[2], c[3]), pt(c[4], c[5])];
  const right = splitAt(points, from)[1];
  const left = splitAt(right, (to - from) / (1 - from))[0];
  return { start: left[0] ?? start, curve: cubicOf(left[1] ?? start, left[2] ?? start, left[3] ?? start) };
}

function extractSub(sub: Sub, from: number, to: number): Sub | null {
  let offset = 0;
  let at = pt(sub.x, sub.y);
  let start: Pt | null = null;
  const curves: Cubic[] = [];
  for (const c of sub.curves) {
    const table = curveTable(at, c);
    const length = table[CURVE_SAMPLES] ?? 0;
    const first = offset;
    const last = offset + length;
    if (length > 0 && last > from && first < to) {
      const a = paramAt(table, Math.min(length, Math.max(0, from - first)));
      const b = paramAt(table, Math.min(length, Math.max(0, to - first)));
      if (b > a) {
        const piece = sliceCubic(at, c, a, b);
        start ??= piece.start;
        curves.push(piece.curve);
      }
    }
    offset = last;
    at = pt(c[4], c[5]);
  }
  return start === null ? null : { x: start[0], y: start[1], curves, closed: false };
}

function windowsOf(low: number, high: number, shift: number, total: number): [number, number][] {
  const span = (high - low) * total;
  if (!(total > 0) || !(span > 0)) return [];
  const begin = mod(low + shift, 1) * total;
  const end = begin + span;
  return end <= total ? [[begin, end]] : [[begin, total], [0, end - total]];
}

function pieceOf(sub: Sub, from: number, to: number, length: number): Sub[] {
  if (from <= 0 && to >= length) return [sub];
  const piece = extractSub(sub, from, to);
  return piece === null ? [] : [piece];
}

function trimGeoms(geoms: readonly Geom[], startPct: number, endPct: number, offsetDeg: number, joined: boolean): Geom[] {
  const low = Math.min(startPct, endPct) / 100;
  const high = Math.max(startPct, endPct) / 100;
  const shift = offsetDeg / 360;
  const spans = geoms.flatMap((geom, owner) => geom.map((sub) => ({ sub, owner, length: subLength(sub) })));
  const out: Sub[][] = geoms.map(() => []);
  if (joined) {
    const total = spans.reduce((sum, span) => sum + span.length, 0);
    const windows = windowsOf(low, high, shift, total);
    let base = 0;
    for (const span of spans) {
      for (const [from, to] of windows) {
        const lo = Math.max(from, base);
        const hi = Math.min(to, base + span.length);
        if (hi > lo) out[span.owner]?.push(...pieceOf(span.sub, lo - base, hi - base, span.length));
      }
      base += span.length;
    }
  } else {
    for (const span of spans) {
      for (const [from, to] of windowsOf(low, high, shift, span.length)) {
        out[span.owner]?.push(...pieceOf(span.sub, from, to, span.length));
      }
    }
  }
  return out;
}

function isStraight(at: Pt, c: Cubic): boolean {
  const dx = c[4] - at[0];
  const dy = c[5] - at[1];
  const length = Math.hypot(dx, dy);
  const cross = (x: number, y: number): number => (x - at[0]) * dy - (y - at[1]) * dx;
  const tolerance = 1e-6 * (length + 1);
  return Math.abs(cross(c[0], c[1])) <= tolerance && Math.abs(cross(c[2], c[3])) <= tolerance;
}

function roundSub(sub: Sub, radius: number): Sub {
  const points: Pt[] = [pt(sub.x, sub.y)];
  let at = points[0] ?? pt(0, 0);
  for (const c of sub.curves) {
    if (!isStraight(at, c)) return sub;
    at = pt(c[4], c[5]);
    points.push(at);
  }
  const first = points[0] ?? at;
  const last = points[points.length - 1] ?? at;
  if (sub.closed && points.length > 1 && Math.hypot(first[0] - last[0], first[1] - last[1]) < 1e-9) points.pop();
  const count = points.length;
  if (count < 3) return sub;
  const corners = points.map((vertex, index) => {
    const edge = sub.closed || (index > 0 && index < count - 1);
    if (!edge) return { entry: vertex, exit: vertex, vertex, rounded: false };
    const before = points[(index - 1 + count) % count] ?? vertex;
    const after = points[(index + 1) % count] ?? vertex;
    const back = Math.hypot(before[0] - vertex[0], before[1] - vertex[1]);
    const forward = Math.hypot(after[0] - vertex[0], after[1] - vertex[1]);
    const cut = Math.min(radius, back / 2, forward / 2);
    if (!(cut > 0)) return { entry: vertex, exit: vertex, vertex, rounded: false };
    const entry = pt(vertex[0] + ((before[0] - vertex[0]) * cut) / back, vertex[1] + ((before[1] - vertex[1]) * cut) / back);
    const exit = pt(vertex[0] + ((after[0] - vertex[0]) * cut) / forward, vertex[1] + ((after[1] - vertex[1]) * cut) / forward);
    return { entry, exit, vertex, rounded: true };
  });
  const start = corners[0]?.exit ?? pt(sub.x, sub.y);
  const pen = penAt(start);
  const order = sub.closed ? [...corners.slice(1).map((_, index) => index + 1), 0] : corners.slice(1).map((_, index) => index + 1);
  for (const index of order) {
    const corner = corners[index];
    if (corner === undefined) continue;
    pen.line(corner.entry);
    if (corner.rounded) {
      const toward = (from: Pt): Pt => pt(from[0] + (corner.vertex[0] - from[0]) * KAPPA, from[1] + (corner.vertex[1] - from[1]) * KAPPA);
      pen.bend(toward(corner.entry), toward(corner.exit), corner.exit);
    }
  }
  return pen.done(sub.closed);
}

function geometryOf(items: readonly ShapeItem[], time: number, limit: number): Geom[] {
  let geoms: Geom[] = [];
  items.forEach((item, index) => {
    const reached = index < limit;
    switch (item.kind) {
      case "group": {
        if (!reached) return;
        const placed = placementOf(item.transform, time);
        const inner = geometryOf(item.items, time, Infinity);
        geoms.push(...inner.map((geom) => geom.map((sub) => transformSub(sub, placed.matrix))));
        return;
      }
      case "path":
        if (reached) geoms.push(pathGeom(samplePath(item.path, time)));
        return;
      case "rect": {
        if (!reached) return;
        const center = sampleVec(item.position, time);
        const size = sampleVec(item.size, time);
        const width = size[0] ?? 0;
        const height = size[1] ?? 0;
        geoms.push(
          rectGeom(
            (center[0] ?? 0) - width / 2,
            (center[1] ?? 0) - height / 2,
            width,
            height,
            sampleScalar(item.roundness, time),
            item.reversed,
          ),
        );
        return;
      }
      case "ellipse": {
        if (!reached) return;
        const center = sampleVec(item.position, time);
        const size = sampleVec(item.size, time);
        geoms.push(ellipseGeom(center[0] ?? 0, center[1] ?? 0, (size[0] ?? 0) / 2, (size[1] ?? 0) / 2, item.reversed));
        return;
      }
      case "polystar": {
        if (!reached) return;
        const center = sampleVec(item.position, time);
        geoms.push(
          starGeom(
            item.star,
            center[0] ?? 0,
            center[1] ?? 0,
            sampleScalar(item.outer, time),
            sampleScalar(item.inner, time),
            sampleScalar(item.points, time),
            sampleScalar(item.rotation, time),
          ),
        );
        return;
      }
      case "trim":
        geoms = trimGeoms(
          geoms,
          sampleScalar(item.start, time),
          sampleScalar(item.end, time),
          sampleScalar(item.offset, time),
          item.joined,
        );
        return;
      case "round": {
        const radius = sampleScalar(item.radius, time);
        if (radius > 0) geoms = geoms.map((geom) => geom.map((sub) => roundSub(sub, radius)));
        return;
      }
      case "merge":
        geoms = geoms.length === 0 ? [] : [geoms.flat()];
        return;
      case "repeat": {
        if (!reached) return;
        const above = geoms;
        geoms = copiesOf(item, time).flatMap((copy) =>
          above.map((geom) => geom.map((sub) => transformSub(sub, copy.matrix))),
        );
        return;
      }
      case "fill":
      case "stroke":
        return;
    }
  });
  return geoms;
}

function evaluatePaints(items: readonly ShapeItem[], time: number, colors: ReadonlyMap<string, string>): Paint[] {
  let paints: Paint[] = [];
  items.forEach((item, index) => {
    switch (item.kind) {
      case "group": {
        const placed = placementOf(item.transform, time);
        const inner = evaluatePaints(item.items, time, colors);
        paints.push(
          ...inner.map((paint) => ({
            ...paint,
            matrix: mul(placed.matrix, paint.matrix),
            alpha: clamp01(paint.alpha * placed.opacity),
          })),
        );
        return;
      }
      case "fill":
        paints.push({
          fill: true,
          geoms: geometryOf(items, time, index),
          matrix: IDENTITY,
          alpha: clamp01(sampleScalar(item.opacity, time) / 100),
          style: fillStyleOf(item.color, time, colors),
          evenOdd: item.evenOdd,
          stroke: null,
        });
        return;
      case "stroke":
        paints.push({
          fill: false,
          geoms: geometryOf(items, time, index),
          matrix: IDENTITY,
          alpha: clamp01(sampleScalar(item.opacity, time) / 100),
          style: fillStyleOf(item.color, time, colors),
          evenOdd: false,
          stroke: strokeStyleOf(item.stroke, time),
        });
        return;
      case "repeat": {
        const copies = copiesOf(item, time);
        const ordered = item.above ? copies : [...copies].reverse();
        const above = paints;
        paints = ordered.flatMap((copy) =>
          above.map((paint) => ({
            ...paint,
            matrix: mul(copy.matrix, paint.matrix),
            alpha: clamp01(paint.alpha * copy.opacity),
          })),
        );
        return;
      }
      default:
        return;
    }
  });
  return paints;
}

function luminance(rgb: Vec): number {
  return 0.2126 * (rgb[0] ?? 0) + 0.7152 * (rgb[1] ?? 0) + 0.0722 * (rgb[2] ?? 0);
}

function channel(value: number): number {
  return Math.round(clamp01(value) * 255);
}

function colorCss(rgb: Vec, colors: ReadonlyMap<string, string>): string {
  const r = channel(rgb[0] ?? 0);
  const g = channel(rgb[1] ?? 0);
  const b = channel(rgb[2] ?? 0);
  const hex = `#${[r, g, b].map((value) => value.toString(16).padStart(2, "0")).join("")}`;
  return colors.get(hex) ?? `rgb(${r}, ${g}, ${b})`;
}

function alphaAt(stops: readonly Pt[], offset: number): number {
  const first = stops[0];
  const last = stops[stops.length - 1];
  if (first === undefined || last === undefined) return 1;
  if (offset <= first[0]) return first[1];
  if (offset >= last[0]) return last[1];
  for (let index = 1; index < stops.length; index++) {
    const before = stops[index - 1] ?? first;
    const after = stops[index] ?? last;
    if (offset <= after[0]) {
      const span = after[0] - before[0];
      return span > 0 ? before[1] + ((after[1] - before[1]) * (offset - before[0])) / span : after[1];
    }
  }
  return last[1];
}

function gradientStops(values: Vec, count: number): { offset: number; css: string; luma: number }[] {
  const alphas: Pt[] = [];
  for (let j = count * 4; j + 1 < values.length; j += 2) alphas.push(pt(values[j] ?? 0, values[j + 1] ?? 1));
  return Array.from({ length: count }, (_, index) => {
    const base = index * 4;
    const offset = clamp01(values[base] ?? 0);
    const r = values[base + 1] ?? 0;
    const g = values[base + 2] ?? 0;
    const b = values[base + 3] ?? 0;
    const alpha = clamp01(alphaAt(alphas, offset));
    return {
      offset,
      css: `rgba(${channel(r)}, ${channel(g)}, ${channel(b)}, ${alpha})`,
      luma: luminance([r, g, b]),
    };
  });
}

function fillStyleOf(color: Color, time: number, colors: ReadonlyMap<string, string>): FillStyle {
  if (color.kind === "solid") {
    const rgb = sampleVec(color.rgb, time);
    return { kind: "solid", css: colorCss(rgb, colors), luma: luminance(rgb) };
  }
  const stops = gradientStops(sampleVec(color.stops, time), color.count);
  const start = sampleVec(color.start, time);
  const end = sampleVec(color.end, time);
  const average = stops.reduce((sum, stop) => sum + stop.luma, 0) / Math.max(1, stops.length);
  return {
    kind: color.radial ? "radial" : "linear",
    from: pt(start[0] ?? 0, start[1] ?? 0),
    to: pt(end[0] ?? 0, end[1] ?? 0),
    stops: stops.map((stop) => [stop.offset, stop.css] as const),
    luma: average,
  };
}

function strokeStyleOf(stroke: Stroke, time: number): StrokeStyle {
  const dash: number[] = [];
  let offset = 0;
  for (const entry of stroke.dashes) {
    const value = sampleScalar(entry.value, time);
    if (entry.name === "o") offset = value;
    else dash.push(value);
  }
  return {
    width: sampleScalar(stroke.width, time),
    cap: stroke.cap,
    join: stroke.join,
    miter: stroke.miter,
    dash,
    offset,
  };
}

type Copy = { readonly matrix: Mat; readonly opacity: number };

function copiesOf(item: Repeat, time: number): Copy[] {
  const count = Math.floor(sampleScalar(item.copies, time));
  if (!(count >= 0) || count > MAX_COPIES) {
    throw new Error(`Lottie: a repeater of ${count} copies is outside 0 to ${MAX_COPIES}`);
  }
  const offset = sampleScalar(item.offset, time);
  const anchor = sampleVec(item.anchor, time);
  const position = sampleVec(item.position, time);
  const scale = sampleVec(item.scale, time);
  const turn = sampleScalar(item.rotation, time);
  const from = sampleScalar(item.start, time);
  const to = sampleScalar(item.end, time);
  const ax = anchor[0] ?? 0;
  const ay = anchor[1] ?? 0;
  return Array.from({ length: count }, (_, k) => {
    const index = k + offset;
    const fraction = count > 1 ? k / (count - 1) : 0;
    const opacity = clamp01((from + (to - from) * fraction) / 100);
    const sx = Math.pow((scale[0] ?? 100) / 100, index);
    const sy = Math.pow((scale[1] ?? scale[0] ?? 100) / 100, index);
    const matrix = mul(
      translation(ax + (position[0] ?? 0) * index, ay + (position[1] ?? 0) * index),
      mul(rotation(degrees(turn * index)), mul(scaling(sx, sy), translation(-ax, -ay))),
    );
    return { matrix, opacity };
  });
}

const FRAME_SUBS: readonly Sub[] = rectGeom(-BIG, -BIG, 2 * BIG, 2 * BIG, 0, false);

function emit(cx: CanvasRenderingContext2D, geoms: readonly Geom[]): void {
  for (const geom of geoms) {
    for (const sub of geom) {
      cx.moveTo(sub.x, sub.y);
      for (const c of sub.curves) cx.bezierCurveTo(c[0], c[1], c[2], c[3], c[4], c[5]);
      if (sub.closed) cx.closePath();
    }
  }
}

function setMatrix(cx: CanvasRenderingContext2D, m: Mat): void {
  cx.setTransform(m[0], m[1], m[2], m[3], m[4], m[5]);
}

function clipTo(scene: Scene, subs: readonly Sub[], evenOdd: boolean): void {
  setMatrix(scene.cx, scene.root);
  scene.cx.beginPath();
  emit(scene.cx, [subs]);
  scene.cx.clip(evenOdd ? "evenodd" : "nonzero");
}

function applyMasks(scene: Scene, masks: readonly Mask[], time: number, world: Mat): void {
  const shapes = masks.map((mask) => ({
    mask,
    subs: pathGeom(samplePath(mask.path, time)).map((sub) => transformSub(sub, world)),
  }));
  const additive = shapes.filter((shape) => shape.mask.mode === "add" && !shape.mask.inverted).flatMap((shape) => shape.subs);
  if (additive.length > 0) clipTo(scene, additive, false);
  for (const { mask, subs } of shapes) {
    if (mask.mode === "add" && !mask.inverted) continue;
    const subtracts =
      (mask.mode === "add" && mask.inverted) ||
      (mask.mode === "subtract" && !mask.inverted) ||
      (mask.mode === "intersect" && mask.inverted);
    if (subtracts) clipTo(scene, [...FRAME_SUBS, ...subs], true);
    else clipTo(scene, subs, false);
  }
}

function isVisible(layer: Layer, time: number): boolean {
  return time >= layer.inPoint && time < layer.outPoint;
}

function ownTimeOf(scene: Scene, layer: Layer, time: number): number {
  if (layer.timeRemap !== null) return sampleScalar(layer.timeRemap, time) * scene.model.fps;
  return (time - layer.startTime) / layer.stretch;
}

function worldOf(scene: Scene, comp: Comp, layer: Layer, time: number, base: Mat, depth: number): Mat {
  if (depth > 64) throw new Error(`Lottie layer "${layer.name}": its parent layers form a loop`);
  const parent = layer.parent === null ? undefined : comp.byIndex.get(layer.parent);
  const start = parent === undefined ? base : worldOf(scene, comp, parent, time, base, depth + 1);
  return mul(start, placementOf(layer.transform, ownTimeOf(scene, layer, time)).matrix);
}

function silhouetteOf(scene: Scene, comp: Comp, layer: Layer, time: number, base: Mat, luma: boolean): Sub[] {
  if (!isVisible(layer, time)) return [];
  const own = ownTimeOf(scene, layer, time);
  const world = worldOf(scene, comp, layer, time, base, 0);
  const content = layer.content;
  switch (content.kind) {
    case "shapes":
      return evaluatePaints(content.items, own, scene.colors)
        .filter((paint) => paint.stroke === null && (!luma || paint.style.luma >= 0.5))
        .flatMap((paint) => paint.geoms.flatMap((geom) => geom.map((sub) => transformSub(sub, mul(world, paint.matrix)))));
    case "solid":
      return !luma || luminance(content.rgb) >= 0.5
        ? rectGeom(0, 0, content.width, content.height, 0, false).map((sub) => transformSub(sub, world))
        : [];
    case "image":
      return rectGeom(0, 0, content.width, content.height, 0, false).map((sub) => transformSub(sub, world));
    case "precomp":
      return content.comp.layers
        .filter((child) => !child.matteSource && !child.hidden)
        .flatMap((child) => silhouetteOf(scene, content.comp, child, own, world, luma));
    default:
      return [];
  }
}

function applyMatte(scene: Scene, comp: Comp, position: number, matte: Matte, time: number, base: Mat): void {
  const source = comp.layers[position - 1];
  if (source === undefined) return;
  const luma = matte === "luma" || matte === "lumaInverted";
  const inverted = matte === "alphaInverted" || matte === "lumaInverted";
  const subs = silhouetteOf(scene, comp, source, time, base, luma);
  clipTo(scene, inverted ? [...FRAME_SUBS, ...subs] : subs, inverted);
}

function styleOf(cx: CanvasRenderingContext2D, style: FillStyle): string | ReturnType<CanvasRenderingContext2D["createLinearGradient"]> {
  if (style.kind === "solid") return style.css;
  const gradient =
    style.kind === "radial"
      ? cx.createRadialGradient(style.from[0], style.from[1], 0, style.from[0], style.from[1], Math.hypot(style.to[0] - style.from[0], style.to[1] - style.from[1]))
      : cx.createLinearGradient(style.from[0], style.from[1], style.to[0], style.to[1]);
  for (const [offset, css] of style.stops) gradient.addColorStop(offset, css);
  return gradient;
}

function drawPaint(scene: Scene, paint: Paint, world: Mat, alpha: number): void {
  const { cx } = scene;
  const opacity = clamp01(alpha * paint.alpha);
  if (opacity <= 0) return;
  cx.save();
  setMatrix(cx, mul(scene.root, mul(world, paint.matrix)));
  cx.globalAlpha = opacity;
  if (paint.stroke === null) {
    cx.fillStyle = styleOf(cx, paint.style);
    cx.beginPath();
    emit(cx, paint.geoms);
    cx.fill(paint.evenOdd ? "evenodd" : "nonzero");
  } else if (paint.stroke.width > 0) {
    cx.strokeStyle = styleOf(cx, paint.style);
    cx.lineWidth = paint.stroke.width;
    cx.lineCap = paint.stroke.cap;
    cx.lineJoin = paint.stroke.join;
    cx.miterLimit = paint.stroke.miter;
    cx.setLineDash([...paint.stroke.dash]);
    cx.lineDashOffset = paint.stroke.offset;
    cx.beginPath();
    emit(cx, paint.geoms);
    cx.stroke();
  }
  cx.restore();
}

function textAt(docs: readonly TextDoc[], time: number): TextDoc | undefined {
  let found = docs[0];
  for (const doc of docs) if (doc.time <= time) found = doc;
  return found;
}

function drawText(scene: Scene, docs: readonly TextDoc[], time: number, world: Mat, alpha: number): void {
  const doc = textAt(docs, time);
  if (doc === undefined) return;
  const { cx } = scene;
  setMatrix(cx, mul(scene.root, world));
  cx.globalAlpha = alpha;
  cx.font = `${doc.size}px "${doc.font.replace(/["\\]/g, "")}", sans-serif`;
  cx.fillStyle = colorCss(doc.color, scene.colors);
  cx.textAlign = "left";
  cx.textBaseline = "alphabetic";
  const spacing = (doc.tracking / 1000) * doc.size;
  doc.text.split(/\r\n|\r|\n/).forEach((line, row) => {
    const glyphs = Array.from(line);
    const advances = glyphs.map((glyph) => cx.measureText(glyph).width);
    const width = advances.reduce((sum, advance) => sum + advance, 0) + spacing * Math.max(0, glyphs.length - 1);
    let x = doc.justify === 2 ? -width / 2 : doc.justify === 1 ? -width : 0;
    const y = row * doc.leading;
    glyphs.forEach((glyph, index) => {
      cx.fillText(glyph, x, y);
      x += (advances[index] ?? 0) + spacing;
    });
  });
}

function drawContent(scene: Scene, layer: Layer, time: number, world: Mat, alpha: number): void {
  const { cx } = scene;
  const content = layer.content;
  switch (content.kind) {
    case "none":
      return;
    case "shapes": {
      const paints = evaluatePaints(content.items, time, scene.colors);
      for (let index = paints.length - 1; index >= 0; index--) {
        const paint = paints[index];
        if (paint !== undefined) drawPaint(scene, paint, world, alpha);
      }
      return;
    }
    case "solid":
      setMatrix(cx, mul(scene.root, world));
      cx.globalAlpha = alpha;
      cx.fillStyle = colorCss(content.rgb, scene.colors);
      cx.fillRect(0, 0, content.width, content.height);
      return;
    case "image":
      setMatrix(cx, mul(scene.root, world));
      cx.globalAlpha = alpha;
      cx.drawImage(content.uri, 0, 0, content.width, content.height);
      return;
    case "text":
      drawText(scene, content.docs, time, world, alpha);
      return;
    case "precomp":
      if (content.width !== null && content.height !== null) {
        clipTo(scene, rectGeom(0, 0, content.width, content.height, 0, false).map((sub) => transformSub(sub, world)), false);
      }
      drawComp(scene, content.comp, time, world, alpha);
      return;
  }
}

function drawLayer(scene: Scene, comp: Comp, position: number, time: number, base: Mat, alpha: number): void {
  const layer = comp.layers[position];
  if (layer === undefined) return;
  const own = ownTimeOf(scene, layer, time);
  const world = worldOf(scene, comp, layer, time, base, 0);
  const layerAlpha = alpha * placementOf(layer.transform, own).opacity;
  scene.cx.save();
  if (layer.masks.length > 0) applyMasks(scene, layer.masks, own, world);
  if (layer.matte !== null) applyMatte(scene, comp, position, layer.matte, time, base);
  drawContent(scene, layer, own, world, layerAlpha);
  scene.cx.restore();
}

function drawComp(scene: Scene, comp: Comp, time: number, base: Mat, alpha: number): void {
  for (let position = comp.layers.length - 1; position >= 0; position--) {
    const layer = comp.layers[position];
    if (layer === undefined || layer.matteSource || layer.hidden || !isVisible(layer, time)) continue;
    drawLayer(scene, comp, position, time, base, alpha);
  }
}

function fitOf(mode: LottieResizeMode, width: number, height: number, boxWidth: number, boxHeight: number): Mat {
  const fitX = boxWidth / width;
  const fitY = boxHeight / height;
  const scale = mode === "contain" ? Math.min(fitX, fitY) : mode === "cover" ? Math.max(fitX, fitY) : 1;
  const sx = mode === "fill" ? fitX : scale;
  const sy = mode === "fill" ? fitY : scale;
  return [sx, 0, 0, sy, (boxWidth - width * sx) / 2, (boxHeight - height * sy) / 2];
}

function rootTime(frameNumber: number, fps: number, model: Model, options: Options): number {
  const frames = model.outPoint - model.inPoint;
  const from = options.from ?? 0;
  const to = options.to ?? frames;
  if (!(from >= 0 && to <= frames && to > from)) {
    throw new Error(`<Lottie>: from and to must be a range inside the animation's ${frames} frames, got ${from} to ${to}`);
  }
  const span = to - from;
  const elapsed = (frameNumber / fps) * model.fps * options.playbackRate;
  const last = span - 1;
  let position: number;
  if (options.direction === "alternate" && options.loop) {
    const cycle = mod(elapsed, 2 * span);
    position = cycle < span ? cycle : 2 * span - 1 - cycle;
  } else if (options.loop) {
    const cycle = mod(elapsed, span);
    position = options.direction === "reverse" ? mod(last - cycle, span) : cycle;
  } else {
    const held = Math.min(elapsed, Math.max(0, last));
    position = options.direction === "reverse" ? Math.max(0, last) - held : held;
  }
  return model.inPoint + from + position;
}

function paintFrame(
  cx: CanvasRenderingContext2D,
  model: Model,
  frameNumber: number,
  fps: number,
  options: Options,
  box: { width: number; height: number },
): void {
  if (!(box.width > 0 && box.height > 0)) return;
  const time = rootTime(frameNumber, fps, model, options);
  const scene: Scene = {
    cx,
    model,
    root: fitOf(options.resizeMode, model.width, model.height, box.width, box.height),
    colors: options.colors,
  };
  drawComp(scene, model.root, time, IDENTITY, 1);
}

const RESIZE_MODES: readonly LottieResizeMode[] = ["contain", "cover", "fill", "none"];
const DIRECTIONS: readonly LottieDirection[] = ["forward", "reverse", "alternate"];

function optionsOf(props: LottieProps): Options {
  const playbackRate = props.playbackRate ?? 1;
  if (!Number.isFinite(playbackRate) || playbackRate <= 0) {
    throw new Error(`<Lottie>: playbackRate must be a positive number, got ${playbackRate}`);
  }
  const direction = props.direction ?? "forward";
  if (!DIRECTIONS.includes(direction)) throw new Error(`<Lottie>: direction must be forward, reverse or alternate, got ${direction}`);
  const resizeMode = props.resizeMode ?? "contain";
  if (!RESIZE_MODES.includes(resizeMode)) {
    throw new Error(`<Lottie>: resizeMode must be contain, cover, fill or none, got ${resizeMode}`);
  }
  if (props.segment !== undefined && (props.from !== undefined || props.to !== undefined)) {
    throw new Error("<Lottie>: give segment or from and to, not both");
  }
  const from = props.segment?.[0] ?? props.from ?? null;
  const to = props.segment?.[1] ?? props.to ?? null;
  for (const [label, value] of [["from", from], ["to", to]] as const) {
    if (value !== null && (!Number.isFinite(value) || value < 0)) {
      throw new Error(`<Lottie>: ${label} must be a finite frame from 0, got ${value}`);
    }
  }
  const colors = new Map<string, string>();
  for (const [key, value] of Object.entries(props.colors ?? {})) {
    if (!COLOR_KEY.test(key)) throw new Error(`<Lottie>: colors key ${key} must be a #rrggbb colour`);
    if (value.trim() === "") throw new Error(`<Lottie>: colors value for ${key} is empty`);
    colors.set(key.toLowerCase(), value);
  }
  return { playbackRate, loop: props.loop ?? false, direction, from, to, resizeMode, colors };
}

function dirOf(src: string): string {
  const path = src.startsWith("asset:/") ? src.slice("asset:/".length) : src;
  const at = path.lastIndexOf("/");
  return at < 0 ? "" : path.slice(0, at);
}

export function useLottieInfo(src: string): () => LottieInfo | null {
  if (typeof src !== "string" || src.length === 0) {
    throw new Error(`useLottieInfo: src must be a non-empty string, not ${JSON.stringify(src)}`);
  }
  const answer = useKit<LottieData | null>("lottie-load", { src }, null);
  return () => {
    const data = answer();
    return data === null ? null : getLottieInfo(data);
  };
}

export function Lottie(props: LottieProps) {
  const frame = FrameContext().frame;
  const fps = ConfigContext().fps;
  const options = optionsOf(props);
  if ((props.src === undefined) === (props.data === undefined)) {
    throw new Error("<Lottie>: give src or data, not both or neither");
  }
  const style: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "100%", ...props.style };
  if (props.data !== undefined) {
    const model = modelOf(props.data, null);
    return <Canvas style={style} draw={(cx, box) => paintFrame(cx, model, frame(), fps, options, box)} />;
  }
  const src = props.src ?? "";
  if (src.length === 0) throw new Error("<Lottie>: src must be a non-empty string");
  const answer = useKit<LottieData | null>("lottie-load", { src }, null);
  return (
    <Canvas
      style={style}
      draw={(cx, box) => {
        const data = answer();
        if (data !== null) paintFrame(cx, modelOf(data, dirOf(src)), frame(), fps, options, box);
      }}
    />
  );
}
