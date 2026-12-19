import { untracked } from "nsh";

import { checkRange, send, type FrameInfo } from "./host";

export type VoiceDuck = {
  depthDb?: number;
  attack?: number;
  hold?: number;
  release?: number;
  mergeGap?: number;
};

export type LoopVolumeCurveBehavior = "repeat" | "extend";

export type SoundProps = {
  volume?: number | ((frame: number) => number);
  fadeIn?: number;
  fadeOut?: number;
  pan?: number;
  playbackRate?: number;
  preservePitch?: boolean;
  pitch?: number;
  lowpass?: number;
  highpass?: number;
  loopVolumeCurveBehavior?: LoopVolumeCurveBehavior;
  audioStreamIndex?: number;
  voice?: boolean;
  duckUnderVoice?: boolean | VoiceDuck;
};

export const RATE_TOLERANCE = 1e-9;

const postedAudio = new Set<string>();

const ENVELOPE_POINTS = 64;
const ENVELOPE_TOLERANCE = 0.002;
const MAX_LOOP_CLIPS = 1000;
const MAX_VOLUME = 4;
const MIN_RATE = 0.01;
const MAX_RATE = 100;
const MAX_STREAM_INDEX = 64;
const MAX_DUCK_SECONDS = 60;
const DUCK_DEFAULTS: Required<VoiceDuck> = { depthDb: -12, attack: 0.2, hold: 0.3, release: 0.8, mergeGap: 0.8 };

export type Sound = {
  volume: number | ((frame: number) => number);
  fadeIn: number;
  fadeOut: number;
  pan: number;
  playbackRate: number;
  pitch: number;
  lowpass: number | null;
  highpass: number | null;
  preservePitch: boolean;
  loopVolumeCurveBehavior: LoopVolumeCurveBehavior;
  audioStreamIndex: number;
  voice: boolean;
  duck: Required<VoiceDuck> | null;
};

type Gain = { volume: number; envelope: [number, number][] | null };

export function soundOf(component: string, props: SoundProps, sequenceRate: number): Sound {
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
    preservePitch: flag(component, "preservePitch", props.preservePitch, true),
    loopVolumeCurveBehavior: loopCurve(component, props.loopVolumeCurveBehavior),
    audioStreamIndex: streamIndex(component, props.audioStreamIndex),
    voice: flag(component, "voice", props.voice, false),
    duck: duckOf(component, props.duckUnderVoice),
  };
}

function flag(component: string, prop: string, value: boolean | undefined, fallback: boolean): boolean {
  if (value === undefined) return fallback;
  if (typeof value !== "boolean") throw new Error(`${component}: ${prop} must be true or false, got ${JSON.stringify(value)}`);
  return value;
}

function loopCurve(component: string, value: LoopVolumeCurveBehavior | undefined): LoopVolumeCurveBehavior {
  if (value === undefined || value === "extend" || value === "repeat") return value ?? "extend";
  throw new Error(`${component}: loopVolumeCurveBehavior must be "repeat" or "extend", got ${JSON.stringify(value)}`);
}

function streamIndex(component: string, value: number | undefined): number {
  const index = checkRange(component, "audioStreamIndex", value ?? 0, 0, MAX_STREAM_INDEX);
  if (!Number.isInteger(index)) throw new Error(`${component}: audioStreamIndex must be a whole number, got ${index}`);
  return index;
}

const DUCK_KEYS = Object.keys(DUCK_DEFAULTS);

function duckOf(component: string, value: boolean | VoiceDuck | undefined): Required<VoiceDuck> | null {
  if (value === undefined || value === false) return null;
  if (value !== true && (typeof value !== "object" || value === null || Array.isArray(value))) {
    throw new Error(`${component}: duckUnderVoice must be true, false, or an options object, got ${JSON.stringify(value)}`);
  }
  const given: VoiceDuck = value === true ? {} : value;
  const unknown = Object.keys(given).filter((key) => !DUCK_KEYS.includes(key));
  if (unknown.length > 0) {
    throw new Error(
      `${component}: unknown duckUnderVoice option ${unknown.map((k) => JSON.stringify(k)).join(", ")}; valid options are ${DUCK_KEYS.join(", ")}`,
    );
  }
  return {
    depthDb: checkRange(component, "duckUnderVoice.depthDb", given.depthDb ?? DUCK_DEFAULTS.depthDb, -60, 0),
    attack: checkRange(component, "duckUnderVoice.attack", given.attack ?? DUCK_DEFAULTS.attack, 0, MAX_DUCK_SECONDS),
    hold: checkRange(component, "duckUnderVoice.hold", given.hold ?? DUCK_DEFAULTS.hold, 0, MAX_DUCK_SECONDS),
    release: checkRange(component, "duckUnderVoice.release", given.release ?? DUCK_DEFAULTS.release, 0, MAX_DUCK_SECONDS),
    mergeGap: checkRange(component, "duckUnderVoice.mergeGap", given.mergeGap ?? DUCK_DEFAULTS.mergeGap, 0, MAX_DUCK_SECONDS),
  };
}

function soundRate(component: string, own: number, sequenceRate: number): number {
  const product = own * sequenceRate;
  if (!Number.isFinite(product) || product < MIN_RATE - RATE_TOLERANCE || product > MAX_RATE + RATE_TOLERANCE) {
    throw new Error(
      `${component}: its sound plays at playbackRate ${own} times the sequence rate ${sequenceRate} = ${product}, which must be from ${MIN_RATE} to ${MAX_RATE}; set muted for a picture at another speed`,
    );
  }
  return Math.min(MAX_RATE, Math.max(MIN_RATE, product));
}

function sampleGain(volume: (frame: number) => number, frames: number, firstFrame: number): number[] {
  const samples: number[] = [];
  for (let frame = 0; frame < frames; frame++) {
    const value = untracked(() => volume(firstFrame + frame));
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

function gainOf(sound: Sound, frames: number, fps: number, firstFrame: number): Gain {
  const fades = sound.fadeIn > 0 || sound.fadeOut > 0;
  if (typeof sound.volume === "number" && !fades) return { volume: sound.volume, envelope: null };
  const level = typeof sound.volume === "number" ? constantLevel(sound.volume) : sound.volume;
  const samples = sampleGain(level, frames, firstFrame).map(
    (value, frame) => value * fadeGain(frame, frames, sound.fadeIn, sound.fadeOut),
  );
  if (samples.every((value) => value === samples[0])) return { volume: samples[0], envelope: null };
  const points = envelopePoints(samples).map(([frame, value]): [number, number] => [frame / fps, value]);
  return { volume: 1, envelope: points };
}

function constantLevel(level: number): (frame: number) => number {
  return () => level;
}

export type ClipWindow = { start: number; end: number | null };

export function clipWindows(component: string, info: FrameInfo, from: number, durationInFrames: number): ClipWindow[] {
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

export type AudioClip = {
  src: string;
  trimStart: number;
  trimEnd: number | undefined;
  sound: Sound;
  loop: boolean;
  video: boolean;
};

export function postClip(
  clip: AudioClip,
  window: ClipWindow,
  fps: number,
  durationInFrames: number,
  firstFrame = 0,
): void {
  const { start, end } = window;
  const { sound } = clip;
  const playable =
    clip.trimEnd === undefined ? Infinity : ((clip.trimEnd - clip.trimStart) / sound.playbackRate) * fps;
  const fadeOutEnd = sound.fadeOut > 0 && !clip.loop ? start + playable : Infinity;
  const frames = Math.max(1, Math.min(end ?? Infinity, durationInFrames, fadeOutEnd) - start);
  const gain = gainOf(sound, frames, fps, firstFrame);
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
    sound.preservePitch,
    sound.loopVolumeCurveBehavior,
    sound.audioStreamIndex,
    sound.voice,
    JSON.stringify(sound.duck),
  ].join("|");
  if (postedAudio.has(key)) return;
  postedAudio.add(key);
  send("supermotion:audio", {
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
    preservePitch: sound.preservePitch,
    loopVolumeCurveBehavior: sound.loopVolumeCurveBehavior,
    audioStreamIndex: sound.audioStreamIndex,
    voice: sound.voice,
    duck: sound.duck,
  });
}
