import { Text, View, type JSX } from "nsh";
import { Button } from "nsh/base";

import type { PlayerState } from "./player";
import { copyStudioTsx, createStudioStore, saveBlocked, saveStudioSidecar, type StudioStore } from "./native-studio-store";
import { ARROW_HEAD, type StudioAction, type StudioComp, type StudioLayer, type StudioLayerPatch, type StudioTool, type StudioTransition } from "./native-studio-state";
import { StudioStage, loadStudioFonts } from "./native-studio-stage";
import { ShortcutsModal, shortcutsOpen, useStudioShortcuts } from "./native-studio-shortcuts";
import { StudioTimeline } from "./native-studio-timeline";
import { StudioSidebar } from "./native-studio-inspector";
import { INK, LABEL, Row, Spacer, STUDIO_FONT_SIZE, StudioButton, TABULAR } from "./native-studio-ui";

const TOOLS: [StudioTool, string, string][] = [
  ["select", "Select", "V"],
  ["text", "Text", "T"],
  ["shape", "Shape", "R"],
  ["badge", "Badge", "B"],
  ["hand", "Hand", "H"],
  ["razor", "Razor", "C"],
];

const TITLE_IN: StudioTransition = { kind: "fade", duration: 10, easing: "easeOut" };
const TITLE_OUT: StudioTransition = { kind: "fade", duration: 8, easing: "easeIn" };
const SUBTITLE_IN: StudioTransition = { kind: "fade", duration: 10, easing: "easeOut" };
const THIRD_IN: StudioTransition = { kind: "slideRight", duration: 10, easing: "easeOut" };
const PILL_IN: StudioTransition = { kind: "scalePop", duration: 12, easing: "spring" };

type AddPreset = { label: string; title: string; add: (store: StudioStore, comp: StudioComp) => void };
type CompSize = { width: number; height: number };

const ADD_PRESETS: AddPreset[] = [
  { label: "Add a text layer", title: "Title", add: addTitle },
  { label: "Add a Subtitle", title: "Subtitle", add: addSubtitle },
  { label: "Add a Lower third", title: "Lower third", add: addLowerThird },
  { label: "Add a badge layer", title: "Pill", add: addPill },
  { label: "Add a shape layer", title: "Shape", add: (store) => addLayer(store, { type: "ADD_LAYER", kind: "shape" }) },
  { label: "Add an Arrow", title: "Arrow", add: addArrow },
];

const stores = new WeakMap<PlayerState, StudioStore>();
let fontsLoaded = false;

export function nativeStudioWindow(state: PlayerState): () => JSX.Element {
  return () => <NativeStudio state={state} />;
}

export function NativeStudio(props: { state: PlayerState; store?: StudioStore }) {
  let store = props.store ?? stores.get(props.state);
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
        ↶ Undo
      </StudioButton>
      <StudioButton label="Redo the undone edit" disabled={() => s.redoStack.length === 0} onPress={() => store.dispatch({ type: "REDO" })} width={64}>
        ↷ Redo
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
      <StudioButton testID="top-save" label="Save the sidecar" tone="accent" disabled={() => saveBlocked(store.loadStatus(), store.saveStatus())} onPress={() => void saveStudioSidecar(store)} width={56}>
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
      <View testID="add-strip" style={{ flexDirection: "row", alignItems: "center", gap: 6, marginLeft: 4, flexShrink: 0 }}>
        <Text style={LABEL}>Add</Text>
        <View style={{ flexDirection: "row", height: 28, borderWidth: 1, borderColor: INK.border, borderRadius: 6, backgroundColor: INK.card }}>
          {ADD_PRESETS.map((preset, index) => (
            <Button
              accessibilityLabel={preset.label}
              onPress={() => runPreset(store, preset.add)}
              style={{ paddingHorizontal: 6, height: 26, justifyContent: "center", borderLeftWidth: index === 0 ? 0 : 1, borderLeftColor: INK.border }}
            >
              <Text style={{ color: INK.muted, fontSize: STUDIO_FONT_SIZE, fontWeight: 600 }}>{preset.title}</Text>
            </Button>
          ))}
        </View>
      </View>
      <View style={{ flex: 1, alignItems: "flex-end" }}>
        <Text testID="save-status" style={{ color: status.color, fontSize: 11, ...TABULAR, numberOfLines: 1 }}>
          {status.text}
        </Text>
      </View>
    </Row>
  );
}

function runPreset(store: StudioStore, add: (store: StudioStore, comp: StudioComp) => void): void {
  const comp = store.comp();
  if (comp === null) return;
  store.endGesture();
  store.dispatch({ type: "BEGIN_GESTURE" });
  add(store, comp);
  store.dispatch({ type: "END_GESTURE" });
}

function addLayer(store: StudioStore, action: Extract<StudioAction, { type: "ADD_LAYER" }>): StudioLayer | undefined {
  const id = `layer-${store.state().nextId}`;
  store.dispatch(action);
  return store.layers().find((layer) => layer.id === id);
}

function place(comp: CompSize, x: number, y: number, width: number, height: number): Required<Pick<StudioLayerPatch, "x" | "y" | "width" | "height">> {
  return { x: Math.min(Math.max(0, x), comp.width - width), y: Math.min(Math.max(0, y), comp.height - height), width, height };
}

function fits(layer: StudioLayer, transition: StudioTransition): StudioTransition | null {
  return layer.duration >= transition.duration ? transition : null;
}

function addTitle(store: StudioStore, comp: StudioComp): void {
  const fontSize = Math.max(12, Math.round(comp.height * 0.088));
  const layer = addLayer(store, { type: "ADD_LAYER", kind: "text" });
  if (layer === undefined) return;
  store.dispatch({
    type: "UPDATE_LAYER",
    id: layer.id,
    patch: {
      text: { text: "Title", fontSize, fontWeight: 800, color: "#ffffff", align: "center" },
      ...place(comp, Math.round(comp.width * 0.1), Math.round(comp.height * 0.4), Math.round(comp.width * 0.8), Math.round(fontSize * 1.25)),
      transitionIn: fits(layer, TITLE_IN),
      transitionOut: fits(layer, TITLE_OUT),
    },
  });
}

function addSubtitle(store: StudioStore, comp: StudioComp): void {
  const fontSize = Math.max(10, Math.round(comp.height * 0.04));
  const layer = addLayer(store, { type: "ADD_LAYER", kind: "text" });
  if (layer === undefined) return;
  store.dispatch({
    type: "UPDATE_LAYER",
    id: layer.id,
    patch: {
      text: { text: "Subtitle", fontSize, fontWeight: 500, color: "#cbd5e1", align: "center" },
      ...place(comp, Math.round(comp.width * 0.1), Math.round(comp.height * 0.52), Math.round(comp.width * 0.8), Math.round(fontSize * 1.4)),
      transitionIn: fits(layer, SUBTITLE_IN),
    },
  });
}

function addLowerThird(store: StudioStore, comp: StudioComp): void {
  const barHeight = Math.max(24, Math.round(comp.height * 0.065));
  const barWidth = Math.round(comp.width * 0.34);
  const barX = Math.round(comp.width * 0.05);
  const barY = Math.round(comp.height * 0.8);
  const inset = Math.round(barHeight * 0.3);
  const fontSize = Math.round(barHeight * 0.45);
  const lineHeight = Math.round(fontSize * 1.2);
  const bar = addLayer(store, { type: "ADD_LAYER", kind: "shape", shape: "rect" });
  if (bar === undefined) return;
  store.dispatch({
    type: "UPDATE_LAYER",
    id: bar.id,
    patch: { box: { fill: "#4f8cff", stroke: null, radius: 6 }, ...place(comp, barX, barY, barWidth, barHeight), transitionIn: fits(bar, THIRD_IN) },
  });
  const text = addLayer(store, { type: "ADD_LAYER", kind: "text" });
  if (text === undefined) return;
  store.dispatch({
    type: "UPDATE_LAYER",
    id: text.id,
    patch: {
      text: { text: "Your name", fontSize, fontWeight: 700, color: "#0b0d11", align: "left" },
      ...place(comp, barX + inset, barY + Math.round((barHeight - lineHeight) / 2), barWidth - 2 * inset, lineHeight),
      transitionIn: fits(text, THIRD_IN),
    },
  });
  store.dispatch({ type: "SELECT_LAYER", id: bar.id, extend: true });
}

export function pillMetrics(comp: CompSize): { x: number; y: number; width: number; height: number; fontSize: number; padding: number; radius: number } {
  const fontSize = Math.max(10, Math.round(comp.height * 0.028));
  const padding = Math.max(4, Math.round(comp.height * 0.013));
  // why: Inter's N, E and W advance 0.80, 0.60 and 1.00 em, so NEW needs 2.4 em of label; the extra tenth keeps the W off the edge.
  const width = Math.round(fontSize * 2.5 + 2 * padding);
  const height = Math.round(fontSize * 1.5 + 2 * padding);
  return { ...place(comp, Math.round(comp.width / 2 - width / 2), Math.round(comp.height * 0.2 - height / 2), width, height), fontSize, padding, radius: height / 2 };
}

export function arrowMetrics(comp: CompSize): { x: number; y: number; width: number; height: number; strokeWidth: number } {
  const width = Math.round(comp.width * 0.15);
  const strokeWidth = Math.max(3, Math.round(comp.height / 135));
  const height = ARROW_HEAD + strokeWidth;
  return { ...place(comp, Math.round(comp.width / 2 - width / 2), Math.round(comp.height / 2 - height / 2), width, height), strokeWidth };
}

function addPill(store: StudioStore, comp: StudioComp): void {
  const layer = addLayer(store, { type: "ADD_LAYER", kind: "badge" });
  if (layer === undefined) return;
  const pill = pillMetrics(comp);
  store.dispatch({
    type: "UPDATE_LAYER",
    id: layer.id,
    patch: {
      x: pill.x,
      y: pill.y,
      width: pill.width,
      height: pill.height,
      text: { text: "NEW", fontWeight: 800, color: "#06281c", fontSize: pill.fontSize },
      box: { fill: "#34d399", stroke: null, radius: pill.radius },
      padding: pill.padding,
      transitionIn: fits(layer, PILL_IN),
    },
  });
}

function addArrow(store: StudioStore, comp: StudioComp): void {
  const layer = addLayer(store, { type: "ADD_LAYER", kind: "shape", shape: "arrow" });
  if (layer === undefined) return;
  const arrow = arrowMetrics(comp);
  store.dispatch({
    type: "UPDATE_LAYER",
    id: layer.id,
    patch: {
      x: arrow.x,
      y: arrow.y,
      width: arrow.width,
      height: arrow.height,
      box: { fill: null, stroke: "#a78bfa", strokeWidth: arrow.strokeWidth },
    },
  });
}

export function saveStatusText(store: StudioStore): { text: string; color: string } {
  if (store.saveStatus() === "saving") return { text: "Saving…", color: INK.muted };
  if (store.saveStatus() === "error") return { text: `Not saved: ${store.saveError() ?? "unknown error"}`, color: INK.rose };
  if (store.loadStatus() === "error") return { text: `Not loaded: ${store.loadError() ?? "unknown error"}. The file was left unchanged; Save and Export are off until it loads.`, color: INK.rose };
  if (store.loadStatus() === "idle") return { text: `Loading ${fileName(store.sidecarPath() ?? "")}…`, color: INK.muted };
  if (store.saveStatus() === "saved" && store.dirty() && store.editedWhileSaving()) return { text: `Saved ${fileName(store.sidecarPath() ?? "")}, except the changes made while it was saving`, color: INK.amber };
  if (store.dirty()) return { text: "Unsaved changes", color: INK.amber };
  if (store.saveStatus() === "saved") return { text: `Saved ${fileName(store.sidecarPath() ?? "")}`, color: INK.emerald };
  if (store.loadStatus() === "loaded") return { text: `Loaded ${fileName(store.sidecarPath() ?? "")}`, color: INK.muted };
  return { text: "No sidecar yet", color: INK.faint };
}

function fileName(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? path : path.slice(slash + 1);
}
