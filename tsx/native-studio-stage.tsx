import { Text, View, effect, registerFont, signal, untracked, type GestureResponderEvent, type JSX, type MouseEvent, type PinchEvent, type PressEvent, type TextStyle, type ViewStyle, type WheelEvent } from "nsh";

import { Img } from "./index";
import { fitStage } from "./playback";
import { CompositionStage } from "./player";
import { Ellipse, Path, type PathPaint } from "./shapes";
import type { StudioStore } from "./native-studio-store";
import {
  ARROW_ANGLE,
  ARROW_HEAD,
  CSS_BLUR_RADIUS_PER_SIGMA,
  SNAP_MARGIN,
  STAR_INNER,
  evalLayerAtFrame,
  gradientCss,
  transitionProgress,
  layerBounds,
  rotatedBounds,
  selectionBounds,
  solidFill,
  type LayerBounds,
  type PlacedLayer,
  type StudioBoxStyle,
  type StudioFill,
  type StudioLayer,
  type StudioTextStyle,
  type StudioTool,
} from "./native-studio-state";
import { INK } from "./native-studio-ui";

export type Point = { x: number; y: number };
export type Box = { width: number; height: number };
export type StagePlacement = { scale: number; left: number; top: number; width: number; height: number };
export type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
export type Grip = Handle | "rotate";
export type SnapGuides = { vertical: number[]; horizontal: number[] };
export type Snap = { dx: number; dy: number } & SnapGuides;
export type Gizmo = { id: string | null; placed: PlacedLayer };
type FontRegistration = { registered: string[]; failed: string[] };
type FontsStatus = { ok: true; registered: number } | { ok: false; reason: string };
type Cursor = NonNullable<ViewStyle["cursor"]>;

const ZOOM_MIN = 0.05;
const ZOOM_MAX = 8;
const BORDER = 1;
const WHEEL_ZOOM = 0.001;
const WHEEL_LINE = 40;
const HANDLE_SIZE = 7;
const HANDLE_HIT = 6;
const ROTATE_OFFSET = 18;
const ROTATE_SIZE = 9;
const ROTATE_HIT = 9;
const ROTATE_SNAP = 15;
const LOCK_BADGE = 12;
const LINE_WIDTH = 4;
const ACTION_SAFE = 0.035;
const TITLE_SAFE = 0.05;
const FADE_EPSILON = 1e-3;
const HANDLES: readonly Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];
const HANDLE_CURSORS: Record<Handle, Cursor> = {
  nw: "nwse-resize",
  se: "nwse-resize",
  ne: "nesw-resize",
  sw: "nesw-resize",
  n: "ns-resize",
  s: "ns-resize",
  e: "ew-resize",
  w: "ew-resize",
};
const TOOL_NAMES: Record<StudioTool, string> = { select: "Select", text: "Text", shape: "Shape", badge: "Badge", hand: "Hand", razor: "Razor" };
const NO_GUIDES: SnapGuides = { vertical: [], horizontal: [] };
const GRID_LINES = [1 / 3, 2 / 3].flatMap((at) => [{ vertical: true, at }, { vertical: false, at }]);
const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, right: 0, bottom: 0 };
const CAPTION_STYLE: ViewStyle = { position: "absolute", left: 8, bottom: 6, paddingHorizontal: 6, paddingVertical: 2, borderRadius: 4, backgroundColor: "#090b10cc", pointerEvents: "none" };
const FONTS_PILL_STYLE: ViewStyle = { position: "absolute", right: 8, bottom: 6, paddingHorizontal: 6, paddingVertical: 2, borderRadius: 4, backgroundColor: "#090b10cc", pointerEvents: "none" };

export const fontsStatus = signal<FontsStatus | null>(null);

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function stagePoint(event: { position: Point; pagePosition: Point }, origin: Point | null): Point {
  // why: a move over a child reports its position in that child, so once a press has fixed the stage's page origin every point comes from pagePosition.
  return origin === null ? { x: event.position.x, y: event.position.y } : { x: event.pagePosition.x - origin.x, y: event.pagePosition.y - origin.y };
}

export async function registerStudioFonts(dir: string): Promise<FontRegistration> {
  const fs = await import("fs/promises");
  const names = (await fs.readdir(dir)).filter((name) => name.endsWith(".ttf"));
  const out: FontRegistration = { registered: [], failed: [] };
  for (const name of names) {
    try {
      const { family } = await registerFont(await fs.readFile(`${dir}/${name}`));
      out.registered.push(family);
    } catch (error) {
      out.failed.push(`${name}: ${messageOf(error)}`);
    }
  }
  return out;
}

export function loadStudioFonts(): void {
  const record = (globalThis as { __superMotionStudioPaths?: { fontsDir?: unknown } }).__superMotionStudioPaths;
  const dir = record?.fontsDir;
  if (typeof dir !== "string" || dir.length === 0) {
    fontsStatus.set({ ok: false, reason: "no fonts directory was published" });
    return;
  }
  void registerStudioFonts(dir).then(
    (result) => {
      if (result.failed.length > 0) fontsStatus.set({ ok: false, reason: result.failed.join(", ") });
      else if (result.registered.length === 0) fontsStatus.set({ ok: false, reason: `no .ttf in ${dir}` });
      else fontsStatus.set({ ok: true, registered: result.registered.length });
    },
    (error: unknown) => fontsStatus.set({ ok: false, reason: messageOf(error) }),
  );
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function fixed(value: number): string {
  return value.toFixed(2);
}

function edgePoint(width: number, height: number, handle: Handle): Point {
  return {
    x: handle.includes("w") ? 0 : handle.includes("e") ? width : width / 2,
    y: handle.includes("n") ? 0 : handle.includes("s") ? height : height / 2,
  };
}

export function stagePlacement(zoom: "fit" | number, pan: Point, comp: Box | null, box: Box): StagePlacement {
  if (comp === null || !(comp.width > 0 && comp.height > 0) || !(box.width > 0 && box.height > 0)) {
    return { scale: 0, left: 0, top: 0, width: 0, height: 0 };
  }
  const scale = typeof zoom === "number" && zoom > 0 ? zoom : fitStage(comp.width, comp.height, box.width, box.height).scale;
  const width = comp.width * scale;
  const height = comp.height * scale;
  return { scale, left: (box.width - width) / 2 + pan.x, top: (box.height - height) / 2 + pan.y, width, height };
}

export function wheelZoom(zoom: "fit" | number, pan: Point, point: Point, box: Box, comp: Box | null, deltaY: number): { zoom: "fit" | number; pan: Point } {
  const current = stagePlacement(zoom, pan, comp, box);
  const next = clamp(current.scale * (1 - deltaY * WHEEL_ZOOM), ZOOM_MIN, ZOOM_MAX);
  if (comp === null || current.scale <= 0 || next === current.scale) return { zoom, pan };
  const panAxis = (along: number, frame: number, inner: number, outer: number): number => {
    const under = (along - frame) / current.scale;
    return along - under * next - (outer - inner * next) / 2;
  };
  return { zoom: next, pan: { x: panAxis(point.x, current.left, comp.width, box.width), y: panAxis(point.y, current.top, comp.height, box.height) } };
}

export function trianglePath(width: number, height: number): string {
  return `M ${width / 2} 0 L ${width} ${height} L 0 ${height} Z`;
}

export function starPath(width: number, height: number, points = 5, inner = STAR_INNER): string {
  const cx = width / 2;
  const cy = height / 2;
  const outer = Math.min(cx, cy);
  const parts: string[] = [];
  for (let index = 0; index < points * 2; index++) {
    const radius = (index % 2 === 0 ? 1 : inner) * outer;
    const angle = -Math.PI / 2 + (index * Math.PI) / points;
    parts.push(`${index === 0 ? "M" : "L"} ${fixed(cx + Math.cos(angle) * radius)} ${fixed(cy + Math.sin(angle) * radius)}`);
  }
  return `${parts.join(" ")} Z`;
}

export function arrowPath(width: number, height: number): string {
  const tipY = height / 2;
  const wingX = width - ARROW_HEAD * Math.cos(ARROW_ANGLE);
  const wingY = ARROW_HEAD * Math.sin(ARROW_ANGLE);
  return `M 0 ${fixed(tipY)} L ${fixed(width)} ${fixed(tipY)} M ${fixed(wingX)} ${fixed(tipY - wingY)} L ${fixed(width)} ${fixed(tipY)} L ${fixed(wingX)} ${fixed(tipY + wingY)}`;
}

export function shapePath(kind: "triangle" | "star", width: number, height: number): string {
  return kind === "triangle" ? trianglePath(width, height) : starPath(width, height);
}

export function rotationFor(centre: Point, point: Point): number {
  const degrees = (Math.atan2(point.y - centre.y, point.x - centre.x) * 180) / Math.PI + 90;
  return ((degrees % 360) + 360) % 360;
}

function freeResize(box: LayerBounds, handle: Handle, dx: number, dy: number): LayerBounds {
  const west = handle.includes("w");
  const east = handle.includes("e");
  const north = handle.includes("n");
  const south = handle.includes("s");
  return {
    left: box.left + (west ? dx : 0),
    right: box.right + (east ? dx : 0),
    top: box.top + (north ? dy : 0),
    bottom: box.bottom + (south ? dy : 0),
  };
}

function atLeastPixel(box: LayerBounds, handle: Handle): LayerBounds {
  const out = { ...box };
  if (handle.includes("e")) out.right = Math.max(out.right, out.left + 1);
  if (handle.includes("w")) out.left = Math.min(out.left, out.right - 1);
  if (handle.includes("s")) out.bottom = Math.max(out.bottom, out.top + 1);
  if (handle.includes("n")) out.top = Math.min(out.top, out.bottom - 1);
  return out;
}

function anchorOf(box: LayerBounds, handle: Handle): Point {
  const cx = (box.left + box.right) / 2;
  const cy = (box.top + box.bottom) / 2;
  const x = handle.includes("e") ? box.left : handle.includes("w") ? box.right : cx;
  const y = handle.includes("s") ? box.top : handle.includes("n") ? box.bottom : cy;
  return { x, y };
}

function scaledBox(box: LayerBounds, anchor: Point, kx: number, ky: number): LayerBounds {
  const left = anchor.x + (box.left - anchor.x) * kx;
  const right = anchor.x + (box.right - anchor.x) * kx;
  const top = anchor.y + (box.top - anchor.y) * ky;
  const bottom = anchor.y + (box.bottom - anchor.y) * ky;
  return { left, top, right: Math.max(left + 1, right), bottom: Math.max(top + 1, bottom) };
}

export function applyResize(box: LayerBounds, handle: Handle, dx: number, dy: number, shift: boolean): LayerBounds {
  const free = atLeastPixel(freeResize(box, handle, dx, dy), handle);
  const width = box.right - box.left;
  const height = box.bottom - box.top;
  if (!shift || !(width > 0 && height > 0)) return free;
  const horizontal = handle.includes("e") || handle.includes("w");
  const vertical = handle.includes("n") || handle.includes("s");
  const grownX = (free.right - free.left) / width;
  const grownY = (free.bottom - free.top) / height;
  const k = horizontal && vertical ? Math.max(grownX, grownY) : horizontal ? grownX : grownY;
  return scaledBox(box, anchorOf(box, handle), k, k);
}

export function resizeGroup(boxes: Record<string, LayerBounds>, union: LayerBounds, handle: Handle, dx: number, dy: number, shift: boolean): Record<string, LayerBounds> {
  const next = applyResize(union, handle, dx, dy, shift);
  const kx = (next.right - next.left) / (union.right - union.left);
  const ky = (next.bottom - next.top) / (union.bottom - union.top);
  const anchor = anchorOf(union, handle);
  const out: Record<string, LayerBounds> = {};
  for (const [id, box] of Object.entries(boxes)) out[id] = scaledBox(box, anchor, kx, ky);
  return out;
}

export function snapOffset(box: LayerBounds, others: readonly LayerBounds[], comp: Box, margin = SNAP_MARGIN): Snap {
  const xs = [0, comp.width / 2, comp.width];
  const ys = [0, comp.height / 2, comp.height];
  for (const other of others) {
    xs.push(other.left, (other.left + other.right) / 2, other.right);
    ys.push(other.top, (other.top + other.bottom) / 2, other.bottom);
  }
  const lines = { x: [box.left, (box.left + box.right) / 2, box.right], y: [box.top, (box.top + box.bottom) / 2, box.bottom] };
  const nearest = (own: number[], candidates: number[]): number => {
    let best = 0;
    let gap = margin;
    for (const line of own) {
      for (const candidate of candidates) {
        const distance = Math.abs(candidate - line);
        if (distance <= gap) {
          gap = distance;
          best = candidate - line;
        }
      }
    }
    return best;
  };
  const met = (own: number[], candidates: number[], shift: number): number[] => {
    const out: number[] = [];
    for (const line of own) {
      for (const candidate of candidates) if (Math.abs(candidate - (line + shift)) < 0.01 && !out.includes(candidate)) out.push(candidate);
    }
    return out.sort((a, b) => a - b);
  };
  const dx = nearest(lines.x, xs);
  const dy = nearest(lines.y, ys);
  return { dx, dy, vertical: met(lines.x, xs, dx), horizontal: met(lines.y, ys, dy) };
}

export function placedAt(layer: StudioLayer, frame: number, comp: Box): PlacedLayer | null {
  // why: evalLayerAtFrame answers null on a transition's first frame (opacity 0), which would drop the layer's outline and hit area there.
  return evalLayerAtFrame(layer, frame, comp) ?? evalLayerAtFrame(layer, frame + FADE_EPSILON, comp);
}

export function rotatePoint(point: Point, centre: Point, degrees: number): Point {
  const radians = (degrees * Math.PI) / 180;
  const cos = Math.cos(radians);
  const sin = Math.sin(radians);
  const x = point.x - centre.x;
  const y = point.y - centre.y;
  return { x: centre.x + x * cos - y * sin, y: centre.y + x * sin + y * cos };
}

export function inverseRotate(point: Point, centre: Point, degrees: number): Point {
  return rotatePoint(point, centre, -degrees);
}

function centreOf(box: LayerBounds): Point {
  return { x: (box.left + box.right) / 2, y: (box.top + box.bottom) / 2 };
}

export function resizeRotated(box: LayerBounds, handle: Handle, dx: number, dy: number, rotation: number, shift: boolean): LayerBounds {
  const centre = centreOf(box);
  if (rotation % 360 === 0) return applyResize(box, handle, dx, dy, shift);
  const local = inverseRotate({ x: centre.x + dx, y: centre.y + dy }, centre, rotation);
  const resized = applyResize(box, handle, local.x - centre.x, local.y - centre.y, shift);
  const drawn = rotatePoint(centreOf(resized), centre, rotation);
  return translate(resized, drawn.x - centreOf(resized).x, drawn.y - centreOf(resized).y);
}

export function hitTestLayer(layers: readonly StudioLayer[], frame: number, comp: Box, point: Point): StudioLayer | null {
  for (let index = layers.length - 1; index >= 0; index--) {
    const placed = placedAt(layers[index], frame, comp);
    if (placed === null) continue;
    const box = layerBounds(placed);
    // why: cos and sin leave a 1e-16 residue at whole turns, enough to miss a press exactly on an unrotated edge.
    const local = placed.rotation % 360 === 0 ? point : inverseRotate(point, centreOf(box), placed.rotation);
    if (local.x >= box.left && local.x <= box.right && local.y >= box.top && local.y <= box.bottom) return layers[index];
  }
  return null;
}

export function gizmoPoints(placed: PlacedLayer, scale: number): { centre: Point; handles: Record<Handle, Point>; rotate: Point } {
  const centre = { x: placed.left + placed.width / 2, y: placed.top + placed.height / 2 };
  const at = (x: number, y: number): Point => rotatePoint({ x: centre.x + x * placed.scale, y: centre.y + y * placed.scale }, centre, placed.rotation);
  const halfWidth = placed.width / 2;
  const halfHeight = placed.height / 2;
  return {
    centre,
    handles: {
      nw: at(-halfWidth, -halfHeight),
      n: at(0, -halfHeight),
      ne: at(halfWidth, -halfHeight),
      e: at(halfWidth, 0),
      se: at(halfWidth, halfHeight),
      s: at(0, halfHeight),
      sw: at(-halfWidth, halfHeight),
      w: at(-halfWidth, 0),
    },
    rotate: at(0, -halfHeight - ROTATE_OFFSET / (scale * placed.scale)),
  };
}

export function handleAt(targets: readonly Gizmo[], point: Point, scale: number): { id: string | null; handle: Grip } | null {
  let best: { id: string | null; handle: Grip; distance: number } | null = null;
  const reach = (grip: Grip): number => (grip === "rotate" ? ROTATE_HIT : HANDLE_HIT) / scale;
  for (const target of targets) {
    const points = gizmoPoints(target.placed, scale);
    const grips: [Grip, Point][] = [...HANDLES.map((name): [Grip, Point] => [name, points.handles[name]]), ["rotate", points.rotate]];
    for (const [grip, at] of grips) {
      if (grip === "rotate" && target.id === null) continue;
      const distance = Math.hypot(at.x - point.x, at.y - point.y);
      if (distance <= reach(grip) && (best === null || distance < best.distance)) best = { id: target.id, handle: grip, distance };
    }
  }
  return best === null ? null : { id: best.id, handle: best.handle };
}

function layerBox(layer: StudioLayer): LayerBounds {
  return { left: layer.x, top: layer.y, right: layer.x + layer.width, bottom: layer.y + layer.height };
}

function drawnBox(layer: StudioLayer, frame: number, comp: Box): LayerBounds {
  const placed = placedAt(layer, frame, comp);
  return placed === null ? layerBox(layer) : rotatedBounds(placed);
}

function translate(box: LayerBounds, dx: number, dy: number): LayerBounds {
  return { left: box.left + dx, top: box.top + dy, right: box.right + dx, bottom: box.bottom + dy };
}

function translatePoint(point: Point, x: number, y: number): Point {
  return { x: point.x + x, y: point.y + y };
}

function groupGizmo(picked: readonly { layer: StudioLayer; placed: PlacedLayer }[]): Gizmo[] {
  const union = selectionBounds(picked.map((item) => rotatedBounds(item.placed)));
  const group: Gizmo[] =
    picked.length > 1 && union !== null
      ? [{ id: null, placed: { local: 0, left: union.left, top: union.top, width: union.right - union.left, height: union.bottom - union.top, rotation: 0, scale: 1, opacity: 1, blur: 0, wipe: null, iris: null } }]
      : [];
  return [...group, ...picked.map((item) => ({ id: item.layer.id, placed: item.placed }))];
}

export function clipOf(placed: PlacedLayer): string | undefined {
  if (placed.wipe !== null) return `inset(0 ${fixed((1 - placed.wipe) * 100)}% 0 0)`;
  if (placed.iris !== null) {
    const plain = (value: number): string => String(Number(value.toFixed(2)));
    const [halfW, halfH] = [placed.width / 2, placed.height / 2];
    const r = Math.max(0, placed.iris);
    const m = Math.min(halfW, halfH);
    const full = Math.hypot(halfW, halfH);
    const round = r <= m ? r : Math.max(0, (m * (full - r)) / (full - m));
    const vertical = plain(halfH - Math.min(halfH, r));
    const horizontal = plain(halfW - Math.min(halfW, r));
    return `inset(${vertical}px ${horizontal}px ${vertical}px ${horizontal}px round ${plain(round)}px)`;
  }
  return undefined;
}

const FULL_BOX_CLIP: Record<"wipe" | "circleIris", string> = { wipe: "inset(0 0% 0 0)", circleIris: "inset(0px 0px 0px 0px round 0px)" };

export function edgeClip(layer: StudioLayer, placed: PlacedLayer, edge: "in" | "out"): string | undefined {
  const transition = edge === "in" ? layer.transitionIn : layer.transitionOut;
  if (transition === null || (transition.kind !== "wipe" && transition.kind !== "circleIris")) return undefined;
  const p = transitionProgress(transition, placed.local, layer.duration, edge === "out");
  // why: the export's clamped interpolate keeps the clipPath on every frame of the clip, so the MP4 cuts a stroke's round caps flush with the box outside the window.
  if (p === null) return FULL_BOX_CLIP[transition.kind];
  return clipOf({ ...placed, wipe: transition.kind === "wipe" ? p : null, iris: transition.kind === "circleIris" ? p * Math.hypot(placed.width / 2, placed.height / 2) : null });
}

function shadowCss(shadow: StudioLayer["shadow"]): string | undefined {
  return shadow === null ? undefined : `${shadow.x}px ${shadow.y}px ${shadow.blur}px ${shadow.color}`;
}

function radiusOf(layer: StudioLayer): number {
  const radius = layer.box?.radius;
  return radius === null || radius === undefined ? 0 : Math.min(radius, layer.width / 2, layer.height / 2);
}

function lineStyle(box: StudioBoxStyle): { color: string; width: number } {
  const stroked = box.stroke !== null && box.strokeWidth > 0;
  return { color: box.stroke ?? solidFill(box.fill) ?? INK.white, width: stroked ? box.strokeWidth : LINE_WIDTH };
}

export function lineBarStyle(layer: StudioLayer): ViewStyle {
  const line = lineStyle(layer.box as StudioBoxStyle);
  return {
    position: "absolute",
    left: 0,
    right: 0,
    top: layer.height / 2 - line.width / 2,
    height: line.width,
    borderRadius: line.width / 2,
    backgroundColor: line.color,
    filter: layer.shadow === null ? undefined : `drop-shadow(${shadowCss(layer.shadow)})`,
  };
}

function paintOf(box: StudioBoxStyle): PathPaint {
  return { fill: solidFill(box.fill) ?? "none", stroke: box.stroke ?? "none", strokeWidth: box.stroke !== null && box.strokeWidth > 0 ? box.strokeWidth : 0 };
}

export function shapeKey(layer: StudioLayer): string {
  const box = layer.box as StudioBoxStyle;
  const color = (value: StudioFill | null): string => (value === null ? "none" : typeof value === "string" ? value.replace("#", "") : gradientCss(value));
  return [layer.id, layer.shape, color(box.fill), color(box.stroke), Math.round(box.strokeWidth * 100), Math.round(layer.width * 100), Math.round(layer.height * 100)].join("-");
}

function textStyle(text: StudioTextStyle, shadow: string | undefined, align: StudioTextStyle["align"]): TextStyle {
  // why: nsh reads a numeric lineHeight as points (nsh-core's line_height_numbers_are_points), not as a multiple of the font size.
  return {
    color: text.color,
    fontSize: text.fontSize,
    fontFamily: text.fontFamily,
    fontWeight: text.fontWeight,
    fontStyle: text.fontStyle,
    textTransform: text.textTransform,
    textDecorationLine: text.textDecoration === "none" ? undefined : text.textDecoration,
    letterSpacing: text.letterSpacing,
    lineHeight: text.fontSize * text.lineHeight,
    textAlign: align,
    textShadow: shadow,
  };
}

function blurPx(sigma: number): string {
  return String(Number((sigma * CSS_BLUR_RADIUS_PER_SIGMA).toFixed(2)));
}

export function appearanceStyle(layer: StudioLayer, blur: number): ViewStyle {
  return {
    ...(layer.blur + blur > 0 ? { filter: `blur(${blurPx(layer.blur + blur)}px)` } : {}),
    ...(layer.blend !== "normal" ? { mixBlendMode: layer.blend } : {}),
  };
}

export function boxEffects(layer: StudioLayer): ViewStyle {
  return layer.backdropBlur > 0 ? { backdropFilter: `blur(${blurPx(layer.backdropBlur)}px)` } : {};
}

export function imageBoxStyle(layer: StudioLayer): ViewStyle {
  return { width: "100%", height: "100%", overflow: "hidden", borderRadius: radiusOf(layer), ...outlineOf(boxOf(layer)), boxShadow: shadowCss(layer.shadow) };
}

export function imageItemStyle(layer: StudioLayer): ViewStyle {
  const stroke = outlineOf(boxOf(layer)).borderWidth ?? 0;
  return { width: "100%", height: "100%", objectFit: layer.fit, borderRadius: Math.max(radiusOf(layer) - stroke, 0) };
}

function boxOf(layer: StudioLayer): StudioBoxStyle {
  return layer.box as StudioBoxStyle;
}

function fillStyle(box: StudioBoxStyle): ViewStyle {
  if (box.fill === null) return {};
  return typeof box.fill === "string" ? { backgroundColor: box.fill } : { backgroundImage: gradientCss(box.fill) };
}

export function badgeItemAlign(align: StudioTextStyle["align"]): ViewStyle["alignItems"] {
  return align === "left" ? "flex-start" : align === "right" ? "flex-end" : "center";
}

function outlineOf(box: StudioBoxStyle): ViewStyle {
  if (box.stroke === null || box.strokeWidth <= 0) return {};
  return { borderWidth: box.strokeWidth, borderColor: box.stroke };
}

export function OverlayBody(props: { layer: StudioLayer }) {
  const layer = () => props.layer;
  const text = () => layer().text as StudioTextStyle;
  const box = () => layer().box as StudioBoxStyle;
  const shape = () => layer().shape ?? "rect";
  const line = () => lineStyle(box());
  const textWidth = (): "100%" | number => {
    const max = text().maxWidth;
    return max === null ? "100%" : Math.min(layer().width, max);
  };
  return (
    <>
      <If when={layer().kind === "text"}>
        {() => (
          <Text
            testID={`overlay-text-${layer().id}`}
            style={{ width: textWidth(), textAlignVertical: "top", ...textStyle(text(), layer().shadow === null ? undefined : shadowCss(layer().shadow), text().align) }}
          >
            {text().text}
          </Text>
        )}
      </If>
      <If when={layer().kind === "image"}>
        {() => (
          <View testID={`overlay-image-${layer().id}`} style={imageBoxStyle(layer())}>
            <Img src={`asset:/${layer().src ?? ""}`} style={imageItemStyle(layer())} />
          </View>
        )}
      </If>
      <If when={layer().kind === "badge"}>
        {() => (
          <View
            testID={`overlay-badge-${layer().id}`}
            style={{
              minWidth: layer().width,
              minHeight: layer().height,
              ...fillStyle(box()),
              ...outlineOf(box()),
              borderRadius: radiusOf(layer()),
              padding: layer().padding ?? 0,
              maxWidth: text().maxWidth ?? undefined,
              boxShadow: shadowCss(layer().shadow),
              ...boxEffects(layer()),
              alignItems: badgeItemAlign(text().align),
              justifyContent: "center",
            }}
          >
            <Text testID={`overlay-badge-label-${layer().id}`} style={{ ...textStyle(text(), undefined, text().align), flexShrink: 0 }}>
              {text().text}
            </Text>
          </View>
        )}
      </If>
      <If when={layer().kind === "shape" && shape() === "rect"}>
        {() => <View testID={`shape-${layer().id}`} style={{ width: "100%", height: "100%", ...fillStyle(box()), ...outlineOf(box()), borderRadius: radiusOf(layer()), boxShadow: shadowCss(layer().shadow), ...boxEffects(layer()) }} />}
      </If>
      <If when={layer().kind === "shape" && shape() === "ellipse"}>
        {() => (
          <Each of={[shapeKey(layer())]} key={(key) => key}>
            {(key) => (
              <View testID={`shape-mount-${key()}`} accessibilityLabel={`mount ${key()}`} style={{ width: "100%", height: "100%" }}>
                <Ellipse cx={layer().width / 2} cy={layer().height / 2} radiusX={layer().width / 2} radiusY={layer().height / 2} {...paintOf(box())} />
              </View>
            )}
          </Each>
        )}
      </If>
      <If when={layer().kind === "shape" && shape() === "line"}>
        {() => <View testID={`line-${layer().id}`} style={lineBarStyle(layer())} />}
      </If>
      <If when={layer().kind === "shape" && shape() === "arrow"}>
        {() => <Path d={arrowPath(layer().width, layer().height)} stroke={line().color} strokeWidth={line().width} cap="round" join="round" fill="none" style={{ filter: layer().shadow === null ? undefined : `drop-shadow(${shadowCss(layer().shadow)})` }} />}
      </If>
      <If when={layer().kind === "shape" && (shape() === "triangle" || shape() === "star")}>
        {() => (
          <Each of={[shapeKey(layer())]} key={(key) => key}>
            {(key) => (
              <View testID={`shape-mount-${key()}`} style={{ width: "100%", height: "100%" }}>
                <Path
                  d={shapePath(shape() as "triangle" | "star", layer().width, layer().height)}
                  {...paintOf(box())}
                  style={{ filter: layer().shadow === null ? undefined : `drop-shadow(${shadowCss(layer().shadow)})` }}
                />
              </View>
            )}
          </Each>
        )}
      </If>
    </>
  );
}

function ClipWrapper(props: { testID: string; path: () => string | undefined; children: JSX.Element }) {
  return (
    <If when={props.path() !== undefined} else={props.children}>
      {() => (
        <View testID={props.testID} style={{ width: "100%", height: "100%", clipPath: props.path() }}>
          {props.children}
        </View>
      )}
    </If>
  );
}

function OverlayRow(props: { layer: () => StudioLayer; frame: () => number; size: () => Box | null }) {
  const layer = () => props.layer();
  const placed = () => {
    const size = props.size();
    return size === null ? null : placedAt(layer(), props.frame(), size);
  };
  return (
    <If when={placed()}>
      {(p) => (
        <View
          testID={`overlay-${layer().id}`}
          accessibilityLabel={`Overlay ${layer().name}`}
          role="button"
          style={{
            position: "absolute",
            left: p().left,
            top: p().top,
            ...(layer().kind === "badge" ? {} : { width: p().width, height: p().height }),
            opacity: p().opacity,
            transform: p().rotation === 0 && p().scale === 1 ? undefined : `rotate(${p().rotation}deg) scale(${p().scale})`,
            transformOrigin: "center",
            ...appearanceStyle(layer(), p().blur),
            justifyContent: "center",
            pointerEvents: "none",
          }}
        >
          <ClipWrapper testID={`overlay-clip-in-${layer().id}`} path={() => edgeClip(layer(), p(), "in")}>
            <ClipWrapper testID={`overlay-clip-out-${layer().id}`} path={() => edgeClip(layer(), p(), "out")}>
              <OverlayBody layer={layer()} />
            </ClipWrapper>
          </ClipWrapper>
        </View>
      )}
    </If>
  );
}

function LayerGizmo(props: { layer: () => StudioLayer; placed: () => PlacedLayer; scale: () => number }) {
  const layer = () => props.layer();
  const placed = () => props.placed();
  const unit = () => 1 / (props.scale() * placed().scale);
  const handle = () => HANDLE_SIZE * unit();
  const rotateRadius = () => (ROTATE_SIZE / 2) * unit();
  const stem = () => ROTATE_OFFSET * unit();
  const badge = () => LOCK_BADGE * unit();
  const handleStyle = (name: Handle): ViewStyle => {
    const at = edgePoint(placed().width, placed().height, name);
    return {
      position: "absolute",
      left: at.x - handle() / 2,
      top: at.y - handle() / 2,
      width: handle(),
      height: handle(),
      backgroundColor: INK.white,
      borderWidth: unit(),
      borderColor: INK.blue,
      pointerEvents: "none",
      cursor: HANDLE_CURSORS[name],
    };
  };
  return (
    <View
      testID={`gizmo-${layer().id}`}
      style={{
        position: "absolute",
        left: placed().left,
        top: placed().top,
        width: placed().width,
        height: placed().height,
        transform: `rotate(${placed().rotation}deg) scale(${placed().scale})`,
        transformOrigin: "center",
        pointerEvents: "none",
      }}
    >
      <View style={{ position: "absolute", left: -unit(), top: -unit(), width: placed().width + 2 * unit(), height: placed().height + 2 * unit(), borderWidth: unit(), borderColor: INK.blue }} />
      <If when={!layer().locked}>
        {() => (
          <>
            {HANDLES.map((name) => (
              <View testID={`handle-${layer().id}-${name}`} style={handleStyle(name)} />
            ))}
            <View style={{ position: "absolute", left: placed().width / 2 - unit() / 2, top: -stem(), width: unit(), height: stem(), backgroundColor: INK.blue }} />
            <View
              testID={`rotate-${layer().id}`}
              style={{
                position: "absolute",
                left: placed().width / 2 - rotateRadius(),
                top: -stem() - rotateRadius(),
                width: 2 * rotateRadius(),
                height: 2 * rotateRadius(),
                borderRadius: rotateRadius(),
                backgroundColor: INK.white,
                borderWidth: unit(),
                borderColor: INK.blue,
                pointerEvents: "none",
                cursor: "grab",
              }}
            />
          </>
        )}
      </If>
      <If when={layer().locked}>
        {() => (
          <View testID={`locked-${layer().id}`} style={{ position: "absolute", left: -badge(), top: -badge(), width: badge(), height: badge(), borderRadius: 2 * unit(), backgroundColor: INK.amber, alignItems: "center", justifyContent: "center" }}>
            <Text style={{ color: INK.bg, fontSize: 9 * unit(), fontWeight: 700, lineHeight: 9 * unit() }}>L</Text>
          </View>
        )}
      </If>
    </View>
  );
}

function GroupGizmo(props: { boxes: () => LayerBounds[]; scale: () => number }) {
  const union = () => selectionBounds(props.boxes());
  const hair = () => 1 / props.scale();
  const handle = () => HANDLE_SIZE / props.scale();
  const corner = (name: Handle): Point => {
    const box = union();
    return box === null ? { x: 0, y: 0 } : translatePoint(edgePoint(box.right - box.left, box.bottom - box.top, name), box.left, box.top);
  };
  return (
    <If when={union()}>
      {(box) => (
        <View
          testID="gizmo-selection"
          style={{
            position: "absolute",
            left: box().left,
            top: box().top,
            width: box().right - box().left,
            height: box().bottom - box().top,
            borderWidth: hair(),
            borderColor: INK.white,
            borderStyle: "dashed",
            pointerEvents: "none",
          }}
        >
          {HANDLES.map((name) => (
            <View
              testID={`handle-selection-${name}`}
              style={{
                position: "absolute",
                left: corner(name).x - box().left - handle() / 2,
                top: corner(name).y - box().top - handle() / 2,
                width: handle(),
                height: handle(),
                backgroundColor: INK.white,
                borderWidth: hair(),
                borderColor: INK.blue,
                borderRadius: 1 / props.scale(),
                pointerEvents: "none",
                cursor: HANDLE_CURSORS[name],
              }}
            />
          ))}
        </View>
      )}
    </If>
  );
}

export function SelectionGizmo(props: { store: StudioStore; frame: () => number; size: () => Box | null; scale: () => number }) {
  const store = props.store;
  const picks = () => {
    const size = props.size();
    if (size === null) return [];
    const frame = props.frame();
    return store.selected().flatMap((layer) => {
      const placed = placedAt(layer, frame, size);
      return placed === null ? [] : [{ layer, placed }];
    });
  };
  const group = (): LayerBounds[] => {
    const items = picks();
    return items.length > 1 ? items.map((item) => rotatedBounds(item.placed)) : [];
  };
  return (
    <>
      <Each of={picks()} key={(item) => item.layer.id}>
        {(item) => <LayerGizmo layer={() => item().layer} placed={() => item().placed} scale={props.scale} />}
      </Each>
      <GroupGizmo boxes={group} scale={props.scale} />
    </>
  );
}

function Guides(props: { safe: () => boolean; grid: () => boolean; scale: () => number; width: number; height: number }) {
  const hair = () => 1 / props.scale();
  const rect = (inset: number): ViewStyle => ({
    position: "absolute",
    left: inset,
    top: inset,
    width: props.width - inset * 2,
    height: props.height - inset * 2,
    borderWidth: hair(),
    borderColor: "#ffffff88",
    pointerEvents: "none",
  });
  const gridStyle = (line: { vertical: boolean; at: number }): ViewStyle =>
    line.vertical ? { left: props.width * line.at, top: 0, width: hair(), height: props.height } : { top: props.height * line.at, left: 0, height: hair(), width: props.width };
  const label = (title: string, inset: number, edge: "top" | "bottom") => (
    <Text style={{ position: "absolute", left: inset + 6 / props.scale(), ...(edge === "top" ? { top: inset + 4 / props.scale() } : { bottom: inset + 4 / props.scale() }), color: "#ffffffaa", fontSize: 11 / props.scale() }}>{title}</Text>
  );
  return (
    <>
      <If when={props.grid()}>
        {() => (
          <View testID="stage-grid" style={{ ...FILL, pointerEvents: "none" }}>
            {GRID_LINES.map((line) => (
              <View style={{ position: "absolute", backgroundColor: "#ffffff3c", ...gridStyle(line) }} />
            ))}
          </View>
        )}
      </If>
      <If when={props.safe()}>
        {() => (
          <View testID="stage-safe" style={{ ...FILL, pointerEvents: "none" }}>
            <View style={rect(props.width * ACTION_SAFE)}>{label("Action safe", props.width * ACTION_SAFE, "top")}</View>
            <View style={rect(props.width * TITLE_SAFE)}>{label("Title safe", props.width * TITLE_SAFE, "bottom")}</View>
          </View>
        )}
      </If>
    </>
  );
}

function SnapLines(props: { guides: () => SnapGuides; scale: () => number; width: number; height: number }) {
  const hair = () => 1 / props.scale();
  const inset = (at: number, extent: number): number => clamp(at - hair() / 2, 0, extent - hair());
  return (
    <>
      {props.guides().vertical.map((x) => (
        <View testID="snap-guide" style={{ pointerEvents: "none", position: "absolute", left: inset(x, props.width), top: 0, width: hair(), height: props.height, backgroundColor: INK.blue }} />
      ))}
      {props.guides().horizontal.map((y) => (
        <View testID="snap-guide" style={{ pointerEvents: "none", position: "absolute", top: inset(y, props.height), left: 0, height: hair(), width: props.width, backgroundColor: INK.blue }} />
      ))}
    </>
  );
}

type Drag = {
  mode: "none" | "move" | "resize" | "rotate" | "pan";
  start: Point;
  startPage: Point;
  moved: boolean;
  done: boolean;
  handle: Handle;
  target: string | null;
  member: string | null;
  rotation: number;
  boxes: Record<string, LayerBounds>;
  union: LayerBounds | null;
  pan: Point;
  last: Point;
};

export function StudioStage(props: { store: StudioStore; style?: ViewStyle }) {
  const store = props.store;
  const state = store.state;
  const player = store.player;
  const box = signal<Box>({ width: 0, height: 0 });
  const hover = signal<Point | null>(null);
  const active = signal(false);
  const guides = signal<SnapGuides>(NO_GUIDES);
  const entry = () => player.current();
  const size = (): Box | null => {
    const current = entry();
    return current === undefined ? null : { width: current.width, height: current.height };
  };
  const stages = () => {
    const current = entry();
    return current === undefined ? [] : [current];
  };
  const placed = (): StagePlacement => stagePlacement(state().zoom, state().pan, size(), box());
  let stageOrigin: Point | null = null;
  const local = (event: { position: Point; pagePosition: Point }): Point => stagePoint(event, stageOrigin);
  const pageOrigin = (event: { position: Point; pagePosition: Point }): void => {
    stageOrigin = { x: event.pagePosition.x - event.position.x, y: event.pagePosition.y - event.position.y };
  };
  const toComp = (at: Point): Point => {
    const current = placed();
    return { x: (at.x - BORDER - current.left) / current.scale, y: (at.y - BORDER - current.top) / current.scale };
  };
  const picked = (): { layer: StudioLayer; placed: PlacedLayer }[] => {
    const current = size();
    if (current === null) return [];
    const frame = player.frame();
    return store.selected().flatMap((layer) => {
      const at = placedAt(layer, frame, current);
      return at === null ? [] : [{ layer, placed: at }];
    });
  };

  let drag: Drag | null = null;
  effect(() => {
    const snapshot = state();
    untracked(() => {
      if (snapshot.zoom === "fit" && (snapshot.pan.x !== 0 || snapshot.pan.y !== 0)) store.dispatch({ type: "SET_PAN", x: 0, y: 0 });
    });
  });
  const begin = (e: PressEvent): void => {
    pageOrigin(e);
    const start = local(e);
    const base: Drag = {
      mode: "none",
      start,
      startPage: e.pagePosition,
      moved: false,
      done: false,
      handle: "se",
      target: null,
      member: null,
      rotation: 0,
      boxes: {},
      union: null,
      pan: state().pan,
      last: { x: 0, y: 0 },
    };
    store.endGesture();
    const tool = store.tool();
    if (tool === "hand") {
      drag = { ...base, mode: "pan" };
      return;
    }
    drag = base;
    if (tool !== "select" || !(placed().scale > 0)) return;
    const selection = picked();
    const grip = handleAt(groupGizmo(selection), toComp(start), placed().scale);
    if (grip !== null) {
      if (grip.handle === "rotate") {
        drag = { ...base, mode: "rotate", target: grip.id };
        return;
      }
      const targets = grip.id === null ? selection : selection.filter((item) => item.layer.id === grip.id);
      const boxes = Object.fromEntries(targets.map((item) => [item.layer.id, layerBounds(item.placed)]));
      const rotation = selection.find((item) => item.layer.id === grip.id)?.placed.rotation ?? 0;
      drag = { ...base, mode: "resize", handle: grip.handle, target: grip.id, boxes, union: selectionBounds(Object.values(boxes)), rotation };
      return;
    }
    const comp = size();
    if (comp === null) return;
    const layer = hitTestLayer(store.layers(), player.frame(), comp, toComp(start));
    if (layer === null) {
      if (store.selection().length > 0) store.dispatch({ type: "CLEAR_SELECTION" });
      return;
    }
    const member = store.selection().includes(layer.id);
    if (!member) store.dispatch(e.modifiers.shift ? { type: "TOGGLE_SELECT_LAYER", id: layer.id } : { type: "SELECT_LAYER", id: layer.id });
    drag = { ...base, member: member ? layer.id : null };
    const moving = store.selected().filter((item) => !item.locked);
    if (moving.length > 0) {
      const boxes = Object.fromEntries(moving.map((item) => [item.id, drawnBox(item, player.frame(), comp)]));
      drag = { ...drag, mode: "move", boxes, union: selectionBounds(Object.values(boxes)) };
    }
  };
  const click = (e: PressEvent): void => {
    const current = drag;
    drag = null;
    guides.set(NO_GUIDES);
    const comp = size();
    if (current === null || current.moved || comp === null) return;
    const tool = store.tool();
    if (tool === "text" || tool === "shape" || tool === "badge") {
      const at = toComp(current.start);
      store.dispatch({ type: "ADD_LAYER", kind: tool, shape: "rect", at: { x: Math.round(at.x), y: Math.round(at.y) } });
      store.dispatch({ type: "SELECT_TOOL", tool: "select" });
      return;
    }
    if (tool !== "select") return;
    if (current.member !== null) store.dispatch(e.modifiers.shift ? { type: "TOGGLE_SELECT_LAYER", id: current.member } : { type: "SELECT_LAYER", id: current.member });
    if (e.clickCount !== 2) return;
    const layer = hitTestLayer(store.layers(), player.frame(), comp, toComp(current.start));
    if (layer !== null && layer.kind !== "shape") store.dispatch({ type: "SET_TAB", tab: "inspector" });
  };
  const panTo = (x: number, y: number): void => {
    if (state().zoom === "fit") {
      const scale = placed().scale;
      if (!(scale > 0)) return;
      store.dispatch({ type: "SET_ZOOM", zoom: scale });
    }
    store.dispatch({ type: "SET_PAN", x, y });
  };
  const moveTo = (page: Point, at: Point, alt: boolean, shift: boolean): void => {
    const current = drag;
    if (current === null || current.done || current.mode === "none") return;
    const placement = placed();
    if (!(placement.scale > 0)) return;
    const dx = (page.x - current.startPage.x) / placement.scale;
    const dy = (page.y - current.startPage.y) / placement.scale;
    if (!current.moved) {
      if (dx === 0 && dy === 0) return;
      current.moved = true;
      active.set(true);
      if (current.mode !== "pan") store.dispatch({ type: "BEGIN_GESTURE" });
    }
    if (current.mode === "pan") {
      panTo(current.pan.x + page.x - current.startPage.x, current.pan.y + page.y - current.startPage.y);
      return;
    }
    const comp = size();
    if (comp === null) return;
    const x = Math.round(dx);
    const y = Math.round(dy);
    if (current.mode === "move" && current.union !== null) {
      const moved = translate(current.union, x, y);
      const dragged = new Set(Object.keys(current.boxes));
      const guideBoxes = store.layers().filter((layer) => !dragged.has(layer.id) && placedAt(layer, player.frame(), comp) !== null).map((layer) => drawnBox(layer, player.frame(), comp));
      const snap = alt ? { dx: 0, dy: 0, ...NO_GUIDES } : snapOffset(moved, guideBoxes, comp, SNAP_MARGIN / placement.scale);
      guides.set({ vertical: snap.vertical, horizontal: snap.horizontal });
      const next = { x: x + snap.dx, y: y + snap.dy };
      const step = { x: next.x - current.last.x, y: next.y - current.last.y };
      current.last = next;
      if (step.x !== 0 || step.y !== 0) store.dispatch({ type: "MOVE_SELECTED", dx: step.x, dy: step.y });
      return;
    }
    if (current.mode === "resize" && current.union !== null) {
      const next = current.target === null ? resizeGroup(current.boxes, current.union, current.handle, x, y, shift) : { [current.target]: resizeRotated(current.union, current.handle, x, y, current.rotation, shift) };
      for (const [id, box] of Object.entries(next)) store.dispatch({ type: "RESIZE_LAYER", id, x: box.left, y: box.top, width: box.right - box.left, height: box.bottom - box.top });
      return;
    }
    if (current.mode === "rotate" && current.target !== null) {
      const layer = store.layers().find((item) => item.id === current.target);
      if (layer === undefined) return;
      const drawn = placedAt(layer, player.frame(), comp);
      const rotation = rotationFor(centreOf(drawn === null ? layerBox(layer) : layerBounds(drawn)), toComp(at));
      store.dispatch({ type: "ROTATE_LAYER", id: layer.id, rotation: shift ? Math.round(rotation / ROTATE_SNAP) * ROTATE_SNAP : rotation });
    }
  };
  const release = (): void => {
    if (drag === null || drag.done) return;
    drag.done = true;
    active.set(false);
    guides.set(NO_GUIDES);
    if (drag.moved) store.dispatch({ type: "END_GESTURE" });
  };
  const mouseMove = (e: MouseEvent): void => {
    if (drag !== null && !drag.done) {
      if (e.pressedButton === null) {
        release();
        return;
      }
      moveTo(e.pagePosition, local(e), e.modifiers.alt, e.modifiers.shift);
      return;
    }
    hover.set(local(e));
  };
  const touchMove = (e: GestureResponderEvent): void =>
    moveTo({ x: e.pageX, y: e.pageY }, stagePoint({ position: { x: e.locationX, y: e.locationY }, pagePosition: { x: e.pageX, y: e.pageY } }, stageOrigin), e.modifiers.alt, e.modifiers.shift);
  const zoomBy = (at: Point, deltaY: number): void => {
    const comp = size();
    if (comp === null) return;
    const next = wheelZoom(state().zoom, state().pan, at, box(), comp, deltaY);
    if (next.zoom !== state().zoom) store.dispatch({ type: "SET_ZOOM", zoom: next.zoom });
    if (next.pan !== state().pan) store.dispatch({ type: "SET_PAN", x: next.pan.x, y: next.pan.y });
  };
  const wheel = (e: WheelEvent): void => {
    const lines = e.deltaMode === "lines" ? WHEEL_LINE : 1;
    const at = local(e);
    if (e.modifiers.control) {
      zoomBy({ x: at.x - BORDER, y: at.y - BORDER }, e.delta.y * lines);
      return;
    }
    const pan = state().pan;
    panTo(pan.x - e.delta.x * lines, pan.y - e.delta.y * lines);
  };
  const pinch = (e: PinchEvent): void => {
    const at = local(e);
    zoomBy({ x: at.x - BORDER, y: at.y - BORDER }, -e.delta / WHEEL_ZOOM);
  };
  const cursor = (): Cursor => {
    const tool = store.tool();
    if (tool === "hand") return active() ? "grabbing" : "grab";
    if (tool === "razor" || tool === "shape" || tool === "badge") return "crosshair";
    if (tool === "text") return "text";
    const at = hover();
    const comp = size();
    if (at === null || comp === null || !(placed().scale > 0)) return "default";
    const point = toComp(at);
    const grip = handleAt(groupGizmo(picked()), point, placed().scale);
    if (grip !== null) return grip.handle === "rotate" ? "grab" : HANDLE_CURSORS[grip.handle];
    return hitTestLayer(store.layers(), player.frame(), comp, point) === null ? "default" : "move";
  };

  return (
    <View
      testID="stage"
      style={{ ...props.style, backgroundColor: INK.stage, borderRadius: 10, borderWidth: BORDER, borderColor: INK.stageBorder, overflow: "hidden", cursor: cursor() }}
      onLayout={({ bounds }) => box.set({ width: bounds.size.width - 2 * BORDER, height: bounds.size.height - 2 * BORDER })}
      onPressDown={begin}
      onPress={click}
      onMouseMove={mouseMove}
      onMouseUp={release}
      onMouseLeave={() => hover.set(null)}
      onTouchMove={touchMove}
      onTouchEnd={release}
      onTouchCancel={release}
      onWheel={wheel}
      onPinch={pinch}
    >
      <If when={entry() !== undefined} else={<Text style={{ position: "absolute", left: 12, top: 12, color: INK.muted, fontSize: 12 }}>No composition registered</Text>}>
        {() => (
          <View testID="stage-frame" style={{ position: "absolute", left: placed().left, top: placed().top, width: placed().width, height: placed().height, overflow: "hidden", backgroundColor: entry()?.background ?? "#000000", pointerEvents: "none" }}>
            <View style={{ width: size()?.width, height: size()?.height, transform: `scale(${placed().scale})`, transformOrigin: "top left", overflow: "hidden" }}>
              <View style={{ ...FILL, pointerEvents: "none" }}>
                <Each of={stages()} key={(item) => item.id}>
                  {(item) => <CompositionStage entry={item()} frame={player.frame} />}
                </Each>
              </View>
              <View style={{ ...FILL, pointerEvents: "none" }}>
                <Each of={store.layers()} key={(layer) => layer.id}>
                  {(layer) => <OverlayRow layer={layer} frame={player.frame} size={size} />}
                </Each>
              </View>
              <SelectionGizmo store={store} frame={player.frame} size={size} scale={() => placed().scale} />
              <Guides safe={() => state().safeAreas} grid={() => state().grid} scale={() => placed().scale} width={size()?.width ?? 0} height={size()?.height ?? 0} />
              <SnapLines guides={guides} scale={() => placed().scale} width={size()?.width ?? 0} height={size()?.height ?? 0} />
            </View>
          </View>
        )}
      </If>
      {() => {
        const at = hover();
        const comp = size();
        if (at === null || comp === null || !(placed().scale > 0)) return null;
        const point = toComp(at);
        return (
          <View testID="stage-caption" style={CAPTION_STYLE}>
            <Text style={{ color: INK.muted, fontSize: 10, fontVariant: ["tabular-nums"], numberOfLines: 1 }}>
              {`${TOOL_NAMES[store.tool()]} · ${Math.round(point.x)}, ${Math.round(point.y)}`}
            </Text>
          </View>
        );
      }}
      {() => {
        const status = fontsStatus();
        if (status === null || status.ok) return null;
        return (
          <View testID="stage-fonts" style={FONTS_PILL_STYLE}>
            <Text style={{ color: INK.rose, fontSize: 10, numberOfLines: 1 }}>{`Fonts: system fallback (${status.reason})`}</Text>
          </View>
        );
      }}
    </View>
  );
}
