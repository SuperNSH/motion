// The authoring API for nsh-motion: a TSX file mounts <Composition> elements,
// the driver selects one by id and steps its frames.
//
//   const frame = useCurrentFrame();
//   return <Text>{`${frame()}`}</Text>;
//
// NSH compiles components untracked, so `useCurrentFrame()` returns an
// accessor: read it inside a JSX expression, never once at the top of a
// component.
import { cleanup, createAnimatedValue, Easing as NshEasing, effect, Image, untracked, View } from "nsh";
import type { AnimatedNode, JSX, ViewStyle } from "nsh";

import {
  fpsOverride,
  isLive,
  type CompositionEntry,
  ConfigContext,
  DEFAULT_CONFIG,
  FrameContext,
  isPreview,
  previewOwner,
  previewWindowView,
  propsOverride,
  registerComposition,
  rootFrame,
  selectedComposition,
  send,
  type FrameInfo,
  unregisterComposition,
  type VideoConfig,
} from "./host";
import { gainOf } from "./gain";
import { seedMathRandom } from "./math";

export {
  Easing,
  interpolate,
  interpolateColors,
  measureSpring,
  noise,
  random,
  spring,
  stagger,
  type Extrapolate,
  type InterpolateOptions,
  type MeasureSpringOptions,
  type SpringConfig,
  type SpringOptions,
} from "./math";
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
  parseSrt,
  parseVtt,
  type CaptionPage,
  type CaptionsProps,
  type CaptionWord,
} from "./captions";

export * from "./timing";
export * from "./easing";
export * from "./color";
export * from "./noise";
export * from "./keyframes";
export * from "./animate";
export * from "./timeline";
export * from "./camera";
export * from "./caption-io";
export * from "./text";
export * from "./path";
export * from "./shapes";
export * from "./audio-data";
export * from "./layer";
export * from "./effects";
export * from "./charts";
export * from "./code";
export * from "./blocks";
export * from "./schema";
export * from "./video";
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
};

/**
 * Registers a composition with the driver and renders `component` once the
 * driver selects this id. `defaultProps` are the component's props.
 */
export function Composition<P extends object>(props: CompositionProps<P>) {
  const id = props.id;
  const seed = props.seed;
  // `--fps` overrides the composition's own frame rate everywhere below: the registration, the window, the clock.
  const fps = fpsOverride ?? props.fps;
  // Every mount registers; the driver rejects two compositions with one id.
  send("nsh-motion:composition", {
    id,
    width: props.width,
    height: props.height,
    fps,
    durationInFrames: props.durationInFrames,
    seed: typeof seed === "number" && Number.isFinite(seed) ? seed : null,
    background: props.background ?? null,
    motionBlur: props.motionBlur ?? null,
  });
  if (typeof seed === "number" && Number.isFinite(seed)) seedMathRandom(seed);
  if (isPreview()) {
    const entry: CompositionEntry = {
      id,
      width: props.width,
      height: props.height,
      fps,
      durationInFrames: props.durationInFrames,
      background: props.background,
      component: props.component as unknown as CompositionEntry["component"],
      defaultProps: (props.defaultProps ?? {}) as Record<string, unknown>,
    };
    registerComposition(entry);
    cleanup(() => unregisterComposition(entry));
    // The first registered composition shows the window; when it goes away, the next one shows it.
    return <If when={previewOwner() === id}>{() => previewWindowView()}</If>;
  }
  const config: VideoConfig = {
    width: props.width,
    height: props.height,
    fps,
    durationInFrames: props.durationInFrames,
  };
  // The composition's clock: its value is the frame, so styles read it without JS. It is started
  // at mount, before the driver's first tick at t = 0, and holds its last value after the end.
  const clock = createAnimatedValue(0);
  // A bad duration or fps is left to the driver, which reports it as its own error.
  if (props.durationInFrames > 0 && Number.isFinite(props.durationInFrames) && fps > 0 && Number.isFinite(fps)) {
    clock.timing(props.durationInFrames, {
      duration: (props.durationInFrames / fps) * 1000,
      easing: NshEasing.linear,
    });
  }
  const Component = props.component;
  const defaults = (props.defaultProps ?? {}) as P;
  const current = () => selectedComposition() === id;
  // The renderer's --props override wins over the defaults; read in JSX so a
  // late message still re-renders the mounted composition.
  const merged = () => ({ ...defaults, ...(propsOverride() ?? {}) }) as P;
  return (
    <ConfigContext.Provider value={config}>
      <FrameContext.Provider value={{ ...rootFrame, animated: clock }}>
        <If when={current()}>{() => <Component {...merged()} />}</If>
      </FrameContext.Provider>
    </ConfigContext.Provider>
  );
}

/** The props of `Still`: `Composition`'s, without the frame rate and length that it fixes. */
export type StillProps<P extends object = Record<string, unknown>> = Omit<
  CompositionProps<P>,
  "fps" | "durationInFrames"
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
  const start = parent.start + offset;
  const end = duration === undefined ? parent.end : Math.min(parent.end, start + duration);
  const info: FrameInfo = {
    frame: () => parent.frame() - offset,
    start,
    end,
    animated: parent.animated?.sub(offset),
    looped: parent.looped,
  };
  const shown = () => parent.frame() >= offset && parent.start + parent.frame() < end;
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
 * frame from 0. `useAnimatedFrame()` wraps with it. Audio is not supported inside a loop.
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
    animated: parent.animated?.add(WRAP_EPSILON).mod(length).sub(WRAP_EPSILON),
    looped: true,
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
    animated,
    looped: parent.looped,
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

export type AudioProps = {
  /** The audio file: a path relative to the app directory (nearest `nsh.json`) or `asset:/…`. */
  src: string;
  /** First frame of the composition it plays at. */
  from?: number;
  /** Seconds into the source where playback starts. */
  trimStart?: number;
  /** Seconds into the source where playback ends. */
  trimEnd?: number;
  /** 0..1; 1 unless set. */
  volume?: number | ((frame: number) => number);
  loop?: boolean;
};

const postedAudio = new Set<string>();

/**
 * Posts an audio clip to the driver once, at its place on the timeline: `from` frames into the enclosing
 * sequence. `video` marks the sound of a `<Video>`, which the render skips when its file has no audio track.
 */
function postAudio(info: FrameInfo, fps: number, durationInFrames: number, clip: AudioClip): void {
  const start = info.start + clip.from;
  const end = info.end === Infinity ? null : info.end;
  const frames = Math.max(1, Math.min(info.end, durationInFrames) - start);
  const gain = gainOf("<Audio>", clip.volume, 0, frames, fps);
  const key = [
    clip.src,
    start,
    end,
    clip.trimStart,
    clip.trimEnd,
    gain.volume,
    JSON.stringify(gain.envelope),
    clip.loop,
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
  });
}

/** A clip as `postAudio` takes it: the composition frame it starts at, its trims and gain. */
type AudioClip = {
  src: string;
  from: number;
  trimStart: number;
  trimEnd?: number;
  volume: number | ((frame: number) => number);
  loop: boolean;
};

/**
 * Registers an audio clip with the driver; it renders nothing. Clips play
 * from the composition's frame `from` (shifted by enclosing sequences).
 */
export function Audio(props: AudioProps) {
  const info = FrameContext();
  if (info.looped) {
    throw new Error("<Audio> inside <Loop> is not supported: a looped clip has no single place on the timeline");
  }
  const config = ConfigContext();
  const fps = config.fps > 0 ? config.fps : DEFAULT_CONFIG.fps;
  postAudio(info, fps, config.durationInFrames, {
    src: props.src,
    from: props.from ?? 0,
    trimStart: props.trimStart ?? 0,
    trimEnd: props.trimEnd,
    volume: props.volume ?? 1,
    loop: props.loop ?? false,
  });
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
