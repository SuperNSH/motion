import { expect, open, test, type App } from "nsh/test";

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";

async function shot(app: App, path: string): Promise<void> {
  try {
    await app.screenshot(path);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    if (!/real platform/i.test(message)) throw error;
  }
}

test("the integrated studio shell screenshots on a real host", async () => {
  const app = await open("./studio.tsx", { width: 1175, height: 800, platform: "macos" });
  await app.press("label:Add a text layer");
  await app.press("label:Add a shape layer");
  await app.press("label:Add a badge layer");
  await app.press("label:Layers tab");
  await app.press("label:Select layer Shape 2");
  await app.press("label:Animate tab");
  await app.press("label:Transition in slideDown");
  await app.press("label:Toggle keyframe on x");
  await app.press("label:Sequence scene-two");
  await app.press("label:Toggle keyframe on x");
  await app.press("label:Jump to start");
  await app.press("label:Add a marker at the playhead");
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-shell-animate.png");
  await app.press("label:Sequence scene-two");
  await app.press("label:Inspector tab");
  await app.press("label:100% zoom");
  await app.press("id:overlay-layer-2");
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-shell-inspector.png");
  await app.press("label:Project tab");
  await app.press("label:Shortcuts");
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-shell-shortcuts.png");
  await app.press("label:Close shortcuts");
  expect(app.count("id:shortcuts-modal")).toBe(0);
});

test("the shell places, pans and selects lanes at Fit zoom on a real host", async () => {
  const app = await open("./studio.tsx", { width: 1280, height: 800, platform: "macos" });
  const stage = app.layout("id:stage")!;
  const frame = app.layout("id:stage-frame")!;
  const centre = { x: Math.round(frame.x - stage.x + frame.width / 2), y: Math.round(frame.y - stage.y + frame.height / 2) };
  await app.press("label:Text tool");
  await app.press("id:stage", { position: centre });
  expect([text(app, "id:x-value"), text(app, "id:y-value")]).toEqual(["80", "80"]);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix-fit-placement.png");
  await app.press("label:Hand tool");
  await app.drag("id:stage", { x: 80, y: 30 });
  const panned = app.layout("id:stage-frame")!;
  expect([Math.round(panned.x - frame.x), Math.round(panned.y - frame.y)]).toEqual([80, 30]);
  expect(app.accessibility("label:Fit zoom")?.selected).not.toBe(true);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix-hand-pan-fit.png");
  await app.press("label:Fit zoom");
  const fit = app.layout("id:stage-frame")!;
  expect([fit.x, fit.y, app.accessibility("label:Fit zoom")?.selected]).toEqual([frame.x, frame.y, true]);
  await app.press("label:Add a shape layer");
  await app.press("label:Add a badge layer");
  await app.press("label:Add a text layer");
  await app.press("label:Add a shape layer");
  await app.press("label:Select tool");
  const clip = app.layout("id:clip-layer-3")!;
  await app.press("id:clip-layer-3", { position: { x: Math.round(clip.width / 2), y: 12 } });
  expect([app.value("id:inspector-name"), app.count("id:gizmo-layer-3")]).toEqual(["Badge 3", 1]);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix-timeline-lanes.png");
  await app.press("label:Shortcuts");
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix-shortcuts.png");
  await app.press("label:Close shortcuts");
});

test("a recoloured ellipse and a narrowed multi-selection show on a real host", async () => {
  const app = await open("./studio.tsx", { width: 1175, height: 800, platform: "macos" });
  await app.press("label:Add a shape layer");
  await app.press("label:ellipse shape");
  await app.press("label:100% zoom");
  await app.press("label:Color #34d399");
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix2-ellipse-recolor.png");
  await app.press("label:Add a text layer");
  await app.press("label:Add a badge layer");
  await app.keyboard.press("mod+a");
  expect(app.count("text:3 layers selected")).toBe(1);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix2-multiselect.png");
  const stage = app.layout("id:stage")!;
  const frame = app.layout("id:stage-frame")!;
  await app.press("id:stage", { position: { x: Math.round(frame.x - stage.x + 160), y: Math.round(frame.y - stage.y + 110) } });
  expect([app.count("text:3 layers selected"), app.value("id:inspector-name")]).toEqual([0, "Shape 1"]);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix2-multiselect-narrow.png");
});

test("at 960 wide the dock fits, a long title wraps and a badge aligns its text, on a real host", async () => {
  const app = await open("./studio.tsx", { width: 960, height: 800, platform: "macos" });
  const transport = app.layout("id:transport")!;
  const timecode = app.layout("id:timecode")!;
  expect(timecode.x + timecode.width).toBeLessThanOrEqual(transport.x + transport.width);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix3-dock-960.png");
  await app.press("label:100% zoom");
  await app.press("label:Text tool");
  const stage = app.layout("id:stage")!;
  const frame = app.layout("id:stage-frame")!;
  await app.press("id:stage", { position: { x: Math.round(frame.x - stage.x + 160), y: Math.round(frame.y - stage.y + 110) } });
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Hello round four wrapped on the stage");
  const text = app.layout("id:overlay-text-layer-1")!;
  expect(text.height).toBeGreaterThan(app.layout("id:overlay-layer-1")!.height);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix3-wrap.png");
  await app.press("label:Add a badge layer");
  await app.press("label:Align text left");
  expect(app.layout("id:overlay-badge-label-layer-2")!.width).toBe(180 - 32);
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix3-badge-align.png");
});

test("the dock fits a 1175-wide window on a real host", async () => {
  const app = await open("./studio.tsx", { width: 1175, height: 800, platform: "macos" });
  await app.wait(200);
  await shot(app, "/tmp/nsh-native-pro-fix3-dock-1175.png");
});
