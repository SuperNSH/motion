export type PathPoint = { readonly x: number; readonly y: number };

export type PathCurve = readonly [number, number, number, number, number, number];

export type PathSubpath = {
  readonly x: number;
  readonly y: number;
  readonly curves: readonly PathCurve[];
  readonly closed: boolean;
};

export type PathData = readonly PathSubpath[];

export type PathInput = string | PathData;

export type AffineMatrix = readonly [number, number, number, number, number, number];

export type PathBounds = { readonly x: number; readonly y: number; readonly width: number; readonly height: number };

export type PathTangent = { readonly dx: number; readonly dy: number; readonly angle: number };

export type CatmullRomOptions = { readonly closed?: boolean; readonly tension?: number };

export type LineCap = "butt" | "round" | "square";

export type LineJoin = "miter" | "round" | "bevel";

export type SvgShape = {
  readonly data: PathData;
  readonly fill: string;
  readonly stroke: string;
  readonly strokeWidth: number;
  readonly cap: LineCap;
  readonly join: LineJoin;
};

export type SvgViewBox = { readonly x: number; readonly y: number; readonly width: number; readonly height: number };

export type SvgPaths = { readonly viewBox: SvgViewBox; readonly shapes: readonly SvgShape[] };

export type SvgScan = { readonly paths: SvgPaths } | { readonly unsupported: string };

type MutableSubpath = { x: number; y: number; curves: PathCurve[]; closed: boolean };

type Cursor = { readonly text: string; at: number };

type Span = {
  readonly points: readonly number[];
  readonly start: number;
  readonly length: number;
  readonly table: readonly number[];
  readonly subStart: number;
  subEnd: number;
  readonly sub: number;
  readonly closed: boolean;
};

type Measure = { readonly total: number; readonly spans: readonly Span[] };

type Contour = { readonly sub: PathSubpath; readonly samples: readonly PathPoint[]; readonly area: number };

type Pair =
  | { readonly kind: "curves"; readonly from: PathSubpath; readonly to: PathSubpath }
  | { readonly kind: "samples"; readonly from: readonly PathPoint[]; readonly to: readonly PathPoint[]; readonly closed: boolean };

type XmlNode = { readonly name: string; readonly attributes: Map<string, string>; readonly children: XmlNode[] };

type SvgStyle = {
  readonly fill: string;
  readonly stroke: string;
  readonly strokeWidth: number;
  readonly cap: LineCap;
  readonly join: LineJoin;
  readonly color: string;
  readonly matrix: AffineMatrix;
};

class SvgUnsupported extends Error {}

const SAMPLES = 64;
const CACHE_LIMIT = 256;
const DEFAULT_TENSION = 0.5;
const IDENTITY: AffineMatrix = [1, 0, 0, 1, 0, 0];
const NUMBER = /[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/y;
const SEPARATOR = /[\s,]/;
const COMMAND_LETTER = /[A-Za-z]/;
const LENGTH = /^\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)(?:px)?\s*$/;
const ARITY = new Map<string, number>([
  ["M", 2],
  ["L", 2],
  ["H", 1],
  ["V", 1],
  ["C", 6],
  ["S", 4],
  ["Q", 4],
  ["T", 2],
  ["A", 7],
  ["Z", 0],
]);
const TAG = /<([A-Za-z_][\w:.-]*)((?:\s+[A-Za-z_][\w:.-]*\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(\/?)>/y;
const ATTRIBUTE = /([A-Za-z_][\w:.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
const ENTITY = /&(?:(amp|lt|gt|quot|apos)|#(\d+)|#x([0-9a-fA-F]+));/g;
const ENTITIES: Readonly<Record<string, string>> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };
const TRANSFORM_ITEM = /([A-Za-z]+)\s*\(([^()]*)\)/g;
const INERT_ELEMENTS = new Set(["defs", "title", "desc", "metadata"]);
const UNSUPPORTED_PROPERTIES = [
  "opacity",
  "fill-opacity",
  "stroke-opacity",
  "fill-rule",
  "clip-rule",
  "clip-path",
  "mask",
  "filter",
  "display",
  "visibility",
  "stroke-miterlimit",
  "stroke-dasharray",
  "stroke-dashoffset",
];
const LINE_CAPS: readonly LineCap[] = ["butt", "round", "square"];
const LINE_JOINS: readonly LineJoin[] = ["miter", "round", "bevel"];
const ROOT_STYLE: SvgStyle = {
  fill: "#000000",
  stroke: "none",
  strokeWidth: 1,
  cap: "butt",
  join: "miter",
  color: "#000000",
  matrix: IDENTITY,
};

const parsedCache = new Map<string, PathData>();
const scanCache = new Map<string, SvgScan>();
const measureCache = new WeakMap<object, Measure>();
const boundsCache = new WeakMap<object, PathBounds>();

function remember<T>(cache: Map<string, T>, key: string, value: T): T {
  if (cache.size >= CACHE_LIMIT) cache.clear();
  cache.set(key, value);
  return value;
}

function resolve(path: PathInput): PathData {
  if (typeof path === "string") return parsePath(path);
  if (!Array.isArray(path)) throw new Error(`path: expected SVG path data or a path, got ${String(path)}`);
  return path;
}

function skipSeparators(cursor: Cursor): void {
  while (cursor.at < cursor.text.length && SEPARATOR.test(cursor.text[cursor.at])) cursor.at += 1;
}

function readNumber(cursor: Cursor): number {
  NUMBER.lastIndex = cursor.at;
  const match = NUMBER.exec(cursor.text);
  if (match === null) {
    throw new Error(`parsePath: expected a number at ${cursor.at} in ${JSON.stringify(cursor.text)}`);
  }
  cursor.at = NUMBER.lastIndex;
  skipSeparators(cursor);
  return Number(match[0]);
}

function readFlag(cursor: Cursor): number {
  const char = cursor.text[cursor.at];
  if (char !== "0" && char !== "1") {
    throw new Error(`parsePath: expected an arc flag (0 or 1) at ${cursor.at} in ${JSON.stringify(cursor.text)}`);
  }
  cursor.at += 1;
  skipSeparators(cursor);
  return char === "1" ? 1 : 0;
}

function lineCurve(x1: number, y1: number, x2: number, y2: number): PathCurve {
  return [x1 + (x2 - x1) / 3, y1 + (y2 - y1) / 3, x1 + (2 * (x2 - x1)) / 3, y1 + (2 * (y2 - y1)) / 3, x2, y2];
}

function arcCurves(
  x1: number,
  y1: number,
  radiusX: number,
  radiusY: number,
  angle: number,
  largeArc: number,
  sweep: number,
  x2: number,
  y2: number,
): PathCurve[] {
  if (x1 === x2 && y1 === y2) return [];
  let rx = Math.abs(radiusX);
  let ry = Math.abs(radiusY);
  if (rx === 0 || ry === 0) return [lineCurve(x1, y1, x2, y2)];
  const phi = (angle * Math.PI) / 180;
  const cosPhi = Math.cos(phi);
  const sinPhi = Math.sin(phi);
  const halfDx = (x1 - x2) / 2;
  const halfDy = (y1 - y2) / 2;
  const x1p = cosPhi * halfDx + sinPhi * halfDy;
  const y1p = -sinPhi * halfDx + cosPhi * halfDy;
  const lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if (lambda > 1) {
    rx *= Math.sqrt(lambda);
    ry *= Math.sqrt(lambda);
  }
  const rx2 = rx * rx;
  const ry2 = ry * ry;
  const numerator = rx2 * ry2 - rx2 * y1p * y1p - ry2 * x1p * x1p;
  const denominator = rx2 * y1p * y1p + ry2 * x1p * x1p;
  let factor = denominator === 0 ? 0 : Math.sqrt(Math.max(0, numerator / denominator));
  if (largeArc === sweep) factor = -factor;
  const cxp = (factor * rx * y1p) / ry;
  const cyp = (-factor * ry * x1p) / rx;
  const cx = cosPhi * cxp - sinPhi * cyp + (x1 + x2) / 2;
  const cy = sinPhi * cxp + cosPhi * cyp + (y1 + y2) / 2;
  const ux = (x1p - cxp) / rx;
  const uy = (y1p - cyp) / ry;
  const vx = (-x1p - cxp) / rx;
  const vy = (-y1p - cyp) / ry;
  const start = Math.atan2(uy, ux);
  let sweepAngle = Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
  if (sweep === 0 && sweepAngle > 0) sweepAngle -= 2 * Math.PI;
  if (sweep === 1 && sweepAngle < 0) sweepAngle += 2 * Math.PI;
  const count = Math.max(1, Math.ceil(Math.abs(sweepAngle) / (Math.PI / 2)));
  const step = sweepAngle / count;
  const alpha = (4 / 3) * Math.tan(step / 4);
  const toPlane = (px: number, py: number): [number, number] => [
    cx + cosPhi * px - sinPhi * py,
    cy + sinPhi * px + cosPhi * py,
  ];
  const curves: PathCurve[] = [];
  for (let i = 0; i < count; i++) {
    const a = start + i * step;
    const b = a + step;
    const cosA = Math.cos(a);
    const sinA = Math.sin(a);
    const cosB = Math.cos(b);
    const sinB = Math.sin(b);
    const [c1x, c1y] = toPlane(rx * cosA - alpha * rx * sinA, ry * sinA + alpha * ry * cosA);
    const [c2x, c2y] = toPlane(rx * cosB + alpha * rx * sinB, ry * sinB - alpha * ry * cosB);
    const [ex, ey] = i === count - 1 ? [x2, y2] : toPlane(rx * cosB, ry * sinB);
    curves.push([c1x, c1y, c2x, c2y, ex, ey]);
  }
  return curves;
}

export function parsePath(d: string): PathData {
  if (typeof d !== "string") throw new Error(`parsePath: d must be a string, got ${String(d)}`);
  const hit = parsedCache.get(d);
  if (hit !== undefined) return hit;
  return remember(parsedCache, d, readCommands(d));
}

function readCommands(text: string): PathData {
  const cursor: Cursor = { text, at: 0 };
  const out: MutableSubpath[] = [];
  let current: MutableSubpath | null = null;
  let x = 0;
  let y = 0;
  let command = "";
  let cubicControl: PathPoint | null = null;
  let quadControl: PathPoint | null = null;

  const drawing = (): MutableSubpath => {
    if (current === null || current.closed) {
      const fresh: MutableSubpath = { x, y, curves: [], closed: false };
      out.push(fresh);
      current = fresh;
      return fresh;
    }
    return current;
  };
  const pushCurve = (curve: PathCurve): void => {
    drawing().curves.push(curve);
    x = curve[4];
    y = curve[5];
  };
  const lineTo = (ex: number, ey: number): void => pushCurve(lineCurve(x, y, ex, ey));
  const quadTo = (qx: number, qy: number, ex: number, ey: number): void => {
    pushCurve([x + (2 / 3) * (qx - x), y + (2 / 3) * (qy - y), ex + (2 / 3) * (qx - ex), ey + (2 / 3) * (qy - ey), ex, ey]);
  };
  const closeSubpath = (): void => {
    const sub = current;
    if (sub === null || sub.closed) return;
    if (x !== sub.x || y !== sub.y) lineTo(sub.x, sub.y);
    sub.closed = true;
    x = sub.x;
    y = sub.y;
  };

  skipSeparators(cursor);
  while (cursor.at < text.length) {
    if (COMMAND_LETTER.test(text[cursor.at])) {
      const letter = text[cursor.at];
      if (!ARITY.has(letter.toUpperCase())) {
        throw new Error(`parsePath: unknown command "${letter}" at ${cursor.at} in ${JSON.stringify(text)}`);
      }
      command = letter;
      cursor.at += 1;
      skipSeparators(cursor);
    } else if (command === "" || command.toUpperCase() === "Z") {
      throw new Error(`parsePath: expected a command letter at ${cursor.at} in ${JSON.stringify(text)}`);
    }
    const upper = command.toUpperCase();
    if (out.length === 0 && upper !== "M") {
      throw new Error(`parsePath: a path must start with M, not ${command}, in ${JSON.stringify(text)}`);
    }
    const relative = command !== upper;
    const args: number[] = [];
    const arity = ARITY.get(upper) ?? 0;
    for (let i = 0; i < arity; i++) {
      args.push(upper === "A" && (i === 3 || i === 4) ? readFlag(cursor) : readNumber(cursor));
    }
    const ox = relative ? x : 0;
    const oy = relative ? y : 0;
    const previousCubic = cubicControl;
    const previousQuad = quadControl;
    let nextCubic: PathPoint | null = null;
    let nextQuad: PathPoint | null = null;
    switch (upper) {
      case "M": {
        const nx = ox + args[0];
        const ny = oy + args[1];
        current = { x: nx, y: ny, curves: [], closed: false };
        out.push(current);
        x = nx;
        y = ny;
        command = relative ? "l" : "L";
        break;
      }
      case "L":
        lineTo(ox + args[0], oy + args[1]);
        break;
      case "H":
        lineTo(relative ? x + args[0] : args[0], y);
        break;
      case "V":
        lineTo(x, relative ? y + args[0] : args[0]);
        break;
      case "C": {
        const c2x = ox + args[2];
        const c2y = oy + args[3];
        pushCurve([ox + args[0], oy + args[1], c2x, c2y, ox + args[4], oy + args[5]]);
        nextCubic = { x: c2x, y: c2y };
        break;
      }
      case "S": {
        const c1x = previousCubic === null ? x : 2 * x - previousCubic.x;
        const c1y = previousCubic === null ? y : 2 * y - previousCubic.y;
        const c2x = ox + args[0];
        const c2y = oy + args[1];
        pushCurve([c1x, c1y, c2x, c2y, ox + args[2], oy + args[3]]);
        nextCubic = { x: c2x, y: c2y };
        break;
      }
      case "Q": {
        const qx = ox + args[0];
        const qy = oy + args[1];
        quadTo(qx, qy, ox + args[2], oy + args[3]);
        nextQuad = { x: qx, y: qy };
        break;
      }
      case "T": {
        const qx = previousQuad === null ? x : 2 * x - previousQuad.x;
        const qy = previousQuad === null ? y : 2 * y - previousQuad.y;
        quadTo(qx, qy, ox + args[0], oy + args[1]);
        nextQuad = { x: qx, y: qy };
        break;
      }
      case "A": {
        const ex = ox + args[5];
        const ey = oy + args[6];
        const piece = arcCurves(x, y, args[0], args[1], args[2], args[3], args[4], ex, ey);
        if (piece.length > 0) {
          drawing().curves.push(...piece);
          x = ex;
          y = ey;
        }
        break;
      }
      case "Z":
        closeSubpath();
        break;
    }
    cubicControl = nextCubic;
    quadControl = nextQuad;
  }
  return out.filter((sub) => sub.curves.length > 0);
}

function cubicPoint(p: readonly number[], t: number): PathPoint {
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return {
    x: a * p[0] + b * p[2] + c * p[4] + d * p[6],
    y: a * p[1] + b * p[3] + c * p[5] + d * p[7],
  };
}

function cubicDerivative(p: readonly number[], t: number): PathPoint {
  const u = 1 - t;
  const ax = p[2] - p[0];
  const ay = p[3] - p[1];
  const bx = p[4] - p[2];
  const by = p[5] - p[3];
  const cx = p[6] - p[4];
  const cy = p[7] - p[5];
  return {
    x: 3 * (u * u * ax + 2 * u * t * bx + t * t * cx),
    y: 3 * (u * u * ay + 2 * u * t * by + t * t * cy),
  };
}

function splitCubic(p: readonly number[], t: number): { left: number[]; right: number[] } {
  const mix = (a: number, b: number) => a + (b - a) * t;
  const x01 = mix(p[0], p[2]);
  const y01 = mix(p[1], p[3]);
  const x12 = mix(p[2], p[4]);
  const y12 = mix(p[3], p[5]);
  const x23 = mix(p[4], p[6]);
  const y23 = mix(p[5], p[7]);
  const x012 = mix(x01, x12);
  const y012 = mix(y01, y12);
  const x123 = mix(x12, x23);
  const y123 = mix(y12, y23);
  const mx = mix(x012, x123);
  const my = mix(y012, y123);
  return {
    left: [p[0], p[1], x01, y01, x012, y012, mx, my],
    right: [mx, my, x123, y123, x23, y23, p[6], p[7]],
  };
}

function curveRange(p: readonly number[], t0: number, t1: number): number[] {
  const upToEnd = t1 >= 1 ? p : splitCubic(p, t1).left;
  if (t0 <= 0) return [...upToEnd];
  return splitCubic(upToEnd, t0 / t1).right;
}

function measureData(data: PathData): Measure {
  const spans: Span[] = [];
  let total = 0;
  data.forEach((sub, index) => {
    const first = spans.length;
    const subStart = total;
    let px = sub.x;
    let py = sub.y;
    for (const curve of sub.curves) {
      const points = [px, py, curve[0], curve[1], curve[2], curve[3], curve[4], curve[5]];
      const table = [0];
      let length = 0;
      let lx = px;
      let ly = py;
      for (let i = 1; i <= SAMPLES; i++) {
        const point = cubicPoint(points, i / SAMPLES);
        length += Math.hypot(point.x - lx, point.y - ly);
        table.push(length);
        lx = point.x;
        ly = point.y;
      }
      spans.push({ points, start: total, length, table, subStart, subEnd: 0, sub: index, closed: sub.closed });
      total += length;
      px = curve[4];
      py = curve[5];
    }
    for (let k = first; k < spans.length; k++) spans[k].subEnd = total;
  });
  return { total, spans };
}

function measured(path: PathInput): Measure {
  const data = resolve(path);
  const hit = measureCache.get(data);
  if (hit !== undefined) return hit;
  const measure = measureData(data);
  measureCache.set(data, measure);
  return measure;
}

function parameterAt(span: Span, local: number): number {
  if (span.length === 0) return 0;
  const table = span.table;
  let low = 0;
  let high = SAMPLES;
  while (high - low > 1) {
    const mid = (low + high) >> 1;
    if (table[mid] <= local) low = mid;
    else high = mid;
  }
  const step = table[high] - table[low];
  const fraction = step > 0 ? (local - table[low]) / step : 0;
  return (low + fraction) / SAMPLES;
}

function locate(measure: Measure, distance: number): { span: Span; t: number } {
  const spans = measure.spans;
  let low = 0;
  let high = spans.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    if (spans[mid].start < distance) low = mid;
    else high = mid - 1;
  }
  const span = spans[low];
  const local = Math.min(Math.max(distance - span.start, 0), span.length);
  return { span, t: parameterAt(span, local) };
}

function distanceWithin(name: string, distance: number, total: number): number {
  if (!Number.isFinite(distance)) throw new Error(`${name}: distance must be a finite number, got ${distance}`);
  return Math.min(Math.max(distance, 0), total);
}

function measuredSegments(path: PathInput, name: string): Measure {
  const measure = measured(path);
  if (measure.spans.length === 0) throw new Error(`${name}: the path has no segments`);
  return measure;
}

export function pathLength(path: PathInput): number {
  return measured(path).total;
}

export function pointAtLength(path: PathInput, distance: number): PathPoint {
  const measure = measuredSegments(path, "pointAtLength");
  const { span, t } = locate(measure, distanceWithin("pointAtLength", distance, measure.total));
  return cubicPoint(span.points, t);
}

export function tangentAtLength(path: PathInput, distance: number): PathTangent {
  const measure = measuredSegments(path, "tangentAtLength");
  const { span, t } = locate(measure, distanceWithin("tangentAtLength", distance, measure.total));
  const epsilon = 1e-9 * Math.max(1, ...span.points.map(Math.abs));
  let delta = cubicDerivative(span.points, t);
  let size = Math.hypot(delta.x, delta.y);
  if (size <= epsilon) {
    const step = 1e-6;
    const before = cubicPoint(span.points, Math.max(0, t - step));
    const after = cubicPoint(span.points, Math.min(1, t + step));
    delta = { x: after.x - before.x, y: after.y - before.y };
    size = Math.hypot(delta.x, delta.y);
  }
  if (size <= epsilon) return { dx: 1, dy: 0, angle: 0 };
  return {
    dx: delta.x / size,
    dy: delta.y / size,
    angle: (Math.atan2(delta.y, delta.x) * 180) / Math.PI,
  };
}

export function subpath(path: PathInput, from: number, to: number): PathData {
  if (!Number.isFinite(from) || !Number.isFinite(to)) {
    throw new Error(`subpath: from and to must be finite numbers, got ${from} and ${to}`);
  }
  if (from > to) throw new Error(`subpath: from (${from}) must not be after to (${to})`);
  const measure = measured(path);
  const a = distanceWithin("subpath", from, measure.total);
  const b = distanceWithin("subpath", to, measure.total);
  const out: MutableSubpath[] = [];
  let current: MutableSubpath | null = null;
  let sub = -1;
  for (const span of measure.spans) {
    const end = span.start + span.length;
    const lo = Math.max(a, span.start);
    const hi = Math.min(b, end);
    if (hi <= lo || span.length === 0) continue;
    const piece = curveRange(span.points, parameterAt(span, lo - span.start), parameterAt(span, hi - span.start));
    if (current === null || span.sub !== sub) {
      current = { x: piece[0], y: piece[1], curves: [], closed: false };
      out.push(current);
      sub = span.sub;
    }
    current.curves.push([piece[2], piece[3], piece[4], piece[5], piece[6], piece[7]]);
    current.closed = span.closed && a <= span.subStart && b >= span.subEnd;
  }
  return out;
}

function cubicExtremes(p: readonly number[]): PathPoint[] {
  const found: PathPoint[] = [];
  for (const offset of [0, 1]) {
    const v0 = p[offset];
    const v1 = p[offset + 2];
    const v2 = p[offset + 4];
    const v3 = p[offset + 6];
    const first = v1 - v0;
    const second = v2 - v1;
    const third = v3 - v2;
    const qa = first - 2 * second + third;
    const qb = 2 * (second - first);
    const qc = first;
    const roots: number[] = [];
    if (Math.abs(qa) < 1e-12) {
      if (Math.abs(qb) > 1e-12) roots.push(-qc / qb);
    } else {
      const disc = qb * qb - 4 * qa * qc;
      if (disc >= 0) {
        const root = Math.sqrt(disc);
        roots.push((-qb + root) / (2 * qa), (-qb - root) / (2 * qa));
      }
    }
    for (const t of roots) {
      if (t > 0 && t < 1) found.push(cubicPoint(p, t));
    }
  }
  return found;
}

export function pathBounds(path: PathInput): PathBounds {
  const data = resolve(path);
  const hit = boundsCache.get(data);
  if (hit !== undefined) return hit;
  const bounds = boundsOf(data);
  boundsCache.set(data, bounds);
  return bounds;
}

function boundsOf(data: PathData): PathBounds {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  const include = (x: number, y: number) => {
    minX = Math.min(minX, x);
    minY = Math.min(minY, y);
    maxX = Math.max(maxX, x);
    maxY = Math.max(maxY, y);
  };
  for (const sub of data) {
    include(sub.x, sub.y);
    let px = sub.x;
    let py = sub.y;
    for (const curve of sub.curves) {
      const points = [px, py, curve[0], curve[1], curve[2], curve[3], curve[4], curve[5]];
      for (const point of cubicExtremes(points)) include(point.x, point.y);
      include(curve[4], curve[5]);
      px = curve[4];
      py = curve[5];
    }
  }
  if (minX > maxX) return { x: 0, y: 0, width: 0, height: 0 };
  return { x: minX, y: minY, width: maxX - minX, height: maxY - minY };
}

export function reversePath(path: PathInput): PathData {
  return resolve(path).map((sub) => {
    const starts: PathPoint[] = [];
    let px = sub.x;
    let py = sub.y;
    for (const curve of sub.curves) {
      starts.push({ x: px, y: py });
      px = curve[4];
      py = curve[5];
    }
    const curves: PathCurve[] = [];
    for (let i = sub.curves.length - 1; i >= 0; i--) {
      const curve = sub.curves[i];
      curves.push([curve[2], curve[3], curve[0], curve[1], starts[i].x, starts[i].y]);
    }
    return { x: px, y: py, curves, closed: sub.closed };
  });
}

export function transformPath(path: PathInput, matrix: AffineMatrix): PathData {
  if (matrix.length !== 6 || !matrix.every((value) => Number.isFinite(value))) {
    throw new Error(`transformPath: matrix must be six finite numbers, got [${matrix.join(", ")}]`);
  }
  const [a, b, c, d, e, f] = matrix;
  const map = (x: number, y: number): [number, number] => [a * x + c * y + e, b * x + d * y + f];
  return resolve(path).map((sub) => {
    const [x, y] = map(sub.x, sub.y);
    const curves = sub.curves.map((curve): PathCurve => {
      const [c1x, c1y] = map(curve[0], curve[1]);
      const [c2x, c2y] = map(curve[2], curve[3]);
      const [ex, ey] = map(curve[4], curve[5]);
      return [c1x, c1y, c2x, c2y, ex, ey];
    });
    return { x, y, curves, closed: sub.closed };
  });
}

export function catmullRom(points: readonly PathPoint[], options: CatmullRomOptions = {}): PathData {
  const closed = options.closed ?? false;
  const tension = options.tension ?? DEFAULT_TENSION;
  if (!Number.isFinite(tension) || tension < 0 || tension > 1) {
    throw new Error(`catmullRom: tension must be between 0 and 1, got ${tension}`);
  }
  for (const point of points) {
    if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) {
      throw new Error(`catmullRom: points must be finite, got (${point.x}, ${point.y})`);
    }
  }
  const distinct = distinctPoints(points, closed);
  if (distinct.length < (closed ? 3 : 2)) {
    throw new Error(`catmullRom: needs ${closed ? 3 : 2} or more distinct points, got ${distinct.length}`);
  }
  return [catmullSubpath(distinct, closed, tension)];
}

function samePoint(a: PathPoint | undefined, b: PathPoint | undefined): boolean {
  return a !== undefined && b !== undefined && a.x === b.x && a.y === b.y;
}

function distinctPoints(points: readonly PathPoint[], closed: boolean): PathPoint[] {
  const kept: PathPoint[] = [];
  for (const point of points) {
    if (!samePoint(kept[kept.length - 1], point)) kept.push(point);
  }
  if (closed && kept.length > 1 && samePoint(kept[0], kept[kept.length - 1])) kept.pop();
  return kept;
}

function catmullSubpath(points: readonly PathPoint[], closed: boolean, tension: number): PathSubpath {
  const n = points.length;
  const at = (i: number): PathPoint => (closed ? points[(((i % n) + n) % n)] : points[Math.min(Math.max(i, 0), n - 1)]);
  const k = tension / 3;
  const curves: PathCurve[] = [];
  const segments = closed ? n : n - 1;
  for (let i = 0; i < segments; i++) {
    const p0 = at(i - 1);
    const p1 = at(i);
    const p2 = at(i + 1);
    const p3 = at(i + 2);
    curves.push([
      p1.x + (p2.x - p0.x) * k,
      p1.y + (p2.y - p0.y) * k,
      p2.x - (p3.x - p1.x) * k,
      p2.y - (p3.y - p1.y) * k,
      p2.x,
      p2.y,
    ]);
  }
  return { x: points[0].x, y: points[0].y, curves, closed };
}

function sampleSubpath(sub: PathSubpath, count: number): PathPoint[] {
  const measure = measureData([sub]);
  const denominator = sub.closed ? count : count - 1;
  const points: PathPoint[] = [];
  for (let i = 0; i < count; i++) {
    if (measure.spans.length === 0 || measure.total === 0) {
      points.push({ x: sub.x, y: sub.y });
      continue;
    }
    const { span, t } = locate(measure, (i / denominator) * measure.total);
    points.push(cubicPoint(span.points, t));
  }
  return points;
}

function contoursOf(data: PathData): Contour[] {
  return data.map((sub) => {
    const samples = sampleSubpath(sub, SAMPLES);
    let twice = 0;
    if (sub.closed) {
      samples.forEach((point, i) => {
        const next = samples[(i + 1) % samples.length];
        twice += point.x * next.y - next.x * point.y;
      });
    }
    return { sub, samples, area: Math.abs(twice) / 2 };
  });
}

function centroidOf(samples: readonly PathPoint[]): PathPoint {
  let x = 0;
  let y = 0;
  for (const point of samples) {
    x += point.x;
    y += point.y;
  }
  return { x: x / samples.length, y: y / samples.length };
}

function alignClosed(from: readonly PathPoint[], to: readonly PathPoint[]): PathPoint[] {
  const n = from.length;
  const reversed = [...to].reverse();
  let best: PathPoint[] = [...to];
  let bestCost = Infinity;
  for (const candidate of [to, reversed]) {
    for (let shift = 0; shift < n; shift++) {
      let cost = 0;
      for (let i = 0; i < n; i++) {
        const q = candidate[(i + shift) % n];
        cost += (from[i].x - q.x) ** 2 + (from[i].y - q.y) ** 2;
      }
      if (cost < bestCost) {
        bestCost = cost;
        best = Array.from({ length: n }, (_, i) => candidate[(i + shift) % n]);
      }
    }
  }
  return best;
}

function rotatedClosed(sub: PathSubpath, shift: number): PathSubpath {
  const n = sub.curves.length;
  const before = sub.curves[(shift + n - 1) % n];
  return { x: before[4], y: before[5], curves: Array.from({ length: n }, (_, i) => sub.curves[(i + shift) % n]), closed: true };
}

function alignedCurves(from: PathSubpath, to: PathSubpath): PathSubpath {
  const n = from.curves.length;
  if (!from.closed || n === 0) return to;
  let best = to;
  let bestCost = Infinity;
  for (const candidate of [to, reversePath([to])[0]]) {
    for (let shift = 0; shift < n; shift++) {
      let cost = 0;
      for (let i = 0; i < n; i++) {
        const a = from.curves[i];
        const b = candidate.curves[(i + shift) % n];
        cost += (a[4] - b[4]) ** 2 + (a[5] - b[5]) ** 2;
      }
      if (cost < bestCost) {
        bestCost = cost;
        best = rotatedClosed(candidate, shift);
      }
    }
  }
  return best;
}

function pairOf(x: Contour, y: Contour): Pair {
  if (x.sub.closed === y.sub.closed && x.sub.curves.length === y.sub.curves.length) {
    return { kind: "curves", from: x.sub, to: alignedCurves(x.sub, y.sub) };
  }
  const closed = x.sub.closed && y.sub.closed;
  return { kind: "samples", from: x.samples, to: closed ? alignClosed(x.samples, y.samples) : y.samples, closed };
}

function pairContours(a: PathData, b: PathData): Pair[] {
  const ca = contoursOf(a);
  const cb = contoursOf(b);
  const byArea = (list: Contour[]) => list.map((_, index) => index).sort((i, j) => list[j].area - list[i].area || i - j);
  const oa = byArea(ca);
  const ob = byArea(cb);
  const pairs: Pair[] = [];
  for (let k = 0; k < Math.max(ca.length, cb.length); k++) {
    const x = k < ca.length ? ca[oa[k]] : null;
    const y = k < cb.length ? cb[ob[k]] : null;
    if (x !== null && y !== null) {
      pairs.push(pairOf(x, y));
    } else if (x !== null) {
      const point = centroidOf(x.samples);
      pairs.push({ kind: "samples", from: x.samples, to: x.samples.map(() => point), closed: x.sub.closed });
    } else if (y !== null) {
      const point = centroidOf(y.samples);
      pairs.push({ kind: "samples", from: y.samples.map(() => point), to: y.samples, closed: y.sub.closed });
    }
  }
  return pairs;
}

function blendCurves(from: PathSubpath, to: PathSubpath, progress: number): PathSubpath {
  const mix = (a: number, b: number): number => a + (b - a) * progress;
  return {
    x: mix(from.x, to.x),
    y: mix(from.y, to.y),
    curves: from.curves.map((curve, i): PathCurve => {
      const other = to.curves[i];
      return [
        mix(curve[0], other[0]),
        mix(curve[1], other[1]),
        mix(curve[2], other[2]),
        mix(curve[3], other[3]),
        mix(curve[4], other[4]),
        mix(curve[5], other[5]),
      ];
    }),
    closed: from.closed,
  };
}

function blendSamples(from: readonly PathPoint[], to: readonly PathPoint[], closed: boolean, progress: number): PathSubpath {
  const points = from.map((p, i) => ({ x: p.x + (to[i].x - p.x) * progress, y: p.y + (to[i].y - p.y) * progress }));
  const segments = closed ? points.length : points.length - 1;
  const curves = Array.from({ length: segments }, (_, i): PathCurve => {
    const next = points[(i + 1) % points.length];
    return lineCurve(points[i].x, points[i].y, next.x, next.y);
  });
  return { x: points[0].x, y: points[0].y, curves, closed };
}

export function morphPath(from: PathInput, to: PathInput): (progress: number) => PathData {
  const start = resolve(from);
  const end = resolve(to);
  const pairs = pairContours(start, end);
  return (progress: number): PathData => {
    if (!Number.isFinite(progress)) throw new Error(`morphPath: progress must be a finite number, got ${progress}`);
    if (progress <= 0) return start;
    if (progress >= 1) return end;
    return pairs.map((pair) =>
      pair.kind === "curves"
        ? blendCurves(pair.from, pair.to, progress)
        : blendSamples(pair.from, pair.to, pair.closed, progress),
    );
  };
}

export function svgPaths(source: string): SvgPaths {
  const scan = scanSvg(source);
  if ("unsupported" in scan) throw new Error(scan.unsupported);
  return scan.paths;
}

export function scanSvg(source: string): SvgScan {
  if (typeof source !== "string") throw new Error(`svgPaths: source must be an SVG string, got ${String(source)}`);
  const hit = scanCache.get(source);
  if (hit !== undefined) return hit;
  let scan: SvgScan;
  try {
    scan = { paths: readSvg(source) };
  } catch (error) {
    if (!(error instanceof SvgUnsupported)) throw error;
    scan = { unsupported: error.message };
  }
  return remember(scanCache, source, scan);
}

function readSvg(source: string): SvgPaths {
  const root = readXml(source);
  if (root.name !== "svg") throw new SvgUnsupported(`svgPaths: the root element <${root.name}> is not supported; use <svg>`);
  if (root.attributes.has("transform")) throw new SvgUnsupported("svgPaths: transform on the root <svg> is not supported");
  const shapes: SvgShape[] = [];
  const rootStyle = styleOf(root, ROOT_STYLE);
  for (const child of root.children) visit(child, rootStyle, shapes);
  return { viewBox: viewBoxOf(root), shapes };
}

function viewBoxOf(root: XmlNode): SvgViewBox {
  const raw = root.attributes.get("viewBox");
  if (raw !== undefined) {
    const values = numbersOf(raw, "viewBox");
    if (values.length !== 4 || !(values[2] > 0) || !(values[3] > 0)) {
      throw new Error(`svgPaths: viewBox "${raw}" needs four numbers with a positive width and height`);
    }
    return { x: values[0], y: values[1], width: values[2], height: values[3] };
  }
  const width = lengthOf(root, "width");
  const height = lengthOf(root, "height");
  if (width === undefined || height === undefined) {
    throw new SvgUnsupported("svgPaths: an <svg> without a viewBox needs both width and height");
  }
  return { x: 0, y: 0, width, height };
}

function visit(node: XmlNode, parent: SvgStyle, shapes: SvgShape[]): void {
  if (INERT_ELEMENTS.has(node.name)) return;
  const style = styleOf(node, parent);
  if (node.name === "g") {
    for (const child of node.children) visit(child, style, shapes);
    return;
  }
  const data = geometryOf(node);
  if (data === null) return;
  const scale = Math.sqrt(Math.abs(determinant(style.matrix)));
  shapes.push({
    data: transformPath(data, style.matrix),
    fill: style.fill,
    stroke: style.stroke,
    strokeWidth: style.strokeWidth * scale,
    cap: style.cap,
    join: style.join,
  });
}

function styleOf(node: XmlNode, parent: SvgStyle): SvgStyle {
  const declared = declarationsOf(node);
  if (declared.has("transform")) throw new SvgUnsupported(`svgPaths: a transform in style on <${node.name}> is not supported`);
  for (const name of UNSUPPORTED_PROPERTIES) {
    if (declared.has(name) || node.attributes.has(name)) {
      throw new SvgUnsupported(`svgPaths: \`${name}\` on <${node.name}> is not supported`);
    }
  }
  const read = (name: string): string | undefined => declared.get(name) ?? node.attributes.get(name);
  const colorValue = read("color")?.trim();
  const color = colorValue === undefined || colorValue === "inherit" || colorValue === "currentColor" ? parent.color : colorValue;
  const strokeWidthValue = read("stroke-width");
  return {
    fill: paintOf(read("fill"), parent.fill, color),
    stroke: paintOf(read("stroke"), parent.stroke, color),
    strokeWidth: strokeWidthValue === undefined ? parent.strokeWidth : numberIn(strokeWidthValue, "stroke-width", node),
    cap: keywordOf("stroke-linecap", read("stroke-linecap"), LINE_CAPS, parent.cap, node),
    join: keywordOf("stroke-linejoin", read("stroke-linejoin"), LINE_JOINS, parent.join, node),
    color,
    matrix: multiply(parent.matrix, matrixOf(node.attributes.get("transform"))),
  };
}

function keywordOf<T extends string>(
  name: string,
  raw: string | undefined,
  allowed: readonly T[],
  inherited: T,
  node: XmlNode,
): T {
  if (raw === undefined || raw.trim() === "inherit") return inherited;
  const value = raw.trim();
  const match = allowed.find((option) => option === value);
  if (match === undefined) throw new Error(`svgPaths: ${name} on <${node.name}> must be one of ${allowed.join(", ")}, got ${value}`);
  return match;
}

function paintOf(value: string | undefined, inherited: string, color: string): string {
  if (value === undefined) return inherited;
  const trimmed = value.trim();
  if (trimmed === "currentColor") return color;
  if (trimmed === "inherit") return inherited;
  if (trimmed.startsWith("url(")) throw new SvgUnsupported(`svgPaths: paint server ${trimmed} is not supported`);
  return trimmed;
}

function declarationsOf(node: XmlNode): Map<string, string> {
  const declarations = new Map<string, string>();
  for (const part of (node.attributes.get("style") ?? "").split(";")) {
    if (part.trim() === "") continue;
    const colon = part.indexOf(":");
    if (colon < 0) throw new Error(`svgPaths: style declaration "${part.trim()}" on <${node.name}> has no colon`);
    declarations.set(part.slice(0, colon).trim(), part.slice(colon + 1).trim());
  }
  return declarations;
}

function geometryOf(node: XmlNode): PathData | null {
  switch (node.name) {
    case "path": {
      const d = node.attributes.get("d");
      if (d === undefined) return null;
      const data = parsePath(d);
      return data.length === 0 ? null : data;
    }
    case "rect": {
      const x = numberIn(node.attributes.get("x") ?? "0", "x", node);
      const y = numberIn(node.attributes.get("y") ?? "0", "y", node);
      const width = numberIn(node.attributes.get("width") ?? "0", "width", node);
      const height = numberIn(node.attributes.get("height") ?? "0", "height", node);
      if (width <= 0 || height <= 0) return null;
      const rxValue = lengthOf(node, "rx");
      const ryValue = lengthOf(node, "ry");
      const rx = Math.min(Math.max(rxValue ?? ryValue ?? 0, 0), width / 2);
      const ry = Math.min(Math.max(ryValue ?? rxValue ?? 0, 0), height / 2);
      return parsePath(roundedRectPath(x, y, width, height, rx, ry));
    }
    case "circle": {
      const r = numberIn(node.attributes.get("r") ?? "0", "r", node);
      if (r <= 0) return null;
      return parsePath(ellipsePath(numberIn(node.attributes.get("cx") ?? "0", "cx", node), numberIn(node.attributes.get("cy") ?? "0", "cy", node), r, r));
    }
    case "ellipse": {
      const rxValue = lengthOf(node, "rx");
      const ryValue = lengthOf(node, "ry");
      const rx = rxValue ?? ryValue ?? 0;
      const ry = ryValue ?? rxValue ?? 0;
      if (rx <= 0 || ry <= 0) return null;
      return parsePath(ellipsePath(numberIn(node.attributes.get("cx") ?? "0", "cx", node), numberIn(node.attributes.get("cy") ?? "0", "cy", node), rx, ry));
    }
    case "line": {
      const x1 = numberIn(node.attributes.get("x1") ?? "0", "x1", node);
      const y1 = numberIn(node.attributes.get("y1") ?? "0", "y1", node);
      const x2 = numberIn(node.attributes.get("x2") ?? "0", "x2", node);
      const y2 = numberIn(node.attributes.get("y2") ?? "0", "y2", node);
      return parsePath(`M ${x1} ${y1} L ${x2} ${y2}`);
    }
    case "polyline":
    case "polygon": {
      const values = numbersOf(node.attributes.get("points") ?? "", "points");
      if (values.length % 2 !== 0) throw new Error(`svgPaths: points on <${node.name}> needs x and y pairs, got ${values.length} numbers`);
      if (values.length < 4) return null;
      const pairs: string[] = [];
      for (let i = 0; i < values.length; i += 2) pairs.push(`${values[i]} ${values[i + 1]}`);
      const closing = node.name === "polygon" ? " Z" : "";
      return parsePath(`M ${pairs.join(" L ")}${closing}`);
    }
    default:
      throw new SvgUnsupported(`svgPaths: <${node.name}> is not supported`);
  }
}

function roundedRectPath(x: number, y: number, w: number, h: number, rx: number, ry: number): string {
  return `M ${x + rx} ${y} H ${x + w - rx} A ${rx} ${ry} 0 0 1 ${x + w} ${y + ry} V ${y + h - ry} A ${rx} ${ry} 0 0 1 ${x + w - rx} ${y + h} H ${x + rx} A ${rx} ${ry} 0 0 1 ${x} ${y + h - ry} V ${y + ry} A ${rx} ${ry} 0 0 1 ${x + rx} ${y} Z`;
}

function ellipsePath(cx: number, cy: number, rx: number, ry: number): string {
  return `M ${cx + rx} ${cy} A ${rx} ${ry} 0 1 0 ${cx - rx} ${cy} A ${rx} ${ry} 0 1 0 ${cx + rx} ${cy} Z`;
}

function lengthOf(node: XmlNode, name: string): number | undefined {
  const raw = node.attributes.get(name);
  return raw === undefined ? undefined : numberIn(raw, name, node);
}

function numberIn(raw: string, name: string, node: XmlNode): number {
  const match = LENGTH.exec(raw);
  if (match === null) throw new SvgUnsupported(`svgPaths: ${name}="${raw}" on <${node.name}> is not a plain number`);
  return Number(match[1]);
}

function numbersOf(raw: string, name: string): number[] {
  const tokens = raw.trim() === "" ? [] : raw.trim().split(/[\s,]+/);
  return tokens.map((token) => {
    const value = Number(token);
    if (!Number.isFinite(value)) throw new Error(`svgPaths: ${name} "${raw}" has the non-number ${token}`);
    return value;
  });
}

function matrixOf(raw: string | undefined): AffineMatrix {
  if (raw === undefined) return IDENTITY;
  const items = [...raw.matchAll(TRANSFORM_ITEM)];
  const stripped = (text: string) => text.replace(/[\s,]/g, "");
  if (stripped(items.map((item) => item[0]).join("")) !== stripped(raw)) {
    throw new SvgUnsupported(`svgPaths: transform="${raw}" is not a list of supported transforms`);
  }
  return items.reduce<AffineMatrix>((matrix, item) => multiply(matrix, operationOf(item[1], numbersOf(item[2], item[1]))), IDENTITY);
}

function operationOf(name: string, args: readonly number[]): AffineMatrix {
  const arity = (low: number, high: number) => {
    if (args.length < low || args.length > high) {
      throw new Error(`svgPaths: ${name}() takes ${low === high ? low : `${low} to ${high}`} numbers, got ${args.length}`);
    }
  };
  switch (name) {
    case "matrix":
      arity(6, 6);
      return [args[0], args[1], args[2], args[3], args[4], args[5]];
    case "translate":
      arity(1, 2);
      return [1, 0, 0, 1, args[0], args[1] ?? 0];
    case "scale":
      arity(1, 2);
      return [args[0], 0, 0, args[1] ?? args[0], 0, 0];
    case "rotate": {
      arity(1, 3);
      const radians = (args[0] * Math.PI) / 180;
      const cx = args[1] ?? 0;
      const cy = args[2] ?? 0;
      const turn: AffineMatrix = [Math.cos(radians), Math.sin(radians), -Math.sin(radians), Math.cos(radians), 0, 0];
      return multiply(multiply([1, 0, 0, 1, cx, cy], turn), [1, 0, 0, 1, -cx, -cy]);
    }
    case "skewX":
      arity(1, 1);
      return [1, 0, Math.tan((args[0] * Math.PI) / 180), 1, 0, 0];
    case "skewY":
      arity(1, 1);
      return [1, Math.tan((args[0] * Math.PI) / 180), 0, 1, 0, 0];
    default:
      throw new SvgUnsupported(`svgPaths: transform ${name}() is not supported`);
  }
}

function multiply(first: AffineMatrix, second: AffineMatrix): AffineMatrix {
  const [a1, b1, c1, d1, e1, f1] = first;
  const [a2, b2, c2, d2, e2, f2] = second;
  return [
    a1 * a2 + c1 * b2,
    b1 * a2 + d1 * b2,
    a1 * c2 + c1 * d2,
    b1 * c2 + d1 * d2,
    a1 * e2 + c1 * f2 + e1,
    b1 * e2 + d1 * f2 + f1,
  ];
}

function determinant(matrix: AffineMatrix): number {
  return matrix[0] * matrix[3] - matrix[1] * matrix[2];
}

function decodeEntities(text: string): string {
  return text.replace(ENTITY, (_, name: string | undefined, decimal: string | undefined, hex: string | undefined) => {
    if (name !== undefined) return ENTITIES[name] ?? "";
    const code = decimal !== undefined ? Number.parseInt(decimal, 10) : Number.parseInt(hex ?? "", 16);
    if (code > 0x10ffff) throw new Error(`svgPaths: character reference ${code} is above U+10FFFF`);
    return String.fromCodePoint(code);
  });
}

function readXml(source: string): XmlNode {
  const stack: XmlNode[] = [];
  let root: XmlNode | null = null;
  let at = 0;
  const malformed = (): never => {
    throw new Error(`svgPaths: malformed SVG at offset ${at}`);
  };
  const skipTo = (terminator: string, from: number): number => {
    const end = source.indexOf(terminator, from);
    if (end < 0) malformed();
    return end + terminator.length;
  };
  while (at < source.length) {
    const open = source.indexOf("<", at);
    if (open < 0) break;
    at = open;
    if (source.startsWith("<!--", at)) {
      at = skipTo("-->", at);
    } else if (source.startsWith("<?", at)) {
      at = skipTo("?>", at);
    } else if (source.startsWith("<!", at)) {
      at = skipTo(">", at);
    } else if (source.startsWith("</", at)) {
      const end = source.indexOf(">", at);
      if (end < 0) malformed();
      const name = source.slice(at + 2, end).trim();
      const top = stack.pop();
      if (top === undefined || top.name !== name) malformed();
      at = end + 1;
    } else {
      TAG.lastIndex = at;
      const match = TAG.exec(source);
      if (match === null) malformed();
      if (stack.length === 0 && root !== null) malformed();
      const attributes = new Map<string, string>();
      for (const attribute of (match[2] ?? "").matchAll(ATTRIBUTE)) {
        attributes.set(attribute[1], decodeEntities(attribute[2] ?? attribute[3] ?? ""));
      }
      const node: XmlNode = { name: match[1], attributes, children: [] };
      if (stack.length > 0) stack[stack.length - 1].children.push(node);
      else root = node;
      if (match[3] !== "/") stack.push(node);
      at = TAG.lastIndex;
    }
  }
  if (stack.length > 0 || root === null) malformed();
  return root;
}

export function cutPath(path: PathInput, length: number): PathData {
  if (!Number.isFinite(length)) throw new Error(`cutPath: length must be a finite number, got ${length}`);
  const total = pathLength(path);
  return subpath(path, 0, Math.min(total, Math.max(0, length)));
}

export function evolvePath(progress: number, path: PathInput): PathData {
  if (!Number.isFinite(progress)) throw new Error(`evolvePath: progress must be a finite number, got ${progress}`);
  return cutPath(path, pathLength(path) * Math.min(1, Math.max(0, progress)));
}

export function getSubpaths(path: PathInput): PathData[] {
  return resolve(path).map((sub) => [sub]);
}

export function centerPath(path: PathInput, width: number, height: number): PathData {
  if (!Number.isFinite(width) || !Number.isFinite(height)) {
    throw new Error(`centerPath: width and height must be finite numbers, got ${width} and ${height}`);
  }
  const bounds = pathBounds(path);
  const dx = (width - bounds.width) / 2 - bounds.x;
  const dy = (height - bounds.height) / 2 - bounds.y;
  return transformPath(path, [1, 0, 0, 1, dx, dy]);
}

export type WarpPoint = (point: PathPoint) => PathPoint;

export type WarpOptions = { readonly step?: number };

const WARP_PIECE_LIMIT = 256;

function polygonLength(p: readonly number[]): number {
  let length = 0;
  for (let i = 0; i < 6; i += 2) length += Math.hypot(p[i + 2] - p[i], p[i + 3] - p[i + 1]);
  return length;
}

export function warpPath(path: PathInput, warp: WarpPoint, options: WarpOptions = {}): PathData {
  const step = options.step ?? 4;
  if (!Number.isFinite(step) || step <= 0) throw new Error(`warpPath: step must be a positive number, got ${step}`);
  const moved = (x: number, y: number): PathPoint => {
    const point = warp({ x, y });
    if (!Number.isFinite(point.x) || !Number.isFinite(point.y)) {
      throw new Error(`warpPath: the warp of (${x}, ${y}) is (${point.x}, ${point.y}), not a finite point`);
    }
    return point;
  };
  return resolve(path).map((sub): PathSubpath => {
    const start = moved(sub.x, sub.y);
    const curves: PathCurve[] = [];
    let x = sub.x;
    let y = sub.y;
    for (const curve of sub.curves) {
      const p = [x, y, ...curve];
      const pieces = Math.min(WARP_PIECE_LIMIT, Math.max(1, Math.ceil(polygonLength(p) / step)));
      for (let piece = 0; piece < pieces; piece++) {
        const part = curveRange(p, piece / pieces, (piece + 1) / pieces);
        const a = moved(part[2], part[3]);
        const b = moved(part[4], part[5]);
        const c = moved(part[6], part[7]);
        curves.push([a.x, a.y, b.x, b.y, c.x, c.y]);
      }
      x = curve[4];
      y = curve[5];
    }
    return { x: start.x, y: start.y, curves, closed: sub.closed };
  });
}

const morphCache = new WeakMap<PathData, WeakMap<PathData, (progress: number) => PathData>>();

function morphBetween(from: PathData, to: PathData): (progress: number) => PathData {
  let targets = morphCache.get(from);
  if (targets === undefined) {
    targets = new WeakMap();
    morphCache.set(from, targets);
  }
  let morph = targets.get(to);
  if (morph === undefined) {
    morph = morphPath(from, to);
    targets.set(to, morph);
  }
  return morph;
}

export function interpolatePaths(input: number, inputRange: readonly number[], paths: readonly PathInput[]): PathData {
  if (!Number.isFinite(input)) throw new Error(`interpolatePaths: input must be a finite number, got ${input}`);
  if (inputRange.length < 2 || inputRange.length !== paths.length) {
    throw new Error("interpolatePaths: inputRange and paths need the same length, at least two");
  }
  if (!inputRange.every(Number.isFinite)) throw new Error("interpolatePaths: inputRange values must be finite");
  for (let i = 1; i < inputRange.length; i++) {
    if (!(inputRange[i] > inputRange[i - 1])) throw new Error("interpolatePaths: inputRange must be strictly increasing");
  }
  const resolved = paths.map(resolve);
  if (input <= inputRange[0]) return resolved[0];
  if (input >= inputRange[inputRange.length - 1]) return resolved[resolved.length - 1];
  let i = 0;
  while (input >= inputRange[i + 1]) i++;
  const progress = (input - inputRange[i]) / (inputRange[i + 1] - inputRange[i]);
  return morphBetween(resolved[i], resolved[i + 1])(progress);
}
