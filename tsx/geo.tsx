import { Canvas, computed, context, Path2D, View } from "nsh";
import type { CanvasRenderingContext2D, JSX, ViewStyle } from "nsh";
import { FrameContext, isAudioPass } from "./host";
import { mulberry32 } from "./math";
import { ambientStyle, isStylePreset, toGeoTheme, type StylePreset } from "./styles";
import { GEO_COUNTRY_DATA, GEO_DATA_UNIT_DEGREES, GEO_MICROSTATE_DATA } from "./geo-data";

export type GeoTheme = {
  ink: string;
  muted: string;
  surface: string;
  line: string;
  accents: readonly string[];
  ocean: string;
  land: string;
  border: string;
  graticule: string;
  glow: string;
  ramp: readonly string[];
};
export type GeoThemeInput = "dark" | "light" | StylePreset | Partial<GeoTheme>;
export type GeoProgress = number | (() => number);
export type MapProjection = "equirectangular" | "mercator" | "robinson" | "orthographic";
export type MapPoint = { x: number; y: number; visible: boolean };
export type ProjectOptions = {
  width: number;
  height: number;
  projection?: MapProjection;
  center?: [number, number];
  rotate?: number;
  scale?: number;
  radius?: number;
};
export type MapBox = [minLon: number, minLat: number, maxLon: number, maxLat: number];
export type MapCurve = "great-circle" | "arc";

type Setup = {
  projection: MapProjection;
  width: number;
  height: number;
  lon: number;
  lat: number;
  cos: number;
  sin: number;
  pixels: number;
  centerV: number;
  basis: Float64Array;
};
type Reading = { projection: MapProjection; center: [number, number]; rotate: number; scale: number; radius?: number };
type ZoomState = { box: MapBox; progress: () => number };
export type MapView = { width: number; height: number; theme: GeoTheme; setup: () => Setup };
type Chain = { indices: Int32Array; xyz: Float64Array };
type Ring = { hole: boolean; lon: Float64Array; lat: Float64Array; xyz: Float64Array; minLon: number; maxLon: number; chains: Chain[] };
type Country = { code: string; name: string; rings: Ring[]; minLon: number; maxLon: number; minLat: number; maxLat: number; rank: number };
type Lru<V> = { capacity: number; map: Map<string, V> };
type CountryFlatPaths = { fill: Path2D | null; stroke: Path2D | null };
type FlatGeometry = { clip: Path2D; countries: (CountryFlatPaths | undefined)[] };
type CountryGlobePaths = { visible: boolean; fill: Path2D | null; stroke: Path2D | null };
type GlobeGeometry = { countries: (CountryGlobePaths | undefined)[] };

const DARK: GeoTheme = {
  ink: "#f4f7fb",
  muted: "#8ea3bb",
  surface: "#15263a",
  line: "#2d4560",
  accents: ["#4fd1c5", "#f6ad55", "#9f7aea", "#63b3ed", "#f687b3", "#68d391", "#fc8181", "#ecc94b"],
  ocean: "#0a1828",
  land: "#22394f",
  border: "#0a1828",
  graticule: "#3a5470",
  glow: "#5aa9e6",
  ramp: ["#18324e", "#1f5f7f", "#2c9a9a", "#7fd6a0", "#f3e07a"],
};
const LIGHT: GeoTheme = {
  ink: "#111827",
  muted: "#5b6675",
  surface: "#ffffff",
  line: "#cdd5de",
  accents: ["#0f7b8a", "#d9822b", "#6b4fbb", "#2f6fb3", "#c2497a", "#3a9a5b", "#c9473f", "#b59a1b"],
  ocean: "#dcebf5",
  land: "#f3f1ea",
  border: "#c4bdaa",
  graticule: "#9fb3c6",
  glow: "#7fb7e6",
  ramp: ["#e3eef6", "#9cc7e0", "#4f9fc7", "#1f6e9c", "#0b3f63"],
};
const THEME_KEYS: readonly (keyof GeoTheme)[] = Object.keys(DARK) as (keyof GeoTheme)[];
const PROJECTIONS: readonly MapProjection[] = ["equirectangular", "mercator", "robinson", "orthographic"];
const HEX = /^#[0-9a-fA-F]{6}$/;
const DEG = Math.PI / 180;
const MARGIN = 0.03;
const MERCATOR_LAT = 85.0511287798;
const FLAT_EXTENT: Record<"equirectangular" | "robinson", number> = {
  equirectangular: 0.5,
  robinson: 0.50716,
};
const ROBINSON_X = [1, 0.9986, 0.9954, 0.99, 0.9822, 0.973, 0.96, 0.9427, 0.9216, 0.8962, 0.8679, 0.835, 0.7986, 0.7597, 0.7186, 0.6732, 0.6213, 0.5722, 0.5322];
const ROBINSON_Y = [0, 0.062, 0.124, 0.186, 0.248, 0.31, 0.372, 0.434, 0.4958, 0.5571, 0.6176, 0.6769, 0.7346, 0.7903, 0.8435, 0.8936, 0.9394, 0.9761, 1];
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const DIGIT_OF: Int8Array = (() => {
  const table = new Int8Array(128).fill(-1);
  for (let index = 0; index < ALPHABET.length; index++) table[ALPHABET.charCodeAt(index)] = index;
  return table;
})();
const FONT = 'system-ui, -apple-system, "Segoe UI", sans-serif';
const FRAMES = 45;
const PIN_FRAMES = 24;
const GLOBE_PAD = 0.12;
const SCR = new Float64Array(2);
const PLANE = new Float64Array(2);
const ROBIN = new Float64Array(2);
const MAX_SETUP_CACHE = 64;
const MAX_FIT_CACHE = 32;
const MAX_FILLS_CACHE = 32;
const MAX_GRAT_LINES_CACHE = 16;
const MAX_FLAT_CACHE = 8;
const MAX_GLOBE_CACHE = 8;
const MAX_GRAT_PATH_CACHE = 16;
const MAX_ROUTE_CACHE = 32;
const MAX_FLOW_CACHE = 32;
const EMPTY_FILLS = new Map<string, string>();
let depthScratch = new Float64Array(256);

function makeLru<V>(capacity: number): Lru<V> {
  return { capacity, map: new Map<string, V>() };
}

function lruGet<V>(cache: Lru<V>, key: string): V | undefined {
  const hit = cache.map.get(key);
  if (hit === undefined) return undefined;
  cache.map.delete(key);
  cache.map.set(key, hit);
  return hit;
}

function lruSet<V>(cache: Lru<V>, key: string, value: V): V {
  if (cache.map.has(key)) cache.map.delete(key);
  else if (cache.map.size >= cache.capacity) {
    const oldest = cache.map.keys().next().value;
    if (oldest !== undefined) cache.map.delete(oldest);
  }
  cache.map.set(key, value);
  return value;
}

function numKey(value: number): number {
  // why: normalize -0 to 0 so identical coordinates reaching zero from opposite signs share cache keys.
  return value === 0 ? 0 : value;
}

const SETUP_CACHE = makeLru<Setup>(MAX_SETUP_CACHE);
const FIT_CACHE = makeLru<number>(MAX_FIT_CACHE);
const FILLS_CACHE = makeLru<Map<string, string>>(MAX_FILLS_CACHE);
const GRAT_LINES_CACHE = makeLru<Float64Array[]>(MAX_GRAT_LINES_CACHE);
const FLAT_GEO_CACHE = makeLru<FlatGeometry>(MAX_FLAT_CACHE);
const FLAT_GRAT_CACHE = makeLru<Path2D>(MAX_GRAT_PATH_CACHE);
const GLOBE_GEO_CACHE = makeLru<GlobeGeometry>(MAX_GLOBE_CACHE);
const GLOBE_GRAT_CACHE = makeLru<Path2D>(MAX_GRAT_PATH_CACHE);
const ROUTE_CACHE = makeLru<readonly MapPoint[]>(MAX_ROUTE_CACHE);

function fail(component: string, message: string): never {
  throw new Error(component + ": " + message);
}

function finiteOf(component: string, name: string, value: number): number {
  if (!Number.isFinite(value)) fail(component, name + " must be a finite number, got " + value);
  return value;
}

function sizeOf(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || value <= 0) fail(component, name + " must be a positive finite number, got " + value);
  return value;
}

function positiveOf(component: string, name: string, value: number | undefined, fallback: number): number {
  return sizeOf(component, name, value ?? fallback);
}

function coordinateOf(component: string, name: string, value: unknown): [number, number] {
  if (!Array.isArray(value) || value.length !== 2 || !value.every((part) => typeof part === "number" && Number.isFinite(part))) {
    fail(component, name + " must be [lon, lat] in degrees, got " + JSON.stringify(value));
  }
  const lon = value[0] as number;
  const lat = value[1] as number;
  if (lat < -90 || lat > 90) fail(component, name + " latitude must be from -90 to 90, got " + lat);
  return [lon, lat];
}

function projectionOf(component: string, value: unknown): MapProjection {
  if (!PROJECTIONS.includes(value as MapProjection)) {
    fail(component, "projection must be one of " + PROJECTIONS.join(", ") + ", got " + JSON.stringify(value));
  }
  return value as MapProjection;
}

function clamp01(value: number): number {
  return value < 0 ? 0 : value > 1 ? 1 : value;
}

function fractionOf(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || value < 0 || value > 1) fail(component, name + " must be from 0 to 1, got " + value);
  return value;
}

function easeOutCubic(t: number): number {
  const u = 1 - t;
  return 1 - u * u * u;
}

function easeInOutCubic(t: number): number {
  return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
}

function easeOutBounce(t: number): number {
  const n = 7.5625;
  const d = 2.75;
  if (t < 1 / d) return n * t * t;
  if (t < 2 / d) {
    const u = t - 1.5 / d;
    return n * u * u + 0.75;
  }
  if (t < 2.5 / d) {
    const u = t - 2.25 / d;
    return n * u * u + 0.9375;
  }
  const u = t - 2.625 / d;
  return n * u * u + 0.984375;
}

function progressOf(component: string, value: GeoProgress | undefined, frame: () => number, frames: number): () => number {
  if (value === undefined) return computed(() => easeOutCubic(clamp01(frame() / frames)));
  if (typeof value === "number") {
    const fixed = clamp01(finiteOf(component, "progress", value));
    return () => fixed;
  }
  return computed(() => clamp01(finiteOf(component, "progress", value())));
}

function colorOf(component: string, name: string, value: unknown): string {
  if (typeof value !== "string" || !HEX.test(value)) fail(component, name + " must be a #rrggbb color, got " + JSON.stringify(value));
  return value;
}

function colorOrOf(component: string, name: string, value: string | undefined, fallback: string): string {
  return value === undefined ? fallback : colorOf(component, name, value);
}

function listOf(component: string, name: string, values: unknown, minimum: number): readonly string[] {
  if (!Array.isArray(values) || values.length < minimum) {
    fail(component, "theme." + name + " must be a list of at least " + minimum + " #rrggbb colors");
  }
  return values.map((value, index) => colorOf(component, "theme." + name + "[" + index + "]", value));
}

function resolveTheme(component: string, given: GeoThemeInput | undefined, colors?: Partial<GeoTheme>): GeoTheme {
  const ambient = given === undefined ? ambientStyle() : null;
  const input = isStylePreset(given) ? toGeoTheme(given) : ambient !== null ? toGeoTheme(ambient) : given;
  let base: GeoTheme;
  if (input === undefined || input === "dark") base = DARK;
  else if (input === "light") base = LIGHT;
  else if (typeof input !== "object" || input === null || Array.isArray(input)) {
    fail(component, 'theme must be "dark", "light" or an object of colors, got ' + JSON.stringify(input));
  } else {
    base = { ...DARK, ...input };
  }
  const merged: GeoTheme = { ...base, ...(colors ?? {}) };
  for (const key of Object.keys({ ...(typeof input === "object" && input !== null ? input : {}), ...(colors ?? {}) })) {
    if (!THEME_KEYS.includes(key as keyof GeoTheme)) fail(component, 'theme has no field "' + key + '"');
  }
  return {
    ink: colorOf(component, "theme.ink", merged.ink),
    muted: colorOf(component, "theme.muted", merged.muted),
    surface: colorOf(component, "theme.surface", merged.surface),
    line: colorOf(component, "theme.line", merged.line),
    accents: listOf(component, "accents", merged.accents, 1),
    ocean: colorOf(component, "theme.ocean", merged.ocean),
    land: colorOf(component, "theme.land", merged.land),
    border: colorOf(component, "theme.border", merged.border),
    graticule: colorOf(component, "theme.graticule", merged.graticule),
    glow: colorOf(component, "theme.glow", merged.glow),
    ramp: listOf(component, "ramp", merged.ramp, 2),
  };
}

function rgbOf(hex: string): [number, number, number] {
  return [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16)];
}

function mix(from: string, to: string, t: number): string {
  const [fr, fg, fb] = rgbOf(from);
  const [tr, tg, tb] = rgbOf(to);
  const byte = (a: number, b: number) => Math.round(a + (b - a) * t).toString(16).padStart(2, "0");
  return "#" + byte(fr, tr) + byte(fg, tg) + byte(fb, tb);
}

function withAlpha(hex: string, alpha: number): string {
  const [r, g, b] = rgbOf(hex);
  return "rgba(" + r + ", " + g + ", " + b + ", " + alpha + ")";
}

function rampColor(ramp: readonly string[], t: number): string {
  const scaled = clamp01(t) * (ramp.length - 1);
  const index = Math.min(Math.floor(scaled), ramp.length - 2);
  return mix(ramp[index], ramp[index + 1], scaled - index);
}

function wrapDeg(degrees: number): number {
  return degrees - 360 * Math.round(degrees / 360);
}

function toUnit(lon: number, lat: number): [number, number, number] {
  const phi = lat * DEG;
  const lam = lon * DEG;
  const c = Math.cos(phi);
  return [c * Math.cos(lam), c * Math.sin(lam), Math.sin(phi)];
}

function toLonLat(x: number, y: number, z: number): [number, number] {
  const length = Math.hypot(x, y, z);
  return [Math.atan2(y, x) / DEG, Math.asin(z / length) / DEG];
}

function perpendicular(a: [number, number, number]): [number, number, number] {
  let x = a[1];
  let y = -a[0];
  let z = 0;
  if (Math.hypot(x, y) < 1e-9) {
    x = 0;
    y = a[2];
    z = -a[1];
  }
  const length = Math.hypot(x, y, z);
  return [x / length, y / length, z / length];
}

function greatPoint(a: [number, number, number], b: [number, number, number], t: number): [number, number, number] {
  const dot = Math.min(1, Math.max(-1, a[0] * b[0] + a[1] * b[1] + a[2] * b[2]));
  if (Math.PI - Math.acos(dot) > 1e-6) return slerp(a, b, t);
  const middle = perpendicular(a);
  return t <= 0.5 ? slerp(a, middle, t * 2) : slerp(middle, b, (t - 0.5) * 2);
}

function slerp(a: [number, number, number], b: [number, number, number], t: number): [number, number, number] {
  const dot = Math.min(1, Math.max(-1, a[0] * b[0] + a[1] * b[1] + a[2] * b[2]));
  const angle = Math.acos(dot);
  if (angle < 1e-9) return a;
  const sine = Math.sin(angle);
  const wa = Math.sin((1 - t) * angle) / sine;
  const wb = Math.sin(t * angle) / sine;
  return [wa * a[0] + wb * b[0], wa * a[1] + wb * b[1], wa * a[2] + wb * b[2]];
}

function angleBetween(a: [number, number, number], b: [number, number, number]): number {
  return Math.acos(Math.min(1, Math.max(-1, a[0] * b[0] + a[1] * b[1] + a[2] * b[2])));
}

function robinsonAt(lat: number): void {
  const a = Math.min(Math.abs(lat), 90) / 5;
  const index = Math.min(Math.floor(a), 17);
  const t = a - index;
  ROBIN[0] = ROBINSON_X[index] + (ROBINSON_X[index + 1] - ROBINSON_X[index]) * t;
  const y = ROBINSON_Y[index] + (ROBINSON_Y[index + 1] - ROBINSON_Y[index]) * t;
  ROBIN[1] = lat < 0 ? -y : y;
}

function planar(projection: MapProjection, relDeg: number, lat: number): void {
  if (projection === "equirectangular") {
    PLANE[0] = relDeg / 180;
    PLANE[1] = lat / 180;
  } else if (projection === "mercator") {
    const phi = Math.min(MERCATOR_LAT, Math.max(-MERCATOR_LAT, lat)) * DEG;
    PLANE[0] = relDeg / 180;
    PLANE[1] = Math.log(Math.tan(Math.PI / 4 + phi / 2)) / Math.PI;
  } else if (projection === "robinson") {
    robinsonAt(lat);
    PLANE[0] = ROBIN[0] * (relDeg / 180);
    PLANE[1] = ROBIN[1] * FLAT_EXTENT.robinson;
  }
}

function makeSetup(component: string, options: ProjectOptions): Setup {
  const width = sizeOf(component, "width", options.width);
  const height = sizeOf(component, "height", options.height);
  const projection = projectionOf(component, options.projection ?? "equirectangular");
  const [lon, lat] = coordinateOf(component, "center", options.center ?? [0, 0]);
  const scale = positiveOf(component, "scale", options.scale, 1);
  const rotate = finiteOf(component, "rotate", options.rotate ?? 0);
  const radius = options.radius === undefined ? undefined : positiveOf(component, "radius", options.radius, 1);
  const key = [
    projection,
    numKey(width),
    numKey(height),
    numKey(lon),
    numKey(lat),
    numKey(scale),
    numKey(rotate),
    radius === undefined ? "" : numKey(radius),
  ].join("|");
  const cached = lruGet(SETUP_CACHE, key);
  if (cached !== undefined) return cached;
  const roll = rotate * DEG;
  let base: number;
  if (projection === "orthographic") {
    base = radius === undefined ? (Math.min(width, height) / 2) * (1 - MARGIN) : radius;
  } else if (projection === "mercator") {
    base = (width / 2) * (1 - MARGIN);
  } else {
    base = Math.min((width / 2) * (1 - MARGIN), ((height / 2) * (1 - MARGIN)) / FLAT_EXTENT[projection]);
  }
  let centerV = 0;
  if (projection !== "orthographic") {
    planar(projection, 0, lat);
    centerV = PLANE[1];
  }
  const lam = lon * DEG;
  const phi = lat * DEG;
  const basis = new Float64Array([
    -Math.sin(lam), Math.cos(lam), 0,
    -Math.sin(phi) * Math.cos(lam), -Math.sin(phi) * Math.sin(lam), Math.cos(phi),
    Math.cos(phi) * Math.cos(lam), Math.cos(phi) * Math.sin(lam), Math.sin(phi),
  ]);
  return lruSet(SETUP_CACHE, key, {
    projection,
    width,
    height,
    lon,
    lat,
    cos: Math.cos(roll),
    sin: Math.sin(roll),
    pixels: base * scale,
    centerV,
    basis,
  });
}

function rollScreen(setup: Setup, a: number, b: number): void {
  SCR[0] = setup.width / 2 + a * setup.cos - b * setup.sin;
  SCR[1] = setup.height / 2 - (a * setup.sin + b * setup.cos);
}

function flatScreen(setup: Setup, relDeg: number, lat: number): void {
  planar(setup.projection, relDeg, lat);
  rollScreen(setup, setup.pixels * PLANE[0], setup.pixels * (PLANE[1] - setup.centerV));
}

function sphereScreen(setup: Setup, x: number, y: number, z: number): void {
  const b = setup.basis;
  rollScreen(setup, setup.pixels * (x * b[0] + y * b[1] + z * b[2]), setup.pixels * (x * b[3] + y * b[4] + z * b[5]));
}

function sphereDepth(setup: Setup, x: number, y: number, z: number): number {
  const b = setup.basis;
  return x * b[6] + y * b[7] + z * b[8];
}

function pointOf(setup: Setup, lon: number, lat: number): MapPoint {
  if (setup.projection === "orthographic") {
    const [x, y, z] = toUnit(lon, lat);
    sphereScreen(setup, x, y, z);
    return { x: SCR[0], y: SCR[1], visible: sphereDepth(setup, x, y, z) >= 0 };
  }
  flatScreen(setup, wrapDeg(lon - setup.lon), lat);
  return { x: SCR[0], y: SCR[1], visible: true };
}

function boxCenter(box: MapBox): [number, number] {
  return [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2];
}

function fitFactor(component: string, base: Omit<ProjectOptions, "center" | "scale">, box: MapBox): number {
  const key = [
    base.projection ?? "equirectangular",
    numKey(base.width),
    numKey(base.height),
    numKey(base.rotate ?? 0),
    base.radius === undefined ? "" : numKey(base.radius),
    numKey(box[0]),
    numKey(box[1]),
    numKey(box[2]),
    numKey(box[3]),
  ].join("|");
  const cached = lruGet(FIT_CACHE, key);
  if (cached !== undefined) return cached;
  const probe = makeSetup(component, { ...base, center: boxCenter(box), scale: 1 });
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  const steps = 8;
  for (let k = 0; k <= steps; k++) {
    const t = k / steps;
    const lon = box[0] + (box[2] - box[0]) * t;
    const lat = box[1] + (box[3] - box[1]) * t;
    for (const [sampleLon, sampleLat] of [[lon, box[1]], [lon, box[3]], [box[0], lat], [box[2], lat]] as const) {
      const point = pointOf(probe, sampleLon, sampleLat);
      if (!point.visible) continue;
      minX = Math.min(minX, point.x);
      maxX = Math.max(maxX, point.x);
      minY = Math.min(minY, point.y);
      maxY = Math.max(maxY, point.y);
    }
  }
  const w = maxX - minX;
  const h = maxY - minY;
  const factor = !(w > 0) || !(h > 0) ? 1 : Math.min(40, Math.max(1, Math.min((base.width * 0.9) / w, (base.height * 0.9) / h)));
  return lruSet(FIT_CACHE, key, factor);
}

function setupAt(component: string, width: number, height: number, reading: Reading, zoom: ZoomState | null): Setup {
  const base = { width, height, projection: reading.projection, rotate: reading.rotate, radius: reading.radius };
  const t = zoom === null ? 0 : clamp01(zoom.progress());
  if (zoom === null || t === 0) return makeSetup(component, { ...base, center: reading.center, scale: reading.scale });
  const target = boxCenter(zoom.box);
  const fit = fitFactor(component, base, zoom.box);
  const lon = reading.center[0] + t * wrapDeg(target[0] - reading.center[0]);
  const lat = reading.center[1] + t * (target[1] - reading.center[1]);
  return makeSetup(component, { ...base, center: [lon, lat], scale: reading.scale * Math.pow(fit, t) });
}

let decoded: Country[] | null = null;

const ANTIMERIDIAN_TOLERANCE = 1e-6;

function onAntimeridian(lon: number): boolean {
  return Math.abs(Math.abs(lon) - 180) < ANTIMERIDIAN_TOLERANCE;
}

function chainOf(indices: readonly number[], xyz: Float64Array): Chain {
  const points = new Float64Array(indices.length * 3);
  indices.forEach((k, at) => points.set(xyz.subarray(3 * k, 3 * k + 3), 3 * at));
  return { indices: Int32Array.from(indices), xyz: points };
}

function chainsOf(lon: Float64Array, xyz: Float64Array): Chain[] {
  const count = lon.length;
  const cut = new Uint8Array(count);
  let last = -1;
  for (let k = 0; k < count; k++) {
    if (onAntimeridian(lon[k]) && onAntimeridian(lon[(k + 1) % count])) {
      cut[k] = 1;
      last = k;
    }
  }
  const chains: Chain[] = [];
  if (last < 0) return chains;
  let run: number[] = [];
  for (let step = 0; step < count; step++) {
    const k = (last + 1 + step) % count;
    run.push(k);
    if (cut[k] === 1) {
      chains.push(chainOf(run, xyz));
      run = [];
    }
  }
  return chains;
}

function decodeCountry(entry: string): Country {
  const [code = "", name = "", text = ""] = entry.split("|");
  let at = 0;
  const next = (): number => {
    let value = 0;
    let scale = 1;
    for (;;) {
      const digit = DIGIT_OF[text.charCodeAt(at)];
      at += 1;
      if (digit === undefined || digit < 0) fail("geo-data", code + " is malformed at character " + at);
      value += (digit & 31) * scale;
      scale *= 32;
      if (digit < 32) break;
    }
    return value % 2 === 0 ? value / 2 : -(value + 1) / 2;
  };
  const rings: Ring[] = [];
  const ringCount = next();
  let minLat = Infinity;
  let maxLat = -Infinity;
  let minLon = Infinity;
  let maxLon = -Infinity;
  for (let r = 0; r < ringCount; r++) {
    const hole = next() === 1;
    const count = next();
    const lon = new Float64Array(count);
    const lat = new Float64Array(count);
    const xyz = new Float64Array(count * 3);
    let lonUnits = 0;
    let latUnits = 0;
    let ringMin = Infinity;
    let ringMax = -Infinity;
    for (let k = 0; k < count; k++) {
      lonUnits += next();
      latUnits += next();
      const longitude = lonUnits * GEO_DATA_UNIT_DEGREES;
      const latitude = latUnits * GEO_DATA_UNIT_DEGREES;
      lon[k] = longitude;
      lat[k] = latitude;
      ringMin = Math.min(ringMin, longitude);
      ringMax = Math.max(ringMax, longitude);
      minLat = Math.min(minLat, latitude);
      maxLat = Math.max(maxLat, latitude);
      const [x, y, z] = toUnit(longitude, latitude);
      xyz[3 * k] = x;
      xyz[3 * k + 1] = y;
      xyz[3 * k + 2] = z;
    }
    minLon = Math.min(minLon, ringMin);
    maxLon = Math.max(maxLon, ringMax);
    rings.push({ hole, lon, lat, xyz, minLon: ringMin, maxLon: ringMax, chains: chainsOf(lon, xyz) });
  }
  const rank = (wrapDeg((minLon + maxLon) / 2) + 180) / 360;
  return { code, name, rings, minLon, maxLon, minLat, maxLat, rank };
}

function countries(): Country[] {
  if (decoded === null) decoded = GEO_COUNTRY_DATA.map(decodeCountry);
  return decoded;
}

const MICROSTATE_BY_CODE = new Map(GEO_MICROSTATE_DATA.map((item) => [item.code, item]));

export const countryCodes: readonly string[] = [
  ...GEO_COUNTRY_DATA.map((entry) => entry.slice(0, entry.indexOf("|"))),
  ...GEO_MICROSTATE_DATA.map((item) => item.code),
];
const CODE_SET = new Set<string>(countryCodes);

function checkedCode(component: string, code: string): string {
  if (!CODE_SET.has(code)) fail(component, '"' + code + '" is not a country code; see countryCodes');
  return code;
}

export function countryName(code: string): string {
  const microstate = MICROSTATE_BY_CODE.get(code);
  if (microstate !== undefined) return microstate.name;
  const entry = GEO_COUNTRY_DATA.find((item) => item.startsWith(code + "|"));
  if (entry === undefined) fail("countryName", '"' + code + '" is not a country code');
  const [, name = ""] = entry.split("|");
  return name;
}

function ringBox(ring: Ring): MapBox {
  let minLat = Infinity;
  let maxLat = -Infinity;
  for (const lat of ring.lat) {
    minLat = Math.min(minLat, lat);
    maxLat = Math.max(maxLat, lat);
  }
  return [ring.minLon, minLat, ring.maxLon, maxLat];
}

function ringArea(ring: Ring): number {
  let twice = 0;
  for (let k = 0; k < ring.lon.length; k++) {
    const next = (k + 1) % ring.lon.length;
    twice += ring.lon[k] * ring.lat[next] - ring.lon[next] * ring.lat[k];
  }
  return Math.abs(twice) / 2;
}

function countryBox(component: string, code: string): MapBox {
  const valid = checkedCode(component, code);
  const microstate = MICROSTATE_BY_CODE.get(valid);
  if (microstate !== undefined) {
    const pad = 1.5;
    return [
      Math.max(-180, microstate.lon - pad),
      Math.max(-85, microstate.lat - pad),
      Math.min(180, microstate.lon + pad),
      Math.min(85, microstate.lat + pad),
    ];
  }
  const country = countries().find((item) => item.code === valid);
  if (country === undefined) fail(component, '"' + code + '" is not a country code');
  const solid = country.rings.filter((ring) => !ring.hole);
  const candidates = solid.length > 0 ? solid : country.rings;
  let largest = candidates[0];
  for (const ring of candidates) if (ringArea(ring) > ringArea(largest)) largest = ring;
  return ringBox(largest);
}

function fillsCacheKey(
  theme: GeoTheme,
  highlight: Record<string, string> | undefined,
  values: Record<string, number> | undefined,
  domain: [number, number] | undefined,
): string | null {
  const parts: string[] = [theme.ramp.join(",")];
  if (domain === undefined) {
    parts.push("");
  } else {
    if (!Number.isFinite(domain[0]) || !Number.isFinite(domain[1])) return null;
    parts.push(numKey(domain[0]) + "," + numKey(domain[1]));
  }
  if (values !== undefined) {
    for (const [code, value] of Object.entries(values)) {
      if (typeof value !== "number" || !Number.isFinite(value)) return null;
      parts.push("v:" + code + "=" + numKey(value));
    }
  }
  if (highlight !== undefined) {
    for (const [code, color] of Object.entries(highlight)) {
      if (typeof color !== "string") return null;
      parts.push("h:" + code + "=" + color);
    }
  }
  return parts.join("|");
}

function fillsOf(
  component: string,
  theme: GeoTheme,
  highlight: Record<string, string> | undefined,
  values: Record<string, number> | undefined,
  domain: [number, number] | undefined,
): Map<string, string> {
  if (highlight === undefined && values === undefined) return EMPTY_FILLS;
  const key = fillsCacheKey(theme, highlight, values, domain);
  if (key !== null) {
    const cached = lruGet(FILLS_CACHE, key);
    if (cached !== undefined) return cached;
  }
  const fills = new Map<string, string>();
  if (values !== undefined) {
    const entries = Object.entries(values);
    let low = domain === undefined ? Infinity : domain[0];
    let high = domain === undefined ? -Infinity : domain[1];
    for (const [code, value] of entries) {
      checkedCode(component, code);
      finiteOf(component, "values." + code, value);
      if (domain === undefined) {
        low = Math.min(low, value);
        high = Math.max(high, value);
      }
    }
    for (const [code, value] of entries) {
      const t = high === low ? 1 : (value - low) / (high - low);
      fills.set(code, rampColor(theme.ramp, t));
    }
  }
  if (highlight !== undefined) {
    for (const [code, color] of Object.entries(highlight)) {
      fills.set(checkedCode(component, code), colorOf(component, "highlight." + code, color));
    }
  }
  return key === null ? fills : lruSet(FILLS_CACHE, key, fills);
}

function revealOf(draw: number, rank: number): number {
  return clamp01((draw - 0.6 * rank) / 0.4);
}

function flatProjectionKey(setup: Setup): string {
  return [
    setup.projection,
    numKey(setup.width),
    numKey(setup.height),
    numKey(setup.lon),
    numKey(setup.centerV),
    numKey(setup.cos),
    numKey(setup.sin),
    numKey(setup.pixels),
  ].join("|");
}

function globeProjectionKey(setup: Setup): string {
  const b = setup.basis;
  return [
    numKey(setup.width),
    numKey(setup.height),
    numKey(setup.pixels),
    numKey(setup.cos),
    numKey(setup.sin),
    numKey(b[0]),
    numKey(b[1]),
    numKey(b[2]),
    numKey(b[3]),
    numKey(b[4]),
    numKey(b[5]),
    numKey(b[6]),
    numKey(b[7]),
    numKey(b[8]),
  ].join("|");
}

function eachFlatCopy(ring: Ring, setup: Setup, draw: (offset: number) => void): void {
  const shift = -360 * Math.round((ring.lon[0] - setup.lon) / 360);
  const low = ring.minLon - setup.lon + shift;
  const high = ring.maxLon - setup.lon + shift;
  for (let copy = -1; copy <= 1; copy++) {
    if (high + copy * 360 < -190 || low + copy * 360 > 190) continue;
    draw(shift + copy * 360);
  }
}

function appendFlatTrace(path: Path2D, ring: Ring, indices: Int32Array | null, setup: Setup, offset: number): void {
  const count = indices === null ? ring.lon.length : indices.length;
  for (let at = 0; at < count; at++) {
    const k = indices === null ? at : indices[at];
    flatScreen(setup, ring.lon[k] - setup.lon + offset, ring.lat[k]);
    if (at === 0) path.moveTo(SCR[0], SCR[1]);
    else path.lineTo(SCR[0], SCR[1]);
  }
  if (indices === null) path.closePath();
}

function buildFlatClip(setup: Setup): Path2D {
  const path = new Path2D();
  const top = setup.projection === "mercator" ? MERCATOR_LAT : 90;
  const steps = 36;
  for (let step = 0; step <= steps; step++) {
    flatScreen(setup, -180, -top + (2 * top * step) / steps);
    if (step === 0) path.moveTo(SCR[0], SCR[1]);
    else path.lineTo(SCR[0], SCR[1]);
  }
  for (let step = steps; step >= 0; step--) {
    flatScreen(setup, 180, -top + (2 * top * step) / steps);
    path.lineTo(SCR[0], SCR[1]);
  }
  path.closePath();
  return path;
}

function flatGeometryFor(setup: Setup): FlatGeometry {
  const key = flatProjectionKey(setup);
  const cached = lruGet(FLAT_GEO_CACHE, key);
  if (cached !== undefined) return cached;
  return lruSet(FLAT_GEO_CACHE, key, {
    clip: buildFlatClip(setup),
    countries: new Array<CountryFlatPaths | undefined>(countries().length),
  });
}

function flatGraticuleFor(setup: Setup, step: number): Path2D {
  const key = flatProjectionKey(setup) + "|" + numKey(step);
  const cached = lruGet(FLAT_GRAT_CACHE, key);
  if (cached !== undefined) return cached;
  const path = new Path2D();
  for (let lon = -180; lon <= 180; lon += step) {
    for (let lat = -80; lat <= 80; lat += 2) {
      flatScreen(setup, wrapDeg(lon - setup.lon), lat);
      if (lat === -80) path.moveTo(SCR[0], SCR[1]);
      else path.lineTo(SCR[0], SCR[1]);
    }
  }
  for (let lat = -90 + step; lat < 90; lat += step) {
    for (let rel = -180; rel <= 180; rel += 2) {
      flatScreen(setup, rel, lat);
      if (rel === -180) path.moveTo(SCR[0], SCR[1]);
      else path.lineTo(SCR[0], SCR[1]);
    }
  }
  return lruSet(FLAT_GRAT_CACHE, key, path);
}

function pushScreen(run: number[], setup: Setup, x: number, y: number, z: number): void {
  sphereScreen(setup, x, y, z);
  run.push(SCR[0], SCR[1]);
}

function horizonArc(
  setup: Setup,
  from: [number, number, number],
  to: [number, number, number],
  run: number[],
): void {
  const steps = 6;
  for (let k = 1; k < steps; k++) {
    const t = k / steps;
    const mixed = [
      (1 - t) * from[0] + t * to[0],
      (1 - t) * from[1] + t * to[1],
      (1 - t) * from[2] + t * to[2],
    ];
    const length = Math.hypot(mixed[0], mixed[1], mixed[2]);
    pushScreen(run, setup, mixed[0] / length, mixed[1] / length, mixed[2] / length);
  }
}

function crossing(a: Float64Array, ai: number, b: Float64Array, bi: number, depthA: number, depthB: number): [number, number, number] {
  const t = depthA / (depthA - depthB);
  const x = a[ai] + (b[bi] - a[ai]) * t;
  const y = a[ai + 1] + (b[bi + 1] - a[ai + 1]) * t;
  const z = a[ai + 2] + (b[bi + 2] - a[ai + 2]) * t;
  const length = Math.hypot(x, y, z);
  return [x / length, y / length, z / length];
}

function sphereRuns(xyz: Float64Array, closed: boolean, setup: Setup): number[][] {
  const count = xyz.length / 3;
  if (depthScratch.length < count) depthScratch = new Float64Array(count);
  const depth = depthScratch;
  let inside = 0;
  for (let k = 0; k < count; k++) {
    depth[k] = sphereDepth(setup, xyz[3 * k], xyz[3 * k + 1], xyz[3 * k + 2]);
    if (depth[k] >= 0) inside++;
  }
  if (inside === 0) return [];
  if (inside === count) {
    const run: number[] = [];
    for (let k = 0; k < count; k++) pushScreen(run, setup, xyz[3 * k], xyz[3 * k + 1], xyz[3 * k + 2]);
    return [run];
  }
  if (!closed) return openRuns(xyz, depth, setup);
  const list: { point: [number, number, number]; kind: "vertex" | "exit" | "entry" }[] = [];
  for (let k = 0; k < count; k++) {
    const next = (k + 1) % count;
    const inA = depth[k] >= 0;
    const inB = depth[next] >= 0;
    if (inA) list.push({ point: [xyz[3 * k], xyz[3 * k + 1], xyz[3 * k + 2]], kind: "vertex" });
    if (inA !== inB) {
      const point = crossing(xyz, 3 * k, xyz, 3 * next, depth[k], depth[next]);
      list.push({ point, kind: inA ? "exit" : "entry" });
    }
  }
  const run: number[] = [];
  for (let k = 0; k < list.length; k++) {
    const item = list[k];
    const previous = k === 0 ? list[list.length - 1] : list[k - 1];
    if (item.kind === "entry" && previous.kind === "exit") horizonArc(setup, previous.point, item.point, run);
    pushScreen(run, setup, item.point[0], item.point[1], item.point[2]);
  }
  if (list.length > 0 && list[0].kind === "entry" && list[list.length - 1].kind === "exit") {
    horizonArc(setup, list[list.length - 1].point, list[0].point, run);
  }
  return run.length === 0 ? [] : [run];
}

function openRuns(xyz: Float64Array, depth: Float64Array, setup: Setup): number[][] {
  const runs: number[][] = [];
  let run: number[] | null = null;
  const count = xyz.length / 3;
  for (let k = 0; k < count - 1; k++) {
    const inA = depth[k] >= 0;
    const inB = depth[k + 1] >= 0;
    if (inA && inB) {
      if (run === null) {
        run = [];
        pushScreen(run, setup, xyz[3 * k], xyz[3 * k + 1], xyz[3 * k + 2]);
      }
      pushScreen(run, setup, xyz[3 * k + 3], xyz[3 * k + 4], xyz[3 * k + 5]);
    } else if (inA) {
      if (run === null) {
        run = [];
        pushScreen(run, setup, xyz[3 * k], xyz[3 * k + 1], xyz[3 * k + 2]);
      }
      const [x, y, z] = crossing(xyz, 3 * k, xyz, 3 * k + 3, depth[k], depth[k + 1]);
      pushScreen(run, setup, x, y, z);
      runs.push(run);
      run = null;
    } else if (inB) {
      const [x, y, z] = crossing(xyz, 3 * k, xyz, 3 * k + 3, depth[k], depth[k + 1]);
      run = [];
      pushScreen(run, setup, x, y, z);
      pushScreen(run, setup, xyz[3 * k + 3], xyz[3 * k + 4], xyz[3 * k + 5]);
    }
  }
  if (run !== null) runs.push(run);
  return runs;
}

function appendRunsToPath(target: Path2D, runs: readonly number[][], closed: boolean): void {
  for (const run of runs) {
    if (run.length < 2) continue;
    target.moveTo(run[0], run[1]);
    for (let k = 2; k < run.length; k += 2) target.lineTo(run[k], run[k + 1]);
    if (closed) target.closePath();
  }
}

function graticuleLines(step: number): Float64Array[] {
  const key = String(numKey(step));
  const cached = lruGet(GRAT_LINES_CACHE, key);
  if (cached !== undefined) return cached;
  const lines: Float64Array[] = [];
  for (let lon = -180; lon <= 180; lon += step) {
    const line = new Float64Array(3 * 91);
    for (let k = 0; k <= 90; k++) line.set(toUnit(lon, -90 + 2 * k), 3 * k);
    lines.push(line);
  }
  for (let lat = -90 + step; lat < 90; lat += step) {
    const line = new Float64Array(3 * 181);
    for (let k = 0; k <= 180; k++) line.set(toUnit(-180 + 2 * k, lat), 3 * k);
    lines.push(line);
  }
  return lruSet(GRAT_LINES_CACHE, key, lines);
}

function globeGeometryFor(setup: Setup): GlobeGeometry {
  const key = globeProjectionKey(setup);
  const cached = lruGet(GLOBE_GEO_CACHE, key);
  if (cached !== undefined) return cached;
  return lruSet(GLOBE_GEO_CACHE, key, {
    countries: new Array<CountryGlobePaths | undefined>(countries().length),
  });
}

function globeGraticuleFor(setup: Setup, step: number): Path2D {
  const key = globeProjectionKey(setup) + "|" + numKey(step);
  const cached = lruGet(GLOBE_GRAT_CACHE, key);
  if (cached !== undefined) return cached;
  const path = new Path2D();
  for (const line of graticuleLines(step)) appendRunsToPath(path, sphereRuns(line, false, setup), false);
  return lruSet(GLOBE_GRAT_CACHE, key, path);
}

type Surface = { theme: GeoTheme; fills: Map<string, string>; stroke: number; graticule: number; draw: number };

function paintMicrostates(cx: CanvasRenderingContext2D, setup: Setup, surface: Surface): void {
  if (surface.fills.size === 0 || surface.draw <= 0) return;
  const radius = Math.max(4, Math.min(setup.width, setup.height) * 0.009);
  for (const item of GEO_MICROSTATE_DATA) {
    const color = surface.fills.get(item.code);
    if (color === undefined) continue;
    const point = pointOf(setup, item.lon, item.lat);
    if (!point.visible) continue;
    cx.globalAlpha = clamp01(surface.draw);
    cx.fillStyle = color;
    cx.beginPath();
    cx.arc(point.x, point.y, radius, 0, Math.PI * 2);
    cx.fill();
    if (surface.stroke > 0) {
      cx.strokeStyle = surface.theme.border;
      cx.lineWidth = surface.stroke;
      cx.stroke();
    }
  }
  cx.globalAlpha = 1;
}

function paintFlat(cx: CanvasRenderingContext2D, setup: Setup, surface: Surface): void {
  cx.fillStyle = surface.theme.ocean;
  cx.fillRect(0, 0, setup.width, setup.height);
  if (surface.graticule > 0) {
    cx.strokeStyle = surface.theme.graticule;
    cx.lineWidth = 0.6;
    cx.globalAlpha = 0.6;
    cx.stroke(flatGraticuleFor(setup, surface.graticule));
    cx.globalAlpha = 1;
  }
  const geometry = flatGeometryFor(setup);
  const list = countries();
  const mercator = setup.projection === "mercator";
  cx.save();
  cx.clip(geometry.clip);
  for (let index = 0; index < list.length; index++) {
    const country = list[index];
    const alpha = revealOf(surface.draw, country.rank);
    if (alpha <= 0 || (mercator && country.maxLat < -60)) continue;
    let slot = geometry.countries[index];
    if (slot === undefined) {
      slot = { fill: null, stroke: null };
      geometry.countries[index] = slot;
    }
    if (slot.fill === null) {
      const fill = new Path2D();
      for (const ring of country.rings) eachFlatCopy(ring, setup, (offset) => appendFlatTrace(fill, ring, null, setup, offset));
      slot.fill = fill;
    }
    cx.globalAlpha = alpha;
    cx.fillStyle = surface.fills.get(country.code) ?? surface.theme.land;
    cx.fill(slot.fill, "evenodd");
    if (surface.stroke > 0) {
      if (slot.stroke === null) {
        const stroke = new Path2D();
        for (const ring of country.rings) {
          if (ring.chains.length === 0) eachFlatCopy(ring, setup, (offset) => appendFlatTrace(stroke, ring, null, setup, offset));
          else for (const chain of ring.chains) eachFlatCopy(ring, setup, (offset) => appendFlatTrace(stroke, ring, chain.indices, setup, offset));
        }
        slot.stroke = stroke;
      }
      cx.strokeStyle = surface.theme.border;
      cx.lineWidth = surface.stroke;
      cx.lineJoin = "round";
      cx.stroke(slot.stroke);
    }
  }
  paintMicrostates(cx, setup, surface);
  cx.restore();
  cx.globalAlpha = 1;
}

function globeCountrySlot(country: Country, setup: Setup, withStroke: boolean): CountryGlobePaths {
  const filled: number[][] = [];
  const closed: number[][] = [];
  const open: number[][] = [];
  for (const ring of country.rings) {
    const loop = sphereRuns(ring.xyz, true, setup);
    for (const run of loop) filled.push(run);
    if (withStroke) {
      if (ring.chains.length === 0) {
        for (const run of loop) closed.push(run);
      } else {
        for (const chain of ring.chains) {
          for (const run of sphereRuns(chain.xyz, false, setup)) open.push(run);
        }
      }
    }
  }
  if (filled.length === 0) return { visible: false, fill: null, stroke: null };
  const fill = new Path2D();
  appendRunsToPath(fill, filled, true);
  let stroke: Path2D | null = null;
  if (withStroke) {
    stroke = new Path2D();
    appendRunsToPath(stroke, closed, true);
    appendRunsToPath(stroke, open, false);
  }
  return { visible: true, fill, stroke };
}

function buildGlobeStroke(country: Country, setup: Setup): Path2D {
  const closed: number[][] = [];
  const open: number[][] = [];
  for (const ring of country.rings) {
    if (ring.chains.length === 0) {
      for (const run of sphereRuns(ring.xyz, true, setup)) closed.push(run);
    } else {
      for (const chain of ring.chains) {
        for (const run of sphereRuns(chain.xyz, false, setup)) open.push(run);
      }
    }
  }
  const stroke = new Path2D();
  appendRunsToPath(stroke, closed, true);
  appendRunsToPath(stroke, open, false);
  return stroke;
}

function paintGlobe(cx: CanvasRenderingContext2D, setup: Setup, surface: Surface, atmosphere: boolean): void {
  const radius = setup.pixels;
  const cxp = setup.width / 2;
  const cyp = setup.height / 2;
  if (atmosphere) {
    const halo = cx.createRadialGradient(cxp, cyp, radius * 0.97, cxp, cyp, radius * 1.16);
    halo.addColorStop(0, withAlpha(surface.theme.glow, 0.5));
    halo.addColorStop(1, withAlpha(surface.theme.glow, 0));
    cx.fillStyle = halo;
    cx.beginPath();
    cx.arc(cxp, cyp, radius * 1.16, 0, Math.PI * 2);
    cx.fill();
  }
  const sea = cx.createRadialGradient(cxp - radius * 0.38, cyp - radius * 0.42, radius * 0.05, cxp, cyp, radius * 1.05);
  sea.addColorStop(0, mix(surface.theme.ocean, "#ffffff", 0.14));
  sea.addColorStop(1, mix(surface.theme.ocean, "#000000", 0.4));
  cx.fillStyle = sea;
  cx.beginPath();
  cx.arc(cxp, cyp, radius, 0, Math.PI * 2);
  cx.fill();
  if (surface.graticule > 0) {
    cx.strokeStyle = surface.theme.graticule;
    cx.lineWidth = 0.6;
    cx.globalAlpha = 0.6;
    cx.stroke(globeGraticuleFor(setup, surface.graticule));
    cx.globalAlpha = 1;
  }
  const geometry = globeGeometryFor(setup);
  const list = countries();
  const needStroke = surface.stroke > 0;
  for (let index = 0; index < list.length; index++) {
    const country = list[index];
    const alpha = revealOf(surface.draw, country.rank);
    if (alpha <= 0) continue;
    let slot = geometry.countries[index];
    if (slot === undefined) {
      slot = globeCountrySlot(country, setup, needStroke);
      geometry.countries[index] = slot;
    }
    if (!slot.visible || slot.fill === null) continue;
    cx.globalAlpha = alpha;
    cx.fillStyle = surface.fills.get(country.code) ?? surface.theme.land;
    cx.fill(slot.fill, "evenodd");
    if (needStroke) {
      if (slot.stroke === null) slot.stroke = buildGlobeStroke(country, setup);
      cx.strokeStyle = surface.theme.border;
      cx.lineWidth = surface.stroke;
      cx.lineJoin = "round";
      cx.stroke(slot.stroke);
    }
  }
  paintMicrostates(cx, setup, surface);
  cx.globalAlpha = 1;
  const shade = cx.createRadialGradient(cxp, cyp, radius * 0.5, cxp, cyp, radius);
  shade.addColorStop(0, withAlpha(surface.theme.ocean, 0));
  shade.addColorStop(1, withAlpha(surface.theme.ocean, 0.5));
  cx.fillStyle = shade;
  cx.beginPath();
  cx.arc(cxp, cyp, radius, 0, Math.PI * 2);
  cx.fill();
  cx.strokeStyle = withAlpha(surface.theme.glow, 0.7);
  cx.lineWidth = 1.5;
  cx.beginPath();
  cx.arc(cxp, cyp, radius, 0, Math.PI * 2);
  cx.stroke();
}

function paintSurface(cx: CanvasRenderingContext2D, setup: Setup, surface: Surface, atmosphere: boolean): void {
  if (setup.projection === "orthographic") paintGlobe(cx, setup, surface, atmosphere);
  else paintFlat(cx, setup, surface);
}

const MapContext = context<MapView | null>(null);
const ZoomContext = context<ZoomState | null>(null);

function mapViewOf(component: string): MapView {
  const view = MapContext();
  if (view === null) fail(component, "must be inside a WorldMap or Globe");
  return view;
}

function overlayStyle(view: MapView): ViewStyle {
  return { position: "absolute", left: 0, top: 0, width: view.width, height: view.height };
}

function nonNegativeOf(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || value < 0) fail(component, name + " must be a finite number, not below 0, got " + value);
  return value;
}

function graticuleOf(component: string, value: boolean | number | undefined, fallback: number): number {
  if (value === undefined) return fallback;
  if (value === false) return 0;
  if (value === true) return 15;
  if (!Number.isFinite(value) || value <= 0 || value > 90) {
    fail(component, "graticule must be true, false or a step from 1 to 90 degrees, got " + value);
  }
  return value;
}

function angleOf(component: string, name: string, value: number | (() => number) | undefined, fallback: number): number {
  return typeof value === "function" ? finiteOf(component, name, value()) : finiteOf(component, name, value ?? fallback);
}

function latitudeOf(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || Math.abs(value) > 90) fail(component, name + " must be from -90 to 90 degrees, got " + value);
  return value;
}

function strokeOf(component: string, value: number | undefined): number {
  return nonNegativeOf(component, "stroke", value ?? 0.7);
}

function readingOf(
  component: string,
  projection: unknown,
  center: unknown,
  rotate: number | undefined,
  scale: number | undefined,
): Reading {
  return {
    projection: projectionOf(component, projection ?? "equirectangular"),
    center: coordinateOf(component, "center", center ?? [0, 0]),
    rotate: finiteOf(component, "rotate", rotate ?? 0),
    scale: positiveOf(component, "scale", scale, 1),
  };
}

export type WorldMapProps = {
  projection?: MapProjection;
  center?: [number, number];
  rotate?: number;
  scale?: number;
  width?: number;
  height?: number;
  highlight?: Record<string, string>;
  values?: Record<string, number>;
  domain?: [number, number];
  theme?: GeoThemeInput;
  colors?: Partial<GeoTheme>;
  stroke?: number;
  graticule?: boolean | number;
  draw?: GeoProgress;
  children?: unknown;
};

function sameSetup(before: Setup | undefined, after: Setup): boolean {
  if (before === undefined) return false;
  if (
    before.projection !== after.projection ||
    before.width !== after.width ||
    before.height !== after.height ||
    before.lon !== after.lon ||
    before.centerV !== after.centerV ||
    before.cos !== after.cos ||
    before.sin !== after.sin ||
    before.pixels !== after.pixels
  ) {
    return false;
  }
  for (let i = 0; i < 9; i++) {
    if (before.basis[i] !== after.basis[i]) return false;
  }
  return true;
}

export function WorldMap(props: WorldMapProps) {
  const component = "WorldMap";
  const width = positiveOf(component, "width", props.width, 960);
  const height = positiveOf(component, "height", props.height, 540);
  const theme = resolveTheme(component, props.theme, props.colors);
  const zoom = ZoomContext();
  const reading = (): Reading => readingOf(component, props.projection, props.center, props.rotate, props.scale);
  if (isAudioPass()) {
    const stub: MapView = { width, height, theme, setup: () => setupAt(component, width, height, reading(), zoom) };
    return (
      <View style={{ width, height }}>
        <MapContext.Provider value={stub}>{props.children as JSX.Element}</MapContext.Provider>
      </View>
    );
  }
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.draw, frame, FRAMES);
  const setup = computed(() => setupAt(component, width, height, reading(), zoom), { equals: sameSetup });
  const view: MapView = { width, height, theme, setup };
  return (
    <View style={{ width, height }}>
      <Canvas
        style={overlayStyle(view)}
        draw={(cx) => {
          const fills = fillsOf(component, theme, props.highlight, props.values, props.domain);
          paintSurface(
            cx,
            view.setup(),
            { theme, fills, stroke: strokeOf(component, props.stroke), graticule: graticuleOf(component, props.graticule, 0), draw: progress() },
            false,
          );
        }}
      />
      <MapContext.Provider value={view}>{props.children as JSX.Element}</MapContext.Provider>
    </View>
  );
}

export type GlobeProps = {
  size?: number;
  spin?: number | (() => number);
  tilt?: number | (() => number);
  rotate?: number;
  scale?: number;
  graticule?: boolean | number;
  atmosphere?: boolean;
  highlight?: Record<string, string>;
  values?: Record<string, number>;
  domain?: [number, number];
  theme?: GeoThemeInput;
  colors?: Partial<GeoTheme>;
  stroke?: number;
  draw?: GeoProgress;
  children?: unknown;
};

export function Globe(props: GlobeProps) {
  const component = "Globe";
  const size = positiveOf(component, "size", props.size, 560);
  const canvas = Math.round(size * (1 + 2 * GLOBE_PAD));
  const theme = resolveTheme(component, props.theme, props.colors);
  const zoom = ZoomContext();
  const reading = (): Reading => ({
    ...readingOf(component, "orthographic", [angleOf(component, "spin", props.spin, 0), latitudeOf(component, "tilt", angleOf(component, "tilt", props.tilt, 15))], props.rotate, props.scale),
    radius: size / 2,
  });
  if (isAudioPass()) {
    const stub: MapView = { width: canvas, height: canvas, theme, setup: () => setupAt(component, canvas, canvas, reading(), zoom) };
    return (
      <View style={{ width: canvas, height: canvas }}>
        <MapContext.Provider value={stub}>{props.children as JSX.Element}</MapContext.Provider>
      </View>
    );
  }
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.draw, frame, FRAMES);
  const setup = computed(() => setupAt(component, canvas, canvas, reading(), zoom), { equals: sameSetup });
  const view: MapView = { width: canvas, height: canvas, theme, setup };
  const atmosphere = props.atmosphere ?? true;
  return (
    <View style={{ width: canvas, height: canvas }}>
      <Canvas
        style={overlayStyle(view)}
        draw={(cx) => {
          const fills = fillsOf(component, theme, props.highlight, props.values, props.domain);
          paintSurface(
            cx,
            view.setup(),
            { theme, fills, stroke: strokeOf(component, props.stroke), graticule: graticuleOf(component, props.graticule, 15), draw: progress() },
            atmosphere,
          );
        }}
      />
      <MapContext.Provider value={view}>{props.children as JSX.Element}</MapContext.Provider>
    </View>
  );
}

export type MapRouteProps = {
  from: [number, number];
  to: [number, number];
  progress?: GeoProgress;
  curve?: MapCurve;
  dash?: boolean;
  marker?: "plane" | "dot";
  color?: string;
  width?: number;
};

const ROUTE_SAMPLES = 96;
const PLANE_SHAPE: readonly [number, number][] = [
  [1, 0],
  [0.3, 0.13],
  [0.22, 0.8],
  [0.02, 0.8],
  [-0.2, 0.22],
  [-0.7, 0.4],
  [-0.84, 0.4],
  [-0.84, 0.12],
  [-0.92, 0.1],
  [-0.92, -0.1],
  [-0.84, -0.12],
  [-0.84, -0.4],
  [-0.7, -0.4],
  [-0.2, -0.22],
  [0.02, -0.8],
  [0.22, -0.8],
  [0.3, -0.13],
];

function curveOf(component: string, value: unknown): MapCurve {
  if (value === undefined || value === "great-circle" || value === "arc") return (value ?? "great-circle") as MapCurve;
  fail(component, 'curve must be "great-circle" or "arc", got ' + JSON.stringify(value));
}

function flatChord(setup: Setup, from: [number, number], to: [number, number]): number {
  planar(setup.projection, 0, from[1]);
  const startX = PLANE[0];
  const startY = PLANE[1];
  planar(setup.projection, wrapDeg(to[0] - from[0]), to[1]);
  return setup.pixels * Math.hypot(PLANE[0] - startX, PLANE[1] - startY);
}

function routePoints(setup: Setup, from: [number, number], to: [number, number], curve: MapCurve): readonly MapPoint[] {
  const camKey = setup.projection === "orthographic" ? globeProjectionKey(setup) : flatProjectionKey(setup);
  const key = `${camKey}|${numKey(from[0])}|${numKey(from[1])}|${numKey(to[0])}|${numKey(to[1])}|${curve}`;
  const cached = lruGet(ROUTE_CACHE, key);
  if (cached !== undefined) return cached;
  const a = toUnit(from[0], from[1]);
  const b = toUnit(to[0], to[1]);
  const angle = angleBetween(a, b);
  const flat = setup.projection !== "orthographic";
  const chord = flat ? flatChord(setup, from, to) : 0;
  const points: MapPoint[] = [];
  for (let k = 0; k <= ROUTE_SAMPLES; k++) {
    const t = k / ROUTE_SAMPLES;
    const p = greatPoint(a, b, t);
    const lift = curve === "arc" ? Math.sin(Math.PI * t) : 0;
    if (flat) {
      const [lon, lat] = toLonLat(p[0], p[1], p[2]);
      flatScreen(setup, wrapDeg(lon - setup.lon), lat);
      SCR[1] -= 0.22 * chord * lift;
      points.push({ x: SCR[0], y: SCR[1], visible: true });
    } else {
      const depth = sphereDepth(setup, p[0], p[1], p[2]);
      const radius = 1 + ((0.4 * angle) / Math.PI) * lift * clamp01(depth / 0.25);
      const x = p[0] * radius;
      const y = p[1] * radius;
      const z = p[2] * radius;
      sphereScreen(setup, x, y, z);
      points.push({ x: SCR[0], y: SCR[1], visible: sphereDepth(setup, x, y, z) >= 0 });
    }
  }
  return lruSet(ROUTE_CACHE, key, points);
}

function strokePoints(cx: CanvasRenderingContext2D, points: readonly MapPoint[], seam: number, wrap: { left: number; right: number } | null): void {
  let open = false;
  for (let k = 0; k < points.length; k++) {
    const point = points[k];
    const before = k > 0 ? points[k - 1] : null;
    if (!point.visible) {
      if (open) cx.stroke();
      open = false;
      continue;
    }
    if (before !== null && before.visible && Math.abs(point.x - before.x) > seam) {
      if (wrap !== null) {
        const east = point.x < before.x;
        const edge = east ? wrap.right : wrap.left;
        const far = east ? wrap.left : wrap.right;
        const shift = east ? wrap.right - wrap.left : wrap.left - wrap.right;
        const y = before.y + ((point.y - before.y) * (edge - before.x)) / (point.x + shift - before.x);
        if (open) {
          cx.lineTo(edge, y);
          cx.stroke();
        }
        cx.beginPath();
        cx.moveTo(far, y);
        cx.lineTo(point.x, point.y);
        open = true;
        continue;
      }
      if (open) cx.stroke();
      open = false;
    }
    if (!open) {
      cx.beginPath();
      cx.moveTo(point.x, point.y);
      open = true;
    } else {
      cx.lineTo(point.x, point.y);
    }
  }
  if (open) cx.stroke();
}

export function MapRoute(props: MapRouteProps) {
  if (isAudioPass()) return null;
  const component = "MapRoute";
  const view = mapViewOf(component);
  const from = coordinateOf(component, "from", props.from);
  const to = coordinateOf(component, "to", props.to);
  const curve = curveOf(component, props.curve);
  const marker = props.marker;
  if (marker !== undefined && marker !== "plane" && marker !== "dot") {
    fail(component, 'marker must be "plane" or "dot", got ' + JSON.stringify(marker));
  }
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const color = colorOrOf(component, "color", props.color, view.theme.accents[0]);
  const lineWidth = positiveOf(component, "width", props.width, 3);
  const dashed = props.dash === true;
  return (
    <Canvas
      style={overlayStyle(view)}
      draw={(cx) => {
        const setup = view.setup();
        const all = routePoints(setup, from, to, curve);
        const head = progress() * ROUTE_SAMPLES;
        const index = Math.min(Math.floor(head), ROUTE_SAMPLES);
        const shown = all.slice(0, index + 1);
        if (index < ROUTE_SAMPLES && head > index) {
          const a = all[index];
          const b = all[index + 1];
          shown.push({ x: a.x + (b.x - a.x) * (head - index), y: a.y + (b.y - a.y) * (head - index), visible: a.visible && b.visible });
        }
        const wrap = setup.projection === "orthographic" ? null : { left: view.width / 2 - setup.pixels, right: view.width / 2 + setup.pixels };
        const seam = wrap === null ? view.width / 2 : setup.pixels;
        cx.lineCap = "round";
        cx.lineJoin = "round";
        cx.strokeStyle = color;
        cx.globalAlpha = 0.25;
        cx.lineWidth = lineWidth * 0.6;
        cx.setLineDash(dashed ? [6, 8] : []);
        strokePoints(cx, all, seam, wrap);
        cx.globalAlpha = 1;
        cx.lineWidth = lineWidth;
        strokePoints(cx, shown, seam, wrap);
        cx.setLineDash([]);
        const tip = shown[shown.length - 1];
        const before = shown[shown.length - 2];
        if (marker === undefined || tip === undefined || before === undefined || !tip.visible) return;
        if (marker === "dot") {
          cx.fillStyle = color;
          cx.beginPath();
          cx.arc(tip.x, tip.y, lineWidth * 1.6, 0, Math.PI * 2);
          cx.fill();
          cx.strokeStyle = view.theme.surface;
          cx.lineWidth = 1.5;
          cx.stroke();
          return;
        }
        const angleOf = Math.atan2(tip.y - before.y, tip.x - before.x);
        const size = lineWidth * 4.2;
        const cos = Math.cos(angleOf);
        const sin = Math.sin(angleOf);
        cx.fillStyle = color;
        cx.beginPath();
        PLANE_SHAPE.forEach(([px, py], index) => {
          const x = tip.x + size * (px * cos - py * sin);
          const y = tip.y + size * (px * sin + py * cos);
          if (index === 0) cx.moveTo(x, y);
          else cx.lineTo(x, y);
        });
        cx.closePath();
        cx.fill();
      }}
    />
  );
}

export type MapPinProps = {
  at: [number, number];
  label?: string;
  color?: string;
  size?: number;
  delay?: number;
  progress?: GeoProgress;
};

function pill(cx: CanvasRenderingContext2D, x: number, y: number, width: number, height: number, fill: string): void {
  cx.fillStyle = fill;
  cx.beginPath();
  cx.roundRect(x, y, width, height, height / 2);
  cx.fill();
}

export function MapPin(props: MapPinProps) {
  if (isAudioPass()) return null;
  const component = "MapPin";
  const view = mapViewOf(component);
  const at = coordinateOf(component, "at", props.at);
  const size = positiveOf(component, "size", props.size, 9);
  const delay = nonNegativeOf(component, "delay", props.delay ?? 0);
  const frame = FrameContext().frame;
  const drop =
    props.progress === undefined
      ? computed(() => easeOutBounce(clamp01((frame() - delay) / PIN_FRAMES)))
      : progressOf(component, props.progress, frame, PIN_FRAMES);
  const color = colorOrOf(component, "color", props.color, view.theme.accents[4]);
  return (
    <Canvas
      style={overlayStyle(view)}
      draw={(cx) => {
        const amount = drop();
        const point = pointOf(view.setup(), at[0], at[1]);
        if (!point.visible || amount <= 0) return;
        const tipY = point.y - (1 - amount) * size * 9;
        const headY = tipY - size * 2.6;
        cx.globalAlpha = clamp01(amount * 3) * 0.35;
        cx.fillStyle = "#000000";
        cx.beginPath();
        for (let k = 0; k <= 24; k++) {
          const angle = (k / 24) * Math.PI * 2;
          const x = point.x + Math.cos(angle) * size * 0.9;
          const y = point.y + Math.sin(angle) * size * 0.32;
          if (k === 0) cx.moveTo(x, y);
          else cx.lineTo(x, y);
        }
        cx.fill();
        cx.globalAlpha = clamp01(amount * 3);
        cx.fillStyle = color;
        cx.beginPath();
        cx.moveTo(point.x, tipY);
        cx.lineTo(point.x - size * 0.78, headY + size * 0.62);
        cx.lineTo(point.x + size * 0.78, headY + size * 0.62);
        cx.closePath();
        cx.fill();
        cx.beginPath();
        cx.arc(point.x, headY, size, 0, Math.PI * 2);
        cx.fill();
        cx.fillStyle = view.theme.surface;
        cx.beginPath();
        cx.arc(point.x, headY, size * 0.4, 0, Math.PI * 2);
        cx.fill();
        if (props.label !== undefined) {
          const fontSize = Math.max(14, size * 1.5);
          cx.font = "600 " + fontSize + "px " + FONT;
          const text = props.label;
          const width = cx.measureText(text).width + fontSize;
          const height = fontSize * 1.7;
          const restingHead = point.y - size * 2.6;
          const above = restingHead - size - 10 - height >= 4;
          const top = above ? headY - size - 10 - height : tipY + 10;
          pill(cx, point.x - width / 2, top, width, height, withAlpha(view.theme.surface, 0.92));
          cx.fillStyle = view.theme.ink;
          cx.textAlign = "center";
          cx.textBaseline = "middle";
          cx.fillText(text, point.x, top + height / 2);
        }
        cx.globalAlpha = 1;
      }}
    />
  );
}

export type MapLabelProps = {
  at: [number, number];
  text: string;
  color?: string;
  size?: number;
  delay?: number;
  progress?: GeoProgress;
};

export function MapLabel(props: MapLabelProps) {
  if (isAudioPass()) return null;
  const component = "MapLabel";
  const view = mapViewOf(component);
  const at = coordinateOf(component, "at", props.at);
  if (typeof props.text !== "string" || props.text.length === 0) fail(component, "text must be a non-empty string");
  const size = positiveOf(component, "size", props.size, 22);
  const delay = nonNegativeOf(component, "delay", props.delay ?? 0);
  const frame = FrameContext().frame;
  const shown =
    props.progress === undefined
      ? computed(() => easeOutCubic(clamp01((frame() - delay) / FRAMES)))
      : progressOf(component, props.progress, frame, FRAMES);
  const color = colorOrOf(component, "color", props.color, view.theme.ink);
  return (
    <Canvas
      style={overlayStyle(view)}
      draw={(cx) => {
        const amount = shown();
        const point = pointOf(view.setup(), at[0], at[1]);
        if (!point.visible || amount <= 0) return;
        cx.globalAlpha = amount;
        cx.font = "600 " + size + "px " + FONT;
        cx.textAlign = "center";
        cx.textBaseline = "middle";
        const width = cx.measureText(props.text).width + size;
        const height = size * 1.7;
        pill(cx, point.x - width / 2, point.y - size * 1.5 - height, width, height, withAlpha(view.theme.surface, 0.9));
        cx.fillStyle = color;
        cx.fillText(props.text, point.x, point.y - size * 1.5 - height / 2);
        cx.fillStyle = color;
        cx.beginPath();
        cx.arc(point.x, point.y, size * 0.2, 0, Math.PI * 2);
        cx.fill();
        cx.globalAlpha = 1;
      }}
    />
  );
}

export type MapZoomProps = {
  to: string | MapBox;
  at?: number;
  durationInFrames?: number;
  children?: unknown;
};

function boxOf(component: string, value: unknown): MapBox {
  if (!Array.isArray(value) || value.length !== 4 || !value.every((part) => typeof part === "number" && Number.isFinite(part))) {
    fail(component, 'to must be a country code or [minLon, minLat, maxLon, maxLat], got ' + JSON.stringify(value));
  }
  const [minLon, minLat, maxLon, maxLat] = value as MapBox;
  if (!(minLon < maxLon) || !(minLat < maxLat) || minLat < -90 || maxLat > 90) {
    fail(component, "to must be a box with minLon < maxLon and minLat < maxLat inside -90..90, got " + JSON.stringify(value));
  }
  return [minLon, minLat, maxLon, maxLat];
}

export function MapZoom(props: MapZoomProps) {
  if (isAudioPass()) return <>{props.children as JSX.Element}</>;
  const component = "MapZoom";
  const box = typeof props.to === "string" ? countryBox(component, props.to) : boxOf(component, props.to);
  const at = nonNegativeOf(component, "at", props.at ?? 0);
  const duration = positiveOf(component, "durationInFrames", props.durationInFrames, 60);
  const frame = FrameContext().frame;
  const state: ZoomState = { box, progress: computed(() => easeInOutCubic(clamp01((frame() - at) / duration))) };
  return <ZoomContext.Provider value={state}>{props.children as JSX.Element}</ZoomContext.Provider>;
}

export function project(lonlat: readonly [number, number], options: ProjectOptions): MapPoint {
  const [lon, lat] = coordinateOf("project", "lonlat", lonlat);
  return pointOf(makeSetup("project", options), lon, lat);
}

export function greatCircle(from: readonly [number, number], to: readonly [number, number], count: number): [number, number][] {
  const start = coordinateOf("greatCircle", "from", from);
  const end = coordinateOf("greatCircle", "to", to);
  if (!Number.isInteger(count) || count < 1) fail("greatCircle", "count must be a whole number from 1, got " + count);
  const a = toUnit(start[0], start[1]);
  const b = toUnit(end[0], end[1]);
  const points: [number, number][] = [];
  for (let k = 0; k <= count; k++) {
    const p = greatPoint(a, b, k / count);
    points.push(toLonLat(p[0], p[1], p[2]));
  }
  return points;
}

type Point2 = { x: number; y: number };
type Box = { x: number; y: number; width: number; height: number };

function partOf(progress: number, index: number, count: number): number {
  if (count <= 1) return clamp01(progress);
  const start = (index / (count - 1)) * 0.4;
  return clamp01((progress - start) / 0.6);
}

function measureOf(cx: CanvasRenderingContext2D, text: string, size: number, weight = 600): number {
  cx.font = weight + " " + size + "px " + FONT;
  return cx.measureText(text).width;
}

function ellipsize(cx: CanvasRenderingContext2D, text: string, maxWidth: number, size: number, weight = 600): string {
  if (measureOf(cx, text, size, weight) <= maxWidth) return text;
  let shown = text;
  while (shown.length > 1 && measureOf(cx, shown + "…", size, weight) > maxWidth) shown = shown.slice(0, -1);
  return shown + "…";
}

function wrapLines(cx: CanvasRenderingContext2D, text: string, maxWidth: number, size: number, maxLines: number, weight = 600): string[] {
  const words = text.split(/\s+/).filter((word) => word.length > 0);
  const lines: string[] = [];
  let line = "";
  for (const word of words) {
    const candidate = line === "" ? word : line + " " + word;
    if (line === "" || measureOf(cx, candidate, size, weight) <= maxWidth) line = candidate;
    else {
      lines.push(line);
      line = word;
    }
  }
  if (line !== "") lines.push(line);
  if (lines.length <= maxLines) return lines;
  const kept = lines.slice(0, maxLines);
  kept[maxLines - 1] = ellipsize(cx, lines.slice(maxLines - 1).join(" "), maxWidth, size, weight);
  return kept;
}

function insideQuad(point: Point2, quad: readonly Point2[]): boolean {
  let sign = 0;
  for (let k = 0; k < quad.length; k++) {
    const a = quad[k];
    const b = quad[(k + 1) % quad.length];
    const cross = (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x);
    if (cross === 0) continue;
    if (sign === 0) sign = Math.sign(cross);
    else if (Math.sign(cross) !== sign) return false;
  }
  return sign !== 0;
}

function fitLabel(cx: CanvasRenderingContext2D, text: string, available: number, largest: number, smallest: number): { size: number; lines: string[] } {
  for (let size = largest; size > smallest; size -= 2) {
    const lines = wrapLines(cx, text, available, size, 2, 700);
    if (lines.every((line) => measureOf(cx, line, size, 700) <= available)) return { size, lines };
  }
  const lines = wrapLines(cx, text, available, smallest, 2, 700).map((line) => ellipsize(cx, line, available, smallest, 700));
  return { size: smallest, lines };
}

function cubic(a: Point2, b: Point2, c: Point2, d: Point2, count: number): Point2[] {
  const out: Point2[] = [];
  for (let k = 0; k <= count; k++) {
    const t = k / count;
    const u = 1 - t;
    const wa = u * u * u;
    const wb = 3 * u * u * t;
    const wc = 3 * u * t * t;
    const wd = t * t * t;
    out.push({ x: wa * a.x + wb * b.x + wc * c.x + wd * d.x, y: wa * a.y + wb * b.y + wc * c.y + wd * d.y });
  }
  return out;
}

function truncated(points: readonly Point2[], fraction: number): Point2[] {
  const at = clamp01(fraction) * (points.length - 1);
  const index = Math.floor(at);
  const out = points.slice(0, index + 1);
  if (index < points.length - 1 && at > index) {
    const a = points[index];
    const b = points[index + 1];
    const t = at - index;
    out.push({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
  }
  return out;
}

function strokeLine(cx: CanvasRenderingContext2D, points: readonly Point2[]): void {
  if (points.length < 2) return;
  cx.beginPath();
  cx.moveTo(points[0].x, points[0].y);
  for (let k = 1; k < points.length; k++) cx.lineTo(points[k].x, points[k].y);
  cx.stroke();
}

function arrowhead(cx: CanvasRenderingContext2D, tip: Point2, from: Point2, size: number, color: string): void {
  const angle = Math.atan2(tip.y - from.y, tip.x - from.x);
  const back = { x: tip.x - Math.cos(angle) * size, y: tip.y - Math.sin(angle) * size };
  const spread = size * 0.55;
  cx.fillStyle = color;
  cx.beginPath();
  cx.moveTo(tip.x, tip.y);
  cx.lineTo(back.x - Math.sin(angle) * spread, back.y + Math.cos(angle) * spread);
  cx.lineTo(back.x + Math.sin(angle) * spread, back.y - Math.cos(angle) * spread);
  cx.closePath();
  cx.fill();
}

function panel(cx: CanvasRenderingContext2D, box: Box, radius: number, fill: string, stroke: string, lineWidth: number): void {
  cx.beginPath();
  cx.roundRect(box.x, box.y, box.width, box.height, radius);
  cx.fillStyle = fill;
  cx.fill();
  if (lineWidth > 0) {
    cx.strokeStyle = stroke;
    cx.lineWidth = lineWidth;
    cx.stroke();
  }
}

function fitting(contentWidth: number, contentHeight: number, width: number, height: number, pad: number, grow = false): { k: number; ox: number; oy: number } {
  const fitted = Math.min((width - 2 * pad) / Math.max(1, contentWidth), (height - 2 * pad) / Math.max(1, contentHeight));
  const k = grow ? fitted : Math.min(1, fitted);
  return { k, ox: (width - contentWidth * k) / 2, oy: (height - contentHeight * k) / 2 };
}

function diagramCanvas(width: number, height: number, draw: (cx: CanvasRenderingContext2D) => void): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  return (
    <View style={{ width, height }}>
      <Canvas style={{ width, height }} draw={(cx) => draw(cx)} />
    </View>
  );
}

function indexOfId(component: string, ids: Map<string, number>, id: string): number {
  const index = ids.get(id);
  if (index === undefined) fail(component, 'edge refers to "' + id + '", which is not a node id');
  return index;
}

function idMap(component: string, ids: readonly string[]): Map<string, number> {
  const map = new Map<string, number>();
  ids.forEach((id, index) => {
    if (typeof id !== "string" || id.length === 0) fail(component, "node ids must be non-empty strings, got " + JSON.stringify(id));
    if (map.has(id)) fail(component, 'node id "' + id + '" appears twice');
    map.set(id, index);
  });
  return map;
}

function sizeCheck(component: string, width: number | undefined, height: number | undefined, fallbackWidth: number, fallbackHeight: number): [number, number] {
  return [positiveOf(component, "width", width, fallbackWidth), positiveOf(component, "height", height, fallbackHeight)];
}

function ranksOf(count: number, pairs: readonly [number, number][]): { rank: number[]; back: boolean[] } {
  const out: number[][] = Array.from({ length: count }, () => []);
  for (const [from, to] of pairs) out[from].push(to);
  const state = new Array<number>(count).fill(0);
  const back = new Set<string>();
  const visit = (vertex: number): void => {
    state[vertex] = 1;
    for (const next of out[vertex]) {
      if (state[next] === 1) back.add(vertex + ">" + next);
      else if (state[next] === 0) visit(next);
    }
    state[vertex] = 2;
  };
  for (let vertex = 0; vertex < count; vertex++) if (state[vertex] === 0) visit(vertex);
  const rank = new Array<number>(count).fill(0);
  for (let pass = 0; pass <= count; pass++) {
    let changed = false;
    for (const [from, to] of pairs) {
      if (back.has(from + ">" + to)) continue;
      if (rank[to] < rank[from] + 1) {
        rank[to] = rank[from] + 1;
        changed = true;
      }
    }
    if (!changed) break;
  }
  return { rank, back: pairs.map(([from, to]) => back.has(from + ">" + to)) };
}

function layersOf(count: number, rank: readonly number[], pairs: readonly [number, number][]): number[][] {
  const depth = rank.reduce((most, value) => Math.max(most, value), 0);
  const layers: number[][] = Array.from({ length: depth + 1 }, () => []);
  for (let vertex = 0; vertex < count; vertex++) layers[rank[vertex]].push(vertex);
  const position = new Array<number>(count).fill(0);
  const refresh = (): void => layers.forEach((layer) => layer.forEach((vertex, at) => (position[vertex] = at)));
  refresh();
  const incoming: number[][] = Array.from({ length: count }, () => []);
  const outgoing: number[][] = Array.from({ length: count }, () => []);
  for (const [from, to] of pairs) {
    if (rank[to] > rank[from]) {
      incoming[to].push(from);
      outgoing[from].push(to);
    }
  }
  for (let sweep = 0; sweep < 4; sweep++) {
    const downward = sweep % 2 === 0;
    const order = downward ? layers.map((_, index) => index) : layers.map((_, index) => layers.length - 1 - index);
    for (const level of order) {
      const neighbours = downward ? incoming : outgoing;
      const layer = layers[level];
      const barycentre = (vertex: number): number => {
        const linked = neighbours[vertex];
        if (linked.length === 0) return position[vertex];
        return linked.reduce((sum, other) => sum + position[other], 0) / linked.length;
      };
      const keyed = layer.map((vertex) => ({ vertex, key: barycentre(vertex) }));
      keyed.sort((a, b) => a.key - b.key || position[a.vertex] - position[b.vertex]);
      layers[level] = keyed.map((entry) => entry.vertex);
      refresh();
    }
  }
  return layers;
}

type FlowLayout = {
  boxes: Box[];
  screenRoutes: Point2[][];
  screenLabels: Point2[];
  rankOf: number[];
  wrappedLabels: string[][];
  k: number;
  ox: number;
  oy: number;
};

const FLOW_CACHE = makeLru<FlowLayout>(MAX_FLOW_CACHE);

function flowCacheKey(
  labels: readonly string[],
  pairs: readonly [number, number][],
  mode: "dagre-like" | "grid",
  vertical: boolean,
  width: number,
  height: number,
): string {
  const pairParts = pairs.map(([from, to]) => `${from}>${to}`).join(",");
  return `${mode}|${vertical ? 1 : 0}|${numKey(width)}|${numKey(height)}|${JSON.stringify(labels)}|${pairParts}`;
}

function flowSizes(cx: CanvasRenderingContext2D, labels: readonly string[]): { width: number; height: number }[] {
  return labels.map((label) => {
    const lines = wrapLines(cx, label, 220, 22, 2);
    const textWidth = lines.reduce((most, line) => Math.max(most, measureOf(cx, line, 22)), 0);
    return { width: Math.max(160, textWidth + 44), height: Math.max(64, lines.length * 28 + 28) };
  });
}

function centreOf(box: Box): Point2 {
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

function flowSegment(a: Point2, b: Point2, vertical: boolean): Point2[] {
  if (vertical) {
    const middle = (a.y + b.y) / 2;
    return cubic(a, { x: a.x, y: middle }, { x: b.x, y: middle }, b, 28);
  }
  const middle = (a.x + b.x) / 2;
  return cubic(a, { x: middle, y: a.y }, { x: middle, y: b.y }, b, 28);
}

function chainCurve(centres: readonly Point2[], vertical: boolean): Point2[] {
  const out: Point2[] = [centres[0]];
  for (let at = 1; at < centres.length; at++) {
    const segment = flowSegment(centres[at - 1], centres[at], vertical);
    for (let k = 1; k < segment.length; k++) out.push(segment[k]);
  }
  return out;
}

function gridCurve(a: Point2, b: Point2): Point2[] {
  const length = Math.max(1, Math.hypot(b.x - a.x, b.y - a.y));
  const bend = length * 0.12;
  const control = { x: (a.x + b.x) / 2 - ((b.y - a.y) / length) * bend, y: (a.y + b.y) / 2 + ((b.x - a.x) / length) * bend };
  return cubic(a, control, control, b, 28);
}

type Span = { start: number; size: number };

function crossSpan(box: Box, vertical: boolean): Span {
  return vertical ? { start: box.x, size: box.width } : { start: box.y, size: box.height };
}

function rankSpan(box: Box, vertical: boolean): Span {
  return vertical ? { start: box.y, size: box.height } : { start: box.x, size: box.width };
}

function pointOn(cross: number, rank: number, vertical: boolean): Point2 {
  return vertical ? { x: cross, y: rank } : { x: rank, y: cross };
}

function sideBlocked(nodes: readonly Box[], box: Box, vertical: boolean, side: 1 | -1): boolean {
  const rank = rankSpan(box, vertical);
  const cross = crossSpan(box, vertical);
  const centre = cross.start + cross.size / 2;
  return nodes.some((other) => {
    if (other === box) return false;
    const otherRank = rankSpan(other, vertical);
    if (otherRank.start >= rank.start + rank.size || otherRank.start + otherRank.size <= rank.start) return false;
    const otherCross = crossSpan(other, vertical);
    const otherCentre = otherCross.start + otherCross.size / 2;
    return side > 0 ? otherCentre > centre : otherCentre < centre;
  });
}

function bulgeCurve(nodes: readonly Box[], from: Box, to: Box, vertical: boolean, lanes: number[]): Point2[] {
  const score = (side: 1 | -1): number => Number(sideBlocked(nodes, from, vertical, side)) + Number(sideBlocked(nodes, to, vertical, side));
  const side: 1 | -1 = score(1) <= score(-1) ? 1 : -1;
  const spans = nodes.map((box) => crossSpan(box, vertical));
  const outer = side > 0 ? Math.max(...spans.map((span) => span.start + span.size)) : Math.min(...spans.map((span) => span.start));
  const slot = side > 0 ? 1 : 0;
  const lane = outer + side * (70 + 18 * lanes[slot]);
  lanes[slot] += 1;
  const exitOf = (box: Box): number => {
    const span = crossSpan(box, vertical);
    return side > 0 ? span.start + span.size : span.start;
  };
  const rankFrom = rankSpan(from, vertical);
  const rankTo = rankSpan(to, vertical);
  const rankFromCentre = rankFrom.start + rankFrom.size / 2;
  const rankToCentre = rankTo.start + rankTo.size / 2;
  return cubic(
    pointOn(exitOf(from), rankFromCentre, vertical),
    pointOn(lane, rankFromCentre, vertical),
    pointOn(lane, rankToCentre, vertical),
    pointOn(exitOf(to), rankToCentre, vertical),
    28,
  );
}

function insideBox(point: Point2, box: Box): boolean {
  return point.x > box.x && point.x < box.x + box.width && point.y > box.y && point.y < box.y + box.height;
}

function exitPoint(inner: Point2, outer: Point2, box: Box): Point2 {
  const dx = outer.x - inner.x;
  const dy = outer.y - inner.y;
  let t = 1;
  if (dx > 0) t = Math.min(t, (box.x + box.width - inner.x) / dx);
  else if (dx < 0) t = Math.min(t, (box.x - inner.x) / dx);
  if (dy > 0) t = Math.min(t, (box.y + box.height - inner.y) / dy);
  else if (dy < 0) t = Math.min(t, (box.y - inner.y) / dy);
  return { x: inner.x + dx * t, y: inner.y + dy * t };
}

function trimRoute(points: readonly Point2[], from: Box, to: Box): Point2[] {
  let start = 0;
  while (start < points.length - 1 && insideBox(points[start], from)) start++;
  let end = points.length - 1;
  while (end > 0 && insideBox(points[end], to)) end--;
  if (start > end) return [];
  const route = points.slice(start, end + 1);
  if (start > 0) route.unshift(exitPoint(points[start - 1], points[start], from));
  if (end < points.length - 1) route.push(exitPoint(points[end + 1], points[end], to));
  return route;
}

function layoutFlow(
  cx: CanvasRenderingContext2D,
  labels: readonly string[],
  pairs: readonly [number, number][],
  mode: "dagre-like" | "grid",
  vertical: boolean,
  width: number,
  height: number,
): FlowLayout {
  const key = flowCacheKey(labels, pairs, mode, vertical, width, height);
  const cached = lruGet(FLOW_CACHE, key);
  if (cached !== undefined) return cached;
  const count = labels.length;
  const sizes = flowSizes(cx, labels);
  const gap = 36;
  const level = 92;
  const chains: number[][] = [];
  const bulged = pairs.map(() => false);
  let all: Box[] = [];
  if (mode === "grid") {
    const columns = Math.ceil(Math.sqrt(count));
    const cellWidth = Math.max(...sizes.map((size) => size.width)) + gap;
    const cellHeight = Math.max(...sizes.map((size) => size.height)) + level * 0.6;
    all = labels.map((_, index) => {
      const size = sizes[index];
      return {
        x: (index % columns) * cellWidth + (cellWidth - gap - size.width) / 2,
        y: Math.floor(index / columns) * cellHeight + (cellHeight - level * 0.6 - size.height) / 2,
        width: size.width,
        height: size.height,
      };
    });
    for (const [from, to] of pairs) chains.push([from, to]);
  } else {
    const ranked = ranksOf(count, pairs);
    const rank = [...ranked.rank];
    const chainPairs: [number, number][] = [];
    pairs.forEach(([from, to], edge) => {
      if (ranked.back[edge]) {
        bulged[edge] = true;
        chains.push([from, to]);
        return;
      }
      const chain = [from];
      for (let step = 1; step < ranked.rank[to] - ranked.rank[from]; step++) {
        chain.push(sizes.length);
        sizes.push({ width: 0, height: 0 });
        rank.push(ranked.rank[from] + step);
      }
      chain.push(to);
      for (let at = 1; at < chain.length; at++) chainPairs.push([chain[at - 1], chain[at]]);
      chains.push(chain);
    });
    const layers = layersOf(sizes.length, rank, chainPairs);
    all = sizes.map(() => ({ x: 0, y: 0, width: 0, height: 0 }));
    const along = layers.map((layer) => layer.reduce((sum, vertex) => sum + (vertical ? sizes[vertex].width : sizes[vertex].height), 0) + gap * Math.max(0, layer.length - 1));
    const span = Math.max(0, ...along);
    let cursor = 0;
    layers.forEach((layer, index) => {
      const thickness = Math.max(0, ...layer.map((vertex) => (vertical ? sizes[vertex].height : sizes[vertex].width)));
      let offset = (span - along[index]) / 2;
      for (const vertex of layer) {
        const size = sizes[vertex];
        const lengthOfNode = vertical ? size.width : size.height;
        const across = vertical ? size.height : size.width;
        all[vertex] = vertical
          ? { x: offset, y: cursor + (thickness - across) / 2, width: size.width, height: size.height }
          : { x: cursor + (thickness - across) / 2, y: offset, width: size.width, height: size.height };
        offset += lengthOfNode + gap;
      }
      cursor += thickness + level;
    });
  }
  const right = Math.max(...all.map((box) => box.x + box.width));
  const bottom = Math.max(...all.map((box) => box.y + box.height));
  const fit = fitting(right, bottom, width, height, 48);
  const place = (point: Point2): Point2 => ({ x: fit.ox + point.x * fit.k, y: fit.oy + point.y * fit.k });
  const screenRoutes: Point2[][] = [];
  const screenLabels: Point2[] = [];
  const lanes = [0, 0];
  chains.forEach((chain, edge) => {
    const first = all[chain[0]];
    const last = all[chain[chain.length - 1]];
    let sample: Point2[];
    if (mode === "grid") sample = gridCurve(centreOf(first), centreOf(last));
    else if (bulged[edge]) sample = bulgeCurve(all.slice(0, count), first, last, vertical, lanes);
    else sample = chainCurve(chain.map((vertex) => centreOf(all[vertex])), vertical);
    screenLabels.push(place(sample[Math.floor(sample.length / 2)]));
    screenRoutes.push(trimRoute(sample, first, last).map(place));
  });
  const boxes = all.slice(0, count);
  const order = boxes.map((box, index) => ({ index, key: box.y * 10000 + box.x }));
  order.sort((a, b) => a.key - b.key);
  const rankOf = new Array<number>(count).fill(0);
  order.forEach((entry, at) => (rankOf[entry.index] = at));
  const fontSize = 22 * fit.k;
  const wrappedLabels = labels.map((label) => wrapLines(cx, label, 220 * fit.k, fontSize, 2));
  return lruSet(FLOW_CACHE, key, { boxes, screenRoutes, screenLabels, rankOf, wrappedLabels, k: fit.k, ox: fit.ox, oy: fit.oy });
}

export type FlowChartNode = { id: string; label: string; color?: string };
export type FlowChartEdge = { from: string; to: string; label?: string };
export type FlowChartProps = {
  nodes: FlowChartNode[];
  edges: FlowChartEdge[];
  layout?: "dagre-like" | "grid";
  direction?: "TB" | "LR";
  width?: number;
  height?: number;
  progress?: GeoProgress;
  theme?: GeoThemeInput;
};

export function FlowChart(props: FlowChartProps) {
  const component = "FlowChart";
  const [width, height] = sizeCheck(component, props.width, props.height, 1280, 720);
  const theme = resolveTheme(component, props.theme);
  const layout = props.layout ?? "dagre-like";
  if (layout !== "dagre-like" && layout !== "grid") fail(component, 'layout must be "dagre-like" or "grid", got ' + JSON.stringify(layout));
  const direction = props.direction ?? "TB";
  if (direction !== "TB" && direction !== "LR") fail(component, 'direction must be "TB" or "LR", got ' + JSON.stringify(direction));
  if (!Array.isArray(props.nodes) || props.nodes.length === 0) fail(component, "needs at least one node");
  const ids = idMap(component, props.nodes.map((node) => node.id));
  const pairs = props.edges.map((edge): [number, number] => [indexOfId(component, ids, edge.from), indexOfId(component, ids, edge.to)]);
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  props.edges.forEach((edge) => {
    if (edge.from === edge.to) fail(component, 'edge from "' + edge.from + '" to itself has no route to draw');
  });
  const labels = props.nodes.map((node) => String(node.label));
  const colors = props.nodes.map((node, index) => colorOrOf(component, "nodes[" + index + "].color", node.color, theme.accents[index % theme.accents.length]));
  let flowPlan: ReturnType<typeof layoutFlow> | null = null;
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    const plan = (flowPlan ??= layoutFlow(cx, labels, pairs, layout, direction === "TB", width, height));
    const nodeAmount = (index: number): number => partOf(p, plan.rankOf[index] ?? 0, plan.boxes.length);
    const edgeAmount = (edge: number): number => clamp01((p - 0.35 - 0.35 * (edge / Math.max(1, pairs.length))) / 0.3);
    plan.screenRoutes.forEach((points, edge) => {
      const reveal = edgeAmount(edge);
      if (reveal <= 0 || points.length < 2) return;
      cx.strokeStyle = theme.muted;
      cx.globalAlpha = 0.85;
      cx.lineWidth = 2.2 * plan.k;
      cx.lineCap = "round";
      strokeLine(cx, truncated(points, reveal));
      if (reveal >= 0.999) arrowhead(cx, points[points.length - 1], points[points.length - 2], 14 * plan.k, theme.muted);
      cx.globalAlpha = 1;
    });
    plan.boxes.forEach((box, index) => {
      const amount = nodeAmount(index);
      if (amount <= 0) return;
      const scaleUp = 0.9 + 0.1 * easeOutCubic(amount);
      const cxBox = (box.x + box.width / 2) * plan.k + plan.ox;
      const cyBox = (box.y + box.height / 2) * plan.k + plan.oy;
      const w = box.width * plan.k * scaleUp;
      const h = box.height * plan.k * scaleUp;
      cx.globalAlpha = amount;
      panel(cx, { x: cxBox - w / 2, y: cyBox - h / 2, width: w, height: h }, 14 * plan.k, theme.surface, colors[index], 2.5 * plan.k);
      const size = 22 * plan.k;
      const lines = plan.wrappedLabels[index];
      cx.fillStyle = theme.ink;
      cx.textAlign = "center";
      cx.textBaseline = "middle";
      cx.font = "600 " + size + "px " + FONT;
      lines.forEach((line, row) => cx.fillText(line, cxBox, cyBox + (row - (lines.length - 1) / 2) * 28 * plan.k));
      cx.globalAlpha = 1;
    });
    pairs.forEach((_, edge) => {
      const label = props.edges[edge].label;
      if (label === undefined || edgeAmount(edge) < 0.999) return;
      const mid = plan.screenLabels[edge];
      const size = Math.max(10, 18 * plan.k);
      const textWidth = measureOf(cx, label, size, 500);
      pill(cx, mid.x - textWidth / 2 - 8, mid.y - size * 0.9, textWidth + 16, size * 1.8, theme.surface);
      cx.fillStyle = theme.muted;
      cx.font = "500 " + size + "px " + FONT;
      cx.textAlign = "center";
      cx.textBaseline = "middle";
      cx.fillText(label, mid.x, mid.y);
    });
  });
}

export type OrgChartNode = { name: string; title?: string; color?: string; children?: OrgChartNode[] };
export type OrgChartProps = { root: OrgChartNode; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

type OrgPlaced = { node: OrgChartNode; depth: number; x: number; y: number; color: string };

function orgTree(component: string, node: OrgChartNode, depth: number, cursor: { next: number }, out: OrgPlaced[], parents: [number, number][], theme: GeoTheme): number {
  if (typeof node !== "object" || node === null || typeof node.name !== "string" || node.name.length === 0) {
    fail(component, "every node needs a non-empty name, got " + JSON.stringify(node));
  }
  const index = out.length;
  out.push({ node, depth, x: 0, y: depth, color: colorOrOf(component, "color of " + node.name, node.color, theme.accents[index % theme.accents.length]) });
  const children = node.children ?? [];
  if (!Array.isArray(children)) fail(component, "children of " + node.name + " must be a list");
  if (children.length === 0) {
    out[index].x = cursor.next;
    cursor.next += 1;
    return out[index].x;
  }
  const xs = children.map((child) => {
    const childIndex = out.length;
    const x = orgTree(component, child, depth + 1, cursor, out, parents, theme);
    parents.push([index, childIndex]);
    return x;
  });
  out[index].x = (xs[0] + xs[xs.length - 1]) / 2;
  return out[index].x;
}

export function OrgChart(props: OrgChartProps) {
  const component = "OrgChart";
  const [width, height] = sizeCheck(component, props.width, props.height, 1280, 720);
  const theme = resolveTheme(component, props.theme);
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const nodes: OrgPlaced[] = [];
  const parents: [number, number][] = [];
  orgTree(component, props.root, 0, { next: 0 }, nodes, parents, theme);
  const columns = nodes.reduce((most, entry) => Math.max(most, entry.x), 0) + 1;
  const levels = nodes.reduce((most, entry) => Math.max(most, entry.depth), 0) + 1;
  const cardWidth = Math.min(320, Math.max(220, ...nodes.map((entry) => Math.max(entry.node.name.length * 13, (entry.node.title?.length ?? 0) * 10) + 64)));
  const cardHeight = 84;
  const gapX = 40;
  const gapY = 70;
  const contentWidth = columns * cardWidth + (columns - 1) * gapX;
  const contentHeight = levels * cardHeight + (levels - 1) * gapY;
  const fit = fitting(contentWidth, contentHeight, width, height, 40);
  const boxOf = (entry: OrgPlaced): Box => ({
    x: fit.ox + (entry.x * (cardWidth + gapX)) * fit.k,
    y: fit.oy + (entry.depth * (cardHeight + gapY)) * fit.k,
    width: cardWidth * fit.k,
    height: cardHeight * fit.k,
  });
  const depthOrder = nodes.map((_, index) => index).sort((a, b) => nodes[a].depth - nodes[b].depth || a - b);
  const rankOf = new Map<number, number>();
  depthOrder.forEach((index, at) => rankOf.set(index, at));
  const fittedNames: string[] = [];
  const fittedTitles: string[] = [];
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    parents.forEach(([from, to]) => {
      const reveal = partOf(p, nodes[to].depth - 1, levels);
      if (reveal <= 0) return;
      const a = boxOf(nodes[from]);
      const b = boxOf(nodes[to]);
      const sx = a.x + a.width / 2;
      const sy = a.y + a.height;
      const tx = b.x + b.width / 2;
      const ty = b.y;
      const bend = sy + (ty - sy) / 2;
      const path: Point2[] = [{ x: sx, y: sy }, { x: sx, y: bend }, { x: tx, y: bend }, { x: tx, y: ty }];
      const total = path.slice(1).reduce((sum, point, at) => sum + Math.hypot(point.x - path[at].x, point.y - path[at].y), 0);
      const drawn: Point2[] = [path[0]];
      let remaining = reveal * total;
      for (let k = 1; k < path.length && remaining > 0; k++) {
        const length = Math.hypot(path[k].x - path[k - 1].x, path[k].y - path[k - 1].y);
        const t = Math.min(1, remaining / length);
        drawn.push({ x: path[k - 1].x + (path[k].x - path[k - 1].x) * t, y: path[k - 1].y + (path[k].y - path[k - 1].y) * t });
        remaining -= length;
      }
      cx.strokeStyle = theme.line;
      cx.lineWidth = Math.max(1.5, 2.2 * fit.k);
      cx.lineJoin = "round";
      strokeLine(cx, drawn);
    });
    nodes.forEach((entry, index) => {
      const amount = partOf(p, rankOf.get(index) ?? 0, nodes.length);
      if (amount <= 0) return;
      const box = boxOf(entry);
      cx.globalAlpha = amount;
      const lift = (1 - easeOutCubic(amount)) * 16 * fit.k;
      const shifted: Box = { ...box, y: box.y - lift };
      panel(cx, shifted, 12 * fit.k, theme.surface, theme.line, 1.5 * fit.k);
      cx.fillStyle = entry.color;
      cx.beginPath();
      cx.roundRect(shifted.x, shifted.y, 8 * fit.k, shifted.height, 4 * fit.k);
      cx.fill();
      const nameSize = 22 * fit.k;
      const titleSize = 17 * fit.k;
      const textLeft = shifted.x + 24 * fit.k;
      const textWidth = shifted.width - 36 * fit.k;
      cx.textAlign = "left";
      cx.textBaseline = "middle";
      cx.fillStyle = theme.ink;
      cx.font = "700 " + nameSize + "px " + FONT;
      fittedNames[index] ??= ellipsize(cx, entry.node.name, textWidth, nameSize, 700);
      cx.font = "700 " + nameSize + "px " + FONT;
      cx.fillText(fittedNames[index], textLeft, shifted.y + shifted.height * (entry.node.title === undefined ? 0.5 : 0.36));
      if (entry.node.title !== undefined) {
        cx.fillStyle = theme.muted;
        cx.font = "500 " + titleSize + "px " + FONT;
        fittedTitles[index] ??= ellipsize(cx, entry.node.title, textWidth, titleSize, 500);
        cx.font = "500 " + titleSize + "px " + FONT;
        cx.fillText(fittedTitles[index], textLeft, shifted.y + shifted.height * 0.66);
      }
      cx.globalAlpha = 1;
    });
  });
}

export type MindMapNode = { label: string; color?: string; children?: MindMapNode[] };
export type MindMapProps = { root: MindMapNode; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

type MindPlaced = { label: string; depth: number; parent: number; angle: number; color: string };

function mindTree(component: string, node: MindMapNode, depth: number, parent: number, branch: number, out: MindPlaced[], theme: GeoTheme): void {
  if (typeof node !== "object" || node === null || typeof node.label !== "string" || node.label.length === 0) {
    fail(component, "every node needs a non-empty label, got " + JSON.stringify(node));
  }
  const index = out.length;
  out.push({ label: node.label, depth, parent, angle: 0, color: colorOrOf(component, "color of " + node.label, node.color, theme.accents[branch % theme.accents.length]) });
  (node.children ?? []).forEach((child, at) => mindTree(component, child, depth + 1, index, depth === 0 ? at : branch, out, theme));
}

function leavesOf(out: MindPlaced[], index: number): number {
  const kids = out.filter((entry) => entry.parent === index);
  return kids.length === 0 ? 1 : kids.reduce((sum, child) => sum + leavesOf(out, out.indexOf(child)), 0);
}

const INK_ON_LIGHT = "#0b1220";

function relativeLuminance(hex: string): number {
  const [r, g, b] = rgbOf(hex).map((channel) => {
    const value = channel / 255;
    return value <= 0.03928 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function inkOn(fill: string): string {
  const luminance = relativeLuminance(fill);
  const dark = (luminance + 0.05) / (relativeLuminance(INK_ON_LIGHT) + 0.05);
  const light = 1.05 / (luminance + 0.05);
  return dark >= light ? INK_ON_LIGHT : "#ffffff";
}

export function MindMap(props: MindMapProps) {
  const component = "MindMap";
  const [width, height] = sizeCheck(component, props.width, props.height, 1280, 720);
  const theme = resolveTheme(component, props.theme);
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const nodes: MindPlaced[] = [];
  mindTree(component, props.root, 0, -1, 0, nodes, theme);
  const maxDepth = nodes.reduce((most, entry) => Math.max(most, entry.depth), 0);
  const cx0 = width / 2;
  const cy0 = height / 2;
  const radiusX = width * 0.26;
  const radiusY = height * 0.3;
  const sizeOfNode = (depth: number): number => (depth === 0 ? 30 : Math.max(18, 24 - depth * 2));
  const halfBox = (entry: MindPlaced): Point2 => {
    const size = sizeOfNode(entry.depth);
    return { x: (entry.label.length * size * 0.6 + size * 1.6) / 2, y: size * 1.05 };
  };
  const branches = nodes.map((entry, index) => ({ entry, index })).filter((item) => item.entry.parent === 0);
  const leaves = branches.map((item) => leavesOf(nodes, item.index));
  const mean = leaves.reduce((acc, value) => acc + value, 0) / Math.max(1, leaves.length);
  const weights = leaves.map((value) => Math.max(value, mean));
  const weightSum = weights.reduce((acc, value) => acc + value, 0);
  const minimal = branches.map((item) => {
    const box = halfBox(item.entry);
    return Math.min((2 * Math.PI) / branches.length, (2 * (box.x + 40)) / radiusX);
  });
  const minimalSum = minimal.reduce((acc, value) => acc + value, 0);
  const shares = minimal.map((value, at) =>
    minimalSum <= 2 * Math.PI ? value + ((2 * Math.PI - minimalSum) * weights[at]) / weightSum : (value * 2 * Math.PI) / minimalSum,
  );
  let cursor = -Math.PI / 2;
  branches.forEach((item, at) => {
    nodes[item.index].angle = cursor + shares[at] / 2;
    cursor += shares[at];
  });
  const points: Point2[] = [];
  const horizontal: boolean[] = [];
  const sides: number[] = [];
  points[0] = { x: cx0, y: cy0 };
  nodes.forEach((entry, index) => {
    if (entry.depth !== 1) return;
    points[index] = { x: cx0 + Math.cos(entry.angle) * radiusX, y: cy0 + Math.sin(entry.angle) * radiusY };
    horizontal[index] = Math.abs(Math.cos(entry.angle)) >= Math.abs(Math.sin(entry.angle));
    sides[index] = (horizontal[index] ? Math.cos(entry.angle) : Math.sin(entry.angle)) < 0 ? -1 : 1;
  });
  nodes.forEach((entry, parent) => {
    if (entry.depth === 0) return;
    const kids = nodes.map((_, index) => index).filter((index) => nodes[index].parent === parent);
    if (kids.length === 0) return;
    const outer = halfBox(entry);
    const across = horizontal[parent];
    const along = kids.reduce((sum, index) => sum + (across ? halfBox(nodes[index]).y * 2 : halfBox(nodes[index]).x * 2), 0) + 18 * (kids.length - 1);
    const anchor = points[parent];
    let at = (across ? anchor.y : anchor.x) - along / 2;
    for (const index of kids) {
      const box = halfBox(nodes[index]);
      const span = across ? box.y * 2 : box.x * 2;
      at += span / 2;
      horizontal[index] = across;
      sides[index] = sides[parent];
      points[index] = across
        ? { x: anchor.x + sides[parent] * (outer.x + box.x + 40), y: at }
        : { x: at, y: anchor.y + sides[parent] * (outer.y + box.y + 30) };
      at += span / 2 + 18;
    }
  });
  const reach = nodes.map((entry): Reach => {
    const box = halfBox(entry);
    return { left: box.x, right: box.x, top: box.y, bottom: box.y };
  });
  separateBoxes(points, reach, 0, 14, null);
  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;
  nodes.forEach((_, index) => {
    minX = Math.min(minX, points[index].x - reach[index].left);
    maxX = Math.max(maxX, points[index].x + reach[index].right);
    minY = Math.min(minY, points[index].y - reach[index].top);
    maxY = Math.max(maxY, points[index].y + reach[index].bottom);
  });
  const fitted = Math.min(1, (width - 80) / (maxX - minX), (height - 80) / (maxY - minY));
  const placed = points.map((point) => ({
    x: cx0 + (point.x - (minX + maxX) / 2) * fitted,
    y: cy0 + (point.y - (minY + maxY) / 2) * fitted,
  }));
  const order = nodes.map((_, index) => index).sort((a, b) => nodes[a].depth - nodes[b].depth || a - b);
  const rankOf = new Map<number, number>();
  order.forEach((index, at) => rankOf.set(index, at));
  const labelWidths: number[] = [];
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    nodes.forEach((entry, index) => {
      if (index === 0) return;
      const reveal = partOf(p, entry.depth - 1, maxDepth);
      if (reveal <= 0) return;
      const from = placed[entry.parent];
      const to = placed[index];
      const across = horizontal[index];
      const first = across ? { x: (from.x + to.x) / 2, y: from.y } : { x: from.x, y: (from.y + to.y) / 2 };
      const second = across ? { x: (from.x + to.x) / 2, y: to.y } : { x: to.x, y: (from.y + to.y) / 2 };
      const curve = cubic(from, first, second, to, 24);
      cx.strokeStyle = entry.color;
      cx.globalAlpha = 0.8;
      cx.lineWidth = Math.max(2, 4 - entry.depth * 0.6);
      cx.lineCap = "round";
      strokeLine(cx, truncated(curve, reveal));
      cx.globalAlpha = 1;
    });
    nodes.forEach((entry, index) => {
      const amount = partOf(p, rankOf.get(index) ?? 0, nodes.length);
      if (amount <= 0) return;
      const at = placed[index];
      const size = sizeOfNode(entry.depth) * fitted;
      const textWidth = (labelWidths[index] ??= measureOf(cx, entry.label, size));
      cx.font = "600 " + size + "px " + FONT;
      const boxWidth = textWidth + size * 1.6;
      const boxHeight = size * 2.1;
      const box = { x: at.x - boxWidth / 2, y: at.y - boxHeight / 2, width: boxWidth, height: boxHeight };
      cx.globalAlpha = amount;
      if (entry.depth === 0) {
        panel(cx, box, boxHeight / 2, entry.color, entry.color, 0);
        cx.fillStyle = inkOn(entry.color);
      } else {
        panel(cx, box, boxHeight / 2, theme.surface, entry.color, 2);
        cx.fillStyle = theme.ink;
      }
      cx.textAlign = "center";
      cx.textBaseline = "middle";
      cx.fillText(entry.label, at.x, at.y);
      cx.globalAlpha = 1;
    });
  });
}

export type SankeyNode = { id: string; label: string; column?: number; color?: string };
export type SankeyLink = { from: string; to: string; value: number };
export type SankeyProps = { nodes: SankeyNode[]; links: SankeyLink[]; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

export function Sankey(props: SankeyProps) {
  const component = "Sankey";
  const [width, height] = sizeCheck(component, props.width, props.height, 1280, 720);
  const theme = resolveTheme(component, props.theme);
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  if (!Array.isArray(props.nodes) || props.nodes.length === 0) fail(component, "needs at least one node");
  const ids = idMap(component, props.nodes.map((node) => node.id));
  const links = props.links.map((link) => {
    const value = finiteOf(component, "link value", link.value);
    if (value <= 0) fail(component, "link values must be above 0, got " + value);
    return { from: indexOfId(component, ids, link.from), to: indexOfId(component, ids, link.to), value };
  });
  const ranked = ranksOf(props.nodes.length, links.map((link): [number, number] => [link.from, link.to]));
  if (ranked.back.some((back) => back)) fail(component, "links must not form a cycle");
  const rank = ranked.rank;
  const colors = props.nodes.map((node, index) => colorOrOf(component, "nodes[" + index + "].color", node.color, theme.accents[index % theme.accents.length]));
  const column = props.nodes.map((node, index) => {
    if (node.column === undefined) return rank[index];
    if (!Number.isInteger(node.column) || node.column < 0) fail(component, "column of " + node.id + " must be a whole number from 0");
    return node.column;
  });
  const columns = column.reduce((most, value) => Math.max(most, value), 0) + 1;
  const inflow = props.nodes.map(() => 0);
  const outflow = props.nodes.map(() => 0);
  for (const link of links) {
    outflow[link.from] += link.value;
    inflow[link.to] += link.value;
  }
  const weight = props.nodes.map((_, index) => Math.max(inflow[index], outflow[index]));
  const members: number[][] = Array.from({ length: columns }, () => []);
  props.nodes.forEach((_, index) => members[column[index]].push(index));
  const nodeWidth = 18;
  const gap = 26;
  const labelRoom = 190;
  const plotWidth = width - 2 * labelRoom;
  const colStep = columns > 1 ? (plotWidth - nodeWidth) / (columns - 1) : 0;
  const top = 40;
  const usable = height - 2 * top;
  const tallest = Math.max(...members.map((list) => list.reduce((sum, index) => sum + weight[index], 0) + gap * Math.max(0, list.length - 1)));
  const unit = Math.max(1e-9, (usable - 0) / Math.max(1, tallest));
  const scaleValue = (value: number) => value * unit;
  const boxes = props.nodes.map((_, index) => {
    const list = members[column[index]];
    const total = list.reduce((sum, item) => sum + scaleValue(weight[item]), 0) + gap * Math.max(0, list.length - 1);
    const at = list.indexOf(index);
    const before = list.slice(0, at).reduce((sum, item) => sum + scaleValue(weight[item]) + gap, 0);
    const offset = (usable - total) / 2 + before;
    return { x: labelRoom + column[index] * colStep, y: top + offset, height: scaleValue(weight[index]) };
  });
  const sourceSlot = props.nodes.map(() => 0);
  const targetSlot = props.nodes.map(() => 0);
  const linkBands = links.map((link) => {
    const sourceBox = boxes[link.from];
    const targetBox = boxes[link.to];
    const thickness = scaleValue(link.value);
    const sy = sourceBox.y + sourceSlot[link.from] + thickness / 2;
    const ty = targetBox.y + targetSlot[link.to] + thickness / 2;
    sourceSlot[link.from] += thickness;
    targetSlot[link.to] += thickness;
    return { link, sy, ty, thickness, sx: sourceBox.x + nodeWidth, tx: targetBox.x };
  });
  const ribbons = linkBands.map((band) => {
    const mid = (band.sx + band.tx) / 2;
    return {
      top0: cubic({ x: band.sx, y: band.sy - band.thickness / 2 }, { x: mid, y: band.sy - band.thickness / 2 }, { x: mid, y: band.ty - band.thickness / 2 }, { x: band.tx, y: band.ty - band.thickness / 2 }, 32),
      bottom0: cubic({ x: band.tx, y: band.ty + band.thickness / 2 }, { x: mid, y: band.ty + band.thickness / 2 }, { x: mid, y: band.sy + band.thickness / 2 }, { x: band.sx, y: band.sy + band.thickness / 2 }, 32),
    };
  });
  const labelWidths: number[] = [];
  const fittedLabels: string[] = [];
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    linkBands.forEach((band, index) => {
      const reveal = partOf(p, index, linkBands.length);
      if (reveal <= 0) return;
      const color = colors[band.link.from];
      const edge = band.sx + (band.tx - band.sx) * reveal;
      cx.save();
      cx.beginPath();
      cx.rect(0, 0, edge, height);
      cx.clip();
      const { top0, bottom0 } = ribbons[index];
      cx.beginPath();
      top0.forEach((point, at) => (at === 0 ? cx.moveTo(point.x, point.y) : cx.lineTo(point.x, point.y)));
      bottom0.forEach((point) => cx.lineTo(point.x, point.y));
      cx.closePath();
      cx.globalAlpha = 0.42;
      cx.fillStyle = color;
      cx.fill();
      cx.restore();
    });
    props.nodes.forEach((node, index) => {
      const box = boxes[index];
      const amount = partOf(p, index, props.nodes.length);
      if (amount <= 0) return;
      const color = colors[index];
      const height0 = box.height * easeOutCubic(amount);
      cx.globalAlpha = 1;
      cx.fillStyle = color;
      cx.beginPath();
      cx.roundRect(box.x, box.y + (box.height - height0) / 2, nodeWidth, Math.max(1, height0), 3);
      cx.fill();
      cx.globalAlpha = amount;
      cx.font = "600 22px " + FONT;
      const text = node.label;
      const textWidth = (labelWidths[index] ??= measureOf(cx, text, 22));
      cx.font = "600 22px " + FONT;
      const y = box.y + box.height / 2;
      cx.textBaseline = "middle";
      if (column[index] === 0) {
        cx.textAlign = "right";
        cx.fillStyle = theme.ink;
        fittedLabels[index] ??= ellipsize(cx, text, labelRoom - 16, 22);
        cx.font = "600 22px " + FONT;
        cx.fillText(fittedLabels[index], box.x - 12, y);
      } else if (column[index] === columns - 1) {
        cx.textAlign = "left";
        cx.fillStyle = theme.ink;
        fittedLabels[index] ??= ellipsize(cx, text, labelRoom - 16, 22);
        cx.font = "600 22px " + FONT;
        cx.fillText(fittedLabels[index], box.x + nodeWidth + 12, y);
      } else {
        pill(cx, box.x + nodeWidth + 8, y - 17, textWidth + 20, 34, withAlpha(theme.surface, 0.9));
        cx.textAlign = "left";
        cx.fillStyle = theme.ink;
        cx.fillText(text, box.x + nodeWidth + 18, y);
      }
      cx.globalAlpha = 1;
    });
  });
}
export type NetworkNode = { id: string; label?: string; group?: number; color?: string };
export type NetworkEdge = { from: string; to: string; weight?: number };
export type NetworkGraphProps = { nodes: NetworkNode[]; edges: NetworkEdge[]; seed?: number; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

const LABEL_CHAR_WIDTH = 11;
const LABEL_BELOW = 32;

type Reach = { left: number; right: number; top: number; bottom: number };

function componentsOf(count: number, pairs: readonly [number, number][]): number[][] {
  const parent = Array.from({ length: count }, (_, index) => index);
  const rootOf = (index: number): number => {
    let at = index;
    while (parent[at] !== at) at = parent[at];
    return at;
  };
  for (const [a, b] of pairs) parent[rootOf(a)] = rootOf(b);
  const groups = new Map<number, number[]>();
  for (let index = 0; index < count; index++) {
    const key = rootOf(index);
    const group = groups.get(key);
    if (group === undefined) groups.set(key, [index]);
    else group.push(index);
  }
  return [...groups.values()];
}

function clusterLayout(count: number, pairs: readonly [number, number][], random: () => number): Point2[] {
  const spacing = 150;
  const span = spacing * Math.sqrt(count);
  const pos: Point2[] = Array.from({ length: count }, () => ({ x: (random() - 0.5) * span, y: (random() - 0.5) * span }));
  let temperature = span / 4;
  for (let round = 0; round < 300; round++) {
    const shift: Point2[] = pos.map(() => ({ x: 0, y: 0 }));
    for (let a = 0; a < count; a++) {
      for (let b = a + 1; b < count; b++) {
        let dx = pos[a].x - pos[b].x;
        let dy = pos[a].y - pos[b].y;
        if (dx === 0 && dy === 0) {
          dx = random() - 0.5;
          dy = random() - 0.5;
        }
        const d = Math.max(1, Math.hypot(dx, dy));
        const force = (spacing * spacing) / d;
        shift[a].x += (dx / d) * force;
        shift[a].y += (dy / d) * force;
        shift[b].x -= (dx / d) * force;
        shift[b].y -= (dy / d) * force;
      }
    }
    for (const [a, b] of pairs) {
      const dx = pos[a].x - pos[b].x;
      const dy = pos[a].y - pos[b].y;
      const d = Math.max(1, Math.hypot(dx, dy));
      const force = (d * d) / spacing;
      shift[a].x -= (dx / d) * force;
      shift[a].y -= (dy / d) * force;
      shift[b].x += (dx / d) * force;
      shift[b].y += (dy / d) * force;
    }
    pos.forEach((point, index) => {
      const length = Math.max(1e-9, Math.hypot(shift[index].x, shift[index].y));
      const step = Math.min(length, temperature);
      point.x += (shift[index].x / length) * step;
      point.y += (shift[index].y / length) * step;
    });
    temperature *= 0.97;
  }
  return pos;
}

function separateBoxes(points: Point2[], reach: readonly Reach[], pinned: number, gap: number, bounds: Box | null): void {
  for (let round = 0; round < 300; round++) {
    let overlapping = false;
    for (let a = 0; a < points.length; a++) {
      for (let b = a + 1; b < points.length; b++) {
        const pa = points[a];
        const pb = points[b];
        const ra = reach[a];
        const rb = reach[b];
        const overlapX = Math.min(pa.x + ra.right, pb.x + rb.right) - Math.max(pa.x - ra.left, pb.x - rb.left) + gap;
        const overlapY = Math.min(pa.y + ra.bottom, pb.y + rb.bottom) - Math.max(pa.y - ra.top, pb.y - rb.top) + gap;
        if (overlapX <= 0 || overlapY <= 0) continue;
        overlapping = true;
        const horizontal = overlapX <= overlapY;
        const amount = horizontal ? overlapX : overlapY;
        const direction = horizontal ? (pb.x >= pa.x ? 1 : -1) : pb.y >= pa.y ? 1 : -1;
        const shareA = a === pinned ? 0 : b === pinned ? 1 : 0.5;
        if (horizontal) {
          pa.x -= direction * amount * shareA;
          pb.x += direction * amount * (1 - shareA);
        } else {
          pa.y -= direction * amount * shareA;
          pb.y += direction * amount * (1 - shareA);
        }
      }
    }
    if (bounds !== null) {
      points.forEach((point, index) => {
        const r = reach[index];
        const minX = bounds.x + r.left;
        const maxX = Math.max(minX, bounds.x + bounds.width - r.right);
        const minY = bounds.y + r.top;
        const maxY = Math.max(minY, bounds.y + bounds.height - r.bottom);
        point.x = Math.min(Math.max(point.x, minX), maxX);
        point.y = Math.min(Math.max(point.y, minY), maxY);
      });
    }
    if (!overlapping) break;
  }
}

function networkLayout(count: number, pairs: readonly [number, number][], seed: number, width: number, height: number, reach: readonly Reach[]): Point2[] {
  const random = mulberry32(seed);
  const clusters = componentsOf(count, pairs);
  const slotOf = new Array<number>(count).fill(0);
  const clusterOf = new Array<number>(count).fill(0);
  clusters.forEach((members, cluster) =>
    members.forEach((node, slot) => {
      slotOf[node] = slot;
      clusterOf[node] = cluster;
    }),
  );
  const clusterPairs: [number, number][][] = clusters.map(() => []);
  for (const [a, b] of pairs) clusterPairs[clusterOf[a]].push([slotOf[a], slotOf[b]]);
  const shapes = clusters.map((members, cluster) => {
    const local = clusterLayout(members.length, clusterPairs[cluster], random);
    let left = Infinity;
    let right = -Infinity;
    let top = Infinity;
    let bottom = -Infinity;
    members.forEach((node, slot) => {
      left = Math.min(left, local[slot].x - reach[node].left);
      right = Math.max(right, local[slot].x + reach[node].right);
      top = Math.min(top, local[slot].y - reach[node].top);
      bottom = Math.max(bottom, local[slot].y + reach[node].bottom);
    });
    return { members, local, left, top, width: right - left, height: bottom - top };
  });
  const gap = 60;
  const rowWidth = Math.max(width - 160, ...shapes.map((shape) => shape.width));
  const origins: Point2[] = [];
  let cursor = 0;
  let row = 0;
  let rowHeight = 0;
  for (const shape of shapes) {
    if (cursor > 0 && cursor + shape.width > rowWidth) {
      row += rowHeight + gap;
      cursor = 0;
      rowHeight = 0;
    }
    origins.push({ x: cursor - shape.left, y: row - shape.top });
    cursor += shape.width + gap;
    rowHeight = Math.max(rowHeight, shape.height);
  }
  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;
  shapes.forEach((shape, index) => {
    minX = Math.min(minX, origins[index].x + shape.left);
    maxX = Math.max(maxX, origins[index].x + shape.left + shape.width);
    minY = Math.min(minY, origins[index].y + shape.top);
    maxY = Math.max(maxY, origins[index].y + shape.top + shape.height);
  });
  const scale = Math.min(2, Math.max(40, width - 160) / Math.max(1, maxX - minX), Math.max(40, height - 160) / Math.max(1, maxY - minY));
  const placed: Point2[] = Array.from({ length: count }, () => ({ x: 0, y: 0 }));
  shapes.forEach((shape, index) =>
    shape.members.forEach((node, slot) => {
      placed[node] = {
        x: width / 2 + (origins[index].x + shape.local[slot].x - (minX + maxX) / 2) * scale,
        y: height / 2 + (origins[index].y + shape.local[slot].y - (minY + maxY) / 2) * scale,
      };
    }),
  );
  separateBoxes(placed, reach, -1, 12, { x: 0, y: 0, width, height });
  return placed;
}

export function NetworkGraph(props: NetworkGraphProps) {
  const component = "NetworkGraph";
  const [width, height] = sizeCheck(component, props.width, props.height, 1280, 720);
  const theme = resolveTheme(component, props.theme);
  const seed = finiteOf(component, "seed", props.seed ?? 1);
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  if (!Array.isArray(props.nodes) || props.nodes.length === 0) fail(component, "needs at least one node");
  const ids = idMap(component, props.nodes.map((node) => node.id));
  const pairs = props.edges.map((edge): [number, number] => {
    const a = indexOfId(component, ids, edge.from);
    const b = indexOfId(component, ids, edge.to);
    if (a === b) fail(component, 'edge from "' + edge.from + '" to itself has no line to draw');
    return [a, b];
  });
  const weights = props.edges.map((edge, index) => nonNegativeOf(component, "edges[" + index + "].weight", edge.weight ?? 1));
  const degree = props.nodes.map(() => 0);
  for (const [a, b] of pairs) {
    degree[a] += 1;
    degree[b] += 1;
  }
  const radii = degree.map((count) => 7 + 2.4 * Math.sqrt(count));
  const reach = props.nodes.map((node, index): Reach => {
    const half = Math.max(radii[index], ((node.label ?? "").length * LABEL_CHAR_WIDTH) / 2);
    return { left: half, right: half, top: radii[index], bottom: radii[index] + (node.label === undefined ? 0 : LABEL_BELOW) };
  });
  const at = networkLayout(props.nodes.length, pairs, seed, width, height, reach);
  const order = props.nodes.map((_, index) => index).sort((a, b) => degree[b] - degree[a] || a - b);
  const rankOf = new Map<number, number>();
  order.forEach((index, rank) => rankOf.set(index, rank));
  const colors = props.nodes.map((node, index) => colorOrOf(component, "nodes[" + index + "].color", node.color, theme.accents[(node.group ?? index) % theme.accents.length]));
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    pairs.forEach(([a, b], edge) => {
      const reveal = partOf(clamp01((p - 0.45) / 0.55), edge, pairs.length);
      if (reveal <= 0) return;
      cx.strokeStyle = theme.muted;
      cx.globalAlpha = 0.55 * reveal;
      cx.lineWidth = Math.min(4, 1 + weights[edge] * 0.6);
      cx.beginPath();
      cx.moveTo(at[a].x, at[a].y);
      cx.lineTo(at[a].x + (at[b].x - at[a].x) * reveal, at[a].y + (at[b].y - at[a].y) * reveal);
      cx.stroke();
      cx.globalAlpha = 1;
    });
    props.nodes.forEach((node, index) => {
      const amount = partOf(p, rankOf.get(index) ?? 0, props.nodes.length);
      if (amount <= 0) return;
      const radius = radii[index] * (0.4 + 0.6 * easeOutCubic(amount));
      cx.globalAlpha = amount;
      cx.fillStyle = colors[index];
      cx.beginPath();
      cx.arc(at[index].x, at[index].y, radius, 0, Math.PI * 2);
      cx.fill();
      cx.strokeStyle = theme.surface;
      cx.lineWidth = 2;
      cx.stroke();
      if (node.label !== undefined) {
        cx.fillStyle = theme.ink;
        cx.font = "600 20px " + FONT;
        cx.textAlign = "center";
        cx.textBaseline = "top";
        cx.fillText(node.label, at[index].x, at[index].y + radius + 8);
      }
      cx.globalAlpha = 1;
    });
  });
}

export type GanttTask = { label: string; start: number; end: number; color?: string; complete?: number };
export type GanttProps = { tasks: GanttTask[]; domain?: [number, number]; now?: number; unit?: string; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

function niceStep(span: number, targets: number): number {
  const raw = span / targets;
  const power = Math.pow(10, Math.floor(Math.log10(raw)));
  const steps = [1, 2, 2.5, 5, 10];
  const found = steps.find((step) => step * power >= raw) ?? 10;
  return found * power;
}

export function Gantt(props: GanttProps) {
  const component = "Gantt";
  const [width, height] = sizeCheck(component, props.width, props.height, 1280, 720);
  const theme = resolveTheme(component, props.theme);
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  if (!Array.isArray(props.tasks) || props.tasks.length === 0) fail(component, "needs at least one task");
  const tasks = props.tasks.map((task, index) => {
    const start = finiteOf(component, "task " + index + " start", task.start);
    const end = finiteOf(component, "task " + index + " end", task.end);
    if (end <= start) fail(component, 'task "' + task.label + '" must end after it starts, got ' + start + " to " + end);
    const complete = task.complete === undefined ? undefined : fractionOf(component, "task " + index + " complete", task.complete);
    const color = colorOrOf(component, "task " + index + " color", task.color, theme.accents[index % theme.accents.length]);
    return { ...task, start, end, color, complete };
  });
  const low = props.domain?.[0] ?? Math.min(...tasks.map((task) => task.start));
  const high = props.domain?.[1] ?? Math.max(...tasks.map((task) => task.end));
  if (!(high > low)) fail(component, "domain must run from a lower to a higher value, got " + low + " to " + high);
  const unit = props.unit === undefined ? "" : " " + props.unit;
  const step = niceStep(high - low, 7);
  const ticks: number[] = [];
  for (let value = Math.ceil(low / step) * step; value <= high + 1e-9; value += step) ticks.push(value);
  let cachedGantt: { labelWidth: number; labels: string[] } | null = null;
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    if (cachedGantt === null) {
      const labelWidth = Math.min(380, tasks.reduce((most, task) => Math.max(most, measureOf(cx, task.label, 22)), 0) + 40);
      cachedGantt = {
        labelWidth,
        labels: tasks.map((task) => ellipsize(cx, task.label, labelWidth - 30, 22)),
      };
    }
    const labelWidth = cachedGantt.labelWidth;
    const left = 40 + labelWidth;
    const right = width - 60;
    const top = 92;
    const rowHeight = Math.min(70, (height - top - 40) / tasks.length);
    const xOf = (value: number): number => left + ((value - low) / (high - low)) * (right - left);
    cx.font = "500 18px " + FONT;
    cx.textAlign = "center";
    cx.textBaseline = "bottom";
    cx.fillStyle = theme.muted;
    for (const tick of ticks) {
      cx.globalAlpha = 0.22;
      cx.strokeStyle = theme.line;
      cx.lineWidth = 1;
      cx.beginPath();
      cx.moveTo(xOf(tick), top - 10);
      cx.lineTo(xOf(tick), top + rowHeight * tasks.length);
      cx.stroke();
      cx.globalAlpha = 1;
      cx.fillText(String(Math.round(tick * 1000) / 1000) + unit, xOf(tick), top - 16);
    }
    tasks.forEach((task, index) => {
      const amount = partOf(p, index, tasks.length);
      const rowTop = top + index * rowHeight;
      const color = task.color;
      cx.globalAlpha = amount;
      cx.fillStyle = theme.ink;
      cx.font = "600 22px " + FONT;
      cx.textAlign = "right";
      cx.textBaseline = "middle";
      cx.fillText(cachedGantt!.labels[index], left - 18, rowTop + rowHeight / 2);
      const barTop = rowTop + rowHeight * 0.26;
      const barHeight = rowHeight * 0.48;
      const x0 = xOf(task.start);
      const full = (xOf(task.end) - x0) * easeOutCubic(amount);
      cx.fillStyle = task.complete === undefined ? color : withAlpha(color, 0.3);
      cx.beginPath();
      cx.roundRect(x0, barTop, Math.max(barHeight, full), barHeight, barHeight / 2);
      cx.fill();
      if (task.complete !== undefined && task.complete > 0) {
        cx.fillStyle = color;
        cx.beginPath();
        cx.roundRect(x0, barTop, Math.max(barHeight, full * task.complete), barHeight, barHeight / 2);
        cx.fill();
      }
      cx.globalAlpha = 1;
    });
    if (props.now !== undefined && props.now >= low && props.now <= high) {
      const x = xOf(props.now);
      cx.strokeStyle = theme.ink;
      cx.lineWidth = 2;
      cx.setLineDash([6, 6]);
      cx.beginPath();
      cx.moveTo(x, top - 6);
      cx.lineTo(x, top + rowHeight * tasks.length + 6);
      cx.stroke();
      cx.setLineDash([]);
      cx.fillStyle = theme.ink;
      cx.textBaseline = "top";
      cx.fillText("Now", x, top + rowHeight * tasks.length + 12);
    }
  });
}

export type VennSet = { label: string; items?: string[]; color?: string };
export type VennDiagramProps = { sets: VennSet[]; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

export function VennDiagram(props: VennDiagramProps) {
  const component = "VennDiagram";
  const [width, height] = sizeCheck(component, props.width, props.height, 960, 640);
  const theme = resolveTheme(component, props.theme);
  if (!Array.isArray(props.sets) || props.sets.length < 2 || props.sets.length > 3) fail(component, "takes two or three sets");
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const count = props.sets.length;
  const radius = count === 2 ? Math.min(height * 0.3, width * 0.2) : Math.min(height * 0.27, width * 0.19);
  const centers: Point2[] = props.sets.map((_, index) => {
    if (count === 2) return { x: width / 2 + (index === 0 ? -1 : 1) * radius * 0.6, y: height / 2 };
    const angle = (-90 + index * 120) * DEG;
    return { x: width / 2 + Math.cos(angle) * radius * 0.62, y: height / 2 + Math.sin(angle) * radius * 0.62 + radius * 0.1 };
  });
  const centroid: Point2 = {
    x: centers.reduce((sum, point) => sum + point.x, 0) / count,
    y: centers.reduce((sum, point) => sum + point.y, 0) / count,
  };
  const membership = new Map<string, number>();
  props.sets.forEach((set, index) => {
    for (const item of set.items ?? []) membership.set(item, (membership.get(item) ?? 0) | (1 << index));
  });
  const regions = new Map<number, string[]>();
  for (const [item, mask] of membership) regions.set(mask, [...(regions.get(mask) ?? []), item]);
  const maskAt = (point: Point2): number =>
    centers.reduce((mask, center, index) => (Math.hypot(point.x - center.x, point.y - center.y) <= radius ? mask | (1 << index) : mask), 0);
  const clearanceAt = (point: Point2): number =>
    Math.min(...centers.map((center) => Math.abs(Math.hypot(point.x - center.x, point.y - center.y) - radius)));
  const left = Math.min(...centers.map((center) => center.x)) - radius;
  const right = Math.max(...centers.map((center) => center.x)) + radius;
  const top = Math.min(...centers.map((center) => center.y)) - radius;
  const bottom = Math.max(...centers.map((center) => center.y)) + radius;
  const grid = 60;
  const samples: { point: Point2; mask: number; clearance: number }[] = [];
  for (let gx = 0; gx <= grid; gx++) {
    for (let gy = 0; gy <= grid; gy++) {
      const point = { x: left + ((right - left) * gx) / grid, y: top + ((bottom - top) * gy) / grid };
      samples.push({ point, mask: maskAt(point), clearance: clearanceAt(point) });
    }
  }
  const anchorOf = (mask: number): Point2 => {
    let best: Point2 = centroid;
    let bestClearance = -Infinity;
    for (const sample of samples) {
      if (sample.mask === mask && sample.clearance > bestClearance) {
        best = sample.point;
        bestClearance = sample.clearance;
      }
    }
    return best;
  };
  const colors = props.sets.map((set, index) => colorOrOf(component, "sets[" + index + "].color", set.color, theme.accents[index % theme.accents.length]));
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    props.sets.forEach((set, index) => {
      const amount = partOf(p, index, count);
      if (amount <= 0) return;
      const r = radius * easeOutCubic(amount);
      cx.globalAlpha = 1;
      cx.fillStyle = withAlpha(colors[index], 0.2);
      cx.beginPath();
      cx.arc(centers[index].x, centers[index].y, r, 0, Math.PI * 2);
      cx.fill();
      cx.strokeStyle = colors[index];
      cx.lineWidth = 2.5;
      cx.stroke();
      const dx = centers[index].x - centroid.x;
      const dy = centers[index].y - centroid.y;
      const length = Math.max(1, Math.hypot(dx, dy));
      const label = set.label;
      cx.fillStyle = colors[index];
      cx.globalAlpha = amount;
      const anchorX = centers[index].x + (dx / length) * (radius + 30);
      const anchorY = centers[index].y + (dy / length) * (radius + 30);
      const align = dx < -1 ? "right" : dx > 1 ? "left" : "center";
      const room = align === "right" ? anchorX - 24 : align === "left" ? width - 24 - anchorX : 2 * Math.min(anchorX - 24, width - 24 - anchorX);
      const fitted = fitLabel(cx, label, Math.max(40, room), 26, 16);
      const lineHeight = fitted.size * 1.2;
      const blockHeight = fitted.lines.length * lineHeight;
      const midY = Math.min(height - 4 - blockHeight / 2, Math.max(4 + blockHeight / 2, anchorY));
      cx.font = "700 " + fitted.size + "px " + FONT;
      cx.textAlign = align;
      cx.textBaseline = "middle";
      fitted.lines.forEach((line, row) => cx.fillText(line, anchorX, midY + (row - (fitted.lines.length - 1) / 2) * lineHeight));
      cx.globalAlpha = 1;
    });
    const textAmount = clamp01((p - 0.5) / 0.5);
    if (textAmount <= 0) return;
    cx.globalAlpha = textAmount;
    cx.fillStyle = theme.ink;
    cx.font = "500 20px " + FONT;
    cx.textAlign = "center";
    cx.textBaseline = "middle";
    for (const [mask, items] of regions) {
      const anchor = anchorOf(mask);
      const shown = items.length > 6 ? [...items.slice(0, 5), "+" + (items.length - 5) + " more"] : items;
      shown.forEach((item, row) => cx.fillText(ellipsize(cx, item, radius * 1.4, 20, 500), anchor.x, anchor.y + (row - (shown.length - 1) / 2) * 28));
    }
    cx.globalAlpha = 1;
  });
}

export type PyramidLevel = { label: string; description?: string; color?: string };
export type PyramidProps = { levels: PyramidLevel[]; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

export function Pyramid(props: PyramidProps) {
  const component = "Pyramid";
  const [width, height] = sizeCheck(component, props.width, props.height, 960, 640);
  const theme = resolveTheme(component, props.theme);
  if (!Array.isArray(props.levels) || props.levels.length === 0) fail(component, "needs at least one level");
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const count = props.levels.length;
  const top = 56;
  const bottom = height - 56;
  const span = bottom - top;
  const halfBase = Math.min(width * 0.22, span * 0.5);
  const centerX = width * 0.36;
  const halfWidthAt = (y: number): number => (halfBase * (y - top)) / span;
  const gap = 6;
  const labelX = centerX + halfBase + 70;
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    props.levels.forEach((level, index) => {
      const amount = partOf(p, index, count);
      if (amount <= 0) return;
      const y0 = top + (span * index) / count + gap / 2;
      const y1 = top + (span * (index + 1)) / count - gap / 2;
      const drop = (1 - easeOutCubic(amount)) * 40;
      const color = colorOrOf(component, "levels[" + index + "].color", level.color, theme.accents[index % theme.accents.length]);
      cx.globalAlpha = amount;
      cx.fillStyle = color;
      cx.beginPath();
      cx.moveTo(centerX - halfWidthAt(y0), y0 + drop);
      cx.lineTo(centerX + halfWidthAt(y0), y0 + drop);
      cx.lineTo(centerX + halfWidthAt(y1), y1 + drop);
      cx.lineTo(centerX - halfWidthAt(y1), y1 + drop);
      cx.closePath();
      cx.fill();
      const middle = (y0 + y1) / 2 + drop;
      const edgeX = centerX + halfWidthAt((y0 + y1) / 2) + 12;
      cx.strokeStyle = theme.line;
      cx.lineWidth = 1.5;
      cx.beginPath();
      cx.moveTo(edgeX, middle);
      cx.lineTo(labelX - 14, middle);
      cx.stroke();
      cx.fillStyle = theme.ink;
      cx.font = "700 26px " + FONT;
      cx.textAlign = "left";
      cx.textBaseline = level.description === undefined ? "middle" : "bottom";
      cx.fillText(level.label, labelX, level.description === undefined ? middle : middle + 2);
      if (level.description !== undefined) {
        cx.fillStyle = theme.muted;
        cx.font = "500 19px " + FONT;
        cx.textBaseline = "top";
        cx.fillText(ellipsize(cx, level.description, width - labelX - 20, 19, 500), labelX, middle + 4);
      }
      cx.globalAlpha = 1;
    });
  });
}

export type CycleDiagramProps = { steps: string[]; center?: string; active?: number | (() => number); width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

export function CycleDiagram(props: CycleDiagramProps) {
  const component = "CycleDiagram";
  const [width, height] = sizeCheck(component, props.width, props.height, 960, 720);
  const theme = resolveTheme(component, props.theme);
  if (!Array.isArray(props.steps) || props.steps.length < 2) fail(component, "needs at least two steps");
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const count = props.steps.length;
  const radius = Math.min(height * 0.33, width * 0.3);
  const cx0 = width / 2;
  const cy0 = height / 2;
  const angleOf = (index: number): number => -Math.PI / 2 + (index * Math.PI * 2) / count;
  const at = (index: number): Point2 => ({ x: cx0 + Math.cos(angleOf(index)) * radius, y: cy0 + Math.sin(angleOf(index)) * radius });
  const activeOf = (): number => {
    const value = typeof props.active === "function" ? props.active() : props.active;
    if (value === undefined) return -1;
    return Math.round(finiteOf(component, "active", value)) % count;
  };
  let cachedCycle: { boxes: Box[]; routes: Point2[][] } | null = null;
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    const active = activeOf();
    if (cachedCycle === null) {
      const boxes = props.steps.map((step, index): Box => {
        cx.font = "600 22px " + FONT;
        const boxWidth = measureOf(cx, step, 22) + 44;
        const point = at(index);
        return { x: point.x - boxWidth / 2, y: point.y - 28, width: boxWidth, height: 56 };
      });
      const routes = props.steps.map((_, index) => {
        const arc: Point2[] = [];
        for (let k = 0; k <= 64; k++) {
          const angle = angleOf(index) + ((Math.PI * 2) / count) * (k / 64);
          arc.push({ x: cx0 + Math.cos(angle) * radius, y: cy0 + Math.sin(angle) * radius });
        }
        return trimRoute(arc, boxes[index], boxes[(index + 1) % count]);
      });
      cachedCycle = { boxes, routes };
    }
    const { boxes, routes } = cachedCycle;
    for (let index = 0; index < count; index++) {
      const reveal = partOf(p, index, count);
      if (reveal <= 0) continue;
      const route = routes[index];
      if (route.length < 2) continue;
      cx.strokeStyle = theme.line;
      cx.lineWidth = 3;
      cx.lineCap = "round";
      strokeLine(cx, truncated(route, reveal));
      if (reveal >= 0.999) arrowhead(cx, route[route.length - 1], route[route.length - 2], 16, theme.line);
    }
    props.steps.forEach((step, index) => {
      const amount = partOf(p, index, count);
      if (amount <= 0) return;
      const box = boxes[index];
      const highlighted = index === active;
      cx.globalAlpha = amount;
      pill(cx, box.x, box.y, box.width, box.height, highlighted ? theme.accents[0] : theme.surface);
      cx.fillStyle = highlighted ? theme.surface : theme.ink;
      cx.font = "600 22px " + FONT;
      cx.textAlign = "center";
      cx.textBaseline = "middle";
      cx.fillText(step, box.x + box.width / 2, box.y + box.height / 2);
      cx.globalAlpha = 1;
    });
    if (props.center !== undefined) {
      cx.fillStyle = theme.muted;
      cx.font = "600 26px " + FONT;
      cx.textAlign = "center";
      cx.textBaseline = "middle";
      cx.fillText(props.center, cx0, cy0);
    }
  });
}

export type IsoBar = { x: number; y: number; height: number; color?: string; label?: string };
export type IsometricProps = { bars: IsoBar[]; width?: number; height?: number; progress?: GeoProgress; theme?: GeoThemeInput };

export function Isometric(props: IsometricProps) {
  const component = "Isometric";
  const [width, height] = sizeCheck(component, props.width, props.height, 960, 640);
  const theme = resolveTheme(component, props.theme);
  if (!Array.isArray(props.bars) || props.bars.length === 0) fail(component, "needs at least one bar");
  const frame = FrameContext().frame;
  const progress = progressOf(component, props.progress, frame, FRAMES);
  const bars = props.bars.map((bar, index) => ({
    x: finiteOf(component, "bar " + index + " x", bar.x),
    y: finiteOf(component, "bar " + index + " y", bar.y),
    height: positiveOf(component, "bar " + index + " height", bar.height, 1),
    color: colorOrOf(component, "bar " + index + " color", bar.color, theme.accents[index % theme.accents.length]),
    label: bar.label,
  }));
  const order = bars.map((_, index) => index).sort((a, b) => bars[a].x + bars[a].y - (bars[b].x + bars[b].y) || a - b);
  const cos = Math.cos(Math.PI / 6);
  const sin = 0.5;
  const project = (x: number, y: number, z: number): Point2 => ({ x: (x - y) * cos, y: (x + y) * sin - z });
  const faceQuads = (bar: { x: number; y: number }, h: number): Point2[][] => [
    [project(bar.x, bar.y + 1, 0), project(bar.x + 1, bar.y + 1, 0), project(bar.x + 1, bar.y + 1, h), project(bar.x, bar.y + 1, h)],
    [project(bar.x + 1, bar.y, 0), project(bar.x + 1, bar.y + 1, 0), project(bar.x + 1, bar.y + 1, h), project(bar.x + 1, bar.y, h)],
    [project(bar.x, bar.y, h), project(bar.x + 1, bar.y, h), project(bar.x + 1, bar.y + 1, h), project(bar.x, bar.y + 1, h)],
  ];
  const corners = bars.flatMap((bar) => faceQuads(bar, bar.height).flat());
  const minX = Math.min(...corners.map((point) => point.x));
  const maxX = Math.max(...corners.map((point) => point.x));
  const minY = Math.min(...corners.map((point) => point.y));
  const maxY = Math.max(...corners.map((point) => point.y));
  const fit = fitting(maxX - minX, maxY - minY, width, height, 60, true);
  const screen = (point: Point2): Point2 => ({ x: fit.ox + (point.x - minX) * fit.k, y: fit.oy + (point.y - minY) * fit.k });
  const shapes = bars.map((bar) => faceQuads(bar, bar.height).map((quad) => quad.map(screen)));
  const minGridX = Math.min(...bars.map((bar) => bar.x));
  const maxGridX = Math.max(...bars.map((bar) => bar.x + 1));
  const minGridY = Math.min(...bars.map((bar) => bar.y));
  const maxGridY = Math.max(...bars.map((bar) => bar.y + 1));
  return diagramCanvas(width, height, (cx) => {
    const p = progress();
    for (let gx = Math.floor(minGridX); gx < Math.ceil(maxGridX); gx++) {
      for (let gy = Math.floor(minGridY); gy < Math.ceil(maxGridY); gy++) {
        const tile = [project(gx, gy, 0), project(gx + 1, gy, 0), project(gx + 1, gy + 1, 0), project(gx, gy + 1, 0)];
        cx.fillStyle = theme.line;
        cx.globalAlpha = 0.18;
        cx.beginPath();
        tile.forEach((point, at) => {
          const s = screen(point);
          if (at === 0) cx.moveTo(s.x, s.y);
          else cx.lineTo(s.x, s.y);
        });
        cx.closePath();
        cx.fill();
      }
    }
    cx.globalAlpha = 1;
    order.forEach((index, rank) => {
      const bar = bars[index];
      const amount = partOf(p, rank, order.length);
      if (amount <= 0) return;
      const h = bar.height * easeOutCubic(amount);
      const shades = [bar.color, mix(bar.color, "#000000", 0.25), mix(bar.color, "#ffffff", 0.2)];
      cx.globalAlpha = amount;
      faceQuads(bar, h).forEach((quad, face) => {
        cx.fillStyle = shades[face];
        cx.beginPath();
        quad.forEach((point, corner) => {
          const s = screen(point);
          if (corner === 0) cx.moveTo(s.x, s.y);
          else cx.lineTo(s.x, s.y);
        });
        cx.closePath();
        cx.fill();
      });
      cx.globalAlpha = 1;
      if (bar.label === undefined || amount < 0.999) return;
      const top = screen(project(bar.x + 0.5, bar.y + 0.5, bar.height));
      const anchor = { x: top.x, y: top.y - 16 };
      if (order.slice(rank + 1).some((front) => shapes[front].some((quad) => insideQuad(anchor, quad)))) return;
      cx.fillStyle = theme.ink;
      cx.font = "600 20px " + FONT;
      cx.textAlign = "center";
      cx.textBaseline = "bottom";
      cx.fillText(bar.label, top.x, top.y - 8);
    });
  });
}
