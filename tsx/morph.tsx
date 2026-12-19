import { Canvas, Text, View, type JSX, type ViewStyle } from "nsh";

import { blendColors } from "./color";
import { parseColor } from "./color-parse";
import { ConfigContext, FrameContext } from "./host";
import { spring, type SpringConfig } from "./math";
import { Arrow, RoughEllipse, RoughRect, RoughUnderline } from "./shapes";
import { measureTextUnits, type TextFont, type TextUnit } from "./text";

export type MorphEasing = "spring" | ((progress: number) => number);

type MorphFont = Omit<TextFont, "textAlign">;

export type MagicBox = {
  x: number;
  y: number;
  width: number;
  height: number;
  rotate?: number;
  opacity?: number;
  radius?: number;
  color?: string;
  zIndex?: number;
};

export type MagicStep = { at: number; items: Record<string, MagicBox> };

export type MagicMoveProps = {
  steps: MagicStep[];
  render: (id: string) => JSX.Element;
  durationInFrames?: number;
  easing?: MorphEasing;
  stagger?: number;
  style?: ViewStyle;
};

export type TextMatch = "char" | "word";

export type TextMorphProps = MorphFont & {
  texts: string[];
  at: number[];
  durationInFrames?: number;
  match?: TextMatch;
  easing?: MorphEasing;
  stagger?: number;
  fadeBlur?: number;
  style?: ViewStyle;
};

export type CrossMorphProps = {
  from: JSX.Element;
  to: JSX.Element;
  at: number;
  durationInFrames?: number;
  easing?: MorphEasing;
  scale?: number;
  blur?: number;
  style?: ViewStyle;
};

export type FlipProps = {
  front: JSX.Element;
  back: JSX.Element;
  at: number[];
  durationInFrames?: number;
  axis?: "x" | "y";
  perspective?: number;
  radius?: number;
  easing?: MorphEasing;
  style?: ViewStyle;
};

export type CountFlipProps = MorphFont & {
  from?: number;
  to: number;
  at?: number;
  durationInFrames?: number;
  decimals?: number;
  easing?: MorphEasing;
  cardColor?: string;
  style?: ViewStyle;
};

export type TickerProps = MorphFont & {
  words: string[];
  start?: number;
  hold?: number;
  slide?: number;
  easing?: MorphEasing;
  style?: ViewStyle;
};

export type MarkerKind = "circle" | "arrow" | "box" | "strike" | "highlight";

export type MarkerBox = { x: number; y: number; width: number; height: number };

export type MarkerProps = {
  kind: MarkerKind;
  box: MarkerBox;
  at?: number;
  durationInFrames?: number;
  color?: string;
  strokeWidth?: number;
  padding?: number;
  seed?: number | string;
  easing?: MorphEasing;
};

export type ZoomToProps = {
  rect: MarkerBox;
  at?: number;
  durationInFrames?: number;
  easing?: MorphEasing;
  children: JSX.Element;
};

export type FocusStep = { at: number; x: number; y: number; width: number; height: number; radius?: number };

export type FocusBoxProps = {
  steps: FocusStep[];
  dim?: number;
  ring?: string;
  durationInFrames?: number;
  easing?: MorphEasing;
};

export type ScrollAnchor = { at: number; y: number };

export type ScrollyProps = {
  anchors: ScrollAnchor[];
  height: number;
  easing?: MorphEasing;
  children: JSX.Element;
  style?: ViewStyle;
};

export type ParallaxLayer = { depth: number; children: JSX.Element };

export type ParallaxProps = {
  layers: ParallaxLayer[];
  pan: { x: number; y: number };
  at?: number;
  durationInFrames?: number;
  easing?: MorphEasing;
  style?: ViewStyle;
};

export type LogoGridProps = {
  items: JSX.Element[];
  columns?: number;
  cellWidth: number;
  cellHeight: number;
  gap?: number;
  radius?: number;
  cardColor?: string;
  at?: number;
  stagger?: number;
  durationInFrames?: number;
  easing?: MorphEasing;
  style?: ViewStyle;
};

export type DeviceShowcaseProps = {
  width: number;
  height: number;
  children: JSX.Element;
  tilt?: { x: number; y: number };
  at?: number;
  durationInFrames?: number;
  easing?: MorphEasing;
  perspective?: number;
  radius?: number;
  color?: string;
};

type Pose = {
  x: number;
  y: number;
  width: number;
  height: number;
  rotate: number;
  opacity: number;
  radius: number;
  color: string;
  zIndex: number;
  blur: number;
};

type Timing = {
  duration: number;
  stagger: number;
  fadeBlur: number;
  progress: (local: number, duration: number) => number;
};

type Segment =
  | { kind: "hold"; start: number; to: Pose }
  | { kind: "appear"; start: number; to: Pose }
  | { kind: "move"; start: number; from: Pose; to: Pose }
  | { kind: "fade"; start: number; from: Pose };

type Track = { timing: Timing; segments: Segment[] };

type TrackStep = { at: number; items: { id: string; pose: Pose }[] };

type TrackEntry = { id: string; track: Track };

type Layout = { width: number; height: number; units: TextUnit[] };

type Font = {
  fontFamily?: string;
  fontSize: number;
  fontWeight: number;
  fontStyle: "normal" | "italic";
  letterSpacing: number;
  lineHeight: number;
  color: string;
};

type Flap = { before: string; after: string; phase: number };

const DEFAULT_TEXT_COLOR = "#f8fafc";
const DEFAULT_FONT_SIZE = 96;
const DEFAULT_FADE_BLUR = 12;
const DEFAULT_CARD_COLOR = "#1e293b";
const MARKER_COLOR = "#fbbf24";
const TRANSPARENT = "transparent";
const FLAP_FRAMES = 8;
const CARD_WIDTH = 0.66;
const CARD_HEIGHT = 1.1;
const GLIDE: SpringConfig = { stiffness: 170, damping: 26 };
const MARKER_KINDS: readonly string[] = ["circle", "arrow", "box", "strike", "highlight"];
const TEXT_MATCHES: readonly string[] = ["char", "word"];
const COUNT_LIMIT = 1e15;
const SYMBOL_WIDTH = 0.3;
const SIGN_WIDTH = 0.5;
const DEFAULT_GLYPH_STAGGER = 0.6;
// why: supermotion check warns about text under 2% of the frame height, so a flap thinner than that is hidden.
const MIN_TEXT_SHARE = 0.02;

function fail(component: string, message: string): never {
  throw new Error(`${component}: ${message}`);
}

function show(value: unknown): string {
  if (typeof value === "string" || (typeof value === "object" && value !== null)) return JSON.stringify(value);
  return String(value);
}

function bounds(min: number, max: number): string {
  if (min === -Infinity && max === Infinity) return "a finite number";
  if (max === Infinity) return `a finite number of at least ${min}`;
  return `a finite number from ${min} to ${max}`;
}

function numberOf(component: string, prop: string, value: unknown, min: number, max = Infinity): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < min || value > max) {
    fail(component, `${prop} must be ${bounds(min, max)}, got ${show(value)}`);
  }
  return value;
}

function positiveOf(component: string, prop: string, value: unknown): number {
  const number = numberOf(component, prop, value, 0);
  if (number === 0) fail(component, `${prop} must be above 0, got 0`);
  return number;
}

function textOf(component: string, prop: string, value: unknown): string {
  if (typeof value !== "string" || value === "" || /[\r\n]/.test(value)) {
    fail(component, `${prop} must be a non-empty single line of text, got ${show(value)}`);
  }
  return value;
}

function firstStart(component: string, prop: string, value: unknown): number {
  if (value !== 0) fail(component, `${prop} must be 0, got ${show(value)}: the first state is shown from frame 0`);
  return 0;
}

function objectOf<T extends object>(component: string, prop: string, value: T): T {
  if (typeof value !== "object" || value === null) fail(component, `${prop} must be an object, got ${show(value)}`);
  return value;
}

function elementOf(component: string, prop: string, value: unknown): JSX.Element {
  if (value === undefined || value === null || typeof value === "boolean") {
    fail(component, `${prop} must be a JSX element, got ${show(value)}`);
  }
  return value as JSX.Element;
}

function cssColorOf(component: string, prop: string, value: unknown): string {
  if (typeof value !== "string" || value.trim() === "" || value.trim() === "none") {
    fail(component, `${prop} must be a CSS color string, got ${show(value)}`);
  }
  return value;
}

function blendedColorOf(component: string, prop: string, value: unknown): string {
  if (typeof value !== "string") fail(component, `${prop} must be a color string, got ${show(value)}`);
  parseColor(value, component);
  return value;
}

function easingOf(component: string, value: MorphEasing | undefined): MorphEasing {
  if (value === undefined || value === "spring") return "spring";
  if (typeof value !== "function") {
    fail(component, `easing must be "spring" or a function of progress, got ${show(value)}`);
  }
  return value;
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function lerp(from: number, to: number, t: number): number {
  return from + (to - from) * t;
}

function lastOf<T>(list: T[]): T | undefined {
  return list.length > 0 ? list[list.length - 1] : undefined;
}

function progressOf(easing: MorphEasing, fps: number): (local: number, duration: number) => number {
  return (local, duration) => {
    if (local <= 0) return 0;
    if (local >= duration) return 1;
    return easing === "spring"
      ? spring({ frame: local, fps, durationInFrames: duration, config: GLIDE })
      : easing(local / duration);
  };
}

type TimingOptions = { durationInFrames: number; easing?: MorphEasing; stagger: number; fadeBlur: number };

function timingOf(component: string, options: TimingOptions, fps: number): Timing {
  return {
    duration: numberOf(component, "durationInFrames", options.durationInFrames, 1),
    stagger: numberOf(component, "stagger", options.stagger, 0),
    fadeBlur: numberOf(component, "fadeBlur", options.fadeBlur, 0),
    progress: progressOf(easingOf(component, options.easing), fps),
  };
}

function boxPose(x: number, y: number, width: number, height: number): Pose {
  return { x, y, width, height, rotate: 0, opacity: 1, radius: 0, color: TRANSPARENT, zIndex: 0, blur: 0 };
}

function tween(from: Pose, to: Pose, t: number): Pose {
  const done = clamp01(t);
  return {
    x: lerp(from.x, to.x, t),
    y: lerp(from.y, to.y, t),
    width: Math.max(0, lerp(from.width, to.width, t)),
    height: Math.max(0, lerp(from.height, to.height, t)),
    rotate: lerp(from.rotate, to.rotate, t),
    radius: Math.max(0, lerp(from.radius, to.radius, t)),
    opacity: lerp(from.opacity, to.opacity, done),
    blur: lerp(from.blur, to.blur, done),
    color: from.color === to.color ? to.color : blendColors(from.color, to.color, done),
    zIndex: done < 0.5 ? from.zIndex : to.zIndex,
  };
}

function poseAt(track: Track, segment: Segment, frame: number): Pose {
  if (segment.kind === "hold") return segment.to;
  const { timing } = track;
  const t = timing.progress(frame - segment.start, timing.duration);
  const done = clamp01(t);
  if (segment.kind === "appear") {
    return { ...segment.to, opacity: segment.to.opacity * done, blur: timing.fadeBlur * (1 - done) };
  }
  if (segment.kind === "fade") {
    return { ...segment.from, opacity: segment.from.opacity * (1 - done), blur: timing.fadeBlur * done };
  }
  return tween(segment.from, segment.to, t);
}

function trackPose(track: Track, frame: number): Pose | null {
  let active: Segment | undefined;
  for (const segment of track.segments) {
    if (segment.start > frame) break;
    active = segment;
  }
  if (active === undefined) return null;
  const pose = poseAt(track, active, frame);
  return pose.opacity > 0 ? pose : null;
}

function buildTrack(id: string, steps: TrackStep[], timing: Timing): Track {
  const track: Track = { timing, segments: [] };
  steps.forEach((step, stepIndex) => {
    const index = step.items.findIndex((item) => item.id === id);
    const prior = lastOf(track.segments);
    if (index >= 0) {
      const to = step.items[index].pose;
      if (stepIndex === 0) {
        track.segments.push({ kind: "hold", start: 0, to });
        return;
      }
      const start = Math.max(step.at + index * timing.stagger, prior?.start ?? -Infinity);
      const shown = prior === undefined ? null : poseAt(track, prior, start);
      track.segments.push(
        shown !== null && shown.opacity > 0 ? { kind: "move", start, from: shown, to } : { kind: "appear", start, to },
      );
    } else if (prior !== undefined && prior.kind !== "fade") {
      const start = Math.max(step.at, prior.start);
      track.segments.push({ kind: "fade", start, from: poseAt(track, prior, start) });
    }
  });
  return track;
}

function buildTracks(steps: TrackStep[], timing: Timing): TrackEntry[] {
  const ids = new Set<string>();
  for (const step of steps) for (const item of step.items) ids.add(item.id);
  return [...ids].map((id) => ({ id, track: buildTrack(id, steps, timing) }));
}

function magicPose(component: string, id: string, box: MagicBox): Pose {
  if (typeof box !== "object" || box === null) {
    fail(component, `items.${id} must be a box object, got ${show(box)}`);
  }
  const field = (name: string) => `items.${id}.${name}`;
  return {
    x: numberOf(component, field("x"), box.x, -Infinity),
    y: numberOf(component, field("y"), box.y, -Infinity),
    width: numberOf(component, field("width"), box.width, 0),
    height: numberOf(component, field("height"), box.height, 0),
    rotate: numberOf(component, field("rotate"), box.rotate ?? 0, -Infinity),
    opacity: numberOf(component, field("opacity"), box.opacity ?? 1, 0, 1),
    radius: numberOf(component, field("radius"), box.radius ?? 0, 0),
    color: blendedColorOf(component, field("color"), box.color ?? TRANSPARENT),
    zIndex: numberOf(component, field("zIndex"), box.zIndex ?? 0, -Infinity),
    blur: 0,
  };
}

function magicSteps(component: string, steps: MagicStep[]): TrackStep[] {
  if (!Array.isArray(steps) || steps.length === 0) {
    fail(component, `steps must be a non-empty array, got ${show(steps)}`);
  }
  let previous = 0;
  return steps.map((value, index) => {
    const step = objectOf(component, `steps[${index}]`, value);
    if (typeof step.items !== "object" || step.items === null) {
      fail(component, `steps[${index}] must have an items object, got ${show(step)}`);
    }
    const at =
      index === 0
        ? firstStart(component, "steps[0].at", step.at)
        : numberOf(component, `steps[${index}].at`, step.at, 0);
    if (at < previous) {
      fail(component, `steps[${index}].at is ${at}, before the step before it at ${previous}`);
    }
    previous = at;
    return {
      at,
      items: Object.entries(step.items).map(([id, box]) => ({ id, pose: magicPose(component, id, box) })),
    };
  });
}

function boxStyle(pose: Pose | null): ViewStyle {
  if (pose === null) return { position: "absolute", left: 0, top: 0, width: 0, height: 0, opacity: 0 };
  return {
    position: "absolute",
    left: pose.x,
    top: pose.y,
    width: pose.width,
    height: pose.height,
    opacity: pose.opacity,
    backgroundColor: pose.color,
    borderRadius: pose.radius,
    zIndex: pose.zIndex,
    overflow: "hidden",
    ...(pose.rotate === 0 ? {} : { transform: `rotate(${pose.rotate}deg)` }),
    ...(pose.blur > 0 ? { filter: `blur(${pose.blur}px)` } : {}),
  };
}

function MagicItem(props: { track: Track; frame: () => number; content: JSX.Element }): JSX.Element {
  return <View style={boxStyle(trackPose(props.track, props.frame()))}>{props.content}</View>;
}

export function MagicMove(props: MagicMoveProps): JSX.Element {
  const component = "MagicMove";
  if (typeof props.render !== "function") {
    fail(component, `render must be a function of the item id returning JSX, got ${show(props.render)}`);
  }
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 30, easing: props.easing, stagger: props.stagger ?? 0, fadeBlur: 0 },
    config.fps,
  );
  const entries = buildTracks(magicSteps(component, props.steps), timing).map(({ id, track }) => ({
    track,
    content: props.render(id),
  }));
  const frame = FrameContext().frame;
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", ...props.style }}>
      {entries.map((entry) => (
        <MagicItem track={entry.track} frame={frame} content={entry.content} />
      ))}
    </View>
  );
}

function fontOf(component: string, props: MorphFont, defaultSize: number): Font {
  const fontStyle = props.fontStyle ?? "normal";
  if (fontStyle !== "normal" && fontStyle !== "italic") {
    fail(component, `fontStyle must be "normal" or "italic", got ${show(fontStyle)}`);
  }
  return {
    fontFamily: props.fontFamily,
    fontSize: positiveOf(component, "fontSize", props.fontSize ?? defaultSize),
    fontWeight: numberOf(component, "fontWeight", props.fontWeight ?? 700, 1, 1000),
    fontStyle,
    letterSpacing: numberOf(component, "letterSpacing", props.letterSpacing ?? 0, -Infinity),
    lineHeight: numberOf(component, "lineHeight", props.lineHeight ?? 0, 0),
    color: cssColorOf(component, "color", props.color ?? DEFAULT_TEXT_COLOR),
  };
}

function textStyleOf(font: Font): ViewStyle {
  const style: ViewStyle = {
    fontSize: font.fontSize,
    fontWeight: font.fontWeight,
    fontStyle: font.fontStyle,
    letterSpacing: font.letterSpacing,
    textAlign: "left",
    color: font.color,
  };
  if (font.fontFamily !== undefined) style.fontFamily = font.fontFamily;
  if (font.lineHeight > 0) style.lineHeight = font.lineHeight;
  return style;
}

function inkedUnits(layout: Layout): TextUnit[] {
  return layout.units.filter((unit) => unit.text.trim() !== "");
}

function commonPairs(before: string[], after: string[]): [number, number][] {
  const score: number[][] = Array.from({ length: before.length + 1 }, () =>
    new Array<number>(after.length + 1).fill(0),
  );
  for (let i = before.length - 1; i >= 0; i--) {
    for (let j = after.length - 1; j >= 0; j--) {
      score[i][j] = before[i] === after[j] ? score[i + 1][j + 1] + 1 : Math.max(score[i + 1][j], score[i][j + 1]);
    }
  }
  const pairs: [number, number][] = [];
  let i = 0;
  let j = 0;
  while (i < before.length && j < after.length) {
    if (before[i] === after[j]) {
      pairs.push([i, j]);
      i++;
      j++;
    } else if (score[i + 1][j] >= score[i][j + 1]) {
      i++;
    } else {
      j++;
    }
  }
  return pairs;
}

function glyphIds(lines: TextUnit[][]): string[][] {
  const ids: string[][] = [];
  lines.forEach((units, index) => {
    const current = units.map((_, position) => `${index}:${position}`);
    if (index > 0) {
      const prior = ids[index - 1];
      const before = lines[index - 1].map((unit) => unit.text);
      for (const [a, b] of commonPairs(before, units.map((unit) => unit.text))) current[b] = prior[a];
    }
    ids.push(current);
  });
  return ids;
}

type PlannedGlyph = { text: string; width: number; height: number; track: Track };

type Line = { units: TextUnit[]; dx: number; dy: number };

function planGlyphs(layouts: Layout[], starts: number[], timing: Timing): PlannedGlyph[] {
  const width = Math.max(...layouts.map((layout) => layout.width));
  const height = Math.max(...layouts.map((layout) => layout.height));
  const lines: Line[] = layouts.map((layout) => ({
    units: inkedUnits(layout),
    dx: (width - layout.width) / 2,
    dy: (height - layout.height) / 2,
  }));
  const ids = glyphIds(lines.map((line) => line.units));
  const info = new Map<string, { text: string; width: number; height: number }>();
  const steps: TrackStep[] = lines.map((line, index) => ({
    at: starts[index],
    items: line.units.map((unit, position) => {
      const id = ids[index][position];
      if (!info.has(id)) info.set(id, { text: unit.text, width: unit.width, height: unit.height });
      return { id, pose: boxPose(unit.x + line.dx, unit.y + line.dy, unit.width, unit.height) };
    }),
  }));
  return buildTracks(steps, timing).flatMap(({ id, track }) => {
    const glyph = info.get(id);
    return glyph === undefined ? [] : [{ ...glyph, track }];
  });
}

function glyphStyle(track: Track, frame: number, font: Font, width: number, height: number): ViewStyle {
  const box: ViewStyle = {
    ...textStyleOf(font),
    position: "absolute",
    width: width + font.fontSize,
    height,
    numberOfLines: 1,
    textAlign: "left",
  };
  const pose = trackPose(track, frame);
  if (pose === null) return { ...box, left: 0, top: 0, opacity: 0 };
  return {
    ...box,
    left: pose.x,
    top: pose.y,
    opacity: pose.opacity,
    ...(pose.blur > 0 ? { filter: `blur(${pose.blur}px)` } : {}),
  };
}

function GlyphText(props: {
  text: string;
  track: Track;
  frame: () => number;
  font: Font;
  width: number;
  height: number;
}): JSX.Element {
  return (
    <Text style={glyphStyle(props.track, props.frame(), props.font, props.width, props.height)}>{props.text}</Text>
  );
}

function startsFor(component: string, value: unknown, count: number): number[] {
  if (!Array.isArray(value) || value.length !== count) {
    fail(component, `at must list one start frame per text: ${count} expected, got ${show(value)}`);
  }
  let previous = 0;
  return value.map((start, index) => {
    const frame =
      index === 0 ? firstStart(component, "at[0]", start) : numberOf(component, `at[${index}]`, start, 0);
    if (frame < previous) fail(component, `at[${index}] is ${frame}, before the text before it at ${previous}`);
    previous = frame;
    return frame;
  });
}

export function TextMorph(props: TextMorphProps): JSX.Element {
  const component = "TextMorph";
  if (!Array.isArray(props.texts) || props.texts.length === 0) {
    fail(component, `texts must be a non-empty array, got ${show(props.texts)}`);
  }
  const texts = props.texts.map((text, index) => textOf(component, `texts[${index}]`, text));
  const starts = startsFor(component, props.at, texts.length);
  const match = props.match ?? "char";
  if (!TEXT_MATCHES.includes(match)) {
    fail(component, `match must be "char" or "word", got ${show(match)}`);
  }
  const font = fontOf(component, props, DEFAULT_FONT_SIZE);
  const config = ConfigContext();
  const duration = numberOf(component, "durationInFrames", props.durationInFrames ?? 36, 1);
  const longestText = Math.max(
    1,
    ...texts.map((text) => Array.from(text).filter((glyph) => glyph.trim() !== "").length),
  );
  const timing = timingOf(
    component,
    {
      durationInFrames: duration,
      easing: props.easing,
      stagger: props.stagger ?? (match === "char" ? Math.min(DEFAULT_GLYPH_STAGGER, duration / longestText) : 0),
      fadeBlur: props.fadeBlur ?? DEFAULT_FADE_BLUR,
    },
    config.fps,
  );
  const frame = FrameContext().frame;
  const layouts = texts.map((text) => measureTextUnits(component, font, text, match));
  return (
    <View
      style={{
        position: "relative",
        width: Math.max(...layouts.map((layout) => layout().width)),
        height: Math.max(...layouts.map((layout) => layout().height)),
        ...props.style,
      }}
    >
      {planGlyphs(layouts.map((layout) => layout()), starts, timing).map((glyph) => (
        <GlyphText
          text={glyph.text}
          track={glyph.track}
          frame={frame}
          font={font}
          width={glyph.width}
          height={glyph.height}
        />
      ))}
    </View>
  );
}

type CrossLayerProps = {
  opacity: () => number;
  scale: () => number;
  blur: () => number;
  children: JSX.Element;
};

function CrossLayer(props: CrossLayerProps): JSX.Element {
  const reach = (): number => props.blur() * 3;
  return (
    <View
      style={{
        position: "absolute",
        left: -reach(),
        top: -reach(),
        right: -reach(),
        bottom: -reach(),
        opacity: clamp01(props.opacity()),
        transform: `scale(${props.scale()})`,
        ...(props.blur() > 0 ? { filter: `blur(${props.blur()}px)` } : {}),
      }}
    >
      <View style={{ position: "absolute", left: reach(), top: reach(), right: reach(), bottom: reach() }}>
        {props.children}
      </View>
    </View>
  );
}

export function CrossMorph(props: CrossMorphProps): JSX.Element {
  const component = "CrossMorph";
  const from = elementOf(component, "from", props.from);
  const to = elementOf(component, "to", props.to);
  const config = ConfigContext();
  const start = numberOf(component, "at", props.at, 0);
  const scale = numberOf(component, "scale", props.scale ?? 1.12, 1);
  const blur = numberOf(component, "blur", props.blur ?? 24, 0);
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 30, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const frame = FrameContext().frame;
  const progress = (): number => timing.progress(frame() - start, timing.duration);
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: "100%",
        height: "100%",
        overflow: "hidden",
        ...props.style,
      }}
    >
      <CrossLayer
        opacity={() => 1 - progress()}
        scale={() => 1 + (scale - 1) * progress()}
        blur={() => blur * progress()}
      >
        {from}
      </CrossLayer>
      <CrossLayer
        opacity={progress}
        scale={() => scale + (1 - scale) * progress()}
        blur={() => blur * (1 - progress())}
      >
        {to}
      </CrossLayer>
    </View>
  );
}

function FlipFace(props: {
  back: boolean;
  axis: "x" | "y";
  perspective: number;
  radius: number;
  spin: () => number;
  children: JSX.Element;
}): JSX.Element {
  const angle = (): number => props.spin() + (props.back ? 180 : 0);
  const radians = (): number => (angle() * Math.PI) / 180;
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: "100%",
        height: "100%",
        borderRadius: props.radius,
        overflow: "hidden",
        opacity: Math.cos(radians()) >= 0 ? 1 : 0,
        transform: `perspective(${props.perspective}px) rotate${props.axis === "x" ? "X" : "Y"}(${angle()}deg)`,
      }}
    >
      {props.children}
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: "100%",
          height: "100%",
          backgroundColor: `rgba(0, 0, 0, ${(0.5 * Math.abs(Math.sin(radians()))).toFixed(3)})`,
        }}
      />
    </View>
  );
}

export function Flip(props: FlipProps): JSX.Element {
  const component = "Flip";
  if (!Array.isArray(props.at)) fail(component, `at must be an array of start frames, got ${show(props.at)}`);
  const starts = props.at.map((start, index) => numberOf(component, `at[${index}]`, start, 0));
  const axis = props.axis ?? "y";
  if (axis !== "x" && axis !== "y") fail(component, `axis must be "x" or "y", got ${show(axis)}`);
  const perspective = positiveOf(component, "perspective", props.perspective ?? 1200);
  const radius = numberOf(component, "radius", props.radius ?? 0, 0);
  const front = elementOf(component, "front", props.front);
  const back = elementOf(component, "back", props.back);
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 30, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const frame = FrameContext().frame;
  const spin = (): number =>
    starts.reduce((total, start) => total + 180 * timing.progress(frame() - start, timing.duration), 0);
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", ...props.style }}>
      <FlipFace back={false} axis={axis} perspective={perspective} radius={radius} spin={spin}>
        {front}
      </FlipFace>
      <FlipFace back axis={axis} perspective={perspective} radius={radius} spin={spin}>
        {back}
      </FlipFace>
    </View>
  );
}

function flapAt(textAt: (time: number) => string, frame: number, column: number): Flap {
  const time = Math.floor(frame);
  const after = textAt(time)[column] ?? " ";
  let later = after;
  for (let age = 0; age < FLAP_FRAMES && time - age >= 1; age++) {
    const earlier = textAt(time - age - 1)[column] ?? " ";
    if (later !== earlier) {
      return { before: earlier.trim(), after: later.trim(), phase: age / FLAP_FRAMES };
    }
    later = earlier;
  }
  return { before: after.trim(), after: after.trim(), phase: 1 };
}

function digitStyle(font: Font, width: number, height: number, top: number): ViewStyle {
  return {
    ...textStyleOf(font),
    position: "absolute",
    left: 0,
    top,
    width,
    height,
    lineHeight: height,
    textAlign: "center",
    numberOfLines: 1,
  };
}

type CountColumnProps = { column: number; textAt: (time: number) => string; frame: () => number; font: Font };

type DigitView = { text: string; folding: number; empty: boolean };

function DigitCard(props: CountColumnProps & { cardColor: string; edge: number }): JSX.Element {
  const size = props.font.fontSize;
  const width = Math.round(size * CARD_WIDTH);
  const height = Math.round(size * CARD_HEIGHT);
  const view = (): DigitView => {
    const flap = flapAt(props.textAt, props.frame(), props.column);
    const upper = flap.phase < 0.5;
    return {
      text: upper ? flap.before : flap.after,
      folding: upper ? 1 - 2 * flap.phase : 2 * flap.phase - 1,
      empty: flap.before === "" && flap.after === "",
    };
  };
  return (
    <View
      style={{
        position: "relative",
        width,
        height,
        borderRadius: Math.round(size * 0.1),
        backgroundColor: props.cardColor,
        overflow: "hidden",
        opacity: view().empty ? 0 : 1,
      }}
    >
      <View style={{ position: "absolute", left: 0, top: height / 2, width, height: height / 2, overflow: "hidden" }}>
        <Text style={digitStyle(props.font, width, height, -height / 2)}>{view().text}</Text>
      </View>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width,
          height: height / 2,
          overflow: "hidden",
          transformOrigin: "50% 100%",
          transform: `scaleY(${view().folding})`,
          opacity: Math.abs(view().folding) < props.edge ? 0 : 1,
        }}
      >
        <Text style={digitStyle(props.font, width, height, 0)}>{view().text}</Text>
      </View>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: height / 2 - 1,
          width,
          height: 2,
          backgroundColor: "rgba(0, 0, 0, 0.5)",
        }}
      />
    </View>
  );
}

type CountSlotProps = {
  width: number;
  height: number;
  occupied: () => boolean;
  gapBefore: () => number;
  children: JSX.Element;
};

function CountSlot(props: CountSlotProps): JSX.Element {
  return (
    <View
      style={{
        width: props.occupied() ? props.width : 0,
        height: props.height,
        marginLeft: props.gapBefore(),
      }}
    >
      {props.children}
    </View>
  );
}

function SymbolCell(props: CountColumnProps & { width: number }): JSX.Element {
  const height = Math.round(props.font.fontSize * CARD_HEIGHT);
  return (
    <Text
      style={{
        ...textStyleOf(props.font),
        width: props.width,
        height,
        lineHeight: height,
        textAlign: "center",
        numberOfLines: 1,
      }}
    >
      {props.textAt(Math.floor(props.frame()))[props.column]?.trim() ?? ""}
    </Text>
  );
}

export function CountFlip(props: CountFlipProps): JSX.Element {
  const component = "CountFlip";
  const range = (): [number, number] => [
    numberOf(component, "from", props.from ?? 0, -COUNT_LIMIT, COUNT_LIMIT),
    numberOf(component, "to", props.to, -COUNT_LIMIT, COUNT_LIMIT),
  ];
  const [from, to] = range();
  const decimals = numberOf(component, "decimals", props.decimals ?? 0, 0, 20);
  const start = numberOf(component, "at", props.at ?? 0, 0);
  const font = fontOf(component, props, 160);
  const cardColor = (): string => cssColorOf(component, "cardColor", props.cardColor ?? DEFAULT_CARD_COLOR);
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 60, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const frame = FrameContext().frame;
  const signed = Math.min(from, to) < 0;
  const widthOf = (value: number): number => Math.abs(value).toFixed(decimals).length;
  const digits = Math.max(widthOf(from), widthOf(to));
  const format = (value: number): string => {
    const magnitude = Math.abs(value).toFixed(decimals).padStart(digits);
    if (!signed) return magnitude;
    return `${Number(value.toFixed(decimals)) < 0 ? "-" : " "}${magnitude}`;
  };
  const fromText = format(from);
  const toText = format(to);
  const textAt = (time: number): string => {
    const [first, last] = range();
    if (Math.max(widthOf(first), widthOf(last)) > digits || (!signed && Math.min(first, last) < 0)) {
      fail(component, `from ${first} and to ${last} must fit the columns made at mount for ${from} and ${to}`);
    }
    const value = first + (last - first) * timing.progress(time - start, timing.duration);
    return format(Math.min(Math.max(first, last), Math.max(Math.min(first, last), value)));
  };
  const columns = Array.from({ length: fromText.length }, (_, column) => ({
    column,
    card: /\d/.test(fromText[column] ?? "") || /\d/.test(toText[column] ?? ""),
  }));
  const edge = (MIN_TEXT_SHARE * config.height) / font.fontSize;
  const cardHeight = Math.round(font.fontSize * CARD_HEIGHT);
  const cardWidth = Math.round(font.fontSize * CARD_WIDTH);
  const symbolWidth = Math.round(font.fontSize * SYMBOL_WIDTH);
  const signWidth = Math.round(font.fontSize * SIGN_WIDTH);
  const gap = Math.round(font.fontSize * 0.08);
  const reserved = (column: number): boolean => signed && column === 0;
  const shown = (column: number): boolean => {
    const flap = flapAt(textAt, frame(), column);
    return flap.before !== "" || flap.after !== "";
  };
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: "100%",
        height: "100%",
        alignItems: "center",
        justifyContent: "center",
        ...props.style,
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center" }}>
        {columns.map(({ column, card }) => {
          const width = card ? cardWidth : reserved(column) ? signWidth : symbolWidth;
          return (
            <CountSlot
              width={width}
              height={cardHeight}
              occupied={() => reserved(column) || shown(column)}
              gapBefore={() => (column > 0 && !reserved(column - 1) && shown(column - 1) ? gap : 0)}
            >
              {card ? (
                <DigitCard
                  column={column}
                  textAt={textAt}
                  frame={frame}
                  font={font}
                  cardColor={cardColor()}
                  edge={edge}
                />
              ) : (
                <SymbolCell column={column} textAt={textAt} frame={frame} font={font} width={width} />
              )}
            </CountSlot>
          );
        })}
        {signed ? <View style={{ width: signWidth, height: cardHeight }} /> : null}
      </View>
    </View>
  );
}

export function Ticker(props: TickerProps): JSX.Element {
  const component = "Ticker";
  if (!Array.isArray(props.words) || props.words.length === 0) {
    fail(component, `words must be a non-empty array, got ${show(props.words)}`);
  }
  const words = props.words.map((word, index) => textOf(component, `words[${index}]`, word));
  const font = fontOf(component, props, DEFAULT_FONT_SIZE);
  const hold = numberOf(component, "hold", props.hold ?? 40, 0);
  const slide = numberOf(component, "slide", props.slide ?? 14, 1);
  const start = numberOf(component, "start", props.start ?? 0, 0);
  const config = ConfigContext();
  const progress = progressOf(easingOf(component, props.easing), config.fps);
  const frame = FrameContext().frame;
  const layouts = words.map((word) => measureTextUnits(component, font, word, "word"));
  const widest = (): number => Math.max(...layouts.map((layout) => layout().width));
  const rowHeight = (): number => Math.max(...layouts.map((layout) => layout().height));
  const position = (time: number): number => {
    const local = time - start;
    if (local < 0) return 0;
    const period = hold + slide;
    const cycle = Math.floor(local / period);
    const within = local - cycle * period;
    return (cycle % words.length) + (within < hold ? 0 : progress(within - hold, slide));
  };
  const rows = [...words, words[0]];
  return (
    <View style={{ position: "relative", width: widest(), height: rowHeight(), overflow: "hidden", ...props.style }}>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: widest(),
          height: rowHeight() * rows.length,
          transform: `translateY(${-position(frame()) * rowHeight()}px)`,
        }}
      >
        {rows.map((word, index) => (
          <Text
            style={{
              ...textStyleOf(font),
              position: "absolute",
              left: 0,
              top: rowHeight() * index,
              width: widest(),
              height: rowHeight(),
              lineHeight: rowHeight(),
              textAlign: "center",
              numberOfLines: 1,
            }}
          >
            {word}
          </Text>
        ))}
      </View>
    </View>
  );
}

type MarkerLook = {
  box: () => MarkerBox;
  padding: () => number;
  color: () => string;
  strokeWidth: () => number;
  draw: () => number;
};

function arrowEnds(box: MarkerBox, padding: number): [[number, number], [number, number]] {
  const head: [number, number] = [box.x - padding, box.y + box.height / 2];
  const length = Math.min(260, Math.max(90, Math.max(box.width, box.height) * 0.6));
  return [[head[0] - length, head[1] - length * 0.35], head];
}

function markerShape(kind: MarkerKind, look: MarkerLook, seed: number | string): JSX.Element {
  const { box, padding } = look;
  if (kind === "circle") {
    return (
      <RoughEllipse
        cx={box().x + box().width / 2}
        cy={box().y + box().height / 2}
        radiusX={(box().width / 2) * Math.SQRT2 + padding()}
        radiusY={(box().height / 2) * Math.SQRT2 + padding()}
        seed={seed}
        stroke={look.color()}
        strokeWidth={look.strokeWidth()}
        draw={look.draw}
      />
    );
  }
  if (kind === "box") {
    return (
      <RoughRect
        x={box().x - padding()}
        y={box().y - padding()}
        width={box().width + 2 * padding()}
        height={box().height + 2 * padding()}
        radius={padding()}
        seed={seed}
        stroke={look.color()}
        strokeWidth={look.strokeWidth()}
        draw={look.draw}
      />
    );
  }
  if (kind === "strike") {
    return (
      <RoughUnderline
        x={box().x - padding()}
        y={box().y + box().height / 2}
        width={box().width + 2 * padding()}
        seed={seed}
        stroke={look.color()}
        strokeWidth={look.strokeWidth()}
        draw={look.draw}
      />
    );
  }
  return (
    <Arrow
      from={arrowEnds(box(), padding())[0]}
      to={arrowEnds(box(), padding())[1]}
      stroke={look.color()}
      strokeWidth={look.strokeWidth()}
      draw={look.draw}
    />
  );
}

export function Marker(props: MarkerProps): JSX.Element {
  const component = "Marker";
  if (typeof props.kind !== "string" || !MARKER_KINDS.includes(props.kind)) {
    fail(component, `kind must be one of ${MARKER_KINDS.join(", ")}, got ${show(props.kind)}`);
  }
  const target = (): MarkerBox => boxOf(component, "box", props.box);
  const padding = (): number => numberOf(component, "padding", props.padding ?? 16, 0);
  const strokeWidth = (): number => positiveOf(component, "strokeWidth", props.strokeWidth ?? 6);
  const color = (): string => cssColorOf(component, "color", props.color ?? MARKER_COLOR);
  const start = numberOf(component, "at", props.at ?? 0, 0);
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 24, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const frame = FrameContext().frame;
  const drawn = (): number => timing.progress(frame() - start, timing.duration);
  if (props.kind === "highlight") {
    return (
      <View
        style={{
          position: "absolute",
          left: target().x - padding() / 2,
          top: target().y + target().height * 0.62,
          width: target().width + padding(),
          height: target().height * 0.3,
          borderRadius: target().height * 0.15,
          backgroundColor: color(),
          opacity: 0.35,
          transformOrigin: "0% 50%",
          transform: `scaleX(${drawn()})`,
        }}
      />
    );
  }
  const look: MarkerLook = { box: target, padding, color, strokeWidth, draw: drawn };
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%" }}>
      {markerShape(props.kind, look, props.seed ?? 1)}
    </View>
  );
}

function boxOf(component: string, name: string, box: MarkerBox): MarkerBox {
  if (typeof box !== "object" || box === null) fail(component, `${name} must be an object, got ${show(box)}`);
  return {
    x: numberOf(component, `${name}.x`, box.x, -Infinity),
    y: numberOf(component, `${name}.y`, box.y, -Infinity),
    width: positiveOf(component, `${name}.width`, box.width),
    height: positiveOf(component, `${name}.height`, box.height),
  };
}

function zoomTransform(
  zoom: number,
  fit: number,
  centerX: number,
  centerY: number,
  width: number,
  height: number,
): string {
  const x = zoom * (width / 2 - fit * centerX);
  const y = zoom * (height / 2 - fit * centerY);
  return `translate(${x}px, ${y}px) scale(${1 + (fit - 1) * zoom})`;
}

export function ZoomTo(props: ZoomToProps): JSX.Element {
  const component = "ZoomTo";
  const target = (): MarkerBox => boxOf(component, "rect", props.rect);
  const start = numberOf(component, "at", props.at ?? 0, 0);
  const content = elementOf(component, "children", props.children);
  const total = numberOf(component, "durationInFrames", props.durationInFrames ?? 120, 3);
  const zoomIn = total * 0.35;
  const hold = total * 0.3;
  const zoomOut = total - zoomIn - hold;
  const config = ConfigContext();
  const progress = progressOf(easingOf(component, props.easing), config.fps);
  const frame = FrameContext().frame;
  const zoomAt = (): number =>
    progress(frame() - start, zoomIn) - progress(frame() - start - zoomIn - hold, zoomOut);
  const transform = (): string => {
    const rect = target();
    const fit = Math.min(config.width / rect.width, config.height / rect.height);
    return zoomTransform(zoomAt(), fit, rect.x + rect.width / 2, rect.y + rect.height / 2, config.width, config.height);
  };
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", overflow: "hidden" }}>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: "100%",
          height: "100%",
          transformOrigin: "0px 0px",
          transform: transform(),
        }}
      >
        {content}
      </View>
    </View>
  );
}

function focusSteps(component: string, steps: FocusStep[]): TrackStep[] {
  if (!Array.isArray(steps) || steps.length === 0) {
    fail(component, `steps must be a non-empty array, got ${show(steps)}`);
  }
  let previous = 0;
  return steps.map((value, index) => {
    const step = objectOf(component, `steps[${index}]`, value);
    const at =
      index === 0
        ? firstStart(component, "steps[0].at", step.at)
        : numberOf(component, `steps[${index}].at`, step.at, 0);
    if (at < previous) fail(component, `steps[${index}].at is ${at}, before the step before it at ${previous}`);
    previous = at;
    const pose = boxPose(
      numberOf(component, `steps[${index}].x`, step.x, -Infinity),
      numberOf(component, `steps[${index}].y`, step.y, -Infinity),
      positiveOf(component, `steps[${index}].width`, step.width),
      positiveOf(component, `steps[${index}].height`, step.height),
    );
    pose.radius = numberOf(component, `steps[${index}].radius`, step.radius ?? 0, 0);
    return { at, items: [{ id: "focus", pose }] };
  });
}

export function FocusBox(props: FocusBoxProps): JSX.Element {
  const component = "FocusBox";
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 24, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const track = buildTrack("focus", focusSteps(component, props.steps), timing);
  const dim = numberOf(component, "dim", props.dim ?? 0.72, 0, 1);
  const ring = props.ring === undefined ? undefined : cssColorOf(component, "ring", props.ring);
  const frame = FrameContext().frame;
  return (
    <Canvas
      style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%" }}
      draw={(context, canvas) => {
        context.clearRect(0, 0, canvas.width, canvas.height);
        const pose = trackPose(track, frame());
        if (pose === null) return;
        const scale = canvas.width / config.width;
        context.save();
        context.scale(scale, scale);
        context.beginPath();
        context.rect(0, 0, config.width, config.height);
        context.roundRect(pose.x, pose.y, pose.width, pose.height, pose.radius);
        context.fillStyle = `rgba(0, 0, 0, ${dim * pose.opacity})`;
        context.fill("evenodd");
        if (ring !== undefined) {
          context.globalAlpha = pose.opacity;
          context.strokeStyle = ring;
          context.lineWidth = 3;
          context.beginPath();
          context.roundRect(pose.x, pose.y, pose.width, pose.height, pose.radius);
          context.stroke();
        }
        context.restore();
      }}
    />
  );
}

function anchorsOf(component: string, anchors: ScrollAnchor[]): ScrollAnchor[] {
  if (!Array.isArray(anchors) || anchors.length === 0) {
    fail(component, `anchors must be a non-empty array, got ${show(anchors)}`);
  }
  let previous = -Infinity;
  return anchors.map((value, index) => {
    const anchor = objectOf(component, `anchors[${index}]`, value);
    const at = numberOf(component, `anchors[${index}].at`, anchor.at, 0);
    if (at < previous) fail(component, `anchors[${index}].at is ${at}, before the anchor before it at ${previous}`);
    previous = at;
    return { at, y: numberOf(component, `anchors[${index}].y`, anchor.y, -Infinity) };
  });
}

export function Scrolly(props: ScrollyProps): JSX.Element {
  const component = "Scrolly";
  const anchors = anchorsOf(component, props.anchors);
  const content = elementOf(component, "children", props.children);
  const height = positiveOf(component, "height", props.height);
  const config = ConfigContext();
  const progress = progressOf(easingOf(component, props.easing), config.fps);
  const frame = FrameContext().frame;
  const offsetAt = (time: number): number => {
    const first = anchors[0];
    if (time <= first.at) return first.y;
    for (let index = 1; index < anchors.length; index++) {
      const previous = anchors[index - 1];
      const next = anchors[index];
      if (time < next.at) return lerp(previous.y, next.y, progress(time - previous.at, next.at - previous.at));
    }
    return anchors[anchors.length - 1].y;
  };
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height, overflow: "hidden", ...props.style }}>
      <View
        style={{
          position: "absolute",
          left: 0,
          top: 0,
          width: "100%",
          transform: `translateY(${-offsetAt(frame())}px)`,
        }}
      >
        {content}
      </View>
    </View>
  );
}

type ParallaxLayerViewProps = {
  depth: number;
  pan: { x: number; y: number };
  eased: () => number;
  children: JSX.Element;
};

function ParallaxLayerView(props: ParallaxLayerViewProps): JSX.Element {
  const shift = (): string => {
    const amount = props.eased() * props.depth;
    return `translate(${-props.pan.x * amount}px, ${-props.pan.y * amount}px)`;
  };
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", transform: shift() }}>
      {props.children}
    </View>
  );
}

export function Parallax(props: ParallaxProps): JSX.Element {
  const component = "Parallax";
  if (!Array.isArray(props.layers) || props.layers.length === 0) {
    fail(component, `layers must be a non-empty array, got ${show(props.layers)}`);
  }
  const layers = props.layers.map((value, index) => {
    const layer = objectOf(component, `layers[${index}]`, value);
    return {
      depth: numberOf(component, `layers[${index}].depth`, layer.depth, -Infinity),
      children: elementOf(component, `layers[${index}].children`, layer.children),
    };
  });
  const panOf = (): { x: number; y: number } => {
    const pan = props.pan;
    if (typeof pan !== "object" || pan === null) fail(component, `pan must be an object with x and y, got ${show(pan)}`);
    return { x: numberOf(component, "pan.x", pan.x, -Infinity), y: numberOf(component, "pan.y", pan.y, -Infinity) };
  };
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 120, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const start = numberOf(component, "at", props.at ?? 0, 0);
  const frame = FrameContext().frame;
  const eased = (): number => timing.progress(frame() - start, timing.duration);
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: "100%",
        height: "100%",
        overflow: "hidden",
        ...props.style,
      }}
    >
      {layers.map((layer) => (
        <ParallaxLayerView depth={layer.depth} pan={panOf()} eased={eased}>
          {layer.children}
        </ParallaxLayerView>
      ))}
    </View>
  );
}

function LogoCell(props: {
  item: JSX.Element;
  left: number;
  top: number;
  width: number;
  height: number;
  radius: number;
  color: string;
  reveal: () => number;
}): JSX.Element {
  return (
    <View
      style={{
        position: "absolute",
        left: props.left,
        top: props.top,
        width: props.width,
        height: props.height,
        borderRadius: props.radius,
        backgroundColor: props.color,
        alignItems: "center",
        justifyContent: "center",
        overflow: "hidden",
        opacity: clamp01(props.reveal()),
        transform: `translateY(${(1 - props.reveal()) * props.height * 0.12}px)`,
      }}
    >
      {props.item}
    </View>
  );
}

export function LogoGrid(props: LogoGridProps): JSX.Element {
  const component = "LogoGrid";
  if (!Array.isArray(props.items) || props.items.length === 0) {
    fail(component, `items must be a non-empty array of elements, got ${show(props.items)}`);
  }
  const items = props.items.map((item, index) => elementOf(component, `items[${index}]`, item));
  const count = items.length;
  const columns = props.columns ?? Math.min(count, 4);
  if (!Number.isInteger(columns) || columns < 1) {
    fail(component, `columns must be a whole number of at least 1, got ${show(columns)}`);
  }
  const cellWidth = positiveOf(component, "cellWidth", props.cellWidth);
  const cellHeight = positiveOf(component, "cellHeight", props.cellHeight);
  const gap = numberOf(component, "gap", props.gap ?? 24, 0);
  const radius = numberOf(component, "radius", props.radius ?? 24, 0);
  const color = cssColorOf(component, "cardColor", props.cardColor ?? "rgba(255, 255, 255, 0.06)");
  const start = numberOf(component, "at", props.at ?? 0, 0);
  const stagger = numberOf(component, "stagger", props.stagger ?? 4, 0);
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 24, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const frame = FrameContext().frame;
  const rows = Math.ceil(count / columns);
  const gridWidth = columns * cellWidth + (columns - 1) * gap;
  const gridHeight = rows * cellHeight + (rows - 1) * gap;
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: "100%",
        height: "100%",
        alignItems: "center",
        justifyContent: "center",
        ...props.style,
      }}
    >
      <View style={{ position: "relative", width: gridWidth, height: gridHeight }}>
        {items.map((item, index) => (
          <LogoCell
            item={item}
            left={(index % columns) * (cellWidth + gap)}
            top={Math.floor(index / columns) * (cellHeight + gap)}
            width={cellWidth}
            height={cellHeight}
            radius={radius}
            color={color}
            reveal={() => timing.progress(frame() - start - index * stagger, timing.duration)}
          />
        ))}
      </View>
    </View>
  );
}

export function DeviceShowcase(props: DeviceShowcaseProps): JSX.Element {
  const component = "DeviceShowcase";
  const content = elementOf(component, "children", props.children);
  const width = positiveOf(component, "width", props.width);
  const height = positiveOf(component, "height", props.height);
  const tilt = props.tilt ?? { x: 12, y: -20 };
  const tiltX = numberOf(component, "tilt.x", tilt.x, -180, 180);
  const tiltY = numberOf(component, "tilt.y", tilt.y, -180, 180);
  const perspective = positiveOf(component, "perspective", props.perspective ?? 1600);
  const radius = numberOf(component, "radius", props.radius ?? Math.round(width * 0.05), 0);
  const color = cssColorOf(component, "color", props.color ?? "#0f172a");
  const start = numberOf(component, "at", props.at ?? 0, 0);
  const config = ConfigContext();
  const timing = timingOf(
    component,
    { durationInFrames: props.durationInFrames ?? 48, easing: props.easing, stagger: 0, fadeBlur: 0 },
    config.fps,
  );
  const frame = FrameContext().frame;
  const entrance = (): number => timing.progress(frame() - start, timing.duration);
  const sweep = (): number =>
    clamp01((frame() - start - timing.duration * 0.5) / (timing.duration * 1.2));
  const bezel = Math.round(width * 0.025);
  const glint = (): string => {
    const center = -30 + 140 * sweep();
    const edge = "rgba(255, 255, 255, 0)";
    return (
      `linear-gradient(115deg, ${edge} ${center - 12}%, ` +
      `rgba(255, 255, 255, 0.22) ${center}%, ${edge} ${center + 12}%)`
    );
  };
  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        top: 0,
        width: "100%",
        height: "100%",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <View
        style={{
          position: "relative",
          width,
          height,
          borderRadius: radius,
          backgroundColor: color,
          overflow: "hidden",
          boxShadow: `0 ${height * 0.05}px ${height * 0.1}px rgba(0, 0, 0, 0.5)`,
          opacity: clamp01(entrance()),
          transform: `perspective(${perspective}px) translateY(${(1 - entrance()) * height * 0.1}px) ` +
            `rotateX(${tiltX * entrance()}deg) rotateY(${tiltY * entrance()}deg)`,
        }}
      >
        <View
          style={{
            position: "absolute",
            left: bezel,
            top: bezel,
            right: bezel,
            bottom: bezel,
            borderRadius: Math.max(0, radius - bezel),
            overflow: "hidden",
          }}
        >
          {content}
        </View>
        <View
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width: "100%",
            height: "100%",
            backgroundImage: glint(),
          }}
        />
      </View>
    </View>
  );
}
