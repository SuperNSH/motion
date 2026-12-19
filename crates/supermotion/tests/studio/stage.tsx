import { mount, Text, View, type JSX } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { previewState } from "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { createStudioStore, saveStudioSidecar, type StudioStore } from "../../../../tsx/native-studio-store";
import { StudioStage, loadStudioFonts } from "../../../../tsx/native-studio-stage";
import { ShortcutsModal, shortcutsOpen, useStudioShortcuts } from "../../../../tsx/native-studio-shortcuts";
import { INK, LABEL, StudioButton } from "../../../../tsx/native-studio-ui";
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

const store = createStudioStore(previewState, { load: false });

function addAnimatedText(): void {
  store.dispatch({ type: "ADD_LAYER", kind: "text" });
  const layer = store.layers().find((item) => item.id === "layer-1");
  if (layer === undefined) return;
  store.dispatch({ type: "SET_KEYFRAME", id: layer.id, prop: "x", frame: 0, value: 0 });
  store.dispatch({ type: "SET_KEYFRAME", id: layer.id, prop: "x", frame: 30, value: 200, easing: "easeOut" });
  store.dispatch({ type: "SET_TRANSITION", id: layer.id, edge: "in", transition: { kind: "fade", duration: 10, easing: "linear" } });
}

function Controls(props: { store: StudioStore }) {
  const store = props.store;
  const state = store.state;
  const seek = (frame: number) => store.dispatch({ type: "SEEK", frame });
  const tool = (name: "select" | "text" | "shape" | "badge" | "hand" | "razor") => store.dispatch({ type: "SELECT_TOOL", tool: name });
  const addShape = (shape: "star" | "arrow" | "ellipse" | "triangle" | "line", box: { x: number; y: number; width: number; height: number }, outline = false, shadow = false): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "shape" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    const fill = outline ? { fill: null, stroke: "#ffffff", strokeWidth: 4 } : {};
    const drop = shadow ? { shadow: { color: "#000000", x: 2, y: 3, blur: 4 } } : {};
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { shape, ...box, box: fill, ...drop } });
  };
  const addRect = (box: { x: number; y: number; width: number; height: number }, rotation: number): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "shape" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { ...box, rotation, box: { radius: 0 } } });
  };
  const addLongTitle = (): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "text" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { x: 32, y: 60, width: 60, height: 20, text: { text: "Hello round four" } } });
  };
  const addAlignedBadge = (align: "left" | "center" | "right"): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "badge" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { text: { align } } });
  };
  const addGrownBadge = (iris: boolean): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "badge" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({
      type: "UPDATE_LAYER",
      id: added.id,
      patch: {
        x: 100,
        y: 50,
        width: 103,
        height: 73,
        padding: 14,
        duration: 15,
        text: { text: "Iris badge", fontSize: 30, fontWeight: 600 },
        box: { fill: "#34d399", stroke: null, radius: 36.5 },
        ...(iris ? { transitionOut: { kind: "circleIris", duration: 10, easing: "linear" } } : {}),
      },
    });
  };
  const addClipRect = (box: { x: number; y: number; width: number; height: number }, duration: number, transitionIn: { kind: "wipe"; duration: 10; easing: "linear" } | null, transitionOut: { kind: "circleIris"; duration: 10; easing: "linear" } | null): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "shape", shape: "rect" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { ...box, duration, box: { fill: "#f5b541", stroke: null, strokeWidth: 0, radius: 0 }, transitionIn, transitionOut } });
  };
  const addCapsArrow = (y: number, iris: boolean): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "shape" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({
      type: "UPDATE_LAYER",
      id: added.id,
      patch: {
        shape: "arrow",
        x: 40,
        y,
        width: 240,
        height: 32,
        duration: 20,
        box: { fill: null, stroke: "#ffffff", strokeWidth: 8, radius: 0 },
        ...(iris ? { transitionOut: { kind: "circleIris", duration: 10, easing: "linear" } } : {}),
      },
    });
  };
  const addSlidingTitle = (): void => {
    store.dispatch({ type: "ADD_LAYER", kind: "text" });
    const added = store.layers().at(-1);
    if (added === undefined) return;
    store.dispatch({ type: "UPDATE_LAYER", id: added.id, patch: { y: 60, width: 100, height: 20, text: { text: "Guide" } } });
    store.dispatch({ type: "SET_KEYFRAME", id: added.id, prop: "x", frame: 0, value: 32 });
    store.dispatch({ type: "SET_KEYFRAME", id: added.id, prop: "x", frame: 30, value: 100 });
  };
  const paths = (fontsDir: string | undefined): void => {
    (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = fontsDir === undefined ? {} : { fontsDir };
    loadStudioFonts();
  };
  const FAKE_FONTS = ".supermotion/fonts-qa";
  const fakeFonts = (write: boolean): void => {
    void (async () => {
      const fs = await import("fs/promises");
      if (write) {
        await fs.mkdir(FAKE_FONTS, { recursive: true });
        await fs.writeFile(`${FAKE_FONTS}/Fake.ttf`, new Uint8Array([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]));
        paths(FAKE_FONTS);
        return;
      }
      await fs.unlink(`${FAKE_FONTS}/Fake.ttf`);
      await fs.rmdir(FAKE_FONTS);
      paths(undefined);
    })().catch(() => paths(write ? FAKE_FONTS : undefined));
  };
  const button = (label: string, run: () => void, width?: number): JSX.Element => (
    <StudioButton label={label} onPress={run} width={width}>
      {label}
    </StudioButton>
  );
  return (
    <View style={{ gap: 6 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {button("Jump to end", () => seek(59), 84)}
        {button("Jump to start", () => seek(0), 84)}
        {button("Next frame", () => seek(state().frame + 1), 80)}
        {button("Previous frame", () => seek(state().frame - 1), 96)}
        {button("Seek 15", () => seek(15), 60)}
        {button("Seek 30", () => seek(30), 60)}
        {button("100% zoom", () => store.dispatch({ type: "SET_ZOOM", zoom: 1 }), 80)}
        {button("Fit zoom", () => store.dispatch({ type: "SET_ZOOM", zoom: "fit" }), 70)}
        {button("Select tool", () => tool("select"), 80)}
        {button("Text tool", () => tool("text"), 74)}
        {button("Shape tool", () => tool("shape"), 84)}
        {button("Badge tool", () => tool("badge"), 84)}
        {button("Hand tool", () => tool("hand"), 80)}
        {button("Razor tool", () => tool("razor"), 84)}
        {button("? Shortcuts", () => shortcutsOpen.set(true), 84)}
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
        {button("Add animated text", addAnimatedText, 120)}
        {button("Add text layer", () => store.dispatch({ type: "ADD_LAYER", kind: "text" }), 104)}
        {button("Add shape layer", () => store.dispatch({ type: "ADD_LAYER", kind: "shape" }), 106)}
        {button("Add badge layer", () => store.dispatch({ type: "ADD_LAYER", kind: "badge" }), 106)}
        {button("Lock selected", () => {
          for (const id of store.selection()) store.dispatch({ type: "TOGGLE_LOCK", id });
        }, 96)}
        {button("Add star shape", () => addShape("star", { x: 16, y: 16, width: 72, height: 72 }), 104)}
        {button("Add centred star", () => addShape("star", { x: 124, y: 54, width: 72, height: 72 }), 116)}
        {button("Add arrow shape", () => addShape("arrow", { x: 100, y: 112, width: 200, height: 28 }), 110)}
        {button("Add ellipse shape", () => addShape("ellipse", { x: 212, y: 20, width: 96, height: 68 }), 116)}
        {button("Add outlined triangle", () => addShape("triangle", { x: 20, y: 96, width: 70, height: 56 }, true), 150)}
        {button("Add line with shadow", () => addShape("line", { x: 40, y: 100, width: 240, height: 28 }, false, true), 140)}
        {button("Hide layer 1", () => store.dispatch({ type: "TOGGLE_VISIBLE", id: "layer-1" }), 96)}
        {button("Use no fonts dir", () => paths(undefined), 110)}
        {button("Use fake fonts dir", () => fakeFonts(true), 120)}
        {button("Remove fake fonts dir", () => fakeFonts(false), 140)}
        {button("Add rotated rect", () => addRect({ x: 80, y: 50, width: 160, height: 80 }, 90), 116)}
        {button("Add rotated square", () => addRect({ x: 100, y: 30, width: 120, height: 120 }, 90), 140)}
        {button("Add rotated bar", () => addRect({ x: 10, y: 50, width: 400, height: 100 }, 90), 120)}
        {button("Add guide square", () => addRect({ x: 60, y: 20, width: 40, height: 40 }, 0), 132)}
        {button("Add sliding title", addSlidingTitle, 124)}
        {button("Add long title", addLongTitle, 104)}
        {button("Add left badge", () => addAlignedBadge("left"), 100)}
        {button("Add right badge", () => addAlignedBadge("right"), 108)}
        {button("Add grown badge", () => addGrownBadge(false), 120)}
        {button("Add grown iris badge", () => addGrownBadge(true), 140)}
        {button("Add two-clip rect", () => addClipRect({ x: 0, y: 0, width: 400, height: 300 }, 15, { kind: "wipe", duration: 10, easing: "linear" }, { kind: "circleIris", duration: 10, easing: "linear" }), 130)}
        {button("Add wipe-in rect", () => addClipRect({ x: 100, y: 45, width: 120, height: 90 }, 60, { kind: "wipe", duration: 10, easing: "linear" }, null), 120)}
        {button("Add plain arrow", () => addCapsArrow(128, false), 112)}
        {button("Add iris arrow", () => addCapsArrow(20, true), 112)}
        {button("Save sidecar", () => {
          void saveStudioSidecar(store);
        }, 96)}
        {button("Load the superset sidecar", () => store.dispatch({ type: "LOAD_SIDECAR", json: JSON.stringify(superset) }), 180)}
      </View>
    </View>
  );
}

function Readout(props: { store: StudioStore }) {
  const store = props.store;
  const state = store.state;
  const number = (value: number): string => String(Number(value.toFixed(3)));
  const cell = (label: string, id: string, text: () => string): JSX.Element => (
    <View style={{ flexDirection: "row", gap: 4, alignItems: "baseline" }}>
      <Text style={{ ...LABEL, lineHeight: 14 }}>{label}</Text>
      <Text testID={id} style={{ color: INK.text, fontSize: 11, lineHeight: 14, fontVariant: ["tabular-nums"], numberOfLines: 1 }}>
        {text()}
      </Text>
    </View>
  );
  return (
    <View style={{ height: 50, flexDirection: "row", flexWrap: "wrap", alignContent: "flex-start", columnGap: 14, rowGap: 2 }}>
      {cell("frame", "harness-frame", () => String(state().frame))}
      {cell("playing", "harness-playing", () => String(state().playing))}
      {cell("loop", "harness-loop", () => String(state().loop))}
      {cell("in", "harness-in", () => String(state().inFrame ?? ""))}
      {cell("out", "harness-out", () => String(state().outFrame ?? ""))}
      {cell("markers", "harness-markers", () => store.markers().map((marker) => marker.frame).join(","))}
      {cell("selection", "harness-selection", () => store.selection().join(","))}
      {cell("layers", "harness-layers", () => String(store.layers().length))}
      {cell("order", "harness-order", () => store.layers().map((layer) => layer.id).join(","))}
      {cell("tool", "harness-tool", () => store.tool())}
      {cell("tab", "harness-tab", () => store.activeTab())}
      {cell("undo", "harness-undo", () => String(state().undoStack.length))}
      {cell("redo", "harness-redo", () => String(state().redoStack.length))}
      {cell("dirty", "harness-dirty", () => String(store.dirty()))}
      {cell("zoom", "harness-zoom", () => String(store.zoom()))}
      {cell("save", "harness-save", () => `${store.saveStatus()} ${store.saveError() ?? ""}`)}
      <Each of={store.layers()} key={(layer) => layer.id}>
        {(layer) => cell(layer().id, `harness-layer-${layer().id}`, () => [layer().x, layer().y, layer().width, layer().height, layer().rotation].map(number).join(","))}
      </Each>
    </View>
  );
}

function Harness() {
  useStudioShortcuts(store);
  return (
    <View style={{ flex: 1, padding: 12, gap: 8 }}>
      <StudioStage store={store} style={{ flex: 1 }} />
      <Readout store={store} />
      <Controls store={store} />
      <If when={shortcutsOpen()}>{() => <ShortcutsModal onClose={() => shortcutsOpen.set(false)} />}</If>
    </View>
  );
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
