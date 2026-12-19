import { cleanup, computed, context, effect, Image, signal, Text, View, type JSX, type ViewStyle } from "nsh";

import { parseColor, type Rgba } from "./color-parse";
import { isAudioPass, isLive, isPreview, rootFrame, send, withSubframe } from "./host";
import { useKit } from "./kit";

export type Vec2 = [number, number];
export type Vec3 = [number, number, number];
type Value<T> = T | (() => T);
export type Vec3Input = Value<Vec3>;
export type Scale3D = Value<number | Vec3>;
export type ColorInput3D = string | [number, number, number] | [number, number, number, number];
export type Blending3D = "normal" | "additive";

export type Geometry =
  | "box"
  | "sphere"
  | "torus"
  | "plane"
  | "cylinder"
  | "cone"
  | "frustum"
  | "circle"
  | "capsule"
  | "icosahedron"
  | "tetrahedron"
  | "octahedron"
  | "dodecahedron"
  | "torusKnot"
  | "roundedBox"
  | "ring";

export type SvgEmbed3D = string | { scene: Scene3DDesc | string; width: number; height: number };

export type TextureSource3D =
  | string
  | { src: string; repeat?: Vec2; offset?: Vec2; rotation?: number }
  | { svg: string; width: number; height: number; embeds?: Record<string, SvgEmbed3D>; repeat?: Vec2; offset?: Vec2; rotation?: number }
  | { scene: Scene3DDesc | string; width: number; height: number; repeat?: Vec2; offset?: Vec2; rotation?: number };

export type ShaderUniformValue3D = number | Vec2 | Vec3 | [number, number, number, number] | string;

export type ShaderMaterial3D = {
  wgsl: string;
  time?: number;
  uniforms?: Record<string, ShaderUniformValue3D> | ShaderUniformValue3D[];
  transparent?: boolean;
};

export type ShaderMaterialOptions3D = {
  time?: number;
  uniforms?: Record<string, ShaderUniformValue3D> | ShaderUniformValue3D[];
  transparent?: boolean;
  blending?: Blending3D;
  doubleSided?: boolean;
  map?: TextureSource3D;
  clipPlane?: [number, number, number, number] | null;
  wireframe?: boolean;
  flatShading?: boolean;
  color?: string;
  opacity?: number;
};

export type Material3D = {
  color?: string;
  metalness?: number;
  roughness?: number;
  clearcoat?: number;
  clearcoatRoughness?: number;
  sheen?: number;
  sheenColor?: ColorInput3D;
  sheenRoughness?: number;
  toonSteps?: number;
  transmission?: number;
  ior?: number;
  thickness?: number;
  attenuationColor?: ColorInput3D;
  attenuationDistance?: number | "infinity";
  anisotropy?: number;
  anisotropyRotation?: number;
  iridescence?: number;
  iridescenceIor?: number;
  iridescenceThickness?: number;
  emissive?: string;
  opacity?: number;
  wireframe?: boolean;
  flatShading?: boolean;
  doubleSided?: boolean;
  unlit?: boolean;
  blending?: Blending3D;
  map?: TextureSource3D;
  emissiveMap?: TextureSource3D;
  normalMap?: TextureSource3D;
  roughnessMap?: TextureSource3D;
  metalRoughMap?: TextureSource3D;
  aoMap?: TextureSource3D;
  emissiveIntensity?: number;
  shadowCatcher?: number;
  clipPlane?: [number, number, number, number] | null;
  shader?: ShaderMaterial3D | null;
};

export type Instances3D = {
  matrices: number[][];
  colors?: ColorInput3D[];
};

export type LightDesc3D = {
  type: "directional" | "point" | "spot" | "ambient" | "hemisphere" | "rectArea";
  color?: ColorInput3D;
  groundColor?: ColorInput3D;
  intensity?: number;
  position?: Vec3;
  target?: Vec3;
  angle?: number;
  cone?: number;
  width?: number;
  height?: number;
  shadowMapSize?: number;
  shadowSoftness?: number;
  shadowStrength?: number;
  shadowRadius?: number;
  shadowBounds?: number;
  castShadow?: boolean;
};

export type ObjectDesc3D = ShadowFlags3D & {
  kind: "mesh" | "model" | "custom" | "lathe" | "ring" | "polygon" | "tube" | "extrude" | "line" | "points" | "sprite" | "reflector" | "edges" | "text";
  component?: string;
  geometry?: Geometry;
  args?: number[];
  src?: string;
  animation?: string | number;
  animationTime?: number;
  animationLoop?: boolean;
  points?: Vec2[] | Vec3[];
  path?: Vec3[];
  contours?: Vec2[][];
  positions?: Vec3[];
  indices?: number[];
  normals?: Vec3[];
  uvs?: Vec2[];
  colors?: ColorInput3D[];
  sizes?: number[];
  segments?: number;
  phiStart?: number;
  phiLength?: number;
  innerRadius?: number;
  outerRadius?: number;
  radius?: number;
  tubularSegments?: number;
  radialSegments?: number;
  closed?: boolean;
  depth?: number;
  bevelSize?: number;
  bevelSegments?: number;
  width?: number;
  color?: ColorInput3D;
  opacity?: number;
  sizeAttenuation?: boolean;
  blending?: Blending3D;
  depthTest?: boolean;
  center?: Vec2;
  map?: TextureSource3D;
  text?: string;
  size?: number | Vec2;
  reflectivity?: number;
  fresnel?: number;
  roughness?: number;
  threshold?: number;
  lineHeight?: number;
  align?: TextAlign3D;
  fontData?: string;
  position?: Vec3;
  rotation?: Vec3 | number;
  scale?: number | Vec3;
  matrix?: number[];
  instances?: Instances3D;
  material?: Material3D;
};

export type Scene3DDesc = {
  camera: Camera3D;
  background?: ColorInput3D | "environment" | null;
  environment?: Environment3D;
  envIntensity?: number;
  envRotation?: number;
  backgroundRotation?: number;
  backgroundBlurriness?: number;
  shadows?: boolean;
  antialias?: 1 | 2 | 4;
  toneMapping?: ToneMapping3D;
  exposure?: number;
  fog?: Fog3D | null;
  bloom?: Bloom3D | null;
  ssao?: Ssao3D | boolean | null;
  dof?: Dof3D | null;
  post?: PostFx3D | null;
  motionBlur?: MotionBlur3D | null;
  lights?: LightDesc3D[];
  objects?: ObjectDesc3D[];
};

export type Camera3D = {
  position: Vec3;
  target: Vec3;
  up?: Vec3;
  fov?: number;
  orthoHeight?: number;
  near?: number;
  far?: number;
};

export type Environment3D = "studio" | "sunset" | "night" | "none" | { src: string };

export type ToneMapping3D = "aces" | "neutral" | "linear";

export type Fog3D =
  | { type: "linear"; near: number; far: number; color?: ColorInput3D }
  | { type: "exp2"; density: number; color?: ColorInput3D }
  | { type: "height"; density: number; baseY?: number; falloff?: number; color?: ColorInput3D };

export type Bloom3D = { threshold?: number; intensity?: number; radius?: number };

export type Ssao3D = { radius?: number; intensity?: number; bias?: number };
export type Dof3D = { focusDistance?: number; aperture?: number; maxBlur?: number };
export type MotionBlur3D = { samples?: number; shutterAngle?: number };
export type PostFx3D = {
  vignette?: number;
  chromaticAberration?: number;
  saturation?: number;
  contrast?: number;
  grain?: number;
  grainSeed?: number;
  lut?: string | null;
  lutIntensity?: number;
};

export type ShadowFlags3D = { castShadow?: boolean; receiveShadow?: boolean };

export type Scene3DProps = {
  width: number;
  height: number;
  camera: Value<Camera3D>;
  background?: ColorInput3D | "environment" | null;
  environment?: Environment3D;
  envIntensity?: number;
  envRotation?: Value<number>;
  backgroundRotation?: Value<number>;
  backgroundBlurriness?: Value<number>;
  shadows?: boolean;
  antialias?: 1 | 2 | 4;
  toneMapping?: ToneMapping3D;
  exposure?: number;
  fog?: Fog3D | null;
  bloom?: Bloom3D;
  ssao?: Value<Ssao3D | boolean | null>;
  dof?: Value<Dof3D | null>;
  post?: Value<PostFx3D | null>;
  motionBlur?: Value<MotionBlur3D | null>;
  children?: unknown;
};

export type MeshProps = ShadowFlags3D & {
  geometry?: Geometry;
  args?: number[];
  src?: string;
  animation?: string | number;
  animationTime?: Value<number>;
  animationLoop?: boolean;
  colors?: ColorInput3D[];
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type Lathe3DProps = ShadowFlags3D & {
  points: Value<Vec2[]>;
  segments?: number;
  phiStart?: number;
  phiLength?: number;
  colors?: Value<ColorInput3D[]>;
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type Ring3DProps = ShadowFlags3D & {
  innerRadius?: number;
  outerRadius?: number;
  segments?: number;
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type Polygon3DProps = ShadowFlags3D & {
  points: Value<Vec2[]>;
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type Tube3DProps = ShadowFlags3D & {
  path: Value<Vec3[]>;
  radius: number;
  tubularSegments?: number;
  radialSegments?: number;
  closed?: boolean;
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type Extrude3DProps = ShadowFlags3D & {
  contours: Value<Vec2[][]>;
  depth: number;
  bevelSize?: number;
  bevelSegments?: number;
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type CustomMesh3DProps = ShadowFlags3D & {
  positions: Value<Vec3[]>;
  indices?: Value<number[]>;
  normals?: Value<Vec3[]>;
  uvs?: Value<Vec2[]>;
  colors?: Value<ColorInput3D[]>;
  instances?: Value<Instances3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type GroupProps = {
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  children?: unknown;
};

export type LightProps = {
  type: "directional" | "point" | "spot" | "ambient" | "hemisphere" | "rectArea";
  color?: string;
  groundColor?: string;
  intensity?: number;
  position?: Vec3Input;
  target?: Vec3Input;
  angle?: number;
  width?: Value<number>;
  height?: Value<number>;
  shadowMapSize?: number;
  shadowSoftness?: number;
  shadowStrength?: number;
  shadowRadius?: number;
  shadowBounds?: number;
  castShadow?: boolean;
};

export type Surface3DProps = ShadowFlags3D & {
  fn: (u: number, v: number) => Vec3;
  u?: [number, number];
  v?: [number, number];
  steps?: number;
  colorBy?: "height" | "none";
  material?: Value<Material3D>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type Line3DProps = {
  points: Value<Vec3[]>;
  width?: number;
  color?: string;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type GridHelper3DProps = {
  size?: number;
  divisions?: number;
  colorCenter?: string;
  colorGrid?: string;
  lineWidth?: number;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type AxesHelper3DProps = {
  size?: number;
  lineWidth?: number;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type Points3DProps = {
  positions: Value<Vec3[]>;
  colors?: Value<ColorInput3D[]>;
  sizes?: Value<number[]>;
  size?: Value<number>;
  color?: Value<ColorInput3D>;
  opacity?: Value<number>;
  sizeAttenuation?: boolean;
  blending?: Blending3D;
  map?: TextureSource3D;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type Sprite3DProps = {
  position?: Vec3Input;
  size?: Value<number | Vec2>;
  center?: Vec2;
  rotation?: Value<number>;
  color?: Value<ColorInput3D>;
  opacity?: Value<number>;
  sizeAttenuation?: boolean;
  blending?: Blending3D;
  depthTest?: boolean;
  map?: TextureSource3D;
  scale?: Scale3D;
};

export type Reflector3DProps = {
  width?: Value<number>;
  depth?: Value<number>;
  color?: Value<ColorInput3D>;
  reflectivity?: Value<number>;
  fresnel?: Value<number>;
  roughness?: Value<number>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type Edges3DProps = {
  geometry?: Geometry;
  args?: number[];
  src?: string;
  threshold?: Value<number>;
  color?: Value<ColorInput3D>;
  width?: Value<number>;
  opacity?: Value<number>;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
};

export type TextAlign3D = "left" | "center" | "right";

export type Text3DProps = ShadowFlags3D & {
  children?: Value<string>;
  size?: number;
  depth?: number;
  bevelSize?: number;
  bevelSegments?: number;
  lineHeight?: number;
  font?: Value<string>;
  fontFamily?: Value<string>;
  fontWeight?: number;
  fontPath?: Value<string>;
  fontSrc?: Value<string>;
  fontData?: Value<string>;
  align?: TextAlign3D;
  position?: Vec3Input;
  rotation?: Vec3Input;
  scale?: Scale3D;
  material?: Value<Material3D>;
};

export type ScreenPoint = { x: number; y: number; depth: number };

type Matrix = number[];
type LocalFrame = { position?: Vec3Input; rotation?: Vec3Input; scale?: Scale3D };
type Emit = (parent: Matrix, lights: string[], objects: string[]) => void;
type Collector = { add: (emit: Emit) => () => void; bump: () => void };
type TextOutline = { outline: string; count: number };

const Scene3DContext = context<Collector | null>(null);
let nextSceneSlot = 0;

const IDENTITY: Matrix = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
const GEOMETRIES: readonly Geometry[] = [
  "box",
  "sphere",
  "torus",
  "plane",
  "cylinder",
  "cone",
  "frustum",
  "circle",
  "capsule",
  "icosahedron",
  "tetrahedron",
  "octahedron",
  "dodecahedron",
  "torusKnot",
  "roundedBox",
  "ring",
];
const ENVIRONMENTS: readonly Environment3D[] = ["studio", "sunset", "night", "none"];
const ALIGNS: readonly TextAlign3D[] = ["left", "center", "right"];
const LIGHT_TYPES: readonly LightProps["type"][] = ["directional", "point", "spot", "ambient", "hemisphere", "rectArea"];

function read<T>(value: Value<T>): T {
  return typeof value === "function" ? (value as () => T)() : value;
}

function unwrapChild(child: unknown): unknown {
  return typeof child === "function" ? (child as () => unknown)() : child;
}

function finite(component: string, prop: string, value: number): number {
  if (!Number.isFinite(value)) throw new Error(`${component}: ${prop} must be a finite number, got ${value}`);
  return value;
}

function integer(component: string, prop: string, value: number): number {
  if (!Number.isInteger(value)) throw new Error(`${component}: ${prop} must be a whole number of pixels, got ${value}`);
  return value;
}

function boolean(component: string, prop: string, value: unknown): boolean {
  if (typeof value !== "boolean") throw new Error(`${component}: ${prop} must be true or false, got ${String(value)}`);
  return value;
}

function positive(component: string, prop: string, value: number): number {
  if (!(Number.isFinite(value) && value > 0)) {
    throw new Error(`${component}: ${prop} must be a finite number above 0, got ${value}`);
  }
  return value;
}

function unit(component: string, prop: string, value: number): number {
  if (!(Number.isFinite(value) && value >= 0 && value <= 1)) {
    throw new Error(`${component}: ${prop} must be from 0 to 1, got ${value}`);
  }
  return value;
}

function vec2(component: string, prop: string, value: unknown): Vec2 {
  if (!Array.isArray(value) || value.length !== 2) {
    throw new Error(`${component}: ${prop} must be [x, y], got ${JSON.stringify(value)}`);
  }
  return [finite(component, prop, value[0]), finite(component, prop, value[1])];
}

function vec3(component: string, prop: string, value: unknown): Vec3 {
  if (!Array.isArray(value) || value.length !== 3) {
    throw new Error(`${component}: ${prop} must be [x, y, z], got ${JSON.stringify(value)}`);
  }
  return [finite(component, prop, value[0]), finite(component, prop, value[1]), finite(component, prop, value[2])];
}

function scale3(component: string, value: number | Vec3 | undefined): Vec3 {
  if (value === undefined) return [1, 1, 1];
  if (typeof value === "number") {
    const uniform = finite(component, "scale", value);
    return [uniform, uniform, uniform];
  }
  return vec3(component, "scale", value);
}

function multiply(a: Matrix, b: Matrix): Matrix {
  if (a === IDENTITY) return b;
  if (b === IDENTITY) return a;
  const a0 = a[0], a1 = a[1], a2 = a[2], a3 = a[3];
  const a4 = a[4], a5 = a[5], a6 = a[6], a7 = a[7];
  const a8 = a[8], a9 = a[9], a10 = a[10], a11 = a[11];
  const a12 = a[12], a13 = a[13], a14 = a[14], a15 = a[15];
  const b0 = b[0], b1 = b[1], b2 = b[2], b3 = b[3];
  const b4 = b[4], b5 = b[5], b6 = b[6], b7 = b[7];
  const b8 = b[8], b9 = b[9], b10 = b[10], b11 = b[11];
  const b12 = b[12], b13 = b[13], b14 = b[14], b15 = b[15];
  return [
    a0 * b0 + a4 * b1 + a8 * b2 + a12 * b3,
    a1 * b0 + a5 * b1 + a9 * b2 + a13 * b3,
    a2 * b0 + a6 * b1 + a10 * b2 + a14 * b3,
    a3 * b0 + a7 * b1 + a11 * b2 + a15 * b3,
    a0 * b4 + a4 * b5 + a8 * b6 + a12 * b7,
    a1 * b4 + a5 * b5 + a9 * b6 + a13 * b7,
    a2 * b4 + a6 * b5 + a10 * b6 + a14 * b7,
    a3 * b4 + a7 * b5 + a11 * b6 + a15 * b7,
    a0 * b8 + a4 * b9 + a8 * b10 + a12 * b11,
    a1 * b8 + a5 * b9 + a9 * b10 + a13 * b11,
    a2 * b8 + a6 * b9 + a10 * b10 + a14 * b11,
    a3 * b8 + a7 * b9 + a11 * b10 + a15 * b11,
    a0 * b12 + a4 * b13 + a8 * b14 + a12 * b15,
    a1 * b12 + a5 * b13 + a9 * b14 + a13 * b15,
    a2 * b12 + a6 * b13 + a10 * b14 + a14 * b15,
    a3 * b12 + a7 * b13 + a11 * b14 + a15 * b15,
  ];
}

function transform(position: Vec3, rotation: Vec3, scale: Vec3): Matrix {
  const rxDeg = rotation[0];
  const ryDeg = rotation[1];
  const rzDeg = rotation[2];
  const sx0 = scale[0];
  const sy0 = scale[1];
  const sz0 = scale[2];
  if (rxDeg === 0 && ryDeg === 0 && rzDeg === 0) {
    if (sx0 === 1 && sy0 === 1 && sz0 === 1 && position[0] === 0 && position[1] === 0 && position[2] === 0) {
      return IDENTITY;
    }
    return [sx0, 0, 0, 0, 0, sy0, 0, 0, 0, 0, sz0, 0, position[0], position[1], position[2], 1];
  }
  const rx = (rxDeg * Math.PI) / 180;
  const ry = (ryDeg * Math.PI) / 180;
  const rz = (rzDeg * Math.PI) / 180;
  const cx = Math.cos(rx);
  const sx = Math.sin(rx);
  const cy = Math.cos(ry);
  const sy = Math.sin(ry);
  const cz = Math.cos(rz);
  const sz = Math.sin(rz);
  return [
    (cy * cz + sy * sx * sz) * sx0,
    cx * sz * sx0,
    (-sy * cz + cy * sx * sz) * sx0,
    0,
    (-cy * sz + sy * sx * cz) * sy0,
    cx * cz * sy0,
    (sy * sz + cy * sx * cz) * sy0,
    0,
    sy * cx * sz0,
    -sx * sz0,
    cy * cx * sz0,
    0,
    position[0],
    position[1],
    position[2],
    1,
  ];
}

function jsonNum(n: number): string {
  return Number.isFinite(n) ? String(n) : "null";
}

function formatMatrix(m: Matrix): string {
  return `[${jsonNum(m[0])},${jsonNum(m[1])},${jsonNum(m[2])},${jsonNum(m[3])},${jsonNum(m[4])},${jsonNum(m[5])},${jsonNum(m[6])},${jsonNum(m[7])},${jsonNum(m[8])},${jsonNum(m[9])},${jsonNum(m[10])},${jsonNum(m[11])},${jsonNum(m[12])},${jsonNum(m[13])},${jsonNum(m[14])},${jsonNum(m[15])}]`;
}

function formatVec3(v: Vec3): string {
  return `[${jsonNum(v[0])},${jsonNum(v[1])},${jsonNum(v[2])}]`;
}

function hasDynamicLocal(props: LocalFrame): boolean {
  return typeof props.position === "function" || typeof props.rotation === "function" || typeof props.scale === "function";
}

function localMatrix(component: string, frameProps: LocalFrame): Matrix {
  const position = frameProps.position === undefined ? [0, 0, 0] : vec3(component, "position", read(frameProps.position));
  const rotation = frameProps.rotation === undefined ? [0, 0, 0] : vec3(component, "rotation", read(frameProps.rotation));
  const scale = scale3(component, frameProps.scale === undefined ? undefined : read(frameProps.scale));
  return transform(position as Vec3, rotation as Vec3, scale);
}

function transformPoint(matrix: Matrix, point: Vec3): Vec3 {
  return [
    matrix[0] * point[0] + matrix[4] * point[1] + matrix[8] * point[2] + matrix[12],
    matrix[1] * point[0] + matrix[5] * point[1] + matrix[9] * point[2] + matrix[13],
    matrix[2] * point[0] + matrix[6] * point[1] + matrix[10] * point[2] + matrix[14],
  ];
}

function colorJson(component: string, text: string): number[] {
  const [r, g, b, a]: Rgba = parseColor(text, component);
  return [r / 255, g / 255, b / 255, a];
}

function colorInputJson(component: string, value: ColorInput3D): number[] {
  if (typeof value === "string") return colorJson(component, value);
  if (Array.isArray(value) && (value.length === 3 || value.length === 4)) {
    const r = finite(component, "color", value[0]);
    const g = finite(component, "color", value[1]);
    const b = finite(component, "color", value[2]);
    const a = value.length === 4 ? finite(component, "color", value[3]) : 1;
    return [r, g, b, a];
  }
  throw new Error(`${component}: color must be a CSS string or [r, g, b, a?], got ${JSON.stringify(value)}`);
}

function colorListJson(component: string, prop: string, list: ColorInput3D[] | null | undefined): number[][] | null {
  if (list === undefined || list === null) return null;
  if (!Array.isArray(list)) throw new Error(`${component}: ${prop} must be an array of colors`);
  return list.map((item) => colorInputJson(component, item));
}

function animationJson(
  component: string,
  animation: string | number | undefined,
  time: number | undefined,
  loop: boolean | undefined,
): string {
  if (time === undefined) {
    if (animation !== undefined) throw new Error(`${component}: animation needs animationTime`);
    return "";
  }
  let clip = "null";
  if (typeof animation === "string") {
    clip = JSON.stringify(animation);
  } else if (typeof animation === "number") {
    if (!Number.isInteger(animation) || animation < 0) {
      throw new Error(`${component}: animation must be a clip name or index, got ${animation}`);
    }
    clip = String(animation);
  } else if (animation !== undefined) {
    throw new Error(`${component}: animation must be a clip name or index, got ${JSON.stringify(animation)}`);
  }
  if (loop !== undefined && typeof loop !== "boolean") {
    throw new Error(`${component}: animationLoop must be true or false, got ${String(loop)}`);
  }
  return `,"animation":${clip},"animationTime":${finite(component, "animationTime", time)}${loop === undefined ? "" : `,"animationLoop":${loop}`}`;
}

function instancesJson(component: string, instances: Instances3D | null | undefined): Record<string, unknown> | null {
  if (instances === undefined || instances === null) return null;
  if (!Array.isArray(instances.matrices)) {
    throw new Error(`${component}: instances.matrices must be an array of 16-number matrices`);
  }
  const matrices = instances.matrices.map((m) => {
    if (!Array.isArray(m) || m.length !== 16) {
      throw new Error(`${component}: each instance matrix must have 16 numbers`);
    }
    return m.map((v) => finite(component, "instances.matrices", v));
  });
  const colors = colorListJson(component, "instances.colors", instances.colors);
  return colors === null ? { matrices } : { matrices, colors };
}

function textureSourceJson(component: string, prop: string, source: TextureSource3D | null | undefined): unknown {
  if (source === undefined || source === null) return null;
  if (typeof source === "string") return source;
  const repeat = source.repeat === undefined || source.repeat === null ? undefined : vec2(component, `${prop} repeat`, source.repeat);
  const offset = source.offset === undefined || source.offset === null ? undefined : vec2(component, `${prop} offset`, source.offset);
  const rotation =
    source.rotation === undefined || source.rotation === null
      ? undefined
      : finite(component, `${prop} rotation`, source.rotation);
  if ("src" in source) {
    const out: Record<string, unknown> = { src: source.src };
    if (repeat !== undefined) out.repeat = repeat;
    if (offset !== undefined) out.offset = offset;
    if (rotation !== undefined) out.rotation = rotation;
    return out;
  }
  if ("svg" in source) {
    const width = integer(component, `${prop} width`, source.width);
    const height = integer(component, `${prop} height`, source.height);
    const out: Record<string, unknown> = { svg: source.svg, width, height };
    if (source.embeds !== undefined && source.embeds !== null) {
      const embeds: Record<string, unknown> = {};
      for (const [key, entry] of Object.entries(source.embeds)) {
        if (typeof entry === "string") {
          embeds[key] = entry;
        } else {
          embeds[key] = {
            scene: typeof entry.scene === "string" ? entry.scene : normalizeSceneDesc(entry.scene),
            width: integer(component, `${prop} embeds.${key} width`, entry.width),
            height: integer(component, `${prop} embeds.${key} height`, entry.height),
          };
        }
      }
      out.embeds = embeds;
    }
    if (repeat !== undefined) out.repeat = repeat;
    if (offset !== undefined) out.offset = offset;
    if (rotation !== undefined) out.rotation = rotation;
    return out;
  }
  if ("scene" in source) {
    const width = integer(component, `${prop} width`, source.width);
    const height = integer(component, `${prop} height`, source.height);
    const out: Record<string, unknown> = {
      scene: typeof source.scene === "string" ? source.scene : normalizeSceneDesc(source.scene),
      width,
      height,
    };
    if (repeat !== undefined) out.repeat = repeat;
    if (offset !== undefined) out.offset = offset;
    if (rotation !== undefined) out.rotation = rotation;
    return out;
  }
  throw new Error(`${component}: ${prop} must be a string or { src | svg | scene } object`);
}

function environmentValue(component: string, environment: Environment3D | undefined): Environment3D {
  if (environment === undefined) return "studio";
  if (typeof environment === "string") {
    if (!ENVIRONMENTS.includes(environment)) {
      throw new Error(`${component}: environment must be one of ${ENVIRONMENTS.join(", ")} or { src }, got ${environment}`);
    }
    return environment;
  }
  if (typeof environment !== "object" || environment === null || typeof environment.src !== "string" || environment.src === "") {
    throw new Error(`${component}: environment must be a preset or { src }, got ${JSON.stringify(environment)}`);
  }
  return { src: environment.src };
}

function backgroundValue(component: string, background: ColorInput3D | "environment" | null | undefined): string | number[] | null {
  if (background === undefined || background === null) return null;
  if (background === "environment") return "environment";
  return colorInputJson(component, background);
}

function normalizeSceneDesc(desc: Scene3DDesc): Record<string, unknown> {
  const component = "Scene3D";
  const environment = environmentValue(component, desc.environment);
  const antialias = desc.antialias ?? 2;
  if (antialias !== 1 && antialias !== 2 && antialias !== 4) {
    throw new Error(`${component}: antialias must be 1, 2 or 4, got ${antialias}`);
  }
  const cam = desc.camera;
  const camera: Record<string, unknown> = {
    position: vec3(component, "camera position", cam.position),
    target: vec3(component, "camera target", cam.target),
    up: cam.up === undefined ? [0, 1, 0] : vec3(component, "camera up", cam.up),
    fov: finite(component, "camera fov", cam.fov ?? 45),
    near: finite(component, "camera near", cam.near ?? 0.1),
    far: finite(component, "camera far", cam.far ?? 100),
  };
  if (cam.orthoHeight !== undefined) {
    camera.orthoHeight = positive(component, "camera orthoHeight", cam.orthoHeight);
  }
  const lights = (desc.lights ?? []).map((l) => {
    if (!LIGHT_TYPES.includes(l.type)) throw new Error(`Light: unknown type "${l.type}"`);
    const out: Record<string, unknown> = {
      type: l.type,
      color: l.color === undefined ? [1, 1, 1] : colorInputJson("Light", l.color).slice(0, 3),
      intensity: finite("Light", "intensity", l.intensity ?? 1),
      position: l.position === undefined ? (l.type === "hemisphere" ? [0, 1, 0] : [0, 5, 0]) : vec3("Light", "position", l.position),
      target: l.target === undefined ? [0, 0, 0] : vec3("Light", "target", l.target),
      cone: finite("Light", "angle", l.cone ?? l.angle ?? 30),
    };
    if (l.groundColor !== undefined) out.groundColor = colorInputJson("Light", l.groundColor).slice(0, 3);
    if (l.type === "rectArea") {
      out.width = positive("Light", "width", l.width ?? 1);
      out.height = positive("Light", "height", l.height ?? 1);
      const pos = out.position as Vec3;
      const tgt = out.target as Vec3;
      if (Math.hypot(tgt[0] - pos[0], tgt[1] - pos[1], tgt[2] - pos[2]) < 1e-6) {
        throw new Error("Light: rectArea position and target must not coincide");
      }
    }
    if (l.shadowMapSize !== undefined) out.shadowMapSize = integer("Light", "shadowMapSize", l.shadowMapSize);
    if (l.shadowSoftness !== undefined) out.shadowSoftness = finite("Light", "shadowSoftness", l.shadowSoftness);
    if (l.shadowStrength !== undefined) out.shadowStrength = finite("Light", "shadowStrength", l.shadowStrength);
    if (l.shadowRadius !== undefined) {
      const radius = finite("Light", "shadowRadius", l.shadowRadius);
      if (radius < 0) throw new Error(`Light: shadowRadius must be 0 or above, got ${radius}`);
      out.shadowRadius = radius;
    }
    if (l.shadowBounds !== undefined) out.shadowBounds = finite("Light", "shadowBounds", l.shadowBounds);
    if (l.castShadow !== undefined) out.castShadow = boolean("Light", "castShadow", l.castShadow);
    return out;
  });
  const objects = (desc.objects ?? []).map((obj) => {
    const label = obj.component ?? (obj.kind === "points" ? "Points3D" : obj.kind === "sprite" ? "Sprite3D" : obj.kind === "reflector" ? "Reflector3D" : obj.kind === "edges" ? "Edges3D" : "Mesh");
    const spriteRotation = obj.kind === "sprite" && typeof obj.rotation === "number";
    const mat =
      obj.matrix !== undefined
        ? obj.matrix.map((v) => finite(label, "matrix", v))
        : transform(
            obj.position === undefined ? [0, 0, 0] : vec3(label, "position", obj.position),
            spriteRotation || obj.rotation === undefined ? [0, 0, 0] : vec3(label, "rotation", obj.rotation as Vec3),
            scale3(label, obj.scale),
          );
    const out: Record<string, unknown> = {
      kind: obj.kind,
      component: label,
      matrix: mat,
      ...shadowFlags(label, obj),
    };
    if (obj.geometry !== undefined) out.geometry = obj.geometry;
    if (obj.args !== undefined) out.args = obj.args.map((v) => finite(label, "args", v));
    if (obj.src !== undefined) out.src = obj.src;
    if (obj.animation !== undefined) out.animation = obj.animation;
    if (obj.animationTime !== undefined) out.animationTime = finite(label, "animationTime", obj.animationTime);
    if (obj.animationLoop !== undefined) out.animationLoop = Boolean(obj.animationLoop);
    if (obj.points !== undefined) {
      out.points =
        obj.kind === "line" && Array.isArray(obj.points) && Array.isArray(obj.points[0])
          ? (obj.points as Vec3[]).flatMap((p) => vec3(label, "points", p))
          : obj.points;
    }
    if (obj.path !== undefined) out.path = obj.path;
    if (obj.contours !== undefined) {
      out.contours = obj.contours.map((ring) =>
        Array.isArray(ring) && Array.isArray(ring[0]) ? (ring as Vec2[]).flatMap((p) => vec2(label, "contours", p)) : ring,
      );
    }
    if (obj.positions !== undefined) out.positions = obj.positions;
    if (obj.indices !== undefined) out.indices = obj.indices;
    if (obj.normals !== undefined) out.normals = obj.normals;
    if (obj.uvs !== undefined) out.uvs = obj.uvs;
    if (obj.colors !== undefined) out.colors = colorListJson(label, "colors", obj.colors);
    if (obj.sizes !== undefined) {
      if (!Array.isArray(obj.sizes)) throw new Error(`${label}: sizes must be an array of numbers`);
      out.sizes = obj.sizes.map((s) => {
        const value = finite(label, "sizes", s);
        if (value < 0) throw new Error(`${label}: sizes must be 0 or above, got ${value}`);
        return value;
      });
    }
    if (obj.segments !== undefined) out.segments = integer(label, "segments", obj.segments);
    if (obj.phiStart !== undefined) out.phiStart = finite(label, "phiStart", obj.phiStart);
    if (obj.phiLength !== undefined) out.phiLength = positive(label, "phiLength", obj.phiLength);
    if (obj.innerRadius !== undefined) out.innerRadius = finite(label, "innerRadius", obj.innerRadius);
    if (obj.outerRadius !== undefined) out.outerRadius = positive(label, "outerRadius", obj.outerRadius);
    if (obj.radius !== undefined) out.radius = positive(label, "radius", obj.radius);
    if (obj.tubularSegments !== undefined) out.tubularSegments = integer(label, "tubularSegments", obj.tubularSegments);
    if (obj.radialSegments !== undefined) out.radialSegments = integer(label, "radialSegments", obj.radialSegments);
    if (obj.closed !== undefined) out.closed = Boolean(obj.closed);
    if (obj.depth !== undefined) out.depth = positive(label, "depth", obj.depth);
    if (obj.bevelSize !== undefined) out.bevelSize = finite(label, "bevelSize", obj.bevelSize);
    if (obj.bevelSegments !== undefined) out.bevelSegments = integer(label, "bevelSegments", obj.bevelSegments);
    if (obj.width !== undefined) out.width = positive(label, "width", obj.width);
    if (obj.color !== undefined) out.color = colorInputJson(label, obj.color);
    if (obj.opacity !== undefined) out.opacity = finite(label, "opacity", obj.opacity);
    if (obj.sizeAttenuation !== undefined) out.sizeAttenuation = Boolean(obj.sizeAttenuation);
    if (obj.blending !== undefined) out.blending = obj.blending;
    if (obj.depthTest !== undefined) out.depthTest = Boolean(obj.depthTest);
    if (obj.center !== undefined) out.center = vec2(label, "center", obj.center);
    if (spriteRotation) out.rotation = (finite(label, "rotation", obj.rotation as number) * Math.PI) / 180;
    if (obj.map !== undefined) out.map = textureSourceJson(label, "map", obj.map);
    if (obj.text !== undefined) out.text = obj.text;
    if (obj.size !== undefined) {
      out.size =
        obj.kind === "sprite" && typeof obj.size !== "number"
          ? spriteSize(label, obj.size)
          : positive(label, "size", obj.size as number);
    }
    if (obj.threshold !== undefined) out.threshold = finite(label, "threshold", obj.threshold);
    if (obj.reflectivity !== undefined) out.reflectivity = finite(label, "reflectivity", obj.reflectivity);
    if (obj.fresnel !== undefined) out.fresnel = finite(label, "fresnel", obj.fresnel);
    if (obj.roughness !== undefined) out.roughness = finite(label, "roughness", obj.roughness);
    if (obj.lineHeight !== undefined) out.lineHeight = positive(label, "lineHeight", obj.lineHeight);
    if (obj.align !== undefined) out.align = obj.align;
    if (obj.fontData !== undefined) out.fontData = obj.fontData;
    if (obj.instances !== undefined) out.instances = instancesJson(label, obj.instances);
    if (obj.material !== undefined) out.material = materialJson(label, obj.material);
    return out;
  });
  const out: Record<string, unknown> = {
    camera,
    background: backgroundValue(component, desc.background),
    environment,
    envIntensity: finite(component, "envIntensity", desc.envIntensity ?? 1),
    shadows: Boolean(desc.shadows ?? false),
    antialias,
    toneMapping: desc.toneMapping ?? "aces",
    exposure: finite(component, "exposure", desc.exposure ?? 1),
    fog: desc.fog === null ? null : fogJson(component, desc.fog),
    bloom: desc.bloom === null ? null : bloomJson(component, desc.bloom),
    ssao: ssaoJson(component, desc.ssao),
    dof: desc.dof === null ? null : dofJson(component, desc.dof),
    post: desc.post === null ? null : postJson(component, desc.post),
    lights,
    objects,
  };
  if (desc.envRotation !== undefined) {
    out.envRotation = finite(component, "envRotation", desc.envRotation);
  }
  if (desc.motionBlur !== undefined) {
    out.motionBlur = motionBlurConfig(component, desc.motionBlur);
  }
  if (desc.backgroundRotation !== undefined) {
    out.backgroundRotation = finite(component, "backgroundRotation", desc.backgroundRotation);
  }
  if (desc.backgroundBlurriness !== undefined) {
    out.backgroundBlurriness = unit(component, "backgroundBlurriness", desc.backgroundBlurriness);
  }
  return out;
}

function optionalFinite(component: string, prop: string, value: number | null | undefined): number | null {
  return value === undefined || value === null ? null : finite(component, prop, value);
}

function clipPlaneJson(component: string, value: unknown): [number, number, number, number] | null {
  if (value === undefined || value === null) return null;
  if (!Array.isArray(value) || value.length !== 4) {
    throw new Error(`${component}: material clipPlane must be [nx, ny, nz, d], got ${JSON.stringify(value)}`);
  }
  const nx = finite(component, "material clipPlane", value[0]);
  const ny = finite(component, "material clipPlane", value[1]);
  const nz = finite(component, "material clipPlane", value[2]);
  const d = finite(component, "material clipPlane", value[3]);
  if (Math.hypot(nx, ny, nz) < 1e-6) {
    throw new Error(`${component}: material clipPlane normal length must be at least 1e-6`);
  }
  return [nx, ny, nz, d];
}

function shaderUniformJson(component: string, name: string, value: ShaderUniformValue3D): unknown {
  if (typeof value === "number") return finite(component, `material shader uniform "${name}"`, value);
  if (typeof value === "string") return { color: colorJson(component, value) };
  if (Array.isArray(value) && value.length >= 2 && value.length <= 4) {
    return value.map((item) => finite(component, `material shader uniform "${name}"`, item));
  }
  throw new Error(
    `${component}: material shader uniform "${name}" must be a finite number, color string, or 2-4 element array`,
  );
}

function shaderJson(component: string, shader: ShaderMaterial3D | null | undefined): Record<string, unknown> | null {
  if (shader === undefined || shader === null) return null;
  if (typeof shader !== "object" || Array.isArray(shader)) {
    throw new Error(`${component}: material shader must be an object`);
  }
  if (typeof shader.wgsl !== "string" || shader.wgsl.trim().length === 0) {
    throw new Error(`${component}: material shader wgsl must be a non-empty string`);
  }
  const time = shader.time === undefined ? 0 : finite(component, "material shader time", shader.time);
  const transparent = shader.transparent === undefined ? false : boolean(component, "material shader transparent", shader.transparent);
  let uniforms: Record<string, unknown> | unknown[] | null = null;
  if (shader.uniforms !== undefined && shader.uniforms !== null) {
    if (Array.isArray(shader.uniforms)) {
      if (shader.uniforms.length > 16) {
        throw new Error(`${component}: material shader accepts at most 16 uniforms, got ${shader.uniforms.length}`);
      }
      uniforms = shader.uniforms.map((item, i) => shaderUniformJson(component, String(i), item));
    } else if (typeof shader.uniforms === "object") {
      const keys = Object.keys(shader.uniforms).sort();
      if (keys.length > 16) {
        throw new Error(`${component}: material shader accepts at most 16 uniforms, got ${keys.length}`);
      }
      const out: Record<string, unknown> = {};
      for (const key of keys) {
        out[key] = shaderUniformJson(component, key, shader.uniforms[key]);
      }
      uniforms = out;
    } else {
      throw new Error(`${component}: material shader uniforms must be an object or array`);
    }
  }
  return { wgsl: shader.wgsl, time, transparent, uniforms };
}

function materialJson(component: string, material: Material3D | null | undefined): Record<string, unknown> | null {
  if (material === undefined || material === null) return null;
  const color = material.color === undefined || material.color === null ? null : colorInputJson(component, material.color as ColorInput3D);
  const sheenColor = material.sheenColor === undefined || material.sheenColor === null ? null : colorInputJson(component, material.sheenColor);
  const emissive = material.emissive === undefined || material.emissive === null ? null : colorInputJson(component, material.emissive as ColorInput3D);
  const attenuationColor =
    material.attenuationColor === undefined || material.attenuationColor === null
      ? null
      : colorInputJson(component, material.attenuationColor as ColorInput3D).slice(0, 3);
  return {
    color,
    metalness: optionalFinite(component, "material metalness", material.metalness),
    roughness: optionalFinite(component, "material roughness", material.roughness),
    clearcoat: optionalFinite(component, "material clearcoat", material.clearcoat),
    clearcoatRoughness: optionalFinite(component, "material clearcoatRoughness", material.clearcoatRoughness),
    sheen: optionalFinite(component, "material sheen", material.sheen),
    sheenColor: sheenColor === null ? null : sheenColor.slice(0, 3),
    sheenRoughness: optionalFinite(component, "material sheenRoughness", material.sheenRoughness),
    toonSteps: optionalFinite(component, "material toonSteps", material.toonSteps),
    transmission: optionalFinite(component, "material transmission", material.transmission),
    ior: optionalFinite(component, "material ior", material.ior),
    thickness: optionalFinite(component, "material thickness", material.thickness),
    attenuationColor,
    attenuationDistance:
      material.attenuationDistance === "infinity" ? "infinity" : optionalFinite(component, "material attenuationDistance", material.attenuationDistance),
    anisotropy: optionalFinite(component, "material anisotropy", material.anisotropy),
    anisotropyRotation: optionalFinite(component, "material anisotropyRotation", material.anisotropyRotation),
    iridescence: optionalFinite(component, "material iridescence", material.iridescence),
    iridescenceIor: optionalFinite(component, "material iridescenceIor", material.iridescenceIor),
    iridescenceThickness: optionalFinite(component, "material iridescenceThickness", material.iridescenceThickness),
    emissive: emissive === null ? null : emissive.slice(0, 3),
    opacity: optionalFinite(component, "material opacity", material.opacity),
    wireframe: material.wireframe ?? false,
    flatShading: material.flatShading ?? false,
    doubleSided: material.doubleSided ?? false,
    unlit: material.unlit ?? false,
    blending: material.blending ?? "normal",
    map: textureSourceJson(component, "material map", material.map),
    emissiveMap: textureSourceJson(component, "material emissiveMap", material.emissiveMap),
    normalMap: textureSourceJson(component, "material normalMap", material.normalMap),
    roughnessMap: textureSourceJson(component, "material roughnessMap", material.roughnessMap),
    metalRoughMap: textureSourceJson(component, "material metalRoughMap", material.metalRoughMap),
    aoMap: textureSourceJson(component, "material aoMap", material.aoMap),
    emissiveIntensity: optionalFinite(component, "material emissiveIntensity", material.emissiveIntensity),
    shadowCatcher: optionalFinite(component, "material shadowCatcher", material.shadowCatcher),
    clipPlane: clipPlaneJson(component, material.clipPlane),
    shader: shaderJson(component, material.shader),
  };
}

function shadowFlags(component: string, props: ShadowFlags3D): { castShadow: boolean; receiveShadow: boolean } {
  const flags = { castShadow: true, receiveShadow: true };
  for (const key of ["castShadow", "receiveShadow"] as const) {
    if (props[key] !== undefined) flags[key] = boolean(component, key, props[key]);
  }
  return flags;
}

function fogJson(component: string, fog: Fog3D | null | undefined): Record<string, unknown> | null {
  if (fog === undefined || fog === null) return null;
  if (typeof fog !== "object" || Array.isArray(fog)) {
    throw new Error(`${component}: fog must be an object`);
  }
  const color = colorInputJson(component, fog.color ?? "#ffffff").slice(0, 3);
  if (fog.type === "linear") {
    return { type: "linear", near: finite(component, "fog near", fog.near), far: finite(component, "fog far", fog.far), color };
  }
  if (fog.type === "exp2") return { type: "exp2", density: finite(component, "fog density", fog.density), color };
  if (fog.type === "height") {
    const density = finite(component, "fog density", fog.density);
    if (density < 0) throw new Error(`${component}: fog density must be 0 or more, got ${density}`);
    const baseY = optionalFinite(component, "fog baseY", fog.baseY) ?? 0;
    const falloff = optionalFinite(component, "fog falloff", fog.falloff) ?? 1;
    if (falloff <= 0) throw new Error(`${component}: fog falloff must be above 0, got ${falloff}`);
    return { type: "height", density, baseY, falloff, color };
  }
  throw new Error(`${component}: fog type must be "linear", "exp2" or "height", got ${String((fog as { type?: unknown }).type)}`);
}

function bloomJson(component: string, bloom: Bloom3D | undefined): Record<string, unknown> | null {
  if (bloom === undefined) return null;
  return {
    threshold: optionalFinite(component, "bloom threshold", bloom.threshold),
    intensity: optionalFinite(component, "bloom intensity", bloom.intensity),
    radius: optionalFinite(component, "bloom radius", bloom.radius),
  };
}

function ssaoJson(
  component: string,
  ssao: Ssao3D | boolean | null | undefined,
): Record<string, unknown> | boolean | null {
  if (ssao === undefined || ssao === null || ssao === false) return null;
  if (ssao === true) return true;
  if (typeof ssao !== "object" || Array.isArray(ssao)) {
    throw new Error(`${component}: ssao must be a boolean or an object`);
  }
  const radius = optionalFinite(component, "ssao radius", ssao.radius);
  if (radius !== null && radius <= 0) {
    throw new Error(`${component}: ssao radius must be above 0, got ${radius}`);
  }
  const intensity = optionalFinite(component, "ssao intensity", ssao.intensity);
  if (intensity !== null && intensity < 0) {
    throw new Error(`${component}: ssao intensity must be 0 or more, got ${intensity}`);
  }
  const bias = optionalFinite(component, "ssao bias", ssao.bias);
  if (bias !== null && bias < 0) {
    throw new Error(`${component}: ssao bias must be 0 or more, got ${bias}`);
  }
  return { radius, intensity, bias };
}

function dofJson(component: string, dof: Dof3D | null | undefined): Record<string, unknown> | null {
  if (dof === undefined || dof === null) return null;
  return {
    focusDistance: optionalFinite(component, "dof focusDistance", dof.focusDistance),
    aperture: optionalFinite(component, "dof aperture", dof.aperture),
    maxBlur: optionalFinite(component, "dof maxBlur", dof.maxBlur),
  };
}

function postJson(component: string, post: PostFx3D | null | undefined): Record<string, unknown> | null {
  if (post === undefined || post === null) return null;
  if (typeof post !== "object" || Array.isArray(post)) {
    throw new Error(`${component}: post must be an object`);
  }
  const grainSeed =
    post.grainSeed === undefined || post.grainSeed === null
      ? null
      : (() => {
          const seed = finite(component, "post grainSeed", post.grainSeed);
          if (!Number.isInteger(seed) || seed < 0 || seed > 4294967295) {
            throw new Error(`${component}: post grainSeed must be a whole number from 0 to 4294967295, got ${seed}`);
          }
          return seed;
        })();
  const lut =
    post.lut === undefined || post.lut === null
      ? null
      : (() => {
          if (typeof post.lut !== "string" || post.lut === "") {
            throw new Error(`${component}: post lut must be a non-empty string`);
          }
          return post.lut;
        })();
  const lutIntensity =
    post.lutIntensity === undefined || post.lutIntensity === null
      ? null
      : (() => {
          const intensity = finite(component, "post lutIntensity", post.lutIntensity);
          if (intensity < 0 || intensity > 1) {
            throw new Error(`${component}: post lutIntensity must be from 0 to 1, got ${intensity}`);
          }
          return intensity;
        })();
  return {
    vignette: optionalFinite(component, "post vignette", post.vignette),
    chromaticAberration: optionalFinite(component, "post chromaticAberration", post.chromaticAberration),
    saturation: optionalFinite(component, "post saturation", post.saturation),
    contrast: optionalFinite(component, "post contrast", post.contrast),
    grain: optionalFinite(component, "post grain", post.grain),
    grainSeed,
    lut,
    lutIntensity,
  };
}

function motionBlurConfig(
  component: string,
  raw: MotionBlur3D | null | undefined,
): { samples: number; shutterAngle: number } | null {
  if (raw === undefined || raw === null) return null;
  if (typeof raw !== "object" || Array.isArray(raw)) {
    throw new Error(`${component}: motionBlur must be an object`);
  }
  const samples = raw.samples === undefined ? 4 : finite(component, "motionBlur samples", raw.samples);
  if (!Number.isInteger(samples) || samples < 1 || samples > 16) {
    throw new Error(`${component}: motionBlur samples must be a whole number from 1 to 16, got ${samples}`);
  }
  const shutterAngle =
    raw.shutterAngle === undefined ? 180 : finite(component, "motionBlur shutterAngle", raw.shutterAngle);
  if (shutterAngle < 0 || shutterAngle > 360) {
    throw new Error(`${component}: motionBlur shutterAngle must be from 0 to 360, got ${shutterAngle}`);
  }
  return { samples, shutterAngle };
}

function collector(bump: () => void): { collector: Collector; emitters: Emit[] } {
  const emitters: Emit[] = [];
  return {
    collector: {
      add: (emit) => {
        emitters.push(emit);
        bump();
        return () => {
          const index = emitters.indexOf(emit);
          if (index === -1) return;
          emitters.splice(index, 1);
          bump();
        };
      },
      bump,
    },
    emitters,
  };
}

function requireParent(component: string, parent: Collector | null): Collector {
  if (parent === null) throw new Error(`${component} must be placed inside a Scene3D`);
  return parent;
}

const PREVIEW_MAX_SIDE = 960;
const PREVIEW_INLINE_LIMIT = 512 * 1024;
const PREVIEW_CACHE_LIMIT = 48;

export type Preview3dPaths = { entry: string; appDir: string; outDir: string };

type PreviewChild = {
  on: {
    (event: "stdout" | "stderr", handler: (text: string) => void): unknown;
    (event: "exit", handler: (result: { code: number | null; signal?: string | null; error?: string }) => void): unknown;
  };
  write: (text: string) => void;
  kill: () => void;
};

export type Preview3dTransport = {
  spawn: (paths: Preview3dPaths) => Promise<PreviewChild>;
  writeSceneFile: (path: string, content: string) => Promise<void>;
};

type PreviewRequest = {
  id: number;
  slotId: string;
  key: string;
  json: string;
  width: number;
  height: number;
  paths: Preview3dPaths;
  cancelled: boolean;
  onDone: (url: string) => void;
  onError: (message: string) => void;
};

export type Preview3dClient = {
  request: (
    slotId: string,
    json: string,
    width: number,
    height: number,
    paths: Preview3dPaths,
    onDone: (url: string) => void,
    onError: (message: string) => void,
  ) => void;
  cancel: (slotId: string) => void;
  dispose: () => void;
};

function stripLastSegment(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "");
  const cut = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  if (cut < 0) return "";
  if (cut === 0) return "/";
  return trimmed.slice(0, cut);
}

export function previewPathsFrom(raw: unknown): Preview3dPaths | null {
  if (typeof raw !== "object" || raw === null) return null;
  const record = raw as Record<string, unknown>;
  const entry = typeof record.entry === "string" && record.entry.length > 0 ? record.entry : null;
  if (entry === null) return null;
  const fontsDir = typeof record.fontsDir === "string" && record.fontsDir.length > 0 ? record.fontsDir : null;
  if (fontsDir !== null) {
    const stateDir = stripLastSegment(fontsDir);
    const appDir = stripLastSegment(stateDir);
    if (stateDir.length > 0 && appDir.length > 0) {
      return { entry, appDir, outDir: `${stateDir}/preview-3d` };
    }
  }
  const appDir = stripLastSegment(entry);
  if (appDir.length === 0) return null;
  const base = appDir === "/" ? "" : appDir;
  return { entry, appDir, outDir: `${base}/.supermotion/preview-3d` };
}

function utf8ByteLength(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i += 1;
      } else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}

function previewErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function isUnavailableError(error: unknown): boolean {
  const code = (error as { code?: unknown } | null)?.code;
  return code === "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM";
}

function defaultPreviewTransport(): Preview3dTransport {
  return {
    spawn: async (paths) => {
      const process = await import("process");
      return process.spawn(
        "supermotion",
        [
          "preview-3d",
          "--entry",
          paths.entry,
          "--out-dir",
          paths.outDir,
          "--max-side",
          String(PREVIEW_MAX_SIDE),
          "--renderer",
          "auto",
        ],
        { cwd: paths.appDir, stdin: "pipe", lines: true },
      ) as unknown as PreviewChild;
    },
    writeSceneFile: async (path, content) => {
      const fs = await import("fs/promises");
      const dir = stripLastSegment(path);
      if (dir.length > 0) await fs.mkdir(dir, { recursive: true });
      await fs.writeFile(path, content);
    },
  };
}

export function createPreview3dClient(transport: Preview3dTransport = defaultPreviewTransport()): Preview3dClient {
  const cache = new Map<string, string>();
  const pending = new Map<string, PreviewRequest>();
  let child: PreviewChild | null = null;
  let childPathsKey = "";
  let starting = false;
  let inFlight: PreviewRequest | null = null;
  let nextId = 1;
  let stderrTail = "";
  let permanentError: string | null = null;

  const cacheGet = (key: string): string | undefined => {
    const hit = cache.get(key);
    if (hit === undefined) return undefined;
    cache.delete(key);
    cache.set(key, hit);
    return hit;
  };

  const cacheSet = (key: string, url: string): void => {
    cache.delete(key);
    cache.set(key, url);
    while (cache.size > PREVIEW_CACHE_LIMIT) {
      const oldest = cache.keys().next().value;
      if (oldest === undefined) break;
      cache.delete(oldest);
    }
  };

  const failAll = (message: string): void => {
    const active = inFlight;
    inFlight = null;
    if (active !== null && !active.cancelled) active.onError(message);
    const queued = [...pending.values()];
    pending.clear();
    for (const item of queued) {
      if (!item.cancelled) item.onError(message);
    }
  };

  const resetChild = (): void => {
    if (child !== null) {
      try {
        child.kill();
      } catch {}
      child = null;
    }
    childPathsKey = "";
    stderrTail = "";
  };

  const handleStdout = (line: string): void => {
    if (inFlight === null) return;
    let reply: Record<string, unknown>;
    try {
      const parsed = JSON.parse(line);
      if (typeof parsed !== "object" || parsed === null) return;
      reply = parsed as Record<string, unknown>;
    } catch {
      return;
    }
    if (reply.id !== inFlight.id) return;
    const req = inFlight;
    inFlight = null;
    if (reply.ok === true && typeof reply.url === "string") {
      cacheSet(req.key, reply.url);
      if (!req.cancelled) req.onDone(reply.url);
    } else if (!req.cancelled) {
      const message = typeof reply.error === "string" ? reply.error : "Scene3D preview failed";
      req.onError(message);
    }
    pump();
  };

  const ensureChild = (paths: Preview3dPaths): void => {
    const key = `${paths.entry}\0${paths.appDir}\0${paths.outDir}`;
    if (child !== null && childPathsKey === key) return;
    if (starting) return;
    if (child !== null) resetChild();
    starting = true;
    stderrTail = "";
    void transport.spawn(paths).then(
      (spawned) => {
        starting = false;
        child = spawned;
        childPathsKey = key;
        spawned.on("stderr", (text) => {
          stderrTail = `${stderrTail}${text}\n`.slice(-1024);
        });
        spawned.on("stdout", handleStdout);
        spawned.on("exit", (result) => {
          if (child !== spawned) return;
          const tail = stderrTail.trim();
          child = null;
          childPathsKey = "";
          stderrTail = "";
          if (inFlight !== null || pending.size > 0) {
            const detail =
              tail || result.error || `supermotion preview-3d exited with code ${String(result.code)}`;
            failAll(`Scene3D preview unavailable: ${detail}`);
          }
        });
        pump();
      },
      (error: unknown) => {
        starting = false;
        const message = `Scene3D preview unavailable: ${previewErrorMessage(error)}`;
        if (isUnavailableError(error)) permanentError = message;
        failAll(message);
      },
    );
  };

  const dispatchRequest = (req: PreviewRequest, proc: PreviewChild): void => {
    const inline = JSON.stringify({ op: "render", id: req.id, width: req.width, height: req.height, scene: req.json });
    if (utf8ByteLength(inline) <= PREVIEW_INLINE_LIMIT) {
      try {
        proc.write(`${inline}\n`);
      } catch (error) {
        inFlight = null;
        if (!req.cancelled) req.onError(`Scene3D preview unavailable: ${previewErrorMessage(error)}`);
        resetChild();
        pump();
      }
      return;
    }
    const sceneFile = `${req.paths.outDir}/req-${req.id}.json`;
    void transport.writeSceneFile(sceneFile, req.json).then(
      () => {
        if (inFlight !== req || child !== proc) return;
        try {
          proc.write(`${JSON.stringify({ op: "render", id: req.id, width: req.width, height: req.height, sceneFile })}\n`);
        } catch (error) {
          inFlight = null;
          if (!req.cancelled) req.onError(`Scene3D preview unavailable: ${previewErrorMessage(error)}`);
          resetChild();
          pump();
        }
      },
      (error: unknown) => {
        if (inFlight !== req) return;
        inFlight = null;
        if (!req.cancelled) req.onError(`Scene3D preview failed: ${previewErrorMessage(error)}`);
        pump();
      },
    );
  };

  const pump = (): void => {
    if (inFlight !== null || pending.size === 0) return;
    const nextEntry = pending.entries().next().value;
    if (nextEntry === undefined) return;
    const [slotId, req] = nextEntry;
    pending.delete(slotId);
    if (permanentError !== null) {
      if (!req.cancelled) req.onError(permanentError);
      pump();
      return;
    }
    const reqKey = `${req.paths.entry}\0${req.paths.appDir}\0${req.paths.outDir}`;
    if (child === null || childPathsKey !== reqKey) {
      pending.set(slotId, req);
      ensureChild(req.paths);
      return;
    }
    inFlight = req;
    dispatchRequest(req, child);
  };

  return {
    request: (slotId, json, width, height, paths, onDone, onError) => {
      const key = `${width}x${height}:${json}`;
      const hit = cacheGet(key);
      if (hit !== undefined) {
        pending.delete(slotId);
        onDone(hit);
        return;
      }
      if (permanentError !== null) {
        onError(permanentError);
        return;
      }
      const req: PreviewRequest = {
        id: nextId++,
        slotId,
        key,
        json,
        width,
        height,
        paths,
        cancelled: false,
        onDone,
        onError,
      };
      pending.delete(slotId);
      pending.set(slotId, req);
      pump();
    },
    cancel: (slotId) => {
      pending.delete(slotId);
      if (inFlight !== null && inFlight.slotId === slotId) inFlight.cancelled = true;
    },
    dispose: () => {
      pending.clear();
      inFlight = null;
      resetChild();
    },
  };
}

let sharedPreviewClient: Preview3dClient | null = null;

function getPreviewClient(): Preview3dClient {
  if (sharedPreviewClient === null) sharedPreviewClient = createPreview3dClient();
  return sharedPreviewClient;
}

function createSceneDescriptor(props: Scene3DProps, emitters: Emit[], revision: () => number): () => string | string[] {
  const component = "Scene3D";
  let staticFields: string | null = null;
  const buildScene = (): string => {
    if (staticFields === null) {
      const environment = environmentValue(component, props.environment);
      const antialias = props.antialias ?? 2;
      if (antialias !== 1 && antialias !== 2 && antialias !== 4) {
        throw new Error(`${component}: antialias must be 1, 2 or 4, got ${antialias}`);
      }
      const background = backgroundValue(component, props.background);
      const envIntensity = finite(component, "envIntensity", props.envIntensity ?? 1);
      staticFields = `"background":${JSON.stringify(background)},"environment":${JSON.stringify(environment)},"envIntensity":${envIntensity},"shadows":${Boolean(props.shadows ?? false)},"antialias":${antialias},"toneMapping":${JSON.stringify(props.toneMapping ?? "aces")},"exposure":${finite(component, "exposure", props.exposure ?? 1)},"fog":${JSON.stringify(fogJson(component, props.fog))},"bloom":${JSON.stringify(bloomJson(component, props.bloom))}`;
    }
    const camera = read(props.camera);
    const camPos = vec3(component, "camera position", camera.position);
    const camTarget = vec3(component, "camera target", camera.target);
    const camUp = camera.up === undefined ? ([0, 1, 0] as Vec3) : vec3(component, "camera up", camera.up);
    const camFov = finite(component, "camera fov", camera.fov ?? 45);
    const camOrtho =
      camera.orthoHeight === undefined ? "" : `,"orthoHeight":${positive(component, "camera orthoHeight", camera.orthoHeight)}`;
    const camNear = finite(component, "camera near", camera.near ?? 0.1);
    const camFar = finite(component, "camera far", camera.far ?? 100);
    const envRotation =
      props.envRotation === undefined ? "" : `"envRotation":${finite(component, "envRotation", read(props.envRotation))},`;
    const backgroundRotation =
      props.backgroundRotation === undefined
        ? ""
        : `"backgroundRotation":${finite(component, "backgroundRotation", read(props.backgroundRotation))},`;
    const backgroundBlurriness =
      props.backgroundBlurriness === undefined
        ? ""
        : `"backgroundBlurriness":${unit(component, "backgroundBlurriness", read(props.backgroundBlurriness))},`;
    const ssao = `"ssao":${JSON.stringify(ssaoJson(component, read(props.ssao)))},`;
    const dof = props.dof === undefined ? "" : `"dof":${JSON.stringify(dofJson(component, read(props.dof)))},`;
    const post = props.post === undefined ? "" : `"post":${JSON.stringify(postJson(component, read(props.post)))},`;
    const lights: string[] = [];
    const objects: string[] = [];
    for (let i = 0; i < emitters.length; i++) emitters[i](IDENTITY, lights, objects);
    return `{"camera":{"position":${formatVec3(camPos)},"target":${formatVec3(camTarget)},"up":${formatVec3(camUp)},"fov":${camFov}${camOrtho},"near":${camNear},"far":${camFar}},${envRotation}${backgroundRotation}${backgroundBlurriness}${ssao}${dof}${post}${staticFields},"lights":[${lights.join(",")}],"objects":[${objects.join(",")}]}`;
  };
  return (): string | string[] => {
    void revision();
    const mb = motionBlurConfig(component, read(props.motionBlur));
    if (mb === null || mb.samples === 1 || mb.shutterAngle === 0) {
      return buildScene();
    }
    void rootFrame.frame();
    const shutter = mb.shutterAngle / 360;
    const subframes: string[] = [];
    let allEqual = true;
    for (let i = 0; i < mb.samples; i++) {
      const offset = ((i + 0.5) / mb.samples - 0.5) * shutter;
      const json = withSubframe(offset, buildScene);
      if (i > 0 && json !== subframes[0]) allEqual = false;
      subframes.push(json);
    }
    return allEqual ? subframes[0] : subframes;
  };
}

function previewScene3D(props: Scene3DProps, width: number, height: number, style: ViewStyle): JSX.Element {
  const revision = signal(0);
  let generation = 0;
  const bump = (): void => {
    generation += 1;
    revision.set(generation);
  };
  const { collector: root, emitters } = collector(bump);
  const description = computed(createSceneDescriptor(props, emitters, revision));
  const imageUrl = signal("");
  const error = signal<string | null>(null);
  const pathsReady = signal(0);
  const slotId = `s${++nextSceneSlot}`;
  let disposed = false;
  let checkedLatePaths = false;
  const client = getPreviewClient();
  cleanup(() => {
    disposed = true;
    client.cancel(slotId);
  });
  effect(() => {
    void pathsReady();
    let json: string;
    try {
      const raw = description();
      json = typeof raw === "string" ? raw : raw[Math.floor(raw.length / 2)];
    } catch (caught) {
      error.set(previewErrorMessage(caught));
      imageUrl.set("");
      return;
    }
    const paths = previewPathsFrom((globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths);
    if (paths === null) {
      if (!checkedLatePaths) {
        checkedLatePaths = true;
        // why: the dev host renders the window before the entry wrapper publishes __superMotionStudioPaths.
        queueMicrotask(() => {
          if (disposed) return;
          pathsReady.set(1);
        });
        return;
      }
      error.set("Scene3D preview needs supermotion preview (no entry path)");
      imageUrl.set("");
      return;
    }
    client.request(
      slotId,
      json,
      width,
      height,
      paths,
      (url) => {
        if (disposed) return;
        error.set(null);
        imageUrl.set(url);
      },
      (message) => {
        if (disposed) return;
        imageUrl.set("");
        error.set(message);
      },
    );
  });
  const fontSize = Math.max(12, Math.round(Math.min(width, height) * 0.045));
  const pad = Math.max(8, Math.round(Math.min(width, height) * 0.05));
  return (
    <Scene3DContext.Provider value={root}>
      {props.children}
      <View style={{ ...style, overflow: "hidden" }}>
        {() => {
          const message = error();
          if (message !== null) {
            return (
              <View
                testID="scene3d-preview-error"
                style={{
                  flex: 1,
                  backgroundColor: "#141016",
                  justifyContent: "center",
                  alignItems: "center",
                  padding: pad,
                }}
              >
                <Text style={{ color: "#fb7185", fontSize, textAlign: "center" }}>{message}</Text>
              </View>
            );
          }
          const url = imageUrl();
          if (url === "") {
            return (
              <View
                testID="scene3d-preview-loading"
                style={{ flex: 1, backgroundColor: "#0f141c", justifyContent: "center", alignItems: "center", padding: pad }}
              >
                <Text style={{ color: "#94a3b8", fontSize, textAlign: "center" }}>Rendering 3D preview…</Text>
              </View>
            );
          }
          return <Image testID="scene3d-preview-image" src={url} style={{ width, height, objectFit: "fill" }} />;
        }}
      </View>
    </Scene3DContext.Provider>
  );
}

export function Scene3D(props: Scene3DProps): JSX.Element {
  const component = "Scene3D";
  const width = integer(component, "width", props.width);
  const height = integer(component, "height", props.height);
  if (width < 1 || height < 1) throw new Error(`${component}: width and height must be at least 1`);
  const style: ViewStyle = { width, height };
  if (isPreview()) return previewScene3D(props, width, height, style);
  if (isLive()) return <View style={style} />;
  if (isAudioPass()) {
    const noop: Collector = { add: () => () => {}, bump: () => {} };
    return (
      <Scene3DContext.Provider value={noop}>
        {props.children}
        <View style={style} />
      </Scene3DContext.Provider>
    );
  }
  const revision = signal(0);
  let generation = 0;
  const bump = (): void => {
    generation += 1;
    revision.set(generation);
  };
  const { collector: root, emitters } = collector(bump);
  const description = computed(createSceneDescriptor(props, emitters, revision));
  const source = signal("");
  const slotId = `s${++nextSceneSlot}`;
  let rev = 0;
  let lastKey = "";
  cleanup(() => send("supermotion:three-scene-drop", { id: slotId }));
  effect(() => {
    const payload = description();
    const key = typeof payload === "string" ? payload : payload.join("\0");
    if (key !== lastKey) {
      lastKey = key;
      rev += 1;
      if (typeof payload === "string") {
        send("supermotion:three-scene", { id: slotId, scene: payload });
      } else {
        send("supermotion:three-scene", { id: slotId, scenes: payload });
      }
      source.set(`asset:/.supermotion-3d/${slotId}_${rev}/${width}x${height}`);
    }
  });
  return (
    <Scene3DContext.Provider value={root}>
      {props.children}
      <Image src={source()} style={style} />
    </Scene3DContext.Provider>
  );
}

export function Mesh(props: MeshProps): null {
  const component = "Mesh";
  const parent = requireParent(component, Scene3DContext());
  const dynamicTransform = hasDynamicLocal(props);
  const dynamicMaterial = typeof props.material === "function";
  const dynamicInstances = typeof props.instances === "function";
  const dynamicAnimation = typeof props.animationTime === "function";
  let initialized = false;
  let staticPrefix = "";
  let staticSuffix = "";
  let staticMaterialJson = "";
  let staticInstancesJson = "null";
  let staticAnimationJson = "";
  let staticLocal: Matrix = IDENTITY;
  let cachedWorld: Matrix | null = null;
  let cachedJson = "";
  const remove = parent.add((world, _lights, objects) => {
    if (!initialized) {
      const geometry = props.geometry;
      const src = props.src;
      if ((geometry !== undefined) === (src !== undefined)) {
        throw new Error(`${component}: give exactly one of geometry or src`);
      }
      if (geometry !== undefined && !GEOMETRIES.includes(geometry)) {
        throw new Error(`${component}: unknown geometry "${geometry}"; use one of ${GEOMETRIES.join(", ")}`);
      }
      const args = (props.args ?? []).map((value) => finite(component, "args", value));
      const flags = shadowFlags(component, props);
      const colors = colorListJson(component, "colors", props.colors);
      staticPrefix = `{"kind":${src !== undefined ? '"model"' : '"mesh"'},"component":"Mesh","geometry":${JSON.stringify(geometry ?? null)},"args":${JSON.stringify(args)},"src":${JSON.stringify(src ?? null)},"colors":${JSON.stringify(colors)},"matrix":`;
      staticSuffix = `,"castShadow":${flags.castShadow},"receiveShadow":${flags.receiveShadow}}`;
      if (!dynamicMaterial) staticMaterialJson = JSON.stringify(materialJson(component, props.material as Material3D | undefined));
      if (!dynamicInstances) staticInstancesJson = JSON.stringify(instancesJson(component, props.instances as Instances3D | undefined));
      if (!dynamicTransform) staticLocal = localMatrix(component, props);
      if (!dynamicAnimation) {
        staticAnimationJson = animationJson(
          component,
          props.animation,
          props.animationTime as number | undefined,
          props.animationLoop,
        );
      }
      initialized = true;
    }
    if (!dynamicTransform && !dynamicMaterial && !dynamicInstances && !dynamicAnimation) {
      if (world !== cachedWorld) {
        cachedWorld = world;
        cachedJson = `${staticPrefix}${formatMatrix(multiply(world, staticLocal))},"instances":${staticInstancesJson},"material":${staticMaterialJson}${staticAnimationJson}${staticSuffix}`;
      }
      objects.push(cachedJson);
      return;
    }
    const local = dynamicTransform ? localMatrix(component, props) : staticLocal;
    const matrix = multiply(world, local);
    const matJson = dynamicMaterial ? JSON.stringify(materialJson(component, read(props.material))) : staticMaterialJson;
    const instJson = dynamicInstances ? JSON.stringify(instancesJson(component, read(props.instances))) : staticInstancesJson;
    const animJson = dynamicAnimation
      ? animationJson(component, props.animation, read(props.animationTime as () => number), props.animationLoop)
      : staticAnimationJson;
    objects.push(`${staticPrefix}${formatMatrix(matrix)},"instances":${instJson},"material":${matJson}${animJson}${staticSuffix}`);
  });
  cleanup(remove);
  return null;
}

export function Lathe3D(props: Lathe3DProps): null {
  const component = "Lathe3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const pts = read(props.points).map((p) => vec2(component, "points", p));
    const colors = props.colors === undefined ? null : colorListJson(component, "colors", read(props.colors));
    objects.push(
      JSON.stringify({
        kind: "lathe",
        component,
        points: pts,
        segments: props.segments === undefined ? null : integer(component, "segments", props.segments),
        phiStart: optionalFinite(component, "phiStart", props.phiStart),
        phiLength: props.phiLength === undefined ? null : positive(component, "phiLength", props.phiLength),
        colors,
        instances: instancesJson(component, props.instances === undefined ? undefined : read(props.instances)),
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, props.material === undefined ? undefined : read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Ring3D(props: Ring3DProps): null {
  const component = "Ring3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    objects.push(
      JSON.stringify({
        kind: "ring",
        component,
        innerRadius: optionalFinite(component, "innerRadius", props.innerRadius),
        outerRadius: props.outerRadius === undefined ? null : positive(component, "outerRadius", props.outerRadius),
        segments: props.segments === undefined ? null : integer(component, "segments", props.segments),
        instances: instancesJson(component, props.instances === undefined ? undefined : read(props.instances)),
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, props.material === undefined ? undefined : read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Polygon3D(props: Polygon3DProps): null {
  const component = "Polygon3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const pts = read(props.points).map((p) => vec2(component, "points", p));
    objects.push(
      JSON.stringify({
        kind: "polygon",
        component,
        points: pts,
        instances: instancesJson(component, props.instances === undefined ? undefined : read(props.instances)),
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, props.material === undefined ? undefined : read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Tube3D(props: Tube3DProps): null {
  const component = "Tube3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const path = read(props.path).map((p) => vec3(component, "path", p));
    objects.push(
      JSON.stringify({
        kind: "tube",
        component,
        path,
        radius: positive(component, "radius", props.radius),
        tubularSegments: props.tubularSegments === undefined ? null : integer(component, "tubularSegments", props.tubularSegments),
        radialSegments: props.radialSegments === undefined ? null : integer(component, "radialSegments", props.radialSegments),
        closed: props.closed ?? false,
        instances: instancesJson(component, props.instances === undefined ? undefined : read(props.instances)),
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, props.material === undefined ? undefined : read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Extrude3D(props: Extrude3DProps): null {
  const component = "Extrude3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const contours = read(props.contours).map((ring) => ring.flatMap((p) => vec2(component, "contours", p)));
    objects.push(
      JSON.stringify({
        kind: "extrude",
        component,
        contours,
        depth: positive(component, "depth", props.depth),
        bevelSize: optionalFinite(component, "bevelSize", props.bevelSize),
        bevelSegments: props.bevelSegments === undefined ? null : integer(component, "bevelSegments", props.bevelSegments),
        instances: instancesJson(component, props.instances === undefined ? undefined : read(props.instances)),
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, props.material === undefined ? undefined : read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function CustomMesh3D(props: CustomMesh3DProps): null {
  const component = "CustomMesh3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const positions = read(props.positions).map((p) => vec3(component, "positions", p));
    const indices = props.indices === undefined ? null : read(props.indices).map((i) => integer(component, "indices", i));
    const normals = props.normals === undefined ? null : read(props.normals).map((n) => vec3(component, "normals", n));
    const uvs = props.uvs === undefined ? null : read(props.uvs).map((u) => vec2(component, "uvs", u));
    const colors = props.colors === undefined ? null : colorListJson(component, "colors", read(props.colors));
    objects.push(
      JSON.stringify({
        kind: "custom",
        component,
        positions,
        indices,
        normals,
        uvs,
        colors,
        instances: instancesJson(component, props.instances === undefined ? undefined : read(props.instances)),
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, props.material === undefined ? undefined : read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Group3D(props: GroupProps): JSX.Element {
  const parent = requireParent("Group3D", Scene3DContext());
  const { collector: inner, emitters } = collector(parent.bump);
  const dynamicTransform = hasDynamicLocal(props);
  let staticLocal: Matrix | null = null;
  let cachedWorld: Matrix | null = null;
  let cachedMatrix: Matrix = IDENTITY;
  const remove = parent.add((world, lights, objects) => {
    let matrix: Matrix;
    if (dynamicTransform) {
      matrix = multiply(world, localMatrix("Group3D", props));
    } else {
      if (staticLocal === null) staticLocal = localMatrix("Group3D", props);
      if (world !== cachedWorld) {
        cachedWorld = world;
        cachedMatrix = multiply(world, staticLocal);
      }
      matrix = cachedMatrix;
    }
    for (let i = 0; i < emitters.length; i++) emitters[i](matrix, lights, objects);
  });
  cleanup(remove);
  return <Scene3DContext.Provider value={inner}>{props.children}</Scene3DContext.Provider>;
}

export function Light(props: LightProps): null {
  const component = "Light";
  const parent = requireParent(component, Scene3DContext());
  const isRectArea = props.type === "rectArea";
  const dynamicPosition = typeof props.position === "function";
  const dynamicTarget = typeof props.target === "function";
  const dynamicWidth = typeof props.width === "function";
  const dynamicHeight = typeof props.height === "function";
  const dynamic = dynamicPosition || dynamicTarget || (isRectArea && (dynamicWidth || dynamicHeight));
  let initialized = false;
  let staticPrefix = "";
  let staticSuffix = "";
  let staticPos: Vec3 = [0, 5, 0];
  let staticTarget: Vec3 = [0, 0, 0];
  let staticWidth = 1;
  let staticHeight = 1;
  let cachedWorld: Matrix | null = null;
  let cachedJson = "";
  const remove = parent.add((world, lights) => {
    if (!initialized) {
      if (!LIGHT_TYPES.includes(props.type)) throw new Error(`${component}: unknown type "${props.type}"`);
      const color = colorJson(component, props.color ?? "#ffffff").slice(0, 3);
      const intensity = finite(component, "intensity", props.intensity ?? 1);
      const cone = finite(component, "angle", props.angle ?? 30);
      const groundColor = props.groundColor === undefined ? null : colorJson(component, props.groundColor).slice(0, 3);
      const shadowMapSize = props.shadowMapSize === undefined ? null : integer(component, "shadowMapSize", props.shadowMapSize);
      const shadowSoftness = optionalFinite(component, "shadowSoftness", props.shadowSoftness);
      const shadowStrength = optionalFinite(component, "shadowStrength", props.shadowStrength);
      const shadowRadius = optionalFinite(component, "shadowRadius", props.shadowRadius);
      if (shadowRadius !== null && shadowRadius < 0) {
        throw new Error(`${component}: shadowRadius must be 0 or above, got ${shadowRadius}`);
      }
      const shadowBounds = optionalFinite(component, "shadowBounds", props.shadowBounds);
      const castShadow = props.castShadow === undefined ? null : boolean(component, "castShadow", props.castShadow);
      if (isRectArea && !dynamicWidth) staticWidth = positive(component, "width", props.width === undefined ? 1 : (props.width as number));
      if (isRectArea && !dynamicHeight) staticHeight = positive(component, "height", props.height === undefined ? 1 : (props.height as number));
      const rectStatic = isRectArea && !dynamicWidth && !dynamicHeight ? `,"width":${staticWidth},"height":${staticHeight}` : "";
      staticPrefix = `{"type":${JSON.stringify(props.type)},"color":${JSON.stringify(color)},"groundColor":${JSON.stringify(groundColor)},"intensity":${intensity},"position":`;
      staticSuffix = `${rectStatic},"cone":${cone},"shadowMapSize":${JSON.stringify(shadowMapSize)},"shadowSoftness":${JSON.stringify(shadowSoftness)},"shadowStrength":${JSON.stringify(shadowStrength)},"shadowRadius":${JSON.stringify(shadowRadius)},"shadowBounds":${JSON.stringify(shadowBounds)},"castShadow":${JSON.stringify(castShadow)}}`;
      const defaultPos: Vec3 = props.type === "hemisphere" ? [0, 1, 0] : [0, 5, 0];
      if (!dynamicPosition) staticPos = props.position === undefined ? defaultPos : vec3(component, "position", props.position);
      if (!dynamicTarget) staticTarget = props.target === undefined ? [0, 0, 0] : vec3(component, "target", props.target);
      initialized = true;
    }
    if (!dynamic) {
      if (world !== cachedWorld) {
        cachedWorld = world;
        const pos = world === IDENTITY ? staticPos : transformPoint(world, staticPos);
        const tgt = world === IDENTITY ? staticTarget : transformPoint(world, staticTarget);
        if (isRectArea && Math.hypot(tgt[0] - pos[0], tgt[1] - pos[1], tgt[2] - pos[2]) < 1e-6) {
          throw new Error(`${component}: rectArea position and target must not coincide`);
        }
        cachedJson = `${staticPrefix}${formatVec3(pos)},"target":${formatVec3(tgt)}${staticSuffix}`;
      }
      lights.push(cachedJson);
      return;
    }
    const pos = dynamicPosition ? vec3(component, "position", read(props.position)) : staticPos;
    const tgt = dynamicTarget ? vec3(component, "target", read(props.target)) : staticTarget;
    const wPos = world === IDENTITY ? pos : transformPoint(world, pos);
    const wTgt = world === IDENTITY ? tgt : transformPoint(world, tgt);
    if (isRectArea && Math.hypot(wTgt[0] - wPos[0], wTgt[1] - wPos[1], wTgt[2] - wPos[2]) < 1e-6) {
      throw new Error(`${component}: rectArea position and target must not coincide`);
    }
    const rectDynamic =
      isRectArea && (dynamicWidth || dynamicHeight)
        ? `,"width":${dynamicWidth ? positive(component, "width", read(props.width) ?? 1) : staticWidth},"height":${dynamicHeight ? positive(component, "height", read(props.height) ?? 1) : staticHeight}`
        : "";
    lights.push(`${staticPrefix}${formatVec3(wPos)},"target":${formatVec3(wTgt)}${rectDynamic}${staticSuffix}`);
  });
  cleanup(remove);
  return null;
}

export function Surface3D(props: Surface3DProps): null {
  const component = "Surface3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const steps = props.steps ?? 32;
    if (!Number.isInteger(steps) || steps < 1 || steps > 256) {
      throw new Error(`${component}: steps must be a whole number from 1 to 256, got ${steps}`);
    }
    const [u0, u1] = props.u ?? [0, 1];
    const [v0, v1] = props.v ?? [0, 1];
    finite(component, "u", u0);
    finite(component, "u", u1);
    finite(component, "v", v0);
    finite(component, "v", v1);
    const points: number[] = [];
    for (let row = 0; row <= steps; row++) {
      for (let column = 0; column <= steps; column++) {
        const u = u0 + ((u1 - u0) * column) / steps;
        const v = v0 + ((v1 - v0) * row) / steps;
        const p = vec3(component, "fn result", props.fn(u, v));
        points.push(p[0], p[1], p[2]);
      }
    }
    objects.push(
      JSON.stringify({
        kind: "surface",
        component,
        columns: steps + 1,
        rows: steps + 1,
        points,
        colorBy: props.colorBy ?? "none",
        matrix: multiply(world, localMatrix(component, props)),
        material: materialJson(component, read(props.material)),
        ...shadowFlags(component, props),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Line3D(props: Line3DProps): null {
  const component = "Line3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const points = read(props.points);
    if (!Array.isArray(points) || points.length < 2) throw new Error(`${component}: points needs at least two points`);
    objects.push(
      JSON.stringify({
        kind: "line",
        component,
        points: points.flatMap((point) => vec3(component, "point", point)),
        width: positive(component, "width", props.width ?? 0.05),
        color: colorJson(component, props.color ?? "#ffffff"),
        matrix: multiply(world, localMatrix(component, props)),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function GridHelper3D(props: GridHelper3DProps): JSX.Element {
  const component = "GridHelper3D";
  requireParent(component, Scene3DContext());
  const size = positive(component, "size", props.size ?? 10);
  const divisions = props.divisions ?? 10;
  if (!Number.isInteger(divisions) || divisions < 1 || divisions > 200) {
    throw new Error(`${component}: divisions must be a whole number from 1 to 200, got ${divisions}`);
  }
  const lineWidth = positive(component, "lineWidth", props.lineWidth ?? 0.02);
  const colorCenter = props.colorCenter ?? "#64748b";
  const colorGrid = props.colorGrid ?? "#334155";
  parseColor(colorCenter, component);
  parseColor(colorGrid, component);
  const half = size * 0.5;
  const step = size / divisions;
  const centerIndex = divisions % 2 === 0 ? divisions / 2 : -1;
  const lines: JSX.Element[] = [];
  for (let i = 0; i <= divisions; i++) {
    const coord = -half + i * step;
    const color = i === centerIndex ? colorCenter : colorGrid;
    lines.push(
      <Line3D points={[[-half, 0, coord], [half, 0, coord]]} width={lineWidth} color={color} />,
      <Line3D points={[[coord, 0, -half], [coord, 0, half]]} width={lineWidth} color={color} />,
    );
  }
  return (
    <Group3D position={props.position} rotation={props.rotation} scale={props.scale}>
      {lines}
    </Group3D>
  );
}

export function AxesHelper3D(props: AxesHelper3DProps): JSX.Element {
  const component = "AxesHelper3D";
  requireParent(component, Scene3DContext());
  const size = positive(component, "size", props.size ?? 1);
  const lineWidth = positive(component, "lineWidth", props.lineWidth ?? 0.03);
  return (
    <Group3D position={props.position} rotation={props.rotation} scale={props.scale}>
      <Line3D points={[[0, 0, 0], [size, 0, 0]]} width={lineWidth} color="#ef4444" />
      <Line3D points={[[0, 0, 0], [0, size, 0]]} width={lineWidth} color="#22c55e" />
      <Line3D points={[[0, 0, 0], [0, 0, size]]} width={lineWidth} color="#3b82f6" />
    </Group3D>
  );
}

export function Points3D(props: Points3DProps): null {
  const component = "Points3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const rawPositions = read(props.positions);
    if (!Array.isArray(rawPositions)) throw new Error(`${component}: positions must be an array`);
    const positions = rawPositions.flatMap((point) => vec3(component, "positions", point));
    const count = rawPositions.length;
    const rawColors = props.colors === undefined ? undefined : read(props.colors);
    const colors = rawColors === undefined || rawColors === null ? null : colorListJson(component, "colors", rawColors);
    if (colors !== null && colors.length > 0 && colors.length !== count) {
      throw new Error(`${component}: colors length ${colors.length} must match positions length ${count}`);
    }
    const rawSizes = props.sizes === undefined ? undefined : read(props.sizes);
    let sizes: number[] | null = null;
    if (rawSizes !== undefined && rawSizes !== null) {
      if (!Array.isArray(rawSizes)) throw new Error(`${component}: sizes must be an array of numbers`);
      sizes = rawSizes.map((s) => {
        const value = finite(component, "sizes", s);
        if (value < 0) throw new Error(`${component}: sizes must be 0 or above, got ${value}`);
        return value;
      });
      if (sizes.length > 0 && sizes.length !== count) {
        throw new Error(`${component}: sizes length ${sizes.length} must match positions length ${count}`);
      }
    }
    const size = props.size === undefined ? 0.1 : positive(component, "size", read(props.size));
    const appearance = billboardAppearance(component, props);
    objects.push(
      JSON.stringify({
        kind: "points",
        component,
        positions,
        colors,
        sizes,
        size,
        ...appearance,
        matrix: multiply(world, localMatrix(component, props)),
      }),
    );
  });
  cleanup(remove);
  return null;
}

function spriteSize(component: string, raw: number | Vec2): Vec2 {
  if (typeof raw === "number") {
    const side = positive(component, "size", raw);
    return [side, side];
  }
  const pair = vec2(component, "size", raw);
  return [positive(component, "size", pair[0]), positive(component, "size", pair[1])];
}

function billboardAppearance(
  component: string,
  props: { color?: Value<ColorInput3D>; opacity?: Value<number>; sizeAttenuation?: boolean; blending?: Blending3D; map?: TextureSource3D },
) {
  const color = props.color === undefined ? [1, 1, 1, 1] : colorInputJson(component, read(props.color));
  const opacity = props.opacity === undefined ? 1 : finite(component, "opacity", read(props.opacity));
  if (opacity < 0 || opacity > 1) {
    throw new Error(`${component}: opacity must be from 0 to 1, got ${opacity}`);
  }
  const sizeAttenuation = props.sizeAttenuation ?? true;
  if (typeof sizeAttenuation !== "boolean") {
    throw new Error(`${component}: sizeAttenuation must be true or false, got ${String(sizeAttenuation)}`);
  }
  const blending = props.blending ?? "normal";
  if (blending !== "normal" && blending !== "additive") {
    throw new Error(`${component}: blending must be normal or additive, not ${String(blending)}`);
  }
  const map = textureSourceJson(component, "map", props.map);
  return { color, opacity, sizeAttenuation, blending, map };
}

export function Sprite3D(props: Sprite3DProps): null {
  const component = "Sprite3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const size: Vec2 = props.size === undefined ? [1, 1] : spriteSize(component, read(props.size));
    const center = props.center === undefined ? [0.5, 0.5] : vec2(component, "center", props.center);
    const rotation =
      props.rotation === undefined ? 0 : (finite(component, "rotation", read(props.rotation)) * Math.PI) / 180;
    const depthTest = props.depthTest ?? true;
    if (typeof depthTest !== "boolean") {
      throw new Error(`${component}: depthTest must be true or false, got ${String(depthTest)}`);
    }
    const appearance = billboardAppearance(component, props);
    objects.push(
      JSON.stringify({
        kind: "sprite",
        component,
        size,
        center,
        rotation,
        ...appearance,
        depthTest,
        matrix: multiply(world, localMatrix(component, { position: props.position, scale: props.scale })),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Reflector3D(props: Reflector3DProps): null {
  const component = "Reflector3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const width = positive(component, "width", props.width === undefined ? 10 : read(props.width));
    const depth = positive(component, "depth", props.depth === undefined ? 10 : read(props.depth));
    const color = props.color === undefined ? [1, 1, 1] : colorInputJson(component, read(props.color)).slice(0, 3);
    if (color[0] < 0 || color[1] < 0 || color[2] < 0) {
      throw new Error(`${component}: color must be finite and non-negative`);
    }
    const unitProp = (name: string, raw: Value<number> | undefined, fallback: number): number => {
      const value = raw === undefined ? fallback : finite(component, name, read(raw));
      if (value < 0 || value > 1) {
        throw new Error(`${component}: ${name} must be from 0 to 1, got ${value}`);
      }
      return value;
    };
    const reflectivity = unitProp("reflectivity", props.reflectivity, 0.6);
    const fresnel = unitProp("fresnel", props.fresnel, 0.5);
    const roughness = unitProp("roughness", props.roughness, 0);
    objects.push(
      JSON.stringify({
        kind: "reflector",
        component,
        width,
        depth,
        color,
        reflectivity,
        fresnel,
        roughness,
        matrix: multiply(world, localMatrix(component, props)),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Edges3D(props: Edges3DProps): null {
  const component = "Edges3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world, _lights, objects) => {
    const geometry = props.geometry;
    const src = props.src;
    if ((geometry !== undefined) === (src !== undefined)) {
      throw new Error(`${component}: give exactly one of geometry or src`);
    }
    if (geometry !== undefined && !GEOMETRIES.includes(geometry)) {
      throw new Error(`${component}: unknown geometry "${geometry}"; use one of ${GEOMETRIES.join(", ")}`);
    }
    const args = (props.args ?? []).map((value) => finite(component, "args", value));
    const threshold = props.threshold === undefined ? 15 : finite(component, "threshold", read(props.threshold));
    if (threshold < 0 || threshold > 180) {
      throw new Error(`${component}: threshold must be from 0 to 180, got ${threshold}`);
    }
    const width = positive(component, "width", props.width === undefined ? 0.02 : read(props.width));
    const color = props.color === undefined ? [1, 1, 1, 1] : colorInputJson(component, read(props.color));
    const opacity = props.opacity === undefined ? 1 : finite(component, "opacity", read(props.opacity));
    if (opacity < 0 || opacity > 1) {
      throw new Error(`${component}: opacity must be from 0 to 1, got ${opacity}`);
    }
    objects.push(
      JSON.stringify({
        kind: "edges",
        component,
        geometry: geometry ?? null,
        args,
        src: src ?? null,
        threshold,
        width,
        color,
        opacity,
        matrix: multiply(world, localMatrix(component, props)),
      }),
    );
  });
  cleanup(remove);
  return null;
}

export function Text3D(props: Text3DProps): null {
  const component = "Text3D";
  const parent = requireParent(component, Scene3DContext());
  const dynamicText =
    typeof props.children === "function" ||
    typeof props.font === "function" ||
    typeof props.fontFamily === "function" ||
    typeof props.fontPath === "function" ||
    typeof props.fontSrc === "function" ||
    typeof props.fontData === "function";
  const dynamicTransform = hasDynamicLocal(props);
  const dynamicMaterial = typeof props.material === "function";
  let initialized = false;
  let depth = 0.2;
  let fontWeight = 700;
  let align: TextAlign3D = "center";
  let size = 1;
  let lineHeight = 1.25;
  let bevelSize: number | null = null;
  let bevelSegments: number | null = null;
  let castShadow = true;
  let receiveShadow = true;
  let staticSuffix = "";
  let staticMaterialJson = "";
  let staticLocal: Matrix = IDENTITY;
  let staticOutlineAccessor: (() => TextOutline | null) | null = null;
  let cachedWorld: Matrix | null = null;
  let cachedOutline = "";
  let cachedJson = "";
  const buildKitArgs = (): Record<string, unknown> => {
    const received: unknown = props.children === undefined ? "" : read(props.children);
    if (typeof received !== "string") {
      const parts = Array.isArray(received) ? received.map(unwrapChild) : received;
      throw new Error(`${component}: children must be one string, got ${JSON.stringify(parts)}; pass mixed text as one string, such as {"Score " + score}`);
    }
    const fontFamily =
      props.fontFamily !== undefined ? read(props.fontFamily) : props.font !== undefined ? read(props.font) : undefined;
    const fontPath = props.fontPath !== undefined ? read(props.fontPath) : undefined;
    const fontSrc = props.fontSrc !== undefined ? read(props.fontSrc) : undefined;
    const fontData = props.fontData !== undefined ? read(props.fontData) : undefined;
    const kitArgs: Record<string, unknown> = {
      text: received,
      fontWeight,
      size,
      lineHeight,
      align,
    };
    if (fontFamily !== undefined) kitArgs.fontFamily = fontFamily;
    else if (fontPath === undefined && fontSrc === undefined && fontData === undefined) kitArgs.fontFamily = "Inter";
    if (fontPath !== undefined) kitArgs.fontPath = fontPath;
    if (fontSrc !== undefined) kitArgs.fontSrc = fontSrc;
    if (fontData !== undefined) kitArgs.fontData = fontData;
    return kitArgs;
  };
  const remove = parent.add((world, _lights, objects) => {
    if (!initialized) {
      fontWeight = props.fontWeight ?? 700;
      if (!Number.isInteger(fontWeight) || fontWeight < 1 || fontWeight > 1000) {
        throw new Error(`${component}: fontWeight must be a whole number from 1 to 1000, got ${fontWeight}`);
      }
      align = props.align ?? "center";
      if (!ALIGNS.includes(align)) throw new Error(`${component}: align must be left, center or right, got ${align}`);
      size = positive(component, "size", props.size ?? 1);
      depth = positive(component, "depth", props.depth ?? 0.2);
      bevelSize = optionalFinite(component, "bevelSize", props.bevelSize);
      bevelSegments = props.bevelSegments === undefined ? null : integer(component, "bevelSegments", props.bevelSegments);
      lineHeight = positive(component, "lineHeight", props.lineHeight ?? 1.25);
      const flags = shadowFlags(component, props);
      castShadow = flags.castShadow;
      receiveShadow = flags.receiveShadow;
      staticSuffix = `,"bevelSize":${JSON.stringify(bevelSize)},"bevelSegments":${JSON.stringify(bevelSegments)},"castShadow":${castShadow},"receiveShadow":${receiveShadow}}`;
      if (!dynamicMaterial) staticMaterialJson = JSON.stringify(materialJson(component, props.material as Material3D | undefined));
      if (!dynamicTransform) staticLocal = localMatrix(component, props);
      if (!dynamicText && !isPreview()) staticOutlineAccessor = useKit<TextOutline | null>("three-text", buildKitArgs(), null);
      initialized = true;
    }
    if (isPreview()) {
      const kitArgs = buildKitArgs();
      const local = dynamicTransform ? localMatrix(component, props) : staticLocal;
      const matrix = multiply(world, local);
      const matJson = dynamicMaterial ? JSON.stringify(materialJson(component, read(props.material))) : staticMaterialJson;
      objects.push(
        `{"kind":"text","component":"Text3D","text":${JSON.stringify(kitArgs.text)},"fontFamily":${JSON.stringify(kitArgs.fontFamily ?? null)},"fontWeight":${fontWeight},"fontPath":${JSON.stringify(kitArgs.fontPath ?? null)},"fontSrc":${JSON.stringify(kitArgs.fontSrc ?? null)},"fontData":${JSON.stringify(kitArgs.fontData ?? null)},"size":${size},"depth":${depth},"lineHeight":${lineHeight},"align":${JSON.stringify(align)},"matrix":${formatMatrix(matrix)},"material":${matJson}${staticSuffix}`,
      );
      return;
    }
    const outline =
      staticOutlineAccessor !== null
        ? staticOutlineAccessor()
        : useKit<TextOutline | null>("three-text", buildKitArgs(), null)();
    if (outline === null || outline.count === 0) return;
    if (!dynamicTransform && !dynamicMaterial) {
      if (world !== cachedWorld || outline.outline !== cachedOutline) {
        cachedWorld = world;
        cachedOutline = outline.outline;
        cachedJson = `{"kind":"extrude","component":"Text3D","outline":${JSON.stringify(outline.outline)},"depth":${depth},"matrix":${formatMatrix(multiply(world, staticLocal))},"material":${staticMaterialJson}${staticSuffix}`;
      }
      objects.push(cachedJson);
      return;
    }
    const local = dynamicTransform ? localMatrix(component, props) : staticLocal;
    const matrix = multiply(world, local);
    const matJson = dynamicMaterial ? JSON.stringify(materialJson(component, read(props.material))) : staticMaterialJson;
    objects.push(
      `{"kind":"extrude","component":"Text3D","outline":${JSON.stringify(outline.outline)},"depth":${depth},"matrix":${formatMatrix(matrix)},"material":${matJson}${staticSuffix}`,
    );
  });
  cleanup(remove);
  return null;
}

export function projectToScreen(
  point: Vec3,
  options: { camera: Camera3D; width: number; height: number },
): ScreenPoint {
  const component = "projectToScreen";
  const camera = options.camera;
  const eye = vec3(component, "camera position", camera.position);
  const target = vec3(component, "camera target", camera.target);
  const forward = normalize(sub(target, eye), "projectToScreen: the camera position and target must differ");
  const requested = camera.up === undefined ? [0, 1, 0] : vec3(component, "camera up", camera.up);
  const up = cameraUp(forward, normalize(requested as Vec3, "projectToScreen: the camera up must not be zero"));
  const right = normalize(cross(forward, up), "projectToScreen: the camera up must not be zero");
  const upward = cross(right, forward);
  const offset = sub(vec3(component, "point", point), eye);
  const x = dot(offset, right);
  const y = dot(offset, upward);
  const z = dot(offset, forward);
  const aspect = options.width / options.height;
  const near = camera.near ?? 0.1;
  const far = camera.far ?? 100;
  if (camera.orthoHeight !== undefined) {
    const orthoHeight = positive(component, "camera orthoHeight", camera.orthoHeight);
    const halfH = orthoHeight * 0.5;
    const halfW = halfH * aspect;
    return {
      x: ((x / halfW) * 0.5 + 0.5) * options.width,
      y: (0.5 - (y / halfH) * 0.5) * options.height,
      depth: (z - near) / (far - near),
    };
  }
  const fovY = ((camera.fov ?? 45) * Math.PI) / 180;
  const focal = 1 / Math.tan(fovY / 2);
  if (z <= 0) return { x: Number.NaN, y: Number.NaN, depth: Number.NaN };
  const clipX = (x * focal) / aspect;
  const clipY = y * focal;
  return {
    x: ((clipX / z) * 0.5 + 0.5) * options.width,
    y: (0.5 - (clipY / z) * 0.5) * options.height,
    depth: (far * (z - near)) / ((far - near) * z),
  };
}

export function pixelSize(
  camera: Camera3D,
  worldPoint: Vec3,
  worldDiameter: number,
  viewportHeight: number,
): number {
  const component = "pixelSize";
  const eye = vec3(component, "camera position", camera.position);
  const target = vec3(component, "camera target", camera.target);
  const forward = normalize(sub(target, eye), "pixelSize: the camera position and target must differ");
  const offset = sub(vec3(component, "worldPoint", worldPoint), eye);
  const depth = dot(offset, forward);
  const diameter = finite(component, "worldDiameter", worldDiameter);
  const height = positive(component, "viewportHeight", viewportHeight);
  if (camera.orthoHeight !== undefined) {
    const orthoHeight = positive(component, "camera orthoHeight", camera.orthoHeight);
    return (diameter * height) / orthoHeight;
  }
  if (depth <= 0) return 0;
  const fovY = ((camera.fov ?? 45) * Math.PI) / 180;
  return (diameter * height) / (2 * depth * Math.tan(fovY / 2));
}

export function composeMatrix(options: { position?: Vec3; rotation?: Vec3; scale?: number | Vec3 } = {}): number[] {
  const component = "composeMatrix";
  const position = options.position === undefined ? ([0, 0, 0] as Vec3) : vec3(component, "position", options.position);
  const rotation = options.rotation === undefined ? ([0, 0, 0] as Vec3) : vec3(component, "rotation", options.rotation);
  const scale = scale3(component, options.scale);
  return transform(position, rotation, scale);
}

export function sceneDesc(desc: Scene3DDesc): Scene3DDesc {
  return normalizeSceneDesc(desc) as unknown as Scene3DDesc;
}

export function svgTexture(
  svg: string,
  width: number,
  height: number,
  options: { embeds?: Record<string, SvgEmbed3D>; repeat?: Vec2; offset?: Vec2; rotation?: number } = {},
): TextureSource3D {
  const out: { svg: string; width: number; height: number; embeds?: Record<string, SvgEmbed3D>; repeat?: Vec2; offset?: Vec2; rotation?: number } = {
    svg,
    width,
    height,
  };
  if (options.embeds !== undefined) out.embeds = options.embeds;
  if (options.repeat !== undefined) out.repeat = options.repeat;
  if (options.offset !== undefined) out.offset = options.offset;
  if (options.rotation !== undefined) out.rotation = options.rotation;
  return out;
}

export function sceneTexture(
  scene: Scene3DDesc | string,
  width: number,
  height: number,
  options: { repeat?: Vec2; offset?: Vec2; rotation?: number } = {},
): TextureSource3D {
  const out: { scene: Scene3DDesc | string; width: number; height: number; repeat?: Vec2; offset?: Vec2; rotation?: number } = {
    scene: typeof scene === "string" ? scene : sceneDesc(scene),
    width,
    height,
  };
  if (options.repeat !== undefined) out.repeat = options.repeat;
  if (options.offset !== undefined) out.offset = options.offset;
  if (options.rotation !== undefined) out.rotation = options.rotation;
  return out;
}

export function orbit(
  frame: number,
  options: { radius: number; height: number; speed: number; start?: number; target?: Vec3 },
): Camera3D {
  const component = "orbit";
  const radius = finite(component, "radius", options.radius);
  const height = finite(component, "height", options.height);
  const start = finite(component, "start", options.start ?? 0);
  const angle = start + finite(component, "speed", options.speed) * finite(component, "frame", frame);
  const target = options.target ?? [0, 0, 0];
  return {
    position: [target[0] + radius * Math.cos(angle), target[1] + height, target[2] + radius * Math.sin(angle)],
    target,
    up: [0, 1, 0],
  };
}

export function turntable(frame: number, durationInFrames: number, options: { radius?: number; height?: number } = {}): Camera3D {
  if (!(durationInFrames > 0)) throw new Error(`turntable: durationInFrames must be above 0, got ${durationInFrames}`);
  return orbit(frame, {
    radius: options.radius ?? 4.5,
    height: options.height ?? 1.2,
    speed: (2 * Math.PI) / durationInFrames,
  });
}

const MAX_SPLINE_POINTS = 65536;

export function catmullRom3(
  points: Vec3[],
  options: { segments?: number; closed?: boolean; tension?: number } = {},
): Vec3[] {
  const component = "catmullRom3";
  if (!Array.isArray(points) || points.length < 2) {
    throw new Error(`${component}: points must have at least 2 entries`);
  }
  const pts = points.map((p) => vec3(component, "points", p));
  const closed = options.closed ?? false;
  if (typeof closed !== "boolean") {
    throw new Error(`${component}: closed must be true or false, got ${String(closed)}`);
  }
  const segments = options.segments ?? 16;
  if (!Number.isInteger(segments) || segments < 1) {
    throw new Error(`${component}: segments must be a positive integer, got ${segments}`);
  }
  const tension = options.tension === undefined ? 0.5 : finite(component, "tension", options.tension);
  if (tension < 0 || tension > 1) {
    throw new Error(`${component}: tension must be between 0 and 1, got ${tension}`);
  }
  const n = pts.length;
  const spans = closed ? n : n - 1;
  const total = spans * segments + 1;
  if (total > MAX_SPLINE_POINTS) {
    throw new Error(`${component}: total sampled points (${total}) exceeds limit ${MAX_SPLINE_POINTS}`);
  }
  const out: Vec3[] = [];
  for (let i = 0; i < spans; i++) {
    const p0: Vec3 = closed
      ? pts[(i - 1 + n) % n]
      : i === 0
        ? [2 * pts[0][0] - pts[1][0], 2 * pts[0][1] - pts[1][1], 2 * pts[0][2] - pts[1][2]]
        : pts[i - 1];
    const p1 = pts[i];
    const p2 = closed ? pts[(i + 1) % n] : pts[i + 1];
    const p3: Vec3 = closed
      ? pts[(i + 2) % n]
      : i + 2 < n
        ? pts[i + 2]
        : [2 * pts[n - 1][0] - pts[n - 2][0], 2 * pts[n - 1][1] - pts[n - 2][1], 2 * pts[n - 1][2] - pts[n - 2][2]];
    const t0 = 0;
    const t1 = t0 + knotStep(p0, p1, tension);
    const t2 = t1 + knotStep(p1, p2, tension);
    const t3 = t2 + knotStep(p2, p3, tension);
    for (let j = 0; j < segments; j++) {
      if (j === 0) {
        out.push([p1[0], p1[1], p1[2]]);
        continue;
      }
      const t = t1 + (j / segments) * (t2 - t1);
      const a1 = lerpVec3(p0, p1, (t - t0) / (t1 - t0));
      const a2 = lerpVec3(p1, p2, (t - t1) / (t2 - t1));
      const a3 = lerpVec3(p2, p3, (t - t2) / (t3 - t2));
      const b1 = lerpVec3(a1, a2, (t - t0) / (t2 - t0));
      const b2 = lerpVec3(a2, a3, (t - t1) / (t3 - t1));
      out.push(lerpVec3(b1, b2, (t - t1) / (t2 - t1)));
    }
  }
  const end = closed ? pts[0] : pts[n - 1];
  out.push([end[0], end[1], end[2]]);
  return out;
}

export function fitCamera(
  bounds: { min: Vec3; max: Vec3 },
  options: { fov?: number; aspect?: number; direction?: Vec3; padding?: number } = {},
): Camera3D {
  const component = "fitCamera";
  if (typeof bounds !== "object" || bounds === null) {
    throw new Error(`${component}: bounds must be { min, max }`);
  }
  const min = vec3(component, "bounds.min", bounds.min);
  const max = vec3(component, "bounds.max", bounds.max);
  for (let i = 0; i < 3; i++) {
    if (min[i] > max[i]) {
      throw new Error(`${component}: bounds.min[${i}] (${min[i]}) must not exceed bounds.max[${i}] (${max[i]})`);
    }
  }
  const fov = options.fov === undefined ? 45 : finite(component, "fov", options.fov);
  if (!(fov > 0 && fov < 180)) {
    throw new Error(`${component}: fov must be between 0 and 180, got ${fov}`);
  }
  const aspect = positive(component, "aspect", options.aspect ?? 16 / 9);
  const padding = positive(component, "padding", options.padding ?? 1.2);
  const requestedDir = options.direction === undefined ? ([0.6, 0.4, 1] as Vec3) : vec3(component, "direction", options.direction);
  const dir = normalize(requestedDir, `${component}: direction must not be zero`);
  const forward: Vec3 = [-dir[0], -dir[1], -dir[2]];
  const up = cameraUp(forward, [0, 1, 0]);
  const right = normalize(cross(forward, up), `${component}: direction must not be zero`);
  const upward = cross(right, forward);
  const target: Vec3 = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, (min[2] + max[2]) * 0.5];
  const hx = (max[0] - min[0]) * 0.5;
  const hy = (max[1] - min[1]) * 0.5;
  const hz = (max[2] - min[2]) * 0.5;
  const focal = 1 / Math.tan((fov * Math.PI) / 360);
  let maxNeed = 0;
  let maxFront = 0;
  for (const sx of [-1, 1]) {
    for (const sy of [-1, 1]) {
      for (const sz of [-1, 1]) {
        const corner: Vec3 = [sx * hx, sy * hy, sz * hz];
        const x = dot(corner, right);
        const y = dot(corner, upward);
        const z = dot(corner, forward);
        maxFront = Math.max(maxFront, -z);
        maxNeed = Math.max(maxNeed, (padding * Math.abs(x) * focal) / aspect - z, padding * Math.abs(y) * focal - z);
      }
    }
  }
  const degenerate = hx === 0 && hy === 0 && hz === 0;
  const distance = degenerate ? padding : Math.max(maxNeed, maxFront + Math.max(maxFront * 0.05, 1e-3));
  const near = Math.max(1e-4, Math.min(0.1, (distance - maxFront) * 0.5));
  const far = Math.max(100, (distance + maxFront) * 4);
  return {
    position: [target[0] + dir[0] * distance, target[1] + dir[1] * distance, target[2] + dir[2] * distance],
    target,
    up,
    fov,
    near,
    far,
  };
}

function knotStep(a: Vec3, b: Vec3, tension: number): number {
  if (tension === 0) return 1;
  const d = Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
  return Math.max(d ** tension, 1e-6);
}

function lerpVec3(a: Vec3, b: Vec3, t: number): Vec3 {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}

export function cubicBezier3(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, segments = 24): Vec3[] {
  const component = "cubicBezier3";
  const a = vec3(component, "p0", p0);
  const b = vec3(component, "p1", p1);
  const c = vec3(component, "p2", p2);
  const d = vec3(component, "p3", p3);
  if (!Number.isInteger(segments) || segments < 1 || segments > 1024) {
    throw new Error(`${component}: segments must be a whole number from 1 to 1024, got ${segments}`);
  }
  const out: Vec3[] = [];
  for (let i = 0; i <= segments; i++) {
    if (i === 0) {
      out.push([a[0], a[1], a[2]]);
      continue;
    }
    if (i === segments) {
      out.push([d[0], d[1], d[2]]);
      continue;
    }
    const t = i / segments;
    const u = 1 - t;
    const u2 = u * u;
    const t2 = t * t;
    const w0 = u2 * u;
    const w1 = 3 * u2 * t;
    const w2 = 3 * u * t2;
    const w3 = t2 * t;
    out.push([
      w0 * a[0] + w1 * b[0] + w2 * c[0] + w3 * d[0],
      w0 * a[1] + w1 * b[1] + w2 * c[1] + w3 * d[1],
      w0 * a[2] + w1 * b[2] + w2 * c[2] + w3 * d[2],
    ]);
  }
  return out;
}

export function lookAtAngles(from: Vec3, to: Vec3): Vec3 {
  const component = "lookAtAngles";
  const origin = vec3(component, "from", from);
  const target = vec3(component, "to", to);
  const dx = target[0] - origin[0];
  const dy = target[1] - origin[1];
  const dz = target[2] - origin[2];
  const len = Math.hypot(dx, dy, dz);
  if (!(len > 1e-12)) {
    throw new Error(`${component}: from and to must differ`);
  }
  const nx = dx / len;
  const ny = Math.max(-1, Math.min(1, dy / len));
  const nz = dz / len;
  const rxRad = Math.asin(ny);
  const horiz = Math.hypot(nx, nz);
  const ryRad = horiz > 1e-6 ? Math.atan2(-nx, -nz) : 0;
  const deg = (rad: number): number => {
    const value = (rad * 180) / Math.PI;
    return Object.is(value, -0) ? 0 : value;
  };
  return [deg(rxRad), deg(ryRad), 0];
}

function instanceColors(component: string, total: number, colors: ColorInput3D[] | undefined): ColorInput3D[] | undefined {
  if (colors === undefined) return undefined;
  if (!Array.isArray(colors) || colors.length === 0) {
    throw new Error(`${component}: colors must be a non-empty array`);
  }
  for (const item of colors) colorInputJson(component, item);
  return Array.from({ length: total }, (_, i) => colors[i % colors.length]);
}

export function ringInstances(
  count: number,
  radius: number,
  options: { y?: number; faceCenter?: boolean; scale?: number | Vec3; colors?: ColorInput3D[] } = {},
): Instances3D {
  const component = "ringInstances";
  if (!Number.isInteger(count) || count < 1) {
    throw new Error(`${component}: count must be a positive integer, got ${count}`);
  }
  const r = positive(component, "radius", radius);
  const y = finite(component, "y", options.y ?? 0);
  const faceCenter = options.faceCenter ?? false;
  if (typeof faceCenter !== "boolean") {
    throw new Error(`${component}: faceCenter must be true or false, got ${String(faceCenter)}`);
  }
  const scale = scale3(component, options.scale);
  const center: Vec3 = [0, y, 0];
  const matrices: number[][] = [];
  for (let i = 0; i < count; i++) {
    const angle = (i / count) * Math.PI * 2;
    const position: Vec3 = [r * Math.cos(angle), y, r * Math.sin(angle)];
    const rotation: Vec3 = faceCenter ? lookAtAngles(position, center) : [0, 0, 0];
    matrices.push(transform(position, rotation, scale));
  }
  const colors = instanceColors(component, count, options.colors);
  return colors === undefined ? { matrices } : { matrices, colors };
}

export function gridInstances(
  rows: number,
  cols: number,
  spacing: number | [number, number] = 1,
  options: { y?: number; scale?: number | Vec3; colors?: ColorInput3D[] } = {},
): Instances3D {
  const component = "gridInstances";
  if (!Number.isInteger(rows) || rows < 1) {
    throw new Error(`${component}: rows must be a positive integer, got ${rows}`);
  }
  if (!Number.isInteger(cols) || cols < 1) {
    throw new Error(`${component}: cols must be a positive integer, got ${cols}`);
  }
  let sx: number;
  let sz: number;
  if (typeof spacing === "number") {
    sx = positive(component, "spacing", spacing);
    sz = sx;
  } else {
    const pair = vec2(component, "spacing", spacing);
    sx = positive(component, "spacing", pair[0]);
    sz = positive(component, "spacing", pair[1]);
  }
  const y = finite(component, "y", options.y ?? 0);
  const scale = scale3(component, options.scale);
  const halfCols = (cols - 1) * 0.5;
  const halfRows = (rows - 1) * 0.5;
  const matrices: number[][] = [];
  for (let row = 0; row < rows; row++) {
    const z = (row - halfRows) * sz;
    for (let col = 0; col < cols; col++) {
      const x = (col - halfCols) * sx;
      matrices.push(transform([x, y, z], [0, 0, 0], scale));
    }
  }
  const colors = instanceColors(component, rows * cols, options.colors);
  return colors === undefined ? { matrices } : { matrices, colors };
}

export function shaderMaterial(wgsl: string, options: ShaderMaterialOptions3D = {}): Material3D {
  const mat: Material3D = {
    shader: {
      wgsl,
      ...(options.time !== undefined ? { time: options.time } : {}),
      ...(options.uniforms !== undefined ? { uniforms: options.uniforms } : {}),
      ...(options.transparent !== undefined ? { transparent: options.transparent } : {}),
    },
  };
  if (options.blending !== undefined) mat.blending = options.blending;
  if (options.doubleSided !== undefined) mat.doubleSided = options.doubleSided;
  if (options.map !== undefined) mat.map = options.map;
  if (options.clipPlane !== undefined) mat.clipPlane = options.clipPlane;
  if (options.wireframe !== undefined) mat.wireframe = options.wireframe;
  if (options.flatShading !== undefined) mat.flatShading = options.flatShading;
  if (options.color !== undefined) mat.color = options.color;
  if (options.opacity !== undefined) mat.opacity = options.opacity;
  return mat;
}

export const materials: Record<"chrome" | "gold" | "plastic" | "matte" | "glass", Material3D> = {
  chrome: { color: "#e6e9ee", metalness: 1, roughness: 0.12 },
  gold: { color: "#e9b44c", metalness: 1, roughness: 0.22 },
  plastic: { color: "#d9473a", metalness: 0, roughness: 0.35 },
  matte: { color: "#d8d8d4", metalness: 0, roughness: 0.85 },
  glass: { color: "#cfe8ff", metalness: 0, roughness: 0.05, opacity: 0.35 },
};

function sub(a: Vec3, b: Vec3): Vec3 {
  return [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
}

function dot(a: Vec3, b: Vec3): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

function cross(a: Vec3, b: Vec3): Vec3 {
  return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
}

function normalize(a: Vec3, message: string): Vec3 {
  const length = Math.hypot(a[0], a[1], a[2]);
  if (!(length > 0)) throw new Error(message);
  return [a[0] / length, a[1] / length, a[2] / length];
}

function cameraUp(forward: Vec3, requested: Vec3): Vec3 {
  if (Math.hypot(...cross(forward, requested)) > 1e-6) return requested;
  return Math.abs(forward[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0];
}
