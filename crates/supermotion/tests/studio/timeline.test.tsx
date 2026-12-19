import { expect, open, test, type App } from "nsh/test";
import { rulerLabels, rulerMinorTicks } from "../../../../tsx/native-studio-timeline.tsx";
const SCROLLBAR_ROOM = 8;

async function timeline(): Promise<App> {
  return open("./timeline.tsx", { width: 1175, height: 860, platform: "macos" });
}

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";
const layer = (app: App, id: string): string[] => text(app, `id:harness-layer-${id}`).split(" | ");
const from = (app: App, id: string): number => Number(layer(app, id)[0].split(",")[0]);
const span = (app: App, id: string): number => Number(layer(app, id)[0].split(",")[1]);
const near = (a: number, b: number): boolean => Math.abs(a - b) < 2;
const has = (app: App, id: string, needle: string): boolean => text(app, `id:harness-layer-${id}`).includes(needle);

async function shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

async function dragSlider(app: App, track: string, label: string, fraction: number): Promise<void> {
  const box = app.layout(track);
  expect(box).not.toBeNull();
  await app.drag(`label:${label}`, { x: Math.round((box?.width ?? 0) * fraction) });
}

test("the transport seeks, steps, plays, loops, rates and marks the timeline", async () => {
  const app = await timeline();
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  for (const label of [
    "Jump to start", "Previous frame", "Play", "Next frame", "Jump to end", "Loop playback",
    "Playback speed 0.25x", "Playback speed 0.5x", "Playback speed 1x", "Playback speed 2x",
    "Set in point at the playhead", "Set out point at the playhead", "Add a marker at the playhead", "Split at playhead",
    "Fit the timeline", "Timeline zoom",
  ]) {
    expect(app.count(`label:${label}`), label).toBe(1);
  }
  expect(app.count("label:Clear in and out points")).toBe(0);
  await app.press("label:Jump to end");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
  await app.press("label:Next frame");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
  await app.press("label:Previous frame");
  expect(text(app, "id:timecode")).toBe("00:01.28 · f 58 / 60");
  await app.press("label:Jump to start");
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  await app.press("label:Loop playback");
  expect(app.accessibility("label:Loop playback")?.selected).toBe(true);
  await app.press("label:Play");
  expect([text(app, "id:harness-playing"), app.count("label:Pause"), app.accessibility("label:Pause")?.selected]).toEqual(["true", 1, true]);
  await app.press("label:Pause");
  expect([text(app, "id:harness-playing"), app.count("label:Play")]).toEqual(["false", 1]);
  expect(app.accessibility("label:Play")?.selected).not.toBe(true);
  await app.press("label:Playback speed 2x");
  expect(app.accessibility("label:Playback speed 2x")?.selected).toBe(true);
  expect(app.accessibility("label:Playback speed 1x")?.selected).not.toBe(true);
  await app.press("label:Seek 30");
  await app.press("label:Set in point at the playhead");
  expect([text(app, "id:harness-in"), app.accessibility("label:Set in point at the playhead")?.selected]).toEqual(["30", true]);
  await app.press("label:Seek 40");
  await app.press("label:Set out point at the playhead");
  expect(text(app, "id:harness-out")).toBe("40");
  expect(app.count("label:Clear in and out points")).toBe(1);
  await app.press("label:Add a marker at the playhead");
  expect(text(app, "id:harness-markers")).toBe("40");
  await shot(app, "timeline");
  await app.press("label:Clear in and out points");
  expect([text(app, "id:harness-in"), text(app, "id:harness-out"), app.count("label:Clear in and out points")]).toEqual(["", "", 0]);
});

test("the ruler seeks on a press and on a drag, and the scrubber scrubs", async () => {
  const app = await timeline();
  const ruler = app.layout("id:ruler");
  expect(ruler).not.toBeNull();
  await app.press("id:ruler", { position: { x: Math.round((ruler!.width - SCROLLBAR_ROOM) * 0.5), y: 5 } });
  expect(text(app, "id:timecode")).toBe("00:01.00 · f 30 / 60");
  const playhead = app.layout("id:playhead");
  expect(near(playhead!.x, ruler!.x + (ruler!.width - SCROLLBAR_ROOM) / 2)).toBe(true);
  expect([playhead!.width, app.viewStyle("id:playhead")?.backgroundColor?.toLowerCase().startsWith("#4f8cff")]).toEqual([1, true]);
  const head = app.layout("id:playhead-head")!;
  expect([head.width, head.height, near(head.x + 3.5, playhead!.x), head.y]).toEqual([7, 7, true, playhead!.y]);
  await app.press("label:Jump to end");
  expect(text(app, "id:timecode")).toBe("00:01.29 · f 59 / 60");
  await dragSlider(app, "id:scrub", "Scrub the playhead", -1);
  expect(text(app, "id:timecode")).toBe("00:00.00 · f 0 / 60");
  await app.press("id:ruler", { position: { x: Math.round((ruler!.width - SCROLLBAR_ROOM) * 0.25), y: 5 } });
  expect(text(app, "id:harness-frame")).toBe("15");
  await app.drag("id:ruler", { x: 200 });
  expect(Number(text(app, "id:harness-frame"))).toBe(30 + Math.round((200 / (ruler!.width - SCROLLBAR_ROOM)) * 60));
});

test("the composition and sequence rows show, and a sequence bar seeks to its start", async () => {
  const app = await timeline();
  expect(app.shows("text:Composition")).toBe(true);
  expect(app.shows("text:main · 60 frames")).toBe(true);
  expect(app.shows("text:scene-two")).toBe(true);
  expect(app.count("label:Sequence scene-two")).toBe(1);
  const ruler = app.layout("id:ruler")!;
  const bar = app.layout("label:Sequence scene-two")!;
  expect(near(bar.x, ruler.x + (ruler.width - SCROLLBAR_ROOM) / 3)).toBe(true);
  expect(near(bar.width, (ruler.width - SCROLLBAR_ROOM) / 3)).toBe(true);
  expect(near(app.layout("label:Composition track")!.width, (ruler.width - SCROLLBAR_ROOM))).toBe(true);
  await app.press("label:Sequence scene-two");
  expect(text(app, "id:timecode")).toBe("00:00.20 · f 20 / 60");
});

test("a layer clip spans its frames and moves, trims and undoes as one gesture", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["1", "layer-1"]);
  const ruler = app.layout("id:ruler")!;
  const full = app.layout("id:clip-layer-1")!;
  expect(near(full.x, ruler.x) && near(full.width, (ruler.width - SCROLLBAR_ROOM))).toBe(true);
  await app.press("label:Seek 30");
  await app.press("label:Add shape layer");
  const half = app.layout("id:clip-layer-2")!;
  expect(near(half.x, ruler.x + (ruler.width - SCROLLBAR_ROOM) / 2) && near(half.width, (ruler.width - SCROLLBAR_ROOM) / 2)).toBe(true);
  expect(layer(app, "2")[0].startsWith("30,30,")).toBe(true);
  const frames = (px: number): number => Math.round((px / (ruler.width - SCROLLBAR_ROOM)) * 60);
  await app.drag("id:clip-layer-2-end", { x: -200 });
  expect([from(app, "2"), span(app, "2")]).toEqual([30, 30 - frames(200)]);
  await app.drag("id:clip-layer-2", { x: 40 });
  expect([from(app, "2"), span(app, "2"), text(app, "id:harness-undo")]).toEqual([30 + frames(40), 30 - frames(200), "4"]);
  await app.drag("id:clip-layer-2-start", { x: 30 });
  const end = 30 + frames(40) + 30 - frames(200);
  expect([from(app, "2"), from(app, "2") + span(app, "2"), text(app, "id:harness-undo")]).toEqual([30 + frames(40) + frames(30), end, "5"]);
  await app.press("label:Undo");
  expect([from(app, "2"), span(app, "2")]).toEqual([30 + frames(40), 30 - frames(200)]);
  await app.drag("id:clip-layer-2", { x: -400 });
  expect([from(app, "2"), span(app, "2")]).toEqual([30 + frames(40) - frames(400), 30 - frames(200)]);
});

test("a clip that reaches the end of the composition is end-trimmable: the scrollbar thumb covers no part of the lane", async () => {
  const app = await timeline();
  await app.press("label:Add shape layer");
  const ruler = app.layout("id:ruler")!;
  const end = app.layout("id:clip-layer-1-end");
  expect(end).not.toBeNull();
  expect(near(end!.x + end!.width, ruler.x + ruler.width - SCROLLBAR_ROOM, 1.5)).toBe(true);
  const frames = (px: number): number => Math.round((px / (ruler.width - SCROLLBAR_ROOM)) * 60);
  await app.drag("id:clip-layer-1-end", { x: -120 });
  expect([from(app, "1"), span(app, "1")]).toEqual([0, 60 - frames(120)]);
  expect(text(app, "id:harness-selection")).toBe("layer-1");
});

test("the razor tool splits a clip at the press and selects the right half", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  await app.press("label:Razor tool");
  expect(text(app, "id:harness-tool")).toBe("razor");
  const clip = app.layout("id:clip-layer-1")!;
  await app.press("id:clip-layer-1", { position: { x: Math.round(clip.width / 3), y: 12 } });
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["2", "layer-2"]);
  expect([from(app, "1"), span(app, "1"), from(app, "2"), span(app, "2")]).toEqual([0, 20, 20, 40]);
  expect(app.count("id:clip-layer-1")).toBe(1);
  expect(app.count("id:clip-layer-2")).toBe(1);
});

test("the gutter toggles a layer's visibility and lock, and a locked clip refuses the razor", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  expect(layer(app, "1")).toContain("v:1");
  expect(layer(app, "1")).toContain("l:0");
  await app.press("label:Visibility of Text 1");
  expect(layer(app, "1")).toContain("v:0");
  expect(app.count("label:Lock Text 1")).toBe(1);
  await app.press("label:Lock Text 1");
  expect(layer(app, "1")).toContain("l:1");
  expect(app.count("label:Unlock Text 1")).toBe(1);
  await app.press("label:Razor tool");
  await app.press("id:clip-layer-1", { position: { x: 100, y: 12 } });
  expect(text(app, "id:harness-layers")).toBe("1");
  await app.press("label:Select tool");
  await app.drag("id:clip-layer-1", { x: 40 });
  expect(from(app, "1")).toBe(0);
});

test("markers show as flags that seek, and a deleted marker goes", async () => {
  const app = await timeline();
  await app.press("label:Seek 30");
  await app.press("label:Add a marker at the playhead");
  expect([text(app, "id:harness-markers"), app.count("id:marker-30")]).toEqual(["30", 1]);
  expect(app.accessibility("id:marker-30")?.label).toBe("Marker 30 Marker 1");
  const ruler = app.layout("id:ruler")!;
  expect(near(app.layout("id:marker-30")!.x + 4, ruler.x + (ruler.width - SCROLLBAR_ROOM) / 2)).toBe(true);
  await app.press("label:Jump to start");
  await app.press("id:marker-30");
  expect(text(app, "id:timecode")).toBe("00:01.00 · f 30 / 60");
  await app.press("label:Delete marker 30");
  expect([text(app, "id:harness-markers"), app.count("id:marker-30")]).toEqual(["", 0]);
});

test("the zoom slider zooms around the playhead, Fit resets, and the playhead stays in view", async () => {
  const app = await timeline();
  const ruler = app.layout("id:ruler")!;
  expect(near(app.layout("label:Composition track")!.width, (ruler.width - SCROLLBAR_ROOM))).toBe(true);
  await dragSlider(app, "id:timeline-zoom", "Timeline zoom", 1);
  const zoomed = app.layout("label:Composition track")!;
  expect(zoomed.width).toBeGreaterThan((ruler.width - SCROLLBAR_ROOM) * 5);
  await app.press("label:Add text layer");
  expect(app.layout("id:clip-layer-1")!.width).toBeGreaterThan((ruler.width - SCROLLBAR_ROOM) * 5);
  expect(near(app.layout("id:playhead")!.x, ruler.x)).toBe(true);
  await app.press("label:Jump to end");
  const playhead = app.layout("id:playhead")!;
  expect(playhead.x).toBeGreaterThan(ruler.x);
  expect(playhead.x + 1).toBeLessThan(ruler.x + (ruler.width - SCROLLBAR_ROOM));
  await app.press("label:Fit the timeline");
  const fit = app.layout("id:clip-layer-1")!;
  expect(near(fit.width, (ruler.width - SCROLLBAR_ROOM))).toBe(true);
  await app.press("label:Jump to start");
  expect(near(app.layout("id:playhead")!.x, ruler.x)).toBe(true);
});

test("transition and keyframe badges show on the clip", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  expect(app.accessibility("id:keyframes-layer-1")?.label).toBe("No keyframes on Text 1");
  expect(app.count("label:Transition in fade 10f")).toBe(0);
  await app.press("label:Add fade in");
  expect(layer(app, "1")).toContain("in:fade 10 easeOut");
  expect(app.count("label:Transition in fade 10f")).toBe(1);
  await app.press("label:Keyframe x");
  await app.press("label:Keyframe opacity");
  expect(layer(app, "1")).toContain("kf:x=1,y=0,scale=0,rotation=0,opacity=1");
  expect(app.accessibility("id:keyframes-layer-1")?.label).toBe("Keyframes of Text 1: x 1, opacity 1");
  const ruler = app.layout("id:ruler")!;
  const strip = app.layout("label:Transition in fade 10f")!;
  expect(near(strip.x, ruler.x) && near(strip.width, (10 / 60) * (ruler.width - SCROLLBAR_ROOM))).toBe(true);
});

test("the hand tool pans the view by dragging the ruler, and Fit brings it back", async () => {
  const app = await timeline();
  const ruler = app.layout("id:ruler")!;
  await dragSlider(app, "id:timeline-zoom", "Timeline zoom", 1);
  const zoomed = app.layout("label:Composition track")!;
  expect(near(zoomed.x, ruler.x) && zoomed.width > (ruler.width - SCROLLBAR_ROOM) * 5).toBe(true);
  await app.press("label:Hand tool");
  expect(text(app, "id:harness-tool")).toBe("hand");
  await app.drag("id:ruler", { x: -300 });
  const panned = app.layout("label:Composition track")!;
  expect(near(panned.x - ruler.x, -300)).toBe(true);
  expect(near(panned.width, zoomed.width)).toBe(true);
  expect(text(app, "id:harness-frame")).toBe("0");
  await app.press("label:Fit the timeline");
  const fit = app.layout("label:Composition track")!;
  expect(near(fit.x, ruler.x) && near(fit.width, (ruler.width - SCROLLBAR_ROOM))).toBe(true);
});

test("a split clip keeps its transition and keyframe badges", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  await app.press("label:Add fade in");
  await app.press("label:Keyframe x");
  await app.press("label:Razor tool");
  const clip = app.layout("id:clip-layer-1")!;
  await app.press("id:clip-layer-1", { position: { x: Math.round(clip.width / 2), y: 12 } });
  expect(text(app, "id:harness-layers")).toBe("2");
  await app.press("label:Select tool");
  await app.press("label:Add slide up out");
  expect([layer(app, "1"), layer(app, "2")].join("\n")).toContain("out:slideUp 8 easeIn");
  expect([app.count("label:Transition in fade 10f"), app.count("label:Transition out slideUp 8f"), app.count("id:keyframes-layer-1"), app.count("id:keyframes-layer-2")]).toEqual([1, 1, 1, 1]);
  expect(app.accessibility("id:keyframes-layer-1")?.label).toBe("Keyframes of Text 1: x 1");
  await shot(app, "timeline-split");
});

test("a lane's press, razor and trim only consider that row's clip, and the ruler seeks above clips", async () => {
  const app = await timeline();
  await app.press("label:Add sidecar stack");
  expect(text(app, "id:harness-names")).toBe("Title,Bar,Star,Arrow");
  const ruler = app.layout("id:ruler")!;
  const x = (frame: number): number => Math.round((frame / 60) * (ruler.width - SCROLLBAR_ROOM));
  const centre = (id: string): Promise<void> => app.press(`id:clip-${id}`, { position: { x: x(30), y: 12 } });
  await centre("layer-2");
  expect(text(app, "id:harness-selection")).toBe("layer-2");
  await centre("layer-3");
  expect(text(app, "id:harness-selection")).toBe("layer-3");
  await app.press("label:Razor tool");
  await centre("layer-1");
  expect([from(app, "1"), span(app, "1"), from(app, "5"), span(app, "5"), text(app, "id:harness-names"), text(app, "id:harness-selection")]).toEqual([0, 30, 30, 30, "Title,Title 2,Bar,Star,Arrow", "layer-5"]);
  expect([from(app, "4"), span(app, "4")]).toEqual([20, 20]);
  await app.press("label:Select tool");
  await app.drag("id:clip-layer-2-end", { x: -100 });
  const frames = (px: number): number => Math.round((px / (ruler.width - SCROLLBAR_ROOM)) * 60);
  expect([from(app, "2"), span(app, "2"), text(app, "id:harness-selection")]).toEqual([10, 40 - frames(100), "layer-2"]);
  expect([from(app, "1"), span(app, "1"), from(app, "3"), span(app, "3")]).toEqual([0, 30, 0, 60]);
  for (const y of [4, 10, 16, 19]) {
    await app.press("id:ruler", { position: { x: x(45), y } });
    expect([y, text(app, "id:harness-frame"), text(app, "id:harness-selection")]).toEqual([y, "45", "layer-2"]);
  }
  await shot(app, "lanes");
});

test("a locked clip can be selected in the timeline but not moved, and the Out button highlights", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  await app.press("label:Lock layer 1");
  await app.press("label:Clear selection");
  expect([layer(app, "1").includes("l:1"), text(app, "id:harness-selection")]).toEqual([true, ""]);
  await app.press("id:clip-layer-1", { position: { x: 100, y: 12 } });
  expect(text(app, "id:harness-selection")).toBe("layer-1");
  const undo = text(app, "id:harness-undo");
  await app.drag("id:clip-layer-1", { x: 40 });
  expect([from(app, "1"), text(app, "id:harness-undo")]).toEqual([0, undo]);
  await app.press("label:Seek 30");
  await app.press("label:Set out point at the playhead");
  expect([text(app, "id:harness-out"), app.accessibility("label:Set out point at the playhead")?.selected]).toEqual(["30", true]);
  await app.press("label:Clear marks");
  expect(app.accessibility("label:Set out point at the playhead")?.selected).not.toBe(true);
});

test("the timecode stays inside the dock at 1175 and 960 wide", async () => {
  for (const width of [1175, 960]) {
    const app = await open("./timeline.tsx", { width, height: 860, platform: "macos" });
    const transport = app.layout("id:transport")!;
    const timecode = app.layout("id:timecode")!;
    expect(timecode.x + timecode.width, `${width} wide`).toBeLessThanOrEqual(width - 13);
    expect(timecode.x + timecode.width, `${width}: flush with the transport`).toBeLessThanOrEqual(transport.x + transport.width);
    expect([timecode.hidden, timecode.clipped]).toEqual([false, false]);
  }
});

test("the transport is two rows: the buttons above, the zoom, Fit and the timecode below", async () => {
  const app = await timeline();
  const buttons = app.layout("id:transport-buttons")!;
  const options = app.layout("id:transport-options")!;
  const timecode = app.layout("id:timecode")!;
  expect([buttons.height, options.height, options.y - (buttons.y + buttons.height)]).toEqual([26, 26, 8]);
  for (const label of ["Jump to start", "Previous frame", "Play", "Next frame", "Jump to end", "Loop playback", "Playback speed 1x", "Set in point at the playhead", "Set out point at the playhead", "Add a marker at the playhead"]) {
    const at = app.layout(`label:${label}`)!;
    expect([at.y >= buttons.y - 1, at.y + at.height <= buttons.y + buttons.height + 1], label).toEqual([true, true]);
  }
  for (const selector of ["id:timeline-zoom", "label:Fit the timeline", "id:timecode"]) {
    const at = app.layout(selector)!;
    expect(at.y >= options.y - 1 && at.y + at.height <= options.y + options.height + 1, selector).toBe(true);
  }
  expect(timecode.x).toBeGreaterThan(app.layout("label:Fit the timeline")!.x + app.layout("label:Fit the timeline")!.width);
});

test("six track rows show in full, so no lane is cut at the dock's border", async () => {
  const app = await timeline();
  await app.press("label:Add sidecar stack");
  expect(text(app, "id:harness-names")).toBe("Title,Bar,Star,Arrow");
  for (const id of ["layer-1", "layer-2", "layer-3", "layer-4"]) {
    const lane = app.layout(`id:lane-${id}`)!;
    expect([lane.clipped, lane.height], id).toEqual([false, 24]);
  }
  expect(app.layout("id:lane-layer-4")!.y + 24).toBeLessThanOrEqual(app.layout("id:tracks")!.y + app.layout("id:tracks")!.height);
});

test("the ruler labels share the timecode's form, and a label that would overflow the lane is dropped", async () => {
  const app = await timeline();
  expect([text(app, "id:ruler-label-0"), text(app, "id:ruler-label-5"), text(app, "id:ruler-label-55")]).toEqual(["00:00.00", "00:00.05", "00:01.25"]);
  expect(text(app, "id:timecode").startsWith("00:00.")).toBe(true);
  expect(app.count("id:ruler-label-60")).toBe(0);
  expect(rulerLabels({ start: 0, span: 60 }, 1000, 5)).toEqual([0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55]);
  expect(rulerLabels({ start: 12, span: 20 }, 1000, 5)).toEqual([15, 20, 25, 30]);
  expect(rulerLabels({ start: 0, span: 60 }, 680, 5).at(-1), "the last label ends 56 pt before the lane's edge").toBe(55);
  expect(rulerLabels({ start: 0, span: 60 }, 660, 5).at(-1), "one point less and the label would clip").toBe(50);
});

test("the ruler shows a minor tick every frame once the lane shows 8 px per frame, never at a labelled frame", async () => {
  const app = await timeline();
  expect(app.count("id:ruler-tick-1")).toBe(1);
  expect(app.count("id:ruler-tick-59")).toBe(1);
  expect([app.count("id:ruler-tick-0"), app.count("id:ruler-tick-5"), app.count("id:ruler-tick-60")]).toEqual([0, 0, 0]);
  expect(rulerMinorTicks({ start: 0, span: 60 }, 480, [0, 5, 10]).slice(0, 6)).toEqual([1, 2, 3, 4, 6, 7]);
  expect(rulerMinorTicks({ start: 0, span: 60 }, 479, [0])).toEqual([]);
  expect(rulerMinorTicks({ start: 12.5, span: 10 }, 1000, [15, 20])).toEqual([13, 14, 16, 17, 18, 19, 21, 22]);
});

test("In and Out draw an amber range with end brackets along the ruler's bottom, and Clear removes it", async () => {
  const app = await timeline();
  expect(app.count("id:inout-range")).toBe(0);
  await app.press("label:Seek 30");
  await app.press("label:Set in point at the playhead");
  const ruler = app.layout("id:ruler")!;
  const lane = ruler.width - SCROLLBAR_ROOM;
  const alone = app.layout("id:inout-range")!;
  expect([near(alone.x, ruler.x + lane / 2), near(alone.x + alone.width, ruler.x + lane)], "an in point alone runs to the end").toEqual([true, true]);
  await app.press("label:Seek 40");
  await app.press("label:Set out point at the playhead");
  const range = app.layout("id:inout-range")!;
  expect([near(range.x, ruler.x + lane / 2), near(range.x + range.width, ruler.x + (lane * 40) / 60), range.height]).toEqual([true, true, 3]);
  expect([app.viewStyle("id:inout-range")?.backgroundColor?.toLowerCase().startsWith("#f5b541"), range.y + range.height]).toEqual([true, ruler.y + ruler.height]);
  const start = app.layout("id:inout-start")!;
  const end = app.layout("id:inout-end")!;
  expect([start.width, start.height, end.width, end.height, near(start.x, range.x), near(end.x, range.x + range.width)]).toEqual([1, 8, 1, 8, true, true]);
  expect([app.accessibility("label:Set in point at the playhead")?.selected, app.accessibility("label:Set out point at the playhead")?.selected]).toEqual([true, true]);
  await shot(app, "ui5-inout-lane");
  await app.press("label:Clear marks");
  expect([app.count("id:inout-range"), app.count("id:inout-start"), app.count("id:inout-end")]).toEqual([0, 0, 0]);
});

test("a selected clip keeps its kind colour under a white ring and trim grips, and the lanes stop before the scrollbar", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  const clip = app.viewStyle("id:clip-layer-1")!;
  expect(clip.backgroundColor?.toLowerCase().startsWith("#f5b541"), "a selected clip keeps its kind colour").toBe(true);
  const box = app.layout("id:clip-layer-1")!;
  const ring = app.layout("id:clip-layer-1-ring")!;
  expect([near(ring.x, box.x + 1), near(ring.y, box.y + 1), ring.width, ring.height], "the ring fills the clip inside its 1 pt border").toEqual([true, true, box.width - 2, 22]);
  const grip = app.layout("id:clip-layer-1-grip-start")!;
  const far = app.layout("id:clip-layer-1-grip-end")!;
  expect([grip.width, grip.height, near(grip.x - box.x, 3), near(far.x + far.width, box.x + box.width - 3)]).toEqual([3, 22, true, true]);
  const label = app.layout("text:Title")!;
  expect(label.x - box.x, "the label clears the grip").toBeGreaterThanOrEqual(8);
  const tracks = app.layout("id:tracks")!;
  const lane = app.layout("id:lane-layer-1")!;
  expect(lane.x + lane.width, "the lane ends before the scrollbar's room").toBeLessThanOrEqual(tracks.x + tracks.width - SCROLLBAR_ROOM + 0.5);
  expect(box.x + box.width).toBeLessThanOrEqual(lane.x + lane.width + 0.5);
  expect(app.layout("label:Composition track")!.x + app.layout("label:Composition track")!.width).toBeLessThanOrEqual(lane.x + lane.width + 0.5);
  await shot(app, "ui5-clip-selected");
  await app.press("label:Clear selection");
  expect([app.count("id:clip-layer-1-ring"), app.count("id:clip-layer-1-grip-start"), app.count("id:clip-layer-1-grip-end")]).toEqual([0, 0, 0]);
});

test("an image clip takes the browser Studio's image tint and names its file", async () => {
  const app = await timeline();
  await app.press("label:Load the superset sidecar");
  expect([app.viewStyle("id:clip-image-1")?.backgroundColor?.toLowerCase(), app.viewStyle("id:clip-glass")?.backgroundColor?.toLowerCase(), app.viewStyle("id:clip-tag")?.backgroundColor?.toLowerCase()]).toEqual(["#4fcfb0ff", "#a78bfaff", "#34d399ff"]);
  expect([app.count("text:image: assets/logo.png"), app.layout("text:image: assets/logo.png") !== null, text(app, "id:harness-names")]).toEqual([1, true, "Logo,Glass,Note,Tag"]);
  await shot(app, "ui9-image-clip");
});

test("Split at playhead splits the selected clip under the playhead as one undo step, and does nothing on a clip's edge", async () => {
  const app = await timeline();
  await app.press("label:Seek 30");
  await app.press("label:Add text layer");
  expect([layer(app, "1")[0].startsWith("30,"), app.enabled("label:Split at playhead")], "the playhead on the clip's first frame: nothing to split").toEqual([true, false]);
  await app.press("label:Seek 40");
  expect(app.enabled("label:Split at playhead")).toBe(true);
  const undo = text(app, "id:harness-undo");
  await app.press("label:Split at playhead");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection"), from(app, "1"), span(app, "1"), from(app, "2"), span(app, "2"), text(app, "id:harness-undo")]).toEqual(["2", "layer-2", 30, 10, 40, 20, String(Number(undo) + 1)]);
  await app.press("label:Undo");
  expect([text(app, "id:harness-layers"), from(app, "1"), span(app, "1"), text(app, "id:harness-undo")]).toEqual(["1", 30, 30, undo]);
  await app.press("label:Jump to end");
  expect(app.enabled("label:Split at playhead"), "the last frame is inside the clip").toBe(true);
});

test("Split at playhead is disabled for a locked clip under the playhead, by the button and by mod+shift+k, and comes back once unlocked", async () => {
  const app = await timeline();
  await app.press("label:Seek 30");
  await app.press("label:Add text layer");
  await app.press("label:Seek 40");
  expect([text(app, "id:harness-selection"), app.enabled("label:Split at playhead")]).toEqual(["layer-1", true]);
  await app.press("label:Lock layer 1");
  const undo = text(app, "id:harness-undo");
  expect([layer(app, "1").includes("l:1"), text(app, "id:harness-selection"), app.enabled("label:Split at playhead")]).toEqual([true, "layer-1", false]);
  await expect(app.press("label:Split at playhead")).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });
  await app.keyboard.press("mod+shift+k");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-undo")], "nothing splits").toEqual(["1", undo]);
  await app.press("label:Unlock Text 1");
  expect([text(app, "id:harness-selection"), app.enabled("label:Split at playhead")]).toEqual(["layer-1", true]);
});

test("a text-typing session left open swallows neither + Marker, the gutter's eye and lock, nor the mod+d and backspace shortcuts: each is one undo step that reverts only itself", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  await app.press("label:Leave a text-typing gesture open");
  const undo = Number(text(app, "id:harness-undo"));
  expect([has(app, "1", "text:abc"), undo]).toEqual([true, 2]);
  await app.press("label:Seek 30");
  await app.press("label:Add a marker at the playhead");
  expect([text(app, "id:harness-markers"), text(app, "id:harness-undo")]).toEqual(["30", String(undo + 1)]);
  await app.press("label:Undo");
  expect([text(app, "id:harness-markers"), has(app, "1", "text:abc"), text(app, "id:harness-undo")], "the marker goes, the text stays").toEqual(["", true, String(undo)]);
  await app.press("label:Visibility of Text 1");
  expect([has(app, "1", "v:0"), text(app, "id:harness-undo")]).toEqual([true, String(undo + 1)]);
  await app.press("label:Undo");
  expect([has(app, "1", "v:1"), has(app, "1", "text:abc"), text(app, "id:harness-undo")]).toEqual([true, true, String(undo)]);
  await app.press("label:Lock Text 1");
  expect([has(app, "1", "l:1"), text(app, "id:harness-undo")]).toEqual([true, String(undo + 1)]);
  await app.press("label:Undo");
  expect([has(app, "1", "l:0"), has(app, "1", "text:abc"), text(app, "id:harness-undo")]).toEqual([true, true, String(undo)]);
  await app.keyboard.press("mod+d");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-undo")]).toEqual(["2", String(undo + 1)]);
  await app.press("label:Undo");
  expect([text(app, "id:harness-layers"), has(app, "1", "text:abc"), text(app, "id:harness-undo")]).toEqual(["1", true, String(undo)]);
  await app.keyboard.press("backspace");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-undo")]).toEqual(["0", String(undo + 1)]);
  await app.press("label:Undo");
  expect([text(app, "id:harness-layers"), has(app, "1", "text:abc"), text(app, "id:harness-undo")]).toEqual(["1", true, String(undo)]);
  await app.press("label:Undo");
  expect([has(app, "1", "text:Title"), text(app, "id:harness-undo")]).toEqual([true, String(undo - 1)]);
});

test("the marker flag's alt-press is its own undo step under a text-typing session left open, and the + Marker button says it toggles", async () => {
  const app = await timeline();
  await app.press("label:Add text layer");
  await app.press("label:Leave a text-typing gesture open");
  const undo = Number(text(app, "id:harness-undo"));
  await app.press("label:Seek 30");
  await app.press("label:Add a marker at the playhead");
  expect([app.count("id:marker-30"), text(app, "id:harness-undo")]).toEqual([1, String(undo + 1)]);
  expect([app.count("label:Remove the marker at the playhead"), app.count("label:Add a marker at the playhead")]).toEqual([1, 0]);
  await app.keyboard.down("alt");
  await app.press("id:marker-30");
  await app.keyboard.up("alt");
  expect([app.count("id:marker-30"), text(app, "id:harness-undo")]).toEqual([0, String(undo + 2)]);
  await app.press("label:Undo");
  expect([app.count("id:marker-30"), has(app, "1", "text:abc"), text(app, "id:harness-undo")], "the marker returns, the text stays").toEqual([1, true, String(undo + 1)]);
  await app.press("label:Remove the marker at the playhead");
  expect([app.count("id:marker-30"), app.count("label:Add a marker at the playhead")]).toEqual([0, 1]);
});

test("the first transport row stays one line at 960 wide with the marks and Split showing", async () => {
  for (const width of [1175, 960]) {
    const app = await open("./timeline.tsx", { width, height: 860, platform: "macos" });
    await app.press("label:Add text layer");
    await app.press("label:Seek 30");
    await app.press("label:Set in point at the playhead");
    await app.press("label:Seek 40");
    await app.press("label:Set out point at the playhead");
    const buttons = app.layout("id:transport-buttons")!;
    let right = 0;
    for (const label of ["Clear in and out points", "Split at playhead", "Add a marker at the playhead"]) {
      const at = app.layout(`label:${label}`)!;
      expect([at.y >= buttons.y - 1, at.y + at.height <= buttons.y + buttons.height + 1, at.clipped], `${width}: ${label}`).toEqual([true, true, false]);
      right = Math.max(right, at.x + at.width);
    }
    expect(right, `${width}: the row's last button`).toBeLessThanOrEqual(width - 12);
    expect(app.accessibility("label:Split at playhead")?.disabled).toBe(false);
  }
});
