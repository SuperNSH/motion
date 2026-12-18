import { Text, View, effect, keymap, signal } from "nsh";

import { NUDGE, NUDGE_BIG } from "./native-studio-state";
import { saveStudioSidecar, type StudioStore } from "./native-studio-store";
import { splitAtPlayhead } from "./native-studio-timeline";
import { INK, Kbd, LABEL, StudioButton } from "./native-studio-ui";

export const shortcutsOpen = signal(false);

type Run = (store: StudioStore) => void;
export type ShortcutEntry = { keys: string[]; text: string };
export type ShortcutGroup = { title: string; entries: ShortcutEntry[] };

const KEY_COLUMN = 104;

function step(store: StudioStore, by: number): void {
  if (store.selection().length > 0) store.dispatch({ type: "NUDGE_SELECTED", dx: by, dy: 0 });
  else store.dispatch({ type: "SEEK", frame: store.state().frame + by });
}

function nudge(store: StudioStore, dy: number): void {
  if (store.selection().length > 0) store.dispatch({ type: "NUDGE_SELECTED", dx: 0, dy });
}

function reorder(store: StudioStore, dir: "up" | "down"): void {
  const selection = store.selection();
  if (selection.length === 1) store.dispatch({ type: "REORDER_LAYER", id: selection[0], dir });
}

const SHORTCUTS: Record<string, Run> = {
  v: (store) => store.dispatch({ type: "SELECT_TOOL", tool: "select" }),
  t: (store) => store.dispatch({ type: "SELECT_TOOL", tool: "text" }),
  r: (store) => store.dispatch({ type: "SELECT_TOOL", tool: "shape" }),
  b: (store) => store.dispatch({ type: "SELECT_TOOL", tool: "badge" }),
  h: (store) => store.dispatch({ type: "SELECT_TOOL", tool: "hand" }),
  c: (store) => store.dispatch({ type: "SELECT_TOOL", tool: "razor" }),
  space: (store) => store.dispatch({ type: "TOGGLE_PLAY" }),
  left: (store) => step(store, -NUDGE),
  right: (store) => step(store, NUDGE),
  "shift+left": (store) => step(store, -NUDGE_BIG),
  "shift+right": (store) => step(store, NUDGE_BIG),
  up: (store) => nudge(store, -NUDGE),
  down: (store) => nudge(store, NUDGE),
  "shift+up": (store) => nudge(store, -NUDGE_BIG),
  "shift+down": (store) => nudge(store, NUDGE_BIG),
  home: (store) => store.dispatch({ type: "SEEK", frame: 0 }),
  end: (store) => store.dispatch({ type: "SEEK", frame: (store.comp()?.duration ?? 1) - 1 }),
  i: (store) => store.dispatch({ type: "SET_IN" }),
  o: (store) => store.dispatch({ type: "SET_OUT" }),
  m: (store) => store.dispatch({ type: "ADD_MARKER", frame: store.state().frame }),
  l: (store) => store.dispatch({ type: "TOGGLE_LOOP" }),
  "mod+z": (store) => store.dispatch({ type: "UNDO" }),
  "mod+shift+z": (store) => store.dispatch({ type: "REDO" }),
  "mod+y": (store) => store.dispatch({ type: "REDO" }),
  "mod+shift+k": (store) => splitAtPlayhead(store),
  "mod+d": (store) => store.dispatch({ type: "DUPLICATE_SELECTED" }),
  "mod+c": (store) => store.dispatch({ type: "COPY_SELECTED" }),
  "mod+v": (store) => store.dispatch({ type: "PASTE_CLIPBOARD" }),
  backspace: (store) => store.dispatch({ type: "DELETE_SELECTED" }),
  delete: (store) => store.dispatch({ type: "DELETE_SELECTED" }),
  "mod+a": (store) => {
    store.dispatch({ type: "CLEAR_SELECTION" });
    for (const layer of store.layers()) store.dispatch({ type: "SELECT_LAYER", id: layer.id, extend: true });
  },
  escape: (store) => {
    store.dispatch({ type: "CLEAR_SELECTION" });
    store.dispatch({ type: "SELECT_TOOL", tool: "select" });
  },
  "mod+s": (store) => {
    // why: the Save buttons are off while a Save is in flight; the key must not queue a second write behind it.
    if (store.saveStatus() !== "saving") void saveStudioSidecar(store);
  },
  "shift+/": () => shortcutsOpen.set(!shortcutsOpen()),
  "[": (store) => reorder(store, "down"),
  "]": (store) => reorder(store, "up"),
  "1": (store) => store.dispatch({ type: "SET_TAB", tab: "inspector" }),
  "2": (store) => store.dispatch({ type: "SET_TAB", tab: "animate" }),
  "3": (store) => store.dispatch({ type: "SET_TAB", tab: "layers" }),
  "4": (store) => store.dispatch({ type: "SET_TAB", tab: "project" }),
  f: (store) => store.dispatch({ type: "SET_ZOOM", zoom: "fit" }),
  "mod+0": (store) => store.dispatch({ type: "SET_ZOOM", zoom: 1 }),
  "mod+1": (store) => store.dispatch({ type: "SET_ZOOM", zoom: 0.5 }),
  g: (store) => store.dispatch({ type: "TOGGLE_GRID" }),
  s: (store) => store.dispatch({ type: "TOGGLE_SAFE" }),
};

export const SHORTCUT_HELP: ShortcutGroup[] = [
  {
    title: "Tools",
    entries: [
      { keys: ["v"], text: "Select" },
      { keys: ["t"], text: "Text" },
      { keys: ["r"], text: "Shape" },
      { keys: ["b"], text: "Badge" },
      { keys: ["h"], text: "Hand" },
      { keys: ["c"], text: "Razor" },
    ],
  },
  {
    title: "Playback",
    entries: [
      { keys: ["space"], text: "Play or pause" },
      { keys: ["left", "right"], text: "Step a frame, or nudge the selection" },
      { keys: ["shift+left", "shift+right"], text: `Step ${NUDGE_BIG} frames, or nudge ${NUDGE_BIG} px` },
      { keys: ["home", "end"], text: "Start or end" },
      { keys: ["i", "o"], text: "In or out point" },
      { keys: ["m"], text: "Marker at the playhead (toggles)" },
      { keys: [], text: "⌥-click a marker: delete it" },
      { keys: ["l"], text: "Loop playback" },
    ],
  },
  {
    title: "Editing",
    entries: [
      { keys: ["mod+z"], text: "Undo" },
      { keys: ["mod+shift+z", "mod+y"], text: "Redo" },
      { keys: ["mod+shift+k"], text: "Split at playhead" },
      { keys: ["mod+d"], text: "Duplicate" },
      { keys: ["mod+c"], text: "Copy" },
      { keys: ["mod+v"], text: "Paste" },
      { keys: ["backspace", "delete"], text: "Delete" },
      { keys: ["mod+a"], text: "Select every layer" },
      { keys: ["up", "down"], text: `Nudge ${NUDGE} px` },
      { keys: ["shift+up", "shift+down"], text: `Nudge ${NUDGE_BIG} px` },
      { keys: ["["], text: "Send backward" },
      { keys: ["]"], text: "Bring forward" },
      { keys: ["mod+s"], text: "Save the sidecar" },
      { keys: ["escape"], text: "Deselect, Select tool" },
    ],
  },
  {
    title: "View",
    entries: [
      { keys: ["f"], text: "Fit the stage" },
      { keys: ["mod+0"], text: "Zoom to 100%" },
      { keys: ["mod+1"], text: "Zoom to 50%" },
      { keys: ["1", "2", "3", "4"], text: "Style to Project" },
      { keys: ["g"], text: "Grid" },
      { keys: ["s"], text: "Safe areas" },
      { keys: ["shift+/"], text: "This window" },
    ],
  },
];

export function boundShortcuts(): string[] {
  return Object.keys(SHORTCUTS);
}

function runShortcut(store: StudioStore, keystroke: string): void {
  if (shortcutsOpen() && keystroke !== "shift+/") return;
  store.endGesture();
  SHORTCUTS[keystroke]?.(store);
}

export function useStudioShortcuts(store: StudioStore): void {
  for (const keystroke of boundShortcuts()) {
    if (keystroke !== "escape") keymap.bind(keystroke, () => runShortcut(store, keystroke), { when: "notEditing" });
  }
  effect(() => (shortcutsOpen() ? undefined : keymap.bind("escape", () => runShortcut(store, "escape"), { when: "notEditing" })));
}

function ShortcutList(props: { group: ShortcutGroup }) {
  return (
    <View style={{ gap: 6 }}>
      <Text style={LABEL}>{props.group.title}</Text>
      {props.group.entries.map((entry) => (
        <View style={{ flexDirection: "row", alignItems: "center", gap: 10, minHeight: 20 }}>
          <View style={{ flexDirection: "row", gap: 4, width: KEY_COLUMN, flexShrink: 0 }}>
            {entry.keys.map((keystroke) => (
              <Kbd>{keymap.label(keystroke)}</Kbd>
            ))}
          </View>
          <Text style={{ flex: 1, color: INK.muted, fontSize: 12 }}>{entry.text}</Text>
        </View>
      ))}
    </View>
  );
}

export function ShortcutsModal(props: { onClose: () => void }) {
  keymap.bind("escape", () => props.onClose(), { when: "notEditing" });
  return (
    <View
      testID="shortcuts-backdrop"
      accessibilityLabel="Shortcuts backdrop"
      role="button"
      onPress={props.onClose}
      style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0, backgroundColor: "#090b10b3", alignItems: "center", justifyContent: "center" }}
    >
      <View testID="shortcuts-modal" onPress={() => {}} style={{ width: 560, padding: 20, gap: 14, borderRadius: 12, borderWidth: 1, borderColor: INK.border, backgroundColor: INK.panel }}>
        <Text style={{ color: INK.text, fontSize: 15, fontWeight: 700 }}>Keyboard shortcuts</Text>
        <View style={{ flexDirection: "row", gap: 24 }}>
          <View style={{ flex: 1, gap: 14 }}>
            <ShortcutList group={SHORTCUT_HELP[0]} />
            <ShortcutList group={SHORTCUT_HELP[1]} />
          </View>
          <View style={{ flex: 1, gap: 14 }}>
            <ShortcutList group={SHORTCUT_HELP[2]} />
            <ShortcutList group={SHORTCUT_HELP[3]} />
          </View>
        </View>
        <View style={{ flexDirection: "row", justifyContent: "flex-end" }}>
          <StudioButton label="Close shortcuts" onPress={props.onClose}>
            Close
          </StudioButton>
        </View>
      </View>
    </View>
  );
}
