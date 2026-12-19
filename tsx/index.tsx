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
  registerSequence,
  resolveRequest,
  rootFrame,
  selectedComposition,
  send,
  type FrameInfo,
  type SequenceEntry,
  unregisterComposition,
  type VideoConfig,
  unregisterSequence,
} from "./host";
import { clipWindows, postClip, soundOf, type AudioClip, type SoundProps } from "./gain";
import { seedMathRandom } from "./math";
import { styleOf, type StyleProp } from "./style";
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
  type EasingFn,
  type Extrapolate,
  type InterpolateOptions,
  type MeasureSpringOptions,
  type SpringConfig,
  type SpringOptions,
} from "./math";
export { interpolateColors } from "./color";
export type { AnimatedNode, FrameInfo, StyleProp, VideoConfig };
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
  type CaptionMetadata,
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
export * from "./runtime-shader";
export * from "./glossy";
export * from "./morph";
export * from "./tex";
export * from "./geo";
export * from "./fonts";
export * from "./narration";
export {
  DEFAULT_STYLE_ID,
  resolveStyle,
  STYLE_IDS,
  stylePresets,
  styleSchema,
  toBlockTheme,
  toCaptionTheme,
  contrastRatio,
  readableInk,
  toChartTheme,
  toGeoTheme,
  useTheme,
  type CaptionTheme,
  type CubicBezier,
  type CustomChartPalette,
  type MotionTheme,
  type StyleBackground,
  type StyleBackgroundKind,
  type StyleCaption,
  type StyleCut,
  type StyleId,
  type StyleMotion,
  type StylePalette,
  type StylePreset,
  type StyleRegister,
  type StyleScale,
  type StyleStatus,
  type StyleSurface,
  type StyleTypography,
} from "./styles";
export { ThemeProvider, type ThemeProviderProps } from "./theme";
export { AnimatedImage, useMediaInfo, Video, type AnimatedImageProps, type MediaInfo, type VideoProps, type VideoSource } from "./video";
export { kitCall, readGzipText, useGzipText, useKit } from "./kit";
export type { LoopVolumeCurveBehavior, SoundProps, VoiceDuck } from "./gain";

export type CompositionProps<P extends object = Record<string, unknown>> = {
  id: string;
  width: number;
  height: number;
  fps: number;
  durationInFrames: number;
  component: (props: P) => unknown;
  defaultProps?: P;
  seed?: number;
  background?: string;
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
  const clock = createAnimatedValue(0);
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
  send("supermotion:composition", { id, token, state: "pending" });
  const resolve = async (): Promise<void> => {
    try {
      const defaults = (props.defaultProps ?? {}) as P;
      const input: MetadataInput<P> = {
        props: { ...defaults, ...(untracked(() => propsOverride()) ?? {}) } as P,
        media: mediaInfo,
      };
      const result = await untracked(() => calculate(input));
      const next = resolveSettings(props, result);
      send("supermotion:composition", { ...registration(props, next.settings), token, state: "resolved" });
      resolution.set(next);
    } catch (reason) {
      const message = `calculateMetadata of "${id}" failed: ${messageOf(reason)}`;
      if (isLive()) {
        resolution.set({ settings: staticSettings(props), props: {}, notice: message });
        return;
      }
      send("supermotion:composition", { id, token, state: "failed", message });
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

export function Composition<P extends object>(props: CompositionProps<P>): JSX.Element {
  if (props.calculateMetadata === undefined) {
    const settings = staticSettings(props);
    send("supermotion:composition", registration(props, settings));
    return mountComposition(props, settings, () => ({}));
  }
  return calculatedComposition(props, props.calculateMetadata);
}

export type StillProps<P extends object = Record<string, unknown>> = Omit<
  CompositionProps<P>,
  "fps" | "durationInFrames" | "calculateMetadata"
>;

export function Still<P extends object>(props: StillProps<P>) {
  return <Composition {...props} fps={30} durationInFrames={1} />;
}

export type SequenceProps = {
  premountFor?: number;
  postmountFor?: number;
  layout?: "absolute-fill" | "none";
  from?: number;
  durationInFrames?: number;
  trimBefore?: number;
  playbackRate?: number;
  name?: string;
  children?: JSX.Element | ((frame: () => number) => JSX.Element);
};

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
  const premountFor = props.premountFor ?? 0;
  const postmountFor = props.postmountFor ?? 0;
  for (const [name, value] of [["premountFor", premountFor], ["postmountFor", postmountFor]] as const) {
    if (!Number.isFinite(value) || value < 0) {
      throw new Error(`<Sequence>: ${name} must be a finite number, not below 0, got ${value}`);
    }
  }
  const layout = props.layout ?? "absolute-fill";
  if (layout !== "absolute-fill" && layout !== "none") {
    throw new Error(`<Sequence>: layout must be "absolute-fill" or "none", got ${String(layout)}`);
  }
  const rate = parent.rate * playbackRate;
  const start = parent.toAbsolute(offset);
  const end = duration === undefined ? parent.end : Math.min(parent.end, parent.toAbsolute(offset + duration));
  const empty = duration !== undefined && !(duration > 0);
  const lastLocal = duration === undefined ? Infinity : Math.max(trimBefore, trimBefore + (duration - 1) * playbackRate);
  const raw = (): number => trimBefore + (parent.frame() - offset) * playbackRate;
  const held = premountFor > 0 || postmountFor > 0;
  const depth = (parent.depth ?? 0) + 1;
  postStudio({ kind: "sequence", name: props.name ?? null, from: start, end: Number.isFinite(end) ? end : null, depth });
  if (isPreview()) {
    const entry: SequenceEntry = { name: props.name ?? null, from: start, end: Number.isFinite(end) ? end : null, depth };
    registerSequence(entry);
    cleanup(() => unregisterSequence(entry));
  }
  const info: FrameInfo = {
    frame: held ? () => Math.min(lastLocal, Math.max(trimBefore, raw())) : raw,
    start,
    end,
    rate,
    trimBefore,
    toAbsolute: (localFrame: number) => start + (localFrame - trimBefore) / rate,
    animated: holdClock(localClock(parent.animated, offset, trimBefore, playbackRate), held, trimBefore, lastLocal),
    looped: parent.looped,
    loop: narrowLoop(parent.loop, start, duration),
    depth,
  };
  const active = () => parent.frame() >= offset && parent.toAbsolute(parent.frame()) < end;
  const mounted = () =>
    !empty && parent.frame() >= offset - premountFor && parent.toAbsolute(parent.frame() - postmountFor) < end;
  // why: NSH runs components untracked, so a function child must run inside the provider to read the sequence frame.
  const body = () => {
    const children = props.children;
    return typeof children === "function" ? untracked(() => children(info.frame)) : children;
  };
  return (
    <FrameContext.Provider value={info}>
      <If when={held ? mounted() : active()}>
        {() => {
          if (layout === "none" && !held) return body();
          const fill = layout === "none" ? {} : FILL;
          return <View style={held ? { ...fill, opacity: active() ? 1 : 0 } : fill}>{body()}</View>;
        }}
      </If>
    </FrameContext.Provider>
  );
}

const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "100%" };

function holdClock(clock: AnimatedNode | undefined, held: boolean, first: number, last: number): AnimatedNode | undefined {
  if (clock === undefined || !held) return clock;
  if (last <= first) return clock.mul(0).add(first);
  if (!Number.isFinite(last)) {
    return clock.interpolate({
      inputRange: [first, first + 1],
      outputRange: [first, first + 1],
      extrapolateLeft: "clamp",
      extrapolateRight: "extend",
    });
  }
  return clock.interpolate({ inputRange: [first, last], outputRange: [first, last], extrapolate: "clamp" });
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
  durationInFrames: number;
  times?: number;
  layout?: "absolute-fill" | "none";
  children?: JSX.Element;
};

// why: NSH's animated clock drifts a few ulps under an integer, which would wrap a loop to its last frame.
const WRAP_EPSILON = 1 / 64;

export function Loop(props: LoopProps) {
  const parent = FrameContext();
  const length = props.durationInFrames;
  const times = props.times ?? Infinity;
  if (!Number.isInteger(length) || length < 1) throw new Error("Loop: durationInFrames must be a positive integer");
  if (times !== Infinity && !(Number.isInteger(times) && times >= 1)) {
    throw new Error("Loop: times must be a positive integer");
  }
  const layout = props.layout ?? "absolute-fill";
  if (layout !== "absolute-fill" && layout !== "none") {
    throw new Error(`Loop: layout must be "absolute-fill" or "none", got ${String(layout)}`);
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
        {() => (layout === "none" ? props.children : <View style={FILL}>{props.children}</View>)}
      </If>
    </FrameContext.Provider>
  );
}

export type FreezeProps = {
  frame: number;
  children?: JSX.Element;
};

export function Freeze(props: FreezeProps) {
  const parent = FrameContext();
  const frame = () => {
    const value = props.frame;
    if (!Number.isFinite(value) || value < 0) throw new Error("Freeze: frame must be a finite number, not below 0");
    return value;
  };
  // why: NSH runs effects during the frame's settle, so the value lands in the same frame's batches.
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
  durationInFrames: number;
  offset?: number;
  layout?: "absolute-fill" | "none";
  component: () => JSX.Element;
};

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
      <Sequence from={from} durationInFrames={length} layout={item.layout}>
        <Item />
      </Sequence>
    );
  });
}

export type AbsoluteFillProps = {
  style?: StyleProp;
  children?: unknown;
};

export function AbsoluteFill(props: AbsoluteFillProps) {
  return (
    <View style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, ...styleOf(props.style) }}>
      {props.children}
    </View>
  );
}

export function useCurrentFrame(): () => number {
  return FrameContext().frame;
}

export function useAnimatedFrame(): AnimatedNode {
  const animated = FrameContext().animated;
  if (animated === undefined) throw new Error("useAnimatedFrame() must be called inside a <Composition>");
  return animated;
}

export function useVideoConfig(): VideoConfig {
  return ConfigContext();
}

let nextDelay = 1;
const delays = new Set<number>();

export function delayRender(label?: string): number {
  const handle = nextDelay++;
  delays.add(handle);
  send("supermotion:delay-render", { id: handle, label: label ?? null });
  return handle;
}

export function continueRender(handle: number): void {
  if (!delays.delete(handle)) return;
  send("supermotion:continue-render", { id: handle });
}

export function cancelRender(message: string): void {
  send("supermotion:cancel-render", { message });
}


export type AudioProps = SoundProps & {
  src: string;
  from?: number;
  trimStart?: number;
  trimEnd?: number;
  loop?: boolean;
};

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
  style?: StyleProp;
};

export function Img(props: ImgProps) {
  return <Image src={props.src} style={styleOf(props.style)} />;
}
