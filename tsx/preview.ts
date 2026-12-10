// The preview window's setup. The preview app imports this module before the user's entry, so the flag is
// set before the first <Composition> mounts. A render never imports it.
import { keymap } from "nsh";

import { enablePreview, previewCompositions, setPreviewView } from "./host";
import { createPlayer, previewWindow } from "./player";

enablePreview();

/** The window's playhead. Top-level, so a hot reload of the composition keeps the frame and the marks. */
export const previewState = createPlayer({ entries: () => previewCompositions() });
setPreviewView(previewWindow(previewState));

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
