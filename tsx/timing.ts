import { ConfigContext, DEFAULT_CONFIG } from "./host";

export function seconds(value: number, fps?: number): number {
  return framesOf("seconds", value, 1, fps);
}

export function ms(value: number, fps?: number): number {
  return framesOf("ms", value, 1000, fps);
}

function framesOf(helper: string, value: number, unitsPerSecond: number, fps: number | undefined): number {
  if (!Number.isFinite(value) || value < 0) {
    throw new Error(`${helper}: expected a finite amount from 0, got ${value}`);
  }
  const rate = fps ?? compositionFps(helper, value);
  if (!Number.isFinite(rate) || rate <= 0) {
    throw new Error(`${helper}(${value}, ${rate}): the frame rate must be a positive number`);
  }
  return Math.round((value * rate) / unitsPerSecond);
}

function compositionFps(helper: string, value: number): number {
  const config = ConfigContext();
  if (config === DEFAULT_CONFIG) {
    throw new Error(
      `${helper}(${value}) runs outside a composition, so it needs a frame rate: ${helper}(${value}, fps)`,
    );
  }
  return config.fps;
}
