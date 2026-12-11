export type EasingFunction = (progress: number) => number;

function requireFinite(name: string, value: number): number {
  if (!Number.isFinite(value)) throw new Error(`Ease.${name}: argument must be a finite number, got ${value}`);
  return value;
}

function bounceOut(t: number): number {
  if (t < 1 / 2.75) return 7.5625 * t * t;
  if (t < 2 / 2.75) {
    const u = t - 1.5 / 2.75;
    return 7.5625 * u * u + 0.75;
  }
  if (t < 2.5 / 2.75) {
    const u = t - 2.25 / 2.75;
    return 7.5625 * u * u + 0.9375;
  }
  const u = t - 2.625 / 2.75;
  return 7.5625 * u * u + 0.984375;
}

export const Ease = {
  quart: ((t: number) => t * t * t * t) as EasingFunction,
  quint: ((t: number) => t * t * t * t * t) as EasingFunction,
  expo: ((t: number) => (t === 0 ? 0 : Math.pow(2, 10 * (t - 1)))) as EasingFunction,
  bounce: bounceOut as EasingFunction,
  back(s: number = 1.70158): EasingFunction {
    requireFinite("back", s);
    return (t) => t * t * ((s + 1) * t - s);
  },
  elastic(bounciness: number = 1): EasingFunction {
    if (requireFinite("elastic", bounciness) < 0) {
      throw new Error(`Ease.elastic: bounciness must not be negative, got ${bounciness}`);
    }
    const phase = bounciness * Math.PI;
    return (t) => 1 - Math.pow(Math.cos((t * Math.PI) / 2), 3) * Math.cos(t * phase);
  },
  steps(n: number): EasingFunction {
    if (!Number.isInteger(n) || n < 1) throw new Error(`Ease.steps: n must be a positive integer, got ${n}`);
    return (t) => Math.min(n, Math.max(0, Math.floor(t * n))) / n;
  },
};
