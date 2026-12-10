// The preview window's setup. The preview app imports this module before the user's entry, so the flag is
// set before the first <Composition> mounts. A render never imports it.
import { keymap } from "nsh";

import { enablePreview, previewCompositions, setPreviewView } from "./host";
import { createPlayer, previewWindow } from "./player";

enablePreview();

/** The window's playhead. Top-level, so a hot reload of the composition keeps the frame and the marks. */
export const previewState = createPlayer({ entries: () => previewCompositions() });
setPreviewView(previewWindow(previewState));

// A composition's Date reads the playhead's time, as it does in a render, where the renderer's clock starts at
// 1700000000 seconds and advances one frame at a time. Timers and performance.now() keep the wall clock: the
// player plays on performance.now(). Math.random is not replaced (see docs/api.md).
const RENDER_START_MS = 1_700_000_000_000;
const frameTimeMs = (): number => {
  // The renderer's frame time is rounded to nanoseconds and Date.now() takes whole milliseconds of it.
  const nanoseconds = Math.round((previewState.frame() / previewState.fps()) * 1e9);
  return RENDER_START_MS + Math.floor(nanoseconds / 1e6);
};
const WallDate = Date;
// A function, not a subclass: Date() without new is still the string it is, and dates made before the override keep
// their instanceof Date.
function FrameDate(...args: unknown[]): unknown {
  if (!new.target) return new WallDate(frameTimeMs()).toString();
  return Reflect.construct(WallDate, args.length > 0 ? args : [frameTimeMs()], new.target);
}
FrameDate.prototype = WallDate.prototype;
FrameDate.now = (): number => frameTimeMs();
FrameDate.parse = WallDate.parse;
FrameDate.UTC = WallDate.UTC;
globalThis.Date = FrameDate as unknown as DateConstructor;

keymap.bind("space", () => previewState.toggle());
keymap.bind("left", () => previewState.step(-1));
keymap.bind("right", () => previewState.step(1));
keymap.bind("shift+left", () => previewState.step(-10));
keymap.bind("shift+right", () => previewState.step(10));
keymap.bind("home", () => previewState.seek(0));
keymap.bind("end", () => previewState.toEnd());
keymap.bind("i", () => previewState.markIn());
keymap.bind("o", () => previewState.markOut());
keymap.bind("l", () => previewState.toggleLoop());
