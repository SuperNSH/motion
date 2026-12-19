import { Canvas, host, Text, View, type CanvasRenderingContext2D, type JSX, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext } from "./host";
import { useKit } from "./kit";
import { interpolate, random } from "./math";

export type TextBy = "char" | "word" | "line";

export const textPresets = ["rise", "fade", "drop", "scale", "blur", "wave", "flip", "slide", "typewriter", "bounce"] as const;

export type TextPreset = (typeof textPresets)[number];

export type TextFont = {
  fontFamily?: string;
  fontSize?: number;
  fontWeight?: number;
  fontStyle?: "normal" | "italic";
  letterSpacing?: number;
  lineHeight?: number;
  textAlign?: "left" | "center" | "right" | "justify";
  color?: string;
};

export type TextMeasure = {
  width: number;
  height: number;
  ascent: number;
  descent: number;
  lines: { text: string; width: number }[];
};

export type TextUnit = {
  text: string;
  line: number;
  x: number;
  y: number;
  width: number;
  height: number;
};

export type MeasureOptions = TextFont & {
  text: string;
  maxWidth?: number;
  maxLines?: number;
};

export type FitTextProps = TextFont & {
  children: string;
  within: number;
  max?: number;
  min?: number;
  lines?: number;
};

export type AnimatedTextProps = TextFont & {
  children: string;
  by?: TextBy;
  preset?: TextPreset;
  stagger?: number;
  duration?: number;
  delay?: number;
  maxWidth?: number;
  maxLines?: number;
};

export type TypewriterProps = TextFont & {
  children: string;
  speed?: number;
  delay?: number;
  cursor?: string | false;
  maxWidth?: number;
};

export type CounterProps = TextFont & {
  from?: number;
  to: number;
  durationInFrames?: number;
  delay?: number;
  easing?: (progress: number) => number;
  decimals?: number;
  separators?: string;
  prefix?: string;
  suffix?: string;
  format?: (value: number) => string;
};

export type NumberWheelProps = TextFont & {
  from?: number;
  to: number;
  durationInFrames?: number;
  delay?: number;
  easing?: (progress: number) => number;
  decimals?: number;
  digitWidth?: number;
  separators?: string;
};

export type ScrambleProps = TextFont & {
  children: string;
  delay?: number;
  durationInFrames?: number;
  charset?: string;
};

export type OutlineTextProps = TextFont & {
  children: string;
  strokeColor?: string;
  strokeWidth?: number;
};

export type GradientTextProps = TextFont & {
  children: string;
  colors?: string[];
  angle?: number;
  shift?: number;
};

export type HighlightTextProps = TextFont & {
  children: string;
  highlight?: string;
  delay?: number;
  stagger?: number;
  duration?: number;
};

export type UnderlineTextProps = TextFont & {
  children: string;
  lineColor?: string;
  thickness?: number;
  offset?: number;
  delay?: number;
  stagger?: number;
  duration?: number;
};

export type RollingTextProps = TextFont & {
  from: string;
  to: string;
  delay?: number;
  stagger?: number;
  duration?: number;
};

export type TextPathProps = TextFont & {
  children: string;
  points: [number, number][];
  width: number;
  height: number;
  progress?: number | (() => number);
  offset?: number;
};

type TextLayout = {
  by: TextBy;
  width: number;
  height: number;
  ascent: number;
  descent: number;
  units: TextUnit[];
};

type Font = {
  fontFamily: string | null;
  fontSize: number;
  fontWeight: number;
  fontStyle: "normal" | "italic";
  letterSpacing: number;
  lineHeight: number;
  align: "left" | "center" | "right" | "justify";
  color: string | undefined;
};

type Pose = {
  opacity: number;
  x: number;
  y: number;
  scale: number;
  rotateX: number;
  blur: number;
};

type Placed = { unit: TextUnit; index: number };

const DEFAULT_FONT_SIZE = 48;
const DEFAULT_STAGGER: Record<TextBy, number> = { char: 2, word: 5, line: 12 };
const DEFAULT_CHARSET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!@#$%&*+?";
const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "100%" };
const REST: Pose = { opacity: 1, x: 0, y: 0, scale: 1, rotateX: 0, blur: 0 };
const HIDDEN: Pose = { opacity: 0, x: 0, y: 0, scale: 1, rotateX: 0, blur: 0 };

function fail(component: string, message: string): never {
  throw new Error(`${component}: ${message}`);
}

function finite(component: string, name: string, value: number): number {
  if (!Number.isFinite(value)) fail(component, `${name} must be a finite number, not ${value}`);
  return value;
}

function atLeast(component: string, name: string, value: number, least: number): number {
  if (!Number.isFinite(value) || value < least) fail(component, `${name} must be a number from ${least}, not ${value}`);
  return value;
}

function positive(component: string, name: string, value: number): number {
  if (!Number.isFinite(value) || value <= 0) fail(component, `${name} must be a positive number, not ${value}`);
  return value;
}

function whole(component: string, name: string, value: number, least: number): number {
  if (!Number.isInteger(value) || value < least) {
    fail(component, `${name} must be a whole number from ${least}, not ${value}`);
  }
  return value;
}

function optionalPositive(component: string, name: string, value: number | undefined): number | undefined {
  return value === undefined ? undefined : positive(component, name, value);
}

function optionalWhole(component: string, name: string, value: number | undefined, least: number): number | undefined {
  return value === undefined ? undefined : whole(component, name, value, least);
}

function unitInterval(component: string, name: string, value: number): number {
  if (!(value >= 0 && value <= 1)) fail(component, `${name} must be from 0 to 1, not ${value}`);
  return value;
}

function content(component: string, value: unknown, name = "children"): string {
  if (typeof value !== "string") fail(component, `${name} must be a string, not ${String(value)}`);
  return value;
}

function textBy(component: string, value: string): TextBy {
  if (value === "char" || value === "word" || value === "line") return value;
  return fail(component, `by must be char, word or line, not "${value}"`);
}

function textPreset(component: string, value: string): TextPreset {
  if ((textPresets as readonly string[]).includes(value)) return value as TextPreset;
  return fail(component, `preset must be one of ${textPresets.join(", ")}, not "${value}"`);
}

function resolveFont(component: string, font: TextFont): Font {
  const fontWeight = atLeast(component, "fontWeight", font.fontWeight ?? 400, 1);
  if (fontWeight > 1000) fail(component, `fontWeight must be at most 1000, not ${fontWeight}`);
  return {
    fontFamily: font.fontFamily ?? null,
    fontSize: positive(component, "fontSize", font.fontSize ?? DEFAULT_FONT_SIZE),
    fontWeight,
    fontStyle: font.fontStyle ?? "normal",
    letterSpacing: finite(component, "letterSpacing", font.letterSpacing ?? 0),
    lineHeight: atLeast(component, "lineHeight", font.lineHeight ?? 0, 0),
    align: font.textAlign ?? "left",
    color: font.color,
  };
}

function textStyle(font: Font): ViewStyle {
  const style: ViewStyle = {
    fontSize: font.fontSize,
    fontWeight: font.fontWeight,
    fontStyle: font.fontStyle,
    letterSpacing: font.letterSpacing,
    textAlign: font.align,
  };
  if (font.fontFamily !== null) style.fontFamily = font.fontFamily;
  if (font.lineHeight > 0) style.lineHeight = font.lineHeight;
  if (font.color !== undefined) style.color = font.color;
  return style;
}

function placedStyle(unit: TextUnit, font: Font): ViewStyle {
  return {
    ...textStyle(font),
    position: "absolute",
    left: unit.x,
    top: unit.y,
    width: unit.width + font.fontSize,
    height: unit.height,
    numberOfLines: 1,
    textAlign: "left",
  };
}

function containerStyle(value: TextLayout | null): ViewStyle {
  if (value === null) return { position: "relative" };
  return { position: "relative", width: value.width, height: value.height };
}

function inked(value: TextLayout | null): Placed[] {
  if (value === null) return [];
  return value.units.flatMap((unit, index) => (unit.text.trim() === "" ? [] : [{ unit, index }]));
}

function colored(font: Font, props: TextFont): () => Font {
  return () => ({ ...font, color: props.color });
}

function kitArgs(
  font: Font,
  text: string,
  extra: { by?: TextBy; maxWidth?: number; maxLines?: number },
): Record<string, unknown> {
  return {
    text,
    fontFamily: font.fontFamily,
    fontSize: font.fontSize,
    fontWeight: font.fontWeight,
    fontStyle: font.fontStyle,
    letterSpacing: font.letterSpacing,
    lineHeight: font.lineHeight,
    align: font.align,
    by: extra.by ?? "char",
    maxWidth: extra.maxWidth ?? null,
    maxLines: extra.maxLines ?? 0,
  };
}

function estimateWidth(font: Font, line: string): number {
  let width = 0;
  for (const character of Array.from(line)) {
    width += (character.trim() === "" ? 0.28 : 0.56) * font.fontSize + font.letterSpacing;
  }
  return width;
}

function estimateLayout(font: Font, text: string, by: TextBy): TextLayout {
  const height = font.lineHeight > 0 ? font.lineHeight : font.fontSize * 1.2;
  const ascent = font.fontSize * 0.8;
  const units: TextUnit[] = [];
  if (by === "line") {
    text.split("\n").forEach((line, index) => {
      if (line.trim() !== "") {
        units.push({ text: line, line: index, x: 0, y: index * height, width: estimateWidth(font, line), height });
      }
    });
  } else {
    const pieces = by === "char" ? Array.from(text) : text.match(/\S+|\s+/g) ?? [];
    let x = 0;
    for (const piece of pieces) {
      const width = estimateWidth(font, piece);
      if (piece.trim() !== "") units.push({ text: piece, line: 0, x, y: 0, width, height });
      x += width;
    }
  }
  const width = units.reduce((widest, unit) => Math.max(widest, unit.x + unit.width), 0);
  const lines = by === "line" ? units.reduce((count, unit) => Math.max(count, unit.line + 1), 0) : 1;
  const bottom = lines * height;
  return { by, width, height: bottom, ascent, descent: bottom - ascent, units };
}

function geometry(font: Font, text: string, by: TextBy, options: { maxWidth?: number; maxLines?: number }): () => TextLayout {
  return useKit<TextLayout>("text-units", kitArgs(font, text, { by, ...options }), estimateLayout(font, text, by));
}

export function measureTextUnits(component: string, font: TextFont, text: string, by: TextBy): () => TextLayout {
  return geometry(resolveFont(component, font), text, by, {});
}

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

function easeOutCubic(progress: number): number {
  return 1 - (1 - progress) ** 3;
}

function easeOutBack(progress: number): number {
  const overshoot = 1.70158;
  return 1 + (overshoot + 1) * (progress - 1) ** 3 + overshoot * (progress - 1) ** 2;
}

function easeOutBounce(progress: number): number {
  const scale = 7.5625;
  const period = 2.75;
  if (progress < 1 / period) return scale * progress * progress;
  if (progress < 2 / period) {
    const shifted = progress - 1.5 / period;
    return scale * shifted * shifted + 0.75;
  }
  if (progress < 2.5 / period) {
    const shifted = progress - 2.25 / period;
    return scale * shifted * shifted + 0.9375;
  }
  const shifted = progress - 2.625 / period;
  return scale * shifted * shifted + 0.984375;
}

const POSES: Record<Exclude<TextPreset, "typewriter">, (progress: number, size: number) => Pose> = {
  rise: (progress, size) => ({ ...REST, opacity: progress, y: (1 - easeOutCubic(progress)) * size * 0.6 }),
  fade: (progress) => ({ ...REST, opacity: progress }),
  drop: (progress, size) => ({
    ...REST,
    opacity: Math.min(1, progress * 2),
    y: -(1 - easeOutBack(progress)) * size * 0.9,
  }),
  scale: (progress) => ({ ...REST, opacity: progress, scale: 0.3 + 0.7 * easeOutBack(progress) }),
  blur: (progress, size) => ({
    ...REST,
    opacity: progress,
    y: (1 - progress) * size * 0.2,
    blur: (1 - progress) * size * 0.35,
  }),
  wave: (progress, size) => ({ ...REST, opacity: progress, y: -Math.sin(progress * Math.PI) * size * 0.45 }),
  flip: (progress) => ({ ...REST, opacity: progress, rotateX: (1 - easeOutCubic(progress)) * 90 }),
  slide: (progress, size) => ({ ...REST, opacity: progress, x: -(1 - easeOutCubic(progress)) * size * 0.9 }),
  bounce: (progress, size) => ({
    ...REST,
    opacity: Math.min(1, progress * 3),
    y: -(1 - easeOutBounce(progress)) * size * 0.8,
  }),
};

function poseFor(preset: TextPreset, frame: number, start: number, duration: number, size: number): Pose {
  const local = frame - start;
  if (preset === "typewriter") return local >= 0 ? REST : HIDDEN;
  const progress = clamp01(local / duration);
  if (progress <= 0) return HIDDEN;
  return progress >= 1 ? REST : POSES[preset](progress, size);
}

function poseStyle(pose: Pose, size: number): ViewStyle {
  const style: ViewStyle = { opacity: pose.opacity, translate: [pose.x, pose.y] };
  const transforms: string[] = [];
  if (pose.rotateX !== 0) transforms.push(`perspective(${size * 10}px) rotateX(${pose.rotateX}deg)`);
  if (pose.scale !== 1) transforms.push(`scale(${pose.scale})`);
  if (transforms.length > 0) style.transform = transforms.join(" ");
  if (pose.blur > 0) style.filter = `blur(${pose.blur}px)`;
  return style;
}

export function useMeasureText(options: MeasureOptions): () => TextMeasure {
  const component = "useMeasureText";
  const text = content(component, options.text);
  const font = resolveFont(component, options);
  const maxWidth = optionalPositive(component, "maxWidth", options.maxWidth);
  const fallback = estimateLayout(font, text, "line");
  const lines = text.split("\n").map((line) => ({ text: line, width: estimateWidth(font, line) }));
  return useKit<TextMeasure>(
    "measure-text",
    kitArgs(font, text, { maxWidth, maxLines: optionalWhole(component, "maxLines", options.maxLines, 1) }),
    { width: fallback.width, height: fallback.height, ascent: fallback.ascent, descent: fallback.descent, lines },
  );
}

export type TextOverflow = "clip" | "ellipsis" | (string & {});

export type TextFitResult = { text: string; width: number; truncated: boolean };

export type TextFitOptions = TextFont & { text: string; maxWidth: number; overflow?: TextOverflow };

function suffixOf(overflow: TextOverflow): string {
  if (overflow === "clip") return "";
  if (overflow === "ellipsis") return "…";
  return overflow;
}

export function useTextFit(options: TextFitOptions): () => TextFitResult {
  const component = "textFit";
  const text = content(component, options.text, "text");
  const font = resolveFont(component, options);
  const width = positive(component, "maxWidth", options.maxWidth);
  const overflow = options.overflow ?? "ellipsis";
  if (typeof overflow !== "string") fail(component, `overflow must be "clip", "ellipsis" or a string, not ${String(overflow)}`);
  const estimate = estimateWidth(font, text);
  return useKit<TextFitResult>(
    "text-fit",
    { ...kitArgs(font, text, {}), width, suffix: suffixOf(overflow) },
    { text, width: estimate, truncated: estimate > width },
  );
}

export function textFit(text: string, maxWidth: number, style: TextFont = {}, overflow?: TextOverflow): () => TextFitResult {
  return useTextFit({ ...style, text, maxWidth, overflow });
}

export function breakLines(text: string, maxWidth: number, style: TextFont = {}): () => string[] {
  const measured = useMeasureText({ ...style, text, maxWidth });
  return () => measured().lines.map((line) => line.text);
}

type FitAnswer = { fontSize: number };

export function FitText(props: FitTextProps): JSX.Element {
  const component = "FitText";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const within = positive(component, "within", props.within);
  const largest = positive(component, "max", props.max ?? 240);
  const smallest = positive(component, "min", props.min ?? 8);
  if (largest < smallest) fail(component, `max ${largest} is below min ${smallest}`);
  const lines = whole(component, "lines", props.lines ?? 1, 1);
  const fit = useKit<FitAnswer>(
    "fit-text",
    { ...kitArgs(font, text, {}), width: within, lines, minSize: smallest, maxSize: largest },
    { fontSize: smallest },
  );
  const painted = colored(font, props);
  return <Text style={{ ...textStyle(painted()), width: within, fontSize: fit().fontSize }}>{text}</Text>;
}

export function AnimatedText(props: AnimatedTextProps): JSX.Element {
  const component = "AnimatedText";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const by = textBy(component, props.by ?? "word");
  const preset = textPreset(component, props.preset ?? "rise");
  const stagger = atLeast(component, "stagger", props.stagger ?? DEFAULT_STAGGER[by], 0);
  const duration = positive(component, "duration", props.duration ?? 18);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const frame = FrameContext().frame;
  const painted = colored(font, props);
  const layout = useKit<TextLayout | null>(
    "text-units",
    kitArgs(font, text, {
      by,
      maxWidth: optionalPositive(component, "maxWidth", props.maxWidth),
      maxLines: optionalWhole(component, "maxLines", props.maxLines, 1),
    }),
    null,
  );
  return (
    <View style={containerStyle(layout())}>
      <If when={layout() === null}>{() => <Text style={textStyle(painted())}>{text}</Text>}</If>
      <If when={layout() !== null}>
        {() => (
          <View style={FILL}>
            {inked(layout()).map(({ unit, index }) => (
              <Text
                style={{
                  ...placedStyle(unit, painted()),
                  ...poseStyle(poseFor(preset, frame(), delay + index * stagger, duration, font.fontSize), font.fontSize),
                }}
              >
                {unit.text}
              </Text>
            ))}
          </View>
        )}
      </If>
    </View>
  );
}

function typedCount(units: TextUnit[], frame: number, delay: number, perCharacter: number): number {
  if (frame < delay) return 0;
  return Math.min(units.length, Math.floor((frame - delay) / perCharacter) + 1);
}

function cursorStyle(
  value: TextLayout | null,
  frame: number,
  delay: number,
  perCharacter: number,
  blink: number,
  font: Font,
): ViewStyle {
  const units = value?.units ?? [];
  const typed = typedCount(units, frame, delay, perCharacter);
  const anchor = units[Math.max(0, typed - 1)];
  const left = anchor === undefined ? 0 : typed === 0 ? anchor.x : anchor.x + anchor.width;
  return {
    ...textStyle(font),
    position: "absolute",
    left,
    top: anchor?.y ?? 0,
    width: font.fontSize,
    height: anchor?.height ?? font.fontSize * 1.2,
    numberOfLines: 1,
    textAlign: "left",
    opacity: Math.floor(frame / blink) % 2 === 0 ? 1 : 0,
  };
}

export function Typewriter(props: TypewriterProps): JSX.Element {
  const component = "Typewriter";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const speed = positive(component, "speed", props.speed ?? 24);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const cursor = props.cursor ?? "|";
  const fps = ConfigContext().fps;
  const perCharacter = fps / speed;
  const blink = Math.max(1, Math.round(fps / 2));
  const frame = FrameContext().frame;
  const painted = colored(font, props);
  const layout = useKit<TextLayout | null>(
    "text-units",
    kitArgs(font, text, { by: "char", maxWidth: optionalPositive(component, "maxWidth", props.maxWidth) }),
    null,
  );
  return (
    <View style={containerStyle(layout())}>
      <If when={layout() === null}>{() => <Text style={textStyle(painted())}>{text}</Text>}</If>
      <If when={layout() !== null}>
        {() => (
          <View style={FILL}>
            {inked(layout()).map(({ unit, index }) => (
              <Text style={{ ...placedStyle(unit, painted()), opacity: frame() >= delay + index * perCharacter ? 1 : 0 }}>
                {unit.text}
              </Text>
            ))}
            {cursor === false ? null : (
              <Text style={cursorStyle(layout(), frame(), delay, perCharacter, blink, painted())}>{cursor}</Text>
            )}
          </View>
        )}
      </If>
    </View>
  );
}

function formatCount(value: number, decimals: number, separators: string, prefix: string, suffix: string): string {
  const fixed = Math.abs(value).toFixed(decimals);
  const [whole, fraction] = fixed.split(".");
  const negative = value < 0 && Number(fixed) !== 0 ? "-" : "";
  const digits = whole.replace(/\B(?=(\d{3})+(?!\d))/g, () => separators);
  return `${prefix}${negative}${digits}${fraction === undefined ? "" : `.${fraction}`}${suffix}`;
}

export function Counter(props: CounterProps): JSX.Element {
  const component = "Counter";
  const font = resolveFont(component, props);
  const painted = colored(font, props);
  const from = (): number => finite(component, "from", props.from ?? 0);
  const to = (): number => finite(component, "to", props.to);
  const duration = positive(component, "durationInFrames", props.durationInFrames ?? 60);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const decimals = whole(component, "decimals", props.decimals ?? 0, 0);
  if (decimals > 20) fail(component, `decimals must be at most 20, not ${decimals}`);
  const separators = props.separators ?? ",";
  const prefix = props.prefix ?? "";
  const suffix = props.suffix ?? "";
  const easing = props.easing ?? easeOutCubic;
  const frame = FrameContext().frame;
  const show = props.format ?? ((value: number) => formatCount(value, decimals, separators, prefix, suffix));
  return (
    <Text style={textStyle(painted())}>
      {show(interpolate(frame(), [delay, delay + duration], [from(), to()], { easing, extrapolateLeft: "clamp", extrapolateRight: "clamp" }))}
    </Text>
  );
}

function wrapBy(value: number, period: number): number {
  return ((value % period) + period) % period;
}

function wheelPosition(scaled: number, place: number): number {
  const unit = 10 ** place;
  return Math.floor(scaled / unit) + clamp01((scaled % unit) - (unit - 1));
}

export function NumberWheel(props: NumberWheelProps): JSX.Element {
  const component = "NumberWheel";
  const font = resolveFont(component, props);
  const painted = colored(font, props);
  const duration = positive(component, "durationInFrames", props.durationInFrames ?? 60);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const decimals = whole(component, "decimals", props.decimals ?? 0, 0);
  if (decimals > 20) fail(component, `decimals must be at most 20, not ${decimals}`);
  const rawDigitWidth = props.digitWidth ?? 0.62;
  if (!Number.isFinite(rawDigitWidth) || rawDigitWidth <= 0 || rawDigitWidth > 4) {
    fail(
      component,
      `digitWidth must be an em-multiplier between 0 and 4 (default 0.62, not pixels), not ${rawDigitWidth}`,
    );
  }
  const digitWidth = rawDigitWidth * font.fontSize;
  const separators = props.separators ?? ",";
  const lineHeight = font.lineHeight > 0 ? font.lineHeight : font.fontSize * 1.2;
  const easing = props.easing ?? easeOutCubic;
  const scale = 10 ** decimals;
  const scaledRange = (): [number, number] => {
    const from = atLeast(component, "from", props.from ?? 0, 0);
    const to = atLeast(component, "to", props.to, 0);
    if (Math.max(from, to) * scale > Number.MAX_SAFE_INTEGER) {
      fail(component, `from ${from} and to ${to} with ${decimals} decimals need more digits than a number keeps`);
    }
    return [Math.round(from * scale), Math.round(to * scale)];
  };
  const top = Math.max(Math.floor(Math.log10(Math.max(...scaledRange(), 1))), decimals);
  const frame = FrameContext().frame;
  const scaledAt = (): number => {
    const range = scaledRange();
    if (Math.max(...range) >= 10 ** (top + 1)) {
      fail(component, `from and to must fit the ${top + 1} wheels made at mount`);
    }
    return interpolate(frame(), [delay, delay + duration], range, {
      easing,
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
    });
  };
  const digitStyle = (): ViewStyle => ({
    ...textStyle(painted()),
    width: digitWidth,
    height: lineHeight,
    lineHeight,
    textAlign: "center",
  });
  const digits = Array.from({ length: 11 }, (_, index) => index % 10);
  const column = (place: number): JSX.Element => (
    <View style={{ width: digitWidth, height: lineHeight, overflow: "hidden" }}>
      <View style={{ width: digitWidth, translate: [0, -wrapBy(wheelPosition(scaledAt(), place), 10) * lineHeight] }}>
        {digits.map((digit) => (
          <Text style={digitStyle()}>{String(digit)}</Text>
        ))}
      </View>
    </View>
  );
  const cells: JSX.Element[] = [];
  for (let place = top; place >= 0; place--) {
    const exponent = place - decimals;
    if (exponent === -1) cells.push(<Text style={{ ...textStyle(painted()), width: font.fontSize * 0.3 }}>.</Text>);
    if (exponent >= 0 && exponent % 3 === 2 && place < top && separators !== "") {
      cells.push(<Text style={{ ...textStyle(painted()), width: font.fontSize * 0.3 }}>{separators}</Text>);
    }
    cells.push(column(place));
  }
  return <View style={{ flexDirection: "row", alignItems: "center" }}>{cells}</View>;
}

function scrambled(characters: string[], resolveAt: number[], charset: string[], frame: number): string {
  let out = "";
  characters.forEach((character, index) => {
    if (character.trim() === "" || frame >= resolveAt[index]) out += character;
    else out += charset[Math.floor(random(`${index}:${Math.floor(frame)}`) * charset.length)];
  });
  return out;
}

export function Scramble(props: ScrambleProps): JSX.Element {
  const component = "Scramble";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const duration = positive(component, "durationInFrames", props.durationInFrames ?? 30);
  const charset = Array.from(props.charset ?? DEFAULT_CHARSET);
  if (charset.length === 0) fail(component, "charset must not be empty");
  const characters = Array.from(text);
  const resolveAt = characters.map((_, index) => delay + ((index + 1) * duration) / characters.length);
  const frame = FrameContext().frame;
  const painted = colored(font, props);
  return <Text style={textStyle(painted())}>{scrambled(characters, resolveAt, charset, frame())}</Text>;
}

function canvasFont(font: Font): string {
  const italic = font.fontStyle === "italic" ? "italic " : "";
  return `${italic}${font.fontWeight} ${font.fontSize}px ${font.fontFamily ?? "Inter"}`;
}

function canvasSize(layout: TextLayout, pad: number): ViewStyle {
  return { width: layout.width + pad * 2, height: layout.height + pad * 2 };
}

function canvasPlacement(layout: TextLayout, pad: number): ViewStyle {
  return { position: "absolute", left: -pad, top: -pad, ...canvasSize(layout, pad) };
}

export function OutlineText(props: OutlineTextProps): JSX.Element {
  const component = "OutlineText";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const strokeWidth = atLeast(component, "strokeWidth", props.strokeWidth ?? font.fontSize * 0.06, 0);
  const pad = strokeWidth + font.fontSize * 0.1;
  const layout = geometry(font, text, "char", {});
  return (
    <View style={containerStyle(layout())}>
      <Canvas
        style={canvasPlacement(layout(), pad)}
        draw={(context: CanvasRenderingContext2D) => {
          const value = layout();
          context.font = canvasFont(font);
          context.textBaseline = "alphabetic";
          context.lineJoin = "round";
          context.lineWidth = strokeWidth * 2;
          context.strokeStyle = props.strokeColor ?? "#000000";
          for (const unit of value.units) {
            context.strokeText(unit.text, pad + unit.x, pad + unit.y + value.ascent);
          }
          context.fillStyle = props.color ?? "#ffffff";
          for (const unit of value.units) {
            context.fillText(unit.text, pad + unit.x, pad + unit.y + value.ascent);
          }
        }}
      />
    </View>
  );
}

export function GradientText(props: GradientTextProps): JSX.Element {
  const component = "GradientText";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const colorsOf = (): string[] => {
    const colors = props.colors ?? ["#f472b6", "#38bdf8", "#a3e635"];
    if (colors.length < 2) fail(component, "colors needs at least two colors");
    return colors;
  };
  colorsOf();
  const angle = finite(component, "angle", props.angle ?? 0);
  const shift = finite(component, "shift", props.shift ?? 0);
  const pad = font.fontSize * 0.1;
  const frame = FrameContext().frame;
  const layout = geometry(font, text, "char", {});
  return (
    <View style={containerStyle(layout())}>
      <Canvas
        style={canvasPlacement(layout(), pad)}
        draw={(context: CanvasRenderingContext2D) => {
          const value = layout();
          const colors = colorsOf();
          const radians = (angle * Math.PI) / 180;
          const dx = Math.cos(radians);
          const dy = Math.sin(radians);
          const span = Math.abs(value.width * dx) + Math.abs(value.height * dy);
          if (span === 0) return;
          const repeats = shift !== 0;
          const travel = repeats ? wrapBy(shift * frame(), span) : 0;
          const along = -span / 2 - travel;
          const length = repeats ? 2 * span : span;
          const centerX = pad + value.width / 2;
          const centerY = pad + value.height / 2;
          const gradient = context.createLinearGradient(
            centerX + dx * along,
            centerY + dy * along,
            centerX + dx * (along + length),
            centerY + dy * (along + length),
          );
          const stops = repeats ? 2 * colors.length : colors.length - 1;
          for (let step = 0; step <= stops; step++) {
            gradient.addColorStop(step / stops, colors[repeats ? step % colors.length : step]);
          }
          context.font = canvasFont(font);
          context.textBaseline = "alphabetic";
          context.fillStyle = gradient;
          for (const unit of value.units) {
            context.fillText(unit.text, pad + unit.x, pad + unit.y + value.ascent);
          }
        }}
      />
    </View>
  );
}

export function HighlightText(props: HighlightTextProps): JSX.Element {
  const component = "HighlightText";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const stagger = atLeast(component, "stagger", props.stagger ?? 8, 0);
  const duration = positive(component, "duration", props.duration ?? 14);
  const pad = font.fontSize * 0.14;
  const frame = FrameContext().frame;
  const painted = colored(font, props);
  const layout = geometry(font, text, "word", {});
  return (
    <View style={containerStyle(layout())}>
      <View style={FILL}>
        {inked(layout()).map(({ unit, index }) => (
          <View
            style={{
              position: "absolute",
              left: unit.x - pad,
              top: unit.y + unit.height * 0.14,
              width: (unit.width + pad * 2) * easeOutCubic(clamp01((frame() - delay - index * stagger) / duration)),
              height: unit.height * 0.72,
              borderRadius: unit.height * 0.2,
              backgroundColor: props.highlight ?? "#facc15",
            }}
          />
        ))}
        {inked(layout()).map(({ unit }) => (
          <Text style={placedStyle(unit, painted())}>{unit.text}</Text>
        ))}
      </View>
    </View>
  );
}

export function UnderlineText(props: UnderlineTextProps): JSX.Element {
  const component = "UnderlineText";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  const thickness = positive(component, "thickness", props.thickness ?? font.fontSize * 0.07);
  const offset = finite(component, "offset", props.offset ?? font.fontSize * 0.12);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const stagger = atLeast(component, "stagger", props.stagger ?? 6, 0);
  const duration = positive(component, "duration", props.duration ?? 16);
  const frame = FrameContext().frame;
  const painted = colored(font, props);
  const layout = geometry(font, text, "word", {});
  return (
    <View style={containerStyle(layout())}>
      <View style={FILL}>
        {inked(layout()).map(({ unit }) => (
          <Text style={placedStyle(unit, painted())}>{unit.text}</Text>
        ))}
        {inked(layout()).map(({ unit, index }) => (
          <View
            style={{
              position: "absolute",
              left: unit.x,
              top: unit.y + layout().ascent + offset,
              width: unit.width * easeOutCubic(clamp01((frame() - delay - index * stagger) / duration)),
              height: thickness,
              borderRadius: thickness / 2,
              backgroundColor: props.lineColor ?? "#38bdf8",
            }}
          />
        ))}
      </View>
    </View>
  );
}

function extentStyle(width: number, height: number): ViewStyle {
  return { position: "relative", width, height };
}

function rollCell(unit: TextUnit, font: () => Font, before: string, after: string, progress: () => number): JSX.Element {
  const slot = (): ViewStyle => placedStyle({ ...unit, x: 0, y: 0 }, font());
  return (
    <View
      style={{
        position: "absolute",
        left: unit.x,
        top: unit.y,
        width: unit.width + font().fontSize,
        height: unit.height,
        overflow: "hidden",
      }}
    >
      {before === "" ? null : (
        <Text style={{ ...slot(), translate: [0, -progress() * unit.height], opacity: 1 - progress() }}>{before}</Text>
      )}
      {after === "" ? null : <Text style={{ ...slot(), translate: [0, (1 - progress()) * unit.height] }}>{after}</Text>}
    </View>
  );
}

export function RollingText(props: RollingTextProps): JSX.Element {
  const component = "RollingText";
  const from = content(component, props.from, "from");
  const to = content(component, props.to, "to");
  const font = resolveFont(component, props);
  const delay = atLeast(component, "delay", props.delay ?? 0, 0);
  const stagger = atLeast(component, "stagger", props.stagger ?? 2, 0);
  const duration = positive(component, "duration", props.duration ?? 18);
  const frame = FrameContext().frame;
  const painted = colored(font, props);
  const fromLayout = geometry(font, from, "char", {});
  const toLayout = geometry(font, to, "char", {});
  const progressAt = (index: number): number => clamp01((frame() - delay - index * stagger) / duration);
  return (
    <View
      style={extentStyle(
        Math.max(toLayout().width, fromLayout().width),
        Math.max(toLayout().height, fromLayout().height),
      )}
    >
      <View style={FILL}>
        {toLayout().units.map((unit, index) => {
          const before = fromLayout().units[index]?.text ?? "";
          if (before === unit.text) return <Text style={placedStyle(unit, painted())}>{unit.text}</Text>;
          return rollCell(unit, painted, before, unit.text, () => progressAt(index));
        })}
        {fromLayout().units.map((unit, index) =>
          index < toLayout().units.length ? null : rollCell(unit, painted, unit.text, "", () => progressAt(index)),
        )}
      </View>
    </View>
  );
}

type PathSample = { x: number; y: number; angle: number };

function pathSampler(points: [number, number][]): { length: number; at: (distance: number) => PathSample } {
  const lengths = [0];
  for (let index = 1; index < points.length; index++) {
    const [ax, ay] = points[index - 1];
    const [bx, by] = points[index];
    const step = Math.hypot(bx - ax, by - ay);
    if (step === 0) fail("TextPath", `points ${index - 1} and ${index} are the same point`);
    lengths.push(lengths[index - 1] + step);
  }
  const length = lengths[lengths.length - 1];
  const at = (distance: number): PathSample => {
    const along = Math.min(length, Math.max(0, distance));
    let segment = 1;
    while (segment < points.length - 1 && lengths[segment] < along) segment++;
    const [ax, ay] = points[segment - 1];
    const [bx, by] = points[segment];
    const span = lengths[segment] - lengths[segment - 1];
    const t = (along - lengths[segment - 1]) / span;
    return {
      x: ax + (bx - ax) * t,
      y: ay + (by - ay) * t,
      angle: (Math.atan2(by - ay, bx - ax) * 180) / Math.PI,
    };
  };
  return { length, at };
}

function checkOnPath(value: TextLayout, path: { length: number }, offset: number): void {
  const needed = offset + value.width;
  if (needed > path.length) {
    host.post("supermotion:cancel-render", {
      message: `TextPath: the text needs ${needed.toFixed(1)} points of path, but the path is ${path.length.toFixed(1)} points long`,
    });
  }
}

export function TextPath(props: TextPathProps): JSX.Element {
  const component = "TextPath";
  const text = content(component, props.children);
  const font = resolveFont(component, props);
  if (!Array.isArray(props.points) || props.points.length < 2) fail(component, "points needs at least two points");
  for (const [x, y] of props.points) {
    finite(component, "point x", x);
    finite(component, "point y", y);
  }
  const path = pathSampler(props.points);
  if (!(path.length > 0)) fail(component, "points must trace a path with length");
  const width = positive(component, "width", props.width);
  const height = positive(component, "height", props.height);
  const offset = finite(component, "offset", props.offset ?? 0);
  const revealed = (): number => {
    const progress = typeof props.progress === "function" ? props.progress() : (props.progress ?? 1);
    return unitInterval(component, "progress", progress) * path.length;
  };
  const painted = colored(font, props);
  const estimate = estimateLayout(font, text, "char");
  const measured = useKit<TextLayout | null>("text-units", kitArgs(font, text, { by: "char" }), null);
  const placed = (): Placed[] => {
    const answer = measured();
    if (answer !== null) checkOnPath(answer, path, offset);
    return inked(answer ?? estimate);
  };
  return (
    <View style={{ position: "relative", width, height }}>
      {placed().map(({ unit }) => {
        const sample = path.at(offset + unit.x + unit.width / 2);
        const boxWidth = unit.width + font.fontSize;
        return (
          <Text
            style={{
              ...textStyle(painted()),
              position: "absolute",
              left: sample.x - boxWidth / 2,
              top: sample.y - unit.height / 2,
              width: boxWidth,
              height: unit.height,
              numberOfLines: 1,
              textAlign: "center",
              transform: `rotate(${sample.angle}deg)`,
              opacity: offset + unit.x + unit.width / 2 <= revealed() ? 1 : 0,
            }}
          >
            {unit.text}
          </Text>
        );
      })}
    </View>
  );
}

