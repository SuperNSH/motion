import { host, mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { createStudioStore, exportStudioMp4, outputSuggestions, resetMp4Status, type StudioStore } from "../../../../tsx/native-studio-store";
import { previewState } from "../../../../tsx/preview.ts";
import { playheadLabel } from "../../../../tsx/playback";

import fixture from "../fixtures/studio/studio-sidecar.json";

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

const params = host.params as { sidecar?: unknown; entry?: unknown; binary?: unknown };
if (typeof params.sidecar === "string" || typeof params.entry === "string" || typeof params.binary === "string") {
  (globalThis as { __nshMotionStudio?: unknown }).__nshMotionStudio = { sidecar: params.sidecar, entry: params.entry, binary: params.binary };
}

function Harness() {
  const store = createStudioStore(previewState, { load: true });
  const player = previewState;
  const button = (label: string, run: () => void) => (
    <Button accessibilityLabel={label} onPress={run} style={{ height: 28, paddingHorizontal: 10 }}>
      <Text style={{ fontSize: 12 }}>{label}</Text>
    </Button>
  );
  const readout = (id: string, text: () => string) => (
    <Text testID={id}>{text()}</Text>
  );
  return (
    <View style={{ flex: 1, padding: 16, gap: 6 }}>
      <View style={{ flexDirection: "row", gap: 6 }}>
        {button("Jump to end", () => player.toEnd())}
        {button("Jump to start", () => player.seek(0))}
        {button("Play", () => player.play())}
        {button("Pause", () => player.pause())}
        {button("Loop playback", () => player.toggleLoop())}
        {button("Show composition main", () => player.selected.set("main"))}
      </View>
      {readout("state-timecode", () => playheadLabel(player.frame(), player.fps(), player.duration()))}
      {readout("state-frame", () => String(store.state().frame))}
      {readout("state-playing", () => String(store.state().playing))}
      {readout("state-loop", () => String(store.state().loop))}
      {readout("state-comp", () => store.state().activeCompId ?? "none")}
      {readout("state-player-comp", () => player.current()?.id ?? "none")}
      {readout("state-player-rate", () => String(player.rate()))}
      {readout("state-layers", () => String(store.layers().length))}
      {readout("state-selected", () => store.selection().join(","))}
      {readout("state-dirty", () => String(store.dirty()))}
      {readout("state-undo", () => String(store.state().undoStack.length))}
      {readout("state-gesture", () => String(store.gesture()))}
      {readout("state-load-status", () => store.loadStatus())}
      {readout("state-load-error", () => store.loadError() ?? "")}
      {readout("state-save-status", () => store.saveStatus())}
      {readout("state-mp4-status", () => store.mp4Status())}
      {readout("state-mp4-message", () => store.mp4Message() ?? "")}
      {readout("state-suggest", () => outputSuggestions(store).join(","))}
      {readout("state-sidecar", () => store.sidecarPath() ?? "")}
      {readout("state-params", () => JSON.stringify(host.params))}
      {readout("state-entry", () => store.entryPath() ?? "")}
      <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>
        {button("Seek to 30", () => store.dispatch({ type: "SEEK", frame: 30 }))}
        {button("Seek to 12", () => store.dispatch({ type: "SEEK", frame: 12 }))}
        {button("Add a text layer", () => store.dispatch({ type: "ADD_LAYER", kind: "text" }))}
        {button("Add a shape layer", () => store.dispatch({ type: "ADD_LAYER", kind: "shape", shape: "star", at: { x: 100, y: 50 } }))}
        {button("Mark saved", () => store.dispatch({ type: "MARK_SAVED" }))}
        {button("Load fixture", () => store.dispatch({ type: "LOAD_SIDECAR", json: JSON.stringify(fixture) }))}
        {button("Undo", () => store.dispatch({ type: "UNDO" }))}
        {button("Redo", () => store.dispatch({ type: "REDO" }))}
        {button("Switch to main", () => store.dispatch({ type: "SWITCH_COMP", id: "main" }))}
        {button("Select first layer", () => selectFirst(store))}
        {button("Begin gesture", () => store.dispatch({ type: "BEGIN_GESTURE" }))}
        {button("Move selection", () => store.dispatch({ type: "MOVE_SELECTED", dx: 5, dy: 0 }))}
        {button("End gesture", () => store.dispatch({ type: "END_GESTURE" }))}
        {button("Set loop", () => store.dispatch({ type: "TOGGLE_LOOP" }))}
        {button("Rate 2x", () => store.dispatch({ type: "SET_RATE", rate: 2 }))}
        {button("Export mp4", () => {
          void exportStudioMp4(store, "/tmp/nsp-state-harness.mp4").catch(() => {});
        })}
        {button("Reset mp4 status", () => resetMp4Status(store))}
      </View>
    </View>
  );
}

function selectFirst(store: StudioStore): void {
  const first = store.layers()[0];
  if (first !== undefined) store.dispatch({ type: "SELECT_LAYER", id: first.id });
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
