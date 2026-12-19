import { Canvas, type CanvasRenderingContext2D, type JSX, type ViewStyle } from "nsh";

import { useKit } from "./kit";
import { ConfigContext, FrameContext, isAudioPass } from "./host";
import { interpolateColors } from "./color";

const BYTE = 255;
const MAX_BANDS = 64;
const DEFAULT_BANDS = 32;
const RELEASE_SPAN = 4;
const DEFAULT_PULSE_DECAY = 8;
const MIN_BAR = 2;
const TAU = Math.PI * 2;
const DEFAULT_WAVEFORM_POINTS = 1024;
const MAX_WAVEFORM_POINTS = 4096;
const DEFAULT_RELEASE = 0.12;

export type AudioSample = {
  readonly volume: number;
  readonly peak: number;
  readonly bands: readonly number[];
};

export type AudioData = {
  at(frame: number): AudioSample;
};

export type AudioDataOptions = {
  bands?: number;
};

type Analysis = {
  frames: number;
  bands: number;
  volume: number[];
  peak: number[];
  spectrum: number[];
};

const SILENT_ANALYSIS: Analysis = { frames: 0, bands: 0, volume: [], peak: [], spectrum: [] };

export function useAudioData(src: string, options: AudioDataOptions = {}): () => AudioData {
  const bands = wholeCount(options.bands ?? DEFAULT_BANDS, "useAudioData", "bands");
  const config = ConfigContext();
  const answer = useKit<Analysis>(
    "audio-data",
    { src, fps: config.fps, bands, to: config.durationInFrames },
    SILENT_ANALYSIS,
  );
  let view: { analysis: Analysis; data: AudioData } | undefined;
  return () => {
    const analysis = answer();
    if (view?.analysis !== analysis) view = { analysis, data: sampleAt(analysis, bands) };
    return view.data;
  };
}

function sampleAt(analysis: Analysis, bands: number): AudioData {
  const silent: AudioSample = { volume: 0, peak: 0, bands: new Array<number>(bands).fill(0) };
  return {
    at(frame: number): AudioSample {
      const index = Math.floor(frame);
      if (!(index >= 0 && index < analysis.frames)) return silent;
      const start = index * bands;
      return {
        volume: analysis.volume[index] / BYTE,
        peak: analysis.peak[index] / BYTE,
        bands: analysis.spectrum.slice(start, start + bands).map((level) => level / BYTE),
      };
    },
  };
}

export type WaveformData = {
  readonly points: number;
  readonly seconds: number;
  readonly peaks: readonly number[];
};

export type WaveformOptions = {
  points?: number;
};

export function useWaveform(src: string, options: WaveformOptions = {}): () => WaveformData {
  const points = wholeCount(options.points ?? DEFAULT_WAVEFORM_POINTS, "useWaveform", "points", MAX_WAVEFORM_POINTS);
  const answer = useKit<WaveformAnswer>("audio-waveform", { src, points }, NO_WAVEFORM);
  let view: { answer: WaveformAnswer; data: WaveformData } | undefined;
  return () => {
    const raw = answer();
    if (view?.answer !== raw) {
      const peaks = raw.peaks.map((level) => (level / BYTE) * 2 - 1);
      view = { answer: raw, data: { points: raw.points, seconds: raw.seconds, peaks } };
    }
    return view.data;
  };
}

export type WaveformBar = {
  readonly index: number;
  readonly low: number;
  readonly high: number;
  readonly amplitude: number;
};

export type WaveformPortion = {
  startTimeInSeconds: number;
  durationInSeconds: number;
  numberOfSamples: number;
};

export function getWaveformPortion(waveform: WaveformData, portion: WaveformPortion): WaveformBar[] {
  const count = wholeCount(portion.numberOfSamples, "getWaveformPortion", "numberOfSamples", MAX_WAVEFORM_POINTS);
  const start = portion.startTimeInSeconds;
  const duration = positive(portion.durationInSeconds, "getWaveformPortion", "durationInSeconds");
  if (!Number.isFinite(start) || start < 0) {
    throw new Error(`getWaveformPortion: startTimeInSeconds must be finite and not negative, got ${start}`);
  }
  const perSecond = waveform.seconds > 0 ? waveform.points / waveform.seconds : 0;
  const bars: WaveformBar[] = [];
  for (let index = 0; index < count; index++) {
    const first = Math.max(0, Math.floor((start + (duration * index) / count) * perSecond));
    const end = Math.min(waveform.points, Math.ceil((start + (duration * (index + 1)) / count) * perSecond));
    let low = 0;
    let high = 0;
    for (let point = first; point < end; point++) {
      low = Math.min(low, waveform.peaks[point * 2]);
      high = Math.max(high, waveform.peaks[point * 2 + 1]);
    }
    bars.push({ index, low, high, amplitude: Math.max(-low, high) });
  }
  return bars;
}

export type SmoothingOptions = {
  fps: number;
  release?: number;
};

export function smoothedBands(data: AudioData, frame: number, options: SmoothingOptions): number[] {
  const fps = positive(options.fps, "smoothedBands", "fps");
  const release = positive(options.release ?? DEFAULT_RELEASE, "smoothedBands", "release");
  return releasedBands(data, Math.floor(frame), fps, release, data.at(frame).bands.length);
}

export function smoothedVolume(data: AudioData, frame: number, options: SmoothingOptions): number {
  const fps = positive(options.fps, "smoothedVolume", "fps");
  const release = positive(options.release ?? DEFAULT_RELEASE, "smoothedVolume", "release");
  return releasedLevel(data, Math.floor(frame), fps, release);
}

export type Beats = {
  readonly bpm: number;
  readonly beats: readonly number[];
  beatAt(frame: number): number;
  pulse(frame: number, decay?: number): number;
};

type BeatAnswer = { bpm: number; beats: number[] };

const NO_BEATS: BeatAnswer = { bpm: 0, beats: [] };

export function useBeats(src: string): Beats {
  const fps = ConfigContext().fps;
  const answer = useKit<BeatAnswer>("audio-beats", { src }, NO_BEATS);
  return {
    get bpm() {
      return answer().bpm;
    },
    get beats() {
      return answer().beats;
    },
    beatAt(frame: number): number {
      return lastAtOrBefore(answer().beats, frame / fps);
    },
    pulse(frame: number, decay: number = DEFAULT_PULSE_DECAY): number {
      if (!Number.isFinite(decay) || decay < 0) throw new Error(`useBeats: decay must be finite and not negative, got ${decay}`);
      const beats = answer().beats;
      const seconds = frame / fps;
      const index = lastAtOrBefore(beats, seconds);
      return index < 0 ? 0 : Math.exp(-decay * (seconds - beats[index]));
    },
  };
}

function lastAtOrBefore(times: readonly number[], seconds: number): number {
  let low = 0;
  let high = times.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (times[middle] <= seconds) low = middle + 1;
    else high = middle;
  }
  return low - 1;
}

export type SilenceSpan = {
  readonly start: number;
  readonly end: number;
};

export type SilenceOptions = {
  threshold?: number;
  minSeconds?: number;
};

export function useSilences(src: string, options: SilenceOptions = {}): () => readonly SilenceSpan[] {
  const threshold = options.threshold ?? -50;
  const minSeconds = options.minSeconds ?? 0.5;
  if (!Number.isFinite(threshold) || threshold > 0) {
    throw new Error(`useSilences: threshold is a level in dB at or below 0, got ${threshold}`);
  }
  if (!Number.isFinite(minSeconds) || minSeconds < 0) {
    throw new Error(`useSilences: minSeconds must be finite and not negative, got ${minSeconds}`);
  }
  const answer = useKit<{ spans: SilenceSpan[] }>("audio-silences", { src, threshold, minSeconds }, { spans: [] });
  return () => answer().spans;
}

export type SpectrumKind = "bars" | "line" | "circle" | "mirror";

export type SpectrumProps = {
  src: string;
  bands?: number;
  kind?: SpectrumKind;
  color?: string;
  release?: number;
  style?: ViewStyle;
};

const SPECTRUM_KINDS: readonly string[] = ["bars", "line", "circle", "mirror"];

export function Spectrum(props: SpectrumProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const kindOf = (): SpectrumKind => {
    const kind = props.kind ?? "bars";
    if (!SPECTRUM_KINDS.includes(kind)) {
      throw new Error(`Spectrum: kind must be bars, line, circle or mirror, got "${kind}"`);
    }
    return kind;
  };
  kindOf();
  const bands = wholeCount(props.bands ?? DEFAULT_BANDS, "Spectrum", "bands");
  const release = positive(props.release ?? 0.12, "Spectrum", "release");
  const data = useAudioData(props.src, { bands });
  const frame = FrameContext().frame;
  const fps = ConfigContext().fps;
  return (
    <Canvas
      style={{ width: 960, height: 320, ...props.style }}
      draw={(cx, size) => {
        const levels = releasedBands(data(), frame(), fps, release, bands);
        drawSpectrum(cx, size, levels, kindOf(), props.color ?? "#38bdf8");
      }}
    />
  );
}

function drawSpectrum(
  cx: CanvasRenderingContext2D,
  size: { width: number; height: number },
  levels: number[],
  kind: SpectrumKind,
  color: string,
): void {
  const { width, height } = size;
  const count = levels.length;
  const slot = width / count;
  const bar = slot * 0.64;
  const gradient = cx.createLinearGradient(0, height, 0, 0);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, interpolateColors(0.55, [0, 1], [color, "#ffffff"]));
  if (kind === "bars") {
    cx.fillStyle = gradient;
    levels.forEach((level, index) => {
      const top = Math.max(MIN_BAR, level * height);
      cx.beginPath();
      cx.roundRect(index * slot + (slot - bar) / 2, height - top, bar, top, bar / 2);
      cx.fill();
    });
    return;
  }
  if (kind === "mirror") {
    cx.fillStyle = gradient;
    levels.forEach((level, index) => {
      const half = Math.max(MIN_BAR / 2, (level * height) / 2);
      cx.beginPath();
      cx.roundRect(index * slot + (slot - bar) / 2, height / 2 - half, bar, half * 2, bar / 2);
      cx.fill();
    });
    return;
  }
  if (kind === "line") {
    const points = levels.map((level, index) => ({
      x: count > 1 ? (index / (count - 1)) * width : width / 2,
      y: height - level * height * 0.94,
    }));
    const first = points[0];
    const last = points[count - 1];
    cx.beginPath();
    points.forEach((point, index) => (index === 0 ? cx.moveTo(point.x, point.y) : cx.lineTo(point.x, point.y)));
    cx.lineTo(last.x, height);
    cx.lineTo(first.x, height);
    cx.closePath();
    cx.globalAlpha = 0.18;
    cx.fillStyle = color;
    cx.fill();
    cx.globalAlpha = 1;
    cx.beginPath();
    points.forEach((point, index) => (index === 0 ? cx.moveTo(point.x, point.y) : cx.lineTo(point.x, point.y)));
    cx.lineJoin = "round";
    cx.lineWidth = 4;
    cx.strokeStyle = gradient;
    cx.stroke();
    return;
  }
  const centreX = width / 2;
  const centreY = height / 2;
  const radius = Math.min(width, height);
  const inner = radius * 0.2;
  cx.lineCap = "round";
  cx.lineWidth = Math.max(2, (TAU * inner * 0.55) / count);
  cx.strokeStyle = color;
  levels.forEach((level, index) => {
    const angle = -Math.PI / 2 + (TAU * index) / count;
    const outer = inner + Math.max(MIN_BAR, level * radius * 0.3);
    cx.beginPath();
    cx.moveTo(centreX + Math.cos(angle) * inner, centreY + Math.sin(angle) * inner);
    cx.lineTo(centreX + Math.cos(angle) * outer, centreY + Math.sin(angle) * outer);
    cx.stroke();
  });
}

export type VolumeMeterProps = {
  src: string;
  orientation?: "vertical" | "horizontal";
  color?: string;
  release?: number;
  style?: ViewStyle;
};

const METER_HOLD_SECONDS = 0.6;

export function VolumeMeter(props: VolumeMeterProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const orientation = props.orientation ?? "vertical";
  if (orientation !== "vertical" && orientation !== "horizontal") {
    throw new Error(`VolumeMeter: orientation must be vertical or horizontal, got "${orientation}"`);
  }
  const release = positive(props.release ?? 0.15, "VolumeMeter", "release");
  const data = useAudioData(props.src, { bands: 1 });
  const frame = FrameContext().frame;
  const fps = ConfigContext().fps;
  const size = orientation === "vertical" ? { width: 48, height: 360 } : { width: 360, height: 48 };
  return (
    <Canvas
      style={{ ...size, ...props.style }}
      draw={(cx, canvas) => {
        const now = Math.floor(frame());
        const level = releasedLevel(data(), now, fps, release);
        const peak = meterLevel(heldPeak(data(), now, fps, METER_HOLD_SECONDS));
        drawMeter(cx, canvas, orientation, level, peak, props.color ?? "#34d399");
      }}
    />
  );
}

const METER_FLOOR_DB = -50;

function meterLevel(volume: number): number {
  const decibels = 20 * Math.log10(Math.max(volume, 1e-9));
  return Math.min(1, Math.max(0, (decibels - METER_FLOOR_DB) / -METER_FLOOR_DB));
}

function releasedLevel(data: AudioData, frame: number, fps: number, release: number): number {
  let held = 0;
  const reach = Math.ceil(release * fps * RELEASE_SPAN);
  for (let ago = 0; ago <= reach && frame - ago >= 0; ago++) {
    held = Math.max(held, meterLevel(data.at(frame - ago).volume) * Math.exp(-ago / (release * fps)));
  }
  return held;
}

function heldPeak(data: AudioData, frame: number, fps: number, seconds: number): number {
  let held = 0;
  const reach = Math.ceil(seconds * fps);
  for (let ago = 0; ago <= reach && frame - ago >= 0; ago++) {
    held = Math.max(held, data.at(frame - ago).peak);
  }
  return held;
}

function drawMeter(
  cx: CanvasRenderingContext2D,
  size: { width: number; height: number },
  orientation: "vertical" | "horizontal",
  level: number,
  peak: number,
  color: string,
): void {
  const { width, height } = size;
  const along = orientation === "vertical" ? height : width;
  const across = orientation === "vertical" ? width : height;
  const radius = across / 2;
  const track = (x: number, y: number, w: number, h: number) => {
    cx.beginPath();
    cx.roundRect(x, y, w, h, radius);
    cx.fill();
  };
  cx.fillStyle = "rgba(255, 255, 255, 0.08)";
  track(0, 0, width, height);
  const fill = Math.min(along, Math.max(level * along, 0));
  const gradient =
    orientation === "vertical"
      ? cx.createLinearGradient(0, height, 0, 0)
      : cx.createLinearGradient(0, 0, width, 0);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, interpolateColors(0.55, [0, 1], [color, "#ffffff"]));
  cx.fillStyle = gradient;
  if (fill >= 1 && orientation === "vertical") track(0, along - fill, across, fill);
  else if (fill >= 1) track(0, 0, fill, across);
  const marker = Math.min(along - 3, Math.max(0, peak * along));
  cx.fillStyle = "#ffffff";
  if (orientation === "vertical") cx.fillRect(0, along - marker - 2, across, 3);
  else cx.fillRect(marker - 1, 0, 3, across);
}

export type WaveformProps = {
  src: string;
  points?: number;
  color?: string;
  progress?: () => number;
  style?: ViewStyle;
};

type WaveformAnswer = { points: number; seconds: number; peaks: number[] };

const NO_WAVEFORM: WaveformAnswer = { points: 0, seconds: 0, peaks: [] };

export function Waveform(props: WaveformProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const points = wholeCount(props.points ?? 160, "Waveform", "points", 4096);
  const answer = useKit<WaveformAnswer>("audio-waveform", { src: props.src, points }, NO_WAVEFORM);
  return (
    <Canvas
      style={{ width: 960, height: 160, ...props.style }}
      draw={(cx, size) => {
        const played = props.progress ? Math.min(1, Math.max(0, props.progress())) : 1;
        drawWaveform(cx, size, answer().peaks, played, props.color ?? "#38bdf8");
      }}
    />
  );
}

function drawWaveform(
  cx: CanvasRenderingContext2D,
  size: { width: number; height: number },
  peaks: number[],
  played: number,
  color: string,
): void {
  const { width, height } = size;
  const count = peaks.length / 2;
  if (count === 0) return;
  const middle = height / 2;
  const slot = width / count;
  const bar = slot * 0.6;
  cx.fillStyle = color;
  for (let index = 0; index < count; index++) {
    const low = (peaks[index * 2] / BYTE) * 2 - 1;
    const high = (peaks[index * 2 + 1] / BYTE) * 2 - 1;
    const top = middle - high * middle * 0.92;
    const bottom = middle - low * middle * 0.92;
    const reached = (index + 0.5) / count <= played;
    cx.globalAlpha = reached ? 1 : 0.3;
    cx.beginPath();
    cx.roundRect(index * slot + (slot - bar) / 2, top, bar, Math.max(MIN_BAR, bottom - top), bar / 2);
    cx.fill();
  }
  cx.globalAlpha = 1;
}

export type BeatPulseProps = {
  src: string;
  size?: number;
  color?: string;
  style?: ViewStyle;
};

export function BeatPulse(props: BeatPulseProps): JSX.Element {
  if (isAudioPass()) return null as unknown as JSX.Element;
  const size = positive(props.size ?? 240, "BeatPulse", "size");
  const beats = useBeats(props.src);
  const frame = FrameContext().frame;
  return (
    <Canvas
      style={{ width: size, height: size, ...props.style }}
      draw={(cx, canvas) => {
        const pulse = beats.pulse(frame());
        drawPulse(cx, canvas, pulse, props.color ?? "#f472b6");
      }}
    />
  );
}

function drawPulse(cx: CanvasRenderingContext2D, size: { width: number; height: number }, pulse: number, color: string): void {
  const radius = (Math.min(size.width, size.height) / 2) * 0.55 * (1 + 0.2 * pulse);
  const centreX = size.width / 2;
  const centreY = size.height / 2;
  cx.fillStyle = color;
  cx.globalAlpha = 0.35 + 0.65 * pulse;
  cx.beginPath();
  cx.arc(centreX, centreY, radius, 0, TAU);
  cx.fill();
  cx.globalAlpha = 0.5 * pulse;
  cx.strokeStyle = color;
  cx.lineWidth = 3 + 6 * pulse;
  cx.beginPath();
  cx.arc(centreX, centreY, radius * 1.3, 0, TAU);
  cx.stroke();
  cx.globalAlpha = 1;
}

function wholeCount(value: number, who: string, name: string, max: number = MAX_BANDS): number {
  if (!Number.isInteger(value) || value < 1 || value > max) {
    throw new Error(`${who}: ${name} must be a whole number from 1 to ${max}, got ${value}`);
  }
  return value;
}

function positive(value: number, who: string, name: string): number {
  if (!Number.isFinite(value) || value <= 0) throw new Error(`${who}: ${name} must be finite and above 0, got ${value}`);
  return value;
}

function releasedBands(data: AudioData, frame: number, fps: number, release: number, bands: number): number[] {
  const held = new Array<number>(bands).fill(0);
  const reach = Math.ceil(release * fps * RELEASE_SPAN);
  for (let ago = 0; ago <= reach && frame - ago >= 0; ago++) {
    const fade = Math.exp(-ago / (release * fps));
    const levels = data.at(frame - ago).bands;
    for (let band = 0; band < bands; band++) held[band] = Math.max(held[band], levels[band] * fade);
  }
  return held;
}
