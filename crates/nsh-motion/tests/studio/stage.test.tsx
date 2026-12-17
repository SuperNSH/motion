import { expect, open, test, type App } from "nsh/test";
import { appearanceStyle, applyResize, arrowPath, badgeItemAlign, boxEffects, edgeClip, gizmoPoints, hitTestLayer, imageBoxStyle, imageItemStyle, inverseRotate, lineBarStyle, resizeRotated, rotationFor, rotatePoint, shapeKey, shapePath, snapOffset, stagePlacement, stagePoint, wheelZoom } from "../../../../tsx/native-studio-stage.tsx";
import { defaultLayer, evalLayerAtFrame, parseStudioDocument, type StudioLayer, type StudioTransition } from "../../../../tsx/native-studio-state.ts";
import superset from "../fixtures/studio/superset-sidecar.json";
import { SHORTCUT_HELP, boundShortcuts } from "../../../../tsx/native-studio-shortcuts.tsx";

const COMP = { width: 320, height: 180 };
const HANDLES = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

async function stage(): Promise<App> {
  return open("./stage.tsx", { width: 1175, height: 800, platform: "macos" });
}

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";
const layer = (app: App, id: string): number[] => text(app, `id:harness-layer-layer-${id}`).split(",").map(Number);
const near = (a: number, b: number, tolerance = 0.51): boolean => Math.abs(a - b) <= tolerance;
const truthy = (values: boolean[]): boolean => values.every(Boolean);

function caption(app: App): { tool: string; x: number; y: number } {
  const [tool, at] = text(app, "id:stage-caption").split(" · ");
  const [x, y] = (at ?? "").split(", ");
  return { tool: tool ?? "", x: Number(x), y: Number(y) };
}

type Frame = { left: number; top: number; scale: number; width: number; height: number; stageWidth: number; stageHeight: number };

function frame(app: App): Frame {
  const stage = app.layout("id:stage");
  const frame = app.layout("id:stage-frame");
  expect(stage).not.toBeNull();
  expect(frame).not.toBeNull();
  return {
    left: frame!.x - stage!.x,
    top: frame!.y - stage!.y,
    scale: frame!.width / COMP.width,
    width: frame!.width,
    height: frame!.height,
    stageWidth: stage!.width,
    stageHeight: stage!.height,
  };
}

function unsupported(error: unknown): boolean {
  return (error as { code?: unknown } | null)?.code === "ERR_NSH_TEST_UNSUPPORTED" || (error instanceof Error && /UNSUPPORTED|unsupported here|runs headless, on/.test(error.message));
}

async function real(app: App): Promise<boolean> {
  try {
    await app.screenshot();
    return true;
  } catch {
    return false;
  }
}

async function shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-stage-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

async function fixShot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-fix2-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

async function fix3Shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-fix3-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

async function ui4Shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-ui4-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

async function ui6Shot(app: App, name: string): Promise<boolean> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-ui6-${name}.png`);
    return true;
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
    return false;
  }
}

async function ui7Shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-ui7-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

async function ui8Shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-ui8-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes("needs a real platform")) throw error;
  }
}

const close = (point: { x: number; y: number }, x: number, y: number): boolean => near(point.x, x, 1e-9) && near(point.y, y, 1e-9);
const closeBox = (box: { left: number; top: number; right: number; bottom: number }, left: number, top: number, right: number, bottom: number): boolean =>
  [box.left, box.top, box.right, box.bottom].every((value, index) => near(value, [left, top, right, bottom][index], 1e-9));

async function withShift(app: App, run: () => Promise<void>): Promise<boolean> {
  try {
    await app.keyboard.down("shift");
  } catch (error) {
    if (unsupported(error)) return false;
    throw error;
  }
  try {
    await run();
  } finally {
    await app.keyboard.up("shift");
  }
  return true;
}

async function dragAndHold(app: App, selector: string, x: number, y: number): Promise<boolean> {
  try {
    await app.dragAndHold(selector, { x, y });
  } catch (error) {
    if (unsupported(error)) return false;
    throw error;
  }
  return true;
}

test("the stage renders the composition and overlays with keyframes and transitions live", async () => {
  const app = await stage();
  expect(app.shows("text:scene one 0")).toBe(true);
  expect(app.count("id:overlay-layer-1")).toBe(0);
  await app.press("label:Add animated text");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["1", "layer-1"]);
  const opacity = (): number => app.viewStyle("id:overlay-layer-1")?.effectiveOpacity ?? -1;
  expect([frame(app).scale > 1, opacity() < 0.01]).toEqual([true, true]);
  await app.press("label:100% zoom");
  const f = frame(app);
  const overlayLeft = (): number => app.layout("id:overlay-layer-1")!.x - app.layout("id:stage")!.x - f.left;
  expect(overlayLeft()).toBeLessThan(1);
  await app.press("label:Seek 15");
  expect([near(overlayLeft(), 100), near(opacity(), 1, 0.001)]).toEqual([true, true]);
  await shot(app, "animated");
  await app.press("label:Jump to start");
  for (let step = 0; step < 5; step++) await app.press("label:Next frame");
  expect([text(app, "id:harness-frame"), near(opacity(), 0.5, 0.05), near(overlayLeft(), (200 * 5) / 30, 1)]).toEqual(["5", true, true]);
});

test("at Fit zoom a press over a shape maps to its composition point and a drag moves it by its composition distance", async () => {
  const app = await stage();
  await app.press("label:Add centred star");
  const current = frame(app);
  const centre = (): { x: number; y: number } => ({ x: Math.round(current.left + current.width / 2), y: Math.round(current.top + current.height / 2) });
  await app.drag("id:stage", { x: 0, y: 30 });
  const star = layer(app, "1");
  expect([text(app, "id:harness-selection"), near(star[0], 124), near(star[1] - 54, Math.round(30 / current.scale))]).toEqual(["layer-1", true, true]);
  await app.keyboard.press("mod+z");
  expect(near(layer(app, "1")[1], 54)).toBe(true);
  await app.press("label:Text tool");
  await app.press("id:stage", { position: centre() });
  const title = layer(app, "2");
  expect([text(app, "id:harness-tool"), truthy([near(title[0] + title[2] / 2, COMP.width / 2, 2), near(title[1] + title[3] / 2, COMP.height / 2, 2)])]).toEqual(["select", true]);
  await shot(app, "fit-press");
});

test("clicking an overlay selects it, shift extends the selection, and clicking empty stage clears it", async () => {
  const app = await stage();
  await app.press("label:Add animated text");
  await app.press("label:Add badge layer");
  await app.press("label:100% zoom");
  expect(text(app, "id:harness-selection")).toBe("layer-2");
  expect([app.count("id:handle-layer-2-nw"), app.count("id:handle-layer-1-nw")]).toEqual([1, 0]);
  await app.press("id:overlay-layer-1");
  expect(text(app, "id:harness-selection")).toBe("layer-1");
  expect(app.accessibility("id:overlay-layer-1")?.label).toBe("Overlay Text 1");
  const extended = await withShift(app, () => app.press("id:overlay-layer-2"));
  if (extended) {
    expect(text(app, "id:harness-selection")).toBe("layer-1,layer-2");
    expect(app.count("id:gizmo-selection")).toBe(1);
    expect(app.count("id:handle-selection-nw")).toBe(1);
  }
  const f = frame(app);
  expect(f.top).toBeGreaterThan(8);
  await app.press("id:stage", { position: { x: 4, y: 4 } });
  expect([text(app, "id:harness-selection"), app.count("id:gizmo-selection"), app.count("id:handle-layer-2-nw")]).toEqual(["", 0, 0]);
});

test("dragging an overlay moves it by the drag distance, snaps to a guide within the margin, and undoes as one step", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  await app.press("label:100% zoom");
  const start = layer(app, "1");
  const undo = Number(text(app, "id:harness-undo"));
  await app.drag("id:overlay-layer-1", { x: 60 });
  const moved = layer(app, "1");
  expect([near(moved[0] - start[0], 60), near(moved[1], start[1]), text(app, "id:harness-undo")]).toEqual([true, true, String(undo + 1)]);
  const held = await dragAndHold(app, "id:overlay-layer-1", -95, 0);
  if (held) {
    expect([app.count("id:snap-guide"), near(layer(app, "1")[0], 0)]).toEqual([2, true]);
    await shot(app, "snap");
    await app.drop();
  } else {
    await app.drag("id:overlay-layer-1", { x: -95 });
  }
  expect(near(layer(app, "1")[0], 0)).toBe(true);
  expect(app.count("id:snap-guide")).toBe(0);
  await app.keyboard.press("mod+z");
  expect([near(layer(app, "1")[0], start[0] + 60), text(app, "id:harness-undo")]).toEqual([true, String(undo + 1)]);
  await app.keyboard.press("mod+z");
  expect([near(layer(app, "1")[0], start[0]), text(app, "id:harness-undo")]).toEqual([true, String(undo)]);
});

test("a selected layer shows 8 handles and a rotation handle; dragging se resizes and the rotation handle rotates", async () => {
  const app = await stage();
  await app.press("label:Add shape layer");
  await app.press("label:100% zoom");
  expect(HANDLES.map((name) => app.count(`id:handle-layer-1-${name}`))).toEqual([1, 1, 1, 1, 1, 1, 1, 1]);
  expect(app.count("id:rotate-layer-1")).toBe(1);
  const before = layer(app, "1");
  await shot(app, "gizmo");
  await app.drag("id:handle-layer-1-se", { x: 20, y: 10 });
  const se = layer(app, "1");
  expect(truthy([near(se[0], before[0]), near(se[1], before[1]), near(se[2], before[2] + 20), near(se[3], before[3] + 10)])).toBe(true);
  await app.drag("id:handle-layer-1-nw", { x: 10, y: -10 });
  const nw = layer(app, "1");
  expect(truthy([near(nw[0], before[0] + 10), near(nw[1], before[1] - 10), near(nw[2], before[2] + 10), near(nw[3], before[3] + 20)])).toBe(true);
  await app.drag("id:handle-layer-1-n", { x: 0, y: 400 });
  const flat = layer(app, "1");
  expect([near(flat[3], 1), near(flat[1] + 1, nw[1] + nw[3])]).toEqual([true, true]);
  const centre = { x: flat[0] + flat[2] / 2, y: flat[1] + flat[3] / 2 };
  const shifted = await withShift(app, () => app.drag("id:rotate-layer-1", { x: 40 }));
  if (shifted) {
    expect(layer(app, "1")[4]).toBe(60);
    await app.keyboard.press("mod+z");
  }
  await app.drag("id:rotate-layer-1", { x: 40 });
  expect(near(layer(app, "1")[4], rotationFor(centre, { x: centre.x + 40, y: flat[1] - 18 }), 1)).toBe(true);
});

test("locked layers are selectable but not draggable, and show an L badge when selected", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  await app.press("label:100% zoom");
  const before = layer(app, "1");
  expect(app.count("id:locked-layer-1")).toBe(0);
  await app.press("label:Lock selected");
  expect(app.count("id:locked-layer-1")).toBe(1);
  await app.drag("id:overlay-layer-1", { x: 50, y: 20 });
  expect(truthy([near(layer(app, "1")[0], before[0]), near(layer(app, "1")[1], before[1])])).toBe(true);
  await app.keyboard.press("escape");
  expect(text(app, "id:harness-selection")).toBe("");
  await app.press("id:overlay-layer-1");
  expect(text(app, "id:harness-selection")).toBe("layer-1");
  await shot(app, "locked");
});

test("the text, shape and badge tools place a layer centred at the click and return to the select tool", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  const click = (x: number, y: number): Promise<void> => {
    const current = frame(app);
    return app.press("id:stage", { position: { x: Math.round(current.left + x), y: Math.round(current.top + y) } });
  };
  await app.press("label:Text tool");
  expect(text(app, "id:harness-tool")).toBe("text");
  await click(200, 40);
  expect([text(app, "id:harness-layers"), text(app, "id:harness-tool"), text(app, "id:harness-selection"), app.count("id:overlay-layer-1")]).toEqual(["1", "select", "layer-1", 1]);
  const title = layer(app, "1");
  expect(truthy([near(title[0], 200 - title[2] / 2, 1.5), near(title[1], 40 - title[3] / 2, 1.5)])).toBe(true);
  await app.press("label:Shape tool");
  await click(60, 120);
  const rect = layer(app, "2");
  expect([text(app, "id:harness-tool"), truthy([near(rect[0], 60 - rect[2] / 2, 1.5), near(rect[1], 120 - rect[3] / 2, 1.5)])]).toEqual(["select", true]);
  await app.press("label:Badge tool");
  await click(160, 150);
  const badge = layer(app, "3");
  expect([text(app, "id:harness-layers"), truthy([near(badge[0], 160 - badge[2] / 2, 1.5), near(badge[1], 150 - badge[3] / 2, 1.5)])]).toEqual(["3", true]);
  await shot(app, "placed");
});

test("the stage draws every shape kind, the grid and the multi-selection box at fit zoom", async () => {
  const app = await stage();
  await app.press("label:Add star shape");
  await app.press("label:Add arrow shape");
  await app.press("label:Add ellipse shape");
  await app.press("label:Add outlined triangle");
  expect([text(app, "id:harness-layers"), app.count("id:overlay-layer-4"), text(app, "id:harness-zoom")]).toEqual(["4", 1, "fit"]);
  await app.keyboard.press("g");
  expect(app.count("id:stage-grid")).toBe(1);
  await app.keyboard.press("mod+a");
  expect([text(app, "id:harness-selection"), app.count("id:gizmo-selection"), app.count("id:handle-selection-se"), app.count("id:handle-layer-2-se")]).toEqual(["layer-1,layer-2,layer-3,layer-4", 1, 1, 1]);
  await shot(app, "shapes");
  await app.press("label:100% zoom");
  await app.drag("id:handle-selection-se", { x: -100, y: -60 });
  const [star, arrow, ellipse, triangle] = [layer(app, "1"), layer(app, "2"), layer(app, "3"), layer(app, "4")];
  const kx = 192 / 292;
  const ky = 76 / 136;
  expect(
    truthy([
      near(star[0], 16),
      near(star[1], 16),
      near(star[2], 72 * kx),
      near(star[3], 72 * ky),
      near(arrow[0], 16 + 84 * kx),
      near(arrow[1], 16 + 96 * ky),
      near(arrow[3], 28 * ky),
      near(ellipse[0] + ellipse[2], 308 - 100),
      near(ellipse[1], 16 + 4 * ky),
      near(ellipse[1] + ellipse[3], 16 + 72 * ky),
      near(triangle[0], 16 + 4 * kx),
      near(triangle[1] + triangle[3], 152 - 60),
    ]),
  ).toBe(true);
});

test("the stage paints an image, a gradient with blend, blur and backdrop blur, and a styled text as the painter and the export do", async () => {
  const app = await stage();
  await app.press("label:Load the superset sidecar");
  const [logo, glass, note, tag] = parseStudioDocument(superset.compositions.main, 30).layers;
  expect([text(app, "id:harness-layers"), text(app, "id:harness-order"), text(app, "id:harness-markers")]).toEqual(["4", "image-1,glass,note,tag", "5"]);
  expect([imageBoxStyle(logo), imageItemStyle(logo)]).toEqual([
    { width: "100%", height: "100%", overflow: "hidden", borderRadius: 6, borderWidth: 2, borderColor: "#ffffff40", boxShadow: "0px 4px 8px #00000080" },
    { width: "100%", height: "100%", objectFit: "cover", borderRadius: 4 },
  ]);
  const plainImage = { ...logo, fit: "contain" as const, box: { ...logo.box!, stroke: null, strokeWidth: 0 } };
  expect([imageBoxStyle(plainImage), imageItemStyle(plainImage)]).toEqual([
    { width: "100%", height: "100%", overflow: "hidden", borderRadius: 6, boxShadow: "0px 4px 8px #00000080" },
    { width: "100%", height: "100%", objectFit: "contain", borderRadius: 6 },
  ]);
  expect([appearanceStyle(glass, 0), appearanceStyle({ ...glass, blend: "normal" }, 1.5), appearanceStyle(note, 0)]).toEqual([
    { filter: "blur(2px)", mixBlendMode: "multiply" },
    { filter: "blur(3.5px)" },
    {},
  ]);
  expect([boxEffects(glass), boxEffects(tag), boxEffects(logo), boxEffects(note)]).toEqual([{ backdropFilter: "blur(4px)" }, { backdropFilter: "blur(3px)" }, {}, {}]);
  expect(app.count("id:overlay-image-image-1")).toBe(1);
  expect([app.texts().includes("STYLED NOTE"), app.texts().includes("styled note")], "the text's transform reaches the layout").toEqual([true, false]);
  const box = app.viewStyle("id:overlay-image-image-1")!;
  expect([box.cornerRadii, box.borderWidths, box.borderColors?.map((color) => color.toLowerCase())]).toEqual([[6, 6, 6, 6], [2, 2, 2, 2], ["#ffffff40", "#ffffff40", "#ffffff40", "#ffffff40"]]);
  expect([app.viewStyle("id:shape-glass")?.backgroundColor, app.viewStyle("id:overlay-badge-tag")?.cornerRadii]).toEqual([undefined, [12, 12, 12, 12]]);
  const span = app.spanStyle("text:STYLED NOTE")!;
  expect([span.italic, span.underline, span.lineThrough]).toEqual([true, true, false]);
  expect([app.layout("id:overlay-note")!.width, app.layout("id:overlay-text-note")!.width], "a max width narrows the text to it, as the painter lays it out").toEqual([200, 100]);
  await app.press("label:100% zoom");
  const image = app.layout("id:overlay-image-image-1")!;
  const row = app.layout("id:overlay-image-1")!;
  expect([image.x, image.y, image.width, image.height]).toEqual([row.x, row.y, row.width, row.height]);
  await shot(app, "superset");
});

test("the hand tool pans the stage at 100% zoom and Fit recentres", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  const before = frame(app);
  await app.press("label:Hand tool");
  expect(text(app, "id:harness-tool")).toBe("hand");
  await app.drag("id:stage", { x: 60, y: 20 });
  const after = frame(app);
  expect([near(after.left - before.left, 60), near(after.top - before.top, 20), text(app, "id:harness-zoom")]).toEqual([true, true, "1"]);
  await shot(app, "hand");
  await app.press("label:Fit zoom");
  const fit = frame(app);
  expect(truthy([near(fit.left + fit.width / 2, fit.stageWidth / 2), near(fit.top + fit.height / 2, fit.stageHeight / 2)])).toBe(true);
});

test("the hand tool pans from Fit by pinning the fitted scale as a numeric zoom, and Fit recentres", async () => {
  const app = await stage();
  const before = frame(app);
  expect(text(app, "id:harness-zoom")).toBe("fit");
  await app.press("label:Hand tool");
  await app.drag("id:stage", { x: 80, y: 30 });
  const after = frame(app);
  expect([near(after.left - before.left, 80), near(after.top - before.top, 30), near(after.scale, before.scale, 1e-9)]).toEqual([true, true, true]);
  expect(text(app, "id:harness-zoom")).not.toBe("fit");
  await shot(app, "hand-fit");
  await app.press("label:Fit zoom");
  const fit = frame(app);
  expect([text(app, "id:harness-zoom"), near(fit.left, before.left), near(fit.top, before.top)]).toEqual(["fit", true, true]);
});

test("snapping ignores a hidden layer's edges", async () => {
  const app = await stage();
  await app.press("label:Add star shape");
  await app.press("label:Hide layer 1");
  await app.press("label:Add shape layer");
  await app.press("label:100% zoom");
  expect(app.count("id:overlay-layer-1")).toBe(0);
  await app.drag("id:overlay-layer-2", { x: -22 });
  const rect = layer(app, "2");
  expect([near(rect[0], 93.2), near(rect[1], 54), app.count("id:snap-guide")]).toEqual([true, true, 0]);
});

test("a line shape draws its shadow, a press maps from the page position, and the help names the selection nudge", async () => {
  const app = await stage();
  await app.press("label:Add line with shadow");
  expect([app.count("id:line-layer-1"), lineBarStyle({ ...defaultLayer("shape", "line", 30), shadow: { color: "#000000", x: 2, y: 3, blur: 4 } }).filter, lineBarStyle(defaultLayer("shape", "line", 30)).filter]).toEqual([1, "drop-shadow(2px 3px 4px #000000)", undefined]);
  const press = { position: { x: 60, y: 60 }, pagePosition: { x: 588, y: 302 } };
  expect([stagePoint(press, { x: 12, y: 12 }), stagePoint(press, null)]).toEqual([{ x: 576, y: 290 }, { x: 60, y: 60 }]);
  await app.press("label:? Shortcuts");
  expect([app.texts().includes("Step a frame, or nudge the selection"), app.texts().includes("Step 10 frames, or nudge 10 px"), app.texts().some((t) => t.startsWith("Deselect"))]).toEqual([true, true, true]);
});

test("the stage says why it falls back to the system font, and never throws", async () => {
  const app = await stage();
  expect(app.count("id:stage-fonts")).toBe(0);
  await app.press("label:Use no fonts dir");
  expect(text(app, "id:stage-fonts")).toBe("Fonts: system fallback (no fonts directory was published)");
  await app.press("label:Use fake fonts dir");
  const pill = text(app, "id:stage-fonts");
  if (pill === "") expect(await real(app), "only a host with a filesystem can register the fake font").toBe(true);
  else expect(pill.startsWith("Fonts: system fallback (") && !pill.includes("no fonts directory")).toBe(true);
  await shot(app, "fonts");
  await app.press("label:Remove fake fonts dir");
  expect(text(app, "id:stage-fonts")).toBe("Fonts: system fallback (no fonts directory was published)");
});

test("the caption shows the tool and the pointer position, and a double-click opens the inspector", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  await app.press("label:100% zoom");
  await app.hover("id:stage-frame");
  let shown = caption(app);
  expect([shown.tool, near(shown.x, 160, 1), near(shown.y, 90, 1)]).toEqual(["Select", true, true]);
  await app.press("label:Hand tool");
  await app.hover("id:stage-frame");
  shown = caption(app);
  expect([shown.tool, near(shown.x, 160, 1), near(shown.y, 90, 1)]).toEqual(["Hand", true, true]);
  await app.hover("id:handle-layer-1-se");
  shown = caption(app);
  expect([shown.tool, near(shown.x, 288, 1), near(shown.y, 101, 1)]).toEqual(["Hand", true, true]);
  await app.keyboard.press("2");
  expect(text(app, "id:harness-tab")).toBe("animate");
  await app.press("label:Select tool");
  await app.press("id:overlay-layer-1");
  expect(text(app, "id:harness-tab")).toBe("animate");
  await app.press("id:overlay-layer-1");
  if (!(await real(app))) expect(text(app, "id:harness-tab")).toBe("inspector");
});

test("keyboard shortcuts switch tools, zoom and tabs", async () => {
  const app = await stage();
  for (const [key, tool] of [["v", "select"], ["t", "text"], ["r", "shape"], ["b", "badge"], ["h", "hand"], ["c", "razor"]]) {
    await app.keyboard.press(key);
    expect([key, text(app, "id:harness-tool")]).toEqual([key, tool]);
  }
  await app.keyboard.press("mod+0");
  expect(text(app, "id:harness-zoom")).toBe("1");
  await app.keyboard.press("mod+1");
  expect(text(app, "id:harness-zoom")).toBe("0.5");
  await app.keyboard.press("f");
  expect(text(app, "id:harness-zoom")).toBe("fit");
  for (const [key, tab] of [["1", "inspector"], ["2", "animate"], ["3", "layers"], ["4", "project"]]) {
    await app.keyboard.press(key);
    expect([key, text(app, "id:harness-tab")]).toEqual([key, tab]);
  }
  expect([app.count("id:stage-grid"), app.count("id:stage-safe")]).toEqual([0, 1]);
  await app.keyboard.press("g");
  await app.keyboard.press("s");
  expect([app.count("id:stage-grid"), app.count("id:stage-safe")]).toEqual([1, 0]);
  await app.keyboard.press("g");
  await app.keyboard.press("s");
  expect([app.count("id:stage-grid"), app.count("id:stage-safe")]).toEqual([0, 1]);
});

test("keyboard shortcuts seek, nudge, mark, loop and play", async () => {
  const app = await stage();
  await app.keyboard.press("end");
  expect(text(app, "id:harness-frame")).toBe("59");
  await app.keyboard.press("home");
  await app.keyboard.press("right");
  await app.keyboard.press("shift+right");
  await app.keyboard.press("left");
  expect(text(app, "id:harness-frame")).toBe("10");
  await app.keyboard.press("up");
  expect(text(app, "id:harness-frame")).toBe("10");
  await app.keyboard.press("l");
  expect(text(app, "id:harness-loop")).toBe("true");
  await app.keyboard.press("space");
  expect(text(app, "id:harness-playing")).toBe("true");
  await app.waitUntil(() => text(app, "id:harness-frame") !== "10", { timeout: 5000 });
  await app.keyboard.press("space");
  expect(text(app, "id:harness-playing")).toBe("false");
  await app.keyboard.press("l");
  expect(text(app, "id:harness-loop")).toBe("false");
  const at = text(app, "id:harness-frame");
  await app.keyboard.press("i");
  await app.keyboard.press("o");
  expect([text(app, "id:harness-in"), text(app, "id:harness-out")]).toEqual([at, at]);
  await app.keyboard.press("m");
  expect(text(app, "id:harness-markers")).toBe(at);
  await app.keyboard.press("m");
  expect(text(app, "id:harness-markers")).toBe("");
  await app.press("label:Add shape layer");
  const before = layer(app, "1");
  await app.keyboard.press("right");
  expect([near(layer(app, "1")[0], before[0] + 1), text(app, "id:harness-frame")]).toEqual([true, at]);
  await app.keyboard.press("shift+left");
  await app.keyboard.press("up");
  await app.keyboard.press("shift+down");
  expect(truthy([near(layer(app, "1")[0], before[0] - 9), near(layer(app, "1")[1], before[1] + 9)])).toBe(true);
});

test("keyboard shortcuts undo, redo, duplicate, copy, paste, delete and select all", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-undo")]).toEqual(["1", "1"]);
  await app.keyboard.press("mod+d");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["2", "layer-2"]);
  await app.keyboard.press("mod+z");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection"), text(app, "id:harness-redo")]).toEqual(["1", "layer-1", "1"]);
  await app.keyboard.press("mod+shift+z");
  expect(text(app, "id:harness-layers")).toBe("2");
  await app.keyboard.press("mod+z");
  await app.keyboard.press("mod+y");
  expect(text(app, "id:harness-layers")).toBe("2");
  await app.keyboard.press("mod+c");
  await app.keyboard.press("mod+v");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["3", "layer-3"]);
  expect(near(layer(app, "3")[0] - layer(app, "2")[0], 16)).toBe(true);
  await app.keyboard.press("backspace");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["2", ""]);
  await app.keyboard.press("mod+a");
  expect(text(app, "id:harness-selection")).toBe("layer-1,layer-2");
  await app.keyboard.press("delete");
  expect(text(app, "id:harness-layers")).toBe("0");
  await app.keyboard.press("t");
  await app.keyboard.press("escape");
  expect([text(app, "id:harness-tool"), text(app, "id:harness-selection")]).toEqual(["select", ""]);
});

test("keyboard shortcuts reorder the selected layer, and mod+s reports a missing sidecar path", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  await app.press("label:Add shape layer");
  await app.press("label:Add badge layer");
  expect([text(app, "id:harness-order"), text(app, "id:harness-selection")]).toEqual(["layer-1,layer-2,layer-3", "layer-3"]);
  await app.keyboard.press("[");
  expect(text(app, "id:harness-order")).toBe("layer-1,layer-3,layer-2");
  await app.keyboard.press("]");
  await app.keyboard.press("]");
  expect(text(app, "id:harness-order")).toBe("layer-1,layer-2,layer-3");
  await app.keyboard.press("mod+s");
  expect(text(app, "id:harness-save")).toBe("error the studio has no sidecar path");
});

test("the shortcuts modal opens with ? Shortcuts, closes with Close shortcuts and escape, and toggles with shift+/", async () => {
  const app = await stage();
  expect(app.count("id:shortcuts-modal")).toBe(0);
  await app.press("label:? Shortcuts");
  expect(app.count("id:shortcuts-modal")).toBe(1);
  expect(app.texts()).toContain("Keyboard shortcuts");
  await shot(app, "shortcuts");
  await app.press("label:Close shortcuts");
  expect(app.count("id:shortcuts-modal")).toBe(0);
  await app.keyboard.press("shift+/");
  expect(app.count("id:shortcuts-modal")).toBe(1);
  await app.keyboard.press("v");
  expect(text(app, "id:harness-tool")).toBe("select");
  await app.keyboard.press("t");
  expect(text(app, "id:harness-tool")).toBe("select");
  await app.keyboard.press("shift+/");
  expect(app.count("id:shortcuts-modal")).toBe(0);
  await app.keyboard.press("shift+/");
  await app.keyboard.press("escape");
  expect(app.count("id:shortcuts-modal")).toBe(0);
});

test("a rotated layer snaps by its drawn edges, not its base box", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add rotated bar");
  await app.press("label:Add guide square");
  await app.press("id:overlay-layer-1");
  expect(text(app, "id:harness-selection")).toBe("layer-1");
  const held = await dragAndHold(app, "id:overlay-layer-1", -65, 0);
  if (held) {
    expect([app.count("id:snap-guide"), app.viewStyle("id:snap-guide")?.backgroundColor, near(layer(app, "1")[0], -50)]).toEqual([1, "#4f8cffff", true]);
    await app.drop();
  } else {
    await app.drag("id:overlay-layer-1", { x: -65 });
  }
  expect([near(layer(app, "1")[0], -50), app.count("id:snap-guide")]).toEqual([true, 0]);
});

test("a rotated selected layer screenshots at 1280 by 800 with its eight handles", async () => {
  const app = await open("./stage.tsx", { width: 1280, height: 800, platform: "macos" });
  await app.press("label:100% zoom");
  await app.press("label:Add rotated rect");
  await app.press("id:overlay-layer-1");
  expect(text(app, "id:harness-selection")).toBe("layer-1");
  expect(HANDLES.map((name) => app.count(`id:handle-layer-1-${name}`))).toEqual([1, 1, 1, 1, 1, 1, 1, 1]);
  const handle = app.layout("id:handle-layer-1-se")!;
  expect([near(handle.width, 7, 0.51), near(handle.height, 7, 0.51)]).toEqual([true, true]);
  await ui4Shot(app, "stage");
});

test("wheel zoom keeps the composition point under the pointer, starts from the fitted scale and clamps", () => {
  const box = { width: 1000, height: 600 };
  const pan = { x: 0, y: 0 };
  const fit = stagePlacement("fit", pan, COMP, box);
  expect(near(fit.scale, 3.125, 1e-6) && near(fit.top, 18.75, 1e-6)).toBe(true);
  const point = { x: 700, y: 300 };
  const under = (zoom: "fit" | number, at: { x: number; y: number }): string => {
    const placed = stagePlacement(zoom, at, COMP, box);
    return `${((point.x - placed.left) / placed.scale).toFixed(4)},${((point.y - placed.top) / placed.scale).toFixed(4)}`;
  };
  const before = under("fit", pan);
  const zoomed = wheelZoom("fit", pan, point, box, COMP, -200);
  expect(near(zoomed.zoom as number, 3.75, 1e-9)).toBe(true);
  expect(under(zoomed.zoom, zoomed.pan)).toBe(before);
  const out = wheelZoom(zoomed.zoom, zoomed.pan, point, box, COMP, 500);
  expect(near(out.zoom as number, 1.875, 1e-9)).toBe(true);
  expect(under(out.zoom, out.pan)).toBe(before);
  expect(wheelZoom(8, pan, point, box, COMP, -900).zoom).toBe(8);
  expect(near(wheelZoom(0.05, pan, point, box, COMP, 900).zoom as number, 0.05, 1e-9)).toBe(true);
  expect(wheelZoom("fit", pan, point, box, null, -200)).toEqual({ zoom: "fit", pan });
  const panned = stagePlacement(1, { x: 30, y: -10 }, COMP, box);
  expect([near(panned.left, 370), near(panned.top, 200)]).toEqual([true, true]);
});

test("applyResize anchors the opposite edge, keeps the aspect ratio with shift and never shrinks below a pixel", () => {
  const box = { left: 10, top: 20, right: 110, bottom: 70 };
  expect(applyResize(box, "se", 20, -10, false)).toEqual({ left: 10, top: 20, right: 130, bottom: 60 });
  expect(applyResize(box, "nw", 20, -10, false)).toEqual({ left: 30, top: 10, right: 110, bottom: 70 });
  expect(applyResize(box, "ne", 20, 10, false)).toEqual({ left: 10, top: 30, right: 130, bottom: 70 });
  expect(applyResize(box, "sw", -20, 10, false)).toEqual({ left: -10, top: 20, right: 110, bottom: 80 });
  expect(applyResize(box, "n", 0, 100, false)).toEqual({ left: 10, top: 69, right: 110, bottom: 70 });
  expect(applyResize(box, "w", 500, 0, false)).toEqual({ left: 109, top: 20, right: 110, bottom: 70 });
  expect(applyResize(box, "se", 50, 0, true)).toEqual({ left: 10, top: 20, right: 160, bottom: 95 });
  expect(applyResize(box, "nw", 10, -20, true)).toEqual({ left: -30, top: 0, right: 110, bottom: 70 });
  expect(applyResize(box, "e", -50, 0, true)).toEqual({ left: 10, top: 32.5, right: 60, bottom: 57.5 });
  expect(applyResize(box, "s", 0, 25, true)).toEqual({ left: -15, top: 20, right: 135, bottom: 95 });
});

test("snapOffset pulls a box to the nearest guide line within the margin and reports the lines it met", () => {
  const others = [{ left: 100, top: 50, right: 180, bottom: 90 }];
  const snapped = snapOffset({ left: 63, top: 70, right: 263, bottom: 90 }, others, COMP);
  expect(snapped).toEqual({ dx: -3, dy: 0, vertical: [160], horizontal: [70, 90] });
  expect(snapOffset({ left: 30, top: 30, right: 60, bottom: 60 }, others, COMP, 0)).toEqual({ dx: 0, dy: 0, vertical: [], horizontal: [] });
  expect(snapOffset({ left: 109, top: 181, right: 209, bottom: 231 }, others, COMP, 6)).toEqual({ dx: 1, dy: -1, vertical: [160], horizontal: [180] });
});

test("rotationFor reads degrees clockwise from the top, and the shape paths stay in their box", () => {
  const centre = { x: 100, y: 100 };
  expect([
    rotationFor(centre, { x: 100, y: 50 }), rotationFor(centre, { x: 150, y: 100 }), rotationFor(centre, { x: 100, y: 150 }), rotationFor(centre, { x: 50, y: 100 }), rotationFor(centre, { x: 100, y: 0 }),
  ]).toEqual([0, 90, 180, 270, 0]);
  expect(arrowPath(100, 40)).toBe("M 0 20.00 L 100.00 20.00 M 79.22 8.00 L 100.00 20.00 L 79.22 32.00");
  expect(shapePath("triangle", 100, 50)).toBe("M 50 0 L 100 50 L 0 50 Z");
  expect(shapePath("star", 100, 100)).toBe(
    "M 50.00 0.00 L 63.23 31.80 L 97.55 34.55 L 71.40 56.95 L 79.39 90.45 L 50.00 72.50 L 20.61 90.45 L 28.60 56.95 L 2.45 34.55 L 36.77 31.80 Z",
  );
  expect(shapePath("star", 100, 50)).toBe(
    "M 50.00 0.00 L 56.61 15.90 L 73.78 17.27 L 60.70 28.48 L 64.69 45.23 L 50.00 36.25 L 35.31 45.23 L 39.30 28.48 L 26.22 17.27 L 43.39 15.90 Z",
  );
});

test("the shape mount key carries every value the canvas reads", () => {
  const layer = { ...defaultLayer("shape", "ellipse", 30), id: "layer-1", width: 89.6, height: 72, box: { fill: "#86aaff", stroke: null, strokeWidth: 2, radius: null } };
  expect(shapeKey(layer)).toBe("layer-1-ellipse-86aaff-none-200-8960-7200");
  expect(new Set([shapeKey({ ...layer, box: { ...layer.box, fill: "#34d399" } }), shapeKey({ ...layer, box: { ...layer.box, stroke: "#ffffff", strokeWidth: 4 } }), shapeKey({ ...layer, width: 90 }), shapeKey({ ...layer, shape: "star" }), shapeKey(layer)]).size).toBe(5);
});

test("every shortcut the modal lists is bound, every binding is listed (or is the Shift form of one), and no key is listed twice", () => {
  const listed = SHORTCUT_HELP.flatMap((group) => group.entries.flatMap((entry) => entry.keys)).sort();
  const covered = new Set([...listed, ...listed.map((keystroke) => `shift+${keystroke}`)]);
  expect(boundShortcuts().every((keystroke) => covered.has(keystroke))).toBe(true);
  expect(listed.every((keystroke) => boundShortcuts().includes(keystroke))).toBe(true);
  expect(new Set(listed).size).toBe(listed.length);
});

test("rotatePoint turns a point about a centre clockwise, and inverseRotate undoes it", () => {
  const centre = { x: 100, y: 100 };
  const turned = rotatePoint({ x: 110, y: 100 }, centre, 90);
  expect([close(turned, 100, 110), close(inverseRotate(turned, centre, 90), 110, 100), close(rotatePoint({ x: 110, y: 100 }, centre, 0), 110, 100)]).toEqual([true, true, true]);
  const tilted = inverseRotate({ x: 150, y: 80 }, centre, 30);
  expect(close(rotatePoint(tilted, centre, 30), 150, 80)).toBe(true);
});

test("a 90-degree layer is hit in its drawn box, and its handles and resize follow its own axes", () => {
  const box = { left: -20, top: 40, right: 220, bottom: 160 };
  const placed = { local: 0, left: box.left, top: box.top, width: 240, height: 120, rotation: 90, scale: 1, opacity: 1, blur: 0, wipe: null, iris: null };
  const rect = { ...defaultLayer("shape", "rect", 30), ...placed, id: "layer-1", x: box.left, y: box.top };
  const hit = (point: { x: number; y: number }, rotation = 90): string | null => hitTestLayer([{ ...rect, rotation }], 0, COMP, point)?.id ?? null;
  expect([hit({ x: 200, y: 100 }), hit({ x: 30, y: 100 }), hit({ x: 100, y: 200 }), hit({ x: 100, y: 215 }), hit({ x: 150, y: 100 })]).toEqual([null, null, "layer-1", "layer-1", "layer-1"]);
  expect([hit({ x: 220, y: 100 }, 0), hit({ x: 220.5, y: 100 }, 0), hit({ x: -20, y: 40 }, 0)]).toEqual(["layer-1", null, "layer-1"]);
  const points = gizmoPoints(placed, 1);
  expect([
    close(points.centre, 100, 100),
    close(points.handles.e, 100, 220),
    close(points.handles.n, 160, 100),
    close(points.handles.w, 100, -20),
    close(points.handles.s, 40, 100),
    close(points.handles.ne, 160, 220),
    close(points.handles.sw, 40, -20),
    close(points.rotate, 178, 100),
  ]).toEqual([true, true, true, true, true, true, true, true]);
  const shrunk = resizeRotated(box, "e", 0, -40, 90, false);
  expect([closeBox(shrunk, 0, 20, 200, 140), closeBox(resizeRotated(box, "e", -40, 0, 180, false), -60, 40, 220, 160)]).toEqual([true, true]);
  expect([resizeRotated(box, "e", -40, 0, 0, false), resizeRotated(box, "e", -40, 0, 360, false)]).toEqual([applyResize(box, "e", -40, 0, false), applyResize(box, "e", -40, 0, false)]);
});

test("a rotated layer is hit in its drawn box on the stage, and a corner drag resizes it along its own axes", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add rotated rect");
  const f = frame(app);
  const press = (x: number, y: number): Promise<void> => app.press("id:stage", { position: { x: Math.round(f.left + x), y: Math.round(f.top + y) } });
  await press(100, 90);
  expect([text(app, "id:harness-selection"), app.count("id:gizmo-layer-1")]).toEqual(["", 0]);
  await press(160, 30);
  expect([text(app, "id:harness-selection"), app.count("id:gizmo-layer-1")]).toEqual(["layer-1", 1]);
  await fixShot(app, "rotated-handles");
  await app.press("label:Add rotated square");
  await app.drag("id:handle-layer-2-sw", { x: -40 });
  expect(layer(app, "2").map((value) => Number(value.toFixed(6)))).toEqual([80, 10, 120, 160, 90]);
  await fixShot(app, "rotated-resize");
});

test("a click on one layer of a multi-selection narrows the selection to it, while a drag moves them all", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add star shape");
  await app.press("label:Add ellipse shape");
  await app.press("label:Add arrow shape");
  await app.keyboard.press("mod+a");
  expect(text(app, "id:harness-selection")).toBe("layer-1,layer-2,layer-3");
  await app.press("id:overlay-layer-1");
  expect([text(app, "id:harness-selection"), app.count("id:gizmo-selection"), app.count("id:handle-layer-1-nw")]).toEqual(["layer-1", 0, 1]);
  await app.keyboard.press("mod+a");
  expect(text(app, "id:harness-selection")).toBe("layer-1,layer-2,layer-3");
  await app.drag("id:overlay-layer-1", { x: 20, y: 20 });
  expect([text(app, "id:harness-selection"), layer(app, "1"), layer(app, "2"), layer(app, "3").slice(0, 2)]).toEqual([
    "layer-1,layer-2,layer-3",
    [36, 36, 72, 72, 0],
    [232, 40, 96, 68, 0],
    [120, 132],
  ]);
  await app.keyboard.press("mod+z");
  expect([layer(app, "1"), layer(app, "3").slice(0, 2)]).toEqual([
    [16, 16, 72, 72, 0],
    [100, 112],
  ]);
});

test("resizing a keyframed layer from its w handle keeps the drawn position, and the group gizmo encloses the drawn boxes", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add shape layer");
  await app.press("label:Add sliding title");
  await app.press("label:Seek 30");
  await app.drag("id:handle-layer-2-w", { x: 40 });
  expect([layer(app, "2")[0], layer(app, "2")[2]]).toEqual([140, 60]);
  expect(near(app.layout("id:overlay-layer-2")!.x - app.layout("id:overlay-layer-1")!.x, layer(app, "2")[0] - layer(app, "1")[0], 0.51)).toBe(true);
  await app.keyboard.press("mod+a");
  const union = app.layout("id:gizmo-selection");
  const shape = app.layout("id:overlay-layer-1");
  const title = app.layout("id:overlay-layer-2");
  expect(union).not.toBeNull();
  expect([near(union!.x, Math.min(shape!.x, title!.x), 0.51), near(union!.x + union!.width, Math.max(shape!.x + shape!.width, title!.x + title!.width), 0.51)]).toEqual([true, true]);
});

test("the group gizmo encloses a rotated member's drawn box, with its handles on that box", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add rotated rect");
  await app.press("label:Add shape layer");
  await app.keyboard.press("mod+a");
  expect(text(app, "id:harness-selection")).toBe("layer-1,layer-2");
  expect([layer(app, "1"), layer(app, "2").slice(0, 4)]).toEqual([[80, 50, 160, 80, 90], [115.2, 54, 89.6, 72]]);
  const frameBox = app.layout("id:stage-frame")!;
  const union = app.layout("id:gizmo-selection");
  const shape = app.layout("id:gizmo-layer-2");
  expect([union, shape].every((box) => box !== null)).toBe(true);
  expect([near(union!.x, shape!.x, 1), near(union!.x + union!.width, shape!.x + shape!.width, 1)], "the union spans the shape's own box horizontally").toEqual([true, true]);
  expect([union!.y - frameBox.y, union!.y + union!.height - frameBox.y], "and the rotated rect's drawn height, 10 to 170, not its base box's 50 to 130").toEqual([10, 170]);
  const centre = (name: string): number[] => {
    const handle = app.layout(`id:handle-selection-${name}`)!;
    return [handle.x + handle.width / 2, handle.y + handle.height / 2];
  };
  expect([centre("nw"), centre("se")].flat().map((value, index) => near(value, [union!.x, union!.y, union!.x + union!.width, union!.y + union!.height][index], 2)), "the handles sit on that box's corners (the layout reports whole points)").toEqual([true, true, true, true]);
  await ui6Shot(app, "group-rotated");
});

test("snapping reads the drawn box of a keyframed guide and of the dragged layer", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add shape layer");
  await app.press("label:Add sliding title");
  await app.press("label:Seek 30");
  expect(layer(app, "2").slice(0, 2)).toEqual([32, 60]);
  expect(near(app.layout("id:overlay-layer-2")!.x - app.layout("id:overlay-layer-1")!.x, 100 - 115.2, 0.51)).toBe(true);
  const held = await dragAndHold(app, "id:overlay-layer-1", -20, 0);
  if (held) {
    expect([app.count("id:snap-guide"), text(app, "id:harness-selection")]).toEqual([2, "layer-1"]);
    await fixShot(app, "snap-drawn-edge");
    await app.drop();
  } else {
    await app.drag("id:overlay-layer-1", { x: -20 });
  }
  expect(layer(app, "1")[0]).toBe(100);
  expect(app.count("id:snap-guide")).toBe(0);
  await app.drag("id:overlay-layer-2", { x: -1 });
  expect([layer(app, "2").slice(0, 2), near(app.layout("id:overlay-layer-2")!.x - app.layout("id:overlay-layer-1")!.x, 100 - 100, 0.51)]).toEqual([[32, 54], true]);
  await app.drag("id:rotate-layer-2", { x: 40 });
  expect(near(layer(app, "2")[4], rotationFor({ x: 150, y: 64 }, { x: 190, y: 36 }), 0.6)).toBe(true);
});

test("the snap margin is 6 stage points: 12 composition pixels at 50% and 6 at 100%", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  await app.press("label:Add shape layer");
  await app.keyboard.press("mod+1");
  expect(text(app, "id:harness-zoom")).toBe("0.5");
  await app.drag("id:stage", { x: -37 });
  expect([layer(app, "2")[0], text(app, "id:harness-selection")]).toEqual([32, "layer-2"]);
  await app.keyboard.press("mod+z");
  expect(near(layer(app, "2")[0], 115.2)).toBe(true);
  await app.press("label:100% zoom");
  await app.drag("id:stage", { x: -74 });
  expect(near(layer(app, "2")[0], 41.2)).toBe(true);
});

test("a long title wraps onto several lines centred on its box, as the painter centres the text block", async () => {
  const app = await stage();
  await app.press("label:Add long title");
  await app.press("label:100% zoom");
  const box = app.layout("id:overlay-layer-1")!;
  const text = app.layout("id:overlay-text-layer-1");
  expect(text, "the overlay's text is a view of its own").not.toBeNull();
  expect(text!.height).toBeGreaterThan(box.height);
  expect(text!.height).toBeGreaterThanOrEqual(3 * 16 * 1.2 - 0.01);
  expect([text!.x, text!.width, near(text!.y + text!.height / 2, box.y + box.height / 2)], "the block's middle sits on the box's middle, so it overflows above and below alike").toEqual([box.x, box.width, true]);
  await app.press("label:Add text layer");
  const row = app.layout("id:overlay-layer-2")!;
  const short = app.layout("id:overlay-text-layer-2")!;
  expect([near(short.height, 16 * 1.2, 1), near(short.y + short.height / 2, row.y + row.height / 2), short.y - row.y], "a one-line title sits about (box − line) / 2 = 1.2 below the top, snapped to the pixel grid").toEqual([true, true, 1]);
  await fix3Shot(app, "stage-wrap");
});

test("a badge's label is sized to its text, and the layer's text alignment places it inside the pill", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add left badge");
  const pill = app.layout("id:overlay-layer-1")!;
  const label = app.layout("id:overlay-badge-label-layer-1");
  expect(label, "the badge's label is a view of its own").not.toBeNull();
  expect([pill.width, pill.height, label!.x, label!.width < 180 - 32], "a short label keeps the pill at its stored width; its height is the line plus the padding").toEqual([180, 20 * 1.2 + 32, pill.x + 16, true]);
  await app.press("label:Add right badge");
  const right = app.layout("id:overlay-badge-label-layer-2")!;
  const pill2 = app.layout("id:overlay-layer-2")!;
  expect(near(right.x + right.width, pill2.x + 180 - 16, 0.51), "right-aligned ends at the padding edge").toBe(true);
  await app.press("label:Add badge layer");
  const centre = app.layout("id:overlay-badge-label-layer-3")!;
  const pill3 = app.layout("id:overlay-layer-3")!;
  expect(near(centre.x + centre.width / 2, pill3.x + 90, 0.51), "centred about the pill's middle").toBe(true);
  expect(["left", "center", "right"].map((align) => badgeItemAlign(align as "left" | "center" | "right"))).toEqual(["flex-start", "center", "flex-end"]);
  await fix3Shot(app, "stage-badge-align");
});

test("a badge whose text does not fit its stored box grows to the text on the stage, as the export grows it, with its gizmo on the stored box", async () => {
  const app = await stage();
  await app.press("label:Add grown badge");
  expect([layer(app, "1").slice(0, 4), text(app, "id:harness-zoom")]).toEqual([[100, 50, 103, 73], "fit"]);
  const row = (): { x: number; y: number; width: number; height: number } => app.layout("id:overlay-layer-1")!;
  const label = app.layout("id:overlay-badge-label-layer-1");
  expect(label, "the badge's label is a view of its own").not.toBeNull();
  expect([row().width > 103, row().height >= 73, label!.width > 103 - 2 * 14], "at Fit the body is wider than its stored 103: the text is whole, not ellipsised").toEqual([true, true, true]);
  await ui7Shot(app, "grown-badge-fit");
  await app.press("label:100% zoom");
  const grown = row();
  const gizmo = app.layout("id:gizmo-layer-1");
  expect([near(grown.width, label!.width + 28, 0.51), grown.height >= 73, near(gizmo!.width, 103, 0.51), near(gizmo!.height, 73, 0.51), gizmo!.x, gizmo!.y]).toEqual([true, true, true, true, grown.x, grown.y]);
  await app.press("id:overlay-layer-1");
  expect([text(app, "id:harness-selection"), app.count("id:handle-layer-1-nw")]).toEqual(["layer-1", 1]);
  await ui7Shot(app, "grown-badge");
});

test("the stage clips a grown badge's grown box with the export's iris insets, from the stored halves", async () => {
  const app = await stage();
  await app.press("label:Add grown iris badge");
  await app.press("label:100% zoom");
  const badge: StudioLayer = {
    ...defaultLayer("badge", "rect", 30),
    id: "layer-1",
    x: 100,
    y: 50,
    width: 103,
    height: 73,
    padding: 14,
    duration: 15,
    text: { ...defaultLayer("badge", "rect", 30).text!, text: "Iris badge", fontSize: 30, fontWeight: 600 },
    transitionOut: { kind: "circleIris", duration: 10, easing: "linear" },
  };
  const clipsAt = (frame: number): (string | undefined)[] => {
    const placed = evalLayerAtFrame(badge, frame, COMP)!;
    return [edgeClip(badge, placed, "in"), edgeClip(badge, placed, "out")];
  };
  const row = (): { x: number; y: number; width: number; height: number } => app.layout("id:overlay-layer-1")!;
  expect([clipsAt(0), app.count("id:overlay-clip-out-layer-1"), app.count("id:overlay-clip-in-layer-1"), app.layout("id:overlay-clip-out-layer-1")], "before the out window: the out wrapper on the grown box, clipped to its full extent").toEqual([
    [undefined, "inset(0px 0px 0px 0px round 0px)"],
    1,
    0,
    row(),
  ]);
  for (let step = 0; step < 11; step++) await app.press("label:Next frame");
  expect(text(app, "id:harness-frame")).toBe("11");
  expect(clipsAt(11)).toEqual([undefined, "inset(11.25px 26.25px 11.25px 26.25px round 25.25px)"]);
  const clip = app.layout("id:overlay-clip-out-layer-1");
  const body = app.layout("id:overlay-badge-layer-1");
  expect([app.count("id:overlay-clip-out-layer-1"), app.count("id:overlay-clip-in-layer-1"), clip, body]).toEqual([1, 0, row(), row()]);
  expect(row().width).toBeGreaterThan(103);
  await ui7Shot(app, "grown-badge-iris");
  await app.press("label:Jump to start");
  expect([app.count("id:overlay-clip-out-layer-1"), app.count("id:overlay-layer-1")]).toEqual([1, 1]);
});

test("the stage nests a layer's in and out clips as the export does: the in clip outer, a wrapper on every frame of a clip that has that transition", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add shape layer");
  expect([app.count("id:overlay-clip-in-layer-1"), app.count("id:overlay-clip-out-layer-1"), app.count("id:overlay-layer-1")], "no clip, no wrapper").toEqual([0, 0, 1]);
  await app.press("label:Add wipe-in rect");
  expect([app.count("id:overlay-layer-2"), app.count("id:overlay-clip-in-layer-2"), app.count("id:overlay-clip-out-layer-2")], "an in clip alone: one wrapper, no out wrapper").toEqual([1, 1, 0]);
  await app.press("label:Add two-clip rect");
  for (let step = 0; step < 7; step++) await app.press("label:Next frame");
  expect(text(app, "id:harness-frame")).toBe("7");
  const rect: StudioLayer = {
    ...defaultLayer("shape", "rect", 30),
    id: "layer-3",
    x: 0,
    y: 0,
    width: 400,
    height: 300,
    duration: 15,
    transitionIn: { kind: "wipe", duration: 10, easing: "linear" },
    transitionOut: { kind: "circleIris", duration: 10, easing: "linear" },
  };
  const placed = evalLayerAtFrame(rect, 7, COMP)!;
  expect([edgeClip(rect, placed, "in"), edgeClip(rect, placed, "out")]).toEqual(["inset(0 30.00% 0 0)", "inset(0px 0px 0px 0px round 75px)"]);
  const row = app.layout("id:overlay-layer-3");
  expect([app.count("id:overlay-clip-in-layer-3"), app.count("id:overlay-clip-out-layer-3"), app.layout("id:overlay-clip-in-layer-3"), app.layout("id:overlay-clip-out-layer-3")], "both wrappers, each the row's own box").toEqual([1, 1, row, row]);
  await ui7Shot(app, "two-clips");
  for (let step = 0; step < 5; step++) await app.press("label:Next frame");
  expect(text(app, "id:harness-frame")).toBe("12");
  const wipeRect: StudioLayer = { ...defaultLayer("shape", "rect", 30), id: "layer-2", x: 100, y: 45, width: 120, height: 90, duration: 60, transitionIn: { kind: "wipe", duration: 10, easing: "linear" } };
  const wipeRow = app.layout("id:overlay-layer-2");
  expect([edgeClip(wipeRect, evalLayerAtFrame(wipeRect, 12, COMP)!, "in"), app.count("id:overlay-clip-in-layer-2"), app.layout("id:overlay-clip-in-layer-2")], "past its in window the rect keeps its in wrapper, clipped to the full box").toEqual(["inset(0 0% 0 0)", 1, wipeRow]);
});

test("a stroke layer with a clip transition is clipped to its box on every frame of its clip, as the export clips it: an arrow's round caps sit flush with its box before its iris window", async () => {
  const app = await stage();
  await app.press("label:100% zoom");
  await app.press("label:Add plain arrow");
  await app.press("label:Add iris arrow");
  const arrow = (id: string, transitionOut: StudioTransition | null): StudioLayer => ({ ...defaultLayer("shape", "arrow", 30), id, x: 40, y: 20, width: 240, height: 32, duration: 20, transitionOut });
  const plain = arrow("layer-1", null);
  const caps = arrow("layer-2", { kind: "circleIris", duration: 10, easing: "linear" });
  const outClip = (layer: StudioLayer, frame: number): string | undefined => edgeClip(layer, evalLayerAtFrame(layer, frame, COMP)!, "out");
  const row = app.layout("id:overlay-layer-2");
  expect([outClip(plain, 2), app.count("id:overlay-clip-out-layer-1")], "the same arrow without a transition has no wrapper").toEqual([undefined, 0]);
  expect([outClip(caps, 2), app.count("id:overlay-clip-in-layer-2"), app.layout("id:overlay-clip-out-layer-2")], "before the window: the full-box iris string on the row's box").toEqual(["inset(0px 0px 0px 0px round 0px)", 0, row]);
  for (let step = 0; step < 2; step++) await app.press("label:Next frame");
  expect(text(app, "id:harness-frame")).toBe("2");
  await app.press("id:overlay-layer-2");
  expect([text(app, "id:harness-selection"), app.layout("id:gizmo-layer-2"), app.count("id:overlay-clip-out-layer-2")]).toEqual(["layer-2", row, 1]);
  await ui8Shot(app, "caps-flush");
  for (let step = 0; step < 13; step++) await app.press("label:Next frame");
  expect(text(app, "id:harness-frame")).toBe("15");
  expect([outClip(caps, 15), app.count("id:overlay-clip-out-layer-2")], "inside the window: the iris insets as before").toEqual(["inset(0px 59.47px 0px 59.47px round 9.22px)", 1]);
  await ui8Shot(app, "caps-iris");
});

test("edgeClip derives each edge's clip from its own transition: a wipe or an iris on either edge, the full box outside its window, and both when the kinds match", () => {
  const base = defaultLayer("shape", "rect", 30);
  const wipe: StudioTransition = { kind: "wipe", duration: 10, easing: "linear" };
  const iris: StudioTransition = { kind: "circleIris", duration: 10, easing: "linear" };
  const clips = (patch: Partial<StudioLayer>, frame: number): (string | undefined)[] => {
    const layer = { ...base, id: "layer-1", duration: 60, ...patch };
    const placed = evalLayerAtFrame(layer, frame, COMP)!;
    return [edgeClip(layer, placed, "in"), edgeClip(layer, placed, "out")];
  };
  expect(clips({}, 7)).toEqual([undefined, undefined]);
  expect(clips({ transitionIn: wipe }, 5)).toEqual(["inset(0 50.00% 0 0)", undefined]);
  expect(clips({ transitionIn: wipe }, 12), "past the in window").toEqual(["inset(0 0% 0 0)", undefined]);
  expect(clips({ transitionIn: wipe }, 59)).toEqual(["inset(0 0% 0 0)", undefined]);
  expect(clips({ transitionOut: wipe, duration: 15 }, 0), "before the out window").toEqual([undefined, "inset(0 0% 0 0)"]);
  expect(clips({ transitionOut: wipe, duration: 15 }, 7)).toEqual([undefined, "inset(0 20.00% 0 0)"]);
  expect(clips({ transitionIn: iris, width: 180, height: 40 }, 5)).toEqual(["inset(0px 43.9px 0px 43.9px round 12.77px)", undefined]);
  expect(clips({ transitionIn: iris, width: 180, height: 40 }, 12), "past the in window").toEqual(["inset(0px 0px 0px 0px round 0px)", undefined]);
  expect(clips({ transitionIn: wipe, transitionOut: iris, duration: 15, width: 400, height: 300 }, 3)).toEqual(["inset(0 70.00% 0 0)", "inset(0px 0px 0px 0px round 0px)"]);
  expect(clips({ transitionIn: wipe, transitionOut: iris, duration: 15, width: 400, height: 300 }, 7)).toEqual(["inset(0 30.00% 0 0)", "inset(0px 0px 0px 0px round 75px)"]);
  expect(clips({ transitionIn: wipe, transitionOut: iris, duration: 15, width: 400, height: 300 }, 12)).toEqual(["inset(0 0% 0 0)", "inset(75px 125px 75px 125px round 75px)"]);
  expect(clips({ transitionIn: wipe, transitionOut: wipe, duration: 15 }, 7), "the same kind on both edges keeps each edge's own progress").toEqual(["inset(0 30.00% 0 0)", "inset(0 20.00% 0 0)"]);
  expect(clips({ transitionIn: { kind: "fade", duration: 10, easing: "linear" }, transitionOut: { kind: "blur", duration: 10, easing: "linear" }, duration: 15 }, 7)).toEqual([undefined, undefined]);
});

test("escape closes the shortcuts modal and keeps the selection and the tool", async () => {
  const app = await stage();
  await app.press("label:Add text layer");
  expect([text(app, "id:harness-selection"), text(app, "id:harness-tool")]).toEqual(["layer-1", "select"]);
  await app.keyboard.press("shift+/");
  expect(app.count("id:shortcuts-modal")).toBe(1);
  await app.keyboard.press("escape");
  expect([app.count("id:shortcuts-modal"), text(app, "id:harness-selection"), text(app, "id:harness-tool")]).toEqual([0, "layer-1", "select"]);
  await app.keyboard.press("escape");
  expect(text(app, "id:harness-selection")).toBe("");
});
