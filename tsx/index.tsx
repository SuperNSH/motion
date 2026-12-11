// The authoring API for nsh-motion: a TSX file mounts <Composition> elements,
// the driver selects one by id and steps its frames.
//
//   const frame = useCurrentFrame();
//   return <Text>{`${frame()}`}</Text>;
//
// NSH compiles components untracked, so `useCurrentFrame()` returns an
// accessor: read it inside a JSX expression, never once at the top of a
// component.
import { cleanup, createAnimatedValue, Easing as NshEasing, effect, host, Image, signal, Text, untracked, Video as NshVideo, View } from "nsh";
import type { AnimatedNode, JSX, VideoRef, ViewStyle } from "nsh";

import {
  checkRange,
  fpsOverride,
  isLive,
  type CompositionEntry,
  ConfigContext,
  DEFAULT_CONFIG,
  FrameContext,
  isPreview,
  narrowLoop,
  nextMetadataToken,
  previewOwner,
  previewWindowView,
  propsOverride,
  registerComposition,
  resolveRequest,
  rootFrame,
  selectedComposition,
  type FrameInfo,
  unregisterComposition,
  type VideoConfig,
} from "./host";
import { seedMathRandom } from "./math";
import { kitCall } from "./kit";

export {
  Easing,
  interpolate,
  measureSpring,
  noise,
  random,
  spring,
  springPresets,
  stagger,
  type Extrapolate,
  type InterpolateOptions,
  type MeasureSpringOptions,
  type SpringConfig,
  type SpringOptions,
} from "./math";
export { interpolateColors } from "./color";
export type { AnimatedNode, FrameInfo, VideoConfig };
export {
  transitionSeries,
  transitionSeriesDuration,
  type Transition,
  type TransitionDirection,
  type TransitionItem,
  type TransitionStyle,
} from "./transitions";
export {
  Captions,
  captionPages,
  type CaptionMode,
  type CaptionPage,
  type CaptionPlacement,
  type CaptionPreset,
  type CaptionsProps,
  type CaptionWordState,
} from "./captions";
export {
  captionsFromElevenLabs,
  captionsFromOpenAi,
  captionsFromWhisper,
  chunkCaptions,
  parseSrt,
  parseVtt,
  serializeSrt,
  serializeVtt,
  type CaptionCue,
  type CaptionWord,
  type ChunkCaptionsOptions,
} from "./caption-io";

export * from "./timing";
export * from "./easing";
export * from "./color";
export * from "./noise";
export * from "./keyframes";
export * from "./animate";
export * from "./timeline";
export * from "./camera";
export * from "./text";
export * from "./path";
export * from "./shapes";
export * from "./audio-data";
export * from "./audio-mix";
export * from "./layer";
export * from "./effects";
export * from "./charts";
export * from "./code";
export * from "./blocks";
export * from "./schema";
export { kitCall, useKit } from "./kit";

/** A composition's static description, registered with the driver at mount. */
export type CompositionProps<P extends object = Record<string, unknown>> = {
  /** The driver selects a composition by this id. */
  id: string;
  width: number;
  height: number;
  fps: number;
  durationInFrames: number;
  component: (props: P) => unknown;
  defaultProps?: P;
  /** Reseeds `Math.random` for the video; the last composition given one wins. */
  seed?: number;
  /**
   * What the scene is cleared to: any CSS color, `"transparent"` included. PNG stills and frames, MOV
   * (ProRes 4444 and HEVC with alpha) and WebM (VP9) keep the alpha; H.264, HEVC and ProRes 422 composite over opaque
   * black. Default `"#000000"`.
   */
  background?: string;
  /**
   * Averages `samples` sub-frames per frame across the shutter: 1 to 64 samples, `shutterAngle` above 0 and
   * at most 360 (default 180). Off unless set; `--motion-blur` on the command line overrides it.
   */
  motionBlur?: { samples: number; shutterAngle?: number };
  audio?: { loudness?: number };
  calculateMetadata?: (input: MetadataInput<P>) => MetadataResult<P> | Promise<MetadataResult<P>>;
};

/** Posting is best-effort: a real app preview has no driver listening. */
function send(name: string, data: unknown): void {
  // The preview has no driver: it posts nothing, so an app that only previews needs no host capability.
  if (isLive()) return;
  try {
    host.post(name, data);
  } catch {
    // No host capability: only a real app preview reaches this.
  }
}

export type MediaInfo = {
  duration: number;
  width: number;
  height: number;
  fps: number;
  hasAudio: boolean;
  hasVideo: boolean;
};

export type MetadataInput<P extends object = Record<string, unknown>> = {
  props: P;
  media: (src: string) => Promise<MediaInfo>;
};

export type MetadataResult<P extends object = Record<string, unknown>> = {
  durationInFrames?: number;
  fps?: number;
  width?: number;
  height?: number;
  props?: Partial<P>;
};

type Settings = { width: number; height: number; fps: number; durationInFrames: number };

type Resolution<P extends object> = { settings: Settings; props: Partial<P>; notice?: string };

function registration<P extends object>(props: CompositionProps<P>, settings: Settings) {
  const seed = props.seed;
  return {
    id: props.id,
    width: settings.width,
    height: settings.height,
    fps: settings.fps,
    durationInFrames: settings.durationInFrames,
    seed: typeof seed === "number" && Number.isFinite(seed) ? seed : null,
    background: props.background ?? null,
    motionBlur: props.motionBlur ?? null,
    audio: props.audio ?? null,
  };
}

function wholeValue(id: string, field: string, value: number | undefined, fallback: number): number {
  if (value === undefined) return fallback;
  if (!Number.isFinite(value) || Math.round(value) < 1) {
    throw new Error(`calculateMetadata of "${id}" returned ${field} ${value}: it must be a whole number from 1`);
  }
  return Math.round(value);
}

function positiveValue(id: string, field: string, value: number | undefined, fallback: number): number {
  if (value === undefined) return fallback;
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`calculateMetadata of "${id}" returned ${field} ${value}: it must be a positive number`);
  }
  return value;
}

function resolveSettings<P extends object>(props: CompositionProps<P>, result: MetadataResult<P>): Resolution<P> {
  if (typeof result !== "object" || result === null) {
    throw new Error(`calculateMetadata of "${props.id}" must return an object, got ${String(result)}`);
  }
  return {
    settings: {
      width: wholeValue(props.id, "width", result.width, props.width),
      height: wholeValue(props.id, "height", result.height, props.height),
      fps: fpsOverride ?? positiveValue(props.id, "fps", result.fps, props.fps),
      durationInFrames: wholeValue(props.id, "durationInFrames", result.durationInFrames, props.durationInFrames),
    },
    props: result.props ?? {},
  };
}

function messageOf(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

function mediaInfo(src: string): Promise<MediaInfo> {
  return kitCall<MediaInfo>("media-info", { src });
}

function staticSettings<P extends object>(props: CompositionProps<P>): Settings {
  return {
    width: props.width,
    height: props.height,
    fps: fpsOverride ?? props.fps,
    durationInFrames: props.durationInFrames,
  };
}

function noticeView(message: string): JSX.Element {
  return (
    <View
      style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", padding: 48, backgroundColor: "#000000" }}
    >
      <Text style={{ color: "#ff6b6b", fontSize: 32 }}>{message}</Text>
    </View>
  );
}

function mountComposition<P extends object>(
  props: CompositionProps<P>,
  settings: Settings,
  resolvedProps: () => Partial<P>,
  notice?: string,
): JSX.Element {
  const id = props.id;
  if (typeof props.seed === "number" && Number.isFinite(props.seed)) seedMathRandom(props.seed);
  if (isPreview()) {
    const entry: CompositionEntry = {
      id,
      width: settings.width,
      height: settings.height,
      fps: settings.fps,
      durationInFrames: settings.durationInFrames,
      background: props.background,
      component:
        notice === undefined ? (props.component as unknown as CompositionEntry["component"]) : () => noticeView(notice),
      defaultProps: (props.defaultProps ?? {}) as Record<string, unknown>,
    };
    registerComposition(entry);
    cleanup(() => unregisterComposition(entry));
    // The first registered composition shows the window; when it goes away, the next one shows it.
    return <If when={previewOwner() === id}>{() => previewWindowView()}</If>;
  }
  if (notice !== undefined) return noticeView(notice);
  const config: VideoConfig = {
    width: settings.width,
    height: settings.height,
    fps: settings.fps,
    durationInFrames: settings.durationInFrames,
  };
  // The composition's clock: its value is the frame, so styles read it without JS. It is started
  // at mount, before the driver's first tick at t = 0, and holds its last value after the end.
  const clock = createAnimatedValue(0);
  // A bad duration or fps is left to the driver, which reports it as its own error.
  if (settings.durationInFrames > 0 && Number.isFinite(settings.durationInFrames) && settings.fps > 0 && Number.isFinite(settings.fps)) {
    clock.timing(settings.durationInFrames, {
      duration: (settings.durationInFrames / settings.fps) * 1000,
      easing: NshEasing.linear,
    });
  }
  const Component = props.component;
  const defaults = (props.defaultProps ?? {}) as P;
  const current = () => selectedComposition() === id;
  const merged = () => ({ ...defaults, ...(propsOverride() ?? {}), ...resolvedProps() }) as P;
  return (
    <ConfigContext.Provider value={config}>
      <FrameContext.Provider value={{ ...rootFrame, animated: clock }}>
        <If when={current()}>{() => <Component {...merged()} />}</If>
      </FrameContext.Provider>
    </ConfigContext.Provider>
  );
}

function calculatedComposition<P extends object>(
  props: CompositionProps<P>,
  calculate: (input: MetadataInput<P>) => MetadataResult<P> | Promise<MetadataResult<P>>,
): JSX.Element {
  const id = props.id;
  const token = nextMetadataToken();
  const resolution = signal<Resolution<P> | null>(null);
  send("nsh-motion:composition", { id, token, state: "pending" });
  const resolve = async (): Promise<void> => {
    try {
      const defaults = (props.defaultProps ?? {}) as P;
      const input: MetadataInput<P> = {
        props: { ...defaults, ...(untracked(() => propsOverride()) ?? {}) } as P,
        media: mediaInfo,
      };
      const result = await untracked(() => calculate(input));
      const next = resolveSettings(props, result);
      send("nsh-motion:composition", { ...registration(props, next.settings), token, state: "resolved" });
      resolution.set(next);
    } catch (reason) {
      const message = `calculateMetadata of "${id}" failed: ${messageOf(reason)}`;
      if (isLive()) {
        resolution.set({ settings: staticSettings(props), props: {}, notice: message });
        return;
      }
      send("nsh-motion:composition", { id, token, state: "failed", message });
    }
  };
  if (isLive()) {
    void resolve();
  } else {
    effect(() => {
      if (resolveRequest() === id) void resolve();
    });
  }
  return (
    <If when={resolution() !== null}>
      {() => {
        const next = resolution();
        return next === null ? null : mountComposition(props, next.settings, () => next.props, next.notice);
      }}
    </If>
  );
}

/**
 * Registers a composition with the driver and renders `component` once the
 * driver selects this id. `defaultProps` are the component's props.
 */
export function Composition<P extends object>(props: CompositionProps<P>): JSX.Element {
  if (props.calculateMetadata === undefined) {
    const settings = staticSettings(props);
    send("nsh-motion:composition", registration(props, settings));
    return mountComposition(props, settings, () => ({}));
  }
  return calculatedComposition(props, props.calculateMetadata);
}

/** The props of `Still`: `Composition`'s, without the frame rate and length that it fixes. */
export type StillProps<P extends object = Record<string, unknown>> = Omit<
  CompositionProps<P>,
  "fps" | "durationInFrames" | "calculateMetadata"
>;

/** A one-frame composition at 30 fps: a poster or a thumbnail. Takes the same props as `Composition`. */
export function Still<P extends object>(props: StillProps<P>) {
  return <Composition {...props} fps={30} durationInFrames={1} />;
}

export type SequenceProps = {
  /** First frame of the composition (absolute frames) this sequence shows. */
  from?: number;
  /** Frames it shows; unset: to the end of the composition. */
  durationInFrames?: number;
  trimBefore?: number;
  playbackRate?: number;
  /** A label for the author; the driver does not use it. */
  name?: string;
  /**
   * The children, or a function called inside the sequence with its frame accessor:
   * `{(frame) => <Text>{`${frame()}`}</Text>}` reads the local frame. Read `frame()` inside JSX:
   * the function runs untracked, so a read outside JSX is taken once and never updates.
   */
  children?: JSX.Element | ((frame: () => number) => JSX.Element);
};

/**
 * Mounts its children only while the composition's frame is in
 * `from..from + durationInFrames`. Components inside it get the rebased frame
 * from `useCurrentFrame()`; inline JSX expressions are evaluated in the
 * parent's scope and keep the parent frame, as in Remotion.
 */
export function Sequence(props: SequenceProps) {
  const parent = FrameContext();
  const offset = props.from ?? 0;
  const duration = props.durationInFrames;
  const trimBefore = props.trimBefore ?? 0;
  const playbackRate = props.playbackRate ?? 1;
  if (!Number.isFinite(trimBefore) || trimBefore < 0) {
    throw new Error(`<Sequence>: trimBefore must be a finite number, not below 0, got ${trimBefore}`);
  }
  if (!Number.isFinite(playbackRate) || playbackRate <= 0) {
    throw new Error(`<Sequence>: playbackRate must be a positive number, got ${playbackRate}`);
  }
  const rate = parent.rate * playbackRate;
  const start = parent.toAbsolute(offset);
  const end = duration === undefined ? parent.end : Math.min(parent.end, parent.toAbsolute(offset + duration));
  const info: FrameInfo = {
    frame: () => trimBefore + (parent.frame() - offset) * playbackRate,
    start,
    end,
    rate,
    trimBefore,
    toAbsolute: (localFrame: number) => start + (localFrame - trimBefore) / rate,
    animated: localClock(parent.animated, offset, trimBefore, playbackRate),
    looped: parent.looped,
    loop: narrowLoop(parent.loop, start, duration),
  };
  const shown = () => parent.frame() >= offset && parent.toAbsolute(parent.frame()) < end;
  // A function child runs here, inside the provider, so its frame is the sequence's. It runs
  // untracked, as a component does, so a frame read in its body does not rebuild the subtree.
  const body = () => {
    const children = props.children;
    return typeof children === "function" ? untracked(() => children(info.frame)) : children;
  };
  return (
    <FrameContext.Provider value={info}>
      <If when={shown()}>
        {() => (
          <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%" }}>{body()}</View>
        )}
      </If>
    </FrameContext.Provider>
  );
}

function localClock(
  clock: AnimatedNode | undefined,
  offset: number,
  trimBefore: number,
  playbackRate: number,
): AnimatedNode | undefined {
  if (clock === undefined) return undefined;
  let node = clock.sub(offset);
  if (playbackRate !== 1) node = node.mul(playbackRate);
  if (trimBefore !== 0) node = node.add(trimBefore);
  return node;
}

export type LoopProps = {
  /** Frames in one pass; the local frame wraps at this length. */
  durationInFrames: number;
  /** Passes to play; unset: for as long as the enclosing frame range. */
  times?: number;
  children?: JSX.Element;
};

/**
 * Added to the clock before a loop wraps it: a clock a few ulps under an integer would otherwise wrap to
 * the loop's last frame. The clock's error stays below this for about 2^17 frames (over an hour at 30 fps).
 */
const WRAP_EPSILON = 1 / 64;

/**
 * Plays its children `times` passes of `durationInFrames`, each pass with a local
 * frame from 0. `useAnimatedFrame()` wraps with it. Sound inside a loop plays once per pass, at most 1000 passes.
 */
export function Loop(props: LoopProps) {
  const parent = FrameContext();
  const length = props.durationInFrames;
  const times = props.times ?? Infinity;
  if (!Number.isInteger(length) || length < 1) throw new Error("Loop: durationInFrames must be a positive integer");
  if (times !== Infinity && !(Number.isInteger(times) && times >= 1)) {
    throw new Error("Loop: times must be a positive integer");
  }
  const info: FrameInfo = {
    frame: () => parent.frame() % length,
    start: parent.start,
    end: parent.end,
    rate: parent.rate,
    trimBefore: 0,
    toAbsolute: parent.toAbsolute,
    animated: parent.animated?.add(WRAP_EPSILON).mod(length).sub(WRAP_EPSILON),
    looped: true,
    loop: parent.looped ? undefined : { length, times, start: parent.start, end: parent.end, to: length },
  };
  const shown = () => parent.frame() < times * length;
  return (
    <FrameContext.Provider value={info}>
      <If when={shown()}>
        {() => (
          <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%" }}>{props.children}</View>
        )}
      </If>
    </FrameContext.Provider>
  );
}

export type FreezeProps = {
  /** The frame the children see, in the enclosing frame's terms. */
  frame: number;
  children?: JSX.Element;
};

/**
 * Its children see `frame` at every frame. It does not change when they mount:
 * wrap it in a `<Sequence>` to limit the range.
 */
export function Freeze(props: FreezeProps) {
  const parent = FrameContext();
  // Read on every use, not once here: `frame` may be an expression of the frame.
  const frame = () => {
    const value = props.frame;
    if (!Number.isFinite(value) || value < 0) throw new Error("Freeze: frame must be a finite number, not below 0");
    return value;
  };
  // The effect runs during the frame's settle, so the value is set in the same frame's batches.
  const animated = createAnimatedValue(0);
  effect(() => animated.set(frame()));
  const info: FrameInfo = {
    frame,
    start: parent.start,
    end: parent.end,
    rate: parent.rate,
    trimBefore: 0,
    toAbsolute: parent.toAbsolute,
    animated,
    looped: parent.looped,
    loop: parent.loop,
  };
  return <FrameContext.Provider value={info}>{props.children}</FrameContext.Provider>;
}

export type SeriesItem = {
  /** Frames this item plays. */
  durationInFrames: number;
  /** Frames added to where the item would start; negative overlaps the item before. */
  offset?: number;
  /** The item's content. */
  component: () => JSX.Element;
};

/**
 * Lays the items end to end: each starts where the one before it ended, plus its
 * `offset`. Returns one `<Sequence>` per item, to render where the series goes.
 * A plain function, because a `<Series>` tag cannot read the props of its children.
 * Call it inline, in the JSX where the series renders: each item's `<Sequence>` reads the frame of the
 * place it is made. Called at the top of a component and placed inside a `<Sequence>` elsewhere, the
 * offsets count from the wrong frame.
 */
export function series(items: SeriesItem[]): JSX.Element[] {
  let cursor = 0;
  return items.map((item, index) => {
    const length = item.durationInFrames;
    const offset = item.offset ?? 0;
    if (!Number.isInteger(length) || length < 1) {
      throw new Error(`series: item ${index} needs a positive durationInFrames`);
    }
    if (!Number.isInteger(offset)) throw new Error(`series: item ${index} needs an integer offset`);
    const from = cursor + offset;
    if (from < 0) throw new Error(`series: item ${index} would start before frame 0`);
    cursor = from + length;
    const Item = item.component;
    return (
      <Sequence from={from} durationInFrames={length}>
        <Item />
      </Sequence>
    );
  });
}

export type AbsoluteFillProps = {
  style?: ViewStyle;
  children?: unknown;
};

/** A view covering the whole composition, for stacking layers. */
export function AbsoluteFill(props: AbsoluteFillProps) {
  return (
    <View style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, ...props.style }}>
      {props.children}
    </View>
  );
}

/**
 * The current frame relative to the nearest `<Sequence>` (or composition).
 * Only a component that calls this hook in its own body sees the rebase; an
 * inline expression inside `<Sequence>` is the parent's frame.
 * With motion blur the frame is fractional: wrap it in `Math.floor` before
 * showing it as text, as a counter would otherwise read `12.333`.
 */
export function useCurrentFrame(): () => number {
  return FrameContext().frame;
}

/**
 * The current frame as an animated value, local to the nearest `<Sequence>` like
 * `useCurrentFrame()`. Styles read it natively, so a frame costs no JS:
 * `opacity: frame.interpolate({ inputRange: [0, 30], outputRange: [0, 1], extrapolate: "clamp" })`.
 * Its value at frame `k` is `k` up to a tiny error that grows with `k` (a few thousandths after 20 minutes
 * at 30 fps): use it for continuous styles, never compare it for equality, and use `useCurrentFrame()`
 * for text that shows the frame number.
 */
export function useAnimatedFrame(): AnimatedNode {
  const animated = FrameContext().animated;
  if (animated === undefined) throw new Error("useAnimatedFrame() must be called inside a <Composition>");
  return animated;
}

/** The selected composition's width, height, fps and duration. */
export function useVideoConfig(): VideoConfig {
  return ConfigContext();
}

let nextDelay = 1;
const delays = new Set<number>();

/** Holds the driver's ready gate until `continueRender(handle)`; returns a handle. */
export function delayRender(label?: string): number {
  const handle = nextDelay++;
  delays.add(handle);
  send("nsh-motion:delay-render", { id: handle, label: label ?? null });
  return handle;
}

/** Releases a handle from `delayRender`; other handles still hold the gate. */
export function continueRender(handle: number): void {
  if (!delays.delete(handle)) return;
  send("nsh-motion:continue-render", { id: handle });
}

/** Ends the render with `message`, such as when data a scene needs cannot be loaded. */
export function cancelRender(message: string): void {
  send("nsh-motion:cancel-render", { message });
}

export type SoundProps = {
  /** 0 to 4, or a function of the clip's frame returning that range; 1 unless set. */
  volume?: number | ((frame: number) => number);
  fadeIn?: number;
  fadeOut?: number;
  pan?: number;
  /** 1 is normal speed. Sound takes 0.5 to 2 with its pitch kept (ffmpeg only); `<Video>` plays its picture at this rate too. */
  playbackRate?: number;
  pitch?: number;
  lowpass?: number;
  highpass?: number;
};

export type AudioProps = SoundProps & {
  /** The audio file: a path relative to the app directory (nearest `nsh.json`) or `asset:/…`. */
  src: string;
  /** First frame of the enclosing sequence or composition it plays at. */
  from?: number;
  /** Seconds into the source where playback starts. */
  trimStart?: number;
  /** Seconds into the source where playback ends. */
  trimEnd?: number;
  loop?: boolean;
};

const RATE_TOLERANCE = 1e-9;

const postedAudio = new Set<string>();

const ENVELOPE_POINTS = 64;
const ENVELOPE_TOLERANCE = 0.002;
const MAX_LOOP_CLIPS = 1000;
const MAX_VOLUME = 4;

type Sound = {
  volume: number | ((frame: number) => number);
  fadeIn: number;
  fadeOut: number;
  pan: number;
  playbackRate: number;
  pitch: number;
  lowpass: number | null;
  highpass: number | null;
};

type Gain = { volume: number; envelope: [number, number][] | null };

function soundOf(component: string, props: SoundProps, sequenceRate: number): Sound {
  const volume = props.volume ?? 1;
  if (typeof volume !== "function") checkRange(component, "volume", volume, 0, MAX_VOLUME);
  return {
    volume,
    fadeIn: checkRange(component, "fadeIn", props.fadeIn ?? 0, 0, Number.MAX_SAFE_INTEGER),
    fadeOut: checkRange(component, "fadeOut", props.fadeOut ?? 0, 0, Number.MAX_SAFE_INTEGER),
    pan: checkRange(component, "pan", props.pan ?? 0, -1, 1),
    playbackRate: soundRate(component, props.playbackRate ?? 1, sequenceRate),
    pitch: checkRange(component, "pitch", props.pitch ?? 0, -12, 12),
    lowpass: props.lowpass === undefined ? null : checkRange(component, "lowpass", props.lowpass, 1, 23999),
    highpass: props.highpass === undefined ? null : checkRange(component, "highpass", props.highpass, 1, 23999),
  };
}

function soundRate(component: string, own: number, sequenceRate: number): number {
  const product = own * sequenceRate;
  if (!Number.isFinite(product) || product < 0.5 - RATE_TOLERANCE || product > 2 + RATE_TOLERANCE) {
    throw new Error(
      `${component}: its sound plays at playbackRate ${own} times the sequence rate ${sequenceRate} = ${product}, which must be from 0.5 to 2; set muted for a picture at another speed`,
    );
  }
  return Math.min(2, Math.max(0.5, product));
}

function sampleGain(volume: (frame: number) => number, frames: number): number[] {
  const samples: number[] = [];
  for (let frame = 0; frame < frames; frame++) {
    const value = untracked(() => volume(frame));
    if (!Number.isFinite(value) || value < 0 || value > MAX_VOLUME) {
      throw new Error(
        `volume function returned ${value} at frame ${frame} of its clip: it must return a number from 0 to ${MAX_VOLUME}`,
      );
    }
    samples.push(value);
  }
  return samples;
}

function envelopePoints(samples: number[]): [number, number][] {
  const last = samples.length - 1;
  const indices = [0, last];
  const spans: { from: number; to: number; worst: number; deviation: number }[] = [];
  const addSpan = (from: number, to: number): void => {
    let worst = -1;
    let deviation = 0;
    for (let index = from + 1; index < to; index++) {
      const line = samples[from] + ((samples[to] - samples[from]) * (index - from)) / (to - from);
      const distance = Math.abs(samples[index] - line);
      if (distance > deviation) {
        worst = index;
        deviation = distance;
      }
    }
    if (worst >= 0) spans.push({ from, to, worst, deviation });
  };
  addSpan(0, last);
  while (indices.length < ENVELOPE_POINTS) {
    let widest = -1;
    for (let index = 0; index < spans.length; index++) {
      if (widest < 0 || spans[index].deviation > spans[widest].deviation) widest = index;
    }
    if (widest < 0 || spans[widest].deviation <= ENVELOPE_TOLERANCE) break;
    const [span] = spans.splice(widest, 1);
    indices.push(span.worst);
    addSpan(span.from, span.worst);
    addSpan(span.worst, span.to);
  }
  indices.sort((a, b) => a - b);
  return indices.map((frame): [number, number] => [frame, samples[frame]]);
}

function fadeGain(frame: number, frames: number, fadeIn: number, fadeOut: number): number {
  let gain = 1;
  if (fadeIn > 0 && frame < fadeIn) gain *= raisedCosine(frame / fadeIn);
  const remaining = frames - 1 - frame;
  if (fadeOut > 0 && remaining < fadeOut) gain *= raisedCosine(remaining / fadeOut);
  return gain;
}

function raisedCosine(progress: number): number {
  const t = Math.min(1, Math.max(0, progress));
  return 0.5 - 0.5 * Math.cos(Math.PI * t);
}

function gainOf(sound: Sound, frames: number, fps: number): Gain {
  const fades = sound.fadeIn > 0 || sound.fadeOut > 0;
  if (typeof sound.volume === "number" && !fades) return { volume: sound.volume, envelope: null };
  const level = typeof sound.volume === "number" ? constantLevel(sound.volume) : sound.volume;
  const samples = sampleGain(level, frames).map(
    (value, frame) => value * fadeGain(frame, frames, sound.fadeIn, sound.fadeOut),
  );
  if (samples.every((value) => value === samples[0])) return { volume: samples[0], envelope: null };
  const points = envelopePoints(samples).map(([frame, value]): [number, number] => [frame / fps, value]);
  return { volume: 1, envelope: points };
}

function constantLevel(level: number): (frame: number) => number {
  return () => level;
}

type ClipWindow = { start: number; end: number | null };

function clipWindows(component: string, info: FrameInfo, from: number, durationInFrames: number): ClipWindow[] {
  const shifted = from / info.rate;
  if (info.start + shifted < 0) {
    throw new Error(
      `${component} starts at frame ${info.start + shifted}, before the composition's first frame: a <Sequence> inside a trimBefore sequence whose from is below the trim starts in the frames the trim skips`,
    );
  }
  if (!info.looped) {
    return [{ start: info.start + shifted, end: Number.isFinite(info.end) ? info.end : null }];
  }
  const loop = info.loop;
  if (loop === undefined) {
    throw new Error(
      `${component}: a sound inside a <Loop> nested in another <Loop> is not supported: a clip there has no single place on the timeline`,
    );
  }
  const first = info.start - loop.start + shifted;
  if (first >= loop.length) {
    throw new Error(`${component}: a sound inside a <Loop> starts at its frame ${first}, but a pass is ${loop.length} frames long`);
  }
  const bound = Math.min(loop.end, durationInFrames);
  const fit = Math.max(0, Math.ceil((bound - loop.start) / loop.length));
  const passes = Math.min(loop.times, fit);
  if (passes > MAX_LOOP_CLIPS) {
    throw new Error(
      `${component}: a sound inside a <Loop> needs ${passes} clips: at most ${MAX_LOOP_CLIPS} are allowed; give the loop fewer passes`,
    );
  }
  const windows: ClipWindow[] = [];
  for (let pass = 0; pass < passes; pass++) {
    const passStart = loop.start + pass * loop.length;
    const start = passStart + first;
    const end = Math.min(passStart + loop.to, bound);
    if (start < end) windows.push({ start, end });
  }
  return windows;
}

type AudioClip = {
  src: string;
  trimStart: number;
  trimEnd: number | undefined;
  sound: Sound;
  loop: boolean;
  video: boolean;
};

function postClip(clip: AudioClip, window: ClipWindow, fps: number, durationInFrames: number): void {
  const { start, end } = window;
  const { sound } = clip;
  const playable =
    clip.trimEnd === undefined ? Infinity : ((clip.trimEnd - clip.trimStart) / sound.playbackRate) * fps;
  const fadeOutEnd = sound.fadeOut > 0 && !clip.loop ? start + playable : Infinity;
  const frames = Math.max(1, Math.min(end ?? Infinity, durationInFrames, fadeOutEnd) - start);
  const gain = gainOf(sound, frames, fps);
  const key = [
    clip.src,
    start,
    end,
    clip.trimStart,
    clip.trimEnd,
    gain.volume,
    JSON.stringify(gain.envelope),
    clip.loop,
    clip.video,
    sound.pan,
    sound.playbackRate,
    sound.pitch,
    sound.lowpass,
    sound.highpass,
  ].join("|");
  if (postedAudio.has(key)) return;
  postedAudio.add(key);
  send("nsh-motion:audio", {
    src: clip.src,
    start: start / fps,
    end: end === null ? null : end / fps,
    trimStart: clip.trimStart,
    trimEnd: clip.trimEnd ?? null,
    volume: gain.volume,
    envelope: gain.envelope,
    loop: clip.loop,
    video: clip.video,
    pan: sound.pan,
    playbackRate: sound.playbackRate,
    pitch: sound.pitch,
    lowpass: sound.lowpass,
    highpass: sound.highpass,
  });
}

/**
 * Registers an audio clip with the driver; it renders nothing. The clip plays at its place on the timeline, once per pass inside a `<Loop>`.
 */
export function Audio(props: AudioProps) {
  const info = FrameContext();
  const config = ConfigContext();
  const fps = config.fps > 0 ? config.fps : DEFAULT_CONFIG.fps;
  const from = props.from ?? 0;
  const trimStart = props.trimStart ?? 0;
  const trimEnd = props.trimEnd;
  if (!Number.isFinite(from) || from < 0) throw new Error("<Audio>: from must be a finite number, not below 0");
  if (!Number.isFinite(trimStart) || trimStart < 0) throw new Error("<Audio>: trimStart must be a finite number, not below 0");
  if (trimEnd !== undefined && (!Number.isFinite(trimEnd) || trimEnd <= trimStart)) {
    throw new Error("<Audio>: trimEnd must be a finite number after trimStart");
  }
  const sound = soundOf("<Audio>", props, info.rate);
  const clip: AudioClip = {
    src: props.src,
    trimStart: trimStart + (info.trimBefore / fps) * (props.playbackRate ?? 1),
    trimEnd,
    sound,
    loop: props.loop ?? false,
    video: false,
  };
  for (const window of clipWindows("<Audio>", info, from, config.durationInFrames)) {
    postClip(clip, window, fps, config.durationInFrames);
  }
  return null;
}

export type VideoProps = SoundProps & {
  /** The clip: an imported video file (`import clip from "./clip.mp4"`) or an `asset:/…` URL. */
  src: string;
  style?: ViewStyle;
  /** Seconds skipped at the clip's start. */
  trimStart?: number;
  /** Where the clip ends, in seconds of the clip. */
  trimEnd?: number;
  /** No sound. */
  muted?: boolean;
  /** How the picture fits its box, as the `objectFit` style takes it. Videos are contained unless set. */
  resizeMode?: "fill" | "contain" | "cover" | "none" | "scale-down";
};

/**
 * The URL prefix of a clip's picture. It is an `asset:/` URL, which the access check accepts; the renderer
 * resolves it into the clip's frame. The rest is `<microseconds>/<escaped source>`.
 */
const VIDEO_URL = "asset:/.nsh-motion-video/";

/**
 * The clip's source as one URL path segment, so that the access check sees no `%` or separator in it: the
 * percent-encoding with `~` written for `%`. The renderer reverses it.
 */
function escapeSource(src: string): string {
  return encodeURIComponent(src).replace(/~/g, "%7E").replace(/%/g, "~");
}

/**
 * The clip's time at local frame `frame`, in whole microseconds. A negative frame shows the first frame. The time
 * holds ten microseconds before `trimEnd` (more than the renderer's rounding), so the picture is the last frame before the end, as the audio ends there.
 */
function clipMicros(frame: number, fps: number, rate: number, trimStart: number, trimEnd?: number): number {
  let micros = Math.round((trimStart + (Math.max(frame, 0) / fps) * rate) * 1e6);
  if (trimEnd !== undefined) micros = Math.min(micros, Math.round(trimEnd * 1e6) - 10);
  return micros;
}

/**
 * Shows a frame of a video file at the composition's time. The picture is an `<Image>` whose key names the clip
 * and the time, so the renderer decodes that frame; its sound is posted like `<Audio>`'s unless `muted`.
 */
export function Video(props: VideoProps) {
  const info = FrameContext();
  const config = ConfigContext();
  const fps = config.fps > 0 ? config.fps : DEFAULT_CONFIG.fps;
  const rate = props.playbackRate ?? 1;
  const trimStart = props.trimStart ?? 0;
  const trimEnd = props.trimEnd;
  if (!Number.isFinite(rate) || rate <= 0) throw new Error("<Video>: playbackRate must be a positive number");
  if (!Number.isFinite(trimStart) || trimStart < 0) throw new Error("<Video>: trimStart must be a finite number, not below 0");
  if (trimEnd !== undefined && (!Number.isFinite(trimEnd) || trimEnd <= trimStart)) {
    throw new Error("<Video>: trimEnd must be a finite number after trimStart");
  }
  if (!(props.muted ?? false)) {
    const clip: AudioClip = {
      src: props.src,
      trimStart: trimStart + (info.trimBefore / fps) * (props.playbackRate ?? 1),
      trimEnd,
      sound: soundOf("<Video>", props, info.rate),
      loop: false,
      video: true,
    };
    for (const window of clipWindows("<Video>", info, 0, config.durationInFrames)) {
      postClip(clip, window, fps, config.durationInFrames);
    }
  }
  const frame = useCurrentFrame();
  const time = () => clipMicros(frame(), fps, rate, trimStart, trimEnd);
  // An image has no size of its own before its frame is decoded: the box fills its parent unless `style` sizes it.
  const box = { objectFit: props.resizeMode ?? "contain", width: "100%", height: "100%", ...props.style };
  if (isLive()) {
    // A live app (the preview, or a Player) holds NSH's own player paused at the frame; it plays no sound.
    let player: VideoRef | undefined;
    effect(() => {
      const seconds = time() / 1e6;
      player?.seek(seconds);
    });
    return (
      <NshVideo
        src={props.src}
        ref={(node: VideoRef | null) => {
          player = node ?? undefined;
          node?.seek(time() / 1e6);
        }}
        paused
        muted
        style={box}
      />
    );
  }
  // The key is read in JSX, so the picture follows the frame.
  const picture = () => `${VIDEO_URL}${time()}/${escapeSource(props.src)}`;
  return <Image src={picture()} style={box} />;
}

export type ImgProps = {
  src: string;
  style?: ViewStyle;
};

/** NSH's `Image` with the same props; the renderer's image preload gates on it. */
export function Img(props: ImgProps) {
  return <Image src={props.src} style={props.style} />;
}
