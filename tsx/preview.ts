import { keymap } from "nsh";

import { enablePreview, previewCompositions, setPreviewView } from "./host";
import { createPlayer } from "./player";
import { nativeStudioWindow } from "./native-studio";

enablePreview();

export const previewState = createPlayer({ entries: () => previewCompositions() });
setPreviewView(nativeStudioWindow(previewState));

const RENDER_START_MS = 1_700_000_000_000;
const frameTimeMs = (): number => {
  // why: the renderer's clock starts at 1700000000s and rounds to nanoseconds, so Date-based scenes only match their render if Date follows the playhead.
  const nanoseconds = Math.round((previewState.frame() / previewState.fps()) * 1e9);
  return RENDER_START_MS + Math.floor(nanoseconds / 1e6);
};
const WallDate = Date;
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
