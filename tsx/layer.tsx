import { Image, ShaderEffect, signal, untracked, View, type AnimatedNode, type ImageAsset, type JSX, type ViewStyle } from "nsh";

import { Effects, type Effect, type EffectStep } from "./effects";
import { ConfigContext } from "./host";
import { parsePath, type PathCurve, type PathData, type PathInput } from "./path";

export type LayerPoint = readonly [number, number];

export type LayerClipLength = number | `${number}%` | `${number}px`;

export type LayerClip =
  | string
  | PathData
  | {
      readonly kind: "rect";
      readonly x: number;
      readonly y: number;
      readonly width: number;
      readonly height: number;
      readonly radius?: number | readonly [number, number, number, number];
      readonly box?: readonly [number, number];
    }
  | {
      readonly kind: "inset";
      readonly top?: LayerClipLength;
      readonly right?: LayerClipLength;
      readonly bottom?: LayerClipLength;
      readonly left?: LayerClipLength;
      readonly radius?: number | readonly [number, number, number, number];
    }
  | {
      readonly kind: "circle";
      readonly cx?: number;
      readonly cy?: number;
      readonly radius: number;
      readonly feather?: number;
      readonly box?: readonly [number, number];
    }
  | {
      readonly kind: "ellipse";
      readonly cx?: number;
      readonly cy?: number;
      readonly rx: number;
      readonly ry: number;
      readonly feather?: number;
      readonly box?: readonly [number, number];
    }
  | {
      readonly kind: "path";
      readonly d: PathInput;
      readonly fillRule?: "nonzero" | "evenodd";
      readonly feather?: number;
      readonly box?: readonly [number, number];
    };

export type LayerMatteMode = "alpha" | "luminance" | "luma";

export type LayerImageFit = "fill" | "contain" | "cover" | "none" | "scale-down";

export type LayerMatteObject =
  | {
      readonly element: JSX.Element;
      readonly mode?: LayerMatteMode;
      readonly invert?: boolean;
    }
  | {
      readonly src: string | ImageAsset;
      readonly mode?: LayerMatteMode;
      readonly invert?: boolean;
      readonly fit?: LayerImageFit;
    }
  | {
      readonly gradient: string;
      readonly mode?: LayerMatteMode;
      readonly invert?: boolean;
    };

export type LayerMatte = JSX.Element | string | ImageAsset | LayerMatteObject;

export type LayerDropShadow = {
  readonly x: number;
  readonly y: number;
  readonly blur?: number;
  readonly color?: string;
};

export type LayerFilterObject = {
  readonly blur?: number;
  readonly brightness?: number;
  readonly contrast?: number;
  readonly saturate?: number;
  readonly grayscale?: number;
  readonly sepia?: number;
  readonly invert?: number;
  readonly opacity?: number;
  readonly hueRotate?: number;
  readonly dropShadow?: LayerDropShadow | string;
};

export type LayerFilter = string | LayerFilterObject | Effect;

export type LayerFilters = string | LayerFilterObject | Effect | readonly LayerFilter[];

export type LayerOutlineStyle = "solid" | "dashed" | "dotted" | "none" | "hidden";

export type LayerOutline = {
  readonly color?: string;
  readonly width?: number;
  readonly offset?: number;
  readonly style?: LayerOutlineStyle;
};

export type LayerBlendMode =
  | "normal"
  | "multiply"
  | "screen"
  | "overlay"
  | "darken"
  | "lighten"
  | "color-dodge"
  | "color-burn"
  | "hard-light"
  | "soft-light"
  | "difference"
  | "exclusion"
  | "hue"
  | "saturation"
  | "color"
  | "luminosity"
  | "plus-darker"
  | "plus-lighter";

export type LayerProps = {
  readonly clip?: LayerClip;
  readonly matte?: LayerMatte;
  readonly filters?: LayerFilters;
  readonly outline?: LayerOutline;
  readonly blend?: LayerBlendMode;
  readonly opacity?: number | AnimatedNode;
  readonly style?: ViewStyle;
  readonly children?: JSX.Element;
};

type BoxSize = { readonly width: number; readonly height: number };

type ClipKindMode = "none" | "css-inset" | "css-ellipse" | "shader-ellipse" | "shader-path";

type MatteBranch =
  | { readonly kind: "none" }
  | { readonly kind: "css-mask" }
  | {
      readonly kind: "shader-element";
      readonly element: JSX.Element;
      readonly mode: LayerMatteMode;
      readonly invert: boolean;
    }
  | { readonly kind: "shader-gradient" }
  | { readonly kind: "shader-image" };

type FilterBranch = "none" | "css" | "effects";

const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, right: 0, bottom: 0 };

const STRETCH: ViewStyle = { flexGrow: 1, flexShrink: 1, alignSelf: "stretch" };

const MATTE_STACK_STYLE: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "200%" };

const MATTE_CONTENT_SLOT: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "50%", overflow: "hidden" };

const MATTE_MASK_SLOT: ViewStyle = { position: "absolute", left: 0, top: "50%", width: "100%", height: "50%", overflow: "hidden" };

const MAX_PATH_SEGMENTS = 240;

const BLEND_MODES = new Set<string>([
  "normal",
  "multiply",
  "screen",
  "overlay",
  "darken",
  "lighten",
  "color-dodge",
  "color-burn",
  "hard-light",
  "soft-light",
  "difference",
  "exclusion",
  "hue",
  "saturation",
  "color",
  "luminosity",
  "plus-darker",
  "plus-lighter",
]);

const OUTLINE_STYLES = new Set<string>(["solid", "dashed", "dotted", "none", "hidden"]);

const IMAGE_FITS = new Set<string>(["fill", "contain", "cover", "none", "scale-down"]);

const CSS_FILTER_NAMES = new Set<string>([
  "blur",
  "brightness",
  "contrast",
  "grayscale",
  "hue-rotate",
  "invert",
  "opacity",
  "saturate",
  "sepia",
  "drop-shadow",
]);

const FILTER_OBJECT_KEYS = new Set<string>([
  "blur",
  "brightness",
  "contrast",
  "saturate",
  "grayscale",
  "sepia",
  "invert",
  "opacity",
  "hueRotate",
  "dropShadow",
]);

const PLACEMENT_KEYS = new Set<keyof ViewStyle>([
  "position",
  "left",
  "top",
  "right",
  "bottom",
  "start",
  "end",
  "width",
  "height",
  "minWidth",
  "minHeight",
  "maxWidth",
  "maxHeight",
  "aspectRatio",
  "flex",
  "flexGrow",
  "flexShrink",
  "flexBasis",
  "alignSelf",
  "justifySelf",
  "gridColumn",
  "gridColumnStart",
  "gridColumnEnd",
  "gridRow",
  "gridRowStart",
  "gridRowEnd",
  "margin",
  "marginHorizontal",
  "marginVertical",
  "marginTop",
  "marginRight",
  "marginBottom",
  "marginLeft",
  "marginStart",
  "marginEnd",
]);

const RADIUS_KEYS = new Set<keyof ViewStyle>([
  "borderRadius",
  "borderTopLeftRadius",
  "borderTopRightRadius",
  "borderBottomRightRadius",
  "borderBottomLeftRadius",
  "borderTopStartRadius",
  "borderTopEndRadius",
  "borderBottomEndRadius",
  "borderBottomStartRadius",
  "borderCurve",
]);

const OUTER_KEYS = new Set<keyof ViewStyle>([
  ...PLACEMENT_KEYS,
  ...RADIUS_KEYS,
  "boxSizing",
  "direction",
  "zIndex",
  "visibility",
  "pointerEvents",
  "userSelect",
  "cursor",
  "transform",
  "transformOrigin",
  "translate",
  "rotate",
  "scale",
  "backfaceVisibility",
  "opacity",
  "mixBlendMode",
  "outlineWidth",
  "outlineColor",
  "outlineStyle",
  "outlineOffset",
]);

const PATH_CLIP_SOURCE = String.raw`
struct Uniforms {
  segments: array<vec4f, 240>,
  box: vec2f,
  count: u32,
  rule: u32,
  feather: f32,
  has_box: u32,
}

fn shade(uv: vec2f) -> vec4f {
  let active_box = select(nsh.size, uniforms.box, uniforms.has_box != 0u);
  let p = uv * active_box;
  let px_scale = nsh.size.x / max(active_box.x, 1.0e-6) * nsh.scale;
  var nearest = 1.0e9;
  var winding: i32 = 0;
  var crossings: u32 = 0u;
  for (var i = 0u; i < uniforms.count; i++) {
    let seg = uniforms.segments[i];
    let a = seg.xy;
    let b = seg.zw;
    let e = b - a;
    let w = p - a;
    let t = clamp(dot(w, e) / max(dot(e, e), 1.0e-12), 0.0, 1.0);
    nearest = min(nearest, length(w - e * t));
    if ((a.y <= p.y && b.y > p.y) || (a.y > p.y && b.y <= p.y)) {
      let cross_x = a.x + (p.y - a.y) * e.x / e.y;
      if (p.x < cross_x) {
        if (a.y <= p.y) {
          winding += 1;
        } else {
          winding -= 1;
        }
        crossings += 1u;
      }
    }
  }
  let inside = select(winding != 0, (crossings & 1u) != 0u, uniforms.rule == 1u);
  let sd = select(-nearest, nearest, inside);
  var coverage = clamp(0.5 + sd * px_scale, 0.0, 1.0);
  if (uniforms.feather > 0.0) {
    coverage = smoothstep(-uniforms.feather, uniforms.feather, sd);
  }
  let c = sample_content(uv);
  return vec4f(c.rgb, c.a * coverage);
}
`;

const ELLIPSE_CLIP_SOURCE = String.raw`
struct Uniforms {
  center: vec2f,
  radii: vec2f,
  box: vec2f,
  feather: f32,
  has_box: u32,
}

fn shade(uv: vec2f) -> vec4f {
  let active_box = select(nsh.size, uniforms.box, uniforms.has_box != 0u);
  let p = uv * active_box;
  let r = max(uniforms.radii, vec2f(1.0e-5));
  let q = (p - uniforms.center) / r;
  let len_q = length(q);
  var sd = (1.0 - len_q) * min(r.x, r.y);
  if (len_q > 1.0e-5) {
    let grad = q / (len_q * r);
    sd = (1.0 - len_q) / max(length(grad), 1.0e-6);
  }
  if (uniforms.radii.x <= 0.0 || uniforms.radii.y <= 0.0) {
    return vec4f(0.0);
  }
  let px_scale = nsh.size.x / max(active_box.x, 1.0e-6) * nsh.scale;
  var coverage = clamp(0.5 + sd * px_scale, 0.0, 1.0);
  if (uniforms.feather > 0.0) {
    coverage = smoothstep(-uniforms.feather, uniforms.feather, sd);
  }
  let c = sample_content(uv);
  return vec4f(c.rgb, c.a * coverage);
}
`;

const MATTE_SOURCE = String.raw`
struct Uniforms {
  mode: u32,
  invert: u32,
}

fn shade(uv: vec2f) -> vec4f {
  if (uv.y >= 0.5) {
    return vec4f(0.0);
  }
  let tex_h = max(nsh.size.y * nsh.scale, 2.0);
  let eps_y = 0.5 / tex_h;
  let src_uv = vec2f(uv.x, clamp(uv.y, eps_y, 0.5 - eps_y));
  let mask_uv = vec2f(uv.x, clamp(uv.y + 0.5, 0.5 + eps_y, 1.0 - eps_y));
  let src = sample_content(src_uv);
  let mask = sample_content(mask_uv);
  let luma = dot(mask.rgb, vec3f(0.2126, 0.7152, 0.0722)) * mask.a;
  var factor = select(mask.a, luma, uniforms.mode == 1u);
  if (uniforms.invert != 0u) {
    factor = 1.0 - factor;
  }
  return vec4f(src.rgb, src.a * clamp(factor, 0.0, 1.0));
}
`;

function finite(label: string, value: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`<Layer>: ${label} must be a finite number, got ${String(value)}`);
  }
  return value;
}

function nonNegative(label: string, value: number): number {
  finite(label, value);
  if (value < 0) {
    throw new Error(`<Layer>: ${label} must not be below 0, got ${value}`);
  }
  return value;
}

function positive(label: string, value: number): number {
  finite(label, value);
  if (value <= 0) {
    throw new Error(`<Layer>: ${label} must be above 0, got ${value}`);
  }
  return value;
}

function unit(label: string, value: number): number {
  finite(label, value);
  if (value < 0 || value > 1) {
    throw new Error(`<Layer>: ${label} must be from 0 to 1, got ${value}`);
  }
  return value;
}

function boxTuple(label: string, value: readonly [number, number]): [number, number] {
  if (!Array.isArray(value) || value.length !== 2) {
    throw new Error(`<Layer>: ${label} must be [width, height], got ${String(value)}`);
  }
  return [positive(`${label}[0]`, value[0]), positive(`${label}[1]`, value[1])];
}

function colorString(label: string, value: string): string {
  if (typeof value !== "string" || value.trim() === "") {
    throw new Error(`<Layer>: ${label} must be a CSS color string, got ${String(value)}`);
  }
  return value.trim();
}

function clipLength(label: string, value: LayerClipLength | undefined, fallback: string): string {
  if (value === undefined) return fallback;
  if (typeof value === "number") return `${finite(label, value)}px`;
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (/^[+-]?(?:\d+\.?\d*|\.\d+)(?:%|px)?$/.test(trimmed)) return trimmed;
  }
  throw new Error(`<Layer>: ${label} must be a finite number, "Npx" or "N%", got ${String(value)}`);
}

function roundClause(radius: number | readonly [number, number, number, number] | undefined): string {
  if (radius === undefined) return "";
  if (typeof radius === "number") return ` round ${nonNegative("clip radius", radius)}px`;
  if (!Array.isArray(radius) || radius.length !== 4) {
    throw new Error(`<Layer>: clip radius must be a number or [tl, tr, br, bl], got ${String(radius)}`);
  }
  const vals = radius.map((item, idx) => `${nonNegative(`clip radius[${idx}]`, item)}px`);
  return ` round ${vals.join(" ")}`;
}

function parseDimensionScalar(value: unknown, reference: number): number | undefined {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value !== "string") return undefined;
  const trimmed = value.trim();
  const pxMatch = /^([+-]?(?:\d+\.?\d*|\.\d+))px$/.exec(trimmed);
  if (pxMatch !== null) return Number(pxMatch[1]);
  const pctMatch = /^([+-]?(?:\d+\.?\d*|\.\d+))%$/.exec(trimmed);
  if (pctMatch !== null) return (Number(pctMatch[1]) / 100) * reference;
  return undefined;
}

function hasPlacement(style: ViewStyle | undefined): boolean {
  if (style === undefined) return false;
  for (const key of Object.keys(style) as (keyof ViewStyle)[]) {
    if (style[key] !== undefined && PLACEMENT_KEYS.has(key)) return true;
  }
  return false;
}

function staticBox(style: ViewStyle | undefined, fallback: BoxSize): BoxSize {
  if (style === undefined || !hasPlacement(style)) return fallback;
  let width = parseDimensionScalar(style.width, fallback.width);
  if (width === undefined) {
    const left = parseDimensionScalar(style.left, fallback.width);
    const right = parseDimensionScalar(style.right, fallback.width);
    if (left !== undefined && right !== undefined) width = Math.max(0, fallback.width - left - right);
  }
  let height = parseDimensionScalar(style.height, fallback.height);
  if (height === undefined) {
    const top = parseDimensionScalar(style.top, fallback.height);
    const bottom = parseDimensionScalar(style.bottom, fallback.height);
    if (top !== undefined && bottom !== undefined) height = Math.max(0, fallback.height - top - bottom);
  }
  return { width: width ?? fallback.width, height: height ?? fallback.height };
}

function hasInnerStyle(style: ViewStyle | undefined): boolean {
  if (style === undefined) return false;
  for (const key of Object.keys(style) as (keyof ViewStyle)[]) {
    if (style[key] !== undefined && !OUTER_KEYS.has(key)) return true;
  }
  return false;
}

function splitOuterStyle(style: ViewStyle | undefined, fillByDefault: boolean): ViewStyle {
  const out: Record<string, unknown> = fillByDefault ? { ...FILL } : {};
  if (style === undefined) return out as ViewStyle;
  for (const key of Object.keys(style) as (keyof ViewStyle)[]) {
    const value = style[key];
    if (value !== undefined && OUTER_KEYS.has(key)) {
      out[key] = value;
    }
  }
  return out as ViewStyle;
}

function splitInnerStyle(style: ViewStyle | undefined): ViewStyle {
  const out: Record<string, unknown> = { ...STRETCH };
  if (style === undefined) return out as ViewStyle;
  for (const key of Object.keys(style) as (keyof ViewStyle)[]) {
    const value = style[key];
    if (value !== undefined && !OUTER_KEYS.has(key)) {
      out[key] = value;
    }
  }
  for (const key of RADIUS_KEYS) {
    const value = style[key];
    if (value !== undefined) out[key] = value;
  }
  return out as ViewStyle;
}

function isGradientString(value: string): boolean {
  const trimmed = value.trim().toLowerCase();
  return (
    trimmed === "none" ||
    trimmed.startsWith("linear-gradient(") ||
    trimmed.startsWith("radial-gradient(") ||
    trimmed.startsWith("conic-gradient(")
  );
}

function clipModeOf(clip: LayerClip | undefined): ClipKindMode {
  if (clip === undefined) return "none";
  if (typeof clip === "string") {
    const trimmed = clip.trim().toLowerCase();
    if (trimmed === "none" || trimmed.startsWith("inset(")) return "css-inset";
    return "shader-path";
  }
  if (Array.isArray(clip)) return "shader-path";
  switch (clip.kind) {
    case "inset":
    case "rect":
      return "css-inset";
    case "circle":
      return clip.feather !== undefined && nonNegative("clip feather", clip.feather) > 0
        ? "shader-ellipse"
        : "css-inset";
    case "ellipse":
      return clip.feather !== undefined && nonNegative("clip feather", clip.feather) > 0
        ? "shader-ellipse"
        : "css-ellipse";
    case "path":
      return "shader-path";
    default:
      throw new Error(`<Layer>: unknown clip kind "${String((clip as { kind?: unknown }).kind)}"`);
  }
}

function resolveInsetClipPath(clip: LayerClip | undefined, expected: ClipKindMode, box: BoxSize): string {
  const actual = clipModeOf(clip);
  if (actual !== expected) {
    throw new Error(`<Layer>: clip mode changed from ${expected} to ${actual} after mount`);
  }
  if (clip === undefined) return "none";
  if (typeof clip === "string") {
    const trimmed = clip.trim();
    if (trimmed.toLowerCase() === "none") return "none";
    if (!/^inset\s*\([^)]*\)$/i.test(trimmed)) {
      throw new Error(`<Layer>: invalid CSS inset clipPath "${clip}"`);
    }
    return trimmed;
  }
  if (Array.isArray(clip)) {
    throw new Error("<Layer>: clip mode changed from css-inset to shader-path after mount");
  }
  if (clip.kind === "inset") {
    const top = clipLength("clip top", clip.top, "0px");
    const right = clipLength("clip right", clip.right, "0px");
    const bottom = clipLength("clip bottom", clip.bottom, "0px");
    const left = clipLength("clip left", clip.left, "0px");
    return `inset(${top} ${right} ${bottom} ${left}${roundClause(clip.radius)})`;
  }
  if (clip.kind === "rect") {
    const x = finite("clip x", clip.x);
    const y = finite("clip y", clip.y);
    const w = nonNegative("clip width", clip.width);
    const h = nonNegative("clip height", clip.height);
    const [bx, by] = clip.box === undefined ? [box.width, box.height] : boxTuple("clip box", clip.box);
    if (bx <= 0 || by <= 0 || w === 0 || h === 0) return "inset(50%)";
    const right = bx - (x + w);
    const bottom = by - (y + h);
    return `inset(${y}px ${right}px ${bottom}px ${x}px${roundClause(clip.radius)})`;
  }
  if (clip.kind === "circle") {
    const radius = nonNegative("clip radius", clip.radius);
    if (clip.feather !== undefined) nonNegative("clip feather", clip.feather);
    const [bx, by] = clip.box === undefined ? [box.width, box.height] : boxTuple("clip box", clip.box);
    if (bx <= 0 || by <= 0 || radius === 0) return "inset(50%)";
    const cx = clip.cx === undefined ? bx / 2 : finite("clip cx", clip.cx);
    const cy = clip.cy === undefined ? by / 2 : finite("clip cy", clip.cy);
    const top = cy - radius;
    const left = cx - radius;
    const right = bx - (cx + radius);
    const bottom = by - (cy + radius);
    return `inset(${top}px ${right}px ${bottom}px ${left}px round ${radius}px)`;
  }
  throw new Error(`<Layer>: expected inset, rect or circle clip, got ${clip.kind}`);
}

function ellipseParams(clip: LayerClip | undefined, box: BoxSize): {
  cx: number;
  cy: number;
  rx: number;
  ry: number;
  bx: number;
  by: number;
  feather: number;
  hasBox: boolean;
} {
  if (clip === undefined || typeof clip === "string" || Array.isArray(clip)) {
    throw new Error("<Layer>: clip mode changed after mount; expected ellipse or feathered circle");
  }
  const hasBox = clip.box !== undefined;
  const [bx, by] = hasBox && clip.box !== undefined ? boxTuple("clip box", clip.box) : [box.width, box.height];
  if (clip.kind === "ellipse") {
    const rx = nonNegative("clip rx", clip.rx);
    const ry = nonNegative("clip ry", clip.ry);
    const feather = clip.feather === undefined ? 0 : nonNegative("clip feather", clip.feather);
    const cx = clip.cx === undefined ? bx / 2 : finite("clip cx", clip.cx);
    const cy = clip.cy === undefined ? by / 2 : finite("clip cy", clip.cy);
    return { cx, cy, rx, ry, bx, by, feather, hasBox };
  }
  if (clip.kind === "circle") {
    const radius = nonNegative("clip radius", clip.radius);
    const feather = clip.feather === undefined ? 0 : nonNegative("clip feather", clip.feather);
    const cx = clip.cx === undefined ? bx / 2 : finite("clip cx", clip.cx);
    const cy = clip.cy === undefined ? by / 2 : finite("clip cy", clip.cy);
    return { cx, cy, rx: radius, ry: radius, bx, by, feather, hasBox };
  }
  throw new Error(`<Layer>: clip mode changed to ${clip.kind} after mount`);
}

function ellipseOuterStyle(clip: LayerClip | undefined, box: BoxSize): ViewStyle {
  if (clipModeOf(clip) !== "css-ellipse") {
    throw new Error("<Layer>: clip mode changed from css-ellipse after mount");
  }
  const { cx, cy, rx, ry } = ellipseParams(clip, box);
  if (rx <= 0 || ry <= 0) {
    return { position: "absolute", left: 0, top: 0, width: 0, height: 0, overflow: "hidden" };
  }
  return {
    position: "absolute",
    left: cx - rx,
    top: cy - ry,
    width: 2 * rx,
    height: 2 * rx,
    borderRadius: rx,
    overflow: "hidden",
    transformOrigin: "0px 0px",
    transform: [{ scaleY: ry / rx }],
  };
}

function ellipseInnerStyle(clip: LayerClip | undefined, box: BoxSize): ViewStyle {
  const { cx, cy, rx, ry, bx, by } = ellipseParams(clip, box);
  if (rx <= 0 || ry <= 0) {
    return { position: "absolute", left: 0, top: 0, width: bx, height: by };
  }
  return {
    position: "absolute",
    left: 0,
    top: 0,
    width: bx,
    height: by,
    transformOrigin: "0px 0px",
    transform: [{ scaleY: rx / ry }, { translateX: -(cx - rx) }, { translateY: -(cy - ry) }],
  };
}

function ellipseShaderUniforms(clip: LayerClip | undefined, box: BoxSize): Record<string, unknown> {
  if (clipModeOf(clip) !== "shader-ellipse") {
    throw new Error("<Layer>: clip mode changed from shader-ellipse after mount");
  }
  const { cx, cy, rx, ry, bx, by, feather, hasBox } = ellipseParams(clip, box);
  return {
    center: [cx, cy],
    radii: [rx, ry],
    box: [bx, by],
    feather,
    has_box: hasBox ? 1 : 0,
  };
}

function cubicChordDeviation(x0: number, y0: number, curve: PathCurve): number {
  const [c1x, c1y, c2x, c2y, x3, y3] = curve;
  const dx = x3 - x0;
  const dy = y3 - y0;
  const len = Math.hypot(dx, dy);
  if (len <= 1e-6) {
    return Math.max(Math.hypot(c1x - x0, c1y - y0), Math.hypot(c2x - x0, c2y - y0));
  }
  const d1 = Math.abs((c1x - x0) * dy - (c1y - y0) * dx) / len;
  const d2 = Math.abs((c2x - x0) * dy - (c2y - y0) * dx) / len;
  return Math.max(d1, d2);
}

function flattenCubicSegments(
  x0: number,
  y0: number,
  curve: PathCurve,
  tolerance: number,
  maxSteps: number,
  out: number[][],
): void {
  const [c1x, c1y, c2x, c2y, x3, y3] = curve;
  const dev = cubicChordDeviation(x0, y0, curve);
  const hull = Math.hypot(c1x - x0, c1y - y0) + Math.hypot(c2x - c1x, c2y - c1y) + Math.hypot(x3 - c2x, y3 - c2y);
  const steps = dev <= tolerance ? 1 : Math.min(maxSteps, Math.max(2, Math.ceil(hull / Math.max(tolerance * 16, 4))));
  let px = x0;
  let py = y0;
  for (let s = 1; s <= steps; s++) {
    const t = s / steps;
    const u = 1 - t;
    const nx =
      s === steps
        ? x3
        : u * u * u * x0 + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * x3;
    const ny =
      s === steps
        ? y3
        : u * u * u * y0 + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * y3;
    if (Math.hypot(nx - px, ny - py) > 1e-6) {
      out.push([px, py, nx, ny]);
      px = nx;
      py = ny;
    }
  }
}

function pathSegmentsOf(data: PathData): number[][] {
  for (const [tolerance, maxSteps] of [
    [0.15, 16],
    [0.75, 8],
    [2.5, 4],
  ] as const) {
    const segments: number[][] = [];
    for (const sub of data) {
      let x = sub.x;
      let y = sub.y;
      for (const curve of sub.curves) {
        flattenCubicSegments(x, y, curve, tolerance, maxSteps, segments);
        x = curve[4];
        y = curve[5];
      }
      if (Math.hypot(sub.x - x, sub.y - y) > 1e-6) {
        segments.push([x, y, sub.x, sub.y]);
      }
    }
    if (segments.length <= MAX_PATH_SEGMENTS) return segments;
  }
  throw new Error(`<Layer>: clip path exceeds ${MAX_PATH_SEGMENTS} flattened segments; simplify it`);
}

function pathShaderUniforms(clip: LayerClip | undefined): Record<string, unknown> {
  if (clipModeOf(clip) !== "shader-path" || clip === undefined) {
    throw new Error("<Layer>: clip mode changed from shader-path after mount");
  }
  let input: PathInput;
  let fillRule: "nonzero" | "evenodd" = "nonzero";
  let feather = 0;
  let hasBox = false;
  let box: [number, number] = [1, 1];
  if (typeof clip === "string" || Array.isArray(clip)) {
    input = clip;
  } else if (clip.kind === "path") {
    input = clip.d;
    fillRule = clip.fillRule ?? "nonzero";
    if (fillRule !== "nonzero" && fillRule !== "evenodd") {
      throw new Error(`<Layer>: clip fillRule must be "nonzero" or "evenodd", got ${String(fillRule)}`);
    }
    feather = clip.feather === undefined ? 0 : nonNegative("clip feather", clip.feather);
    if (clip.box !== undefined) {
      hasBox = true;
      box = boxTuple("clip box", clip.box);
    }
  } else {
    throw new Error(`<Layer>: clip mode changed to ${clip.kind} after mount`);
  }
  const data = typeof input === "string" ? parsePath(input) : input;
  const segments = pathSegmentsOf(data);
  if (segments.length === 0) {
    throw new Error("<Layer>: clip path has no closed outline segments");
  }
  return {
    segments,
    box,
    count: segments.length,
    rule: fillRule === "evenodd" ? 1 : 0,
    feather,
    has_box: hasBox ? 1 : 0,
  };
}

function isImageAsset(value: unknown): value is ImageAsset {
  return (
    typeof value === "object" &&
    value !== null &&
    "url" in value &&
    typeof (value as { url: unknown }).url === "string" &&
    !("animateLayout" in value)
  );
}

function matteModeCode(mode: LayerMatteMode | undefined): number {
  const resolved = mode ?? "alpha";
  if (resolved === "alpha") return 0;
  if (resolved === "luminance" || resolved === "luma") return 1;
  throw new Error(`<Layer>: matte mode must be "alpha", "luminance" or "luma", got ${String(resolved)}`);
}

function validateImageFit(fit: LayerImageFit | undefined): LayerImageFit {
  const resolved = fit ?? "fill";
  if (!IMAGE_FITS.has(resolved)) {
    throw new Error(`<Layer>: matte fit must be fill, contain, cover, none or scale-down, got ${String(fit)}`);
  }
  return resolved;
}

function isMatteConfigObject(value: unknown): value is LayerMatteObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  if ("animateLayout" in value) return false;
  return "element" in value || "src" in value || "gradient" in value;
}

function matteBranchOf(matte: LayerMatte | undefined): MatteBranch {
  if (matte === undefined || matte === null || matte === false) return { kind: "none" };
  if (typeof matte === "string") {
    const trimmed = matte.trim();
    if (trimmed === "") throw new Error("<Layer>: matte cannot be an empty string");
    return isGradientString(trimmed) ? { kind: "css-mask" } : { kind: "shader-image" };
  }
  if (isImageAsset(matte)) {
    return { kind: "shader-image" };
  }
  if (isMatteConfigObject(matte)) {
    matteModeCode(matte.mode);
    if ("element" in matte) {
      return {
        kind: "shader-element",
        element: matte.element,
        mode: matte.mode ?? "alpha",
        invert: Boolean(matte.invert),
      };
    }
    if ("gradient" in matte) {
      if (typeof matte.gradient !== "string" || !isGradientString(matte.gradient)) {
        throw new Error(`<Layer>: matte gradient must be a CSS gradient string, got ${String(matte.gradient)}`);
      }
      if ((matte.mode ?? "alpha") === "alpha" && !matte.invert) return { kind: "css-mask" };
      return { kind: "shader-gradient" };
    }
    if ("src" in matte) {
      validateImageFit(matte.fit);
      return { kind: "shader-image" };
    }
  }
  return { kind: "shader-element", element: matte as JSX.Element, mode: "alpha", invert: false };
}

function resolveMaskImage(matte: LayerMatte | undefined): string {
  if (typeof matte === "string") {
    const trimmed = matte.trim();
    if (!isGradientString(trimmed)) {
      throw new Error("<Layer>: matte switched from gradient to non-gradient string after mount");
    }
    return trimmed;
  }
  if (isMatteConfigObject(matte) && "gradient" in matte) {
    if (!isGradientString(matte.gradient)) {
      throw new Error(`<Layer>: matte gradient must be a CSS gradient string, got ${String(matte.gradient)}`);
    }
    if ((matte.mode ?? "alpha") !== "alpha" || matte.invert) {
      throw new Error("<Layer>: matte cannot switch to luminance or inverted mode after mount");
    }
    return matte.gradient.trim();
  }
  throw new Error("<Layer>: matte mode changed after mount");
}

function resolveMatteUniforms(matte: LayerMatte | undefined, branch: MatteBranch): Record<string, number> {
  if (branch.kind === "shader-element") {
    return { mode: matteModeCode(branch.mode), invert: branch.invert ? 1 : 0 };
  }
  if (typeof matte === "string" || isImageAsset(matte)) {
    return { mode: 0, invert: 0 };
  }
  if (isMatteConfigObject(matte) && !("element" in matte)) {
    return { mode: matteModeCode(matte.mode), invert: matte.invert ? 1 : 0 };
  }
  throw new Error("<Layer>: matte mode changed after mount");
}

function resolveMatteSrc(matte: LayerMatte | undefined): string {
  if (typeof matte === "string") {
    const trimmed = matte.trim();
    if (trimmed === "" || isGradientString(trimmed)) {
      throw new Error("<Layer>: matte image src changed to non-image string after mount");
    }
    return trimmed;
  }
  if (isImageAsset(matte)) return matte.url;
  if (isMatteConfigObject(matte) && "src" in matte) {
    if (typeof matte.src === "string") {
      if (matte.src.trim() === "") throw new Error("<Layer>: matte src cannot be empty");
      return matte.src;
    }
    if (isImageAsset(matte.src)) return matte.src.url;
  }
  throw new Error("<Layer>: matte image source changed after mount");
}

function resolveMatteFit(matte: LayerMatte | undefined): LayerImageFit {
  if (isMatteConfigObject(matte) && "src" in matte) return validateImageFit(matte.fit);
  return "fill";
}

function resolveMatteGradient(matte: LayerMatte | undefined): string {
  if (isMatteConfigObject(matte) && "gradient" in matte) {
    if (typeof matte.gradient !== "string" || !isGradientString(matte.gradient)) {
      throw new Error(`<Layer>: matte gradient must be a CSS gradient string, got ${String(matte.gradient)}`);
    }
    return matte.gradient.trim();
  }
  throw new Error("<Layer>: matte gradient changed after mount");
}

function validateCssFilterString(raw: string): string {
  const trimmed = raw.trim();
  if (trimmed === "" || trimmed === "none") return "none";
  let cursor = 0;
  const parts: string[] = [];
  while (cursor < trimmed.length) {
    while (cursor < trimmed.length && /\s/.test(trimmed[cursor])) cursor++;
    if (cursor >= trimmed.length) break;
    const rest = trimmed.slice(cursor);
    const match = /^([a-z-]+)\s*\(/.exec(rest);
    if (match === null) {
      throw new Error(`<Layer>: invalid CSS filter near "${rest}"`);
    }
    const name = match[1];
    if (!CSS_FILTER_NAMES.has(name)) {
      throw new Error(`<Layer>: unsupported CSS filter "${name}" in "${raw}"`);
    }
    let depth = 0;
    let end = cursor + match[0].length - 1;
    for (; end < trimmed.length; end++) {
      const ch = trimmed[end];
      if (ch === "(") depth++;
      else if (ch === ")") {
        depth--;
        if (depth === 0) {
          end++;
          break;
        }
      }
    }
    if (depth !== 0) {
      throw new Error(`<Layer>: unclosed "(" in filter "${raw}"`);
    }
    parts.push(`${name}${trimmed.slice(cursor + match[1].length, end).replace(/^\s+/, "")}`);
    cursor = end;
  }
  return parts.length === 0 ? "none" : parts.join(" ");
}

function dropShadowCss(value: LayerDropShadow | string): string {
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (trimmed === "") throw new Error("<Layer>: dropShadow string cannot be empty");
    return `drop-shadow(${trimmed})`;
  }
  if (typeof value !== "object" || value === null) {
    throw new Error(`<Layer>: dropShadow must be an object or string, got ${String(value)}`);
  }
  const x = finite("dropShadow x", value.x);
  const y = finite("dropShadow y", value.y);
  const blur = value.blur === undefined ? 0 : nonNegative("dropShadow blur", value.blur);
  const color = value.color === undefined ? "" : ` ${colorString("dropShadow color", value.color)}`;
  return `drop-shadow(${x}px ${y}px ${blur}px${color})`;
}

function filterObjectToCssList(obj: LayerFilterObject): string[] {
  const out: string[] = [];
  for (const key of Object.keys(obj)) {
    if (!FILTER_OBJECT_KEYS.has(key)) {
      throw new Error(`<Layer>: unknown filter key "${key}"`);
    }
    const raw = (obj as Record<string, unknown>)[key];
    if (raw === undefined) continue;
    switch (key) {
      case "blur":
        out.push(`blur(${nonNegative("filter blur", raw as number)}px)`);
        break;
      case "brightness":
        out.push(`brightness(${nonNegative("filter brightness", raw as number)})`);
        break;
      case "contrast":
        out.push(`contrast(${nonNegative("filter contrast", raw as number)})`);
        break;
      case "saturate":
        out.push(`saturate(${nonNegative("filter saturate", raw as number)})`);
        break;
      case "grayscale":
        out.push(`grayscale(${unit("filter grayscale", raw as number)})`);
        break;
      case "sepia":
        out.push(`sepia(${unit("filter sepia", raw as number)})`);
        break;
      case "invert":
        out.push(`invert(${unit("filter invert", raw as number)})`);
        break;
      case "opacity":
        out.push(`opacity(${unit("filter opacity", raw as number)})`);
        break;
      case "hueRotate":
        out.push(`hue-rotate(${finite("filter hueRotate", raw as number)}deg)`);
        break;
      case "dropShadow":
        out.push(dropShadowCss(raw as LayerDropShadow | string));
        break;
    }
  }
  return out;
}

function isEffectObject(value: unknown): value is Effect {
  return typeof value === "object" && value !== null && Array.isArray((value as { steps?: unknown }).steps);
}

function normalizeFilterSteps(filters: LayerFilters | undefined): EffectStep[] {
  if (filters === undefined) return [];
  const list = Array.isArray(filters) ? filters : [filters];
  const steps: EffectStep[] = [];
  for (const item of list) {
    if (item === undefined || item === null) continue;
    if (typeof item === "string") {
      const css = validateCssFilterString(item);
      if (css !== "none") steps.push({ kind: "css", filter: css });
    } else if (isEffectObject(item)) {
      steps.push(...item.steps);
    } else if (typeof item === "object") {
      for (const css of filterObjectToCssList(item as LayerFilterObject)) {
        steps.push({ kind: "css", filter: css });
      }
    } else {
      throw new Error(`<Layer>: filter entry must be a string, object or Effect, got ${String(item)}`);
    }
  }
  return steps;
}

function filterBranchOf(filters: LayerFilters | undefined): FilterBranch {
  if (filters === undefined) return "none";
  const steps = normalizeFilterSteps(filters);
  if (steps.some((step) => step.kind !== "css")) return "effects";
  return "css";
}

function resolveCssFilterString(filters: LayerFilters | undefined): string {
  const steps = normalizeFilterSteps(filters);
  if (steps.some((step) => step.kind !== "css")) {
    throw new Error("<Layer>: filters cannot add WGSL effects after mount");
  }
  const parts = steps.map((step) => (step as Extract<EffectStep, { kind: "css" }>).filter);
  return parts.length === 0 ? "none" : parts.join(" ");
}

function resolveEffectChain(filters: LayerFilters | undefined): Effect[] {
  return normalizeFilterSteps(filters).map((step) => ({ steps: [step] }));
}

function resolveOutline(outline: LayerOutline | undefined): {
  outlineWidth: number;
  outlineStyle: LayerOutlineStyle;
  outlineColor?: string;
  outlineOffset?: number;
} | null {
  if (outline === undefined) return null;
  if (typeof outline !== "object" || outline === null) {
    throw new Error(`<Layer>: outline must be an object, got ${String(outline)}`);
  }
  const style = outline.style ?? "solid";
  if (!OUTLINE_STYLES.has(style)) {
    throw new Error(`<Layer>: outline style must be solid, dashed, dotted, none or hidden, got ${String(style)}`);
  }
  const width = outline.width === undefined ? 1 : nonNegative("outline width", outline.width);
  const offset = outline.offset === undefined ? undefined : finite("outline offset", outline.offset);
  const color = outline.color === undefined ? undefined : colorString("outline color", outline.color);
  return {
    outlineWidth: width,
    outlineStyle: style,
    ...(color !== undefined ? { outlineColor: color } : {}),
    ...(offset !== undefined ? { outlineOffset: offset } : {}),
  };
}

function resolveBlend(blend: LayerBlendMode | undefined, fallback: LayerBlendMode | undefined): LayerBlendMode | undefined {
  const chosen = blend ?? fallback;
  if (chosen === undefined) return undefined;
  if (typeof chosen !== "string" || !BLEND_MODES.has(chosen)) {
    throw new Error(`<Layer>: blend must be a valid CSS blend mode, got ${String(chosen)}`);
  }
  return chosen;
}

function resolveOpacity(
  opacity: number | AnimatedNode | undefined,
  fallback: ViewStyle["opacity"],
): number | AnimatedNode | undefined {
  const chosen = opacity ?? fallback;
  if (chosen === undefined) return undefined;
  if (typeof chosen === "number") {
    return finite("opacity", chosen);
  }
  return chosen;
}

export function Layer(props: LayerProps): JSX.Element {
  const config = ConfigContext();
  const initialClip = untracked(() => props.clip);
  const initialMatte = untracked(() => props.matte);
  const initialFilters = untracked(() => props.filters);
  const initialStyle = untracked(() => props.style);

  const clipMode = clipModeOf(initialClip);
  const matteBranch = matteBranchOf(initialMatte);
  const filterBranch = filterBranchOf(initialFilters);
  const fillByDefault = !hasPlacement(initialStyle);
  const wrapContent = clipMode !== "none" || matteBranch.kind !== "none" || filterBranch !== "none";
  const useInnerView = wrapContent && hasInnerStyle(initialStyle);

  const needsLayoutBox = clipMode === "css-inset" || clipMode === "css-ellipse" || clipMode === "shader-ellipse";
  const measured = needsLayoutBox ? signal<BoxSize | null>(null) : null;
  const fallbackBox: BoxSize = { width: config.width, height: config.height };
  const currentBox = (): BoxSize => measured?.() ?? staticBox(props.style, fallbackBox);
  let hadOutline = false;

  const applyCompositing = (base: ViewStyle): ViewStyle => {
    const out: Record<string, unknown> = { ...base };
    const opacity = resolveOpacity(props.opacity, base.opacity);
    if (opacity !== undefined) out.opacity = opacity;
    const blend = resolveBlend(props.blend, base.mixBlendMode as LayerBlendMode | undefined);
    if (blend !== undefined) out.mixBlendMode = blend;
    const outline = resolveOutline(props.outline);
    if (outline !== null) {
      hadOutline = true;
      Object.assign(out, outline);
    } else if (hadOutline && base.outlineWidth === undefined && base.outlineStyle === undefined) {
      out.outlineWidth = 0;
      out.outlineStyle = "none";
    }
    return out as ViewStyle;
  };

  if (!wrapContent) {
    const singleStyle = (): ViewStyle => {
      const style = props.style;
      const base: ViewStyle = fillByDefault ? { ...FILL, ...style } : { ...style };
      return applyCompositing(base);
    };
    return <View style={singleStyle()}>{props.children}</View>;
  }

  let content: JSX.Element = useInnerView ? <View style={splitInnerStyle(props.style)}>{props.children}</View> : props.children;

  if (clipMode === "css-inset") {
    content = <View style={{ ...STRETCH, clipPath: resolveInsetClipPath(props.clip, "css-inset", currentBox()) }}>{content}</View>;
  } else if (clipMode === "css-ellipse") {
    content = (
      <View style={{ ...STRETCH, overflow: "hidden" }}>
        <View style={ellipseOuterStyle(props.clip, currentBox())}>
          <View style={ellipseInnerStyle(props.clip, currentBox())}>{content}</View>
        </View>
      </View>
    );
  } else if (clipMode === "shader-ellipse") {
    content = (
      <ShaderEffect source={ELLIPSE_CLIP_SOURCE} uniforms={ellipseShaderUniforms(props.clip, currentBox())} style={STRETCH}>
        {content}
      </ShaderEffect>
    );
  } else if (clipMode === "shader-path") {
    content = (
      <ShaderEffect source={PATH_CLIP_SOURCE} uniforms={pathShaderUniforms(props.clip)} style={STRETCH}>
        {content}
      </ShaderEffect>
    );
  }

  if (matteBranch.kind === "css-mask") {
    content = <View style={{ ...STRETCH, maskImage: resolveMaskImage(props.matte) }}>{content}</View>;
  } else if (matteBranch.kind !== "none") {
    let maskNode: JSX.Element;
    if (matteBranch.kind === "shader-element") {
      maskNode = matteBranch.element;
    } else if (matteBranch.kind === "shader-gradient") {
      maskNode = <View style={{ ...FILL, backgroundImage: resolveMatteGradient(props.matte) }} />;
    } else {
      maskNode = (
        <Image
          src={resolveMatteSrc(props.matte)}
          style={{ width: "100%", height: "100%", objectFit: resolveMatteFit(props.matte) }}
        />
      );
    }
    content = (
      <View style={{ ...STRETCH, overflow: "hidden" }}>
        <ShaderEffect source={MATTE_SOURCE} uniforms={resolveMatteUniforms(props.matte, matteBranch)} style={MATTE_STACK_STYLE}>
          <View style={MATTE_CONTENT_SLOT}>{content}</View>
          <View style={MATTE_MASK_SLOT}>{maskNode}</View>
        </ShaderEffect>
      </View>
    );
  }

  if (filterBranch === "css") {
    content = <View style={{ ...STRETCH, filter: resolveCssFilterString(props.filters) }}>{content}</View>;
  } else if (filterBranch === "effects") {
    content = <Effects chain={resolveEffectChain(props.filters)} style={STRETCH}>{content}</Effects>;
  }

  const outerStyle = (): ViewStyle => applyCompositing(splitOuterStyle(props.style, fillByDefault));

  if (measured !== null) {
    return (
      <View
        onLayout={({ bounds }) => {
          const { width, height } = bounds.size;
          if (Number.isFinite(width) && Number.isFinite(height)) {
            measured.set({ width, height });
          }
        }}
        style={outerStyle()}
      >
        {content}
      </View>
    );
  }

  return <View style={outerStyle()}>{content}</View>;
}
