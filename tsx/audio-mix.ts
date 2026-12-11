import { checkRange } from "./host";

export type VolumeCurve = (frame: number) => number;

export type DuckSpan = {
  from: number;
  to: number;
};

export type DuckOptions = {
  under: DuckSpan[];
  to: number;
  fade?: number;
};

export type CrossfadeOptions = {
  at: number;
  duration: number;
};

export type Crossfade = {
  fadeOut: VolumeCurve;
  fadeIn: VolumeCurve;
};

export function duck(options: DuckOptions): VolumeCurve {
  const level = checkRange("duck", "to", options.to, 0, 1);
  const fade = checkRange("duck", "fade", options.fade ?? 8, 0, Number.MAX_SAFE_INTEGER);
  const spans = options.under.map((span, index) => {
    if (!Number.isFinite(span.from) || !Number.isFinite(span.to) || span.to <= span.from) {
      throw new Error(`duck: under[${index}] needs from below to, got from ${span.from} and to ${span.to}`);
    }
    return span;
  });
  return (frame) => {
    let gain = 1;
    for (const span of spans) gain = Math.min(gain, spanLevel(frame, span, level, fade));
    return gain;
  };
}

export function crossfade(options: CrossfadeOptions): Crossfade {
  const at = checkRange("crossfade", "at", options.at, 0, Number.MAX_SAFE_INTEGER);
  const duration = positive("crossfade", "duration", options.duration);
  const progress = (frame: number): number => Math.min(1, Math.max(0, (frame - at) / duration));
  return {
  fadeOut: (frame) => Math.cos((progress(frame) * Math.PI) / 2),
  fadeIn: (frame) => Math.sin((progress(frame) * Math.PI) / 2),
  };
}

function positive(name: string, prop: string, value: number): number {
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`${name}: ${prop} must be a finite number above 0, got ${value}`);
  }
  return value;
}

function spanLevel(frame: number, span: DuckSpan, level: number, fade: number): number {
  if (frame >= span.from && frame < span.to) return level;
  if (fade > 0 && frame >= span.from - fade && frame < span.from) {
    return 1 - (1 - level) * smooth((frame - (span.from - fade)) / fade);
  }
  if (fade > 0 && frame >= span.to && frame < span.to + fade) {
    return level + (1 - level) * smooth((frame - span.to) / fade);
  }
  return 1;
}

function smooth(progress: number): number {
  const t = Math.min(1, Math.max(0, progress));
  return 0.5 - 0.5 * Math.cos(Math.PI * t);
}
