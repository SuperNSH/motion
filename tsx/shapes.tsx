import { Canvas, computed, Image, View, type CanvasRenderingContext2D, type JSX, type ViewStyle } from "nsh";

import { isAudioPass } from "./host";

import { random } from "./math";
import {
  catmullRom,
  morphPath,
  parsePath,
  pathBounds,
  pathLength,
  pointAtLength,
  reversePath,
  scanSvg,
  subpath,
  tangentAtLength,
  transformPath,
  type AffineMatrix,
  type PathCurve,
  type PathData,
  type PathInput,
  type PathPoint,
  type SvgViewBox,
} from "./path";

export type ShapePoint = readonly [number, number];

export type PathPaint = {
  stroke?: string;
  fill?: string;
  strokeWidth?: number;
  draw?: number | (() => number);
  dash?: number[];
  cap?: "butt" | "round" | "square";
  join?: "miter" | "round" | "bevel";
};

export type ShapePaint = PathPaint & { style?: ViewStyle };

export type PathProps = ShapePaint & {
  d: PathInput | (() => PathInput);
};

export type MotionPathProps = {
  d: PathInput;
  progress: number | (() => number);
  orient?: boolean;
  size?: number;
  children?: JSX.Element;
};

export type MorphProps = ShapePaint & {
  from: PathInput;
  to: PathInput;
  progress: number | (() => number);
};

export type SvgProps = {
  src: string | (() => string);
  draw?: number | (() => number);
  width?: number;
  height?: number;
  style?: ViewStyle;
};

export type RoughOptions = { seed?: number | string; roughness?: number };

export type RectOptions = { x: number; y: number; width: number; height: number; radius?: number };

export type CircleOptions = { cx: number; cy: number; radius: number };

export type EllipseOptions = { cx: number; cy: number; radiusX: number; radiusY: number };

export type TriangleOptions = { x: number; y: number; width: number; height: number };

export type PolygonOptions = { cx: number; cy: number; radius: number; sides: number; rotation?: number };

export type StarOptions = {
  cx: number;
  cy: number;
  outerRadius: number;
  innerRadius?: number;
  points?: number;
  rotation?: number;
};

export type PieOptions = { cx: number; cy: number; radius: number; startAngle?: number; endAngle?: number };

export type RingOptions = { cx: number; cy: number; outerRadius: number; innerRadius: number };

export type ArrowOptions = { from: ShapePoint; to: ShapePoint; headLength?: number; headAngle?: number };

export type HeartOptions = { x: number; y: number; size: number };

export type CalloutOptions = { x: number; y: number; width: number; height: number; radius?: number; tail: ShapePoint };

export type SplineOptions = { points: readonly ShapePoint[]; closed?: boolean; tension?: number };

export type LineOptions = { from: ShapePoint; to: ShapePoint };

export type GridOptions = { x: number; y: number; width: number; height: number; columns: number; rows: number };

export type BraceOptions = { x: number; y: number; width: number; height: number; side?: "left" | "right" };

export type CrossOptions = { cx: number; cy: number; size: number };

export type CheckmarkOptions = { x: number; y: number; width: number; height: number };

type Box = { readonly left: number; readonly top: number; readonly width: number; readonly height: number };

type ResolvedPaint = {
  readonly stroke: string;
  readonly fill: string;
  readonly strokeWidth: number;
  readonly cap: "butt" | "round" | "square";
  readonly join: "miter" | "round" | "bevel";
  readonly dash: number[];
};

type Fit = { readonly scale: number; readonly offsetX: number; readonly offsetY: number; readonly width: number; readonly height: number };

const DEFAULT_STROKE = "#f8fafc";
const DEFAULT_STROKE_WIDTH = 6;
const FILL_FROM = 0.75;
const MAX_STAGGER = 0.08;
const ROUGHNESS = 2;
const CAPS: readonly string[] = ["butt", "round", "square"];
const JOINS: readonly string[] = ["miter", "round", "bevel"];
const NO_BOX: Box = { left: 0, top: 0, width: 0, height: 0 };

function finiteOf(name: string, label: string, value: number): number {
  if (!Number.isFinite(value)) throw new Error(`${name}: ${label} must be a finite number, got ${value}`);
  return value;
}

function pointOf(name: string, label: string, point: ShapePoint): ShapePoint {
  finiteOf(name, label, point[0]);
  finiteOf(name, label, point[1]);
  return point;
}

function atLeast(name: string, label: string, value: number, minimum: number): number {
  finiteOf(name, label, value);
  if (value < minimum) throw new Error(`${name}: ${label} must be at least ${minimum}, got ${value}`);
  return value;
}

function positiveOf(name: string, label: string, value: number): number {
  finiteOf(name, label, value);
  if (value <= 0) throw new Error(`${name}: ${label} must be above 0, got ${value}`);
  return value;
}

function countOf(name: string, label: string, value: number, minimum: number): number {
  if (!Number.isInteger(value) || value < minimum) {
    throw new Error(`${name}: ${label} must be an integer of at least ${minimum}, got ${value}`);
  }
  return value;
}

function unitOf(name: string, label: string, value: number | (() => number) | undefined): number {
  const raw = typeof value === "function" ? value() : (value ?? 1);
  if (!Number.isFinite(raw)) throw new Error(`${name}: ${label} must be a finite number, got ${raw}`);
  return Math.min(1, Math.max(0, raw));
}

function fadeIn(progress: number, from: number): number {
  return Math.min(1, Math.max(0, (progress - from) / (1 - from)));
}

function resolvePaint(name: string, paint: PathPaint): ResolvedPaint {
  const fill = paint.fill ?? "none";
  const stroke = paint.stroke ?? (paint.fill === undefined ? DEFAULT_STROKE : "none");
  const strokeWidth = atLeast(name, "strokeWidth", paint.strokeWidth ?? DEFAULT_STROKE_WIDTH, 0);
  const cap = paint.cap ?? "round";
  const join = paint.join ?? "round";
  if (!CAPS.includes(cap)) throw new Error(`${name}: cap must be butt, round or square, got ${cap}`);
  if (!JOINS.includes(join)) throw new Error(`${name}: join must be miter, round or bevel, got ${join}`);
  const dash = paint.dash ?? [];
  for (const length of dash) atLeast(name, "dash", length, 0);
  return { stroke, fill, strokeWidth, cap, join, dash: [...dash] };
}

function emitPath(cx: CanvasRenderingContext2D, data: PathData): void {
  for (const sub of data) {
    cx.moveTo(sub.x, sub.y);
    for (const curve of sub.curves) cx.bezierCurveTo(curve[0], curve[1], curve[2], curve[3], curve[4], curve[5]);
    if (sub.closed) cx.closePath();
  }
}

function paintPath(cx: CanvasRenderingContext2D, data: PathData, paint: ResolvedPaint, progress: number, box: Box): void {
  if (progress <= 0) return;
  cx.save();
  cx.translate(-box.left, -box.top);
  const alpha = fadeIn(progress, paint.stroke === "none" ? 0 : FILL_FROM);
  if (paint.fill !== "none" && alpha > 0) {
    cx.globalAlpha = alpha;
    cx.fillStyle = paint.fill;
    cx.beginPath();
    emitPath(cx, data);
    cx.fill();
  }
  if (paint.stroke !== "none" && paint.strokeWidth > 0) {
    const drawn = progress >= 1 ? data : subpath(data, 0, progress * pathLength(data));
    cx.globalAlpha = 1;
    cx.strokeStyle = paint.stroke;
    cx.lineWidth = paint.strokeWidth;
    cx.lineCap = paint.cap;
    cx.lineJoin = paint.join;
    cx.setLineDash(paint.dash);
    cx.beginPath();
    emitPath(cx, drawn);
    cx.stroke();
  }
  cx.restore();
}

function boxOf(data: PathData, paint: ResolvedPaint): Box {
  const bounds = pathBounds(data);
  const pad = paint.stroke === "none" ? 0 : paint.strokeWidth;
  return { left: bounds.x - pad, top: bounds.y - pad, width: bounds.width + 2 * pad, height: bounds.height + 2 * pad };
}

function dataOf(input: PathInput | (() => PathInput)): PathData {
  return typeof input === "function" ? dataOfPath(input()) : dataOfPath(input);
}

function dataOfPath(input: PathInput): PathData {
  return typeof input === "string" ? parsePath(input) : input;
}

function styleOf(style: ViewStyle | undefined, box: Box): ViewStyle {
  return { ...style, position: "absolute", left: box.left, top: box.top, width: box.width, height: box.height };
}

export function Path(props: PathProps) {
  if (isAudioPass()) return null;
  const paint = (): ResolvedPaint => resolvePaint("Path", props);
  const box = () => boxOf(dataOf(props.d), paint());
  return (
    <Canvas
      style={styleOf(props.style, box())}
      draw={(cx) => {
        const data = dataOf(props.d);
        const resolved = paint();
        paintPath(cx, data, resolved, unitOf("Path", "draw", props.draw), boxOf(data, resolved));
      }}
    />
  );
}

export function MotionPath(props: MotionPathProps) {
  if (isAudioPass()) return <View>{props.children}</View>;
  const size = atLeast("MotionPath", "size", props.size ?? 0, 0);
  const placement = (): ViewStyle => {
    const data = segmentsOf("MotionPath", props.d);
    const distance = unitOf("MotionPath", "progress", props.progress) * pathLength(data);
    const point = pointAtLength(data, distance);
    const turn = props.orient === true ? tangentAtLength(data, distance).angle : 0;
    return {
      position: "absolute",
      left: point.x - size / 2,
      top: point.y - size / 2,
      width: size,
      height: size,
      alignItems: "center",
      justifyContent: "center",
      transform: `rotate(${turn}deg)`,
    };
  };
  return <View style={placement()}>{props.children}</View>;
}

function segmentsOf(name: string, input: PathInput): PathData {
  const data = dataOfPath(input);
  if (data.every((sub) => sub.curves.length === 0)) {
    throw new Error(`${name}: d has no segments, got ${typeof input === "string" ? JSON.stringify(input) : "a path without curves"}`);
  }
  return data;
}

export function Morph(props: MorphProps) {
  if (isAudioPass()) return null;
  const morph = morphPath(props.from, props.to);
  return <Path {...props} d={() => morph(unitOf("Morph", "progress", props.progress))} />;
}

function fitOf(name: string, width: number | undefined, height: number | undefined, view: SvgViewBox): Fit {
  if (width !== undefined) positiveOf(name, "width", width);
  if (height !== undefined) positiveOf(name, "height", height);
  let scale = 1;
  if (width !== undefined && height !== undefined) scale = Math.min(width / view.width, height / view.height);
  else if (width !== undefined) scale = width / view.width;
  else if (height !== undefined) scale = height / view.height;
  const drawnWidth = view.width * scale;
  const drawnHeight = view.height * scale;
  const boxWidth = width ?? drawnWidth;
  const boxHeight = height ?? drawnHeight;
  return {
    scale,
    offsetX: (boxWidth - drawnWidth) / 2,
    offsetY: (boxHeight - drawnHeight) / 2,
    width: boxWidth,
    height: boxHeight,
  };
}

function strokeProgress(progress: number, index: number, count: number): number {
  const gap = count > 1 ? Math.min(MAX_STAGGER, 0.5 / (count - 1)) : 0;
  const window = 1 - gap * (count - 1);
  return Math.min(1, Math.max(0, (progress - index * gap) / window));
}

function svgDataUri(source: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(source)}`;
}

export function Svg(props: SvgProps) {
  if (isAudioPass()) return null;
  const source = computed(() => (typeof props.src === "function" ? props.src() : props.src));
  return (
    <>
      {() => {
        const src = source();
        const scan = scanSvg(src);
        const size: ViewStyle = {
          ...(props.width === undefined ? {} : { width: props.width }),
          ...(props.height === undefined ? {} : { height: props.height }),
        };
        if ("unsupported" in scan) {
          if (props.draw !== undefined) {
            throw new Error(`Svg: draw needs SVG that can be drawn on, got an unsupported source: ${scan.unsupported}`);
          }
          return <Image src={svgDataUri(src)} style={{ ...props.style, ...size }} />;
        }
        const fit = fitOf("Svg", props.width, props.height, scan.paths.viewBox);
        const view = scan.paths.viewBox;
        const pad = scan.paths.shapes.reduce(
          (most, shape) => (shape.stroke === "none" ? most : Math.max(most, shape.strokeWidth * fit.scale)),
          0,
        );
        const shapes = scan.paths.shapes.map((shape) => {
          const scale = fit.scale;
          const matrix: AffineMatrix = [scale, 0, 0, scale, fit.offsetX - scale * view.x + pad, fit.offsetY - scale * view.y + pad];
          return {
            data: transformPath(shape.data, matrix),
            paint: {
              stroke: shape.stroke,
              fill: shape.fill,
              strokeWidth: shape.strokeWidth * scale,
              cap: shape.cap,
              join: shape.join,
              dash: [],
            },
          };
        });
        return (
          <View style={{ ...props.style, width: fit.width, height: fit.height }}>
            <Canvas
              style={{ position: "absolute", left: -pad, top: -pad, width: fit.width + 2 * pad, height: fit.height + 2 * pad }}
              draw={(cx) => {
                const progress = unitOf("Svg", "draw", props.draw);
                shapes.forEach((shape, index) => {
                  paintPath(cx, shape.data, shape.paint, strokeProgress(progress, index, shapes.length), NO_BOX);
                });
              }}
            />
          </View>
        );
      }}
    </>
  );
}

function polylineData(points: readonly ShapePoint[], closed: boolean): PathData {
  const parts = points.map((point, index) => `${index === 0 ? "M" : "L"} ${point[0]} ${point[1]}`);
  return parsePath(`${parts.join(" ")}${closed ? " Z" : ""}`);
}

function concatPaths(...parts: PathData[]): PathData {
  return parts.flat();
}

export function makeRect(options: RectOptions): PathData {
  const { x, y } = options;
  const width = positiveOf("makeRect", "width", options.width);
  const height = positiveOf("makeRect", "height", options.height);
  finiteOf("makeRect", "x", x);
  finiteOf("makeRect", "y", y);
  const radius = Math.min(atLeast("makeRect", "radius", options.radius ?? 0, 0), width / 2, height / 2);
  return parsePath(
    `M ${x + radius} ${y} H ${x + width - radius} A ${radius} ${radius} 0 0 1 ${x + width} ${y + radius} V ${y + height - radius} A ${radius} ${radius} 0 0 1 ${x + width - radius} ${y + height} H ${x + radius} A ${radius} ${radius} 0 0 1 ${x} ${y + height - radius} V ${y + radius} A ${radius} ${radius} 0 0 1 ${x + radius} ${y} Z`,
  );
}

export function makeEllipse(options: EllipseOptions): PathData {
  const { cx, cy } = options;
  finiteOf("makeEllipse", "cx", cx);
  finiteOf("makeEllipse", "cy", cy);
  const rx = positiveOf("makeEllipse", "radiusX", options.radiusX);
  const ry = positiveOf("makeEllipse", "radiusY", options.radiusY);
  return parsePath(`M ${cx + rx} ${cy} A ${rx} ${ry} 0 1 0 ${cx - rx} ${cy} A ${rx} ${ry} 0 1 0 ${cx + rx} ${cy} Z`);
}

export function makeCircle(options: CircleOptions): PathData {
  const radius = positiveOf("makeCircle", "radius", options.radius);
  return makeEllipse({ cx: options.cx, cy: options.cy, radiusX: radius, radiusY: radius });
}

export function makeTriangle(options: TriangleOptions): PathData {
  const { x, y } = options;
  const width = positiveOf("makeTriangle", "width", options.width);
  const height = positiveOf("makeTriangle", "height", options.height);
  finiteOf("makeTriangle", "x", x);
  finiteOf("makeTriangle", "y", y);
  return parsePath(`M ${x + width / 2} ${y} L ${x + width} ${y + height} L ${x} ${y + height} Z`);
}

export function makePolygon(options: PolygonOptions): PathData {
  const sides = countOf("makePolygon", "sides", options.sides, 3);
  const radius = positiveOf("makePolygon", "radius", options.radius);
  const rotation = finiteOf("makePolygon", "rotation", options.rotation ?? -90);
  const points: ShapePoint[] = [];
  for (let i = 0; i < sides; i++) {
    const angle = ((rotation + (360 * i) / sides) * Math.PI) / 180;
    points.push([options.cx + radius * Math.cos(angle), options.cy + radius * Math.sin(angle)]);
  }
  return polylineData(points, true);
}

export function makeStar(options: StarOptions): PathData {
  const points = countOf("makeStar", "points", options.points ?? 5, 3);
  const outer = positiveOf("makeStar", "outerRadius", options.outerRadius);
  const inner = atLeast("makeStar", "innerRadius", options.innerRadius ?? outer / 2, 0);
  const rotation = finiteOf("makeStar", "rotation", options.rotation ?? -90);
  const vertices: ShapePoint[] = [];
  for (let i = 0; i < points * 2; i++) {
    const radius = i % 2 === 0 ? outer : inner;
    const angle = ((rotation + (180 * i) / points) * Math.PI) / 180;
    vertices.push([options.cx + radius * Math.cos(angle), options.cy + radius * Math.sin(angle)]);
  }
  return polylineData(vertices, true);
}

export function makePie(options: PieOptions): PathData {
  const radius = positiveOf("makePie", "radius", options.radius);
  const start = finiteOf("makePie", "startAngle", options.startAngle ?? -90);
  const end = finiteOf("makePie", "endAngle", options.endAngle ?? 180);
  const span = end - start;
  if (!(span > 0 && span <= 360)) throw new Error(`makePie: the sweep from startAngle to endAngle must be above 0 and at most 360, got ${span}`);
  if (span === 360) return makeCircle({ cx: options.cx, cy: options.cy, radius });
  const { cx, cy } = options;
  const at = (degrees: number): [number, number] => {
    const radians = (degrees * Math.PI) / 180;
    return [cx + radius * Math.cos(radians), cy + radius * Math.sin(radians)];
  };
  const [sx, sy] = at(start);
  const [ex, ey] = at(end);
  return parsePath(`M ${cx} ${cy} L ${sx} ${sy} A ${radius} ${radius} 0 ${span > 180 ? 1 : 0} 1 ${ex} ${ey} Z`);
}

export function makeRing(options: RingOptions): PathData {
  const outer = positiveOf("makeRing", "outerRadius", options.outerRadius);
  const inner = positiveOf("makeRing", "innerRadius", options.innerRadius);
  if (inner >= outer) throw new Error(`makeRing: innerRadius (${inner}) must be below outerRadius (${outer})`);
  const outline = makeCircle({ cx: options.cx, cy: options.cy, radius: outer });
  const hole = makeCircle({ cx: options.cx, cy: options.cy, radius: inner });
  return concatPaths(outline, reversePath(hole));
}

export function makeArrow(options: ArrowOptions): PathData {
  const [fx, fy] = pointOf("makeArrow", "from", options.from);
  const [tx, ty] = pointOf("makeArrow", "to", options.to);
  const length = Math.hypot(tx - fx, ty - fy);
  if (length === 0) throw new Error("makeArrow: from and to must be different points");
  const headLength = positiveOf("makeArrow", "headLength", options.headLength ?? 24);
  const headAngle = (positiveOf("makeArrow", "headAngle", options.headAngle ?? 30) * Math.PI) / 180;
  const backX = (fx - tx) / length;
  const backY = (fy - ty) / length;
  const wing = (sign: number): [number, number] => {
    const cos = Math.cos(sign * headAngle);
    const sin = Math.sin(sign * headAngle);
    return [tx + headLength * (backX * cos - backY * sin), ty + headLength * (backX * sin + backY * cos)];
  };
  const [lx, ly] = wing(1);
  const [rx, ry] = wing(-1);
  return parsePath(`M ${fx} ${fy} L ${tx} ${ty} M ${lx} ${ly} L ${tx} ${ty} L ${rx} ${ry}`);
}

const HEART = "M 50 30 C 50 20 40 10 25 10 C 10 10 0 25 0 40 C 0 65 25 80 50 95 C 75 80 100 65 100 40 C 100 25 90 10 75 10 C 60 10 50 20 50 30 Z";

export function makeHeart(options: HeartOptions): PathData {
  const size = positiveOf("makeHeart", "size", options.size);
  finiteOf("makeHeart", "x", options.x);
  finiteOf("makeHeart", "y", options.y);
  const scale = size / 100;
  return transformPath(parsePath(HEART), [scale, 0, 0, scale, options.x, options.y]);
}

export function makeCallout(options: CalloutOptions): PathData {
  const { x, y } = options;
  const width = positiveOf("makeCallout", "width", options.width);
  const height = positiveOf("makeCallout", "height", options.height);
  finiteOf("makeCallout", "x", x);
  finiteOf("makeCallout", "y", y);
  const radius = Math.min(atLeast("makeCallout", "radius", options.radius ?? 16, 0), width / 2, height / 2);
  if (width - 2 * radius < 40) {
    throw new Error(
      `makeCallout: the bottom edge between the corner radii must be at least 40 for the tail, got ${width - 2 * radius} (width ${width}, radius ${radius})`,
    );
  }
  const [tipX, tipY] = options.tail;
  finiteOf("makeCallout", "tail", tipX + tipY);
  if (tipY <= y + height) throw new Error(`makeCallout: tail must lie below the box, got y ${tipY}`);
  const baseLeft = Math.min(Math.max(tipX - 20, x + radius), x + width - radius - 40);
  const baseRight = baseLeft + 40;
  return parsePath(
    `M ${x + radius} ${y} H ${x + width - radius} A ${radius} ${radius} 0 0 1 ${x + width} ${y + radius} V ${y + height - radius} A ${radius} ${radius} 0 0 1 ${x + width - radius} ${y + height} H ${baseRight} L ${tipX} ${tipY} L ${baseLeft} ${y + height} H ${x + radius} A ${radius} ${radius} 0 0 1 ${x} ${y + height - radius} V ${y + radius} A ${radius} ${radius} 0 0 1 ${x + radius} ${y} Z`,
  );
}

export function makeSpline(options: SplineOptions): PathData {
  return catmullRom(
    options.points.map(([x, y]) => ({ x, y })),
    { closed: options.closed ?? false, tension: options.tension ?? 0.5 },
  );
}

export function makeLine(options: LineOptions): PathData {
  const [fx, fy] = pointOf("makeLine", "from", options.from);
  const [tx, ty] = pointOf("makeLine", "to", options.to);
  return parsePath(`M ${fx} ${fy} L ${tx} ${ty}`);
}

export function makeGrid(options: GridOptions): PathData {
  const { x, y } = options;
  const width = positiveOf("makeGrid", "width", options.width);
  const height = positiveOf("makeGrid", "height", options.height);
  finiteOf("makeGrid", "x", x);
  finiteOf("makeGrid", "y", y);
  const columns = countOf("makeGrid", "columns", options.columns, 1);
  const rows = countOf("makeGrid", "rows", options.rows, 1);
  const lines: string[] = [];
  for (let i = 0; i <= columns; i++) {
    const at = x + (width * i) / columns;
    lines.push(`M ${at} ${y} L ${at} ${y + height}`);
  }
  for (let j = 0; j <= rows; j++) {
    const at = y + (height * j) / rows;
    lines.push(`M ${x} ${at} L ${x + width} ${at}`);
  }
  return parsePath(lines.join(" "));
}

export function makeBrace(options: BraceOptions): PathData {
  const { x, y } = options;
  const width = positiveOf("makeBrace", "width", options.width);
  const height = positiveOf("makeBrace", "height", options.height);
  finiteOf("makeBrace", "x", x);
  finiteOf("makeBrace", "y", y);
  const side = options.side ?? "right";
  if (side !== "left" && side !== "right") throw new Error(`makeBrace: side must be left or right, got ${side}`);
  const samples = 24;
  const points: PathPoint[] = [];
  for (let k = 0; k <= 2 * samples; k++) {
    const t = k / (2 * samples);
    const toward = 1 - Math.abs(2 * t - 1);
    const offset = width * toward * toward;
    points.push({ x: side === "right" ? x + offset : x + width - offset, y: y + height * t });
  }
  return catmullRom(points, { tension: 0.5 });
}

export function makeCross(options: CrossOptions): PathData {
  const half = positiveOf("makeCross", "size", options.size) / 2;
  const { cx, cy } = options;
  finiteOf("makeCross", "cx", cx);
  finiteOf("makeCross", "cy", cy);
  return parsePath(`M ${cx - half} ${cy - half} L ${cx + half} ${cy + half} M ${cx + half} ${cy - half} L ${cx - half} ${cy + half}`);
}

export function makeCheckmark(options: CheckmarkOptions): PathData {
  const { x, y } = options;
  const width = positiveOf("makeCheckmark", "width", options.width);
  const height = positiveOf("makeCheckmark", "height", options.height);
  finiteOf("makeCheckmark", "x", x);
  finiteOf("makeCheckmark", "y", y);
  return polylineData(
    [
      [x, y + height * 0.55],
      [x + width * 0.38, y + height],
      [x + width, y],
    ],
    false,
  );
}

function Outline(props: { data: PathData; paint: ShapePaint }) {
  return <Path {...props.paint} d={props.data} />;
}

export function Rect(props: RectOptions & ShapePaint) {
  return <Outline data={makeRect(props)} paint={props} />;
}

export function Circle(props: CircleOptions & ShapePaint) {
  return <Outline data={makeCircle(props)} paint={props} />;
}

export function Ellipse(props: EllipseOptions & ShapePaint) {
  return <Outline data={makeEllipse(props)} paint={props} />;
}

export function Triangle(props: TriangleOptions & ShapePaint) {
  return <Outline data={makeTriangle(props)} paint={props} />;
}

export function Polygon(props: PolygonOptions & ShapePaint) {
  return <Outline data={makePolygon(props)} paint={props} />;
}

export function Star(props: StarOptions & ShapePaint) {
  return <Outline data={makeStar(props)} paint={props} />;
}

export function Pie(props: PieOptions & ShapePaint) {
  return <Outline data={makePie(props)} paint={props} />;
}

export function Ring(props: RingOptions & ShapePaint) {
  return <Outline data={makeRing(props)} paint={props} />;
}

export function Arrow(props: ArrowOptions & ShapePaint) {
  return <Outline data={makeArrow(props)} paint={props} />;
}

export function Heart(props: HeartOptions & ShapePaint) {
  return <Outline data={makeHeart(props)} paint={props} />;
}

export function Callout(props: CalloutOptions & ShapePaint) {
  return <Outline data={makeCallout(props)} paint={props} />;
}

export function Spline(props: SplineOptions & ShapePaint) {
  return <Outline data={makeSpline(props)} paint={props} />;
}

export function Line(props: LineOptions & ShapePaint) {
  return <Outline data={makeLine(props)} paint={props} />;
}

export function Grid(props: GridOptions & ShapePaint) {
  return <Outline data={makeGrid(props)} paint={props} />;
}

export function Brace(props: BraceOptions & ShapePaint) {
  return <Outline data={makeBrace(props)} paint={props} />;
}

export function Cross(props: CrossOptions & ShapePaint) {
  return <Outline data={makeCross(props)} paint={props} />;
}

export function Checkmark(props: CheckmarkOptions & ShapePaint) {
  return <Outline data={makeCheckmark(props)} paint={props} />;
}

function roughen(data: PathData, seed: string, amplitude: number): PathData {
  let index = 0;
  const shift = (x: number, y: number): PathPoint => {
    const dx = (random(`${seed}:${index++}`) - 0.5) * 2 * amplitude;
    const dy = (random(`${seed}:${index++}`) - 0.5) * 2 * amplitude;
    return { x: x + dx, y: y + dy };
  };
  return data.map((sub) => {
    const start = shift(sub.x, sub.y);
    const curves = sub.curves.map((curve): PathCurve => {
      const c1 = shift(curve[0], curve[1]);
      const c2 = shift(curve[2], curve[3]);
      const end = shift(curve[4], curve[5]);
      return [c1.x, c1.y, c2.x, c2.y, end.x, end.y];
    });
    return { x: start.x, y: start.y, curves, closed: sub.closed };
  });
}

function sketched(data: PathData, options: RoughOptions): PathData {
  const seed = options.seed ?? 1;
  const amplitude = atLeast("Rough shape", "roughness", options.roughness ?? ROUGHNESS, 0);
  return concatPaths(roughen(data, `${seed}/a`, amplitude), roughen(data, `${seed}/b`, amplitude));
}

export function RoughRect(props: RectOptions & ShapePaint & RoughOptions) {
  return <Outline data={sketched(makeRect(props), props)} paint={props} />;
}

export function RoughCircle(props: CircleOptions & ShapePaint & RoughOptions) {
  return <Outline data={sketched(makeCircle(props), props)} paint={props} />;
}

export function RoughEllipse(props: EllipseOptions & ShapePaint & RoughOptions) {
  return <Outline data={sketched(makeEllipse(props), props)} paint={props} />;
}

type UnderlineOptions = { x: number; y: number; width: number } & RoughOptions;

function underlineData(options: UnderlineOptions): PathData {
  const width = positiveOf("RoughUnderline", "width", options.width);
  const seed = options.seed ?? 1;
  const amplitude = atLeast("RoughUnderline", "roughness", options.roughness ?? ROUGHNESS, 0);
  const points = [0, 1, 2, 3, 4].map((i) => ({
    x: options.x + (width * i) / 4,
    y: options.y + (random(`${seed}:${i}`) - 0.5) * 2 * amplitude,
  }));
  return catmullRom(points);
}

export function RoughUnderline(props: UnderlineOptions & ShapePaint) {
  return <Outline data={underlineData(props)} paint={props} />;
}
