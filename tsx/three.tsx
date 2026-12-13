import { cleanup, computed, context, effect, Image, signal, View, type JSX, type ViewStyle } from "nsh";

import { parseColor, type Rgba } from "./color-parse";
import { isLive, send } from "./host";
import { kitCall, useKit } from "./kit";

export type Vec3 = [number, number, number];
type Value<T> = T | (() => T);
export type Vec3Input = Value<Vec3>;
export type Scale3D = Value<number | Vec3>;

export type Geometry =
  | "box"
  | "sphere"
  | "torus"
  | "plane"
  | "cylinder"
  | "cone"
  | "capsule"
  | "icosahedron"
  | "torusKnot"
  | "roundedBox";

export type Material3D = {
  color?: string;
  metalness?: number;
  roughness?: number;
  emissive?: string;
  opacity?: number;
  wireframe?: boolean;
  flatShading?: boolean;
  map?: string;
  emissiveIntensity?: number;
  shadowCatcher?: number;
};

export type Camera3D = {
  position: Vec3;
  target: Vec3;
  up?: Vec3;
  fov?: number;
  near?: number;
  far?: number;
};

export type Environment3D = "studio" | "sunset" | "night" | "none";

export type ToneMapping3D = "aces" | "neutral" | "linear";

export type Fog3D =
  | { type: "linear"; near: number; far: number; color?: string }
  | { type: "exp2"; density: number; color?: string };

export type Bloom3D = { threshold?: number; intensity?: number; radius?: number };

export type ShadowFlags3D = { castShadow?: boolean; receiveShadow?: boolean };

export type Scene3DProps = {
  width: number;
  height: number;
  camera: Value<Camera3D>;
  background?: string;
  environment?: Environment3D;
  shadows?: boolean;
  antialias?: 1 | 2 | 4;
  toneMapping?: ToneMapping3D;
  exposure?: number;
  fog?: Fog3D;
  bloom?: Bloom3D;
  children?: unknown;
};

export type MeshProps = ShadowFlags3D & {
  geometry?: Geometry;
  args?: number[];
  src?: string;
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
  type: "directional" | "point" | "spot" | "ambient";
  color?: string;
  intensity?: number;
  position?: Vec3Input;
  target?: Vec3Input;
  angle?: number;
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

export type TextAlign3D = "left" | "center" | "right";

export type Text3DProps = ShadowFlags3D & {
  children?: Value<string>;
  size?: number;
  depth?: number;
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
type SceneEntry = { kind: "object" | "light"; value: Record<string, unknown> };
type Emit = (parent: Matrix) => SceneEntry[];
type Collector = { add: (emit: Emit) => () => void; bump: () => void };
type TextOutline = { outline: string; count: number };
type SceneAnswer = (json: string) => string | undefined;

const Scene3DContext = context<Collector | null>(null);

const IDENTITY: Matrix = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
const GEOMETRIES: readonly Geometry[] = [
  "box",
  "sphere",
  "torus",
  "plane",
  "cylinder",
  "cone",
  "capsule",
  "icosahedron",
  "torusKnot",
  "roundedBox",
];
const ENVIRONMENTS: readonly Environment3D[] = ["studio", "sunset", "night", "none"];
const ALIGNS: readonly TextAlign3D[] = ["left", "center", "right"];
const LIGHT_TYPES: readonly LightProps["type"][] = ["directional", "point", "spot", "ambient"];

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

function positive(component: string, prop: string, value: number): number {
  if (!(Number.isFinite(value) && value > 0)) {
    throw new Error(`${component}: ${prop} must be a finite number above 0, got ${value}`);
  }
  return value;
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
  const out = new Array<number>(16).fill(0);
  for (let column = 0; column < 4; column++) {
    for (let row = 0; row < 4; row++) {
      let sum = 0;
      for (let k = 0; k < 4; k++) sum += a[k * 4 + row] * b[column * 4 + k];
      out[column * 4 + row] = sum;
    }
  }
  return out;
}

function transform(position: Vec3, rotation: Vec3, scale: Vec3): Matrix {
  const [rx, ry, rz] = rotation.map((degrees) => (degrees * Math.PI) / 180);
  const [cx, sx] = [Math.cos(rx), Math.sin(rx)];
  const [cy, sy] = [Math.cos(ry), Math.sin(ry)];
  const [cz, sz] = [Math.cos(rz), Math.sin(rz)];
  const rotationX: Matrix = [1, 0, 0, 0, 0, cx, sx, 0, 0, -sx, cx, 0, 0, 0, 0, 1];
  const rotationY: Matrix = [cy, 0, -sy, 0, 0, 1, 0, 0, sy, 0, cy, 0, 0, 0, 0, 1];
  const rotationZ: Matrix = [cz, sz, 0, 0, -sz, cz, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  const rotated = multiply(multiply(rotationY, rotationX), rotationZ);
  const scaled = [...rotated];
  for (let column = 0; column < 3; column++) {
    for (let row = 0; row < 3; row++) scaled[column * 4 + row] *= scale[column];
  }
  scaled[12] = position[0];
  scaled[13] = position[1];
  scaled[14] = position[2];
  return scaled;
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

function optionalFinite(component: string, prop: string, value: number | undefined): number | null {
  return value === undefined ? null : finite(component, prop, value);
}

function materialJson(component: string, material: Material3D | undefined): Record<string, unknown> | null {
  if (material === undefined) return null;
  const color = material.color === undefined ? null : colorJson(component, material.color);
  const emissive = material.emissive === undefined ? null : colorJson(component, material.emissive);
  return {
    color,
    metalness: optionalFinite(component, "material metalness", material.metalness),
    roughness: optionalFinite(component, "material roughness", material.roughness),
    emissive: emissive === null ? null : emissive.slice(0, 3),
    opacity: optionalFinite(component, "material opacity", material.opacity),
    wireframe: material.wireframe ?? false,
    flatShading: material.flatShading ?? false,
    map: material.map ?? null,
    emissiveIntensity: optionalFinite(component, "material emissiveIntensity", material.emissiveIntensity),
    shadowCatcher: optionalFinite(component, "material shadowCatcher", material.shadowCatcher),
  };
}

function shadowFlags(component: string, props: ShadowFlags3D): { castShadow: boolean; receiveShadow: boolean } {
  for (const key of ["castShadow", "receiveShadow"] as const) {
    if (props[key] !== undefined && typeof props[key] !== "boolean") {
      throw new Error(`${component}: ${key} must be true or false, got ${String(props[key])}`);
    }
  }
  return { castShadow: props.castShadow ?? true, receiveShadow: props.receiveShadow ?? true };
}

function fogJson(component: string, fog: Fog3D | undefined): Record<string, unknown> | null {
  if (fog === undefined) return null;
  const color = colorJson(component, fog.color ?? "#ffffff").slice(0, 3);
  if (fog.type === "linear") {
    return { type: "linear", near: finite(component, "fog near", fog.near), far: finite(component, "fog far", fog.far), color };
  }
  if (fog.type === "exp2") return { type: "exp2", density: finite(component, "fog density", fog.density), color };
  throw new Error(`${component}: fog type must be "linear" or "exp2", got ${String((fog as { type?: unknown }).type)}`);
}

function bloomJson(component: string, bloom: Bloom3D | undefined): Record<string, unknown> | null {
  if (bloom === undefined) return null;
  return {
    threshold: optionalFinite(component, "bloom threshold", bloom.threshold),
    intensity: optionalFinite(component, "bloom intensity", bloom.intensity),
    radius: optionalFinite(component, "bloom radius", bloom.radius),
  };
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

function sceneAnswer(): SceneAnswer {
  const settled = signal<{ json: string; hash: string } | undefined>(undefined);
  let asked = "";
  return (json) => {
    const known = settled();
    if (known !== undefined && known.json === json) return known.hash;
    if (asked !== json) {
      asked = json;
      kitCall<string>("three-scene", { scene: json }).then(
        (hash) => {
          if (asked === json) settled.set({ json, hash });
        },
        (reason: unknown) =>
          send("nsh-motion:cancel-render", { message: reason instanceof Error ? reason.message : String(reason) }),
      );
    }
    return undefined;
  };
}

export function Scene3D(props: Scene3DProps): JSX.Element {
  const component = "Scene3D";
  const width = integer(component, "width", props.width);
  const height = integer(component, "height", props.height);
  if (width < 1 || height < 1) throw new Error(`${component}: width and height must be at least 1`);
  const revision = signal(0);
  let generation = 0;
  const bump = (): void => {
    generation += 1;
    revision.set(generation);
  };
  const { collector: root, emitters } = collector(bump);
  const answer = sceneAnswer();
  const describe = (): string => {
    void revision();
    const environment = props.environment ?? "studio";
    if (!ENVIRONMENTS.includes(environment)) {
      throw new Error(`${component}: environment must be one of ${ENVIRONMENTS.join(", ")}, got ${environment}`);
    }
    const antialias = props.antialias ?? 2;
    if (antialias !== 1 && antialias !== 2 && antialias !== 4) {
      throw new Error(`${component}: antialias must be 1, 2 or 4, got ${antialias}`);
    }
    const background = props.background === undefined ? null : colorJson(component, props.background);
    const camera = read(props.camera);
    const entries = emitters.flatMap((emit) => emit(IDENTITY));
    const json = JSON.stringify({
      camera: {
        position: vec3(component, "camera position", camera.position),
        target: vec3(component, "camera target", camera.target),
        up: camera.up === undefined ? [0, 1, 0] : vec3(component, "camera up", camera.up),
        fov: finite(component, "camera fov", camera.fov ?? 45),
        near: finite(component, "camera near", camera.near ?? 0.1),
        far: finite(component, "camera far", camera.far ?? 100),
      },
      background,
      environment,
      shadows: props.shadows ?? false,
      antialias,
      toneMapping: props.toneMapping ?? "aces",
      exposure: finite(component, "exposure", props.exposure ?? 1),
      fog: fogJson(component, props.fog),
      bloom: bloomJson(component, props.bloom),
      lights: entries.filter((entry) => entry.kind === "light").map((entry) => entry.value),
      objects: entries.filter((entry) => entry.kind === "object").map((entry) => entry.value),
    });
    return json;
  };
  const description = computed(describe);
  const style: ViewStyle = { width, height };
  if (isLive()) return <View style={style} />;
  const source = signal("");
  effect(() => {
    const hash = answer(description());
    if (hash !== undefined) source.set(`asset:/.nsh-motion-3d/${hash}/${width}x${height}`);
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
  const remove = parent.add((world) => {
    const geometry = props.geometry;
    const src = props.src;
    if ((geometry !== undefined) === (src !== undefined)) {
      throw new Error(`${component}: give exactly one of geometry or src`);
    }
    if (geometry !== undefined && !GEOMETRIES.includes(geometry)) {
      throw new Error(`${component}: unknown geometry "${geometry}"; use one of ${GEOMETRIES.join(", ")}`);
    }
    const args = (props.args ?? []).map((value) => finite(component, "args", value));
    return [
      {
        kind: "object",
        value: {
          kind: src !== undefined ? "model" : "mesh",
          component,
          geometry: geometry ?? null,
          args,
          src: src ?? null,
          matrix: multiply(world, localMatrix(component, props)),
          material: materialJson(component, read(props.material)),
          ...shadowFlags(component, props),
        },
      },
    ];
  });
  cleanup(remove);
  return null;
}

export function Group3D(props: GroupProps): JSX.Element {
  const parent = requireParent("Group3D", Scene3DContext());
  const { collector: inner, emitters } = collector(parent.bump);
  const remove = parent.add((world) => {
    const matrix = multiply(world, localMatrix("Group3D", props));
    return emitters.flatMap((emit) => emit(matrix));
  });
  cleanup(remove);
  return <Scene3DContext.Provider value={inner}>{props.children}</Scene3DContext.Provider>;
}

export function Light(props: LightProps): null {
  const component = "Light";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world) => {
    if (!LIGHT_TYPES.includes(props.type)) throw new Error(`${component}: unknown type "${props.type}"`);
    const position = props.position === undefined ? [0, 5, 0] : vec3(component, "position", read(props.position));
    const target = props.target === undefined ? [0, 0, 0] : vec3(component, "target", read(props.target));
    return [
      {
        kind: "light",
        value: {
          type: props.type,
          color: colorJson(component, props.color ?? "#ffffff").slice(0, 3),
          intensity: finite(component, "intensity", props.intensity ?? 1),
          position: transformPoint(world, position as Vec3),
          target: transformPoint(world, target as Vec3),
          cone: props.angle ?? 30,
        },
      },
    ];
  });
  cleanup(remove);
  return null;
}

export function Surface3D(props: Surface3DProps): null {
  const component = "Surface3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world) => {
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
        points.push(...vec3(component, "fn result", props.fn(u, v)));
      }
    }
    return [
      {
        kind: "object",
        value: {
          kind: "surface",
          component,
          columns: steps + 1,
          rows: steps + 1,
          points,
          colorBy: props.colorBy ?? "none",
          matrix: multiply(world, localMatrix(component, props)),
          material: materialJson(component, read(props.material)),
          ...shadowFlags(component, props),
        },
      },
    ];
  });
  cleanup(remove);
  return null;
}

export function Line3D(props: Line3DProps): null {
  const component = "Line3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world) => {
    const points = read(props.points);
    if (!Array.isArray(points) || points.length < 2) throw new Error(`${component}: points needs at least two points`);
    return [
      {
        kind: "object",
        value: {
          kind: "line",
          component,
          points: points.flatMap((point) => vec3(component, "point", point)),
          width: positive(component, "width", props.width ?? 0.05),
          color: colorJson(component, props.color ?? "#ffffff"),
          matrix: multiply(world, localMatrix(component, props)),
        },
      },
    ];
  });
  cleanup(remove);
  return null;
}

export function Text3D(props: Text3DProps): null {
  const component = "Text3D";
  const parent = requireParent(component, Scene3DContext());
  const remove = parent.add((world) => {
    const fontWeight = props.fontWeight ?? 700;
    if (!Number.isInteger(fontWeight) || fontWeight < 1 || fontWeight > 1000) {
      throw new Error(`${component}: fontWeight must be a whole number from 1 to 1000, got ${fontWeight}`);
    }
    const align = props.align ?? "center";
    if (!ALIGNS.includes(align)) throw new Error(`${component}: align must be left, center or right, got ${align}`);
    const received: unknown = props.children === undefined ? "" : read(props.children);
    if (typeof received !== "string") {
      const parts = Array.isArray(received) ? received.map(unwrapChild) : received;
      throw new Error(`${component}: children must be one string, got ${JSON.stringify(parts)}; pass mixed text as one string, such as {"Score " + score}`);
    }
    const text = received;
    const size = positive(component, "size", props.size ?? 1);
    const depth = positive(component, "depth", props.depth ?? 0.2);
    const lineHeight = positive(component, "lineHeight", props.lineHeight ?? 1.25);
    const fontFamily =
      props.fontFamily !== undefined ? read(props.fontFamily) : props.font !== undefined ? read(props.font) : undefined;
    const fontPath = props.fontPath !== undefined ? read(props.fontPath) : undefined;
    const fontSrc = props.fontSrc !== undefined ? read(props.fontSrc) : undefined;
    const fontData = props.fontData !== undefined ? read(props.fontData) : undefined;
    const kitArgs: Record<string, unknown> = {
      text,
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
    const outline = useKit<TextOutline | null>("three-text", kitArgs, null)();
    if (outline === null || outline.count === 0) return [];
    return [
      {
        kind: "object",
        value: {
          kind: "extrude",
          component,
          outline: outline.outline,
          depth,
          matrix: multiply(world, localMatrix(component, props)),
          material: materialJson(component, read(props.material)),
          ...shadowFlags(component, props),
        },
      },
    ];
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
  const fovY = ((camera.fov ?? 45) * Math.PI) / 180;
  const aspect = options.width / options.height;
  const focal = 1 / Math.tan(fovY / 2);
  const near = camera.near ?? 0.1;
  const far = camera.far ?? 100;
  if (z <= 0) return { x: Number.NaN, y: Number.NaN, depth: Number.NaN };
  const clipX = (x * focal) / aspect;
  const clipY = y * focal;
  return {
    x: ((clipX / z) * 0.5 + 0.5) * options.width,
    y: (0.5 - (clipY / z) * 0.5) * options.height,
    depth: (far * (z - near)) / ((far - near) * z),
  };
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
