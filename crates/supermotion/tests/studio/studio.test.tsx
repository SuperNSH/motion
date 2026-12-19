import { expect, open, test, type App } from "nsh/test";
const SCROLLBAR_ROOM = 8;
import { arrowMetrics, pillMetrics, saveStatusText } from "../../../../tsx/native-studio.tsx";
import { SHORTCUT_HELP, boundShortcuts } from "../../../../tsx/native-studio-shortcuts.tsx";
import type { StudioStore } from "../../../../tsx/native-studio-store.ts";
import { INK } from "../../../../tsx/native-studio-ui.tsx";
import { shapeKey } from "../../../../tsx/native-studio-stage.tsx";
import { defaultLayer } from "../../../../tsx/native-studio-state.ts";

async function studio(): Promise<App> {
  return open("./studio.tsx", { width: 1175, height: 800, platform: "macos" });
}

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";

async function onRealHost(app: App): Promise<boolean> {
  try {
    await app.screenshot();
    return true;
  } catch (error) {
    return /real platform/i.test(error instanceof Error ? error.message : String(error)) ? false : true;
  }
}

const mount = (shape: "ellipse" | "triangle" | "star", fill: string | null, strokeWidth = 2): string =>
  `shape-mount-${shapeKey({ ...defaultLayer("shape", shape, 30), id: "layer-1", width: 89.6, height: 72, box: { fill, stroke: null, strokeWidth, radius: null } })}`;

async function dragSlider(app: App, track: string, label: string, fraction: number): Promise<void> {
  const box = app.layout(track);
  expect(box).not.toBeNull();
  await app.drag(`label:${label}`, { x: Math.round((box?.width ?? 0) * fraction) });
}

const AUDIO_ROW_WIDTH = 44 + 72 + 6 * 2;
const FRAME_WIDTH = 320;
const FRAME_HEIGHT = 180;
const FRAMES = 60;

async function seekFrame(app: App, frame: number): Promise<void> {
  const ruler = app.layout("id:ruler")!;
  await app.press("id:ruler", { position: { x: Math.round(((ruler.width - SCROLLBAR_ROOM) * frame) / FRAMES), y: 5 } });
  expect(text(app, "id:timecode")).toBe(`00:0${Math.floor(frame / 30)}.${String(frame % 30).padStart(2, "0")} · f ${frame} / ${FRAMES}`);
}

const num = (app: App, id: string): number => Number(text(app, `id:${id}-value`));
const selected = (app: App, label: string): boolean | undefined => app.accessibility(`label:${label}`)?.selected;

function box(app: App): number[] {
  return [num(app, "x"), num(app, "y"), num(app, "w"), num(app, "h")];
}

function insideComp(app: App): boolean {
  const [x, y, w, h] = box(app);
  return x >= 0 && y >= 0 && x + w <= FRAME_WIDTH && y + h <= FRAME_HEIGHT;
}

async function undoRevertsTheWholePreset(app: App, clips: number): Promise<void> {
  for (let index = 1; index <= clips; index++) expect(app.count(`id:clip-layer-${index}`)).toBe(1);
  expect(app.enabled("label:Undo the last edit")).toBe(true);
  await app.press("label:Undo the last edit");
  for (let index = 1; index <= clips; index++) expect(app.count(`id:clip-layer-${index}`), `clip ${index} after one undo`).toBe(0);
  expect([app.enabled("label:Undo the last edit"), app.enabled("label:Redo the undone edit")], "the preset was the only undo step").toEqual([false, true]);
  await app.press("label:Redo the undone edit");
  expect(app.count("id:clip-layer-1")).toBe(1);
}

test("the studio window shows the live stage, the dock and the sidebar", async () => {
  const app = await studio();
  expect(app.shows("text:scene one 0")).toBe(true);
  expect(app.shows("text:scene two")).toBe(false);
  expect(app.shows("text:NSH Studio")).toBe(true);
  for (const label of [
    "Fit zoom",
    "50% zoom",
    "100% zoom",
    "Add a text layer",
    "Add a shape layer",
    "Add a badge layer",
    "Add a Subtitle",
    "Add a Lower third",
    "Add an Arrow",
    "Split at playhead",
    "Safe areas",
    "Grid",
    "Save the sidecar",
    "Copy the overlay as TSX",
    "Shortcuts",
    "Undo the last edit",
    "Redo the undone edit",
    "Select tool",
    "Text tool",
    "Shape tool",
    "Badge tool",
    "Hand tool",
    "Razor tool",
    "Jump to start",
    "Previous frame",
    "Play",
    "Next frame",
    "Jump to end",
    "Loop playback",
    "Set in point at the playhead",
    "Set out point at the playhead",
    "Add a marker at the playhead",
    "Timeline zoom",
    "Fit the timeline",
  ]) {
    expect(app.count(`label:${label}`), label).toBe(1);
  }
  for (const tab of ["Style tab", "Motion tab", "Layers tab", "Project tab"]) expect(app.count(`label:${tab}`)).toBe(1);
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  expect(app.shows("text:Composition")).toBe(true);
  expect(app.count("label:Sequence scene-two")).toBe(1);
  expect(app.shows("text:Select a layer to edit it")).toBe(true);
  expect(app.count("text:Title safe")).toBe(1);
  expect(app.enabled("label:Undo the last edit")).toBe(false);
  expect(app.enabled("label:Redo the undone edit")).toBe(false);
  expect(app.shows("text:No sidecar yet")).toBe(true);
  expect(text(app, "id:stage-fonts")).toBe("Fonts: system fallback (no fonts directory was published)");
  expect(app.accessibility("label:Safe areas")?.selected).toBe(true);
  expect(app.accessibility("label:Grid")?.selected).not.toBe(true);
});

test("+ Text adds an overlay at the playhead that renders on the stage and in the timeline", async () => {
  const app = await studio();
  await app.press("label:Jump to end");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
  await app.press("label:Add a text layer");
  expect([app.count("id:overlay-text-layer-1"), app.count("label:Layer Text 1")], "on the stage and in the timeline").toEqual([1, 1]);
  expect(text(app, "id:start-value")).toBe("59");
  expect(text(app, "id:duration-value")).toBe("1");
  expect(app.value("id:inspector-text")).toBe("Title");
  expect(app.enabled("label:Undo the last edit")).toBe(true);
  expect(app.shows("text:Unsaved changes")).toBe(true);
  await app.press("label:Jump to start");
  expect([app.count("id:overlay-text-layer-1"), app.count("label:Layer Text 1")], "the clip starts at frame 59").toEqual([0, 1]);
});

test("Add a Title drops a bold centred title at the playhead, with fades, as one undo step", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add a text layer");
  expect([app.count("id:clip-layer-1"), app.count("id:overlay-text-layer-1"), app.count("id:shape-layer-1"), app.value("id:inspector-name")]).toEqual([1, 1, 0, "Text 1"]);
  expect(app.value("id:inspector-text")).toBe("Title");
  expect([...box(app), insideComp(app), num(app, "font-size"), num(app, "start"), num(app, "duration")]).toEqual([32, 72, 256, 20, true, 16, 10, 50]);
  expect([selected(app, "Weight 800"), selected(app, "Align text center"), app.shows("text:#FFFFFF")], "weight, alignment and colour").toEqual([true, true, true]);
  expect([app.count("label:Transition in fade 10f"), app.count("label:Transition out fade 8f")]).toEqual([1, 1]);
  await app.press("label:Motion tab");
  expect([selected(app, "Transition in fade"), text(app, "id:in-duration-value"), selected(app, "In easing easeOut")]).toEqual([true, "10", true]);
  expect([selected(app, "Transition out fade"), text(app, "id:out-duration-value"), selected(app, "Out easing easeIn")]).toEqual([true, "8", true]);
  await seekFrame(app, 0);
  expect(app.count("id:overlay-text-layer-1"), "the clip starts at frame 10").toBe(0);
  await seekFrame(app, 20);
  expect(app.count("id:overlay-text-layer-1"), "the clip shows once its fade is done").toBe(1);
  await undoRevertsTheWholePreset(app, 1);
});

test("Add a Subtitle drops a lighter line under the title as one undo step", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add a Subtitle");
  expect([app.count("id:clip-layer-1"), app.count("id:overlay-text-layer-1"), app.value("id:inspector-text")]).toEqual([1, 1, "Subtitle"]);
  expect([...box(app), insideComp(app), num(app, "font-size"), num(app, "start")]).toEqual([32, 94, 256, 14, true, 10, 10]);
  expect([selected(app, "Weight 500"), selected(app, "Align text center"), app.shows("text:#CBD5E1")]).toEqual([true, true, true]);
  expect([app.count("label:Transition in fade 10f"), app.count("label:Transition out fade 8f")]).toEqual([1, 0]);
  await undoRevertsTheWholePreset(app, 1);
});

test("Add a Lower third drops a bar and a centred name, both selected, as one undo step", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add a Lower third");
  expect([app.count("id:clip-layer-1"), app.count("id:clip-layer-2"), app.count("id:clip-layer-3"), app.count("text:2 layers selected"), app.count("label:Transition in slideRight 10f")]).toEqual([1, 1, 0, 1, 2]);
  await seekFrame(app, 20);
  expect([app.count("id:overlay-text-layer-2"), app.count("id:shape-layer-1")]).toEqual([1, 1]);
  const bar = app.viewStyle("id:shape-layer-1")!;
  expect([bar.backgroundColor?.toLowerCase().startsWith("#4f8cff"), bar.borderTopLeftRadius ?? 6], "the bar's fill and radius").toEqual([true, 6]);
  await app.press("label:Layers tab");
  expect([app.count("label:Select layer Shape 1"), app.count("label:Select layer Text 2"), app.count("label:Bring Shape 1 forward"), app.count("label:Bring Text 2 forward")], "both selected").toEqual([1, 1, 1, 1]);
  await app.press("label:Select layer Shape 1");
  await app.press("label:Style tab");
  expect([...box(app), insideComp(app), num(app, "start"), num(app, "duration"), num(app, "radius"), app.shows("text:#4F8CFF")]).toEqual([16, 144, 109, 24, true, 10, 50, 6, true]);
  await app.press("label:Layers tab");
  await app.press("label:Select layer Text 2");
  await app.press("label:Style tab");
  expect(app.value("id:inspector-text")).toBe("Your name");
  expect([...box(app), insideComp(app), num(app, "font-size"), num(app, "line-height")]).toEqual([23, 150, 95, 13, true, 11, 1.2]);
  expect([selected(app, "Weight 700"), selected(app, "Align text left"), app.shows("text:#0B0D11")]).toEqual([true, true, true]);
  await app.press("label:Layers tab");
  await app.press("label:Select layer Shape 1");
  await app.press("label:Motion tab");
  expect([selected(app, "Transition in slideRight"), text(app, "id:in-duration-value"), selected(app, "In easing easeOut")]).toEqual([true, "10", true]);
  await undoRevertsTheWholePreset(app, 2);
});

test("Add a badge layer drops a green pill above the centre with a pop as one undo step", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add a badge layer");
  expect([app.count("id:clip-layer-1"), app.value("id:inspector-name")]).toEqual([1, "Badge 1"]);
  expect(app.value("id:inspector-text")).toBe("NEW");
  expect([...box(app), insideComp(app), num(app, "padding"), num(app, "radius")]).toEqual([144, 25, 33, 23, true, 4, 11.5]);
  expect(app.layout("id:overlay-layer-1")!.width, "no box over 40 % of the width").toBeLessThanOrEqual(FRAME_WIDTH * 0.4);
  await seekFrame(app, 20);
  expect(app.count("id:overlay-badge-label-layer-1"), "the pill shows once its pop is done").toBe(1);
  expect([num(app, "font-size"), selected(app, "Weight 800"), app.shows("text:#06281C"), app.count("label:Transition in scalePop 12f")]).toEqual([10, true, true, 1]);
  await app.press("label:Project tab");
  const tsx = text(app, "id:tsx-preview");
  expect([tsx.includes('backgroundColor: "#34d399"'), tsx.includes("padding: 4"), tsx.includes("borderRadius: 11.5")], "the pill's fill, padding and radius in the exported TSX").toEqual([true, true, true]);
  await undoRevertsTheWholePreset(app, 1);
});

test("a label typed into the Inspector is one undo step in the studio: Add a badge layer, type a ten-character label, undo once and the label is NEW again", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add a badge layer");
  expect([app.value("id:inspector-name"), app.value("id:inspector-text")]).toEqual(["Badge 1", "NEW"]);
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Iris badge");
  expect(app.value("id:inspector-text")).toBe("Iris badge");
  await app.press("label:Undo the last edit");
  expect([app.value("id:inspector-text"), app.enabled("label:Undo the last edit"), app.enabled("label:Redo the undone edit")], "one undo reverts the label and leaves the preset").toEqual(["NEW", true, true]);
  await app.press("label:Redo the undone edit");
  expect(app.value("id:inspector-text")).toBe("Iris badge");
});

test("the Pill and the Arrow presets size from the composition: a 1080p pill hugs its text, a small composition keeps both proportionate", () => {
  const hd = pillMetrics({ width: 1920, height: 1080 });
  expect([hd.width, hd.height, hd.fontSize, hd.padding, hd.radius]).toEqual([103, 73, 30, 14, 36.5]);
  expect([hd.x + hd.width / 2, hd.y + hd.height / 2]).toEqual([960.5, 216.5]);
  expect(hd.width).toBeLessThanOrEqual(1920 * 0.1);
  const small = pillMetrics({ width: 320, height: 180 });
  expect([small.x, small.y, small.width, small.height, small.fontSize, small.padding, small.radius]).toEqual([144, 25, 33, 23, 10, 4, 11.5]);
  expect(small.width).toBeLessThanOrEqual(320 * 0.4);
  const arrow = arrowMetrics({ width: 1920, height: 1080 });
  expect([arrow.x, arrow.y, arrow.width, arrow.height, arrow.strokeWidth]).toEqual([816, 524, 288, 32, 8]);
  expect(arrowMetrics({ width: 320, height: 180 })).toEqual({ x: 136, y: 77, width: 48, height: 27, strokeWidth: 3 });
});

test("Add an Arrow drops a violet outlined arrow across the centre as one undo step", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add an Arrow");
  expect([app.count("id:clip-layer-1"), app.count("id:shape-layer-1"), app.count("id:overlay-text-layer-1"), selected(app, "arrow shape")]).toEqual([1, 0, 0, true]);
  expect([...box(app), insideComp(app), num(app, "stroke"), app.count("label:Shape filled")], "a stroked arrow has no fill to toggle").toEqual([136, 77, 48, 27, true, 3, 0]);
  expect(text(app, "id:h-value"), "the box hugs the 24-pt head and its stroke").toBe("27");
  expect(app.count("label:Transition in fade 10f")).toBe(0);
  await app.press("label:Project tab");
  const tsx = text(app, "id:tsx-preview");
  expect([tsx.includes('stroke="#a78bfa"'), tsx.includes("strokeWidth={3}")], "the arrow's stroke in the exported TSX").toEqual([true, true]);
  await undoRevertsTheWholePreset(app, 1);
});

test("the Arrow preset recolours: the Color section reads and edits the stroke a line or arrow draws with", async () => {
  const app = await studio();
  await seekFrame(app, 24);
  await app.press("label:Add an Arrow");
  expect([app.shows("text:#A78BFA"), app.shows("text:#000000"), app.count("label:Shape filled")], "the readout is the stroke the arrow draws with").toEqual([true, false, 0]);
  const real = await onRealHost(app);
  if (real) {
    await app.screenshot("/tmp/nsh-native-pro-ui6-arrow-colour-before.png");
    await app.press("label:Style tab");
    await app.wait(200);
    await app.screenshot("/tmp/nsh-native-pro-ui7-arrow-no-filled.png");
  }
  await app.press("label:Color #fb7185");
  expect([app.shows("text:#FB7185"), app.count("label:Shape filled"), app.shows("text:#A78BFA")]).toEqual([true, 0, false]);
  await app.press("label:Project tab");
  const tsx = text(app, "id:tsx-preview");
  expect([tsx.includes('stroke="#fb7185"'), tsx.includes('stroke="#a78bfa"'), tsx.includes('fill="none"')], "the exported arrow draws the new stroke").toEqual([true, false, true]);
  if (real) {
    await app.press("label:Style tab");
    await app.wait(200);
    await app.screenshot("/tmp/nsh-native-pro-ui6-arrow-colour-after.png");
  }
  await app.press("label:Style tab");
  await app.press("label:Color #a78bfa");
  expect([app.shows("text:#A78BFA"), app.count("label:Shape filled")]).toEqual([true, 0]);
});

test("a preset whose fade does not fit the remaining frames keeps no transition", async () => {
  const app = await studio();
  await app.press("label:Jump to end");
  await app.press("label:Add a text layer");
  expect([num(app, "start"), num(app, "duration"), app.count("label:Transition in fade 10f"), app.count("id:overlay-text-layer-1")]).toEqual([59, 1, 0, 1]);
});

test("the inspector edits the selected layer's text, size, position and timing live", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Hello studio");
  expect(app.count("text:Hello studio")).toBe(3);
  expect(text(app, "id:font-size-value")).toBe("16");
  await dragSlider(app, "id:inspector-font-size", "Size", 0.5);
  expect(Number(text(app, "id:font-size-value"))).toBeGreaterThan(30);
  expect(text(app, "id:x-value")).toBe("32");
  await dragSlider(app, "id:inspector-x", "X", 0.2);
  expect(Number(text(app, "id:x-value"))).toBeGreaterThanOrEqual(200);
  expect(Number(text(app, "id:x-value"))).toBeLessThan(320 - 60);
  await dragSlider(app, "id:inspector-start", "Start", 0.5);
  const start = Number(text(app, "id:start-value"));
  expect(start).toBeGreaterThanOrEqual(28);
  expect(start).toBeLessThanOrEqual(31);
  await app.press("label:Jump to start");
  expect(app.count("text:Hello studio")).toBe(2);
  await app.press("label:Jump to end");
  expect(app.count("text:Hello studio")).toBe(3);
  await dragSlider(app, "id:inspector-opacity", "Opacity", -1);
  expect(text(app, "id:opacity-value")).toBe("0%");
  await app.press("label:Layer visible");
  expect(app.count("text:Hello studio")).toBe(2);
});

test("layers can be picked in the Layers tab, hidden, duplicated and deleted", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  await app.press("label:Add a shape layer");
  expect(app.count("text:Title")).toBe(3);
  expect(app.count("text:rect")).toBe(2);
  expect(app.shows("text:#86AAFF")).toBe(true);
  await app.press("label:Color #f5b541");
  expect(app.shows("text:#F5B541")).toBe(true);
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 1")).toBe(1);
  expect(app.count("label:Select layer Shape 2")).toBe(1);
  await app.press("label:Select layer Text 1");
  await app.press("label:Style tab");
  expect(app.value("id:inspector-text")).toBe("Title");
  await app.press("label:Layers tab");
  await app.press("id:layer-eye-layer-1");
  expect(app.count("text:Title")).toBe(2);
  await app.press("id:layer-eye-layer-1");
  expect(app.count("text:Title")).toBe(3);
  await app.press("label:Style tab");
  await app.press("label:Safe areas");
  expect(app.accessibility("label:Safe areas")?.selected).not.toBe(true);
  expect(app.count("text:Title safe")).toBe(0);
  await app.press("label:Safe areas");
  await app.press("label:Layers tab");
  await app.press("label:Select layer Text 1");
  await app.press("label:Style tab");
  const before = app.count("text:Title");
  await app.press("label:Duplicate layer");
  expect(app.count("text:Title")).toBe(before + 2);
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 3")).toBe(1);
  expect(app.count("label:Select layer Text 1")).toBe(1);
  await app.press("label:Select layer Text 3");
  await app.press("label:Style tab");
  await app.press("label:Delete layer");
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 3")).toBe(0);
  expect(app.count("label:Select layer Text 1")).toBe(1);
  expect(app.count("text:Title")).toBe(3);
  await app.press("label:Project tab");
  expect(app.count("text:320 × 180")).toBe(1);
  expect(app.count("text:60 frames · 00:02.00")).toBe(1);
});

test("the timeline seeks from the ruler, the scrubber and the sequence bars", async () => {
  const app = await studio();
  const ruler = app.layout("id:ruler");
  expect(ruler).not.toBeNull();
  await app.press("id:ruler", { position: { x: Math.round((ruler!.width - SCROLLBAR_ROOM) * 0.5), y: 5 } });
  expect(text(app, "id:timecode")).toBe("00:01.00 · f 30 / 60");
  expect(app.shows("text:scene two")).toBe(true);
  await app.press("label:Sequence scene-two");
  expect(text(app, "id:timecode")).toBe("00:00.20 · f 20 / 60");
  await app.press("label:Jump to end");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
  await app.press("label:Next frame");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
  await dragSlider(app, "id:scrub", "Scrub the playhead", -1);
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  await app.press("label:Previous frame");
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  await app.press("label:Set in point at the playhead");
  await app.press("label:Jump to end");
  await app.press("label:Set out point at the playhead");
  await app.press("label:Clear in and out points");
  await app.press("label:Playback speed 2x");
  expect(app.accessibility("label:Playback speed 2x")?.selected).toBe(true);
  await app.press("label:Add a marker at the playhead");
  expect(app.count("id:marker-59")).toBe(1);
  await app.press("label:Jump to start");
  await app.press("id:marker-59");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
});

test("overlay layers paint over the composition and are selectable on the stage", async () => {
  const app = await studio();
  await app.press("label:100% zoom");
  await app.press("label:Add a text layer");
  await app.press("id:overlay-layer-1");
  expect(app.count("text:Text 1")).toBe(2);
  expect(app.value("id:inspector-text")).toBe("Title");
  await app.press("label:Add a shape layer");
  expect(app.shows("text:scene one 0")).toBe(true);
  expect(app.count("text:Shape 2")).toBe(2);
  expect(app.count("text:Text 1")).toBe(1);
  await dragSlider(app, "id:inspector-x", "X", 0.95);
  expect(Number(text(app, "id:x-value"))).toBeGreaterThan(280);
  await app.press("id:overlay-layer-1");
  expect(app.count("text:Text 1")).toBe(2);
  expect(app.count("text:Shape 2")).toBe(1);
  expect(app.count("id:handle-layer-1-nw")).toBe(1);
  expect(app.count("id:rotate-layer-1")).toBe(1);
});

test("a layer's edits repaint its overlay on the stage", async () => {
  const app = await studio();
  await app.press("label:Add a shape layer");
  expect(app.viewStyle("id:shape-layer-1")?.backgroundColor).toMatch(/^#86aaff/);
  await app.press("label:Color #f5b541");
  expect(app.viewStyle("id:shape-layer-1")?.backgroundColor).toMatch(/^#f5b541/);
  expect(Number(text(app, "id:x-value"))).toBe(115);
  await dragSlider(app, "id:inspector-x", "X", 0.1);
  expect(Number(text(app, "id:x-value"))).toBeGreaterThan(180);
  expect(Number(text(app, "id:x-value"))).toBeLessThan(320 - 90);
  await app.press("label:arrow shape");
  expect(app.accessibility("label:arrow shape")?.selected).toBe(true);
  expect(app.count("id:shape-layer-1")).toBe(0);
  await dragSlider(app, "id:inspector-opacity", "Opacity", -1);
  expect(text(app, "id:opacity-value")).toBe("0%");
  expect(app.count("id:overlay-layer-1"), "a layer at opacity 0 paints nothing, as the render does").toBe(0);
  await dragSlider(app, "id:inspector-opacity", "Opacity", 0.5);
  expect(Number(text(app, "id:opacity-value").replace("%", ""))).toBeGreaterThan(40);
  expect(app.count("id:overlay-layer-1")).toBe(1);
});

test("zoom presets and safe areas change the stage", async () => {
  const app = await studio();
  expect(app.layout("id:stage-frame")!.width).toBeGreaterThan(320);
  await app.press("label:100% zoom");
  expect(app.layout("id:stage-frame")!.width).toBe(320);
  await app.press("label:50% zoom");
  expect(app.layout("id:stage-frame")!.width).toBe(160);
  await app.press("label:Safe areas");
  expect(app.count("text:Title safe")).toBe(0);
  await app.press("label:Grid");
  expect(app.count("id:stage-grid")).toBe(1);
});

test("the top bar reports unsaved edits over an earlier save", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  expect(app.shows("text:Unsaved changes")).toBe(true);
  if (!(await onRealHost(app))) return;
  await app.press("label:Point the sidecar at a file");
  await app.press("label:Save the sidecar");
  await app.waitUntil(() => app.shows("text:Saved studio-save.studio.json"), { timeout: 5000 });
  await app.press("label:Add a shape layer");
  expect([app.shows("text:Unsaved changes"), app.shows("text:Saved studio-save.studio.json")]).toEqual([true, false]);
  await app.press("label:Remove the sidecar");
});

test("while the sidecar's first read is pending, Save and Export MP4 are off in the top bar and on the Project tab, the status says it is loading, and nothing is written until the read settles", async () => {
  const app = await open("./pending.tsx", { width: 1175, height: 800, platform: "macos" });
  expect([text(app, "id:pending-load"), text(app, "id:pending-writes"), text(app, "id:save-status"), app.shows("text:No sidecar yet")]).toEqual(["idle", "0", "Loading scene.studio.json…", false]);
  expect([app.enabled("id:top-save"), app.enabled("label:Copy the overlay as TSX")]).toEqual([false, true]);
  await app.keyboard.press("mod+s");
  expect([text(app, "id:pending-writes"), text(app, "id:save-status")]).toEqual(["0", "Not saved: the sidecar is still loading"]);
  await app.press("label:Project tab");
  expect([app.enabled("id:project-save"), app.enabled("id:project-export"), app.enabled("id:project-copy"), app.shows("text:Loading…"), app.shows("text:No sidecar yet"), app.shows("text:Not loaded")]).toEqual([false, false, true, true, false, false]);
  await app.press("id:project-copy");
  expect(app.texts().filter((t) => t.startsWith("Copied ")).length).toBe(1);
  await app.press("label:Settle the sidecar read");
  await app.waitUntil(() => text(app, "id:pending-load") === "loaded", { timeout: 5000 });
  expect([text(app, "id:pending-layers"), text(app, "id:pending-markers"), text(app, "id:pending-writes"), text(app, "id:save-status"), app.shows("text:Loading…"), app.shows("text:No sidecar yet")]).toEqual(["original", "Keep me", "0", "Loaded scene.studio.json", false, false]);
  expect([app.enabled("id:top-save"), app.enabled("id:project-save"), app.enabled("id:project-export")]).toEqual([true, true, true]);
  await app.press("label:Add a text layer");
  expect([text(app, "id:pending-layers"), text(app, "id:save-status")]).toEqual(["original,layer-1", "Unsaved changes"]);
  await app.press("label:Project tab");
  await app.press("id:project-save");
  await app.waitUntil(() => text(app, "id:pending-writes") === "1", { timeout: 5000 });
  expect([text(app, "id:pending-written"), text(app, "id:save-status"), app.shows("text:Saved")]).toEqual(["original,layer-1", "Saved scene.studio.json", true]);
});

const EXCEPT = "Saved scene.studio.json, except the changes made while it was saving";
const PLAIN = "Saved scene.studio.json";

async function saving(): Promise<App> {
  const app = await open("./saving.tsx", { width: 1175, height: 800, platform: "macos" });
  await app.waitUntil(() => text(app, "id:saving-load") === "loaded", { timeout: 5000 });
  await app.press("label:Project tab");
  return app;
}

async function addLayer(app: App, label: string): Promise<void> {
  await app.press(label);
  await app.press("label:Project tab");
}

async function heldSave(app: App): Promise<void> {
  await app.press("id:top-save");
  await app.waitUntil(() => text(app, "id:saving-held") === "1", { timeout: 5000 });
}

async function released(app: App, landed: string): Promise<void> {
  await app.press("label:Release the held write");
  await app.waitUntil(() => text(app, "id:saving-landed") === landed && text(app, "id:saving-held") === "0", { timeout: 5000 });
}

const verdict = (app: App): string[] => [text(app, "id:save-status"), text(app, "id:project-status")];
const controls = (app: App): boolean[] => [app.enabled("id:top-save"), app.enabled("id:project-save"), app.enabled("id:project-export")];
const UNSAVED = ["Unsaved changes", "Unsaved changes"];

test("an undo during a Save is judged against the file: both status lines say the window differs from it until a Save writes the window, and an undo back to the file, a redo and a later edit move them together", async () => {
  const app = await saving();
  expect([verdict(app), text(app, "id:saving-layers")]).toEqual([["Loaded scene.studio.json", "Saved"], "original"]);
  await addLayer(app, "label:Add a text layer");
  expect(verdict(app)).toEqual(UNSAVED);
  await heldSave(app);
  expect(verdict(app)).toEqual(["Saving…", "Unsaved changes"]);
  await app.keyboard.press("mod+z");
  expect(text(app, "id:saving-layers")).toBe("original");
  await released(app, "1");
  expect([text(app, "id:saving-written"), text(app, "id:saving-layers"), text(app, "id:saving-dirty"), verdict(app)], "the file holds the undone layer").toEqual(["original,layer-1", "original", "true", [EXCEPT, "Unsaved changes"]]);
  await heldSave(app);
  await released(app, "2");
  expect([text(app, "id:saving-written"), verdict(app)], "the next Save writes the window").toEqual(["original", [PLAIN, "Saved"]]);
  await addLayer(app, "label:Add a text layer");
  await heldSave(app);
  await addLayer(app, "label:Add a shape layer");
  await released(app, "3");
  expect([text(app, "id:saving-written"), text(app, "id:saving-layers"), verdict(app)], "an edit during the Save").toEqual(["original,layer-2", "original,layer-2,layer-3", [EXCEPT, "Unsaved changes"]]);
  await app.keyboard.press("mod+z");
  expect(verdict(app), "an undo back to the file's content").toEqual([PLAIN, "Saved"]);
  await app.keyboard.press("mod+shift+z");
  expect(verdict(app), "a redo").toEqual(UNSAVED);
  await app.keyboard.press("mod+z");
  expect(verdict(app)).toEqual([PLAIN, "Saved"]);
  await addLayer(app, "label:Add a shape layer");
  expect([verdict(app), text(app, "id:saving-written")], "a later edit").toEqual([UNSAVED, "original,layer-2"]);
});

test("while a Save is in flight Save, Cmd+S and Export MP4 are off and one write is pending; once it lands they are back on, and Export waits for the write in flight, then writes and renders once", async () => {
  const app = await saving();
  await addLayer(app, "label:Add a text layer");
  await heldSave(app);
  expect([text(app, "id:save-status"), controls(app), app.enabled("id:project-copy")]).toEqual(["Saving…", [false, false, false], true]);
  await app.keyboard.press("mod+s");
  await addLayer(app, "label:Add a shape layer");
  await app.keyboard.press("mod+s");
  await app.wait(100);
  expect([text(app, "id:saving-held"), text(app, "id:saving-landed"), text(app, "id:saving-mp4")]).toEqual(["1", "0", "idle"]);
  await released(app, "1");
  expect([text(app, "id:saving-written"), verdict(app), controls(app)]).toEqual(["original,layer-1", [EXCEPT, "Unsaved changes"], [true, true, true]]);
  await app.press("id:project-export");
  await app.waitUntil(() => text(app, "id:saving-held") === "1", { timeout: 5000 });
  expect([controls(app), text(app, "id:saving-mp4"), text(app, "id:saving-renders")], "Export's own Save is in flight").toEqual([[false, false, false], "idle", "0"]);
  await app.keyboard.press("mod+s");
  await app.wait(100);
  expect([text(app, "id:saving-held"), text(app, "id:saving-renders")]).toEqual(["1", "0"]);
  await released(app, "2");
  expect([text(app, "id:saving-written"), verdict(app), text(app, "id:saving-renders")]).toEqual(["original,layer-1,layer-2", [PLAIN, "Saved"], "1"]);
  await app.waitUntil(() => text(app, "id:saving-renders") === "1" && text(app, "id:saving-mp4") !== "rendering", { timeout: 5000 });
  expect([text(app, "id:saving-mp4"), text(app, "id:saving-landed"), controls(app)]).toEqual(["error", "2", [true, true, true]]);
  await heldSave(app);
  const refused = await app.press("id:project-export").then(
    () => "pressed",
    (error: unknown) => (error instanceof Error ? error.message : String(error)),
  );
  expect([refused.includes("`id:project-export` is disabled"), text(app, "id:saving-held"), text(app, "id:saving-renders"), text(app, "id:saving-landed")], "Export pressed during a Save").toEqual([true, "1", "1", "2"]);
  await released(app, "3");
  expect([text(app, "id:saving-renders"), text(app, "id:saving-landed"), text(app, "id:saving-mp4")]).toEqual(["1", "3", "error"]);
});

test("saveStatusText orders saving, save errors, load errors, loading, saved but overtaken, dirty, saved, loaded and missing", () => {
  const store = (patch: Partial<Record<"saveStatus" | "saveError" | "editedWhileSaving" | "loadStatus" | "loadError" | "dirty" | "sidecarPath", () => unknown>>): StudioStore =>
    ({ saveStatus: () => "idle", saveError: () => null, editedWhileSaving: () => false, loadStatus: () => "missing", loadError: () => null, dirty: () => false, sidecarPath: () => "/tmp/reel.studio.json", ...patch }) as unknown as StudioStore;
  expect(saveStatusText(store({ saveStatus: () => "saved", loadStatus: () => "loaded", dirty: () => true }))).toEqual({ text: "Unsaved changes", color: INK.amber });
  expect(saveStatusText(store({ saveStatus: () => "saved", loadStatus: () => "loaded", dirty: () => true, editedWhileSaving: () => true }))).toEqual({ text: "Saved reel.studio.json, except the changes made while it was saving", color: INK.amber });
  expect(saveStatusText(store({ saveStatus: () => "saved", loadStatus: () => "loaded", dirty: () => false, editedWhileSaving: () => true }))).toEqual({ text: "Saved reel.studio.json", color: INK.emerald });
  expect(saveStatusText(store({ saveStatus: () => "saved", loadStatus: () => "loaded" }))).toEqual({ text: "Saved reel.studio.json", color: INK.emerald });
  expect(saveStatusText(store({ saveStatus: () => "saving", loadStatus: () => "loaded", dirty: () => true, editedWhileSaving: () => true }))).toEqual({ text: "Saving…", color: INK.muted });
  expect(saveStatusText(store({ saveStatus: () => "error", saveError: () => "disk full", dirty: () => true }))).toEqual({ text: "Not saved: disk full", color: INK.rose });
  expect(saveStatusText(store({ loadStatus: () => "error", loadError: () => "bad json", dirty: () => true }))).toEqual({ text: "Not loaded: bad json. The file was left unchanged; Save and Export are off until it loads.", color: INK.rose });
  expect(saveStatusText(store({ loadStatus: () => "error", loadError: () => "bad json", saveStatus: () => "error", saveError: () => "the sidecar could not be loaded, so it was left unchanged (bad json)", dirty: () => true }))).toEqual({ text: "Not saved: the sidecar could not be loaded, so it was left unchanged (bad json)", color: INK.rose });
  expect(saveStatusText(store({ loadStatus: () => "missing" }))).toEqual({ text: "No sidecar yet", color: INK.faint });
  expect(saveStatusText(store({ loadStatus: () => "loaded" }))).toEqual({ text: "Loaded reel.studio.json", color: INK.muted });
  expect(saveStatusText(store({ loadStatus: () => "idle", dirty: () => true }))).toEqual({ text: "Loading reel.studio.json…", color: INK.muted });
  expect(saveStatusText(store({ loadStatus: () => "idle", saveStatus: () => "error", saveError: () => "the sidecar is still loading" }))).toEqual({ text: "Not saved: the sidecar is still loading", color: INK.rose });
  expect(saveStatusText(store({}))).toEqual({ text: "No sidecar yet", color: INK.faint });
});

test("an ellipse, triangle or star remounts its canvas when its fill or stroke changes", async () => {
  const app = await studio();
  await app.press("label:Add a shape layer");
  expect(app.count("id:shape-layer-1")).toBe(1);
  await app.press("label:ellipse shape");
  expect([app.count("id:shape-layer-1"), app.count(`id:${mount("ellipse", "#86aaff")}`)]).toEqual([0, 1]);
  await app.press("label:Color #34d399");
  expect(app.shows("text:#34D399")).toBe(true);
  expect([app.count(`id:${mount("ellipse", "#34d399")}`), app.count(`id:${mount("ellipse", "#86aaff")}`)]).toEqual([1, 0]);
  await app.press("label:triangle shape");
  await app.press("label:Color #f5b541");
  expect([app.count(`id:${mount("triangle", "#f5b541")}`), app.count(`id:${mount("ellipse", "#34d399")}`)]).toEqual([1, 0]);
  await app.press("label:star shape");
  await app.press("label:Color #a78bfa");
  expect([app.count(`id:${mount("star", "#a78bfa")}`), app.count(`id:${mount("triangle", "#f5b541")}`)]).toEqual([1, 0]);
  await dragSlider(app, "id:inspector-stroke", "Stroke width", 0.25);
  const stroke = Number(text(app, "id:stroke-value"));
  expect(stroke).toBeGreaterThan(0);
  expect([app.count(`id:${mount("star", "#a78bfa", stroke)}`), app.count(`id:${mount("star", "#a78bfa")}`)]).toEqual([1, 0]);
  await app.press("label:Shape filled");
  expect([app.count(`id:${mount("star", null, stroke)}`), app.count(`id:${mount("star", "#a78bfa", stroke)}`)]).toEqual([1, 0]);
});

test("a click on one layer of a multi-selection selects only it", async () => {
  const app = await studio();
  await app.press("label:100% zoom");
  await app.press("label:Add a shape layer");
  await app.press("label:Add a text layer");
  await app.keyboard.press("mod+a");
  expect(app.count("text:2 layers selected")).toBe(1);
  const stage = app.layout("id:stage")!;
  const frame = app.layout("id:stage-frame")!;
  await app.press("id:stage", { position: { x: Math.round(frame.x - stage.x + 160), y: Math.round(frame.y - stage.y + 115) } });
  expect([app.count("text:2 layers selected"), app.value("id:inspector-name"), app.count("id:handle-layer-1-nw"), app.count("id:handle-layer-2-nw")]).toEqual([0, "Shape 1", 1, 0]);
});

test("the dock keeps the timecode inside the window at 1175 and 960 wide", async () => {
  for (const width of [1175, 960]) {
    const app = await open("./studio.tsx", { width, height: 800, platform: "macos" });
    expect([app.count("label:Mute sound"), app.count("label:Unmute sound")], `${width}: the fixture has no audio`).toEqual([0, 0]);
    const transport = app.layout("id:transport")!;
    const timecode = app.layout("id:timecode")!;
    expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
    expect(timecode.x + timecode.width, `${width} wide`).toBeLessThanOrEqual(width - 12);
    expect(timecode.x + timecode.width, `${width}: flush with the dock's content`).toBeLessThanOrEqual(transport.x + transport.width);
    expect(timecode.x + AUDIO_ROW_WIDTH, `${width}: room for the sound controls`).toBeLessThanOrEqual(transport.x + transport.width);
    expect([timecode.hidden, timecode.clipped]).toEqual([false, false]);
  }
});

test("the Add strip leaves the save status room for a loaded file name at 1280, 1015 and 960 wide", async () => {
  for (const width of [1280, 1015, 960]) {
    const app = await open("./studio.tsx", { width, height: 800, platform: "macos" });
    const strip = app.layout("id:add-strip")!;
    const status = app.layout("id:save-status")!;
    expect([strip.hidden, strip.clipped, status.hidden, status.clipped]).toEqual([false, false, false, false]);
    expect(strip.x + strip.width, `${width}: the strip ends before the status`).toBeLessThan(status.x);
    expect(status.x + status.width, `${width}: the status ends inside the window`).toBeLessThanOrEqual(width - 12);
    expect(width - 12 - (strip.x + strip.width), `${width}: room for a loaded file name`).toBeGreaterThanOrEqual(128);
  }
});

test("escape closes the shortcuts modal and keeps the selection", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  expect([app.value("id:inspector-name"), app.accessibility("label:Select tool")?.selected]).toEqual(["Text 1", true]);
  await app.keyboard.press("shift+/");
  expect(app.count("id:shortcuts-modal")).toBe(1);
  await app.keyboard.press("escape");
  expect([app.count("id:shortcuts-modal"), app.value("id:inspector-name"), app.accessibility("label:Select tool")?.selected]).toEqual([0, "Text 1", true]);
});

test("mod+shift+k splits the selected clip at the playhead, and does nothing on a clip's edge", async () => {
  const app = await studio();
  await seekFrame(app, 10);
  await app.press("label:Add a text layer");
  await app.keyboard.press("mod+shift+k");
  expect([app.count("id:clip-layer-1"), app.count("id:clip-layer-2")], "the playhead is on the clip's first frame").toEqual([1, 0]);
  await seekFrame(app, 30);
  await app.keyboard.press("mod+shift+k");
  expect([app.count("id:clip-layer-1"), app.count("id:clip-layer-2"), app.value("id:inspector-name"), app.enabled("label:Undo the last edit")]).toEqual([1, 1, "Text 2", true]);
  await app.press("label:Undo the last edit");
  expect(app.count("id:clip-layer-2")).toBe(0);
});

test("the shortcuts overlay lists every binding once, in its four groups", () => {
  const listed = SHORTCUT_HELP.flatMap((group) => group.entries).flatMap((entry) => entry.keys);
  expect(SHORTCUT_HELP.map((group) => group.title)).toEqual(["Tools", "Playback", "Editing", "View"]);
  expect([...listed].sort(), "every binding is listed and every listed key is bound").toEqual(boundShortcuts().sort());
  expect(new Set(listed).size).toBe(listed.length);
  expect(SHORTCUT_HELP.flatMap((group) => group.entries).find((entry) => entry.text === "Split at playhead")?.keys).toEqual(["mod+shift+k"]);
  expect(SHORTCUT_HELP.flatMap((group) => group.entries).find((entry) => entry.text === "⌥-click a marker: delete it")?.keys).toEqual([]);
  expect(SHORTCUT_HELP.flatMap((group) => group.entries).find((entry) => entry.keys.includes("m"))?.text).toBe("Marker at the playhead (toggles)");
});

test("the shortcuts overlay names the tabs as the sidebar does: Style to Project, never Inspector", async () => {
  const app = await studio();
  await app.keyboard.press("shift+/");
  expect(app.count("id:shortcuts-modal")).toBe(1);
  const texts = app.texts();
  expect([texts.includes("Style to Project"), texts.some((t) => t.startsWith("Inspector to"))]).toEqual([true, false]);
  for (const tab of ["Style", "Motion", "Layers", "Project"]) expect(app.count(`label:${tab} tab`), tab).toBe(1);
});
