import { cleanup, computed, effect, Image, signal, View, type JSX, type ViewStyle } from "nsh";

import { parseColor, type Rgba } from "./color-parse";
import { ConfigContext, isAudioPass, isLive, send } from "./host";
import { styleOf, type StyleProp } from "./style";

export type RuntimeShaderTile = "clamp" | "repeat" | "mirror" | "decal";
export type RuntimeShaderFilter = "linear" | "nearest";
export type RuntimeShaderCoords = "output" | "normalized" | "pixels";

export type RuntimeShaderUniformValue = number | string | readonly number[];
export type RuntimeShaderUniforms = Readonly<
  Record<string, RuntimeShaderUniformValue | (() => RuntimeShaderUniformValue)>
>;

export type RuntimeShaderImageSource = string | { readonly url: string };

export type RuntimeShaderAssetImage = {
  readonly src: RuntimeShaderImageSource | (() => RuntimeShaderImageSource);
  readonly width?: number;
  readonly height?: number;
  readonly tile?: RuntimeShaderTile;
  readonly filter?: RuntimeShaderFilter;
  readonly coords?: RuntimeShaderCoords;
};

export type RuntimeShaderSvgImage = {
  readonly svg: string | (() => string);
  readonly width?: number;
  readonly height?: number;
  readonly tile?: RuntimeShaderTile;
  readonly filter?: RuntimeShaderFilter;
  readonly coords?: RuntimeShaderCoords;
};

export type RuntimeShaderVideoImage = {
  readonly video: RuntimeShaderImageSource | (() => RuntimeShaderImageSource);
  readonly time: number | (() => number);
  readonly tile?: RuntimeShaderTile;
  readonly filter?: RuntimeShaderFilter;
  readonly coords?: RuntimeShaderCoords;
};

export type RuntimeShaderImageInput =
  | RuntimeShaderImageSource
  | RuntimeShaderAssetImage
  | RuntimeShaderSvgImage
  | RuntimeShaderVideoImage;

export type RuntimeShaderImages = Readonly<
  Record<string, RuntimeShaderImageInput | (() => RuntimeShaderImageInput)>
>;

export type RuntimeShaderProps = {
  source: string | (() => string);
  width?: number;
  height?: number;
  uniforms?: RuntimeShaderUniforms | (() => RuntimeShaderUniforms);
  images?: RuntimeShaderImages | (() => RuntimeShaderImages);
  style?: StyleProp;
};

let nextShaderSlot = 0;

function read<T>(value: T | (() => T)): T {
  return typeof value === "function" ? (value as () => T)() : value;
}

function positiveInt(prop: string, value: number): number {
  if (!Number.isInteger(value) || value < 1) {
    throw new Error(`RuntimeShader: ${prop} must be a positive integer, got ${String(value)}`);
  }
  return value;
}

function sourceUrl(name: string, input: RuntimeShaderImageSource): string {
  const url = typeof input === "string" ? input : input?.url;
  if (typeof url !== "string" || url.length === 0) {
    throw new Error(`RuntimeShader: image "${name}" needs a non-empty path or asset URL`);
  }
  return url;
}

function encodeUniform(name: string, value: RuntimeShaderUniformValue): unknown {
  if (typeof value === "number") {
    if (!Number.isFinite(value)) {
      throw new Error(`RuntimeShader: uniform "${name}" must be a finite number, got ${value}`);
    }
    return value;
  }
  if (typeof value === "string") {
    const [r, g, b, a]: Rgba = parseColor(value, `RuntimeShader uniform "${name}"`);
    return { color: [r / 255, g / 255, b / 255, a] };
  }
  if (Array.isArray(value)) {
    const out: number[] = [];
    for (let i = 0; i < value.length; i++) {
      const entry = value[i];
      if (typeof entry !== "number" || !Number.isFinite(entry)) {
        throw new Error(`RuntimeShader: uniform "${name}"[${i}] must be a finite number, got ${String(entry)}`);
      }
      out.push(entry);
    }
    return out;
  }
  throw new Error(`RuntimeShader: uniform "${name}" must be a number, color string, or number array`);
}

function encodeImage(name: string, input: RuntimeShaderImageInput): Record<string, unknown> {
  if (typeof input === "string" || (typeof input === "object" && input !== null && "url" in input)) {
    return { kind: "asset", src: sourceUrl(name, input as RuntimeShaderImageSource) };
  }
  if (typeof input !== "object" || input === null) {
    throw new Error(`RuntimeShader: image "${name}" must be a path, asset, SVG spec, or video spec`);
  }
  const base: Record<string, unknown> = {};
  if (input.tile !== undefined) base.tile = input.tile;
  if (input.filter !== undefined) base.filter = input.filter;
  if (input.coords !== undefined) base.coords = input.coords;
  if ("svg" in input) {
    const svg = read(input.svg);
    if (typeof svg !== "string" || svg.length === 0) {
      throw new Error(`RuntimeShader: SVG image "${name}" needs a non-empty svg string`);
    }
    base.kind = "svg";
    base.svg = svg;
    if (input.width !== undefined) base.width = positiveInt(`image "${name}" width`, input.width);
    if (input.height !== undefined) base.height = positiveInt(`image "${name}" height`, input.height);
    return base;
  }
  if ("video" in input) {
    const time = read(input.time);
    if (typeof time !== "number" || !Number.isFinite(time) || time < 0) {
      throw new Error(`RuntimeShader: video image "${name}" time must be a finite number >= 0, got ${String(time)}`);
    }
    base.kind = "video";
    base.src = sourceUrl(name, read(input.video));
    base.time = time;
    return base;
  }
  if ("src" in input) {
    base.kind = "asset";
    base.src = sourceUrl(name, read(input.src));
    if (input.width !== undefined) base.width = positiveInt(`image "${name}" width`, input.width);
    if (input.height !== undefined) base.height = positiveInt(`image "${name}" height`, input.height);
    return base;
  }
  throw new Error(`RuntimeShader: image "${name}" must provide one of src, svg, or video`);
}

export function RuntimeShader(props: RuntimeShaderProps): JSX.Element {
  const config = ConfigContext();
  const dimensions = (): [number, number] => [
    positiveInt("width", props.width ?? config.width),
    positiveInt("height", props.height ?? config.height),
  ];
  const mergedStyle = (): ViewStyle => {
    const [w, h] = dimensions();
    return { width: w, height: h, ...styleOf(props.style) };
  };
  if (isLive() || isAudioPass()) {
    return <View style={mergedStyle()} />;
  }

  const slotId = `r${++nextShaderSlot}`;
  const carrier = signal("");
  let rev = 0;
  let lastKey = "";

  const payload = computed(() => {
    const [w, h] = dimensions();
    const source = read(props.source);
    if (typeof source !== "string" || source.trim().length === 0) {
      throw new Error("RuntimeShader: source must be a non-empty SkSL string");
    }
    const rawUniforms = props.uniforms === undefined ? undefined : read(props.uniforms);
    const uniforms: Record<string, unknown> = {};
    if (rawUniforms !== undefined) {
      const keys = Object.keys(rawUniforms).sort();
      for (let i = 0; i < keys.length; i++) {
        const key = keys[i];
        uniforms[key] = encodeUniform(key, read(rawUniforms[key]));
      }
    }
    const rawImages = props.images === undefined ? undefined : read(props.images);
    const images: Record<string, unknown> = {};
    if (rawImages !== undefined) {
      const keys = Object.keys(rawImages).sort();
      for (let i = 0; i < keys.length; i++) {
        const key = keys[i];
        images[key] = encodeImage(key, read(rawImages[key]));
      }
    }
    return { w, h, json: JSON.stringify({ source, uniforms, images }) };
  });

  cleanup(() => send("supermotion:runtime-shader-drop", { id: slotId }));
  effect(() => {
    const next = payload();
    const key = `${next.w}x${next.h}:${next.json}`;
    if (key !== lastKey) {
      lastKey = key;
      rev += 1;
      send("supermotion:runtime-shader", { id: slotId, shader: next.json });
      carrier.set(`asset:/.supermotion-sksl/${slotId}_${rev}/${next.w}x${next.h}`);
    }
  });

  return <Image src={carrier()} style={mergedStyle()} />;
}
