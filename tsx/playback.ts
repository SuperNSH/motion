// Playhead arithmetic for the preview window and <Player>. Pure: no imports, no clock and no
// state, so tests/fixtures/playback-check.tsx can check every function.

/** The rates a playhead runs at, relative to real time. */
export const PLAYBACK_RATES = [0.25, 0.5, 1, 2];

/** Frames from `first` to `last`, both ends included. */
export type FrameRange = { first: number; last: number };

/** Where a playhead is after a tick: its frame, and whether playback goes on. */
export type PlaybackStep = { frame: number; playing: boolean };

/** The frame `elapsedMs` after playback started at `startFrame`: start + floor(elapsed * fps * rate). */
// Mirrored in crates/supermotion/src/exact.html (its copy of these functions): change both together.
export function frameAt(startFrame: number, elapsedMs: number, fps: number, rate: number): number {
  return startFrame + Math.floor((elapsedMs * fps * rate) / 1000);
}

function mod(value: number, length: number): number {
  return ((value % length) + length) % length;
}

/**
 * The playhead `elapsedMs` after playback started at `startFrame`, inside `range`: it wraps to the
 * range's first frame when `loop` is on, and holds at the last frame, stopped, otherwise.
 */
// Mirrored in crates/supermotion/src/exact.html: change both together.
export function playbackFrame(
  startFrame: number,
  elapsedMs: number,
  fps: number,
  rate: number,
  range: FrameRange,
  loop: boolean,
): PlaybackStep {
  const length = range.last - range.first + 1;
  if (!(length >= 1)) return { frame: range.first, playing: false };
  const raw = frameAt(startFrame, elapsedMs, fps, rate);
  if (loop) return { frame: range.first + mod(raw - range.first, length), playing: true };
  if (raw > range.last) return { frame: range.last, playing: false };
  return { frame: Math.max(range.first, raw), playing: true };
}

/** `frame` rounded and held to `0..duration - 1`; an empty composition is frame 0, and Infinity is its last frame. */
export function clampFrame(frame: number, duration: number): number {
  const last = Math.floor(duration) - 1;
  if (!(last >= 0) || Number.isNaN(frame)) return 0;
  return Math.min(last, Math.max(0, Math.round(frame)));
}

/** The in and out points held inside the composition; an out point before the in point is moved to it. */
export function clampMarks(
  inPoint: number | null,
  outPoint: number | null,
  duration: number,
): { inPoint: number | null; outPoint: number | null } {
  const start = inPoint === null ? null : clampFrame(inPoint, duration);
  let end = outPoint === null ? null : clampFrame(outPoint, duration);
  if (start !== null && end !== null && end < start) end = start;
  return { inPoint: start, outPoint: end };
}

/** The frames the playhead runs over: from the in point to the out point, or the whole composition. */
export function playRange(inPoint: number | null, outPoint: number | null, duration: number): FrameRange {
  const first = inPoint === null ? 0 : clampFrame(inPoint, duration);
  const last = outPoint === null ? clampFrame(Infinity, duration) : clampFrame(outPoint, duration);
  return { first, last: Math.max(first, last) };
}

/** Two digits, with a leading zero below ten. */
function pad(value: number): string {
  return value < 10 ? `0${value}` : `${value}`;
}

/** `mm:ss.ff` for `frame` at `fps` frames a second: `ff` counts the frames within the second. */
// Mirrored in crates/supermotion/src/exact.html: change both together.
export function timecode(frame: number, fps: number): string {
  const rate = Math.max(1, Math.round(fps));
  const count = Math.max(0, Math.floor(frame));
  const seconds = Math.floor(count / rate);
  return `${pad(Math.floor(seconds / 60))}:${pad(seconds % 60)}.${pad(count % rate)}`;
}

/** The playhead's readout: `00:02.13 | 73 / 150`. */
export function playheadLabel(frame: number, fps: number, duration: number): string {
  return `${timecode(frame, fps)} | ${frame} / ${duration}`;
}

/**
 * Where a `width` x `height` composition sits when scaled into a box, its aspect ratio kept and
 * centred: the scale, and the left and top of the scaled frame. Zero when either size is not positive.
 */
export function fitStage(
  width: number,
  height: number,
  boxWidth: number,
  boxHeight: number,
): { scale: number; left: number; top: number } {
  if (!(width > 0 && height > 0 && boxWidth > 0 && boxHeight > 0)) return { scale: 0, left: 0, top: 0 };
  const scale = Math.min(boxWidth / width, boxHeight / height);
  return { scale, left: (boxWidth - width * scale) / 2, top: (boxHeight - height * scale) / 2 };
}
