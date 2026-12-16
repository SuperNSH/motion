import { expect, open, test, type App } from "nsh/test";
const SCROLLBAR_ROOM = 8;
import { saveStatusText } from "../../../../tsx/native-studio.tsx";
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
  for (const tab of ["Inspector tab", "Animate tab", "Layers tab", "Project tab"]) expect(app.count(`label:${tab}`)).toBe(1);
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
  expect(app.count("text:Title")).toBe(4);
  expect(app.count("label:Layer Text 1")).toBe(1);
  expect(text(app, "id:start-value")).toBe("59");
  expect(text(app, "id:duration-value")).toBe("1");
  expect(app.value("id:inspector-text")).toBe("Title");
  expect(app.enabled("label:Undo the last edit")).toBe(true);
  expect(app.shows("text:Unsaved changes")).toBe(true);
  await app.press("label:Jump to start");
  expect(app.count("text:Title")).toBe(3);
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
  expect(text(app, "id:opacity-value")).toBe("0.00");
  await app.press("label:Layer visible");
  expect(app.count("text:Hello studio")).toBe(2);
});

test("layers can be picked in the Layers tab, hidden, duplicated and deleted", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  await app.press("label:Add a shape layer");
  expect(app.count("text:Title")).toBe(2);
  expect(app.count("text:rect")).toBe(2);
  expect(app.shows("text:#86AAFF")).toBe(true);
  await app.press("label:Color #f5b541");
  expect(app.shows("text:#F5B541")).toBe(true);
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 1")).toBe(1);
  expect(app.count("label:Select layer Shape 2")).toBe(1);
  await app.press("label:Select layer Text 1");
  await app.press("label:Inspector tab");
  expect(app.value("id:inspector-text")).toBe("Title");
  await app.press("label:Layers tab");
  await app.press("id:layer-eye-layer-1");
  expect(app.count("text:Title")).toBe(1);
  await app.press("id:layer-eye-layer-1");
  expect(app.count("text:Title")).toBe(2);
  await app.press("label:Inspector tab");
  await app.press("label:Safe areas");
  expect(app.accessibility("label:Safe areas")?.selected).not.toBe(true);
  expect(app.count("text:Title safe")).toBe(0);
  await app.press("label:Safe areas");
  await app.press("label:Layers tab");
  await app.press("label:Select layer Text 1");
  await app.press("label:Inspector tab");
  const before = app.count("text:Title");
  await app.press("label:Duplicate layer");
  expect(app.count("text:Title")).toBe(before + 2);
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 3")).toBe(1);
  expect(app.count("label:Select layer Text 1")).toBe(1);
  await app.press("label:Select layer Text 3");
  await app.press("label:Inspector tab");
  await app.press("label:Delete layer");
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 3")).toBe(0);
  expect(app.count("label:Select layer Text 1")).toBe(1);
  expect(app.count("text:Title")).toBe(2);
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
  expect(text(app, "id:opacity-value")).toBe("0.00");
  expect(app.count("id:overlay-layer-1"), "a layer at opacity 0 paints nothing, as the render does").toBe(0);
  await dragSlider(app, "id:inspector-opacity", "Opacity", 0.5);
  expect(Number(text(app, "id:opacity-value"))).toBeGreaterThan(0.4);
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

test("saveStatusText orders saving, save errors, load errors, dirty, saved, loaded and idle", () => {
  const store = (patch: Partial<Record<"saveStatus" | "saveError" | "loadStatus" | "loadError" | "dirty" | "sidecarPath", () => unknown>>): StudioStore =>
    ({ saveStatus: () => "idle", saveError: () => null, loadStatus: () => "idle", loadError: () => null, dirty: () => false, sidecarPath: () => "/tmp/reel.studio.json", ...patch }) as unknown as StudioStore;
  expect(saveStatusText(store({ saveStatus: () => "saved", loadStatus: () => "loaded", dirty: () => true }))).toEqual({ text: "Unsaved changes", color: INK.amber });
  expect(saveStatusText(store({ saveStatus: () => "saved", loadStatus: () => "loaded" }))).toEqual({ text: "Saved reel.studio.json", color: INK.emerald });
  expect(saveStatusText(store({ saveStatus: () => "saving", dirty: () => true }))).toEqual({ text: "Saving…", color: INK.muted });
  expect(saveStatusText(store({ saveStatus: () => "error", saveError: () => "disk full", dirty: () => true }))).toEqual({ text: "Not saved: disk full", color: INK.rose });
  expect(saveStatusText(store({ loadStatus: () => "error", loadError: () => "bad json", dirty: () => true }))).toEqual({ text: "Not loaded: bad json", color: INK.rose });
  expect(saveStatusText(store({ loadStatus: () => "loaded" }))).toEqual({ text: "Loaded reel.studio.json", color: INK.muted });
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
  await dragSlider(app, "id:inspector-stroke", "Stroke", 0.25);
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

test("escape closes the shortcuts modal and keeps the selection", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  expect([app.value("id:inspector-name"), app.accessibility("label:Select tool")?.selected]).toEqual(["Text 1", true]);
  await app.keyboard.press("shift+/");
  expect(app.count("id:shortcuts-modal")).toBe(1);
  await app.keyboard.press("escape");
  expect([app.count("id:shortcuts-modal"), app.value("id:inspector-name"), app.accessibility("label:Select tool")?.selected]).toEqual([0, "Text 1", true]);
});
