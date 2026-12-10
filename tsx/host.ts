// Shared state between the authoring API and the driver: the current frame,
// the selected composition, and the messages posted to the host.
import { context, host, signal, type AnimatedNode } from "nsh";

/** Where a subtree sits on the composition's timeline, in frames. */
export type FrameInfo = {
  /** The frame relative to the subtree's start. */
  frame: () => number;
  /** Absolute frame where the subtree starts. */
  start: number;
  /** Absolute frame where it ends (exclusive); `Infinity` without a duration. */
  end: number;
  /** The same frame as an animated value, read by styles without JS; absent outside a composition. */
  animated?: AnimatedNode;
  /** Inside a `<Loop>`: the frame wraps, so the subtree has no single place on the timeline. */
  looped: boolean;
};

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

host.on("nsh-motion:frame", (value: unknown) => {
  currentFrame.set(Number(value));
});
host.on("nsh-motion:select", (value: unknown) => {
  selected.set(String(value));
});
host.on("nsh-motion:props", (value: unknown) => {
  driverProps.set(value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null);
});

/** Reads the composition the driver selected; `null` before it selects one. */
export const selectedComposition = selected;
/** Props the renderer overrides the composition's defaults with. */
export const propsOverride = driverProps;
/** The frame context outside any composition: absolute frames. */
export const rootFrame: FrameInfo = { frame: () => currentFrame(), start: 0, end: Infinity, looped: false };
export const FrameContext = context<FrameInfo>(rootFrame);
export const ConfigContext = context<VideoConfig>(DEFAULT_CONFIG);
