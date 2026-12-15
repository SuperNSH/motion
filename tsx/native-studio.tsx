import { Text, View, type JSX } from "nsh";

import type { PlayerState } from "./player";
import { copyStudioTsx, createStudioStore, saveStudioSidecar, type StudioStore } from "./native-studio-store";
import type { StudioKind, StudioTool } from "./native-studio-state";
import { StudioStage, loadStudioFonts } from "./native-studio-stage";
import { ShortcutsModal, shortcutsOpen, useStudioShortcuts } from "./native-studio-shortcuts";
import { StudioTimeline } from "./native-studio-timeline";
import { StudioSidebar } from "./native-studio-inspector";
import { INK, Row, Spacer, StudioButton, TABULAR } from "./native-studio-ui";

const TOOLS: [StudioTool, string, string][] = [
  ["select", "Select", "V"],
  ["text", "Text", "T"],
  ["shape", "Shape", "R"],
  ["badge", "Badge", "B"],
  ["hand", "Hand", "H"],
  ["razor", "Razor", "C"],
];

const QUICK_ADD: [StudioKind, string][] = [
  ["text", "Text"],
  ["shape", "Shape"],
  ["badge", "Badge"],
];

const stores = new WeakMap<PlayerState, StudioStore>();
let fontsLoaded = false;

export function nativeStudioWindow(state: PlayerState): () => JSX.Element {
  return () => <NativeStudio state={state} />;
}

export function NativeStudio(props: { state: PlayerState }) {
  let store = stores.get(props.state);
  if (store === undefined) {
    store = createStudioStore(props.state);
    stores.set(props.state, store);
  }
  useStudioShortcuts(store);
  if (!fontsLoaded) {
    fontsLoaded = true;
    // why: the dev host renders the window before the entry module's body publishes the fonts directory, so it is read in a later microtask.
    queueMicrotask(loadStudioFonts);
  }
  return (
    <View style={{ flex: 1, backgroundColor: INK.bg, padding: 12, gap: 10 }}>
      {() => topBar(store)}
      {() => toolRow(store)}
      <View style={{ flexDirection: "row", flex: 1, gap: 12, minHeight: 0 }}>
        <StudioStage store={store} style={{ flex: 1 }} />
        <StudioSidebar store={store} />
      </View>
      <StudioTimeline store={store} />
      {() => (shortcutsOpen() ? <ShortcutsModal onClose={() => shortcutsOpen.set(false)} /> : null)}
    </View>
  );
}

function topBar(store: StudioStore): JSX.Element {
  const player = store.player;
  const s = store.state();
  return (
    <Row style={{ height: 44 }}>
      <View style={{ width: 10, height: 10, borderRadius: 5, backgroundColor: INK.blue }} />
      <Text style={{ color: INK.text, fontSize: 13, fontWeight: 700, letterSpacing: 0.6 }}>NSH Studio</Text>
      <Spacer width={4} />
      {player.entries().map((entry) => (
        <StudioButton
          label={`Show composition ${entry.id}`}
          selected={() => player.current()?.id === entry.id}
          onPress={() => store.dispatch({ type: "SWITCH_COMP", id: entry.id })}
        >
          {entry.id}
        </StudioButton>
      ))}
      <View style={{ flex: 1 }} />
      <StudioButton label="Undo the last edit" disabled={() => s.undoStack.length === 0} onPress={() => store.dispatch({ type: "UNDO" })} width={64}>
        Undo
      </StudioButton>
      <StudioButton label="Redo the undone edit" disabled={() => s.redoStack.length === 0} onPress={() => store.dispatch({ type: "REDO" })} width={64}>
        Redo
      </StudioButton>
      <Spacer />
      <StudioButton label="Fit zoom" selected={() => s.zoom === "fit"} onPress={() => store.dispatch({ type: "SET_ZOOM", zoom: "fit" })}>
        Fit
      </StudioButton>
      <StudioButton label="50% zoom" selected={() => s.zoom === 0.5} onPress={() => store.dispatch({ type: "SET_ZOOM", zoom: 0.5 })}>
        50%
      </StudioButton>
      <StudioButton label="100% zoom" selected={() => s.zoom === 1} onPress={() => store.dispatch({ type: "SET_ZOOM", zoom: 1 })}>
        100%
      </StudioButton>
      <Spacer />
      <StudioButton label="Grid" selected={() => s.grid} onPress={() => store.dispatch({ type: "TOGGLE_GRID" })}>
        Grid
      </StudioButton>
      <StudioButton label="Safe areas" selected={() => s.safeAreas} onPress={() => store.dispatch({ type: "TOGGLE_SAFE" })}>
        Safe
      </StudioButton>
      <Spacer />
      <StudioButton label="Save the sidecar" tone="accent" onPress={() => void saveStudioSidecar(store)} width={56}>
        Save
      </StudioButton>
      <StudioButton label="Copy the overlay as TSX" onPress={() => void copyStudioTsx(store)}>
        Copy TSX
      </StudioButton>
      <StudioButton label="Shortcuts" selected={() => shortcutsOpen()} onPress={() => shortcutsOpen.set(!shortcutsOpen())} width={28}>
        ?
      </StudioButton>
    </Row>
  );
}

function toolRow(store: StudioStore): JSX.Element {
  const s = store.state();
  const status = saveStatusText(store);
  return (
    <Row style={{ height: 32 }} gap={6}>
      {TOOLS.map(([tool, name, key]) => (
        <StudioButton label={`${name} tool`} selected={() => s.tool === tool} onPress={() => store.dispatch({ type: "SELECT_TOOL", tool })}>
          {`${key} ${name}`}
        </StudioButton>
      ))}
      <Spacer />
      {QUICK_ADD.map(([kind, name]) => (
        <StudioButton label={`Add a ${kind} layer`} onPress={() => store.dispatch({ type: "ADD_LAYER", kind })}>
          {`+ ${name}`}
        </StudioButton>
      ))}
      <View style={{ flex: 1, alignItems: "flex-end" }}>
        <Text testID="save-status" style={{ color: status.color, fontSize: 11, ...TABULAR, numberOfLines: 1 }}>
          {status.text}
        </Text>
      </View>
    </Row>
  );
}

export function saveStatusText(store: StudioStore): { text: string; color: string } {
  if (store.saveStatus() === "saving") return { text: "Saving…", color: INK.muted };
  if (store.saveStatus() === "error") return { text: `Not saved: ${store.saveError() ?? "unknown error"}`, color: INK.rose };
  if (store.loadStatus() === "error") return { text: `Not loaded: ${store.loadError() ?? "unknown error"}`, color: INK.rose };
  if (store.dirty()) return { text: "Unsaved changes", color: INK.amber };
  if (store.saveStatus() === "saved") return { text: `Saved ${fileName(store.sidecarPath() ?? "")}`, color: INK.emerald };
  if (store.loadStatus() === "loaded") return { text: `Loaded ${fileName(store.sidecarPath() ?? "")}`, color: INK.muted };
  return { text: "No sidecar yet", color: INK.faint };
}

function fileName(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? path : path.slice(slash + 1);
}
