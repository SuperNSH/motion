import { expect, open, test, type App } from "nsh/test";

async function studio(): Promise<App> {
  return open("./studio.tsx", { width: 1175, height: 800, platform: "macos" });
}

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";

async function dragSlider(app: App, track: string, label: string, fraction: number): Promise<void> {
  const box = app.layout(track);
  expect(box).not.toBeNull();
  await app.drag(`label:${label}`, { x: Math.round((box?.width ?? 0) * fraction) });
}

test("the studio window shows the live stage, the dock and the sidebar", async () => {
  const app = await studio();
  expect(app.shows("text:scene one 0")).toBe(true);
  expect(app.shows("text:scene two")).toBe(false);
  expect(app.shows("text:NSH Studio")).toBe(true);
  for (const label of ["Fit zoom", "50% zoom", "100% zoom", "Add a text layer", "Add a shape layer", "Safe areas"]) {
    expect(app.count(`label:${label}`)).toBe(1);
  }
  for (const tab of ["Inspector tab", "Layers tab", "Composition tab"]) expect(app.count(`label:${tab}`)).toBe(1);
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  expect(app.shows("text:Composition")).toBe(true);
  expect(app.count("label:Sequence scene-two")).toBe(1);
  expect(app.shows("text:Select a layer to edit it")).toBe(true);
  expect(app.count("text:Title safe")).toBe(1);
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
  await dragSlider(app, "id:inspector-x", "X", 0.4);
  expect(Number(text(app, "id:x-value"))).toBeGreaterThanOrEqual(150);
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
  expect(app.shows("text:#4F8CFF")).toBe(true);
  await app.press("label:Color #f5b541");
  expect(app.shows("text:#F5B541")).toBe(true);
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 1")).toBe(1);
  expect(app.count("label:Select layer Shape 2")).toBe(1);
  await app.press("label:Select layer Text 1");
  await app.press("label:Inspector tab");
  expect(app.value("id:inspector-text")).toBe("Title");
  await app.press("label:Layers tab");
  await app.press("label:Visibility of Text 1");
  expect(app.count("text:Title")).toBe(1);
  await app.press("label:Visibility of Text 1");
  expect(app.count("text:Title")).toBe(2);
  await app.press("label:Inspector tab");
  expect(app.accessibility("label:Safe areas")?.checked, "the safe-areas switch is on").toBe("true");
  await app.press("label:Safe areas");
  expect(app.accessibility("label:Safe areas")?.checked).toBe("false");
  await app.press("label:Layers tab");
  await app.press("label:Select layer Text 1");
  await app.press("label:Inspector tab");
  await app.press("label:Duplicate layer");
  expect(app.count("text:Title")).toBe(6);
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 3")).toBe(1);
  expect(app.count("label:Select layer Text 1")).toBe(1);
  await app.press("label:Inspector tab");
  await app.press("label:Delete layer");
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Text 3")).toBe(0);
  expect(app.count("label:Select layer Text 1")).toBe(1);
  expect(app.count("text:Title")).toBe(2);
  await app.press("label:Composition tab");
  expect(app.count("text:320 × 180")).toBe(1);
  expect(app.count("text:60 frames · 00:02.00")).toBe(1);
});

test("the timeline seeks from the ruler, the scrubber and the sequence bars", async () => {
  const app = await studio();
  const ruler = app.layout("id:ruler");
  expect(ruler).not.toBeNull();
  await app.press("id:ruler", { position: { x: Math.round(ruler!.width * 0.5), y: 5 } });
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
});

test("overlay layers paint over the composition and are selectable on the stage", async () => {
  const app = await studio();
  await app.press("label:Add a text layer");
  await app.press("label:Add a shape layer");
  expect(app.shows("text:scene one 0")).toBe(true);
  expect(app.count("text:Shape 2")).toBe(2);
  expect(app.count("text:Text 1")).toBe(1);
  await app.press("label:Overlay Text 1", { position: { x: 8, y: 4 } });
  expect(app.count("text:Text 1")).toBe(2);
  expect(app.count("text:Shape 2")).toBe(1);
  expect(app.value("id:inspector-text")).toBe("Title");
  await app.press("label:Overlay Shape 2");
  expect(app.count("text:Shape 2")).toBe(2);
  expect(app.count("text:Text 1")).toBe(1);
});

test("a layer's edits repaint its overlay on the stage", async () => {
  const app = await studio();
  await app.press("label:Add a shape layer");
  expect(app.viewStyle("id:shape-layer-1")?.backgroundColor).toMatch(/^#4f8cff/);
  await app.press("label:Color #f5b541");
  expect(app.viewStyle("id:shape-layer-1")?.backgroundColor).toMatch(/^#f5b541/);
  expect(Number(text(app, "id:x-value"))).toBe(115);
  await dragSlider(app, "id:inspector-x", "X", 0.3);
  expect(Number(text(app, "id:x-value"))).toBeGreaterThan(180);
  await app.press("label:star shape");
  expect(app.accessibility("label:star shape")?.pressed).toBe("true");
  await dragSlider(app, "id:inspector-opacity", "Opacity", -1);
  expect(app.viewStyle("label:Overlay Shape 1")?.effectiveOpacity).toBe(0);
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
});
