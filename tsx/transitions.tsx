import { context, ShaderEffect, View, type JSX, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext, type FrameInfo, narrowLoop } from "./host";
import { measureSpring, random, spring, type SpringConfig } from "./math";

export type TransitionDirection =
  | "left"
  | "right"
  | "top"
  | "bottom"
  | "top-left"
  | "top-right"
  | "bottom-left"
  | "bottom-right";

export type TransitionType =
  | "fade"
  | "slide"
  | "wipe"
  | "zoom"
  | "push"
  | "slide-fade"
  | "blur"
  | "blur-slide"
  | "iris"
  | "circle-reveal"
  | "clock-wipe"
  | "diagonal-wipe"
  | "blinds"
  | "barn-door"
  | "flip"
  | "cube"
  | "none"
  | "dip-to-color"
  | "glitch"
  | "dissolve"
  | "ripple"
  | "swirl"
  | "burn"
  | "pixelate";

export type TransitionStyle = (progress: number, entering: boolean) => ViewStyle;

export type LinearTiming = {
  readonly kind: "linear";
  readonly durationInFrames: number;
  readonly easing?: (progress: number) => number;
};

export type SpringTiming = {
  readonly kind: "spring";
  readonly config?: SpringConfig;
};

export type TransitionTiming = LinearTiming | SpringTiming;

export type Transition = {
  type: TransitionType | TransitionStyle;
  direction?: TransitionDirection;
  timing?: TransitionTiming;
  durationInFrames?: number;
  easing?: (progress: number) => number;
  color?: string;
  seed?: number;
  overlay?: () => JSX.Element;
};

export type TransitionItem = {
  durationInFrames: number;
  component: () => JSX.Element;
  transition?: Transition;
};

type Vector = [number, number];

const DIRECTIONS: Record<TransitionDirection, Vector> = {
  left: [-1, 0],
  right: [1, 0],
  top: [0, -1],
  bottom: [0, 1],
  "top-left": [-1, -1],
  "top-right": [1, -1],
  "bottom-left": [-1, 1],
  "bottom-right": [1, 1],
};

const TYPES: readonly string[] = [
  "fade",
  "slide",
  "wipe",
  "zoom",
  "push",
  "slide-fade",
  "blur",
  "blur-slide",
  "iris",
  "circle-reveal",
  "clock-wipe",
  "diagonal-wipe",
  "blinds",
  "barn-door",
  "flip",
  "cube",
  "none",
  "dip-to-color",
  "glitch",
  "dissolve",
  "ripple",
  "swirl",
  "burn",
  "pixelate",
];

const AXIS_ONLY: readonly string[] = ["flip", "cube", "barn-door", "blinds"];

const DIRECTIONLESS: readonly string[] = [
  "iris",
  "blur",
  "none",
  "dip-to-color",
  "glitch",
  "dissolve",
  "ripple",
  "swirl",
  "burn",
  "pixelate",
];

const COLOR =
  /^(#([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})|rgba?\(\s*\d+(\.\d+)?\s*,\s*\d+(\.\d+)?\s*,\s*\d+(\.\d+)?\s*(,\s*\d+(\.\d+)?\s*)?\))$/i;

const BLINDS = 10;

const BLUR_REACH = 3;

const HASH = `fn hash(p: vec2f) -> f32 {
  return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}`;

const SHADER_SOURCES = {
  dissolve: `${HASH}
fn shade(uv: vec2f) -> vec4f {
  let grain = hash(floor(uv * nsh.size / 3.0));
  let t = clamp((nsh.progress * 1.3 - 0.15 - 0.6 * grain) / 0.3, 0.0, 1.0);
  return mix(sample_backdrop(uv), sample_content(uv), t);
}`,
  ripple: `fn shade(uv: vec2f) -> vec4f {
  let centre = uv - vec2f(0.5, 0.5);
  let radius = length(centre * nsh.size) / length(nsh.size);
  let wave = sin(radius * 90.0 - nsh.progress * 24.0) * sin(3.14159265 * nsh.progress) * 0.02;
  let warped = clamp(uv + centre * wave, vec2f(0.0, 0.0), vec2f(1.0, 1.0));
  return mix(sample_backdrop(warped), sample_content(warped), smoothstep(0.0, 1.0, nsh.progress));
}`,
  swirl: `fn rotate(v: vec2f, angle: f32) -> vec2f {
  let c = cos(angle);
  let s = sin(angle);
  return vec2f(v.x * c - v.y * s, v.x * s + v.y * c);
}
fn shade(uv: vec2f) -> vec4f {
  let centre = (uv - vec2f(0.5, 0.5)) * nsh.size;
  let reach = 0.5 * length(nsh.size);
  let falloff = max(0.0, 1.0 - length(centre) / reach);
  let outgoing = rotate(centre, 3.0 * falloff * nsh.progress) / nsh.size + vec2f(0.5, 0.5);
  let incoming = rotate(centre, 3.0 * falloff * (nsh.progress - 1.0)) / nsh.size + vec2f(0.5, 0.5);
  let leaving = clamp(outgoing, vec2f(0.0, 0.0), vec2f(1.0, 1.0));
  let arriving = clamp(incoming, vec2f(0.0, 0.0), vec2f(1.0, 1.0));
  return mix(sample_backdrop(leaving), sample_content(arriving), nsh.progress);
}`,
  burn: `${HASH}
fn shade(uv: vec2f) -> vec4f {
  let p = nsh.progress;
  let grain = hash(floor(uv * nsh.size / 3.0));
  let v = 0.7 * grain + 0.3 * uv.y;
  let front = p * 1.15;
  let burnt = select(0.0, 1.0, v < front);
  let base = mix(sample_backdrop(uv), sample_content(uv), burnt);
  let ember = (1.0 - smoothstep(0.0, 0.05, abs(v - front))) * sin(3.14159265 * p);
  let fire = vec3f(1.0, 0.45, 0.1) * ember * base.a;
  return vec4f(min(base.rgb + fire, vec3f(base.a)), base.a);
}`,
  pixelate: `fn shade(uv: vec2f) -> vec4f {
  let p = nsh.progress;
  let block = mix(1.0, 40.0, sin(3.14159265 * p));
  let cell = clamp(
    (floor(uv * nsh.size / block) + vec2f(0.5, 0.5)) * block / nsh.size,
    vec2f(0.0, 0.0),
    vec2f(1.0, 1.0),
  );
  return select(sample_backdrop(cell), sample_content(cell), p >= 0.5);
}`,
} as const;

type ShaderType = keyof typeof SHADER_SOURCES;

const ProgressContext = context<{ progress: () => number }>({ progress: () => 1 });

export function linearTiming(options: {
  durationInFrames: number;
  easing?: (progress: number) => number;
}): LinearTiming {
  const { durationInFrames } = options;
  if (!Number.isInteger(durationInFrames) || durationInFrames < 1) {
    throw new Error(`linearTiming: durationInFrames must be a positive integer, not ${durationInFrames}`);
  }
  return { kind: "linear", durationInFrames, easing: options.easing };
}

export function springTiming(options: { config?: SpringConfig } = {}): SpringTiming {
  return { kind: "spring", config: options.config };
}

export function useTransitionProgress(): () => number {
  return ProgressContext().progress;
}

type Resolved = {
  transition: Transition;
  frames: number;
  curve: (local: number) => number;
};

type Placed = {
  start: number;
  length: number;
  enter?: Resolved;
  leave?: Resolved;
};

type Phase = {
  transition: Transition;
  progress: number;
  entering: boolean;
  frame: number;
};

function isDirection(value: unknown): value is TransitionDirection {
  return typeof value === "string" && Object.prototype.hasOwnProperty.call(DIRECTIONS, value);
}

function isShaderType(value: unknown): value is ShaderType {
  return typeof value === "string" && Object.prototype.hasOwnProperty.call(SHADER_SOURCES, value);
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function vectorOf(transition: Transition): Vector {
  const fallback = transition.type === "diagonal-wipe" ? "top-left" : "left";
  return DIRECTIONS[transition.direction ?? fallback];
}

function resolve(transition: Transition, index: number, rate: () => number): Resolved {
  const label = `transitionSeries: item ${index}'s transition`;
  if (typeof transition.type !== "function" && !TYPES.includes(transition.type)) {
    throw new Error(`${label} has the unknown type "${transition.type}"`);
  }
  if (transition.direction !== undefined && !isDirection(transition.direction)) {
    throw new Error(`${label} has the unknown direction "${transition.direction}"`);
  }
  const named = typeof transition.type === "string" ? transition.type : undefined;
  if (named !== undefined && transition.direction !== undefined && DIRECTIONLESS.includes(named)) {
    throw new Error(`${label}: "${named}" takes no direction`);
  }
  if (named !== undefined && transition.direction !== undefined && AXIS_ONLY.includes(named)) {
    const [fx, fy] = vectorOf(transition);
    if (fx !== 0 && fy !== 0) {
      throw new Error(`${label}: "${named}" takes left, right, top or bottom, not "${transition.direction}"`);
    }
  }
  if (transition.color !== undefined) {
    if (transition.type !== "dip-to-color") throw new Error(`${label}: only "dip-to-color" takes a color`);
    if (!COLOR.test(transition.color)) throw new Error(`${label} has the unsupported color "${transition.color}"`);
  }
  if (transition.seed !== undefined) {
    if (transition.type !== "glitch") throw new Error(`${label}: only "glitch" takes a seed`);
    if (!Number.isInteger(transition.seed)) {
      throw new Error(`${label}: seed must be an integer, not ${transition.seed}`);
    }
  }
  if (transition.overlay !== undefined && typeof transition.overlay !== "function") {
    throw new Error(`${label}: overlay must be a component function`);
  }
  const timing = transition.timing;
  if (timing !== undefined && (transition.durationInFrames !== undefined || transition.easing !== undefined)) {
    throw new Error(`${label} takes either timing or durationInFrames and easing, not both`);
  }
  if (timing?.kind === "spring") {
    const fps = rate();
    const frames = Math.max(1, measureSpring({ fps, config: timing.config }));
    return {
      transition,
      frames,
      curve: (local) => (local >= frames ? 1 : spring({ frame: local, fps, config: timing.config })),
    };
  }
  const frames = timing !== undefined ? timing.durationInFrames : transition.durationInFrames;
  const easing = timing !== undefined ? timing.easing : transition.easing;
  if (frames === undefined || !Number.isInteger(frames) || frames < 1) {
    throw new Error(`${label} needs a positive integer durationInFrames`);
  }
  return {
    transition,
    frames,
    curve: (local) => progressOf(easing, local / frames),
  };
}

function progressOf(easing: ((progress: number) => number) | undefined, linear: number): number {
  const clamped = clamp01(linear);
  return easing ? easing(clamped) : clamped;
}

function layOut(items: TransitionItem[], rate: () => number): Placed[] {
  const placed: Placed[] = [];
  let cursor = 0;
  items.forEach((item, index) => {
    const length = item.durationInFrames;
    if (!Number.isInteger(length) || length < 1) {
      throw new Error(`transitionSeries: item ${index} needs a positive integer durationInFrames`);
    }
    const enter = item.transition;
    let resolved: Resolved | undefined;
    let overlap = 0;
    if (enter) {
      if (index === 0) throw new Error("transitionSeries: the first item has no earlier item to transition from");
      resolved = resolve(enter, index, rate);
      const previous = items[index - 1].durationInFrames;
      if (resolved.frames > previous || resolved.frames > length) {
        throw new Error(
          `transitionSeries: item ${index}'s transition (${resolved.frames} frames) is longer than a neighbour`,
        );
      }
      overlap = resolved.frames;
    }
    const start = cursor - overlap;
    cursor = start + length;
    placed.push({ start, length, enter: resolved });
  });
  placed.forEach((slot, index) => {
    slot.leave = placed[index + 1]?.enter;
    const incoming = slot.enter?.frames ?? 0;
    const outgoing = slot.leave?.frames ?? 0;
    if (incoming + outgoing > slot.length) {
      throw new Error(
        `transitionSeries: item ${index}'s two transitions take ${incoming + outgoing} frames of its ${slot.length}`,
      );
    }
  });
  return placed;
}

function rateOf(fps: number | undefined): () => number {
  return () => {
    if (fps === undefined) throw new Error("transitionSeries: a springTiming needs the composition's fps");
    return fps;
  };
}

export function transitionSeriesDuration(items: TransitionItem[], fps?: number): number {
  const placed = layOut(items, rateOf(fps));
  if (placed.length === 0) return 0;
  const last = placed[placed.length - 1];
  return last.start + last.length;
}

export function transitionSeries(items: TransitionItem[]): JSX.Element[] {
  const composition = ConfigContext().fps;
  const placed = layOut(items, () => composition);
  return items.map((item, index) => {
    const Item = item.component;
    const slot = placed[index];
    return (
      <Window start={slot.start} length={slot.length} enter={slot.enter} leave={slot.leave} item={Item} />
    );
  });
}

type WindowProps = Placed & { item: () => JSX.Element };

const GLITCH_BANDS = 6;

function Window(props: WindowProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const start = props.start;
  const local = () => parent.frame() - start;
  const info: FrameInfo = {
    frame: local,
    start: parent.toAbsolute(start),
    end: Math.min(parent.end, parent.toAbsolute(start + props.length)),
    rate: parent.rate,
    trimBefore: 0,
    toAbsolute: (localFrame: number) => parent.toAbsolute(localFrame + start),
    animated: parent.animated?.sub(start),
    looped: parent.looped,
    loop: narrowLoop(parent.loop, parent.toAbsolute(start), props.length),
  };
  const shown = () => parent.frame() >= start && parent.toAbsolute(parent.frame()) < info.end;
  const progress = { progress: () => phaseAt(props, local())?.progress ?? 1 };
  const glitching = props.enter?.transition.type === "glitch" || props.leave?.transition.type === "glitch";
  const shader =
    props.enter !== undefined && isShaderType(props.enter.transition.type) ? props.enter.transition.type : undefined;
  const Item = props.item;
  const body = () => (glitching ? glitchBands(props, local, Item, config.width, config.height) : <Copy item={Item} />);
  const leaveDip = props.leave?.transition.type === "dip-to-color" ? props.leave.transition : undefined;
  const overlay = props.enter?.transition.overlay;
  const width = config.width;
  const height = config.height;
  return (
    <FrameContext.Provider value={info}>
      <ProgressContext.Provider value={progress}>
        {leaveDip !== undefined ? (
          <If when={phaseAt(props, local())?.entering === false}>
            {() => <View style={fillView(width, height, plateColor(leaveDip))} />}
          </If>
        ) : null}
        <If when={shown()}>
          {() => (
            <View style={outerStyle(phaseAt(props, local()), width, height)}>
              <View style={innerStyle(phaseAt(props, local()), width, height)}>
                {shader === undefined ? (
                  body()
                ) : (
                  <ShaderEffect
                    source={SHADER_SOURCES[shader]}
                    progress={shaderProgress(props, local())}
                    style={boxOf(width, height)}
                  >
                    {body()}
                  </ShaderEffect>
                )}
              </View>
            </View>
          )}
        </If>
        {overlay !== undefined ? (
          <If when={phaseAt(props, local())?.entering === true}>
            {() => <TransitionOverlay render={overlay} width={width} height={height} />}
          </If>
        ) : null}
      </ProgressContext.Provider>
    </FrameContext.Provider>
  );
}

function Copy(props: { item: () => JSX.Element }) {
  const Item = props.item;
  return <Item />;
}

function TransitionOverlay(props: { render: () => JSX.Element; width: number; height: number }) {
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: props.width, height: props.height }}>
      {props.render()}
    </View>
  );
}

function plateColor(transition: Transition): string {
  return transition.color ?? "#000000";
}

function boxOf(width: number, height: number): ViewStyle {
  return { position: "absolute", left: 0, top: 0, width, height };
}

function fillView(width: number, height: number, backgroundColor: string): ViewStyle {
  return { ...boxOf(width, height), backgroundColor };
}

function glitchBands(
  placed: Placed,
  local: () => number,
  item: () => JSX.Element,
  width: number,
  height: number,
): JSX.Element[] {
  return Array.from({ length: GLITCH_BANDS }, (_, index) => (
    <View style={bandStyle(index, width, height)}>
      <View style={sliceStyle(glitchShift(index, phaseAt(placed, local()), width), width, height)}>
        <Copy item={item} />
      </View>
      <If when={glitchShift(index, phaseAt(placed, local()), width) !== 0}>
        {() => (
          <View
            style={sliceStyle(wrapShift(glitchShift(index, phaseAt(placed, local()), width), width), width, height)}
          >
            <Copy item={item} />
          </View>
        )}
      </If>
    </View>
  ));
}

function bandStyle(index: number, width: number, height: number): ViewStyle {
  const from = (index * 100) / GLITCH_BANDS;
  const to = ((index + 1) * 100) / GLITCH_BANDS;
  return {
    position: "absolute",
    left: 0,
    top: 0,
    width,
    height,
    maskImage: `linear-gradient(180deg, transparent ${from}%, black ${from}%, black ${to}%, transparent ${to}%)`,
  };
}

function glitchShift(index: number, phase: Phase | undefined, width: number): number {
  if (phase === undefined || phase.transition.type !== "glitch") return 0;
  const amount = Math.sin(Math.PI * clamp01(phase.progress));
  const frame = Math.floor(phase.frame);
  const seed = phase.transition.seed ?? 0;
  if (!(random(`glitch:${seed}:${frame}:${index}`) < amount)) return 0;
  return Math.round((random(`glitch:shift:${seed}:${frame}:${index}`) * 2 - 1) * amount * width * 0.04);
}

function wrapShift(shift: number, width: number): number {
  return shift > 0 ? shift - width : shift + width;
}

function sliceStyle(shift: number, width: number, height: number): ViewStyle {
  return { ...boxOf(width, height), translate: [shift, 0] };
}

function phaseAt(placed: Placed, local: number): Phase | undefined {
  if (local < 0 || local >= placed.length) return undefined;
  const enter = placed.enter;
  if (enter && local < enter.frames) {
    return { transition: enter.transition, progress: enter.curve(local), entering: true, frame: local };
  }
  const leave = placed.leave;
  if (leave) {
    const leaveStart = placed.length - leave.frames;
    if (local >= leaveStart) {
      const within = local - leaveStart;
      return { transition: leave.transition, progress: leave.curve(within), entering: false, frame: within };
    }
  }
  return undefined;
}

function shaderProgress(placed: Placed, local: number): number {
  const phase = phaseAt(placed, local);
  return phase?.entering ? clamp01(phase.progress) : 1;
}

function slideOffset(
  vector: Vector,
  progress: number,
  entering: boolean,
  width: number,
  height: number,
): [number, number] {
  const [fx, fy] = vector;
  const travel = entering ? 1 - progress : progress;
  return [(entering ? fx : -fx) * travel * width, (entering ? fy : -fy) * travel * height];
}

function blurUnit(width: number, height: number): number {
  return Math.max(width, height) / 90;
}

function blurScale(sigma: number, width: number, height: number): string {
  return `scale(${1 + (2 * BLUR_REACH * sigma) / Math.min(width, height)})`;
}

function outerStyle(phase: Phase | undefined, width: number, height: number): ViewStyle {
  const fill: ViewStyle = { position: "absolute", left: 0, top: 0, width, height };
  if (phase === undefined) return fill;
  const { transition, progress, entering } = phase;
  if (typeof transition.type === "function") return { ...fill, ...transition.type(progress, entering) };
  const vector = vectorOf(transition);
  const [fx, fy] = vector;
  const q = clamp01(progress);
  const unit = blurUnit(width, height);
  switch (transition.type) {
    case "fade":
      return { ...fill, opacity: entering ? progress : 1 - progress };
    case "zoom":
      return entering
        ? { ...fill, opacity: progress, transform: `scale(${0.5 + 0.5 * progress})` }
        : { ...fill, opacity: 1 - progress, transform: `scale(${1 + 0.5 * progress})` };
    case "slide":
      return { ...fill, translate: slideOffset(vector, progress, entering, width, height) };
    case "push":
      return entering
        ? { ...fill, translate: slideOffset(vector, progress, true, width, height) }
        : {
            ...fill,
            translate: slideOffset(vector, progress, false, width, height),
            filter: `brightness(${1 - 0.45 * q})`,
          };
    case "slide-fade":
      return {
        ...fill,
        translate: slideOffset(vector, progress, entering, width, height),
        opacity: entering ? q : 1,
      };
    case "wipe":
      return entering ? clipBox(vector, progress, width, height) : fill;
    case "blur": {
      const sigma = (entering ? 1 - q : q) * unit;
      return {
        ...fill,
        opacity: entering ? q : 1,
        filter: `blur(${sigma}px)`,
        transform: blurScale(sigma, width, height),
      };
    }
    case "blur-slide": {
      const sigma = Math.sin(Math.PI * q) * unit;
      return {
        ...fill,
        translate: slideOffset(vector, progress, entering, width, height),
        filter: `blur(${sigma}px)`,
        transform: blurScale(sigma, width, height),
      };
    }
    case "iris":
      return entering ? { ...fill, maskImage: irisMask(q, width, height) } : fill;
    case "circle-reveal":
      return entering ? { ...fill, maskImage: circleMask(q, vector, width, height) } : fill;
    case "clock-wipe":
      return entering ? { ...fill, maskImage: clockMask(q, vector) } : fill;
    case "diagonal-wipe":
      return entering ? { ...fill, maskImage: diagonalMask(q, vector, width, height) } : fill;
    case "blinds":
      return entering ? { ...fill, maskImage: blindsMask(q, vector) } : fill;
    case "barn-door": {
      const horizontal = fy === 0;
      return { ...fill, maskImage: doorMask(q, horizontal, width, height, entering) };
    }
    case "flip": {
      const visible = entering ? q >= 0.5 : q < 0.5;
      return {
        ...fill,
        opacity: visible ? 1 : 0,
        transformOrigin: "50% 50%",
        transform: flipTransform(vector, q, entering, width, height),
      };
    }
    case "cube":
      return {
        ...fill,
        transformOrigin: "50% 50%",
        transform: cubeTransform(vector, q, entering, width, height),
        zIndex: !entering && q < 0.5 ? 1 : 0,
      };
    case "none":
      return entering ? fill : { ...fill, opacity: 0 };
    case "dip-to-color":
      return { ...fill, opacity: entering ? clamp01(2 * q - 1) : clamp01(1 - 2 * q) };
    case "glitch":
      return { ...fill, opacity: entering ? q : 1 };
    default:
      return fill;
  }
}

function clipBox(vector: Vector, progress: number, width: number, height: number): ViewStyle {
  const [fx, fy] = vector;
  const box: ViewStyle = {
    position: "absolute",
    width: fx === 0 ? width : width * progress,
    height: fy === 0 ? height : height * progress,
    overflow: "hidden",
  };
  if (fx > 0) box.right = 0;
  else box.left = 0;
  if (fy > 0) box.bottom = 0;
  else box.top = 0;
  return box;
}

function innerStyle(phase: Phase | undefined, width: number, height: number): ViewStyle {
  if (phase === undefined || !phase.entering || phase.transition.type !== "wipe") {
    return { position: "absolute", width, height, left: 0, top: 0 };
  }
  const pinned: ViewStyle = { position: "absolute", width, height };
  const [fx, fy] = vectorOf(phase.transition);
  if (fx > 0) pinned.right = 0;
  else pinned.left = 0;
  if (fy > 0) pinned.bottom = 0;
  else pinned.top = 0;
  return pinned;
}

function irisMask(q: number, width: number, height: number): string {
  const feather = Math.max(width, height) * 0.03;
  const reach = Math.hypot(width, height) / 2 + feather;
  const inner = q * (reach + feather) - feather;
  return `radial-gradient(circle at 50% 50%, black ${inner}px, transparent ${inner + feather}px)`;
}

function circleMask(q: number, vector: Vector, width: number, height: number): string {
  const [fx, fy] = vector;
  const originX = (width * (1 + fx)) / 2;
  const originY = (height * (1 + fy)) / 2;
  const reach = Math.hypot(Math.max(originX, width - originX), Math.max(originY, height - originY));
  const feather = Math.max(width, height) * 0.05;
  const inner = q * (reach + feather) - feather;
  const origin = `circle at ${(1 + fx) * 50}% ${(1 + fy) * 50}%`;
  return `radial-gradient(${origin}, black ${inner}px, transparent ${inner + feather}px)`;
}

function normalizedAngle(degrees: number): number {
  return ((degrees % 360) + 360) % 360;
}

function clockMask(q: number, vector: Vector): string {
  const [fx, fy] = vector;
  const start = normalizedAngle((Math.atan2(fx, -fy) * 180) / Math.PI);
  const sweep = q * 360;
  return `conic-gradient(from ${start}deg, black 0deg, black ${sweep}deg, transparent ${sweep}deg)`;
}

function diagonalMask(q: number, vector: Vector, width: number, height: number): string {
  const [fx, fy] = vector;
  const angle = normalizedAngle((Math.atan2(-fx, fy) * 180) / Math.PI);
  const radians = (angle * Math.PI) / 180;
  const length = Math.abs(width * Math.sin(radians)) + Math.abs(height * Math.cos(radians));
  const feather = length * 0.06;
  const front = q * (length + feather) - feather;
  return `linear-gradient(${angle}deg, black ${Math.max(0, front)}px, transparent ${Math.max(0, front + feather)}px)`;
}

function blindsMask(q: number, vector: Vector): string {
  const [fx, fy] = vector;
  const horizontal = fx !== 0;
  const anchoredLow = horizontal ? fx < 0 : fy < 0;
  const slat = 100 / BLINDS;
  const open = q * slat;
  const stops: string[] = [];
  for (let i = 0; i < BLINDS; i++) {
    const from = i * slat;
    const to = from + slat;
    if (anchoredLow) {
      stops.push(`black ${from}%`, `black ${from + open}%`, `transparent ${from + open}%`, `transparent ${to}%`);
    } else {
      stops.push(`transparent ${from}%`, `transparent ${to - open}%`, `black ${to - open}%`, `black ${to}%`);
    }
  }
  return `linear-gradient(${horizontal ? 90 : 180}deg, ${stops.join(", ")})`;
}

function doorMask(q: number, horizontal: boolean, width: number, height: number, inside: boolean): string {
  const centre = (horizontal ? width : height) / 2;
  const half = q * centre;
  const angle = horizontal ? 90 : 180;
  const from = centre - half;
  const to = centre + half;
  return inside
    ? `linear-gradient(${angle}deg, transparent ${from}px, black ${from}px, black ${to}px, transparent ${to}px)`
    : `linear-gradient(${angle}deg, black ${from}px, transparent ${from}px, transparent ${to}px, black ${to}px)`;
}

function flipTurn(vector: Vector, q: number, entering: boolean): number {
  const [fx, fy] = vector;
  const axis = fy === 0 ? fx : fy;
  return entering ? axis * 90 * (1 - Math.max(0, 2 * q - 1)) : -axis * 180 * Math.min(q, 0.5);
}

function flipTransform(vector: Vector, q: number, entering: boolean, width: number, height: number): string {
  const horizontal = vector[1] === 0;
  const perspective = 2 * Math.max(width, height);
  return `perspective(${perspective}px) ${horizontal ? "rotateY" : "rotateX"}(${flipTurn(vector, q, entering)}deg)`;
}

function cubeTurn(vector: Vector, q: number, entering: boolean): number {
  const [fx, fy] = vector;
  const axis = fy === 0 ? fx : fy;
  return entering ? axis * 90 * (1 - q) : -axis * 90 * q;
}

function cubeTransform(vector: Vector, q: number, entering: boolean, width: number, height: number): string {
  const horizontal = vector[1] === 0;
  const perspective = 2.5 * Math.max(width, height);
  const depth = (horizontal ? width : height) / 2;
  const angle = (cubeTurn(vector, q, entering) * Math.PI) / 180;
  const scale = perspective / (perspective + depth * (1 - Math.cos(angle)));
  const shift = depth * Math.sin(angle);
  const offset = horizontal ? `translateX(${shift}px)` : `translateY(${shift}px)`;
  const rotation = horizontal ? "rotateY" : "rotateX";
  return `scale(${scale}) perspective(${perspective}px) ${offset} ${rotation}(${(angle * 180) / Math.PI}deg)`;
}
