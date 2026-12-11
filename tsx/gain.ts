import { untracked } from "nsh";

const ENVELOPE_POINTS = 64;
const ENVELOPE_TOLERANCE = 0.002;

export type Gain = { volume: number; envelope: [number, number][] | null };

export function gainOf(
  component: string,
  volume: number | ((frame: number) => number),
  from: number,
  to: number,
  fps: number,
): Gain {
  if (typeof volume === "number") return { volume, envelope: null };
  const samples = sampleGain(component, volume, from, to);
  if (samples.length === 0) return { volume: 1, envelope: null };
  if (samples.every((value) => value === samples[0])) return { volume: samples[0], envelope: null };
  const points = envelopePoints(samples).map(([index, value]): [number, number] => [index / fps, value]);
  return { volume: 1, envelope: points };
}

function sampleGain(component: string, volume: (frame: number) => number, from: number, to: number): number[] {
  const samples: number[] = [];
  for (let frame = from; frame < to; frame++) {
    const value = untracked(() => volume(frame));
    if (!Number.isFinite(value) || value < 0 || value > 1) {
      throw new Error(`${component}: volume returned ${value} at frame ${frame}: it must be a number from 0 to 1`);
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
