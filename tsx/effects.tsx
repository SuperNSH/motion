import { Canvas, Shader, ShaderEffect, Text, View, type AnimatedNode, type CanvasRenderingContext2D, type JSX, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext, isAudioPass } from "./host";
import { interpolate } from "./math";
import { ambientStyle } from "./styles";

type UniformInput = number | string | AnimatedNode | readonly (number | string | readonly number[])[];

type FieldType = "f32" | "vec2f" | "vec4f";

type Field = { readonly name: string; readonly wgsl: FieldType; readonly value: UniformInput };

type ShaderStep = {
  readonly kind: "head" | "color";
  readonly functions: string;
  readonly fields: readonly Field[];
  readonly alone?: true;
};

export type EffectStep =
  | { readonly kind: "css"; readonly filter: string; readonly splitSteps?: readonly ShaderStep[] }
  | ShaderStep;

export type Effect = { readonly steps: readonly EffectStep[] };

const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, right: 0, bottom: 0 };

const COLOR = /^(#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})|rgba?\([^()]*\)|transparent)$/i;

function number(who: string, label: string, value: number, min: number, max: number): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < min || value > max) {
    throw new Error(`${who}: ${label} must be a number from ${min} to ${max}, got ${String(value)}`);
  }
  return value;
}

function integer(who: string, label: string, value: number, min: number, max: number): number {
  if (!Number.isInteger(value) || value < min || value > max) {
    throw new Error(`${who}: ${label} must be a whole number from ${min} to ${max}, got ${String(value)}`);
  }
  return value;
}

function colorOf(who: string, label: string, value: string): string {
  if (typeof value !== "string" || !COLOR.test(value.trim())) {
    throw new Error(`${who}: ${label} must be a CSS color such as #ff8800 or rgba(0, 0, 0, 0.5), got ${String(value)}`);
  }
  return value.trim();
}

function colorList(who: string, label: string, values: readonly string[]): string[] {
  if (!Array.isArray(values) || values.length < 1 || values.length > 4) {
    throw new Error(`${who}: ${label} takes from 1 to 4 colors, got ${String(values?.length ?? 0)}`);
  }
  return values.map((value) => colorOf(who, label, value));
}

function css(filter: string, splitSteps?: readonly ShaderStep[]): Effect {
  return { steps: [{ kind: "css", filter, splitSteps }] };
}

function wgsl(kind: "head" | "color", functions: string, fields: readonly Field[]): Effect {
  return { steps: [{ kind, functions, fields }] };
}

function solo(functions: string, fields: readonly Field[]): Effect {
  return { steps: [{ kind: "head", functions, fields, alone: true }] };
}

function field(name: string, type: FieldType, value: UniformInput): Field {
  return { name, wgsl: type, value };
}

const PRELUDE = String.raw`
fn fx_premul(c: vec4f) -> vec4f {
  return vec4f(c.rgb * c.a, c.a);
}

fn fx_unpremul(c: vec4f) -> vec4f {
  if (c.a <= 0.0) {
    return vec4f(0.0);
  }
  return vec4f(clamp(c.rgb / c.a, vec3f(0.0), vec3f(1.0)), c.a);
}

fn fx_luma(c: vec3f) -> f32 {
  return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn fx_hash(p: vec2f) -> f32 {
  var q = fract(p * vec2f(0.1031, 0.1030));
  q += dot(q, q.yx + vec2f(33.33));
  return fract((q.x + q.y) * q.x);
}

fn fx_vnoise(p: vec2f) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  let bottom = mix(fx_hash(i), fx_hash(i + vec2f(1.0, 0.0)), u.x);
  let top = mix(fx_hash(i + vec2f(0.0, 1.0)), fx_hash(i + vec2f(1.0, 1.0)), u.x);
  return mix(bottom, top, u.y);
}

fn fx_fbm(p: vec2f) -> f32 {
  var sum = 0.0;
  var amp = 0.5;
  var q = p;
  for (var i = 0; i < 5; i++) {
    sum += amp * fx_vnoise(q);
    q = q * 2.03 + vec2f(17.1, 9.2);
    amp *= 0.5;
  }
  return sum;
}
`;

const SAMPLE = String.raw`
fn fx_sample(p: vec2f) -> vec4f {
  return sample_content(clamp(p, vec2f(0.0), vec2f(1.0)));
}
`;

const SPLIT_SAMPLE = String.raw`
fn fx_sample(p: vec2f) -> vec4f {
  let eps = 0.5 / max(nsh.size.x, 1.0);
  let min_x = select(select(0.0, min(uniforms.fx_split + eps, 1.0), uniforms.fx_split > 0.0), 0.0, uniforms.fx_split_side < 0.5);
  let max_x = select(1.0, select(1.0, max(uniforms.fx_split - eps, 0.0), uniforms.fx_split < 1.0), uniforms.fx_split_side < 0.5);
  return sample_content(vec2f(clamp(p.x, min_x, max_x), clamp(p.y, 0.0, 1.0)));
}
`;

type CubeTable = {
  readonly dimensions: 1 | 3;
  readonly size: number;
  readonly low: readonly number[];
  readonly high: readonly number[];
  readonly rows: Float64Array;
};

const MAX_CUBE = 15;
const MAX_CURVE = 1024;
const MIN_DOMAIN = 0.00001;

function cubeTriple(line: string, words: readonly string[]): number[] {
  const values = words.slice(1).map(Number);
  if (values.length !== 3 || !values.every(Number.isFinite)) {
    throw new Error(`Fx.lut: the line "${line}" needs three numbers`);
  }
  return values;
}

function isDataLine(line: string): boolean {
  const first = line.charCodeAt(0);
  return (first >= 48 && first <= 57) || first === 45 || first === 43 || first === 46;
}

function parseCube(text: string): CubeTable {
  if (typeof text !== "string") throw new Error(`Fx.lut: cube must be the text of a .cube file, got ${String(text)}`);
  let size1 = 0;
  let size3 = 0;
  let low = [0, 0, 0];
  let high = [1, 1, 1];
  const data: string[] = [];
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (line === "" || line.startsWith("#")) continue;
    if (isDataLine(line)) {
      data.push(line);
      continue;
    }
    const words = line.split(/\s+/);
    const key = words[0].toUpperCase();
    if (key === "TITLE") continue;
    if (key === "LUT_3D_SIZE") size3 = integer("Fx.lut", "LUT_3D_SIZE", Number(words[1]), 2, 256);
    else if (key === "LUT_1D_SIZE") size1 = integer("Fx.lut", "LUT_1D_SIZE", Number(words[1]), 2, 65536);
    else if (key === "DOMAIN_MIN") low = cubeTriple(line, words);
    else if (key === "DOMAIN_MAX") high = cubeTriple(line, words);
    else if (key === "LUT_1D_INPUT_RANGE" || key === "LUT_3D_INPUT_RANGE") {
      const [from, to] = cubeTriple(line, [...words, "0"]);
      low = [from, from, from];
      high = [to, to, to];
    } else throw new Error(`Fx.lut: the line "${line}" is not a .cube keyword or three numbers`);
  }
  if ((size1 > 0) === (size3 > 0)) throw new Error("Fx.lut: a .cube needs exactly one of LUT_1D_SIZE or LUT_3D_SIZE");
  const size = size3 > 0 ? size3 : size1;
  const expected = size3 > 0 ? size3 ** 3 : size1;
  if (data.length !== expected) {
    const label = size3 > 0 ? "LUT_3D_SIZE" : "LUT_1D_SIZE";
    throw new Error(`Fx.lut: ${label} ${size} needs ${expected} rows, got ${data.length}`);
  }
  const rows = new Float64Array(expected * 3);
  let wordCount = 0;
  for (let rowIndex = 0; rowIndex < expected; rowIndex++) {
    const line = data[rowIndex];
    const parts = line.split(" ");
    if (parts.length === 3) {
      const a = Number(parts[0]);
      const b = Number(parts[1]);
      const c = Number(parts[2]);
      if (Number.isFinite(a) && Number.isFinite(b) && Number.isFinite(c) && parts[0] !== "" && parts[1] !== "" && parts[2] !== "") {
        rows[wordCount] = a;
        rows[wordCount + 1] = b;
        rows[wordCount + 2] = c;
        wordCount += 3;
        continue;
      }
    }
    const words = line.split(/\s+/);
    for (let index = 0; index < words.length; index++) {
      const token = words[index];
      const value = Number(token);
      if (!Number.isFinite(value)) throw new Error(`Fx.lut: row ${rowIndex + 1} has ${token}, which is not a number`);
      if (wordCount < rows.length) rows[wordCount] = value;
      wordCount++;
    }
  }
  if (wordCount !== expected * 3) throw new Error(`Fx.lut: every row needs three numbers, got ${wordCount} numbers for ${expected} rows`);
  if (low.some((value, channel) => !(high[channel] - value >= MIN_DOMAIN))) {
    throw new Error(`Fx.lut: DOMAIN_MAX ${high.join(" ")} must be at least ${MIN_DOMAIN} above DOMAIN_MIN ${low.join(" ")}`);
  }
  return { dimensions: size3 > 0 ? 3 : 1, size, low, high, rows };
}

function resampleCurve(table: CubeTable): Float64Array {
  if (table.size <= MAX_CURVE) return table.rows;
  const out = new Float64Array(MAX_CURVE * 3);
  for (let index = 0; index < MAX_CURVE; index++) {
    const x = (index / (MAX_CURVE - 1)) * (table.size - 1);
    const at = Math.min(Math.floor(x), table.size - 2);
    const t = x - at;
    for (let channel = 0; channel < 3; channel++) {
      const a = table.rows[at * 3 + channel];
      out[index * 3 + channel] = a + (table.rows[at * 3 + 3 + channel] - a) * t;
    }
  }
  return out;
}

function resampleCube(table: CubeTable): Float64Array {
  const n = table.size;
  if (n <= MAX_CUBE) return table.rows;
  const rows = table.rows;
  const out = new Float64Array(MAX_CUBE ** 3 * 3);
  const step = (n - 1) / (MAX_CUBE - 1);
  const base = new Int32Array(MAX_CUBE);
  const frac = new Float64Array(MAX_CUBE);
  for (let index = 0; index < MAX_CUBE; index++) {
    const x = index * step;
    base[index] = Math.min(Math.floor(x), n - 2);
    frac[index] = x - base[index];
  }
  const dy = n * 3;
  const dz = n * n * 3;
  let o = 0;
  for (let b = 0; b < MAX_CUBE; b++) {
    const fb = frac[b];
    const bz = base[b] * dz;
    for (let g = 0; g < MAX_CUBE; g++) {
      const fg = frac[g];
      const byz = bz + base[g] * dy;
      for (let r = 0; r < MAX_CUBE; r++) {
        const fr = frac[r];
        const at = byz + base[r] * 3;
        for (let channel = 0; channel < 3; channel++) {
          const p00 = at + channel;
          const p10 = p00 + dy;
          const p01 = p00 + dz;
          const p11 = p10 + dz;
          const c00 = rows[p00] + (rows[p00 + 3] - rows[p00]) * fr;
          const c10 = rows[p10] + (rows[p10 + 3] - rows[p10]) * fr;
          const c01 = rows[p01] + (rows[p01 + 3] - rows[p01]) * fr;
          const c11 = rows[p11] + (rows[p11 + 3] - rows[p11]) * fr;
          const near = c00 + (c10 - c00) * fg;
          const far = c01 + (c11 - c01) * fg;
          out[o + channel] = near + (far - near) * fb;
        }
        o += 3;
      }
    }
  }
  return out;
}

function tableEntries(rows: Float64Array): string {
  const level = (value: number) => Math.round(Math.min(1, Math.max(0, value)) * 1023);
  const entries: string[] = [];
  for (let index = 0; index < rows.length; index += 3) {
    entries.push(`${level(rows[index]) + level(rows[index + 1]) * 1024 + level(rows[index + 2]) * 1048576}u`);
  }
  return entries.join(",");
}

function wgslVec3(values: readonly number[]): string {
  return `vec3f(${values.map((value) => value.toPrecision(9)).join(", ")})`;
}

const UNPACK = `
  return vec3f(f32(v & 1023u), f32((v >> 10u) & 1023u), f32(v >> 20u)) / 1023.0;`;

const LUT_SOURCES = new Map<string, string>();

function lutOf(cube: string): string {
  const known = LUT_SOURCES.get(cube);
  if (known !== undefined) return known;
  const source = lutSource(parseCube(cube));
  LUT_SOURCES.set(cube, source);
  return source;
}

function lutSource(table: CubeTable): string {
  const span = table.high.map((value, channel) => value - table.low[channel]);
  const domain = `clamp((c.rgb - ${wgslVec3(table.low)}) / ${wgslVec3(span)}, vec3f(0.0), vec3f(1.0))`;
  const finish = `  return vec4f(mix(c.rgb, graded, U.intensity), c.a);
}
`;
  if (table.dimensions === 1) {
    const rows = resampleCurve(table);
    const last = rows.length / 3 - 1;
    return `
const F.table = array<u32, ${last + 1}>(${tableEntries(rows)});

fn F.entry(i: u32) -> vec3f {
  let v = F.table[i];${UNPACK}
}

fn F.run(uv: vec2f) -> vec4f {
  let c = sample_content(uv);
  let p = ${domain} * ${last}.0;
  let i = min(vec3u(floor(p)), vec3u(${last - 1}u));
  let f = p - vec3f(i);
  let r = mix(F.entry(i.r).r, F.entry(i.r + 1u).r, f.r);
  let g = mix(F.entry(i.g).g, F.entry(i.g + 1u).g, f.g);
  let b = mix(F.entry(i.b).b, F.entry(i.b + 1u).b, f.b);
  let graded = vec3f(r, g, b);
${finish}`;
  }
  const rows = resampleCube(table);
  const n = Math.round(Math.cbrt(rows.length / 3));
  return `
const F.table = array<u32, ${n * n * n}>(${tableEntries(rows)});

fn F.at(i: vec3u) -> vec3f {
  let v = F.table[i.x + i.y * ${n}u + i.z * ${n * n}u];${UNPACK}
}

fn F.run(uv: vec2f) -> vec4f {
  let c = sample_content(uv);
  let x = ${domain} * ${n - 1}.0;
  let i = min(vec3u(floor(x)), vec3u(${n - 2}u));
  let f = x - vec3f(i);
  let c00 = mix(F.at(i), F.at(i + vec3u(1u, 0u, 0u)), f.x);
  let c10 = mix(F.at(i + vec3u(0u, 1u, 0u)), F.at(i + vec3u(1u, 1u, 0u)), f.x);
  let c01 = mix(F.at(i + vec3u(0u, 0u, 1u)), F.at(i + vec3u(1u, 0u, 1u)), f.x);
  let c11 = mix(F.at(i + vec3u(0u, 1u, 1u)), F.at(i + vec3u(1u, 1u, 1u)), f.x);
  let graded = mix(mix(c00, c10, f.y), mix(c01, c11, f.y), f.z);
${finish}`;
}

const HALFTONE_SHAPES = ["circle", "square", "line"] as const;

type HalftoneOptions = {
  size?: number;
  spacing?: number;
  paper?: string;
  angle?: number;
  shape?: (typeof HALFTONE_SHAPES)[number];
  invert?: boolean;
  colorMode?: "source" | "solid";
  ink?: string;
};

function halftonePitch(size: number | undefined, spacing: number | undefined): number {
  if (size !== undefined && spacing !== undefined && size !== spacing) {
    throw new Error(`Fx.halftone: size and spacing are the same setting; give one, got ${size} and ${spacing}`);
  }
  return number("Fx.halftone", spacing !== undefined ? "spacing" : "size", spacing ?? size ?? 14, 2, 1000);
}

const BLUR_H_WGSL = `
fn F.run(uv: vec2f) -> vec4f {
  let r = U.radius;
  if (r <= 0.001) {
    return sample_content(uv);
  }
  let sigma = max(r * 0.5, 0.001);
  let inv = 1.0 / (2.0 * sigma * sigma);
  let step_x = r / 8.0 / max(nsh.size.x, 1.0);
  var sum = vec4f(0.0);
  var weight = 0.0;
  for (var i = -8; i <= 8; i++) {
    let d = f32(i) * (r / 8.0);
    let w = exp(-d * d * inv);
    sum += fx_premul(sample_content(uv + vec2f(f32(i) * step_x, 0.0))) * w;
    weight += w;
  }
  return fx_unpremul(sum / weight);
}
`;

const BLUR_V_WGSL = `
fn F.run(uv: vec2f) -> vec4f {
  let r = U.radius;
  if (r <= 0.001) {
    return sample_content(uv);
  }
  let sigma = max(r * 0.5, 0.001);
  let inv = 1.0 / (2.0 * sigma * sigma);
  let step_y = r / 8.0 / max(nsh.size.y, 1.0);
  var sum = vec4f(0.0);
  var weight = 0.0;
  for (var i = -8; i <= 8; i++) {
    let d = f32(i) * (r / 8.0);
    let w = exp(-d * d * inv);
    sum += fx_premul(sample_content(uv + vec2f(0.0, f32(i) * step_y))) * w;
    weight += w;
  }
  return fx_unpremul(sum / weight);
}
`;

const BRIGHTNESS_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  return vec4f(clamp(c.rgb * U.factor, vec3f(0.0), vec3f(1.0)), c.a);
}
`;

const CONTRAST_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  return vec4f(clamp((c.rgb - vec3f(0.5)) * U.factor + vec3f(0.5), vec3f(0.0), vec3f(1.0)), c.a);
}
`;

const SATURATE_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  return vec4f(clamp(mix(vec3f(fx_luma(c.rgb)), c.rgb, U.factor), vec3f(0.0), vec3f(1.0)), c.a);
}
`;

const HUE_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let a = U.degrees * 0.017453292519943295;
  let ca = cos(a);
  let sa = sin(a);
  let r = (0.213 + ca * 0.787 - sa * 0.213) * c.r + (0.715 - ca * 0.715 - sa * 0.715) * c.g + (0.072 - ca * 0.072 + sa * 0.928) * c.b;
  let g = (0.213 - ca * 0.213 + sa * 0.143) * c.r + (0.715 + ca * 0.285 + sa * 0.140) * c.g + (0.072 - ca * 0.072 - sa * 0.283) * c.b;
  let b = (0.213 - ca * 0.213 - sa * 0.787) * c.r + (0.715 - ca * 0.715 + sa * 0.715) * c.g + (0.072 + ca * 0.928 + sa * 0.072) * c.b;
  return vec4f(clamp(vec3f(r, g, b), vec3f(0.0), vec3f(1.0)), c.a);
}
`;

const GRAYSCALE_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  return vec4f(mix(c.rgb, vec3f(fx_luma(c.rgb)), U.amount), c.a);
}
`;

const SEPIA_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let s = vec3f(
    dot(c.rgb, vec3f(0.393, 0.769, 0.189)),
    dot(c.rgb, vec3f(0.349, 0.686, 0.168)),
    dot(c.rgb, vec3f(0.272, 0.534, 0.131)),
  );
  return vec4f(clamp(mix(c.rgb, s, U.amount), vec3f(0.0), vec3f(1.0)), c.a);
}
`;

const INVERT_WGSL = `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  return vec4f(mix(c.rgb, vec3f(1.0) - c.rgb, U.amount), c.a);
}
`;

export const Fx = {
  blur(radius: number = 4): Effect {
    const r = number("Fx.blur", "radius", radius, 0, 500);
    return css(`blur(${r}px)`, [
      { kind: "head", functions: BLUR_H_WGSL, fields: [field("radius", "f32", r)] },
      { kind: "head", functions: BLUR_V_WGSL, fields: [field("radius", "f32", r)] },
    ]);
  },
  brightness(factor: number = 1.2): Effect {
    const v = number("Fx.brightness", "factor", factor, 0, 10);
    return css(`brightness(${v})`, [{ kind: "color", functions: BRIGHTNESS_WGSL, fields: [field("factor", "f32", v)] }]);
  },
  contrast(factor: number = 1.2): Effect {
    const v = number("Fx.contrast", "factor", factor, 0, 10);
    return css(`contrast(${v})`, [{ kind: "color", functions: CONTRAST_WGSL, fields: [field("factor", "f32", v)] }]);
  },
  saturate(factor: number = 1.4): Effect {
    const v = number("Fx.saturate", "factor", factor, 0, 10);
    return css(`saturate(${v})`, [{ kind: "color", functions: SATURATE_WGSL, fields: [field("factor", "f32", v)] }]);
  },
  hue(degrees: number = 90): Effect {
    const v = number("Fx.hue", "degrees", degrees, -36000, 36000);
    return css(`hue-rotate(${v}deg)`, [{ kind: "color", functions: HUE_WGSL, fields: [field("degrees", "f32", v)] }]);
  },
  grayscale(amount: number = 1): Effect {
    const v = number("Fx.grayscale", "amount", amount, 0, 1);
    return css(`grayscale(${v})`, [{ kind: "color", functions: GRAYSCALE_WGSL, fields: [field("amount", "f32", v)] }]);
  },
  sepia(amount: number = 1): Effect {
    const v = number("Fx.sepia", "amount", amount, 0, 1);
    return css(`sepia(${v})`, [{ kind: "color", functions: SEPIA_WGSL, fields: [field("amount", "f32", v)] }]);
  },
  invert(amount: number = 1): Effect {
    const v = number("Fx.invert", "amount", amount, 0, 1);
    return css(`invert(${v})`, [{ kind: "color", functions: INVERT_WGSL, fields: [field("amount", "f32", v)] }]);
  },
  tint({ color = "#ff8a3d", amount = 0.6 }: { color?: string; amount?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let toned = U.color.rgb * fx_luma(c.rgb);
  return vec4f(mix(c.rgb, toned, U.amount), c.a);
}
`,
      [field("color", "vec4f", colorOf("Fx.tint", "color", color)), field("amount", "f32", number("Fx.tint", "amount", amount, 0, 1))],
    );
  },
  duotone({ dark = "#1b0b3b", light = "#ffd27a", amount = 1 }: { dark?: string; light?: string; amount?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let mapped = mix(U.dark.rgb, U.light.rgb, fx_luma(c.rgb));
  return vec4f(mix(c.rgb, mapped, U.amount), c.a);
}
`,
      [
        field("dark", "vec4f", colorOf("Fx.duotone", "dark", dark)),
        field("light", "vec4f", colorOf("Fx.duotone", "light", light)),
        field("amount", "f32", number("Fx.duotone", "amount", amount, 0, 1)),
      ],
    );
  },
  temperature(amount: number = 0.3): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let warm = vec3f(1.0 + 0.25 * U.amount, 1.0 + 0.04 * U.amount, 1.0 - 0.25 * U.amount);
  return vec4f(clamp(c.rgb * warm, vec3f(0.0), vec3f(1.0)), c.a);
}
`,
      [field("amount", "f32", number("Fx.temperature", "amount", amount, -1, 1))],
    );
  },
  vignette({ strength = 0.6, radius = 0.55, softness = 0.45 }: { strength?: number; radius?: number; softness?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let p = (uv - vec2f(0.5)) * vec2f(aspect, 1.0);
  let d = length(p) / sqrt(0.25 * (aspect * aspect + 1.0));
  let k = smoothstep(U.radius, U.radius + U.softness, d);
  return vec4f(c.rgb * (1.0 - U.strength * k), c.a);
}
`,
      [
        field("strength", "f32", number("Fx.vignette", "strength", strength, 0, 1)),
        field("radius", "f32", number("Fx.vignette", "radius", radius, 0, 2)),
        field("softness", "f32", number("Fx.vignette", "softness", softness, 0.001, 2)),
      ],
    );
  },
  chromaKey({ color = "#00ff00", tolerance = 0.15, softness = 0.1 }: { color?: string; tolerance?: number; softness?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let k = smoothstep(U.tolerance, U.tolerance + U.softness, distance(c.rgb, U.color.rgb));
  return vec4f(c.rgb, c.a * k);
}
`,
      [
        field("color", "vec4f", colorOf("Fx.chromaKey", "color", color)),
        field("tolerance", "f32", number("Fx.chromaKey", "tolerance", tolerance, 0, 1)),
        field("softness", "f32", number("Fx.chromaKey", "softness", softness, 0.001, 1)),
      ],
    );
  },
  posterize(levels: number = 6): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let steps = U.steps - 1.0;
  return vec4f(floor(c.rgb * steps + vec3f(0.5)) / steps, c.a);
}
`,
      [field("steps", "f32", integer("Fx.posterize", "levels", levels, 2, 256))],
    );
  },
  dither({ levels = 4 }: { levels?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.bayer(p: vec2f) -> f32 {
  var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
  let x = u32(p.x) % 4u;
  let y = u32(p.y) % 4u;
  return (m[y * 4u + x] + 0.5) / 16.0 - 0.5;
}

fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let steps = U.steps - 1.0;
  let pixel = floor(uv * nsh.size * nsh.scale);
  return vec4f(floor(c.rgb * steps + vec3f(0.5 + F.bayer(pixel))) / steps, c.a);
}
`,
      [field("steps", "f32", integer("Fx.dither", "levels", levels, 2, 256))],
    );
  },
  grain({ amount = 0.06, size = 1.5 }: { amount?: number; size?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let cell = floor(uv * nsh.size / U.size);
  let frame = floor(U.frame + 0.5) % 1013.0;
  let noise = fx_hash(cell + vec2f(frame * 0.37, frame * 0.61)) - 0.5;
  return vec4f(clamp(c.rgb + vec3f(noise * U.amount), vec3f(0.0), vec3f(1.0)), c.a);
}
`,
      [
        field("amount", "f32", number("Fx.grain", "amount", amount, 0, 1)),
        field("size", "f32", number("Fx.grain", "size", size, 0.5, 100)),
      ],
    );
  },
  scanlines({ opacity = 0.18, period = 3 }: { opacity?: number; period?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let wave = 0.5 + 0.5 * cos(6.2831853 * uv.y * nsh.size.y / U.period);
  return vec4f(c.rgb * (1.0 - U.opacity * (1.0 - wave)), c.a);
}
`,
      [
        field("opacity", "f32", number("Fx.scanlines", "opacity", opacity, 0, 1)),
        field("period", "f32", number("Fx.scanlines", "period", period, 1, 200)),
      ],
    );
  },
  lightLeak({ color = "#ff9a3c", intensity = 0.7, speed = 0.05, x = 0, y = 0.2, spread = 3 }: { color?: string; intensity?: number; speed?: number; x?: number; y?: number; spread?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let phase = 6.2831853 * U.speed * U.frame / U.fps;
  let origin = U.origin + vec2f(0.18 * sin(phase), 0.1 * cos(phase * 0.7));
  let p = (uv - origin) * vec2f(aspect, 1.0);
  let leak = clamp(U.color.rgb * exp(-dot(p, p) * U.spread) * U.intensity, vec3f(0.0), vec3f(1.0));
  return vec4f(vec3f(1.0) - (vec3f(1.0) - c.rgb) * (vec3f(1.0) - leak), c.a);
}
`,
      [
        field("color", "vec4f", colorOf("Fx.lightLeak", "color", color)),
        field("intensity", "f32", number("Fx.lightLeak", "intensity", intensity, 0, 4)),
        field("speed", "f32", number("Fx.lightLeak", "speed", speed, -10, 10)),
        field("origin", "vec2f", [number("Fx.lightLeak", "x", x, -2, 3), number("Fx.lightLeak", "y", y, -2, 3)]),
        field("spread", "f32", number("Fx.lightLeak", "spread", spread, 0.01, 100)),
      ],
    );
  },
  wave({ amplitude = 10, wavelength = 220, speed = 0.4 }: { amplitude?: number; wavelength?: number; speed?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let phase = 6.2831853 * U.speed * U.frame / U.fps;
  let offset = U.amplitude * sin(6.2831853 * uv.y * nsh.size.y / U.wavelength + phase) / nsh.size.x;
  return sample_content(vec2f(uv.x + offset, uv.y));
}
`,
      [
        field("amplitude", "f32", number("Fx.wave", "amplitude", amplitude, 0, 1000)),
        field("wavelength", "f32", number("Fx.wave", "wavelength", wavelength, 1, 100000)),
        field("speed", "f32", number("Fx.wave", "speed", speed, -100, 100)),
      ],
    );
  },
  ripple({ x = 0.5, y = 0.5, amplitude = 14, wavelength = 120, speed = 0.6, decay = 900 }: { x?: number; y?: number; amplitude?: number; wavelength?: number; speed?: number; decay?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let pos = uv * nsh.size;
  let delta = pos - U.center * nsh.size;
  let r = length(delta);
  let dir = delta / max(r, 0.0001);
  let wave = sin(6.2831853 * (r / U.wavelength - U.speed * U.frame / U.fps));
  let ramp = smoothstep(0.0, 0.5 * U.wavelength, r);
  let shifted = pos - dir * (U.amplitude * wave * ramp * exp(-r / U.decay));
  return sample_content(shifted / nsh.size);
}
`,
      [
        field("center", "vec2f", [number("Fx.ripple", "x", x, -2, 3), number("Fx.ripple", "y", y, -2, 3)]),
        field("amplitude", "f32", number("Fx.ripple", "amplitude", amplitude, 0, 1000)),
        field("wavelength", "f32", number("Fx.ripple", "wavelength", wavelength, 1, 100000)),
        field("speed", "f32", number("Fx.ripple", "speed", speed, -100, 100)),
        field("decay", "f32", number("Fx.ripple", "decay", decay, 1, 100000)),
      ],
    );
  },
  swirl({ angle = 90, radius = 600, x = 0.5, y = 0.5 }: { angle?: number; radius?: number; x?: number; y?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let center = U.center * nsh.size;
  let delta = uv * nsh.size - center;
  let k = clamp(1.0 - length(delta) / U.radius, 0.0, 1.0);
  let a = U.angle * k * k;
  let rotated = mat2x2<f32>(vec2f(cos(a), sin(a)), vec2f(-sin(a), cos(a))) * delta;
  return sample_content((center + rotated) / nsh.size);
}
`,
      [
        field("center", "vec2f", [number("Fx.swirl", "x", x, -2, 3), number("Fx.swirl", "y", y, -2, 3)]),
        field("angle", "f32", number("Fx.swirl", "angle", angle, -3600, 3600) * (Math.PI / 180)),
        field("radius", "f32", number("Fx.swirl", "radius", radius, 1, 100000)),
      ],
    );
  },
  fisheye(strength: number = 0.35): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let p = uv * 2.0 - vec2f(1.0);
  let k = 1.0 - U.strength * (1.0 - dot(p, p));
  return sample_content(p * k * 0.5 + vec2f(0.5));
}
`,
      [field("strength", "f32", number("Fx.fisheye", "strength", strength, 0, 1))],
    );
  },
  pixelate(size: number = 16): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let cell = floor(uv * nsh.size / U.size);
  return sample_content((cell + vec2f(0.5)) * U.size / nsh.size);
}
`,
      [field("size", "f32", number("Fx.pixelate", "size", size, 1, 10000))],
    );
  },
  mirror(axis: "x" | "y" | "both" = "x"): Effect {
    if (axis !== "x" && axis !== "y" && axis !== "both") {
      throw new Error(`Fx.mirror: axis must be "x", "y" or "both", got ${String(axis)}`);
    }
    const fold = axis === "x" ? [1, 0] : axis === "y" ? [0, 1] : [1, 1];
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let folded = vec2f(0.5) - abs(uv - vec2f(0.5));
  return sample_content(mix(uv, folded, U.fold));
}
`,
      [field("fold", "vec2f", fold)],
    );
  },
  kaleidoscope({ segments = 6, rotation = 0 }: { segments?: number; rotation?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.fold(p: vec2f) -> vec2f {
  return 1.0 - abs(1.0 - fract(p * 0.5) * 2.0);
}

fn F.run(uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let p = (uv - vec2f(0.5)) * vec2f(aspect, 1.0);
  let segment = 6.2831853 / U.segments;
  var a = atan2(p.y, p.x) + U.rotation;
  a = a - segment * floor(a / segment);
  a = abs(a - segment * 0.5);
  let q = vec2f(cos(a), sin(a)) * length(p);
  return sample_content(F.fold(q / vec2f(aspect, 1.0) + vec2f(0.5)));
}
`,
      [
        field("segments", "f32", integer("Fx.kaleidoscope", "segments", segments, 2, 64)),
        field("rotation", "f32", number("Fx.kaleidoscope", "rotation", rotation, -3600, 3600) * (Math.PI / 180)),
      ],
    );
  },
  glitch({ amount = 0.12, shift = 0.02, split = 0.006, bands = 40 }: { amount?: number; shift?: number; split?: number; bands?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let frame = floor(U.frame + 0.5) % 997.0;
  let band = floor(uv.y * U.bands);
  let live = step(1.0 - U.amount, fx_hash(vec2f(band, frame)));
  let offset = (fx_hash(vec2f(band + 5.0, frame)) * 2.0 - 1.0) * U.shift * live;
  let split = U.split * live;
  let x = uv.x + offset;
  let r = sample_content(vec2f(x + split, uv.y)).r;
  let g = sample_content(vec2f(x, uv.y));
  let b = sample_content(vec2f(x - split, uv.y)).b;
  return vec4f(r, g.g, b, g.a);
}
`,
      [
        field("amount", "f32", number("Fx.glitch", "amount", amount, 0, 1)),
        field("shift", "f32", number("Fx.glitch", "shift", shift, 0, 1)),
        field("split", "f32", number("Fx.glitch", "split", split, 0, 1)),
        field("bands", "f32", integer("Fx.glitch", "bands", bands, 1, 1000)),
      ],
    );
  },
  chromaticAberration(amount: number = 4): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let offset = (uv - vec2f(0.5)) * 2.0 * U.amount / nsh.size;
  let r = fx_premul(sample_content(uv + offset));
  let g = fx_premul(sample_content(uv));
  let b = fx_premul(sample_content(uv - offset));
  return fx_unpremul(vec4f(r.r, g.g, b.b, max(g.a, max(r.a, b.a))));
}
`,
      [field("amount", "f32", number("Fx.chromaticAberration", "amount", amount, 0, 1000))],
    );
  },
  halftone({ size, spacing, paper = "#ffffff", angle = 0, shape = "circle", invert = false, colorMode = "source", ink = "#000000" }: HalftoneOptions = {}): Effect {
    if (!HALFTONE_SHAPES.includes(shape)) {
      throw new Error(`Fx.halftone: shape must be "circle", "square" or "line", got ${String(shape)}`);
    }
    if (colorMode !== "source" && colorMode !== "solid") {
      throw new Error(`Fx.halftone: colorMode must be "source" or "solid", got ${String(colorMode)}`);
    }
    if (typeof invert !== "boolean") throw new Error(`Fx.halftone: invert must be true or false, got ${String(invert)}`);
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let co = cos(U.angle);
  let si = sin(U.angle);
  let p = uv * nsh.size;
  let grid = vec2f(co * p.x + si * p.y, -si * p.x + co * p.y) / U.size;
  let cell = floor(grid);
  let centre = (cell + vec2f(0.5)) * U.size;
  let picked = sample_content(vec2f(co * centre.x - si * centre.y, si * centre.x + co * centre.y) / nsh.size);
  let tone = clamp(1.0 - fx_luma(picked.rgb), 0.0, 1.0);
  let amount = mix(tone, 1.0 - tone, U.invert);
  let f = fract(grid) - vec2f(0.5);
  var d = length(f);
  var radius = 0.5 * sqrt(amount);
  if (U.shape == 1.0) {
    d = max(abs(f.x), abs(f.y));
  } else if (U.shape == 2.0) {
    d = abs(f.y);
    radius = 0.5 * amount;
  }
  let pixel = 1.0 / (U.size * nsh.scale);
  let dot = 1.0 - smoothstep(radius - pixel, radius + pixel, d);
  let color = mix(picked.rgb, U.ink.rgb, U.solid);
  return vec4f(mix(U.paper.rgb, color, dot), picked.a);
}
`,
      [
        field("size", "f32", halftonePitch(size, spacing)),
        field("paper", "vec4f", colorOf("Fx.halftone", "paper", paper)),
        field("ink", "vec4f", colorOf("Fx.halftone", "ink", ink)),
        field("angle", "f32", number("Fx.halftone", "angle", angle, -3600, 3600) * (Math.PI / 180)),
        field("shape", "f32", HALFTONE_SHAPES.indexOf(shape)),
        field("invert", "f32", invert ? 1 : 0),
        field("solid", "f32", colorMode === "solid" ? 1 : 0),
      ],
    );
  },
  crt({ curvature = 0.12, scanlines = 0.2, vignette = 0.5 }: { curvature?: number; scanlines?: number; vignette?: number } = {}): Effect {
    const barrel = `
fn F.run(uv: vec2f) -> vec4f {
  let p = uv * 2.0 - vec2f(1.0);
  let src = p * (1.0 + U.curvature * dot(p, p)) * 0.5 + vec2f(0.5);
  if (any(src < vec2f(0.0)) || any(src > vec2f(1.0))) {
    return vec4f(0.0, 0.0, 0.0, 1.0);
  }
  return sample_content(src);
}
`;
    const curve = number("Fx.crt", "curvature", curvature, 0, 1);
    const lines = Fx.scanlines({ opacity: scanlines, period: 3 }).steps[0];
    const corner = Fx.vignette({ strength: vignette, radius: 0.5, softness: 0.5 }).steps[0];
    return {
      steps: [{ kind: "head", functions: barrel, fields: [field("curvature", "f32", curve)] }, lines, corner],
    };
  },
  vhs({ burst = 0.08, jitter = 10, bleed = 1.5 }: { burst?: number; jitter?: number; bleed?: number } = {}): Effect {
    const head = wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let frame = floor(U.frame + 0.5) % 997.0;
  let line = floor(uv.y * nsh.size.y);
  let live = step(1.0 - U.burst, fx_hash(vec2f(floor(line / 6.0), frame)));
  let offset = (fx_hash(vec2f(line, frame * 3.0)) - 0.5) * U.jitter * live / nsh.size.x;
  let x = uv.x + offset;
  let spread = U.bleed / nsh.size.x;
  let r = sample_content(vec2f(x + spread, uv.y)).r;
  let g = sample_content(vec2f(x, uv.y));
  let b = sample_content(vec2f(x - spread, uv.y)).b;
  return vec4f(r, g.g, b, g.a);
}
`,
      [
        field("burst", "f32", number("Fx.vhs", "burst", burst, 0, 1)),
        field("jitter", "f32", number("Fx.vhs", "jitter", jitter, 0, 500)),
        field("bleed", "f32", number("Fx.vhs", "bleed", bleed, 0, 100)),
      ],
    );
    return { steps: [...head.steps, ...Fx.scanlines({ opacity: 0.1, period: 2 }).steps, ...Fx.grain({ amount: 0.06, size: 1.5 }).steps] };
  },
  edge({ amount = 0.8 }: { amount?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.lum(p: vec2f) -> f32 {
  let s = sample_content(p);
  return fx_luma(s.rgb) * s.a;
}

fn F.run(uv: vec2f) -> vec4f {
  let t = 1.0 / nsh.size;
  let tl = F.lum(uv + vec2f(-t.x, -t.y));
  let tc = F.lum(uv + vec2f(0.0, -t.y));
  let tr = F.lum(uv + vec2f(t.x, -t.y));
  let cl = F.lum(uv + vec2f(-t.x, 0.0));
  let cr = F.lum(uv + vec2f(t.x, 0.0));
  let bl = F.lum(uv + vec2f(-t.x, t.y));
  let bc = F.lum(uv + vec2f(0.0, t.y));
  let br = F.lum(uv + vec2f(t.x, t.y));
  let gx = (tr + 2.0 * cr + br) - (tl + 2.0 * cl + bl);
  let gy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);
  let magnitude = clamp(length(vec2f(gx, gy)), 0.0, 1.0);
  let c = sample_content(uv);
  return vec4f(mix(c.rgb, vec3f(1.0), magnitude * U.amount), c.a);
}
`,
      [field("amount", "f32", number("Fx.edge", "amount", amount, 0, 1))],
    );
  },
  emboss({ strength = 1, angle = 135 }: { strength?: number; angle?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let offset = vec2f(cos(U.angle), sin(U.angle)) * 1.5 / nsh.size;
  let ahead = sample_content(uv + offset);
  let behind = sample_content(uv - offset);
  let c = sample_content(uv);
  let relief = clamp(0.5 + U.strength * (fx_luma(ahead.rgb) * ahead.a - fx_luma(behind.rgb) * behind.a), 0.0, 1.0);
  return vec4f(vec3f(relief), c.a);
}
`,
      [
        field("strength", "f32", number("Fx.emboss", "strength", strength, 0, 10)),
        field("angle", "f32", number("Fx.emboss", "angle", angle, -3600, 3600) * (Math.PI / 180)),
      ],
    );
  },
  bloom({ intensity = 0.8, threshold = 0.6, radius = 14 }: { intensity?: number; threshold?: number; radius?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let c = fx_premul(sample_content(uv));
  var glow = vec3f(0.0);
  for (var i = 0; i < 24; i++) {
    let fi = f32(i);
    let r = sqrt((fi + 0.5) / 24.0) * U.radius;
    let a = fi * 2.3999632;
    let s = sample_content(uv + vec2f(cos(a), sin(a)) * r / nsh.size);
    glow += max(s.rgb - vec3f(U.threshold), vec3f(0.0)) * s.a;
  }
  let g = glow / 24.0 * U.intensity;
  let a = clamp(c.a + max(g.r, max(g.g, g.b)) * (1.0 - c.a), 0.0, 1.0);
  return fx_unpremul(vec4f(min(c.rgb + g, vec3f(a)), a));
}
`,
      [
        field("intensity", "f32", number("Fx.bloom", "intensity", intensity, 0, 10)),
        field("threshold", "f32", number("Fx.bloom", "threshold", threshold, 0, 1)),
        field("radius", "f32", number("Fx.bloom", "radius", radius, 0, 1000)),
      ],
    );
  },
  sharpen(amount: number = 0.6): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let t = 1.0 / nsh.size;
  let c = fx_premul(sample_content(uv));
  let around = (fx_premul(sample_content(uv + vec2f(t.x, 0.0))) + fx_premul(sample_content(uv - vec2f(t.x, 0.0)))
    + fx_premul(sample_content(uv + vec2f(0.0, t.y))) + fx_premul(sample_content(uv - vec2f(0.0, t.y)))) * 0.25;
  let s = c + (c - around) * U.amount;
  let a = clamp(s.a, 0.0, 1.0);
  return fx_unpremul(vec4f(clamp(s.rgb, vec3f(0.0), vec3f(a)), a));
}
`,
      [field("amount", "f32", number("Fx.sharpen", "amount", amount, 0, 10))],
    );
  },
  zoomBlur({ strength = 0.2, x = 0.5, y = 0.5 }: { strength?: number; x?: number; y?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  var sum = vec4f(0.0);
  for (var i = 0; i < 16; i++) {
    let t = f32(i) / 15.0;
    sum += fx_premul(sample_content(mix(uv, U.center, U.strength * t)));
  }
  return fx_unpremul(sum / 16.0);
}
`,
      [
        field("strength", "f32", number("Fx.zoomBlur", "strength", strength, 0, 1)),
        field("center", "vec2f", [number("Fx.zoomBlur", "x", x, -2, 3), number("Fx.zoomBlur", "y", y, -2, 3)]),
      ],
    );
  },
  lut({ cube, intensity = 1 }: { cube: string; intensity?: number }): Effect {
    return solo(lutOf(cube), [field("intensity", "f32", number("Fx.lut", "intensity", intensity, 0, 1))]);
  },
  levels({ black = 0, white = 1, gamma = 1, outBlack = 0, outWhite = 1 }: { black?: number; white?: number; gamma?: number; outBlack?: number; outWhite?: number } = {}): Effect {
    const low = number("Fx.levels", "black", black, 0, 1);
    const high = number("Fx.levels", "white", white, 0, 1);
    if (!(high > low)) throw new Error(`Fx.levels: white must be above black, got ${high} and ${low}`);
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let v = clamp((c.rgb - vec3f(U.black)) / (U.white - U.black), vec3f(0.0), vec3f(1.0));
  let curved = select(vec3f(0.0), pow(max(v, vec3f(1e-8)), vec3f(1.0 / U.gamma)), v > vec3f(0.0));
  return vec4f(mix(vec3f(U.outBlack), vec3f(U.outWhite), curved), c.a);
}
`,
      [
        field("black", "f32", low),
        field("white", "f32", high),
        field("gamma", "f32", number("Fx.levels", "gamma", gamma, 0.01, 10)),
        field("outBlack", "f32", number("Fx.levels", "outBlack", outBlack, 0, 1)),
        field("outWhite", "f32", number("Fx.levels", "outWhite", outWhite, 0, 1)),
      ],
    );
  },
  vibrance({ amount = 0.5 }: { amount?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let saturation = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
  let grey = vec3f(fx_luma(c.rgb));
  return vec4f(clamp(mix(grey, c.rgb, 1.0 + U.amount * (1.0 - saturation)), vec3f(0.0), vec3f(1.0)), c.a);
}
`,
      [field("amount", "f32", number("Fx.vibrance", "amount", amount, -1, 1))],
    );
  },
  tiltShift({ focus = 0.5, range = 0.15, blur = 8, angle = 0 }: { focus?: number; range?: number; blur?: number; angle?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let across = vec2f(-sin(U.angle), cos(U.angle));
  let d = abs(dot((uv - vec2f(0.5, U.focus)) * vec2f(aspect, 1.0), across));
  let radius = U.blur * smoothstep(U.range, U.range + max(U.range, 0.05), d);
  var sum = vec4f(0.0);
  for (var i = 0; i < 24; i++) {
    let fi = f32(i);
    let r = sqrt((fi + 0.5) / 24.0) * radius;
    let a = fi * 2.3999632;
    sum += fx_premul(sample_content(uv + vec2f(cos(a), sin(a)) * r / nsh.size));
  }
  return fx_unpremul(sum / 24.0);
}
`,
      [
        field("focus", "f32", number("Fx.tiltShift", "focus", focus, -1, 2)),
        field("range", "f32", number("Fx.tiltShift", "range", range, 0, 2)),
        field("blur", "f32", number("Fx.tiltShift", "blur", blur, 0, 200)),
        field("angle", "f32", number("Fx.tiltShift", "angle", angle, -3600, 3600) * (Math.PI / 180)),
      ],
    );
  },
  lensBlur({ radius = 8, threshold = 0.8 }: { radius?: number; threshold?: number } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.run(uv: vec2f) -> vec4f {
  var sum = vec4f(0.0);
  var total = 0.0;
  for (var i = 0; i < 32; i++) {
    let fi = f32(i);
    let r = sqrt((fi + 0.5) / 32.0) * U.radius;
    let a = fi * 2.3999632;
    let s = sample_content(uv + vec2f(cos(a), sin(a)) * r / nsh.size);
    let w = 1.0 + 6.0 * max(fx_luma(s.rgb) - U.threshold, 0.0) * s.a;
    sum += fx_premul(s) * w;
    total += w;
  }
  return fx_unpremul(sum / total);
}
`,
      [
        field("radius", "f32", number("Fx.lensBlur", "radius", radius, 0, 200)),
        field("threshold", "f32", number("Fx.lensBlur", "threshold", threshold, 0, 1)),
      ],
    );
  },
  filmGrain({ amount = 0.08, size = 1.5 }: { amount?: number; size?: number } = {}): Effect {
    return wgsl(
      "color",
      `
fn F.run(c: vec4f, uv: vec2f) -> vec4f {
  let frame = floor(U.frame + 0.5) % 1013.0;
  let p = uv * nsh.size / U.size;
  let shift = vec2f(frame * 17.31, frame * 9.73);
  let noise = fx_vnoise(p + shift) * 0.6 + fx_vnoise(p * 2.03 + shift.yx + vec2f(31.7)) * 0.4 - 0.5;
  let l = fx_luma(c.rgb);
  let weight = 4.0 * l * (1.0 - l);
  return vec4f(clamp(c.rgb + vec3f(noise * U.amount * weight), vec3f(0.0), vec3f(1.0)), c.a);
}
`,
      [
        field("amount", "f32", number("Fx.filmGrain", "amount", amount, 0, 1)),
        field("size", "f32", number("Fx.filmGrain", "size", size, 0.5, 100)),
      ],
    );
  },
  anamorphicFlare({ threshold = 0.75, intensity = 0.8, length = 0.35, color = "#7fb2ff" }: { threshold?: number; intensity?: number; length?: number; color?: string } = {}): Effect {
    return wgsl(
      "head",
      `
fn F.bright(p: vec2f) -> f32 {
  let s = sample_content(p);
  return max(fx_luma(s.rgb) - U.threshold, 0.0) * s.a;
}

fn F.run(uv: vec2f) -> vec4f {
  let c = fx_premul(sample_content(uv));
  let reach = U.length / 32.0;
  var streak = F.bright(uv);
  for (var i = 1; i <= 32; i++) {
    let t = f32(i) / 32.0;
    let w = (1.0 - t) * (1.0 - t);
    streak += (F.bright(uv + vec2f(f32(i) * reach, 0.0)) + F.bright(uv - vec2f(f32(i) * reach, 0.0))) * w;
  }
  let g = U.color.rgb * streak / 4.0 * U.intensity;
  let a = clamp(c.a + max(g.r, max(g.g, g.b)) * (1.0 - c.a), 0.0, 1.0);
  return fx_unpremul(vec4f(min(c.rgb + g, vec3f(a)), a));
}
`,
      [
        field("threshold", "f32", number("Fx.anamorphicFlare", "threshold", threshold, 0, 1)),
        field("intensity", "f32", number("Fx.anamorphicFlare", "intensity", intensity, 0, 10)),
        field("length", "f32", number("Fx.anamorphicFlare", "length", length, 0, 2)),
        field("color", "vec4f", colorOf("Fx.anamorphicFlare", "color", color)),
      ],
    );
  },
};


const UNIFORM_LIMIT = 4096;

const FIELD_LAYOUT: Record<FieldType, { readonly size: number; readonly align: number }> = {
  f32: { size: 4, align: 4 },
  vec2f: { size: 8, align: 8 },
  vec4f: { size: 16, align: 16 },
};

type Uniforms = Record<string, UniformInput>;

type Slot = { readonly index: number; readonly functions: string };

type ShaderPass = {
  readonly kind: "shader";
  readonly source: string;
  readonly slots: readonly Slot[];
  readonly usesTime: boolean;
  readonly usesRate: boolean;
};

type CssPass = { readonly kind: "css"; readonly indices: readonly number[] };

type Pass = ShaderPass | CssPass;

function isEffect(value: unknown): value is Effect {
  return typeof value === "object" && value !== null && Array.isArray((value as { steps?: unknown }).steps);
}

function stepsOf(chain: readonly Effect[], forSplit = false): EffectStep[] {
  if (!Array.isArray(chain)) throw new Error(`<Effects>: chain must be an array of effects, got ${String(chain)}`);
  return chain.flatMap((effect, item) => {
    if (!isEffect(effect)) throw new Error(`<Effects>: chain item ${item} is not an effect; build it with Fx, such as Fx.blur(4)`);
    if (!forSplit) return effect.steps;
    return effect.steps.flatMap((step): readonly EffectStep[] =>
      step.kind === "css" && step.splitSteps !== undefined ? step.splitSteps : [step],
    );
  });
}

function uniformBytes(types: readonly FieldType[]): number {
  let end = 0;
  for (const type of types) {
    const { size, align } = FIELD_LAYOUT[type];
    end = Math.ceil(end / align) * align + size;
  }
  return Math.ceil(end / 16) * 16;
}

function planPasses(steps: readonly EffectStep[], hasSplit = false): number[][] {
  const plan: number[][] = [];
  let group: number[] = [];
  let types: FieldType[] = [];
  let groupIsCss = false;
  let groupAlone = false;
  const overhead: FieldType[] = hasSplit ? ["f32", "f32", "f32", "f32"] : ["f32", "f32"];
  steps.forEach((step, index) => {
    const css = step.kind === "css";
    const stepTypes: FieldType[] = step.kind === "css" ? [] : step.fields.map((item) => item.wgsl);
    const fits = uniformBytes([...types, ...stepTypes, ...overhead]) <= UNIFORM_LIMIT;
    if (group.length > 0 && (css !== groupIsCss || step.kind === "head" || !fits || groupAlone)) {
      plan.push(group);
      group = [];
      types = [];
    }
    const bytes = uniformBytes([...types, ...stepTypes, ...overhead]);
    if (bytes > UNIFORM_LIMIT) {
      throw new Error(`<Effects>: chain step ${index} needs ${bytes} bytes of uniforms; a shader pass takes at most ${UNIFORM_LIMIT}`);
    }
    group.push(index);
    types.push(...stepTypes);
    groupIsCss = css;
    groupAlone = step.kind !== "css" && step.alone === true;
  });
  if (group.length > 0) plan.push(group);
  return plan;
}

function shaderPass(steps: readonly EffectStep[], indices: readonly number[], hasSplit = false): ShaderPass {
  const declarations: string[] = [];
  const slots: Slot[] = [];
  let body = "";
  for (const index of indices) {
    const step = steps[index];
    if (step.kind === "css") throw new Error(`<Effects>: a css filter cannot share a shader pass`);
    const names = new Set(step.fields.map((item) => item.name));
    body += step.functions
      .replace(/\bF\.(\w+)/g, (_match, name: string) => `fx${index}_${name}`)
      .replace(/\bsample_content\(/g, "fx_sample(")
      .replace(/\bU\.(\w+)/g, (_match, name: string) => {
        if (name === "frame" || name === "fps") return `uniforms.${name}`;
        if (!names.has(name)) throw new Error(`<Effects>: an effect reads the uniform ${name}, which it does not declare`);
        return `uniforms.fx${index}_${name}`;
      });
    slots.push({ index, functions: step.functions });
    for (const item of step.fields) declarations.push(`  fx${index}_${item.name}: ${item.wgsl},`);
  }
  const usesTime = body.includes("uniforms.frame");
  const usesRate = body.includes("uniforms.fps");
  if (usesTime) declarations.push("  frame: f32,");
  if (usesRate) declarations.push("  fps: f32,");
  if (hasSplit) {
    declarations.push("  fx_split: f32,");
    declarations.push("  fx_split_side: f32,");
  }
  const struct = declarations.length > 0 ? `struct Uniforms {\n${declarations.join("\n")}\n}\n` : "";
  const first = indices[0];
  const lines: string[] = [];
  if (hasSplit) {
    lines.push(
      "  let fx_active = select(uv.x >= uniforms.fx_split, uv.x < uniforms.fx_split, uniforms.fx_split_side < 0.5);",
      "  if (!fx_active) { return sample_content(uv); }",
    );
  }
  lines.push(steps[first].kind === "head" ? `  var c = fx${first}_run(uv);` : "  var c = sample_content(uv);");
  for (const index of indices) {
    if (steps[index].kind === "color") lines.push(`  c = fx${index}_run(c, uv);`);
  }
  const sampler = hasSplit ? SPLIT_SAMPLE : SAMPLE;
  const source = `${PRELUDE}\n${struct}${sampler}\n${body}\nfn shade(uv: vec2f) -> vec4f {\n${lines.join("\n")}\n  return c;\n}\n`;
  return { kind: "shader", source, slots, usesTime, usesRate };
}

function passesOf(chain: readonly Effect[], time: AnimatedNode | undefined, hasSplit = false): Pass[] {
  const steps = stepsOf(chain, hasSplit);
  return planPasses(steps, hasSplit).map((indices): Pass => {
    if (steps[indices[0]].kind === "css") return { kind: "css", indices };
    const pass = shaderPass(steps, indices, hasSplit);
    if (pass.usesTime && time === undefined) {
      throw new Error("<Effects>: a time-based effect must render inside a <Composition>");
    }
    return pass;
  });
}

function stepsAt(chain: readonly Effect[], count: number, hasSplit = false): EffectStep[] {
  const steps = stepsOf(chain, hasSplit);
  if (steps.length !== count) {
    throw new Error(`<Effects>: the chain changed from ${count} to ${steps.length} steps; keep the same effects in the same order`);
  }
  return steps;
}

function filterOf(chain: readonly Effect[], pass: CssPass, count: number): string {
  const steps = stepsAt(chain, count);
  return pass.indices
    .map((index) => {
      const step = steps[index];
      if (step.kind !== "css") {
        throw new Error(`<Effects>: chain step ${index} changed between frames; keep the same effects in the same order`);
      }
      return step.filter;
    })
    .join(" ");
}

type SplitSpec = { readonly split: number; readonly side: number };

function splitSideValue(value: EffectsSplitSide | undefined): number {
  const side = value ?? "right";
  if (side !== "right" && side !== "left") {
    throw new Error(`<Effects>: splitSide must be "right" or "left", got ${JSON.stringify(value)}`);
  }
  return side === "left" ? 0 : 1;
}

function splitSpecOf(
  split: number | (() => number | undefined) | undefined,
  splitSide: EffectsSplitSide | undefined,
): SplitSpec {
  const side = splitSideValue(splitSide);
  const resolved = typeof split === "function" ? split() : split;
  if (resolved === undefined) return { split: side < 0.5 ? 1 : 0, side };
  return { split: number("<Effects>", "split", resolved, 0, 1), side };
}

function uniformsOf(
  chain: readonly Effect[],
  pass: ShaderPass,
  time: AnimatedNode | undefined,
  fps: number,
  count: number,
  splitSpec?: SplitSpec,
): Uniforms {
  const steps = stepsAt(chain, count, splitSpec !== undefined);
  const uniforms: Uniforms = {};
  for (const slot of pass.slots) {
    const step = steps[slot.index];
    if (step.kind === "css" || step.functions !== slot.functions) {
      throw new Error(`<Effects>: chain step ${slot.index} changed between frames; keep the same effects in the same order`);
    }
    for (const item of step.fields) uniforms[`fx${slot.index}_${item.name}`] = item.value;
  }
  if (pass.usesTime && time !== undefined) uniforms.frame = time;
  if (pass.usesRate) uniforms.fps = fps;
  if (splitSpec !== undefined) {
    uniforms.fx_split = splitSpec.split;
    uniforms.fx_split_side = splitSpec.side;
  }
  return uniforms;
}

export type EffectsSplitSide = "right" | "left";

export type EffectsProps = {
  chain: readonly Effect[];
  split?: number | (() => number | undefined);
  splitSide?: EffectsSplitSide;
  style?: ViewStyle;
  children?: unknown;
};

export function Effects(props: EffectsProps) {
  if (isAudioPass()) return <View>{props.children}</View>;
  const time = FrameContext().animated;
  const fps = ConfigContext().fps;
  const hasSplit = props.split !== undefined;
  if (props.splitSide !== undefined) splitSideValue(props.splitSide);
  if (hasSplit) splitSpecOf(props.split, props.splitSide);
  const count = stepsOf(props.chain, hasSplit).length;
  let content: unknown = props.children;
  for (const pass of passesOf(props.chain, time, hasSplit)) {
    content =
      pass.kind === "css"
        ? cssLayer(props, pass, count, content)
        : shaderLayer(props, pass, count, time, fps, hasSplit, content);
  }
  return <View style={{ ...FILL, ...props.style }}>{content}</View>;
}

function cssLayer(props: EffectsProps, pass: CssPass, count: number, content: unknown): JSX.Element {
  return <View style={{ ...FILL, filter: filterOf(props.chain, pass, count) }}>{content}</View>;
}

function shaderLayer(
  props: EffectsProps,
  pass: ShaderPass,
  count: number,
  time: AnimatedNode | undefined,
  fps: number,
  hasSplit: boolean,
  content: unknown,
): JSX.Element {
  const splitSpec = (): SplitSpec | undefined => (hasSplit ? splitSpecOf(props.split, props.splitSide) : undefined);
  return (
    <ShaderEffect source={pass.source} uniforms={uniformsOf(props.chain, pass, time, fps, count, splitSpec())} style={FILL}>
      {content}
    </ShaderEffect>
  );
}

export type GlassProps = {
  blur?: number;
  saturate?: number;
  radius?: number;
  tint?: string;
  edge?: string;
  style?: ViewStyle;
  children?: unknown;
};

export function Glass(props: GlassProps) {
  if (isAudioPass()) return <View>{props.children}</View>;
  return <View style={glassStyle(props)}>{props.children}</View>;
}

function isLightGround(): boolean {
  const ambient = ambientStyle();
  if (ambient === null) return false;
  const hex = ambient.palette.ground;
  const r = Number.parseInt(hex.slice(1, 3), 16);
  const g = Number.parseInt(hex.slice(3, 5), 16);
  const b = Number.parseInt(hex.slice(5, 7), 16);
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255 > 0.5;
}

function glassStyle(props: GlassProps): ViewStyle {
  const light = isLightGround();
  const blur = number("<Glass>", "blur", props.blur ?? 20, 0, 200);
  const saturate = number("<Glass>", "saturate", props.saturate ?? 1.35, 0, 10);
  const radius = number("<Glass>", "radius", props.radius ?? 24, 0, 100000);
  const defaultTint = light ? "rgba(255, 255, 255, 0.62)" : "rgba(255, 255, 255, 0.08)";
  const defaultEdge = light ? "rgba(15, 23, 42, 0.12)" : "rgba(255, 255, 255, 0.18)";
  const tint = colorOf("<Glass>", "tint", props.tint ?? defaultTint);
  const edge = colorOf("<Glass>", "edge", props.edge ?? defaultEdge);
  const sheen = light
    ? "linear-gradient(180deg, rgba(255, 255, 255, 0.42) 0%, rgba(255, 255, 255, 0) 48%)"
    : "linear-gradient(180deg, rgba(255, 255, 255, 0.12) 0%, rgba(255, 255, 255, 0.02) 44%, rgba(255, 255, 255, 0) 100%)";
  const shadow = light
    ? "inset 0 1px 0 rgba(255, 255, 255, 0.85), 0 12px 32px rgba(15, 23, 42, 0.1)"
    : "inset 0 1px 0 rgba(255, 255, 255, 0.28), 0 18px 48px rgba(0, 0, 0, 0.32)";
  return {
    borderRadius: radius,
    borderWidth: 1,
    borderColor: edge,
    backgroundColor: tint,
    backgroundImage: sheen,
    backdropFilter: `blur(${blur}px) saturate(${saturate})`,
    boxShadow: shadow,
    overflow: "hidden",
    ...props.style,
  };
}

export interface LoupeProps {
  size?: number;
  zoom?: number;
  focusX: number | (() => number);
  focusY: number | (() => number);
  contentWidth: number;
  contentHeight: number;
  borderColor?: string;
  borderWidth?: number;
  crosshair?: boolean;
  label?: string;
  style?: ViewStyle;
  children?: JSX.Element;
}

export function Loupe(props: LoupeProps) {
  if (isAudioPass()) return null;
  const size = number("<Loupe>", "size", props.size ?? 220, 16, 10000);
  const zoom = props.zoom ?? 2.2;
  if (typeof zoom !== "number" || !Number.isFinite(zoom) || !(zoom > 1) || zoom > 100) {
    throw new Error(`<Loupe>: zoom must be a finite number above 1 and at most 100, got ${String(zoom)}`);
  }
  const contentWidth = number("<Loupe>", "contentWidth", props.contentWidth, 1, 100000);
  const contentHeight = number("<Loupe>", "contentHeight", props.contentHeight, 1, 100000);
  const borderWidth = number("<Loupe>", "borderWidth", props.borderWidth ?? 3, 0, 100);
  const borderColor = colorOf("<Loupe>", "borderColor", props.borderColor ?? "rgba(255, 255, 255, 0.85)");
  const crosshair = props.crosshair ?? true;
  const radius = size / 2;
  const readFocus = (label: string, raw: number | (() => number)): number => {
    const value = typeof raw === "function" ? raw() : raw;
    return number("<Loupe>", label, value, -1e9, 1e9);
  };
  const contentStyle = (): ViewStyle => {
    const fx = readFocus("focusX", props.focusX);
    const fy = readFocus("focusY", props.focusY);
    return {
      position: "absolute",
      left: 0,
      top: 0,
      width: contentWidth,
      height: contentHeight,
      transformOrigin: "0px 0px",
      transform: `translate(${radius - fx * zoom}px, ${radius - fy * zoom}px) scale(${zoom})`,
    };
  };
  const tickGap = 4;
  const tickLen = 9;
  const tickColor = "rgba(255, 255, 255, 0.65)";
  const hasLabel = typeof props.label === "string" && props.label.trim() !== "";
  return (
    <View style={{ width: size, alignItems: "center", ...props.style }}>
      <View
        style={{
          width: size,
          height: size,
          borderRadius: radius,
          overflow: "hidden",
          position: "relative",
          backgroundColor: "#090d16",
          boxShadow: "0 16px 40px rgba(0, 0, 0, 0.45)",
        }}
      >
        <View style={contentStyle()}>{props.children}</View>
        {crosshair ? (
          <View style={FILL}>
            <View
              style={{
                position: "absolute",
                left: radius - tickGap - tickLen,
                top: radius - 0.5,
                width: tickLen,
                height: 1,
                backgroundColor: tickColor,
              }}
            />
            <View
              style={{
                position: "absolute",
                left: radius + tickGap,
                top: radius - 0.5,
                width: tickLen,
                height: 1,
                backgroundColor: tickColor,
              }}
            />
            <View
              style={{
                position: "absolute",
                left: radius - 0.5,
                top: radius - tickGap - tickLen,
                width: 1,
                height: tickLen,
                backgroundColor: tickColor,
              }}
            />
            <View
              style={{
                position: "absolute",
                left: radius - 0.5,
                top: radius + tickGap,
                width: 1,
                height: tickLen,
                backgroundColor: tickColor,
              }}
            />
          </View>
        ) : null}
        <View
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width: size,
            height: size,
            borderRadius: radius,
            borderWidth,
            borderColor,
            boxShadow: "inset 0 1px 0 rgba(255, 255, 255, 0.35)",
          }}
        />
      </View>
      {hasLabel ? (
        <View
          style={{
            marginTop: 10,
            paddingHorizontal: 12,
            paddingVertical: 5,
            borderRadius: 999,
            backgroundColor: "rgba(10, 15, 28, 0.86)",
            borderWidth: 1,
            borderColor: "rgba(255, 255, 255, 0.16)",
          }}
        >
          <Text
            style={{
              color: "#f8fafc",
              fontSize: Math.max(14, Math.round(size * 0.1)),
              fontWeight: 600,
              letterSpacing: 1,
              textTransform: "uppercase",
            }}
          >
            {props.label}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

const REVEAL_KINDS = [
  "left",
  "right",
  "top",
  "bottom",
  "top-left",
  "top-right",
  "bottom-left",
  "bottom-right",
  "circle",
  "ellipse",
  "clock",
  "split",
] as const;

export type RevealKind = (typeof REVEAL_KINDS)[number];

const REVEAL_DIRECTIONS: Partial<Record<RevealKind, string>> = {
  left: "to right",
  right: "to left",
  top: "to bottom",
  bottom: "to top",
  "top-left": "to bottom right",
  "top-right": "to bottom left",
  "bottom-left": "to top right",
  "bottom-right": "to top left",
};

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function percent(value: number): string {
  return `${(clamp01(value) * 100).toFixed(3)}%`;
}

function degrees(value: number): string {
  return `${(clamp01(value) * 360).toFixed(3)}deg`;
}

function revealMask(kind: RevealKind, progress: number, softness: number): string {
  const edge = progress * (1 + softness) - softness;
  const far = edge + softness;
  const direction = REVEAL_DIRECTIONS[kind];
  if (direction !== undefined) {
    return `linear-gradient(${direction}, #000 ${percent(edge)}, transparent ${percent(far)})`;
  }
  if (kind === "circle" || kind === "ellipse") {
    return `radial-gradient(${kind} farthest-corner at 50% 50%, #000 ${percent(edge)}, transparent ${percent(far)})`;
  }
  if (kind === "clock") {
    return `conic-gradient(#000 ${degrees(edge)}, transparent ${degrees(far)})`;
  }
  const inner = Math.max(0, edge) / 2;
  const outer = Math.max(0, far) / 2;
  return `linear-gradient(to right, transparent ${percent(0.5 - outer)}, #000 ${percent(0.5 - inner)}, #000 ${percent(0.5 + inner)}, transparent ${percent(0.5 + outer)})`;
}

function smoothstep(progress: number): number {
  return progress * progress * (3 - 2 * progress);
}

export type RevealProps = {
  kind: RevealKind;
  start?: number;
  durationInFrames?: number;
  softness?: number;
  easing?: (progress: number) => number;
  style?: ViewStyle;
  children?: unknown;
};

function revealMaskAt(props: RevealProps, frame: number): string {
  if (!REVEAL_KINDS.includes(props.kind)) {
    throw new Error(`<Reveal>: kind must be one of ${REVEAL_KINDS.join(", ")}, got ${String(props.kind)}`);
  }
  const start = number("<Reveal>", "start", props.start ?? 0, -1e9, 1e9);
  const duration = integer("<Reveal>", "durationInFrames", props.durationInFrames ?? 30, 1, 1e9);
  const softness = number("<Reveal>", "softness", props.softness ?? 0.12, 0, 1);
  const progress = interpolate(frame, [start, start + duration], [0, 1], {
    easing: props.easing ?? smoothstep,
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  return progress >= 1 ? "none" : revealMask(props.kind, progress, softness);
}

export function Reveal(props: RevealProps) {
  if (isAudioPass()) return <View>{props.children}</View>;
  const local = FrameContext();
  return (
    <View style={{ ...FILL, ...props.style, maskImage: revealMaskAt(props, local.frame()) }}>
      {props.children}
    </View>
  );
}

export type ClipToProps = {
  circle?: number;
  rounded?: number;
  path?: string;
  box?: readonly [number, number];
  feather?: number;
  style?: ViewStyle;
  children?: unknown;
};

const PATH_TOKEN = /[A-Za-z]|[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?/g;

const MAX_CLIP_POINTS = 128;

const MAX_CURVE_SEGMENTS = 24;

function hullLength(...points: number[]): number {
  let total = 0;
  for (let i = 2; i + 1 < points.length; i += 2) {
    total += Math.hypot(points[i] - points[i - 2], points[i + 1] - points[i - 1]);
  }
  return total;
}

function curveSegments(control: number[], extent: number): number {
  const segments = Math.ceil((hullLength(...control) / extent) * MAX_CURVE_SEGMENTS);
  return Math.min(MAX_CURVE_SEGMENTS, Math.max(2, segments));
}

function outlineOf(d: string, extent: number): number[] {
  const unread = d.replace(PATH_TOKEN, "").replace(/[\s,]/g, "");
  if (unread !== "") throw new Error(`<ClipTo>: the path has text it cannot read: ${unread}`);
  const tokens = d.match(PATH_TOKEN) ?? [];
  if (!/^[Mm]$/.test(tokens[0] ?? "")) {
    throw new Error(`<ClipTo>: the path must start with M, got ${tokens[0] ?? "an empty path"}`);
  }
  const points: number[] = [];
  let at = 0;
  let command = "";
  let x = 0;
  let y = 0;
  let startX = 0;
  let startY = 0;
  let subpaths = 0;
  const next = (): number => {
    const token = tokens[at];
    const value = token === undefined ? Number.NaN : Number(token);
    if (!Number.isFinite(value)) {
      throw new Error(`<ClipTo>: the path needs a number here, got ${token ?? "the end of the path"}`);
    }
    at++;
    return value;
  };
  const add = (px: number, py: number) => {
    points.push(px, py);
    x = px;
    y = py;
  };
  while (at < tokens.length) {
    if (/^[A-Za-z]$/.test(tokens[at])) command = tokens[at++];
    if (command === "") throw new Error(`<ClipTo>: the path needs a command before ${tokens[at]}`);
    const relative = command === command.toLowerCase();
    const ox = relative ? x : 0;
    const oy = relative ? y : 0;
    switch (command.toUpperCase()) {
      case "M": {
        subpaths++;
        if (subpaths > 1) throw new Error("<ClipTo>: the path has more than one subpath; give one closed outline");
        add(ox + next(), oy + next());
        startX = x;
        startY = y;
        command = relative ? "l" : "L";
        break;
      }
      case "L":
        add(ox + next(), oy + next());
        break;
      case "H":
        add(ox + next(), y);
        break;
      case "V":
        add(x, oy + next());
        break;
      case "C": {
        const [x0, y0] = [x, y];
        const c1x = ox + next();
        const c1y = oy + next();
        const c2x = ox + next();
        const c2y = oy + next();
        const ex = ox + next();
        const ey = oy + next();
        const segments = curveSegments([x0, y0, c1x, c1y, c2x, c2y, ex, ey], extent);
        for (let step = 1; step <= segments; step++) {
          const t = step / segments;
          const u = 1 - t;
          add(
            u * u * u * x0 + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * ex,
            u * u * u * y0 + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * ey,
          );
        }
        break;
      }
      case "Q": {
        const [x0, y0] = [x, y];
        const cx = ox + next();
        const cy = oy + next();
        const ex = ox + next();
        const ey = oy + next();
        const segments = curveSegments([x0, y0, cx, cy, ex, ey], extent);
        for (let step = 1; step <= segments; step++) {
          const t = step / segments;
          const u = 1 - t;
          add(u * u * x0 + 2 * u * t * cx + t * t * ex, u * u * y0 + 2 * u * t * cy + t * t * ey);
        }
        break;
      }
      case "Z":
        x = startX;
        y = startY;
        command = "";
        break;
      default:
        throw new Error(`<ClipTo>: path command "${command}" is not supported; use M, L, H, V, C, Q and Z`);
    }
    if (points.length / 2 > MAX_CLIP_POINTS) {
      throw new Error(`<ClipTo>: the path has more than ${MAX_CLIP_POINTS} points; simplify it`);
    }
  }
  if (points.length < 6) throw new Error("<ClipTo>: the path needs at least three points");
  return points;
}

function packCorners(points: readonly number[]): number[][] {
  const corners: number[][] = [];
  for (let i = 0; i < points.length; i += 4) {
    corners.push([points[i], points[i + 1], points[i + 2] ?? 0, points[i + 3] ?? 0]);
  }
  return corners;
}

const CLIP_SOURCE = String.raw`
struct Uniforms {
  points: array<vec4f, 64>,
  box: vec2f,
  count: u32,
}

fn corner(j: u32) -> vec2f {
  let pair = uniforms.points[j / 2u];
  if (j % 2u == 0u) {
    return pair.xy;
  }
  return pair.zw;
}

fn shade(uv: vec2f) -> vec4f {
  let p = uv * uniforms.box;
  let scale = nsh.size.x / uniforms.box.x * nsh.scale;
  var inside = false;
  var nearest = 1.0e9;
  for (var j = 0u; j < uniforms.count; j++) {
    let a = corner(j);
    let b = corner((j + 1u) % uniforms.count);
    let e = b - a;
    let w = p - a;
    let t = clamp(dot(w, e) / max(dot(e, e), 1.0e-12), 0.0, 1.0);
    nearest = min(nearest, length(w - e * t));
    if ((a.y > p.y) != (b.y > p.y)) {
      let crossing = a.x + (p.y - a.y) * e.x / e.y;
      if (p.x < crossing) {
        inside = !inside;
      }
    }
  }
  let sd = select(-nearest, nearest, inside);
  let coverage = clamp(0.5 + sd * scale, 0.0, 1.0);
  let c = sample_content(uv);
  return vec4f(c.rgb, c.a * coverage);
}
`;

function boxOf(box: readonly [number, number] | undefined): [number, number] {
  const [width, height] = box ?? [100, 100];
  return [
    number("<ClipTo>", "box width", width, Number.EPSILON, 100000),
    number("<ClipTo>", "box height", height, Number.EPSILON, 100000),
  ];
}

function circleMask(circle: number, feather: number): string {
  const radius = number("<ClipTo>", "circle", circle, 0, 1);
  const edge = number("<ClipTo>", "feather", feather, 0, 1);
  if (radius === 0) return "linear-gradient(transparent, transparent)";
  return `radial-gradient(circle closest-side at 50% 50%, #000 ${percent(radius)}, transparent ${percent(radius + edge)})`;
}

export function ClipTo(props: ClipToProps) {
  if (isAudioPass()) return <View>{props.children}</View>;
  const given = [props.circle, props.rounded, props.path].filter((value) => value !== undefined).length;
  if (given !== 1) throw new Error(`<ClipTo>: give exactly one of circle, rounded or path, got ${given}`);
  if (props.circle !== undefined) {
    return (
      <View style={{ ...FILL, ...props.style, maskImage: circleMask(props.circle, props.feather ?? 0.01) }}>
        {props.children}
      </View>
    );
  }
  if (props.rounded !== undefined) {
    return (
      <View
        style={{
          ...FILL,
          ...props.style,
          borderRadius: number("<ClipTo>", "rounded", props.rounded, 0, 100000),
          overflow: "hidden",
        }}
      >
        {props.children}
      </View>
    );
  }
  const shape = (): Uniforms => {
    const box = boxOf(props.box);
    const outline = outlineOf(props.path ?? "", Math.max(box[0], box[1]));
    return { points: packCorners(outline), box, count: outline.length / 2 };
  };
  return (
    <ShaderEffect
      source={CLIP_SOURCE}
      uniforms={shape()}
      style={{ ...FILL, ...props.style }}
    >
      {props.children}
    </ShaderEffect>
  );
}

const FILL_HELPERS = String.raw`
fn fill_ramp(t: f32) -> vec3f {
  let x = clamp(t, 0.0, 1.0) * 3.0;
  let i = min(u32(floor(x)), 2u);
  return mix(uniforms.palette[i].rgb, uniforms.palette[i + 1u].rgb, x - f32(i));
}

fn fill_tri(t: f32) -> f32 {
  return 1.0 - abs(2.0 * fract(t) - 1.0);
}
`;

function fillSource(fields: string, body: string): string {
  return `${PRELUDE}\nstruct Uniforms {\n  frame: f32,\n  fps: f32,\n${fields}\n}\n${FILL_HELPERS}\n${body}`;
}

const PLASMA = fillSource(
  "  speed: f32,\n  scale: f32,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let p = (uv - vec2f(0.5)) * vec2f(aspect, 1.0) * uniforms.scale;
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  var v = sin(p.x * 1.3 + t * 0.9) + sin(p.y * 1.7 - t * 0.7);
  v += sin((p.x + p.y) * 0.9 + t * 0.6);
  v += sin(length(p) * 1.8 - t * 1.1);
  return vec4f(fill_ramp(fill_tri(v / 8.0 + 0.5)), 1.0);
}
`,
);

const STARFIELD = fillSource(
  "  speed: f32,\n  density: f32,\n  seed: f32,\n  background: vec4f,\n  palette: array<vec4f, 4>,",
  String.raw`
fn star_layer(uv: vec2f, cells: f32, drift: f32, t: f32, seed: f32) -> vec3f {
  let aspect = nsh.size.x / nsh.size.y;
  var p = (uv - vec2f(0.5)) * vec2f(aspect, 1.0) * cells;
  p.y += drift * t;
  let base = floor(p);
  var color = vec3f(0.0);
  for (var j = -1; j <= 1; j++) {
    for (var i = -1; i <= 1; i++) {
      let cell = base + vec2f(f32(i), f32(j));
      let h = fx_hash(cell + vec2f(seed));
      if (h > uniforms.density) {
        continue;
      }
      let jitter = vec2f(fx_hash(cell + vec2f(seed + 3.1)), fx_hash(cell + vec2f(seed + 7.7))) - vec2f(0.5);
      let d = length(p - (cell + vec2f(0.5) + jitter * 0.6));
      let twinkle = 0.75 + 0.25 * sin(t * (2.0 + 4.0 * h) + h * 40.0);
      let star = 1.0 - smoothstep(0.0, 0.14, d);
      color += uniforms.palette[u32(h * 40.0) % 4u].rgb * star * twinkle;
    }
  }
  return color;
}

fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  var color = uniforms.background.rgb;
  color += star_layer(uv, 14.0, 0.5, t, 3.0 + uniforms.seed) * 0.5;
  color += star_layer(uv, 8.0, 1.0, t, 17.0 + uniforms.seed) * 0.8;
  color += star_layer(uv, 4.0, 2.0, t, 41.0 + uniforms.seed);
  return vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0);
}
`,
);

const AURORA = fillSource(
  "  speed: f32,\n  intensity: f32,\n  background: vec4f,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  var color = uniforms.background.rgb * (1.0 - 0.5 * uv.y);
  for (var i = 0; i < 4; i++) {
    let fi = f32(i);
    let x = uv.x * 2.2 + fi * 1.7;
    let wobble = fx_fbm(vec2f(x * 0.6 + t * 0.07, fi * 2.3 + t * 0.04));
    let center = 0.18 + 0.12 * fi + 0.2 * (wobble - 0.5) + 0.04 * sin(x * 1.3 + t * 0.5 + fi);
    let q = (uv.y - center) / (0.05 + 0.05 * wobble);
    let curtain = 0.5 + 0.5 * sin(uv.x * 9.0 + wobble * 6.0 + t + fi * 2.0);
    let band = exp(-q * q) * (0.45 + 0.55 * curtain);
    color += uniforms.palette[i].rgb * band * uniforms.intensity;
  }
  return vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0);
}
`,
);

const VORONOI = fillSource(
  "  speed: f32,\n  scale: f32,\n  seed: f32,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  let p = vec2f(uv.x * aspect, uv.y) * uniforms.scale;
  let base = floor(p);
  var nearest = 8.0;
  var second = 8.0;
  var owner = vec2f(0.0);
  for (var j = -1; j <= 1; j++) {
    for (var i = -1; i <= 1; i++) {
      let cell = base + vec2f(f32(i), f32(j));
      let r = vec2f(fx_hash(cell + vec2f(uniforms.seed)), fx_hash(cell + vec2f(uniforms.seed + 13.7)));
      let site = cell + vec2f(0.5) + 0.4 * sin(t * (0.6 + r) + 6.2831853 * r);
      let d = distance(p, site);
      if (d < nearest) {
        second = nearest;
        nearest = d;
        owner = cell;
      } else if (d < second) {
        second = d;
      }
    }
  }
  let tone = fx_hash(owner + vec2f(uniforms.seed + 5.0));
  let rim = smoothstep(0.0, 0.14, second - nearest);
  return vec4f(fill_ramp(tone) * (0.4 + 0.6 * rim), 1.0);
}
`,
);

const LIGHT_RAYS = fillSource(
  "  speed: f32,\n  rays: f32,\n  origin: vec2f,\n  background: vec4f,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let aspect = nsh.size.x / nsh.size.y;
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  let p = (uv - uniforms.origin) * vec2f(aspect, 1.0);
  let angle = atan2(p.x, -p.y);
  let beams = 0.5 + 0.5 * sin(angle * uniforms.rays + 0.8 * sin(t * 0.7));
  let drift = 0.5 + 0.5 * sin(angle * uniforms.rays * 0.43 - t * 0.5 + 1.3);
  let shaft = pow(clamp(0.65 * beams + 0.35 * drift, 0.0, 1.0), 3.0);
  let light = uniforms.palette[0].rgb * shaft * exp(-length(p) * 1.4) * 1.1;
  return vec4f(clamp(uniforms.background.rgb + light, vec3f(0.0), vec3f(1.0)), 1.0);
}
`,
);

const DOT_GRID = fillSource(
  "  speed: f32,\n  spacing: f32,\n  background: vec4f,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  let grid = uv * nsh.size / uniforms.spacing;
  let cell = floor(grid);
  let center = nsh.size / (2.0 * uniforms.spacing);
  let wave = 0.5 + 0.5 * sin(distance(cell, center) * 0.35 - t * 2.0);
  let radius = mix(0.08, 0.42, wave);
  let pixel = 1.0 / (uniforms.spacing * nsh.scale);
  let disc = 1.0 - smoothstep(radius - pixel, radius + pixel, distance(fract(grid), vec2f(0.5)));
  return vec4f(mix(uniforms.background.rgb, uniforms.palette[0].rgb, disc * (0.45 + 0.55 * wave)), 1.0);
}
`,
);

const MESH_GRADIENT = fillSource(
  "  speed: f32,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  var anchors = array<vec2f, 4>(vec2f(0.15, 0.2), vec2f(0.85, 0.25), vec2f(0.8, 0.85), vec2f(0.2, 0.8));
  var total = vec3f(0.0);
  var weight = 0.0;
  for (var i = 0; i < 4; i++) {
    let fi = f32(i);
    let site = anchors[i] + 0.14 * vec2f(sin(t * (0.6 + 0.15 * fi) + fi * 1.7), cos(t * (0.5 + 0.2 * fi) + fi * 2.3));
    let d = uv - site;
    let w = 1.0 / (dot(d, d) + 0.03);
    total += uniforms.palette[i].rgb * w;
    weight += w;
  }
  return vec4f(total / weight, 1.0);
}
`,
);

const ANIMATED_GRADIENT = fillSource(
  "  speed: f32,\n  angle: f32,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  let along = dot(uv - vec2f(0.5), vec2f(cos(uniforms.angle), sin(uniforms.angle))) + 0.5;
  return vec4f(fill_ramp(fill_tri(along - t * 0.08)), 1.0);
}
`,
);

const WAVES = fillSource(
  "  speed: f32,\n  amplitude: f32,\n  frequency: f32,\n  background: vec4f,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  let aa = 1.0 / nsh.size.y;
  var color = uniforms.background.rgb;
  for (var i = 0; i < 4; i++) {
    let fi = f32(i);
    let level = 0.42 + 0.15 * fi;
    let crest = level + uniforms.amplitude / nsh.size.y * sin(6.2831853 * uniforms.frequency * uv.x * (1.0 + 0.15 * fi) + t * (0.9 + 0.35 * fi) + fi * 1.9);
    let below = smoothstep(crest - aa, crest + aa, uv.y);
    color = mix(color, uniforms.palette[i].rgb, below);
  }
  return vec4f(color, 1.0);
}
`,
);

const NOISE_FILL = fillSource(
  "  speed: f32,\n  scale: f32,\n  seed: f32,\n  palette: array<vec4f, 4>,",
  String.raw`
fn shade(uv: vec2f) -> vec4f {
  let t = uniforms.frame / uniforms.fps * uniforms.speed;
  let aspect = nsh.size.x / nsh.size.y;
  let p = vec2f(uv.x * aspect, uv.y) * uniforms.scale + vec2f(uniforms.seed * 17.0, uniforms.seed * 5.0);
  let warp = vec2f(fx_fbm(p + vec2f(0.0, t * 0.3)), fx_fbm(p + vec2f(5.2, 1.3 - t * 0.2)));
  let n = fx_fbm(p + 1.8 * warp + vec2f(t * 0.1));
  return vec4f(fill_ramp(clamp(n * 1.25 - 0.1, 0.0, 1.0)), 1.0);
}
`,
);

export type FillOptions = { colors?: readonly string[]; speed?: number; style?: ViewStyle };

const PALETTE_SIZE = 4;

function paletteOf(who: string, colors: readonly string[] | undefined, fallback: readonly string[]): string[] {
  const list = colorList(who, "colors", [...(colors ?? fallback)]);
  return Array.from({ length: PALETTE_SIZE }, (_unused, index) => list[index % list.length]);
}

function timeOf(who: string): AnimatedNode {
  const animated = FrameContext().animated;
  if (animated === undefined) throw new Error(`${who} must render inside a <Composition>`);
  return animated;
}

function FillBox(props: { source: string; uniforms: Uniforms; style?: ViewStyle }) {
  if (isAudioPass()) return null;
  return <Shader source={props.source} uniforms={props.uniforms} style={{ ...FILL, ...props.style }} />;
}

export type PlasmaProps = FillOptions & { scale?: number };

export function Plasma(props: PlasmaProps) {
  return (
    <FillBox
      source={PLASMA}
      uniforms={{
        frame: timeOf("<Plasma>"),
        fps: ConfigContext().fps,
        speed: number("<Plasma>", "speed", props.speed ?? 1, -20, 20),
        scale: number("<Plasma>", "scale", props.scale ?? 3, 0.05, 100),
        palette: paletteOf("<Plasma>", props.colors, ["#7c3aed", "#ec4899", "#f97316", "#38bdf8"]),
      }}
      style={props.style}
    />
  );
}

export type StarfieldProps = FillOptions & { density?: number; background?: string; seed?: number };

export function Starfield(props: StarfieldProps) {
  return (
    <FillBox
      source={STARFIELD}
      uniforms={{
        frame: timeOf("<Starfield>"),
        fps: ConfigContext().fps,
        speed: number("<Starfield>", "speed", props.speed ?? 1, -20, 20),
        density: number("<Starfield>", "density", props.density ?? 0.35, 0, 1),
        seed: integer("<Starfield>", "seed", props.seed ?? 1, 0, 100000),
        background: colorOf("<Starfield>", "background", props.background ?? "#05070d"),
        palette: paletteOf("<Starfield>", props.colors, ["#ffffff", "#bae6fd", "#fde68a", "#c4b5fd"]),
      }}
      style={props.style}
    />
  );
}

export type AuroraProps = FillOptions & { intensity?: number; background?: string };

export function Aurora(props: AuroraProps) {
  return (
    <FillBox
      source={AURORA}
      uniforms={{
        frame: timeOf("<Aurora>"),
        fps: ConfigContext().fps,
        speed: number("<Aurora>", "speed", props.speed ?? 1, -20, 20),
        intensity: number("<Aurora>", "intensity", props.intensity ?? 1, 0, 10),
        background: colorOf("<Aurora>", "background", props.background ?? "#02060c"),
        palette: paletteOf("<Aurora>", props.colors, ["#34d399", "#22d3ee", "#a78bfa", "#f472b6"]),
      }}
      style={props.style}
    />
  );
}

export type VoronoiProps = FillOptions & { scale?: number; seed?: number };

export function Voronoi(props: VoronoiProps) {
  return (
    <FillBox
      source={VORONOI}
      uniforms={{
        frame: timeOf("<Voronoi>"),
        fps: ConfigContext().fps,
        speed: number("<Voronoi>", "speed", props.speed ?? 1, -20, 20),
        scale: number("<Voronoi>", "scale", props.scale ?? 6, 0.1, 200),
        seed: integer("<Voronoi>", "seed", props.seed ?? 1, 0, 100000),
        palette: paletteOf("<Voronoi>", props.colors, ["#f97316", "#facc15", "#ef4444", "#fb7185"]),
      }}
      style={props.style}
    />
  );
}

export type LightRaysProps = FillOptions & { rays?: number; origin?: readonly [number, number]; background?: string };

export function LightRays(props: LightRaysProps) {
  const origin = (): readonly [number, number] => props.origin ?? [0.5, -0.15];
  return (
    <FillBox
      source={LIGHT_RAYS}
      uniforms={{
        frame: timeOf("<LightRays>"),
        fps: ConfigContext().fps,
        speed: number("<LightRays>", "speed", props.speed ?? 1, -20, 20),
        rays: integer("<LightRays>", "rays", props.rays ?? 14, 1, 200),
        origin: [number("<LightRays>", "origin x", origin()[0], -2, 3), number("<LightRays>", "origin y", origin()[1], -2, 3)],
        background: colorOf("<LightRays>", "background", props.background ?? "#0b0f1a"),
        palette: paletteOf("<LightRays>", props.colors, ["#fde68a", "#fbbf24", "#fff7ed"]),
      }}
      style={props.style}
    />
  );
}

export type DotGridProps = FillOptions & { spacing?: number; background?: string };

export function DotGrid(props: DotGridProps) {
  return (
    <FillBox
      source={DOT_GRID}
      uniforms={{
        frame: timeOf("<DotGrid>"),
        fps: ConfigContext().fps,
        speed: number("<DotGrid>", "speed", props.speed ?? 1, -20, 20),
        spacing: number("<DotGrid>", "spacing", props.spacing ?? 28, 2, 1000),
        background: colorOf("<DotGrid>", "background", props.background ?? "#0f172a"),
        palette: paletteOf("<DotGrid>", props.colors, ["#7dd3fc"]),
      }}
      style={props.style}
    />
  );
}

export function MeshGradient(props: FillOptions) {
  return (
    <FillBox
      source={MESH_GRADIENT}
      uniforms={{
        frame: timeOf("<MeshGradient>"),
        fps: ConfigContext().fps,
        speed: number("<MeshGradient>", "speed", props.speed ?? 1, -20, 20),
        palette: paletteOf("<MeshGradient>", props.colors, ["#f472b6", "#818cf8", "#34d399", "#fbbf24"]),
      }}
      style={props.style}
    />
  );
}

export type AnimatedGradientProps = FillOptions & { angle?: number };

export function AnimatedGradient(props: AnimatedGradientProps) {
  return (
    <FillBox
      source={ANIMATED_GRADIENT}
      uniforms={{
        frame: timeOf("<AnimatedGradient>"),
        fps: ConfigContext().fps,
        speed: number("<AnimatedGradient>", "speed", props.speed ?? 1, -20, 20),
        angle: number("<AnimatedGradient>", "angle", props.angle ?? 135, -3600, 3600) * (Math.PI / 180),
        palette: paletteOf("<AnimatedGradient>", props.colors, ["#f97316", "#ec4899", "#6366f1", "#06b6d4"]),
      }}
      style={props.style}
    />
  );
}

export type WavesProps = FillOptions & { amplitude?: number; frequency?: number; background?: string };

export function Waves(props: WavesProps) {
  return (
    <FillBox
      source={WAVES}
      uniforms={{
        frame: timeOf("<Waves>"),
        fps: ConfigContext().fps,
        speed: number("<Waves>", "speed", props.speed ?? 1, -20, 20),
        amplitude: number("<Waves>", "amplitude", props.amplitude ?? 40, 0, 1000),
        frequency: number("<Waves>", "frequency", props.frequency ?? 2, 0, 100),
        background: colorOf("<Waves>", "background", props.background ?? "#0f172a"),
        palette: paletteOf("<Waves>", props.colors, ["#0ea5e9", "#0284c7", "#1d4ed8", "#1e3a8a"]),
      }}
      style={props.style}
    />
  );
}

export type NoiseFillProps = FillOptions & { scale?: number; seed?: number };

export function NoiseFill(props: NoiseFillProps) {
  return (
    <FillBox
      source={NOISE_FILL}
      uniforms={{
        frame: timeOf("<NoiseFill>"),
        fps: ConfigContext().fps,
        speed: number("<NoiseFill>", "speed", props.speed ?? 1, -20, 20),
        scale: number("<NoiseFill>", "scale", props.scale ?? 3, 0.05, 200),
        seed: integer("<NoiseFill>", "seed", props.seed ?? 1, 0, 100000),
        palette: paletteOf("<NoiseFill>", props.colors, ["#0f172a", "#7c3aed", "#f472b6", "#fde68a"]),
      }}
      style={props.style}
    />
  );
}


type Painter = (cx: CanvasRenderingContext2D, width: number, height: number, time: number) => void;

export type ParticleOptions = {
  count?: number;
  seed?: number;
  colors?: readonly string[];
  speed?: number;
  style?: ViewStyle;
};

export type ConfettiProps = ParticleOptions & { gravity?: number };
export type SnowProps = { count?: number; seed?: number; color?: string; speed?: number; wind?: number; style?: ViewStyle };
export type RainProps = { count?: number; seed?: number; color?: string; speed?: number; slant?: number; style?: ViewStyle };
export type SparksProps = ParticleOptions & { origin?: readonly [number, number]; gravity?: number };
export type BubblesProps = ParticleOptions;
export type FireworksProps = ParticleOptions & { gravity?: number; period?: number };
export type EmbersProps = ParticleOptions;

const CONFETTI_COLORS = ["#f43f5e", "#f59e0b", "#22c55e", "#38bdf8", "#a855f7", "#facc15"];
const SPARK_COLORS = ["#fde68a", "#fdba74", "#fca5a5", "#ffffff"];
const EMBER_COLORS = ["#fb923c", "#f97316", "#fde047", "#fca5a5"];
const BUBBLE_COLORS = ["#bae6fd", "#7dd3fc", "#e0f2fe"];
const FIREWORK_COLORS = ["#fde68a", "#fb7185", "#93c5fd", "#c4b5fd", "#ffffff"];

function unit(seed: number, index: number, salt: number): number {
  let h = Math.imul(seed | 0, 0x9e3779b1) ^ Math.imul(index | 0, 0x85ebca77) ^ Math.imul(salt | 0, 0xc2b2ae3d);
  h ^= h >>> 16;
  h = Math.imul(h, 0x7feb352d);
  h ^= h >>> 15;
  h = Math.imul(h, 0x846ca68b);
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}

function wrap(value: number): number {
  return value - Math.floor(value);
}

function drift(velocity: number, acceleration: number, damping: number, age: number): number {
  const settle = (1 - Math.exp(-damping * age)) / damping;
  return (acceleration / damping) * age + (velocity - acceleration / damping) * settle;
}

function cycleAge(time: number, period: number, seed: number, index: number): { cycle: number; age: number } {
  const shifted = time + unit(seed, index, 0) * period;
  const cycle = Math.floor(shifted / period);
  return { cycle, age: shifted - cycle * period };
}

function disc(cx: CanvasRenderingContext2D, x: number, y: number, radius: number, color: string, alpha: number): void {
  cx.globalAlpha = alpha;
  cx.fillStyle = color;
  cx.beginPath();
  cx.arc(x, y, radius, 0, Math.PI * 2);
  cx.fill();
}

function particleCount(who: string, value: number | undefined, fallback: number): number {
  return integer(who, "count", value ?? fallback, 1, 5000);
}

function particleSeed(who: string, value: number | undefined): number {
  return integer(who, "seed", value ?? 1, 0, 2147483647);
}

function particleColors(who: string, values: readonly string[] | undefined, fallback: readonly string[]): string[] {
  const list = values ?? fallback;
  if (list.length < 1 || list.length > 16) throw new Error(`${who}: colors takes from 1 to 16 colors, got ${list.length}`);
  return list.map((value) => colorOf(who, "colors", value));
}

function ParticleLayer(props: { paint: Painter; style?: ViewStyle }) {
  if (isAudioPass()) return null;
  const frame = FrameContext().frame;
  const fps = ConfigContext().fps;
  return (
    <Canvas
      style={{ ...FILL, ...props.style }}
      draw={(cx, size) => {
        props.paint(cx, size.width, size.height, frame() / fps);
      }}
    />
  );
}

function confettiPainter(who: string, options: ConfettiProps): Painter {
  const count = particleCount(who, options.count, 120);
  const seed = particleSeed(who, options.seed);
  const colors = particleColors(who, options.colors, CONFETTI_COLORS);
  const gravity = number(who, "gravity", options.gravity ?? 1, 0, 10);
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  const lifetime = 4;
  return (cx, width, height, time) => {
    const scale = height / 1080;
    for (let index = 0; index < count; index++) {
      const { cycle, age } = cycleAge(time, lifetime, seed, index);
      const id = index + cycle * count;
      const x = unit(seed, id, 1) * width + drift((unit(seed, id, 2) - 0.5) * 0.4 * width * speed, 0, 1.6, age);
      const y = -0.04 * height + drift((0.2 + 0.25 * unit(seed, id, 3)) * height * speed, 0.55 * height * gravity, 1.6, age);
      const angle = unit(seed, id, 4) * Math.PI * 2 + (unit(seed, id, 5) - 0.5) * 10 * age;
      const flip = Math.cos(unit(seed, id, 6) * Math.PI * 2 + (4 + 6 * unit(seed, id, 7)) * age);
      const w = (10 + 8 * unit(seed, id, 8)) * scale;
      const h = w * 0.45;
      const cosA = Math.cos(angle);
      const sinA = Math.sin(angle);
      cx.globalAlpha = Math.min(1, (lifetime - age) / 0.6);
      cx.fillStyle = colors[id % colors.length];
      cx.setTransform(cosA * flip, sinA * flip, -sinA, cosA, x, y);
      cx.fillRect(-w / 2, -h / 2, w, h);
    }
    cx.setTransform(1, 0, 0, 1, 0, 0);
    cx.globalAlpha = 1;
  };
}

function snowPainter(who: string, options: SnowProps): Painter {
  const count = particleCount(who, options.count, 140);
  const seed = particleSeed(who, options.seed);
  const color = colorOf(who, "color", options.color ?? "#ffffff");
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  const wind = number(who, "wind", options.wind ?? 0.012, -1, 1);
  return (cx, width, height, time) => {
    const scale = height / 1080;
    const pad = 8 * scale;
    cx.setTransform(1, 0, 0, 1, 0, 0);
    cx.globalAlpha = 0.85;
    cx.fillStyle = color;
    cx.beginPath();
    for (let index = 0; index < count; index++) {
      const radius = (1.5 + 3.5 * unit(seed, index, 1)) * scale;
      const y = wrap(unit(seed, index, 2) + (0.035 + 0.05 * unit(seed, index, 3)) * speed * time) * (height + 2 * pad) - pad;
      const sway = (0.008 + 0.012 * unit(seed, index, 4)) * width;
      const x =
        wrap(unit(seed, index, 5) + wind * time) * width +
        sway * Math.sin((0.8 + 1.2 * unit(seed, index, 6)) * time + unit(seed, index, 7) * Math.PI * 2);
      cx.moveTo(x + radius, y);
      cx.arc(x, y, radius, 0, Math.PI * 2);
    }
    cx.fill();
    cx.globalAlpha = 1;
  };
}

function rainPainter(who: string, options: RainProps): Painter {
  const count = particleCount(who, options.count, 200);
  const seed = particleSeed(who, options.seed);
  const color = colorOf(who, "color", options.color ?? "#a5c8ff");
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  const slant = number(who, "slant", options.slant ?? 12, -60, 60) * (Math.PI / 180);
  return (cx, width, height, time) => {
    const scale = height / 1080;
    cx.setTransform(1, 0, 0, 1, 0, 0);
    cx.globalAlpha = 0.5;
    cx.strokeStyle = color;
    cx.lineWidth = Math.max(1, 1.6 * scale);
    cx.beginPath();
    for (let index = 0; index < count; index++) {
      const length = (30 + 50 * unit(seed, index, 1)) * scale;
      const travel = height + length;
      const fall = (1.1 + 0.6 * unit(seed, index, 2)) * speed * height * time;
      const y = wrap((unit(seed, index, 3) * travel + fall) / travel) * travel - length;
      const x = unit(seed, index, 4) * width;
      cx.moveTo(x, y);
      cx.lineTo(x + Math.sin(slant) * length, y + Math.cos(slant) * length);
    }
    cx.stroke();
    cx.globalAlpha = 1;
  };
}

const GLOW_LAYERS: readonly (readonly [number, number])[] = [
  [4, 0.08],
  [2, 0.3],
  [1, 1],
];

function glowLine(
  cx: CanvasRenderingContext2D,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  width: number,
  alpha: number,
  color: string,
): void {
  cx.strokeStyle = color;
  cx.beginPath();
  cx.moveTo(x0, y0);
  cx.lineTo(x1, y1);
  for (const [thickness, strength] of GLOW_LAYERS) {
    cx.globalAlpha = alpha * strength;
    cx.lineWidth = width * thickness;
    cx.stroke();
  }
  disc(cx, x1, y1, width * 1.5, color, alpha * 0.35);
  disc(cx, x1, y1, width * 0.6, "#ffffff", alpha);
}

function sparksPainter(who: string, options: SparksProps): Painter {
  const count = particleCount(who, options.count, 120);
  const seed = particleSeed(who, options.seed);
  const colors = particleColors(who, options.colors, SPARK_COLORS);
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  const gravity = number(who, "gravity", options.gravity ?? 1, 0, 10);
  const origin = options.origin ?? [0.5, 0.7];
  const ox0 = number(who, "origin x", origin[0], -2, 3);
  const oy0 = number(who, "origin y", origin[1], -2, 3);
  const lifetime = 1.2;
  return (cx, width, height, time) => {
    const scale = height / 1080;
    const ox = ox0 * width;
    const oy = oy0 * height;
    cx.setTransform(1, 0, 0, 1, 0, 0);
    cx.lineCap = "round";
    cx.globalCompositeOperation = "lighter";
    for (let index = 0; index < count; index++) {
      const { cycle, age } = cycleAge(time, lifetime, seed, index);
      const id = index + cycle * count;
      const angle = -Math.PI / 2 + (unit(seed, id, 1) - 0.5) * 1.4;
      const launch = (0.5 + 0.8 * unit(seed, id, 2)) * height * speed;
      const vx = Math.cos(angle) * launch;
      const vy = Math.sin(angle) * launch;
      const gy = 1.1 * height * gravity;
      const tailAge = Math.max(0, age - 0.06);
      const life = Math.max(0, 1 - age / lifetime);
      glowLine(
        cx,
        ox + drift(vx, 0, 2.2, tailAge),
        oy + drift(vy, gy, 2.2, tailAge),
        ox + drift(vx, 0, 2.2, age),
        oy + drift(vy, gy, 2.2, age),
        (1.5 + 2 * life) * scale,
        0.95 * life,
        colors[id % colors.length],
      );
    }
    cx.globalAlpha = 1;
    cx.globalCompositeOperation = "source-over";
  };
}

function bubblesPainter(who: string, options: BubblesProps): Painter {
  const count = particleCount(who, options.count, 60);
  const seed = particleSeed(who, options.seed);
  const colors = particleColors(who, options.colors, BUBBLE_COLORS);
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  return (cx, width, height, time) => {
    const scale = height / 1080;
    cx.setTransform(1, 0, 0, 1, 0, 0);
    for (let index = 0; index < count; index++) {
      const radius = (6 + 20 * unit(seed, index, 1)) * scale;
      const rise = (0.04 + 0.07 * unit(seed, index, 2)) * speed;
      const y = height + 2 * radius - wrap(unit(seed, index, 3) + rise * time) * (height + 4 * radius);
      const x =
        unit(seed, index, 4) * width +
        Math.sin(time * (0.6 + unit(seed, index, 5)) + unit(seed, index, 6) * Math.PI * 2) * 0.02 * width;
      const color = colors[index % colors.length];
      cx.globalAlpha = 0.6;
      cx.strokeStyle = color;
      cx.lineWidth = Math.max(1.5 * scale, radius * 0.08);
      cx.beginPath();
      cx.arc(x, y, radius, 0, Math.PI * 2);
      cx.stroke();
      disc(cx, x - radius * 0.35, y - radius * 0.35, radius * 0.22, "#ffffff", 0.7);
    }
    cx.globalAlpha = 1;
  };
}

function fireworksPainter(who: string, options: FireworksProps): Painter {
  const count = particleCount(who, options.count, 56);
  const seed = particleSeed(who, options.seed);
  const colors = particleColors(who, options.colors, FIREWORK_COLORS);
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  const gravity = number(who, "gravity", options.gravity ?? 1, 0, 10);
  const period = number(who, "period", options.period ?? 1.7, 0.2, 60);
  const ascent = 0.9;
  const lifetime = 1.5;
  return (cx, width, height, time) => {
    const scale = height / 1080;
    cx.setTransform(1, 0, 0, 1, 0, 0);
    cx.lineCap = "round";
    cx.globalCompositeOperation = "lighter";
    const earliest = Math.ceil((time - ascent - lifetime) / period);
    const latest = Math.floor(time / period);
    for (let burst = earliest; burst <= latest; burst++) {
      const launch = burst * period;
      const bx = width * (0.18 + 0.64 * unit(seed, burst, 1));
      const by = height * (0.2 + 0.25 * unit(seed, burst, 2));
      const color = colors[((burst % colors.length) + colors.length) % colors.length];
      if (time < launch + ascent) {
        const climb = (time - launch) / ascent;
        disc(cx, bx, height - (height - by) * climb, 2.5 * scale, color, 0.9);
        continue;
      }
      const age = time - (launch + ascent);
      if (age > lifetime) continue;
      const life = 1 - age / lifetime;
      for (let spark = 0; spark < count; spark++) {
        const salt = burst * 1000 + spark;
        const angle = ((spark + 0.5 * unit(seed, salt, 3)) / count) * Math.PI * 2;
        const launchSpeed = (0.5 + 0.5 * unit(seed, salt, 4)) * height * speed;
        const vx = Math.cos(angle) * launchSpeed;
        const vy = Math.sin(angle) * launchSpeed;
        const gy = 0.3 * height * gravity;
        const tailAge = Math.max(0, age - 0.2);
        glowLine(
          cx,
          bx + drift(vx, 0, 2.4, tailAge),
          by + drift(vy, gy, 2.4, tailAge),
          bx + drift(vx, 0, 2.4, age),
          by + drift(vy, gy, 2.4, age),
          (1.4 + 2.2 * life) * scale,
          0.95 * Math.sqrt(life),
          color,
        );
      }
    }
    cx.globalAlpha = 1;
    cx.globalCompositeOperation = "source-over";
  };
}

function embersPainter(who: string, options: EmbersProps): Painter {
  const count = particleCount(who, options.count, 90);
  const seed = particleSeed(who, options.seed);
  const colors = particleColors(who, options.colors, EMBER_COLORS);
  const speed = number(who, "speed", options.speed ?? 1, 0, 10);
  const lifetime = 3.2;
  return (cx, width, height, time) => {
    const scale = height / 1080;
    cx.setTransform(1, 0, 0, 1, 0, 0);
    cx.globalCompositeOperation = "lighter";
    for (let index = 0; index < count; index++) {
      const { cycle, age } = cycleAge(time, lifetime, seed, index);
      const id = index + cycle * count;
      const x =
        (0.15 + 0.7 * unit(seed, id, 1)) * width +
        Math.sin(age * (1.5 + 2 * unit(seed, id, 2)) + unit(seed, id, 3) * Math.PI * 2) * 0.03 * width;
      const y = height * 1.02 - drift((0.55 + 0.35 * unit(seed, id, 4)) * height * speed, 0, 0.8, age);
      const life = Math.max(0, 1 - age / lifetime);
      const fade = Math.min(1, age / 0.3) * life;
      const flicker = 0.75 + 0.25 * Math.sin(age * (9 + 6 * unit(seed, id, 5)) + unit(seed, id, 6) * Math.PI * 2);
      const radius = (1.2 + 2.2 * unit(seed, id, 7)) * scale;
      const color = colors[id % colors.length];
      disc(cx, x, y, radius * 4, color, 0.12 * fade * flicker);
      disc(cx, x, y, radius * 2, color, 0.3 * fade * flicker);
      disc(cx, x, y, radius, color, Math.min(1, fade * 2) * flicker);
    }
    cx.globalAlpha = 1;
    cx.globalCompositeOperation = "source-over";
  };
}

export function Confetti(props: ConfettiProps) {
  return <ParticleLayer paint={confettiPainter("<Confetti>", props)} style={props.style} />;
}

export function Snow(props: SnowProps) {
  return <ParticleLayer paint={snowPainter("<Snow>", props)} style={props.style} />;
}

export function Rain(props: RainProps) {
  return <ParticleLayer paint={rainPainter("<Rain>", props)} style={props.style} />;
}

export function Sparks(props: SparksProps) {
  return <ParticleLayer paint={sparksPainter("<Sparks>", props)} style={props.style} />;
}

export function Bubbles(props: BubblesProps) {
  return <ParticleLayer paint={bubblesPainter("<Bubbles>", props)} style={props.style} />;
}

export function Fireworks(props: FireworksProps) {
  return <ParticleLayer paint={fireworksPainter("<Fireworks>", props)} style={props.style} />;
}

export function Embers(props: EmbersProps) {
  return <ParticleLayer paint={embersPainter("<Embers>", props)} style={props.style} />;
}
