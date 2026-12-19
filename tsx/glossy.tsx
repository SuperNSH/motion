import { Text, View, type JSX, type TextStyle, type ViewStyle } from "nsh";

import { parseColor } from "./color-parse";
import { ConfigContext, isAudioPass } from "./host";
import { RuntimeShader, type RuntimeShaderUniforms } from "./runtime-shader";
import { measureTextUnits, type TextFont } from "./text";
import { useTheme } from "./styles";
import { styleOf, type StyleProp } from "./style";

export const jellyShapeKinds = [
  "circle",
  "roundedBox",
  "squircle",
  "ring",
  "pin",
  "sparkle",
  "capsule",
  "heart",
  "bag",
  "doc",
  "envelope",
] as const;

export type JellyShapeKind = (typeof jellyShapeKinds)[number];

export type JellyColorMode = "solid" | "gradient" | "polar" | "iridescent";

export type JellyPrimitive = {
  kind: JellyShapeKind;
  x?: number;
  y?: number;
  size?: number | readonly [number, number];
};

export type JellyShape = JellyShapeKind | { readonly kind: JellyShapeKind; readonly shapes?: readonly JellyPrimitive[] };

const MAX_PRIMITIVES = 4;
const MAX_COLORS = 4;
const COLOR_MODES: readonly JellyColorMode[] = ["solid", "gradient", "polar", "iridescent"];
const RADIANS = Math.PI / 180;

const DEFAULT_SIZES: Record<JellyShapeKind, readonly [number, number]> = {
  circle: [0.78, 0.78],
  roundedBox: [0.8, 0.62],
  squircle: [0.78, 0.78],
  ring: [0.74, 0.74],
  pin: [0.66, 0.86],
  sparkle: [0.78, 0.78],
  capsule: [0.88, 0.34],
  heart: [0.5, 0.5],
  bag: [0.68, 0.8],
  doc: [0.62, 0.8],
  envelope: [0.84, 0.58],
};

const DEFAULT_JELLY_COLORS: readonly string[] = ["#9ff0ff", "#38bdf8", "#4f46e5"];

function read<T>(value: T | (() => T)): T {
  return typeof value === "function" ? (value as () => T)() : value;
}

function finite(who: string, label: string, value: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`${who}: ${label} must be a finite number, got ${String(value)}`);
  }
  return value;
}

function ranged(who: string, label: string, value: number, min: number, max: number): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < min || value > max) {
    throw new Error(`${who}: ${label} must be a number from ${min} to ${max}, got ${String(value)}`);
  }
  return value;
}

function fraction(who: string, label: string, value: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`${who}: ${label} must be a finite number, got ${String(value)}`);
  }
  return Math.min(1, Math.max(0, value));
}

function kindOf(who: string, kind: unknown): JellyShapeKind {
  if (typeof kind !== "string" || !(jellyShapeKinds as readonly string[]).includes(kind)) {
    throw new Error(`${who}: kind must be one of ${jellyShapeKinds.join(", ")}, got ${JSON.stringify(kind)}`);
  }
  return kind as JellyShapeKind;
}

function modeOf(who: string, mode: unknown): JellyColorMode {
  if (typeof mode !== "string" || !(COLOR_MODES as readonly string[]).includes(mode)) {
    throw new Error(`${who}: colorMode must be one of ${COLOR_MODES.join(", ")}, got ${JSON.stringify(mode)}`);
  }
  return mode as JellyColorMode;
}

function rgbOf(who: string, label: string, text: string): readonly [number, number, number] {
  const [r, g, b] = parseColor(text, `${who}: ${label}`);
  return [r / 255, g / 255, b / 255];
}

function paletteOf(
  who: string,
  label: string,
  colors: readonly string[] | undefined,
): readonly (readonly [number, number, number])[] {
  const input = colors === undefined || colors.length === 0 ? DEFAULT_JELLY_COLORS : colors;
  if (!Array.isArray(input)) {
    throw new Error(`${who}: ${label} must be a list of colors, got ${String(input)}`);
  }
  if (input.length > MAX_COLORS) {
    throw new Error(`${who}: ${label} takes at most ${MAX_COLORS} colors, got ${input.length}`);
  }
  const out: (readonly [number, number, number])[] = input.map((color) => rgbOf(who, label, color));
  while (out.length < MAX_COLORS) out.push(out[out.length - 1]);
  return out;
}

type Slot = { readonly kind: number; readonly off: readonly [number, number]; readonly size: readonly [number, number] };

const EMPTY_SLOT: Slot = { kind: -1, off: [0, 0], size: [0, 0] };

function sizeOf(who: string, primitive: JellyPrimitive, kind: JellyShapeKind): readonly [number, number] {
  const raw = primitive.size;
  if (raw === undefined) return DEFAULT_SIZES[kind];
  const pair: readonly number[] = typeof raw === "number" ? [raw, raw] : raw;
  if (!Array.isArray(pair) || pair.length !== 2 || !pair.every((value) => typeof value === "number" && value > 0)) {
    throw new Error(`${who}: shape size must be a positive number or a pair of positive numbers, got ${String(raw)}`);
  }
  return [pair[0], pair[1]];
}

function slotOf(who: string, primitive: JellyPrimitive): Slot {
  if (primitive === null || typeof primitive !== "object") {
    throw new Error(`${who}: every shape must be { kind, x?, y?, size? }, got ${String(primitive)}`);
  }
  const kind = kindOf(who, primitive.kind);
  return {
    kind: jellyShapeKinds.indexOf(kind),
    off: [finite(who, "shape x", primitive.x ?? 0), finite(who, "shape y", primitive.y ?? 0)],
    size: sizeOf(who, primitive, kind),
  };
}

function slotsOf(who: string, shape: JellyShape): readonly Slot[] {
  if (typeof shape === "string") return [slotOf(who, { kind: shape })];
  if (shape === null || typeof shape !== "object") {
    throw new Error(`${who}: shape must be a kind name or { kind, shapes? }, got ${String(shape)}`);
  }
  const kind = kindOf(who, shape.kind);
  const shapes = shape.shapes;
  if (shapes === undefined || shapes.length === 0) return [slotOf(who, { kind })];
  if (!Array.isArray(shapes)) {
    throw new Error(`${who}: shapes must be a list of primitives, got ${String(shapes)}`);
  }
  if (shapes.length > MAX_PRIMITIVES) {
    throw new Error(`${who}: takes at most ${MAX_PRIMITIVES} shapes, got ${shapes.length}`);
  }
  return shapes.map((primitive) => slotOf(who, primitive));
}

function slotDeclarations(side: "A" | "B"): string {
  const lines: string[] = [];
  for (let i = 0; i < MAX_PRIMITIVES; i++) {
    lines.push(`uniform float uKind${side}${i}; uniform vec2 uOff${side}${i}; uniform vec2 uSize${side}${i};`);
  }
  return lines.join("\n");
}

function slotSet(side: "A" | "B"): string {
  const lines = [`float set${side}(vec2 p) {`, `  float d = shapeSdf(p, uKind${side}0, uOff${side}0, uSize${side}0);`];
  for (let i = 1; i < MAX_PRIMITIVES; i++) {
    lines.push(`  d = smin(d, shapeSdf(p, uKind${side}${i}, uOff${side}${i}, uSize${side}${i}), uSmin);`);
  }
  lines.push("  return d;", "}");
  return lines.join("\n");
}

function detailSet(): string {
  const lines = ["float detailAt(vec2 p) {", "  float d = 1000.0;"];
  for (const side of ["A", "B"] as const) {
    for (let i = 0; i < MAX_PRIMITIVES; i++) {
      lines.push(`  d = min(d, detailSdf(p, uKind${side}${i}, uOff${side}${i}, uSize${side}${i}));`);
    }
  }
  lines.push("  return d;", "}");
  return lines.join("\n");
}

const SHADER_HEADER = `uniform vec2 uRes;
uniform float uScale;
uniform vec2 uStretch;
uniform float uRot;
uniform float uBevel;
uniform float uGloss;
uniform float uRim;
uniform float uGlow;
uniform float uOpacity;
uniform float uDetail;
uniform float uSmin;
uniform float uMorph;
uniform float uGoo;
uniform float uColorAngle;
uniform float uModeA;
uniform float uStopsA;
uniform vec3 uA0;
uniform vec3 uA1;
uniform vec3 uA2;
uniform vec3 uA3;
uniform float uModeB;
uniform float uStopsB;
uniform vec3 uB0;
uniform vec3 uB1;
uniform vec3 uB2;
uniform vec3 uB3;`;

const SHADER_FUNCTIONS = `float dot2(vec2 v) { return dot(v, v); }

float angleOf(vec2 p) {
  if (abs(p.x) < 0.000001) { return p.y >= 0.0 ? 1.5707963 : -1.5707963; }
  float a = atan(p.y / p.x);
  if (p.x < 0.0) { a += p.y >= 0.0 ? 3.1415927 : -3.1415927; }
  return a;
}

float smin(float a, float b, float k) {
  if (k <= 0.0001) { return min(a, b); }
  float h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
  return mix(b, a, h) - k * h * (1.0 - h);
}

float sdRoundBox(vec2 p, vec2 b, float r) {
  vec2 q = abs(p) - b + vec2(r);
  return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

float sdSegment(vec2 p, vec2 a, vec2 b) {
  vec2 pa = p - a;
  vec2 ba = b - a;
  float h = clamp(dot(pa, ba) / max(dot(ba, ba), 0.000001), 0.0, 1.0);
  return length(pa - ba * h);
}

float sdHeart(vec2 p) {
  p.x = abs(p.x);
  if (p.y + p.x > 1.0) { return sqrt(dot2(p - vec2(0.25, 0.75))) - 0.3535534; }
  return sqrt(min(dot2(p - vec2(0.0, 1.0)), dot2(p - 0.5 * max(p.x + p.y, 0.0)))) * sign(p.x - p.y);
}

float shapeSdf(vec2 p, float k, vec2 off, vec2 size) {
  if (k < 0.0) { return 1000.0; }
  vec2 q = p - off;
  vec2 mag = max(size, vec2(0.0001));
  float m = min(mag.x, mag.y);
  if (k < 0.5) {
    return length(q) - mag.x;
  }
  if (k < 1.5) {
    return sdRoundBox(q, mag, m * 0.30);
  }
  if (k < 2.5) {
    vec2 n = abs(q) / mag;
    return (pow(pow(n.x, 3.2) + pow(n.y, 3.2), 0.3125) - 1.0) * m;
  }
  if (k < 3.5) {
    return abs(length(q) - mag.x * 0.68) - mag.x * 0.20;
  }
  if (k < 4.5) {
    vec2 head = vec2(0.0, -mag.y * 0.26);
    vec2 tip = vec2(0.0, mag.y * 1.02);
    vec2 pa = q - head;
    vec2 ba = tip - head;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), 0.000001), 0.0, 1.0);
    return length(pa - ba * h) - mag.x * (pow(1.0 - h, 0.62) + 0.05);
  }
  if (k < 5.5) {
    vec2 n = abs(q) / mag;
    return (pow(n.x, 0.62) + pow(n.y, 0.62) - 1.0) * m;
  }
  if (k < 6.5) {
    return sdRoundBox(q, mag, m);
  }
  if (k < 7.5) {
    vec2 n = vec2(q.x / mag.x, -q.y / mag.y);
    return sdHeart(n) * m;
  }
  if (k < 8.5) {
    float body = sdRoundBox(q - vec2(0.0, mag.y * 0.16), vec2(mag.x, mag.y * 0.82), m * 0.26);
    float handle = abs(length(q - vec2(0.0, -mag.y * 0.56)) - mag.x * 0.40) - mag.x * 0.10;
    return min(body, handle);
  }
  if (k < 9.5) {
    float body = sdRoundBox(q, mag, m * 0.22);
    float fold = (q.x - q.y - (mag.x + mag.y * 0.55)) * 0.7071068;
    return max(body, fold);
  }
  return sdRoundBox(q, mag, m * 0.16);
}

float detailSdf(vec2 p, float k, vec2 off, vec2 size) {
  vec2 q = p - off;
  vec2 mag = max(size, vec2(0.0001));
  if (k > 8.5 && k < 9.5) {
    float crease = abs(q.x - q.y - (mag.x + mag.y * 0.55) + 0.15) * 0.7071068;
    float mask = smoothstep(0.0, 0.08, q.x) * smoothstep(0.0, 0.08, -q.y);
    return mix(1000.0, crease, mask);
  }
  if (k > 9.5) {
    float left = sdSegment(q, vec2(-mag.x * 0.88, -mag.y * 0.92), vec2(0.0, mag.y * 0.02));
    float right = sdSegment(q, vec2(mag.x * 0.88, -mag.y * 0.92), vec2(0.0, mag.y * 0.02));
    return min(left, right);
  }
  return 1000.0;
}`;

const SHADER_BODY = `float mixSdf(vec2 p) {
  float dA = setA(p);
  float dB = setB(p);
  float goo = 4.0 * uMorph * (1.0 - uMorph) * clamp(uGoo, 0.0, 1.0);
  float dBlob = smin(dA, dB, 0.04 + 0.30 * goo);
  float d = mix(mix(dA, dB, uMorph), dBlob, goo);
  return d - goo * 0.008 * sin(angleOf(p) * 5.0 + 1.3);
}

float colorCoord(vec2 p, float mode, float nz) {
  if (mode < 0.5) { return 0.0; }
  if (mode < 1.5) {
    vec2 dir = vec2(cos(uColorAngle), sin(uColorAngle));
    return clamp(0.5 + dot(p, dir) * 0.62, 0.0, 1.0);
  }
  float radial = smoothstep(0.0, 0.40, length(p));
  float turn = angleOf(p) / 6.2831853 + uColorAngle / 6.2831853;
  float wave = 0.5 - 0.5 * cos(6.2831853 * turn);
  return mix(0.5, wave, radial);
}

vec3 iridescentTint(vec2 p, float nz) {
  float radial = smoothstep(0.0, 0.40, length(p));
  float turn = angleOf(p) / 6.2831853 + uColorAngle / 6.2831853;
  float shift = 2.0 * mix(0.5, turn, radial) + (1.0 - clamp(nz, 0.0, 1.0)) * 0.65;
  return 0.5 + 0.5 * cos(6.2831853 * (shift + vec3(0.0, 0.33, 0.67)));
}

vec3 paletteAt(float t, vec3 c0, vec3 c1, vec3 c2, vec3 c3, float stops) {
  float x = clamp(t, 0.0, 1.0) * max(stops - 1.0, 0.0);
  vec3 c = c0;
  c = mix(c, c1, clamp(x, 0.0, 1.0));
  c = mix(c, c2, clamp(x - 1.0, 0.0, 1.0));
  c = mix(c, c3, clamp(x - 2.0, 0.0, 1.0));
  return c;
}

vec3 sideColor(vec2 p, float nz, float mode, float stops, vec3 c0, vec3 c1, vec3 c2, vec3 c3) {
  vec3 base = paletteAt(colorCoord(p, mode, nz), c0, c1, c2, c3, stops);
  if (mode < 2.5) { return base; }
  return mix(base, base * 0.35 + iridescentTint(p, nz) * 0.85, 0.62);
}

vec3 bodyColor(vec2 p, float nz, float mid) {
  vec3 a = sideColor(p, nz, uModeA, uStopsA, uA0, uA1, uA2, uA3);
  vec3 b = sideColor(p, nz, uModeB, uStopsB, uB0, uB1, uB2, uB3);
  vec3 mixed = mix(a, b, uMorph);
  float grey = dot(mixed, vec3(0.2126, 0.7152, 0.0722));
  return clamp(mix(vec3(grey), mixed, 1.0 + 0.45 * mid), 0.0, 1.0);
}

vec4 main(vec2 fragCoord) {
  float unitPx = max(min(uRes.x, uRes.y) * 0.5, 1.0);
  vec2 p = (fragCoord - uRes * 0.5) / unitPx;
  float c = cos(-uRot);
  float s = sin(-uRot);
  p = vec2(c * p.x - s * p.y, s * p.x + c * p.y);
  vec2 stretch = max(uStretch, vec2(0.05));
  float zoom = max(uScale, 0.05);
  float goo = 4.0 * uMorph * (1.0 - uMorph) * clamp(uGoo, 0.0, 1.0);
  p = p / stretch / zoom;
  p = vec2(p.x / (1.0 + 0.03 * goo), p.y * (1.0 + 0.06 * goo));
  float aa = max(1.35 / (unitPx * zoom * min(stretch.x, stretch.y)), 0.0018);

  float d = mixSdf(p);
  float e = max(aa * 1.5, 0.0035);
  vec2 grad = vec2(mixSdf(p + vec2(e, 0.0)) - d, mixSdf(p + vec2(0.0, e)) - d) / e;
  float glen = max(length(grad), 0.0001);
  float dn = d / glen;
  vec2 gdir = grad / glen;

  float inside = 1.0 - smoothstep(-aa, aa, dn);
  float bevel = max(uBevel, 0.02) * (1.0 + 0.22 * goo);
  float u = clamp(-dn / bevel, 0.0, 1.0);
  float dome = sqrt(max(u * (2.0 - u), 0.0));
  float rr = clamp(length(p) / 1.02, 0.0, 1.0);
  float crown = sqrt(max(1.0 - rr * rr, 0.0));
  float ring = 0.58 + 0.42 * crown;
  float slope = ((1.0 - u) / max(dome, 0.30)) * ring / bevel;
  vec2 dh = -gdir * slope - p * (0.42 * dome / (1.0404 * max(crown, 0.10)));
  vec3 n = normalize(vec3(-dh.x, -dh.y, 1.0));

  vec3 base = bodyColor(p, n.z, goo);
  vec3 L1 = normalize(vec3(-0.46, -0.68, 0.62));
  vec3 L2 = normalize(vec3(0.66, 0.58, 0.48));
  float wrap1 = clamp(dot(n, L1) * 0.5 + 0.5, 0.0, 1.0);
  float wrap2 = clamp(dot(n, L2) * 0.5 + 0.5, 0.0, 1.0);
  vec3 lit = base * (0.22 + 0.62 * wrap1 * wrap1 + 0.24 * wrap2);
  float key = pow(max(dot(n, normalize(L1 + vec3(0.0, 0.0, 1.0))), 0.0), 110.0);
  float fill = pow(max(dot(n, normalize(L2 + vec3(0.0, 0.0, 1.0))), 0.0), 52.0);
  lit += vec3(1.0, 0.985, 0.96) * key * uGloss * 1.35;
  lit += mix(base, vec3(1.0), 0.55) * fill * uGloss * 0.26;
  float fres = pow(1.0 - clamp(n.z, 0.0, 1.0), 3.0);
  lit += mix(base, vec3(1.0), 0.55) * fres * uRim * 1.05;
  float thin = 1.0 - u;
  lit += base * thin * thin * 0.24 * uRim;
  lit += vec3(1.0, 0.96, 0.92) * pow(clamp(n.y, 0.0, 1.0), 2.0) * 0.06;
  lit *= mix(0.62, 1.0, smoothstep(0.0, 0.05, -dn));

  float crease = exp(-pow(detailAt(p) / max(aa * 2.0, 0.008), 2.0)) * uDetail;
  lit *= 1.0 - 0.36 * crease * inside;

  float halo = exp(-max(dn, 0.0) * 5.4) * clamp(uGlow, 0.0, 4.0) * (1.0 - smoothstep(0.70, 1.02, length(p)));
  vec3 haloCol = mix(base, vec3(1.0), 0.18);
  float alpha = inside + halo * 0.85 * (1.0 - inside);
  vec3 rgb = min(lit, vec3(1.0)) * inside + haloCol * halo * 0.85 * (1.0 - inside);
  return vec4(rgb, alpha) * uOpacity;
}`;

const JELLY_SKSL = [
  SHADER_HEADER,
  slotDeclarations("A"),
  slotDeclarations("B"),
  SHADER_FUNCTIONS,
  slotSet("A"),
  slotSet("B"),
  detailSet(),
  SHADER_BODY,
].join("\n\n");

type JellyUniformBlock = {
  readonly width: number;
  readonly height: number;
  readonly scale: number;
  readonly stretch: readonly [number, number];
  readonly rotation: number;
  readonly bevel: number;
  readonly gloss: number;
  readonly rim: number;
  readonly glow: number;
  readonly opacity: number;
  readonly detail: number;
  readonly smoothness: number;
  readonly morph: number;
  readonly gooiness: number;
  readonly colorAngle: number;
  readonly colorsA: readonly (readonly [number, number, number])[];
  readonly modeA: JellyColorMode;
  readonly colorsB: readonly (readonly [number, number, number])[];
  readonly modeB: JellyColorMode;
  readonly slotsA: readonly Slot[];
  readonly slotsB: readonly Slot[];
};

function slotUniforms(side: "A" | "B", slots: readonly Slot[]): Record<string, number | readonly number[]> {
  const out: Record<string, number | readonly number[]> = {};
  for (let i = 0; i < MAX_PRIMITIVES; i++) {
    const slot = slots[i] ?? EMPTY_SLOT;
    out[`uKind${side}${i}`] = slot.kind;
    out[`uOff${side}${i}`] = slot.off;
    out[`uSize${side}${i}`] = slot.size;
  }
  return out;
}

function paletteUniforms(
  side: "A" | "B",
  colors: readonly (readonly [number, number, number])[],
  mode: JellyColorMode,
): Record<string, number | readonly number[]> {
  return {
    [`uMode${side}`]: COLOR_MODES.indexOf(mode),
    [`uStops${side}`]: colors.length,
    [`u${side}0`]: colors[0],
    [`u${side}1`]: colors[1],
    [`u${side}2`]: colors[2],
    [`u${side}3`]: colors[3],
  };
}

function jellyUniforms(block: JellyUniformBlock): RuntimeShaderUniforms {
  return {
    uRes: [block.width, block.height],
    uScale: block.scale,
    uStretch: block.stretch,
    uRot: block.rotation * RADIANS,
    uBevel: block.bevel,
    uGloss: block.gloss,
    uRim: block.rim,
    uGlow: block.glow,
    uOpacity: block.opacity,
    uDetail: block.detail,
    uSmin: block.smoothness,
    uMorph: block.morph,
    uGoo: block.gooiness,
    uColorAngle: block.colorAngle,
    ...paletteUniforms("A", block.colorsA, block.modeA),
    ...paletteUniforms("B", block.colorsB, block.modeB),
    ...slotUniforms("A", block.slotsA),
    ...slotUniforms("B", block.slotsB),
  };
}

function JellyCanvas(props: {
  readonly width: number;
  readonly height: number;
  readonly build: () => JellyUniformBlock;
  readonly style?: StyleProp;
}): JSX.Element {
  return (
    <RuntimeShader
      source={JELLY_SKSL}
      width={props.width}
      height={props.height}
      uniforms={() => jellyUniforms(props.build())}
      style={props.style}
    />
  );
}

function squashOf(who: string, value: readonly [number, number] | undefined): readonly [number, number] {
  const pair = value ?? [1, 1] as readonly [number, number];
  const ok = Array.isArray(pair) && pair.length === 2 && pair.every((v) => typeof v === "number" && Number.isFinite(v));
  if (!ok) {
    throw new Error(`${who}: squash must be a pair of finite numbers, got ${String(value)}`);
  }
  return [ranged(who, "squash x", pair[0], 0.05, 20), ranged(who, "squash y", pair[1], 0.05, 20)];
}

export type GlossyJellyProps = {
  kind?: JellyShapeKind;
  shapes?: readonly JellyPrimitive[];
  colors?: readonly string[];
  colorMode?: JellyColorMode;
  colorAngle?: number | (() => number);
  squash?: readonly [number, number] | (() => readonly [number, number]);
  rotation?: number | (() => number);
  scale?: number | (() => number);
  bevel?: number;
  gloss?: number;
  rim?: number;
  glow?: number;
  smoothness?: number;
  opacity?: number | (() => number);
  width?: number;
  height?: number;
  style?: StyleProp;
};

export function GlossyJelly(props: GlossyJellyProps): JSX.Element | null {
  const config = ConfigContext();
  const who = "<GlossyJelly>";
  const width = ranged(who, "width", props.width ?? config.width, 1, 100000);
  const height = ranged(who, "height", props.height ?? config.height, 1, 100000);
  const slots = slotsOf(who, { kind: kindOf(who, props.kind ?? "circle"), shapes: props.shapes });
  const colors = paletteOf(who, "colors", props.colors);
  const mode = modeOf(who, props.colorMode ?? "gradient");
  const build = (): JellyUniformBlock => ({
    width,
    height,
    scale: ranged(who, "scale", read(props.scale ?? 1), 0.05, 20),
    stretch: squashOf(who, read(props.squash)),
    rotation: finite(who, "rotation", read(props.rotation ?? 0)),
    bevel: ranged(who, "bevel", props.bevel ?? 0.34, 0.05, 2),
    gloss: ranged(who, "gloss", props.gloss ?? 1, 0, 4),
    rim: ranged(who, "rim", props.rim ?? 1, 0, 4),
    glow: ranged(who, "glow", props.glow ?? 0.45, 0, 4),
    opacity: fraction(who, "opacity", read(props.opacity ?? 1)),
    detail: 1,
    smoothness: ranged(who, "smoothness", props.smoothness ?? 0.18, 0, 2),
    morph: 0,
    gooiness: 0,
    colorAngle: finite(who, "colorAngle", read(props.colorAngle ?? 0)) * RADIANS,
    colorsA: colors,
    modeA: mode,
    colorsB: colors,
    modeB: mode,
    slotsA: slots,
    slotsB: slots,
  });
  if (isAudioPass()) return null;
  return <JellyCanvas width={width} height={height} build={build} style={props.style} />;
}

export type GooeyMorphProps = {
  from: JellyShape;
  to: JellyShape;
  progress: number | (() => number);
  gooiness?: number;
  fromColors?: readonly string[];
  toColors?: readonly string[];
  fromColorMode?: JellyColorMode;
  toColorMode?: JellyColorMode;
  colorAngle?: number | (() => number);
  squash?: readonly [number, number] | (() => readonly [number, number]);
  rotation?: number | (() => number);
  scale?: number | (() => number);
  bevel?: number;
  gloss?: number;
  rim?: number;
  glow?: number;
  smoothness?: number;
  opacity?: number | (() => number);
  width?: number;
  height?: number;
  style?: StyleProp;
};

export function GooeyMorph(props: GooeyMorphProps): JSX.Element | null {
  const config = ConfigContext();
  const who = "<GooeyMorph>";
  const width = ranged(who, "width", props.width ?? config.width, 1, 100000);
  const height = ranged(who, "height", props.height ?? config.height, 1, 100000);
  const build = (): JellyUniformBlock => ({
    width,
    height,
    scale: ranged(who, "scale", read(props.scale ?? 1), 0.05, 20),
    stretch: squashOf(who, read(props.squash)),
    rotation: finite(who, "rotation", read(props.rotation ?? 0)),
    bevel: ranged(who, "bevel", props.bevel ?? 0.36, 0.05, 2),
    gloss: ranged(who, "gloss", props.gloss ?? 1, 0, 4),
    rim: ranged(who, "rim", props.rim ?? 1, 0, 4),
    glow: ranged(who, "glow", props.glow ?? 0.5, 0, 4),
    opacity: fraction(who, "opacity", read(props.opacity ?? 1)),
    detail: 1,
    smoothness: ranged(who, "smoothness", props.smoothness ?? 0.14, 0, 2),
    morph: fraction(who, "progress", read(props.progress)),
    gooiness: ranged(who, "gooiness", props.gooiness ?? 1, 0, 1),
    colorAngle: finite(who, "colorAngle", read(props.colorAngle ?? 0)) * RADIANS,
    colorsA: paletteOf(who, "fromColors", props.fromColors),
    modeA: modeOf(who, props.fromColorMode ?? "gradient"),
    colorsB: paletteOf(who, "toColors", props.toColors),
    modeB: modeOf(who, props.toColorMode ?? "gradient"),
    slotsA: slotsOf(who, props.from),
    slotsB: slotsOf(who, props.to),
  });
  if (isAudioPass()) return null;
  return <JellyCanvas width={width} height={height} build={build} style={props.style} />;
}

const PILL_HEIGHT = 84;

function luminanceOf(hex: string): number {
  const value = hex.trim();
  if (value.length !== 7 || value[0] !== "#") return 0;
  const r = Number.parseInt(value.slice(1, 3), 16);
  const g = Number.parseInt(value.slice(3, 5), 16);
  const b = Number.parseInt(value.slice(5, 7), 16);
  if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) return 0;
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

function numberOr(who: string, label: string, value: number | (() => number) | undefined, fallback: number): number {
  return ranged(who, label, read(value ?? fallback), -100000, 100000);
}

export type GlassPillProps = {
  theme?: "dark" | "light" | "auto";
  tint?: string;
  edge?: string;
  blur?: number;
  radius?: number | (() => number);
  width?: number | (() => number);
  height?: number | (() => number);
  paddingX?: number | (() => number);
  gap?: number;
  rimColor?: string | (() => string);
  rimIntensity?: number | (() => number);
  shadow?: number;
  style?: StyleProp;
  children?: unknown;
};

type PillLook = {
  readonly light: boolean;
  readonly tint: string;
  readonly edge: string;
  readonly sheen: string;
  readonly hairline: string;
};

function pillLook(who: string, props: GlassPillProps): PillLook {
  const theme = props.theme ?? "auto";
  if (theme !== "dark" && theme !== "light" && theme !== "auto") {
    throw new Error(`${who}: theme must be "dark", "light" or "auto", got ${JSON.stringify(theme)}`);
  }
  const light = theme === "auto" ? luminanceOf(useTheme().palette.ground) > 0.55 : theme === "light";
  return {
    light,
    tint: props.tint ?? (light ? "rgba(255, 255, 255, 0.74)" : "rgba(16, 22, 36, 0.72)"),
    edge: props.edge ?? (light ? "rgba(15, 23, 42, 0.12)" : "rgba(255, 255, 255, 0.16)"),
    sheen: light
      ? "linear-gradient(180deg, rgba(255, 255, 255, 0.92) 0%, rgba(255, 255, 255, 0.30) 38%, rgba(255, 255, 255, 0) 100%)"
      : "linear-gradient(180deg, rgba(255, 255, 255, 0.20) 0%, rgba(255, 255, 255, 0.05) 42%, rgba(255, 255, 255, 0) 100%)",
    hairline: light ? "rgba(255, 255, 255, 0.95)" : "rgba(255, 255, 255, 0.42)",
  };
}

export function GlassPill(props: GlassPillProps): JSX.Element {
  const who = "<GlassPill>";
  const look = pillLook(who, props);
  const blur = ranged(who, "blur", props.blur ?? 22, 0, 200);
  const shadow = ranged(who, "shadow", props.shadow ?? 1, 0, 4);
  const height = (): number => {
    const value = numberOr(who, "height", props.height, PILL_HEIGHT);
    if (!(value > 0)) throw new Error(`${who}: height must be a positive number, got ${value}`);
    return value;
  };
  const radius = (): number =>
    props.radius === undefined ? height() / 2 : numberOr(who, "radius", props.radius, height() / 2);
  const bleed = (): number => Math.min(height() * 0.34, 34);
  const shell = (): ViewStyle => ({
    width: props.width === undefined ? undefined : numberOr(who, "width", props.width, 0),
    height: height(),
    borderRadius: radius(),
    borderWidth: 1,
    borderColor: look.edge,
    backgroundColor: look.tint,
    backdropFilter: `blur(${blur}px) saturate(1.35)`,
    boxShadow: look.light
      ? `inset 0 1px 0 rgba(255, 255, 255, 0.9), 0 ${8 * shadow}px ${24 * shadow}px rgba(15, 23, 42, ${0.12 * shadow})`
      : `inset 0 1px 0 rgba(255, 255, 255, 0.22), 0 ${10 * shadow}px ${30 * shadow}px rgba(0, 0, 0, ${0.34 * shadow})`,
    overflow: "hidden",
    position: "relative",
    ...styleOf(props.style),
  });
  const content = (): ViewStyle => ({
    height: "100%",
    paddingHorizontal: numberOr(who, "paddingX", props.paddingX, Math.max(14, height() * 0.34)),
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "center",
    gap: props.gap ?? 12,
  });
  const bleedStyle = (): ViewStyle => {
    const rimColor = props.rimColor === undefined ? "rgba(255, 255, 255, 0.55)" : read(props.rimColor);
    const rimIntensity = ranged(who, "rimIntensity", read(props.rimIntensity ?? 0.8), 0, 4);
    return {
      position: "absolute",
      left: -10,
      right: -10,
      top: -6,
      height: bleed(),
      opacity: rimIntensity,
      backgroundImage: `linear-gradient(180deg, ${rimColor} 0%, rgba(255, 255, 255, 0) 100%)`,
      filter: "blur(16px)",
    };
  };
  const sheenStyle = (): ViewStyle => ({
    position: "absolute",
    left: 1,
    right: 1,
    top: 1,
    height: bleed(),
    backgroundImage: look.sheen,
  });
  const hairlineStyle = (): ViewStyle => ({
    position: "absolute",
    top: 0,
    left: Math.max(radius() * 0.5, 10),
    right: Math.max(radius() * 0.5, 10),
    height: 1,
    backgroundColor: look.hairline,
    opacity: 0.85,
  });
  if (isAudioPass()) {
    return <View style={shell()}>{props.children === undefined ? null : <View style={content()}>{props.children}</View>}</View>;
  }
  return (
    <View style={shell()}>
      <View style={bleedStyle()} />
      <View style={sheenStyle()} />
      <View style={hairlineStyle()} />
      <View style={content()}>{props.children}</View>
    </View>
  );
}

export type BlurRevealTextProps = {
  text: string;
  progress: number | (() => number);
  mode?: "word" | "char";
  maxBlur?: number;
  driftX?: number;
  driftY?: number;
  spread?: number;
  style?: StyleProp;
};

function fontWeightOf(value: unknown, fallback: number): number {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (value === "bold") return 700;
  if (value === "normal") return 400;
  if (typeof value === "string" && value.trim() !== "") {
    const parsed = Number(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  return fallback;
}

function fontSizeOf(value: unknown, fallback: number): number {
  if (typeof value === "number" && Number.isFinite(value) && value > 0) return value;
  return fallback;
}

function textFontOf(style: TextStyle): TextFont {
  const textAlign = style.textAlign;
  return {
    fontFamily: typeof style.fontFamily === "string" ? style.fontFamily : undefined,
    fontSize: fontSizeOf(style.fontSize, 56),
    fontWeight: fontWeightOf(style.fontWeight, 600),
    fontStyle: style.fontStyle === "italic" ? "italic" : "normal",
    letterSpacing: typeof style.letterSpacing === "number" && Number.isFinite(style.letterSpacing) ? style.letterSpacing : 0,
    lineHeight: typeof style.lineHeight === "number" && Number.isFinite(style.lineHeight) ? style.lineHeight : 0,
    textAlign:
      textAlign === "center" || textAlign === "right" || textAlign === "justify" || textAlign === "left"
        ? textAlign
        : "left",
    color: typeof style.color === "string" ? style.color : undefined,
  };
}

export function BlurRevealText(props: BlurRevealTextProps): JSX.Element {
  const who = "<BlurRevealText>";
  if (typeof props.text !== "string") {
    throw new Error(`${who}: text must be a string, got ${String(props.text)}`);
  }
  const mode = props.mode ?? "word";
  if (mode !== "word" && mode !== "char") {
    throw new Error(`${who}: mode must be "word" or "char", got ${JSON.stringify(mode)}`);
  }
  const maxBlur = ranged(who, "maxBlur", props.maxBlur ?? 10, 0, 400);
  const driftX = finite(who, "driftX", props.driftX ?? 0);
  const driftY = finite(who, "driftY", props.driftY ?? 6);
  const spread = ranged(who, "spread", props.spread ?? 0.55, 0, 0.95);
  const style = styleOf(props.style) as TextStyle;
  if (isAudioPass()) return <Text style={style}>{props.text}</Text>;

  const font = textFontOf(style);
  const measured = measureTextUnits(who, font, props.text, mode);
  const span = Math.max(1 - spread, 0.05);
  const stepOf = (count: number): number => (count > 1 ? spread / (count - 1) : 0);
  const containerStyle = (): ViewStyle => ({
    position: "relative",
    width: measured().width,
    height: measured().height,
    ...style,
  });
  const poseOf = (index: number): ViewStyle => {
    const layout = measured();
    const unit = layout.units[index];
    const progress = fraction(who, "progress", read(props.progress));
    const local = Math.min(1, Math.max(0, (progress - index * stepOf(layout.units.length)) / span));
    const eased = local * local * (3 - 2 * local);
    const pose: ViewStyle = {
      ...style,
      position: "absolute",
      left: unit?.x ?? 0,
      top: unit?.y ?? 0,
      width: (unit?.width ?? 0) + (font.fontSize ?? 56),
      height: unit?.height ?? 0,
      numberOfLines: 1,
      textAlign: "left",
      opacity: eased,
      translate: [driftX * (1 - eased), driftY * (1 - eased)],
    };
    const blur = maxBlur * (1 - eased);
    if (blur > 0.04) pose.filter = `blur(${blur}px)`;
    return pose;
  };
  const labels = measured().units.map((unit) => unit.text);
  return (
    <View style={containerStyle()}>
      {labels.map((label, index) => (
        <Text style={poseOf(index)}>{label}</Text>
      ))}
    </View>
  );
}