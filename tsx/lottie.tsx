import { cleanup, host, Image, View, type JSX, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext, isAudioPass, isLive, send } from "./host";
import { useKit } from "./kit";

export type LottieData = Record<string, unknown>;

export type LottieMarker = { name: string; frame: number; durationInFrames: number };

export type LottieInfo = {
  width: number;
  height: number;
  fps: number;
  frames: number;
  duration: number;
  markers: LottieMarker[];
};

export type LottieDirection = "forward" | "reverse" | "alternate";

export type LottieResizeMode = "contain" | "cover" | "fill" | "none";

export type LottieProps = {
  src?: string;
  data?: LottieData;
  playbackRate?: number;
  loop?: boolean;
  direction?: LottieDirection;
  from?: number;
  to?: number;
  segment?: readonly [number, number];
  style?: ViewStyle;
  resizeMode?: LottieResizeMode;
  colors?: Readonly<Record<string, string>>;
};

type Options = {
  playbackRate: number;
  loop: boolean;
  direction: LottieDirection;
  from: number | null;
  to: number | null;
  resizeMode: LottieResizeMode;
  colors: Record<string, string>;
};

type DynamicSlot = {
  id: string;
  readFrame: () => number;
  lastFrame: number;
};

const RESIZE_MODES: readonly LottieResizeMode[] = ["contain", "cover", "fill", "none"];
const DIRECTIONS: readonly LottieDirection[] = ["forward", "reverse", "alternate"];
const COLOR_KEY = /^#[0-9a-fA-F]{6}$/;
const INFO_CACHE = new WeakMap<object, LottieInfo>();
const DATA_JSON = new WeakMap<object, string>();
const DYNAMIC_SLOTS = new Map<string, DynamicSlot>();
let nextLottieSlot = 0;
let frameListenerInstalled = false;

function installFrameListener(): void {
  if (frameListenerInstalled) return;
  frameListenerInstalled = true;
  host.on("supermotion:frame", () => {
    if (isAudioPass() || isLive() || DYNAMIC_SLOTS.size === 0) return;
    const frames: Record<string, unknown>[] = [];
    for (const slot of DYNAMIC_SLOTS.values()) {
      const now = slot.readFrame();
      if (now !== slot.lastFrame) {
        slot.lastFrame = now;
        frames.push({ id: slot.id, frame: now });
      }
    }
    if (frames.length > 0) send("supermotion:lottie", { batch: { frames } });
  });
}

function describe(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "an array";
  if (typeof value === "object") return "an object";
  return typeof value === "string" ? JSON.stringify(value) : String(value);
}

function positiveOf(value: unknown, key: string): number {
  const number = typeof value === "number" && Number.isFinite(value) ? value : Number.NaN;
  if (!(number > 0)) throw new Error(`Lottie: ${key} must be a positive number, got ${describe(value)}`);
  return number;
}

function finiteOr(value: unknown, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function markersOf(value: unknown, inPoint: number): LottieMarker[] {
  if (!Array.isArray(value)) return [];
  return value.map((entry) => {
    const marker = entry && typeof entry === "object" ? (entry as Record<string, unknown>) : {};
    return {
      name: typeof marker.cm === "string" ? marker.cm : "",
      frame: finiteOr(marker.tm, 0) - inPoint,
      durationInFrames: finiteOr(marker.dr, 0),
    };
  });
}

export function getLottieInfo(data: LottieData): LottieInfo {
  if (typeof data !== "object" || data === null || Array.isArray(data)) {
    throw new Error(`Lottie: the animation must be an object, got ${describe(data)}`);
  }
  const cached = INFO_CACHE.get(data);
  if (cached !== undefined) return cached;
  const root = data as Record<string, unknown>;
  const fps = positiveOf(root.fr, "fr");
  const inPoint = finiteOr(root.ip, 0);
  const op = typeof root.op === "number" && Number.isFinite(root.op) ? root.op : Number.NaN;
  const frames = op - inPoint;
  if (!(frames > 0)) throw new Error("Lottie: op must come after ip");
  const info: LottieInfo = {
    width: positiveOf(root.w, "w"),
    height: positiveOf(root.h, "h"),
    fps,
    frames,
    duration: frames / fps,
    markers: markersOf(root.markers, inPoint),
  };
  INFO_CACHE.set(data, info);
  return info;
}

function optionsOf(props: LottieProps): Options {
  const playbackRate = props.playbackRate ?? 1;
  if (!Number.isFinite(playbackRate) || playbackRate <= 0) {
    throw new Error(`<Lottie>: playbackRate must be a positive number, got ${playbackRate}`);
  }
  const direction = props.direction ?? "forward";
  if (!DIRECTIONS.includes(direction)) {
    throw new Error(`<Lottie>: direction must be forward, reverse or alternate, got ${direction}`);
  }
  const resizeMode = props.resizeMode ?? "contain";
  if (!RESIZE_MODES.includes(resizeMode)) {
    throw new Error(`<Lottie>: resizeMode must be contain, cover, fill or none, got ${resizeMode}`);
  }
  if (props.segment !== undefined && (props.from !== undefined || props.to !== undefined)) {
    throw new Error("<Lottie>: give segment or from and to, not both");
  }
  const from = props.segment?.[0] ?? props.from ?? null;
  const to = props.segment?.[1] ?? props.to ?? null;
  for (const [label, value] of [["from", from], ["to", to]] as const) {
    if (value !== null && (!Number.isFinite(value) || value < 0)) {
      throw new Error(`<Lottie>: ${label} must be a finite frame from 0, got ${value}`);
    }
  }
  const colors: Record<string, string> = {};
  for (const [key, value] of Object.entries(props.colors ?? {})) {
    if (!COLOR_KEY.test(key)) throw new Error(`<Lottie>: colors key ${key} must be a #rrggbb colour`);
    if (value.trim() === "") throw new Error(`<Lottie>: colors value for ${key} is empty`);
    colors[key.toLowerCase()] = value;
  }
  return { playbackRate, loop: props.loop ?? false, direction, from, to, resizeMode, colors };
}

function dataJson(data: LottieData): string {
  const cached = DATA_JSON.get(data);
  if (cached !== undefined) return cached;
  if (typeof data !== "object" || data === null || Array.isArray(data)) {
    throw new Error(`Lottie: the animation must be an object, got ${describe(data)}`);
  }
  const json = JSON.stringify(data);
  if (typeof json !== "string") throw new Error("Lottie: the animation must be an object");
  DATA_JSON.set(data, json);
  return json;
}

export function useLottieInfo(src: string): () => LottieInfo | null {
  if (typeof src !== "string" || src.length === 0) {
    throw new Error(`useLottieInfo: src must be a non-empty string, not ${JSON.stringify(src)}`);
  }
  if (isLive() || isAudioPass()) return () => null;
  const answer = useKit<LottieInfo | null>("lottie-info", { src }, null);
  return () => answer();
}

export function Lottie(props: LottieProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const info = FrameContext();
  const frame = info.frame;
  const config = ConfigContext();
  const options = optionsOf(props);
  const style: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "100%", ...props.style };
  if (isLive()) return <View style={style} />;
  if ((props.src === undefined) === (props.data === undefined)) {
    throw new Error("<Lottie>: give src or data, not both or neither");
  }
  if (props.src !== undefined && props.src.length === 0) {
    throw new Error("<Lottie>: src must be a non-empty string");
  }
  const slotId = `l${++nextLottieSlot}`;
  const width = typeof style.width === "number" ? style.width : config.width;
  const height = typeof style.height === "number" ? style.height : config.height;
  const size = `${Math.max(1, Math.round(width))}x${Math.max(1, Math.round(height))}`;
  const payload =
    props.src !== undefined
      ? { src: props.src }
      : { data: dataJson(props.data as LottieData) };
  const initialFrame = frame();
  const affine =
    !info.looped &&
    info.loop === undefined &&
    info.animated === undefined &&
    Number.isFinite(info.start) &&
    Number.isFinite(info.rate)
      ? { start: info.start, rate: info.rate, trimBefore: info.trimBefore }
      : null;
  send("supermotion:lottie", {
    id: slotId,
    payload,
    frame: initialFrame,
    fps: config.fps,
    playbackRate: options.playbackRate,
    loop: options.loop,
    direction: options.direction,
    from: options.from,
    to: options.to,
    resizeMode: options.resizeMode,
    colors: options.colors,
    affine,
  });
  if (affine === null) {
    DYNAMIC_SLOTS.set(slotId, { id: slotId, readFrame: frame, lastFrame: initialFrame });
    installFrameListener();
  }
  cleanup(() => {
    DYNAMIC_SLOTS.delete(slotId);
    send("supermotion:lottie-drop", { id: slotId });
  });
  return <Image src={`asset:/.supermotion-lottie/${slotId}_1/${size}`} style={style} />;
}
