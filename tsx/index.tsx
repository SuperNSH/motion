// The authoring API for nsh-motion: a TSX file mounts <Composition> elements,
// the driver selects one by id and steps its frames.
//
//   const frame = useCurrentFrame();
//   return <Text>{`${frame()}`}</Text>;
//
// NSH compiles components untracked, so `useCurrentFrame()` returns an
// accessor: read it inside a JSX expression, never once at the top of a
// component.
import { host, Image, View } from "nsh";
import type { ViewStyle } from "nsh";

import {
  ConfigContext,
  DEFAULT_CONFIG,
  FrameContext,
  propsOverride,
  selectedComposition,
  type FrameInfo,
  type VideoConfig,
} from "./host";
import { seedMathRandom } from "./math";

export {
  Easing,
  interpolate,
  noise,
  random,
  spring,
  stagger,
  type Extrapolate,
  type InterpolateOptions,
  type SpringConfig,
  type SpringOptions,
} from "./math";
export type { FrameInfo, VideoConfig };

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
};

/** Posting is best-effort: a real app preview has no driver listening. */
function send(name: string, data: unknown): void {
  try {
    host.post(name, data);
  } catch {
    // No host capability: only a real app preview reaches this.
  }
}

/**
 * Registers a composition with the driver and renders `component` once the
 * driver selects this id. `defaultProps` are the component's props.
 */
export function Composition<P extends object>(props: CompositionProps<P>) {
  const id = props.id;
  const seed = props.seed;
  // Every mount registers; the driver rejects two compositions with one id.
  send("nsh-motion:composition", {
    id,
    width: props.width,
    height: props.height,
    fps: props.fps,
    durationInFrames: props.durationInFrames,
    seed: typeof seed === "number" && Number.isFinite(seed) ? seed : null,
  });
  if (typeof seed === "number" && Number.isFinite(seed)) seedMathRandom(seed);
  const config: VideoConfig = {
    width: props.width,
    height: props.height,
    fps: props.fps,
    durationInFrames: props.durationInFrames,
  };
  const Component = props.component;
  const defaults = (props.defaultProps ?? {}) as P;
  const current = () => selectedComposition() === id;
  // The renderer's --props override wins over the defaults; read in JSX so a
  // late message still re-renders the mounted composition.
  const merged = () => ({ ...defaults, ...(propsOverride() ?? {}) }) as P;
  return (
    <ConfigContext.Provider value={config}>
      <If when={current()}>{() => <Component {...merged()} />}</If>
    </ConfigContext.Provider>
  );
}

export type SequenceProps = {
  /** First frame of the composition (absolute frames) this sequence shows. */
  from?: number;
  /** Frames it shows; unset: to the end of the composition. */
  durationInFrames?: number;
  /** A label for the author; the driver does not use it. */
  name?: string;
  children?: unknown;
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
  const info: FrameInfo = { frame: () => parent.frame() - offset, start, end };
  const shown = () => parent.frame() >= offset && parent.start + parent.frame() < end;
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
 */
export function useCurrentFrame(): () => number {
  return FrameContext().frame;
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

export type AudioProps = {
  /** The audio file: a path relative to the app directory (nearest `nsh.json`), `asset:/…`, or a data URI. */
  src: string;
  /** First frame of the composition it plays at. */
  from?: number;
  /** Seconds into the source where playback starts. */
  trimStart?: number;
  /** Seconds into the source where playback ends. */
  trimEnd?: number;
  /** 0..1; 1 unless set. */
  volume?: number;
};

const postedAudio = new Set<string>();

/**
 * Registers an audio clip with the driver; it renders nothing. Clips play
 * from the composition's frame `from` (shifted by enclosing sequences).
 */
export function Audio(props: AudioProps) {
  const info = FrameContext();
  const config = ConfigContext();
  const fps = config.fps > 0 ? config.fps : DEFAULT_CONFIG.fps;
  const start = info.start + (props.from ?? 0);
  const end = info.end === Infinity ? null : info.end;
  const trimStart = props.trimStart ?? 0;
  const trimEnd = props.trimEnd;
  const volume = props.volume ?? 1;
  const key = [props.src, start, end, trimStart, trimEnd, volume].join("|");
  if (!postedAudio.has(key)) {
    postedAudio.add(key);
    send("nsh-motion:audio", {
      src: props.src,
      start: start / fps,
      end: end === null ? null : end / fps,
      trimStart,
      trimEnd: trimEnd ?? null,
      volume,
    });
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
