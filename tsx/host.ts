// Shared state between the authoring API and the driver: the current frame,
// the selected composition, and the messages posted to the host.
import { context, host, signal, untracked, type AnimatedNode } from "nsh";
import type { SchemaType } from "./schema";

/** Where a subtree sits on the composition's timeline, in frames. */
export type FrameInfo = {
  /** The frame relative to the subtree's start. */
  frame: () => number;
  /** Absolute frame where the subtree starts. */
  start: number;
  /** Absolute frame where it ends (exclusive); `Infinity` without a duration. */
  end: number;
  rate: number;
  trimBefore: number;
  toAbsolute: (localFrame: number) => number;
  /** The same frame as an animated value, read by styles without JS; absent outside a composition. */
  animated?: AnimatedNode;
  /** Inside a `<Loop>`: the frame wraps, so the subtree has no single place on the timeline. */
  looped: boolean;
  loop?: LoopSpan;
  depth?: number;
};

export type LoopSpan = { length: number; times: number; start: number; end: number; to: number };

export function narrowLoop(
  loop: LoopSpan | undefined,
  start: number,
  durationInFrames: number | undefined,
): LoopSpan | undefined {
  if (loop === undefined || durationInFrames === undefined) return loop;
  return { ...loop, to: Math.min(loop.to, start - loop.start + durationInFrames) };
}

export function checkRange(component: string, prop: string, value: number, min: number, max: number): number {
  if (!Number.isFinite(value) || value < min || value > max) {
    const range =
      max === Number.MAX_SAFE_INTEGER ? `a finite number of ${min} or more` : `a finite number from ${min} to ${max}`;
    throw new Error(`${component}: ${prop} must be ${range}, got ${value}`);
  }
  return value;
}

/** What `useVideoConfig` returns: the selected composition's settings. */
export type VideoConfig = {
  width: number;
  height: number;
  fps: number;
  durationInFrames: number;
};

export const DEFAULT_CONFIG: VideoConfig = { width: 1920, height: 1080, fps: 30, durationInFrames: 0 };

const currentFrame = signal(0);
const selected = signal<string | null>(null);
const driverProps = signal<Record<string, unknown> | null>(null);

host.on("supermotion:frame", (value: unknown) => {
  currentFrame.set(Number(value));
});
host.on("supermotion:select", (value: unknown) => {
  selected.set(String(value));
});
host.on("supermotion:props", (value: unknown) => {
  driverProps.set(value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null);
});

const resolveRequested = signal<string | null>(null);
host.on("supermotion:resolve", (value: unknown) => {
  resolveRequested.set(String(value));
});
export const resolveRequest = resolveRequested;

let audioPass = false;
host.on("supermotion:audio-pass", (value: unknown) => {
  audioPass = value === true;
});
host.on("supermotion:audio-sweep", (value: unknown) => {
  if (Array.isArray(value) && value.length === 2) {
    const start = Number(value[0]);
    const end = Number(value[1]);
    for (let frame = start; frame < end; frame++) currentFrame.set(frame);
  }
});

export function isAudioPass(): boolean {
  return audioPass;
}

let metadataTokens = 0;

export function nextMetadataToken(): number {
  metadataTokens += 1;
  return metadataTokens;
}

/** Reads the composition the driver selected; `null` before it selects one. */
export const selectedComposition = selected;
/** Props the renderer overrides the composition's defaults with. */
export const propsOverride = driverProps;
/** The frame context outside any composition: absolute frames. */
export function absoluteFrame(frame: number): number {
  return frame;
}

let subframeOffset: number | null = null;

export function withSubframe<T>(offset: number, fn: () => T): T {
  const prev = subframeOffset;
  subframeOffset = offset;
  try {
    return fn();
  } finally {
    subframeOffset = prev;
  }
}

export const rootFrame: FrameInfo = {
  frame: () => (subframeOffset !== null ? untracked(currentFrame) + subframeOffset : currentFrame()),
  start: 0,
  end: Infinity,
  rate: 1,
  trimBefore: 0,
  toAbsolute: absoluteFrame,
  looped: false,
};
export const FrameContext = context<FrameInfo>(rootFrame);
export const ConfigContext = context<VideoConfig>(DEFAULT_CONFIG);

/** A composition as the preview lists it: what its `<Composition>` gave, with its component. */
export type CompositionEntry = {
  id: string;
  width: number;
  height: number;
  fps: number;
  durationInFrames: number;
  /** What the stage is cleared to; black unless the composition sets one. */
  background?: string;
  /** The component the composition renders, and the props it takes when none are given. */
  component: (props: Record<string, unknown>) => unknown;
  defaultProps: Record<string, unknown>;
  schema?: SchemaType<unknown>;
};

let previewing = false;
let live = false;
let previewView: (() => unknown) | null = null;
const registry = signal<CompositionEntry[]>([]);

/** The frame rate `--fps` gives a render: the bundle's prelude sets it before any module runs. Undefined otherwise. */
export const fpsOverride: number | undefined = (globalThis as { __superMotionFps?: number }).__superMotionFps;

/** Called by preview.ts before the entry runs: from then on compositions register, and nothing is posted to a host. */
export function enablePreview(): void {
  previewing = true;
  live = true;
}

/** Marks the app as live (the preview, or an app that imports supermotion/player): nothing is posted, and `<Video>` shows NSH's own player. */
export function enableLive(): void {
  live = true;
}

/** Whether the app runs live rather than being rendered: a preview, or an app with a `<Player>`. */
export function isLive(): boolean {
  return live;
}

/** Whether this app is the preview window, which `enablePreview` made so. */
export function isPreview(): boolean {
  return previewing;
}

export type SequenceEntry = {
  name: string | null;
  from: number;
  end: number | null;
  depth: number;
};

const sequences = signal<SequenceEntry[]>([]);

export const previewSequences = sequences;

export function registerSequence(entry: SequenceEntry): void {
  sequences.set([...untracked(() => sequences()), entry]);
}

export function unregisterSequence(entry: SequenceEntry): void {
  const list = untracked(() => sequences());
  if (list.includes(entry)) sequences.set(list.filter((item) => item !== entry));
}

/** Sets the view the preview window shows, which the owning composition renders. */
export function setPreviewView(view: () => unknown): void {
  previewView = view;
}

/** The preview window's view, or nothing before preview.ts sets it. */
export function previewWindowView(): unknown {
  return previewView === null ? null : previewView();
}

/** The compositions the preview has registered, in the order they mounted, with their latest settings. */
export const previewCompositions = registry;

/** The id of the composition that shows the preview window: the first one registered, so it moves on when that one goes. */
export function previewOwner(): string | null {
  return registry()[0]?.id ?? null;
}

// The order each id was first registered in, for the session. A composition that is re-rendered (its old entry
// removed, a new one added) keeps its place, so the window keeps its owner.
const firstSeen = new Map<string, number>();

/**
 * Adds a composition, or replaces the one with its id (a reload that changed it, or a duplicate id). The list is
 * kept in first-seen order, so the first one is the owner.
 */
export function registerComposition(entry: CompositionEntry): void {
  if (!firstSeen.has(entry.id)) firstSeen.set(entry.id, firstSeen.size);
  const others = untracked(() => registry()).filter((item) => item.id !== entry.id);
  const list = [...others, entry];
  list.sort((a, b) => (firstSeen.get(a.id) ?? 0) - (firstSeen.get(b.id) ?? 0));
  registry.set(list);
}

/**
 * Removes `entry` if it is still the registered object. A composition that was replaced or renamed unregisters
 * its old object, which then does nothing to the one that took its place.
 */
export function unregisterComposition(entry: CompositionEntry): void {
  const list = untracked(() => registry());
  if (list.includes(entry)) registry.set(list.filter((item) => item !== entry));
}

function isStudio(): boolean {
  return (globalThis as { __superMotionStudio?: unknown }).__superMotionStudio === true;
}

const STUDIO_POST = "supermotion:studio";

export function postStudio(data: unknown): void {
  if (!isStudio()) return;
  host.post(STUDIO_POST, data);
}

export function send(name: string, data: unknown): void {
  if (isLive()) return;
  try {
    host.post(name, data);
  } catch {
    return;
  }
}
