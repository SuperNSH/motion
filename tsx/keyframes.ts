import { interpolateColors } from "./color";
import { parseColor } from "./color-parse";
import type { EasingFunction } from "./easing";
import { interpolate, type InterpolateOptions } from "./math";

export type KeyframeValue = number | readonly number[] | string;

export type Keyframe<T extends KeyframeValue = KeyframeValue> = {
  at: number;
  value: T;
  easing?: EasingFunction;
};

type ValueKind = "number" | "array" | "style" | "color";

const STYLE_VALUE = /^[+-]?(\d+\.?\d*|\.\d+)([a-zA-Z%]*)$/;

export function interpolateStyle(
  input: number,
  inputRange: number[],
  outputRange: string[],
  options: InterpolateOptions = {},
): string {
  if (!Number.isFinite(input)) throw new Error(`interpolateStyle: input must be a finite number, got ${input}`);
  if (inputRange.length < 2) throw new Error(`interpolateStyle: inputRange needs at least two values, got ${inputRange.length}`);
  if (inputRange.length !== outputRange.length) {
    throw new Error(`interpolateStyle: inputRange has ${inputRange.length} values but outputRange has ${outputRange.length}`);
  }
  inputRange.forEach((value, index) => {
    if (!Number.isFinite(value) || (index > 0 && !(value > inputRange[index - 1]))) {
      throw new Error(`interpolateStyle: inputRange must be finite and strictly increasing, got ${value} at ${index}`);
    }
  });
  const parts = outputRange.map((text) => {
    const match = STYLE_VALUE.exec(text.trim());
    if (match === null) throw new Error(`interpolateStyle: "${text}" is not a number with a unit, such as "10px"`);
    return { amount: Number(match[1]), unit: match[2], text };
  });
  const unit = parts[0]?.unit ?? "";
  const mixed = parts.find((part) => part.unit !== unit);
  if (mixed !== undefined) {
    throw new Error(`interpolateStyle: the units differ: "${parts[0].text}" and "${mixed.text}"`);
  }
  return `${interpolate(input, inputRange, parts.map((part) => part.amount), options)}${unit}`;
}

function unitOf(text: string): string {
  return STYLE_VALUE.exec(text.trim())?.[2] ?? "";
}

function copyOf(value: KeyframeValue): KeyframeValue {
  return typeof value === "number" || typeof value === "string" ? value : [...value];
}

function kindOf(value: KeyframeValue): ValueKind {
  if (typeof value === "number") return "number";
  if (typeof value === "string") return STYLE_VALUE.test(value.trim()) ? "style" : "color";
  return "array";
}

export function keyframes(frames: Keyframe<number>[]): (frame: number) => number;
export function keyframes(frames: Keyframe<readonly number[]>[]): (frame: number) => number[];
export function keyframes(frames: Keyframe<string>[]): (frame: number) => string;
export function keyframes(frames: Keyframe[]): (frame: number) => KeyframeValue {
  if (frames.length === 0) throw new Error("keyframes: needs at least one keyframe");
  const list = frames.slice();
  const first = list[0].value;
  const kind = kindOf(first);
  const width = typeof first === "number" || typeof first === "string" ? 0 : first.length;
  list.forEach((keyframe, index) => {
    if (!Number.isFinite(keyframe.at)) throw new Error(`keyframes: keyframe ${index} has a non-finite at: ${keyframe.at}`);
    if (index > 0 && keyframe.at < list[index - 1].at) {
      throw new Error(`keyframes: keyframe ${index} at ${keyframe.at} comes before keyframe ${index - 1} at ${list[index - 1].at}`);
    }
    const found = kindOf(keyframe.value);
    if (found !== kind) throw new Error(`keyframes: keyframe ${index} holds a ${found} value, but keyframe 0 holds a ${kind} value; kinds: number, array, style, color`);
    if (typeof keyframe.value === "number" && !Number.isFinite(keyframe.value)) {
      throw new Error(`keyframes: keyframe ${index} has a non-finite value: ${keyframe.value}`);
    }
    if (typeof keyframe.value === "string" && found === "color") {
      parseColor(keyframe.value, `keyframes: keyframe ${index}`);
    }
    if (
      typeof keyframe.value === "string" &&
      typeof first === "string" &&
      found === "style" &&
      unitOf(keyframe.value) !== unitOf(first)
    ) {
      throw new Error(`keyframes: keyframe ${index} ("${keyframe.value}") and keyframe 0 ("${first}") have different units`);
    }
    if (typeof keyframe.value !== "number" && typeof keyframe.value !== "string") {
      keyframe.value.forEach((element) => {
        if (!Number.isFinite(element)) throw new Error(`keyframes: keyframe ${index} has a non-finite value: ${element}`);
      });
    }
    if (typeof keyframe.value !== "number" && typeof keyframe.value !== "string" && keyframe.value.length !== width) {
      throw new Error(`keyframes: keyframe ${index} has ${keyframe.value.length} values, but keyframe 0 has ${width}`);
    }
  });
  return (frame: number): KeyframeValue => {
    if (!Number.isFinite(frame)) throw new Error(`keyframes: frame must be a finite number, got ${frame}`);
    let index = -1;
    for (let i = 0; i < list.length && list[i].at <= frame; i++) index = i;
    if (index < 0) return copyOf(list[0].value);
    if (index === list.length - 1) return copyOf(list[index].value);
    const from = list[index];
    const to = list[index + 1];
    const range = [from.at, to.at];
    const span: InterpolateOptions = { easing: from.easing, extrapolateLeft: "clamp", extrapolateRight: "clamp" };
    const a = from.value;
    const b = to.value;
    if (typeof a === "number" && typeof b === "number") return interpolate(frame, range, [a, b], span);
    if (typeof a === "string" && typeof b === "string") {
      return kind === "style" ? interpolateStyle(frame, range, [a, b], span) : interpolateColors(frame, range, [a, b], span);
    }
    if (typeof a !== "number" && typeof a !== "string" && typeof b !== "number" && typeof b !== "string") {
      return a.map((value, element) => interpolate(frame, range, [value, b[element]], span));
    }
    throw new Error("keyframes: mixed value kinds");
  };
}
