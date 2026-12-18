import { mount, Text, View, type JSX } from "nsh";
import { Button } from "nsh/base";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { createStudioStore, type StudioStore } from "../../../../tsx/native-studio-store";
import { previewState } from "../../../../tsx/preview.ts";
import { CompositionStage } from "../../../../tsx/player.tsx";
import { StudioTimeline } from "../../../../tsx/native-studio-timeline";
import { useStudioShortcuts } from "../../../../tsx/native-studio-shortcuts";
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
  return [
    `${layer.from},${layer.duration},${layer.x},${layer.y},${layer.width},${layer.height},${layer.rotation},${layer.scale},${layer.opacity}`,
    `v:${layer.visible ? 1 : 0}`,
    `l:${layer.locked ? 1 : 0}`,
    `shadow:${layer.shadow === null ? 0 : 1}`,
    `kf:${keys("x")},${keys("y")},${keys("scale")},${keys("rotation")},${keys("opacity")}`,
    `in:${transition(layer.transitionIn)}`,
    `out:${transition(layer.transitionOut)}`,
    `text:${layer.text?.text ?? "-"}`,
  ].join(" | ");
}

function Readout(props: { store: StudioStore }) {
  const store = props.store;
  const state = store.state;
  const player = store.player;
  const entry = player.current();
  const button = (label: string, run: () => void): JSX.Element => (
    <Button accessibilityLabel={label} onPress={run} style={{ height: 28, paddingHorizontal: 10 }}>
      <Text style={{ fontSize: 12 }}>{label}</Text>
    </Button>
  );
  const readout = (id: string, text: () => string): JSX.Element => (
    <Text testID={id} style={{ fontSize: 11 }}>
      {text()}
    </Text>
  );
  const first = (id: string) => store.layers().find((item) => item.id === id);
  const addNamed = (name: string, kind: "text" | "shape" | "badge", shape: "rect" | "star" | "arrow" | undefined, from: number, duration: number): void => {
    store.dispatch(shape === undefined ? { type: "ADD_LAYER", kind } : { type: "ADD_LAYER", kind, shape });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { name, from, duration } });
  };
  return (
    <View style={{ gap: 6 }}>
      <View style={{ flexDirection: "row", gap: 12 }}>
        <View style={{ width: 320, height: 180, overflow: "hidden" }}>
          {entry === undefined ? null : <CompositionStage entry={entry} frame={player.frame} />}
        </View>
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6, flex: 1 }}>
          {button("Select tool", () => store.dispatch({ type: "SELECT_TOOL", tool: "select" }))}
          {button("Razor tool", () => store.dispatch({ type: "SELECT_TOOL", tool: "razor" }))}
          {button("Hand tool", () => store.dispatch({ type: "SELECT_TOOL", tool: "hand" }))}
          {button("Seek 30", () => store.dispatch({ type: "SEEK", frame: 30 }))}
          {button("Seek 40", () => store.dispatch({ type: "SEEK", frame: 40 }))}
          {button("Lock layer 1", () => store.dispatch({ type: "TOGGLE_LOCK", id: "layer-1" }))}
          {button("Add text layer", () => store.dispatch({ type: "ADD_LAYER", kind: "text" }))}
          {button("Add shape layer", () => store.dispatch({ type: "ADD_LAYER", kind: "shape" }))}
          {button("Add badge layer", () => store.dispatch({ type: "ADD_LAYER", kind: "badge" }))}
          {button("Load the superset sidecar", () => store.dispatch({ type: "LOAD_SIDECAR", json: JSON.stringify(superset) }))}
          {button("Add sidecar stack", () => {
            addNamed("Title", "text", undefined, 0, 60);
            addNamed("Bar", "shape", "rect", 10, 40);
            addNamed("Star", "shape", "star", 0, 60);
            addNamed("Arrow", "shape", "arrow", 20, 20);
          })}
          {button("Clear marks", () => store.dispatch({ type: "CLEAR_MARKS" }))}
          {button("Copy selected", () => store.dispatch({ type: "COPY_SELECTED" }))}
          {button("Paste", () => store.dispatch({ type: "PASTE_CLIPBOARD" }))}
          {button("Undo", () => store.dispatch({ type: "UNDO" }))}
          {button("Redo", () => store.dispatch({ type: "REDO" }))}
          {button("Clear selection", () => store.dispatch({ type: "CLEAR_SELECTION" }))}
          {button("Extend selection to layer 1", () => store.dispatch({ type: "SELECT_LAYER", id: "layer-1", extend: true }))}
          {button("Extend selection to layer 2", () => store.dispatch({ type: "SELECT_LAYER", id: "layer-2", extend: true }))}
          {button("Delete marker 30", () => store.dispatch({ type: "DELETE_MARKER", frame: 30 }))}
          {button("Add fade in", () => store.dispatch({ type: "SET_TRANSITION", id: "layer-1", edge: "in", transition: { kind: "fade", duration: 10, easing: "easeOut" } }))}
          {button("Add slide up out", () => store.dispatch({ type: "SET_TRANSITION", id: "layer-2", edge: "out", transition: { kind: "slideUp", duration: 8, easing: "easeIn" } }))}
          {button("Keyframe x", () => {
            const layer = first("layer-1");
            if (layer !== undefined) store.dispatch({ type: "SET_KEYFRAME", id: layer.id, prop: "x", frame: state().frame - layer.from, value: layer.x });
          })}
          {button("Keyframe opacity", () => {
            const layer = first("layer-1");
            if (layer !== undefined) store.dispatch({ type: "SET_KEYFRAME", id: layer.id, prop: "opacity", frame: state().frame - layer.from, value: layer.opacity });
          })}
          {button("Leave a text-typing gesture open", () => {
            store.dispatch({ type: "BEGIN_GESTURE" });
            store.dispatch({ type: "UPDATE_LAYER", id: "layer-1", patch: { text: { text: "abc" } } });
          })}
        </View>
      </View>
      {readout("harness-frame", () => String(state().frame))}
      {readout("harness-playing", () => String(state().playing))}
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
      <Each of={store.layers()} key={(layer) => layer.id}>
        {(layer) => readout(`harness-layer-${layer().id.slice("layer-".length)}`, () => layerLine(store, layer().id))}
      </Each>
      {readout("harness-names", () => store.layers().map((layer) => layer.name).join(","))}
    </View>
  );
}

function Harness() {
  const store = createStudioStore(previewState, { load: false });
  useStudioShortcuts(store);
  return (
    <View style={{ flex: 1, padding: 12, justifyContent: "flex-end" }}>
      <Readout store={store} />
      <StudioTimeline store={store} />
    </View>
  );
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
