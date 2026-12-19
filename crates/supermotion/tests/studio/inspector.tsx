import { mount, signal, Text, View, type JSX } from "nsh";
import { Button } from "nsh/base";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { copyStudioTsx, createStudioStore, saveStudioSidecar, type StudioStore } from "../../../../tsx/native-studio-store";
import { previewState } from "../../../../tsx/preview.ts";
import { CompositionStage } from "../../../../tsx/player.tsx";
import { evalLayerAtFrame } from "../../../../tsx/native-studio-state";
import { StudioSidebar } from "../../../../tsx/native-studio-inspector";
import superset from "../fixtures/studio/superset-sidecar.json";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#f8fafc", fontSize: 40 }}>{`scene one ${frame()}`}</Text>
      <Sequence from={20} durationInFrames={20} name="scene-two">
        <AbsoluteFill style={{ backgroundColor: "#1e1b4b", alignItems: "center", justifyContent: "center" }}>
          <Text style={{ color: "#f8fafc", fontSize: 40 }}>scene two</Text>
        </AbsoluteFill>
      </Sequence>
    </AbsoluteFill>
  );
}

function layerLine(store: StudioStore, id: string): string {
  const layer = store.layers().find((item) => item.id === id);
  if (layer === undefined) return "";
  const keys = (prop: "x" | "y" | "scale" | "rotation" | "opacity"): string => `${prop}=${layer.keyframes[prop]?.length ?? 0}`;
  const transition = (t: typeof layer.transitionIn): string => (t === null ? "null" : `${t.kind} ${t.duration} ${t.easing}`);
  const comp = store.comp();
  const placed = comp === null ? null : evalLayerAtFrame(layer, store.state().frame, comp);
  return [
    `${layer.from},${layer.duration},${layer.x},${layer.y},${layer.width},${layer.height},${layer.rotation},${layer.scale},${layer.opacity}`,
    `v:${layer.visible ? 1 : 0}`,
    `l:${layer.locked ? 1 : 0}`,
    `shadow:${layer.shadow === null ? 0 : 1}`,
    `kf:${keys("x")},${keys("y")},${keys("scale")},${keys("rotation")},${keys("opacity")}`,
    `in:${transition(layer.transitionIn)}`,
    `out:${transition(layer.transitionOut)}`,
    `eval:${placed === null ? "-" : [placed.left, placed.top, placed.scale, placed.rotation, placed.opacity].join(",")}`,
  ].join(" | ");
}

function styleLine(store: StudioStore, id: string): string {
  const layer = store.layers().find((item) => item.id === id);
  if (layer === undefined) return "";
  const t = layer.text;
  const b = layer.box;
  return [
    `name:${layer.name}`,
    `text:${t?.text ?? "-"}`,
    `font:${t?.fontFamily ?? "-"}`,
    `size:${t?.fontSize ?? "-"}`,
    `weight:${t?.fontWeight ?? "-"}`,
    `track:${t?.letterSpacing ?? "-"}`,
    `lead:${t?.lineHeight ?? "-"}`,
    `align:${t?.align ?? "-"}`,
    `color:${t?.color ?? "-"}`,
    `shape:${layer.shape ?? "-"}`,
    `fill:${b?.fill ?? "null"}`,
    `stroke:${b?.stroke ?? "null"}`,
    `strokeW:${b?.strokeWidth ?? "-"}`,
    `radius:${b == null ? "-" : b.radius === null ? "null" : b.radius}`,
    `pad:${layer.padding ?? "-"}`,
    `blend:${layer.blend}`,
    `blur:${layer.blur}`,
    `backdrop:${layer.backdropBlur}`,
    `src:${layer.src ?? "-"}`,
    `fit:${layer.fit}`,
    `style:${t?.fontStyle ?? "-"}`,
    `transform:${t?.textTransform ?? "-"}`,
    `decoration:${t?.textDecoration ?? "-"}`,
    `maxW:${t?.maxWidth ?? "-"}`,
  ].join("|");
}

function Controls(props: { store: StudioStore; fixtures?: boolean }) {
  const store = props.store;
  const button = (label: string, run: () => void): JSX.Element => (
    <Button accessibilityLabel={label} onPress={run} style={{ height: 28, paddingHorizontal: 10 }}>
      <Text style={{ fontSize: 12 }}>{label}</Text>
    </Button>
  );
  if (props.fixtures === true) {
    return (
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignContent: "flex-start" }}>
        {button("Seek 15", () => store.dispatch({ type: "SEEK", frame: 15 }))}
        {button("Keyframe x 0 to 300", () => store.dispatch({ type: "UPDATE_LAYER", id: "layer-1", patch: { keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 30, value: 300, easing: "linear" }] } } }))}
        {button("Keyframe x 32 to 100", () => store.dispatch({ type: "UPDATE_LAYER", id: "layer-1", patch: { keyframes: { x: [{ frame: 0, value: 32, easing: "linear" }, { frame: 30, value: 100, easing: "linear" }] } } }))}
        {button("Noisy keyframe", () => store.dispatch({ type: "SET_KEYFRAME", id: "layer-1", prop: "x", frame: 30, value: 51.41000000000001 }))}
        {button("Long mp4 failure", () => failedStore.set({ ...store, mp4Status: () => "error", mp4Message: () => LONG_FAILURE }))}
        {button("Long transition in", () => store.dispatch({ type: "SET_TRANSITION", id: "layer-1", edge: "in", transition: { kind: "fade", duration: 180, easing: "easeOut" } }))}
        {button("Set export paths", () => {
          (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = EXPORT_PATHS;
        })}
        {button("Fail saves", () => failSaves.set(!failSaves()))}
        {button("Leave a gesture open", () => {
          const weight = store.layers().find((item) => item.id === "layer-1")?.text?.fontWeight;
          store.dispatch({ type: "BEGIN_GESTURE" });
          store.dispatch({ type: "UPDATE_LAYER", id: "layer-1", patch: { text: { fontWeight: weight === 300 ? 600 : 300 } } });
        })}
        {button("Break the sidecar", () => brokenStore.set(brokenStore() === null ? makeBrokenStore() : null))}
        {button("Hold a broken sidecar read", () => heldStore.set(makeBrokenStore(() => new Promise<string>((resolve) => { settleRead = () => resolve(BROKEN_SIDECAR); }))))}
        {button("Settle the held sidecar read", () => settleRead?.())}
        {button("Load the superset sidecar", () => store.dispatch({ type: "LOAD_SIDECAR", json: JSON.stringify(superset) }))}
      </View>
    );
  }
  return (
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, alignContent: "flex-start" }}>
      {button("Select tool", () => store.dispatch({ type: "SELECT_TOOL", tool: "select" }))}
      {button("Razor tool", () => store.dispatch({ type: "SELECT_TOOL", tool: "razor" }))}
      {button("Hand tool", () => store.dispatch({ type: "SELECT_TOOL", tool: "hand" }))}
      {button("Seek 20", () => store.dispatch({ type: "SEEK", frame: 20 }))}
      {button("Seek 30", () => store.dispatch({ type: "SEEK", frame: 30 }))}
      {button("Jump to end", () => store.dispatch({ type: "SEEK", frame: 59 }))}
      {button("Jump to start", () => store.dispatch({ type: "SEEK", frame: 0 }))}
      {button("Next frame", () => store.dispatch({ type: "SEEK", frame: store.state().frame + 1 }))}
      {button("Previous frame", () => store.dispatch({ type: "SEEK", frame: store.state().frame - 1 }))}
      {button("Lock layer 1", () => store.dispatch({ type: "TOGGLE_LOCK", id: "layer-1" }))}
      {button("Add text layer", () => store.dispatch({ type: "ADD_LAYER", kind: "text" }))}
      {button("Add shape layer", () => store.dispatch({ type: "ADD_LAYER", kind: "shape" }))}
      {button("Add badge layer", () => store.dispatch({ type: "ADD_LAYER", kind: "badge" }))}
      {button("Copy selected", () => store.dispatch({ type: "COPY_SELECTED" }))}
      {button("Paste", () => store.dispatch({ type: "PASTE_CLIPBOARD" }))}
      {button("Undo", () => store.dispatch({ type: "UNDO" }))}
      {button("Redo", () => store.dispatch({ type: "REDO" }))}
      {button("Select all", () => {
        store.dispatch({ type: "CLEAR_SELECTION" });
        for (const layer of store.layers()) store.dispatch({ type: "SELECT_LAYER", id: layer.id, extend: true });
      })}
      {button("Save sidecar", () => {
        void saveStudioSidecar(store).then(
          () => saveStatus.set(`saved`),
          (error: unknown) => saveStatus.set(`error: ${error instanceof Error ? error.message : String(error)}`),
        );
      })}
      {button("Copy TSX", () => {
        void copyStudioTsx(store).then((result) => copyStatus.set(result));
      })}
    </View>
  );
}

const saveStatus = signal("");
const saveLog = signal("");
const failSaves = signal(false);
const copyStatus = signal("");
const failedStore = signal<StudioStore | null>(null);
const brokenStore = signal<StudioStore | null>(null);
const heldStore = signal<StudioStore | null>(null);
let settleRead: (() => void) | null = null;
const EXPORT_PATHS = { entry: "/tmp/nsp-inspector/scene.tsx", sidecar: "/tmp/nsp-inspector/scene.studio.json" };
const BROKEN_SIDECAR = JSON.stringify({ format: 1, compositions: { main: { layers: [{ id: "l_1", kind: "sticker" }] } } });

function makeBrokenStore(read: (path: string) => Promise<string> = async () => BROKEN_SIDECAR): StudioStore {
  const paths = (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths;
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = EXPORT_PATHS;
  const store = createStudioStore(previewState, { read, write: async () => {} });
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = paths;
  return store;
}
const LONG_FAILURE = `supermotion: ERR_MOTION_INVALID: ${EXPORT_PATHS.entry} registers no composition named main; the sidecar ${EXPORT_PATHS.sidecar} names it, so point the entry at the composition's module or rename the composition the sidecar animates`;

function Readout(props: { store: StudioStore }) {
  const store = props.store;
  const state = store.state;
  const readout = (id: string, text: () => string): JSX.Element => (
    <Text testID={id} style={{ fontSize: 10, numberOfLines: 1 }}>
      {text()}
    </Text>
  );
  return (
    <View style={{ width: 200, gap: 2 }}>
      {readout("harness-frame", () => String(state().frame))}
      {readout("harness-playing", () => String(state().playing))}
      {readout("harness-loop", () => String(state().loop))}
      {readout("harness-safe", () => String(state().safeAreas))}
      {readout("harness-grid", () => String(state().grid))}
      {readout("harness-selection", () => store.selection().join(","))}
      {readout("harness-layers", () => String(store.layers().length))}
      {readout("harness-order", () => store.layers().map((layer) => layer.id).join(","))}
      {readout("harness-tool", () => store.tool())}
      {readout("harness-undo", () => String(store.state().undoStack.length))}
      {readout("harness-redo", () => String(store.state().redoStack.length))}
      {readout("harness-dirty", () => String(store.dirty()))}
      {readout("harness-tab", () => store.activeTab())}
      {readout("harness-in", () => String(state().inFrame ?? ""))}
      {readout("harness-out", () => String(state().outFrame ?? ""))}
      {readout("harness-markers", () => store.markers().map((marker) => marker.frame).join(","))}
      {readout("harness-save", () => saveStatus())}
      {readout("harness-save-log", () => saveLog())}
      {readout("harness-fail-saves", () => String(failSaves()))}
      {readout("harness-mp4", () => `${store.mp4Status()}|${store.mp4Message() ?? ""}`)}
      {readout("harness-save-status", () => store.saveStatus())}
      {readout("harness-copy", () => copyStatus())}
      {readout("harness-broken-load", () => brokenStore()?.loadStatus() ?? "")}
      {readout("harness-broken-load-error", () => brokenStore()?.loadError() ?? "")}
      {readout("harness-held-load", () => heldStore()?.loadStatus() ?? "")}
      {readout("harness-held-load-error", () => heldStore()?.loadError() ?? "")}
      {readout("harness-layer-1", () => layerLine(store, "layer-1"))}
      {readout("harness-layer-2", () => layerLine(store, "layer-2"))}
      {readout("harness-layer-3", () => layerLine(store, "layer-3"))}
      {readout("harness-layer-4", () => layerLine(store, "layer-4"))}
      {readout("harness-style-1", () => styleLine(store, "layer-1"))}
      {readout("harness-style-2", () => styleLine(store, "layer-2"))}
      {readout("harness-style-3", () => styleLine(store, "layer-3"))}
      {readout("harness-style-image-1", () => styleLine(store, "image-1"))}
      {readout("harness-style-glass", () => styleLine(store, "glass"))}
      {readout("harness-style-note", () => styleLine(store, "note"))}
      {readout("harness-style-tag", () => styleLine(store, "tag"))}
    </View>
  );
}

function Harness() {
  const store = createStudioStore(previewState, {
    load: false,
    write: async (_path, body) => {
      if (failSaves()) throw new Error("disk full");
      const main = (JSON.parse(body).compositions as Record<string, { layers: { text?: string }[] }>).main;
      saveLog.set(`${store.mp4Status()}:${(main?.layers ?? []).map((layer) => layer.text ?? "-").join(",")}`);
    },
  });
  const entry = previewState.current();
  return (
    <View style={{ flex: 1, flexDirection: "row" }}>
      <View style={{ flex: 1, padding: 12, gap: 12 }}>
        <View style={{ width: 320, height: 180, overflow: "hidden" }}>
          {entry === undefined ? null : <CompositionStage entry={entry} frame={previewState.frame} />}
        </View>
        <Controls store={store} />
        <Controls store={store} fixtures />
      </View>
      <Readout store={store} />
      <If when={failedStore() === null && brokenStore() === null && heldStore() === null}>{() => <StudioSidebar store={store} />}</If>
      <If when={failedStore()}>{(failed) => <StudioSidebar store={failed()} />}</If>
      <If when={brokenStore()}>{(broken) => <StudioSidebar store={broken()} />}</If>
      <If when={heldStore()}>{(held) => <StudioSidebar store={held()} />}</If>
    </View>
  );
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
