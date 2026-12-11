// The authoring API for nsh-motion: a TSX file mounts <Composition> elements,
// the driver selects one by id and steps its frames.
//
//   const frame = useCurrentFrame();
//   return <Text>{`${frame()}`}</Text>;
//
// NSH compiles components untracked, so `useCurrentFrame()` returns an
// accessor: read it inside a JSX expression, never once at the top of a
// component.
import { cleanup, createAnimatedValue, Easing as NshEasing, effect, Image, signal, Text, untracked, View } from "nsh";
import type { AnimatedNode, JSX, ViewStyle } from "nsh";

import {
  fpsOverride,
  isLive,
  type CompositionEntry,
  ConfigContext,
  DEFAULT_CONFIG,
  FrameContext,
  isPreview,
  narrowLoop,
  nextMetadataToken,
  postStudio,
  previewOwner,
  previewWindowView,
  propsOverride,
  registerComposition,
  resolveRequest,
  rootFrame,
  selectedComposition,
  send,
  type FrameInfo,
  unregisterComposition,
  type VideoConfig,
} from "./host";
import { clipWindows, postClip, soundOf, type AudioClip, type SoundProps } from "./gain";
import { seedMathRandom } from "./math";
import { kitCall } from "./kit";
import type { MediaInfo } from "./video";
import type { SchemaType } from "./schema";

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
  linearTiming,
  springTiming,
  transitionSeries,
  transitionSeriesDuration,
  useTransitionProgress,
  type LinearTiming,
  type SpringTiming,
  type Transition,
  type TransitionDirection,
  type TransitionItem,
  type TransitionStyle,
  type TransitionTiming,
  type TransitionType,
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
export * from "./lottie";
export * from "./three";
export * from "./morph";
export * from "./tex";
export * from "./geo";
export * from "./fonts";
export * from "./narration";
export { AnimatedImage, useMediaInfo, Video, type AnimatedImageProps, type MediaInfo, type VideoProps, type VideoSource } from "./video";
export { kitCall, useKit } from "./kit";
export type { SoundProps } from "./gain";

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
  schema?: SchemaType<unknown>;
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
    schema: props.schema?.describe() ?? null,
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
  if (props.schema !== undefined && (props.schema === null || typeof props.schema.parse !== "function")) {
    throw new Error(`Composition "${id}" takes a schema from Schema.object({...}), got ${String(props.schema)}`);
  }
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
      schema: props.schema,
    };
    registerComposition(entry);
    cleanup(() => unregisterComposition(entry));
    // The first registered composition shows the window; when it goes away, the next one shows it.
    return <If when={previewOwner() === id}>{() => previewWindowView()}</If>;
  }
  postStudio({ kind: "composition", id, defaults: props.defaultProps ?? {} });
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
  const checked = (): P | null => {
    if (props.schema === undefined) return merged();
    try {
      return props.schema.parse(merged()) as P;
    } catch (error) {
      cancelRender(`Composition "${id}": ${error instanceof Error ? error.message : String(error)}`);
      return null;
    }
  };
  return (
    <ConfigContext.Provider value={config}>
      <FrameContext.Provider value={{ ...rootFrame, animated: clock }}>
        <If when={current()}>
          {() => {
            const values = checked();
            return values === null ? null : <Component {...values} />;
          }}
        </If>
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
  const depth = (parent.depth ?? 0) + 1;
  postStudio({ kind: "sequence", name: props.name ?? null, from: start, end: Number.isFinite(end) ? end : null, depth });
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
    depth,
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

export type ImgProps = {
  src: string;
  style?: ViewStyle;
};

/** NSH's `Image` with the same props; the renderer's image preload gates on it. */
export function Img(props: ImgProps) {
  return <Image src={props.src} style={props.style} />;
}
