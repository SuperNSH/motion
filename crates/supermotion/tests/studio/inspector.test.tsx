import { expect, open, test, type AccessibilityNode, type App } from "nsh/test";
import { exportDisabled } from "../../../../tsx/native-studio-inspector";
import { displayNumber } from "../../../../tsx/native-studio-ui";

async function sidebar(): Promise<App> {
  return open("./inspector.tsx", { width: 1175, height: 800, platform: "macos" });
}

const SHOT_ERROR = "needs a real platform";

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";
const layer = (app: App, id: string): string[] => text(app, `id:harness-layer-${id}`).split(" | ");
const style = (app: App, id: string): string[] => text(app, `id:harness-style-${id}`).split("|");
const numbers = (app: App, id: string): number[] => layer(app, id)[0].split(",").map(Number);
const styleField = (app: App, id: string, key: string): string => style(app, id).find((field) => field.startsWith(`${key}:`))?.slice(key.length + 1) ?? "";
const selected = (app: App, label: string): boolean => app.accessibility(`label:${label}`)?.selected === true;
const has = (app: App, id: string, needle: string): boolean => text(app, `id:harness-layer-${id}`).includes(needle);
const checked = (app: App, label: string): boolean => app.accessibility(`label:${label}`)?.checked === "true";

function labelCounts(app: App): Record<string, number> {
  const counts: Record<string, number> = {};
  const walk = (node: AccessibilityNode): void => {
    if (node.label) counts[node.label] = (counts[node.label] ?? 0) + 1;
    for (const child of node.children) walk(child);
  };
  const root = app.accessibility();
  if (root) walk(root);
  return counts;
}

const repeatedLabels = (app: App): string[] => Object.entries(labelCounts(app)).filter(([, count]) => count > 1).map(([label]) => label);

async function dragSlider(app: App, track: string, label: string, fraction: number): Promise<void> {
  const box = app.layout(track);
  expect(box).not.toBeNull();
  await app.drag(`label:${label}`, { x: Math.round((box?.width ?? 0) * fraction) });
}

async function shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes(SHOT_ERROR)) throw error;
  }
}

async function ui4Shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-ui4-${name}.png`);
  } catch (error) {
    if (!(error instanceof Error) || !error.message.includes(SHOT_ERROR)) throw error;
  }
}

test("the sidebar switches tabs and an empty inspector asks for a layer", async () => {
  const app = await sidebar();
  for (const [label, id] of [
    ["Style tab", "tab-inspector"],
    ["Motion tab", "tab-animate"],
    ["Layers tab", "tab-layers"],
    ["Project tab", "tab-project"],
  ]) {
    expect([app.count(`label:${label}`), app.count(`id:${id}`)], label).toEqual([1, 1]);
  }
  expect([text(app, "id:harness-tab"), app.shows("text:Select a layer to edit it"), app.accessibility("label:Style tab")?.selected]).toEqual(["inspector", true, true]);
  await app.press("label:Motion tab");
  expect([text(app, "id:harness-tab"), app.shows("text:Select a layer to animate it")]).toEqual(["animate", true]);
  await app.press("label:Layers tab");
  expect(text(app, "id:harness-tab")).toBe("layers");
  await app.press("label:Project tab");
  expect(text(app, "id:harness-tab")).toBe("project");
  await app.press("id:tab-inspector");
  expect(text(app, "id:harness-tab")).toBe("inspector");
  expect(app.accessibility("label:Project tab")?.selected).not.toBe(true);
});

test("the inspector edits a text layer's text, preset, size, position, timing, opacity and visibility", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection"), text(app, "id:harness-tab")]).toEqual(["1", "layer-1", "inspector"]);
  expect([app.value("id:inspector-name"), app.value("id:inspector-text"), text(app, "id:font-size-value"), text(app, "id:x-value"), text(app, "id:start-value"), text(app, "id:duration-value")]).toEqual(["Text 1", "Title", "16", "32", "0", "60"]);
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Hello studio");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text")]).toEqual(["Hello studio", "Hello studio"]);
  await dragSlider(app, "id:inspector-font-size", "Size", 0.5);
  expect(Number(text(app, "id:font-size-value"))).toBeGreaterThan(30);
  expect(Number(styleField(app, "1", "size"))).toBe(Number(text(app, "id:font-size-value")));
  await app.press("label:Subtitle preset");
  expect([styleField(app, "1", "size"), styleField(app, "1", "weight")]).toEqual(["11", "500"]);
  await app.press("label:Title preset");
  expect(styleField(app, "1", "weight")).toBe("700");
  await app.press("label:Font Oswald");
  expect([styleField(app, "1", "font"), selected(app, "Font Oswald")]).toEqual(["Oswald", true]);
  await app.press("label:Weight 300");
  expect(styleField(app, "1", "weight")).toBe("300");
  await dragSlider(app, "id:inspector-letter-spacing", "Letter spacing", 0.5);
  expect(Number(text(app, "id:letter-spacing-value"))).toBeGreaterThanOrEqual(2);
  await app.press("label:Align text center");
  expect([styleField(app, "1", "align"), selected(app, "Align text center")]).toEqual(["center", true]);
  await app.press("label:Color #f5b541");
  expect([app.shows("text:#F5B541"), styleField(app, "1", "color")]).toEqual([true, "#f5b541"]);
  expect(text(app, "id:x-value")).toBe("32");
  await dragSlider(app, "id:inspector-x", "X", 0.4);
  expect(Number(text(app, "id:x-value"))).toBeGreaterThanOrEqual(150);
  expect(numbers(app, "1")[2]).toBe(Number(text(app, "id:x-value")));
  await dragSlider(app, "id:inspector-start", "Start", 0.5);
  const start = Number(text(app, "id:start-value"));
  expect(start).toBeGreaterThanOrEqual(28);
  expect(start).toBeLessThanOrEqual(31);
  expect([numbers(app, "1")[0], numbers(app, "1")[1]]).toEqual([start, 60 - start]);
  await dragSlider(app, "id:inspector-duration", "Duration", -1);
  expect([text(app, "id:duration-value"), numbers(app, "1")[1]]).toEqual(["1", 1]);
  await dragSlider(app, "id:inspector-opacity", "Opacity", -1);
  expect([text(app, "id:opacity-value"), numbers(app, "1")[8]]).toEqual(["0%", 0]);
  expect(checked(app, "Layer visible")).toBe(true);
  await app.press("label:Layer visible");
  expect(checked(app, "Layer visible")).toBe(false);
  expect(has(app, "1", "v:0")).toBe(true);
  expect(text(app, "id:harness-dirty")).toBe("true");
  await shot(app, "inspector");
});

test("shape chips, fill, stroke, radius, badge padding, shadow, rotation, scale, lock and the name edit the layer", async () => {
  const app = await sidebar();
  await app.press("label:Add shape layer");
  expect([selected(app, "rect shape"), styleField(app, "1", "shape"), styleField(app, "1", "fill"), text(app, "id:stroke-value"), text(app, "id:radius-value")]).toEqual([true, "rect", "#86aaff", "2", "7"]);
  expect(app.count("id:radius-value")).toBe(1);
  await app.press("label:arrow shape");
  expect([selected(app, "arrow shape"), selected(app, "rect shape"), styleField(app, "1", "shape"), app.count("id:radius-value")]).toEqual([true, false, "arrow", 0]);
  await app.press("label:rect shape");
  expect([app.count("id:radius-value"), text(app, "id:radius-value")]).toEqual([1, "0"]);
  expect(checked(app, "Shape filled")).toBe(true);
  await app.press("label:Shape filled");
  expect([checked(app, "Shape filled"), styleField(app, "1", "fill")]).toEqual([false, "null"]);
  await app.press("label:Shape filled");
  expect(styleField(app, "1", "fill")).toBe("#86aaff");
  expect(text(app, "id:stroke-value")).toBe("2");
  await dragSlider(app, "id:inspector-stroke", "Stroke width", 0.5);
  expect(Number(text(app, "id:stroke-value"))).toBeGreaterThanOrEqual(19);
  expect(styleField(app, "1", "strokeW")).toBe(text(app, "id:stroke-value"));
  await dragSlider(app, "id:inspector-radius", "Radius", -1);
  expect(text(app, "id:radius-value")).toBe("0");
  await app.press("label:Color #f5b541");
  expect(styleField(app, "1", "fill")).toBe("#f5b541");
  expect(checked(app, "Layer shadow")).toBe(false);
  expect(app.count("id:shadow-x-value")).toBe(0);
  await app.press("label:Layer shadow");
  expect(checked(app, "Layer shadow")).toBe(true);
  expect(has(app, "1", "shadow:1")).toBe(true);
  expect([text(app, "id:shadow-y-value"), text(app, "id:shadow-blur-value")]).toEqual(["4", "12"]);

  await dragSlider(app, "id:inspector-rotation", "Rotation", 0.25);
  expect(Math.abs(Number(text(app, "id:rotation-value")) - 180)).toBeLessThanOrEqual(4);
  expect(Math.abs(numbers(app, "1")[6] - 180)).toBeLessThanOrEqual(4);
  await dragSlider(app, "id:inspector-scale", "Scale", -1);
  expect([text(app, "id:scale-value"), numbers(app, "1")[7]]).toEqual(["10%", 0.1]);
  await dragSlider(app, "id:inspector-w", "W", 0.25);
  expect(Number(text(app, "id:w-value"))).toBeGreaterThan(150);
  expect(checked(app, "Lock layer")).toBe(false);
  await app.press("label:Lock layer");
  expect(checked(app, "Unlock layer")).toBe(true);
  expect(has(app, "1", "l:1")).toBe(true);
  await app.press("label:Unlock layer");
  expect(has(app, "1", "l:0")).toBe(true);
  await app.clear("id:inspector-name");
  await app.type("id:inspector-name", "Hero");
  expect(styleField(app, "1", "name")).toBe("Hero");
  await app.press("label:Layers tab");
  expect(app.count("label:Select layer Hero")).toBe(1);
  await app.press("label:Layers: add badge");
  expect([text(app, "id:harness-selection"), styleField(app, "2", "pad"), styleField(app, "2", "shape")]).toEqual(["layer-2", "16", "-"]);
  await dragSlider(app, "id:inspector-padding", "Padding", -1);
  expect(text(app, "id:padding-value")).toBe("0");
  expect(styleField(app, "2", "text")).toBe("Badge");
});

test("the multi-selection header aligns, duplicates and deletes every selected layer", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Add shape layer");
  await app.press("label:Select all");
  expect(text(app, "id:harness-selection")).toBe("layer-1,layer-2");
  expect(app.shows("text:2 layers selected")).toBe(true);
  for (const label of ["Align left", "Align center horizontally", "Align right", "Align top", "Align center vertically", "Align bottom", "Duplicate layer", "Delete layer"]) {
    expect(app.count(`label:${label}`), label).toBe(1);
  }
  expect(app.count("id:inspector-x")).toBe(0);
  const box = (): { left: number; right: number; top: number; bottom: number } => {
    const all = [numbers(app, "1"), numbers(app, "2")];
    return {
      left: Math.min(...all.map((n) => n[2])),
      right: Math.max(...all.map((n) => n[2] + n[4])),
      top: Math.min(...all.map((n) => n[3])),
      bottom: Math.max(...all.map((n) => n[3] + n[5])),
    };
  };
  const before = box();
  await app.press("label:Align left");
  expect([numbers(app, "1")[2], numbers(app, "2")[2]]).toEqual([before.left, before.left]);
  await app.press("label:Align bottom");
  for (const id of ["1", "2"]) {
    const n = numbers(app, id);
    expect(n[3] + n[5]).toBe(before.bottom);
  }
  await app.press("label:Align center vertically");
  for (const id of ["1", "2"]) {
    const n = numbers(app, id);
    expect(Math.abs(n[3] + n[5] / 2 - (before.top + before.bottom) / 2)).toBeLessThan(0.001);
  }
  await app.press("label:Align center horizontally");
  for (const id of ["1", "2"]) {
    const n = numbers(app, id);
    expect(Math.abs(n[2] + n[4] / 2 - (before.left + before.right) / 2)).toBeLessThan(0.001);
  }
  await app.press("label:Align right");
  for (const id of ["1", "2"]) expect(numbers(app, id)[2] + numbers(app, id)[4]).toBe(before.right);
  await app.press("label:Align top");
  for (const id of ["1", "2"]) expect(numbers(app, id)[3]).toBe(before.top);
  await app.press("label:Duplicate layer");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection")]).toEqual(["4", "layer-3,layer-4"]);
  await app.press("label:Delete layer");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-selection"), app.shows("text:Select a layer to edit it")]).toEqual(["2", "", true]);
  await app.press("label:Undo");
  expect(text(app, "id:harness-layers")).toBe("4");
});

test("the Motion tab toggles, eases and deletes keyframes and sets transitions", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Motion tab");
  expect(app.shows("text:Frame 0 · local 0")).toBe(true);
  expect(layer(app, "1").join(" | ")).toContain("kf:x=0,y=0,scale=0,rotation=0,opacity=0");
  await app.press("label:Toggle keyframe on x");
  expect([has(app, "1", "kf:x=1,y=0"), app.value("id:keyframe-value-x-0"), app.count("text:1 keys"), app.count("text:0 keys"), app.shows("text:Edits write a keyframe at the playhead.")]).toEqual([true, "32", 1, 4, true]);
  await app.press("label:Easing of x at 0 easeIn");
  expect([selected(app, "Easing of x at 0 easeIn"), selected(app, "Easing of x at 0 linear")]).toEqual([true, false]);
  await shot(app, "animate");
  await app.press("label:Seek 20");
  expect(app.shows("text:Frame 20 · local 20")).toBe(true);
  await app.press("label:Style tab");
  await dragSlider(app, "id:inspector-x", "X", 0.525);
  const x = Number(text(app, "id:x-value"));
  expect(x).toBeGreaterThanOrEqual(199);
  await app.press("label:Motion tab");
  expect([app.shows(`text:x ${x}`), has(app, "1", "kf:x=2,y=0"), app.value("id:keyframe-value-x-20")]).toEqual([true, true, String(x)]);
  await app.press("label:Delete keyframe x at 0");
  expect([has(app, "1", "kf:x=1,y=0"), app.count("label:Delete keyframe x at 0")]).toEqual([true, 0]);
  expect(has(app, "1", "in:null")).toBe(true);
  await app.press("label:Transition in slideUp");
  expect([has(app, "1", "in:slideUp 12 easeOut"), selected(app, "Transition in slideUp"), app.count("label:In duration")]).toEqual([true, true, 1]);
  expect(text(app, "id:in-duration-value")).toBe("12");
  await dragSlider(app, "id:inspector-in-duration", "In duration", 0.5);
  const duration = Number(text(app, "id:in-duration-value"));
  expect(duration).toBeGreaterThanOrEqual(40);
  await app.press("label:In easing spring");
  expect(has(app, "1", `in:slideUp ${duration} spring`)).toBe(true);
  await app.press("label:Transition out fade");
  expect(has(app, "1", "out:fade 12 easeOut")).toBe(true);
  await app.press("label:No transition in");
  expect([has(app, "1", "in:null"), app.count("label:In duration")]).toEqual([true, 0]);
  await app.press("label:Transition in slideUp");
  await shot(app, "animate-transitions");
});

test("the Motion chips caption transitions and easings with the browser page's words and keep the identifiers in their labels", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Motion tab");
  await app.press("label:Toggle keyframe on x");
  await app.press("label:Transition in slideUp");
  const shown = app.texts();
  for (const caption of ["Fade", "Slide Up", "Slide Down", "Slide Left", "Slide Right", "Scale Pop", "Blur", "Wipe", "Circle Iris", "Linear", "Ease in", "Ease out", "Ease in out", "Spring"]) {
    expect(shown.includes(caption), caption).toBe(true);
  }
  expect(shown.filter((caption) => /^(fade|slideUp|slideDown|slideLeft|slideRight|scalePop|blur|wipe|circleIris|linear|easeIn|easeOut|easeInOut|spring)$/.test(caption))).toEqual([]);
  expect([app.count("label:Transition in slideUp"), app.count("label:Transition out circleIris"), app.count("label:Easing of x at 0 easeInOut"), app.count("label:In easing spring"), app.count("label:In easing easeOut")]).toEqual([1, 1, 1, 1, 1]);
  await app.press("label:Easing of x at 0 easeInOut");
  await app.press("label:In easing spring");
  expect([selected(app, "Easing of x at 0 easeInOut"), selected(app, "Easing of x at 0 linear"), has(app, "1", "in:slideUp 12 spring")]).toEqual([true, false, true]);
});

test("the Filled switch hides for a line or an arrow, which draw a stroke and no fill, and shows for every other shape and a badge", async () => {
  const app = await sidebar();
  await app.press("label:Add shape layer");
  expect(app.count("label:Shape filled")).toBe(1);
  await app.press("label:arrow shape");
  expect([app.count("label:Shape filled"), app.count("label:Stroke width"), styleField(app, "1", "fill")], "an arrow keeps its stroke width and its stored fill").toEqual([0, 1, "#86aaff"]);
  await app.press("label:line shape");
  expect(app.count("label:Shape filled")).toBe(0);
  for (const shape of ["rect", "ellipse", "triangle", "star"]) {
    await app.press(`label:${shape} shape`);
    expect(app.count("label:Shape filled"), shape).toBe(1);
  }
  await app.press("label:Add badge layer");
  expect(app.count("label:Shape filled")).toBe(1);
});

test("the Layers tab lists layers topmost first and reorders, toggles and deletes them", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Add shape layer");
  await app.press("label:Add badge layer");
  await app.press("label:Layers tab");
  expect(app.shows("text:Overlay layers · 3")).toBe(true);
  expect(app.shows("text:0 · 60 frames")).toBe(true);
  const row = (name: string): number => app.layout(`label:Select layer ${name}`)!.y;
  expect(row("Badge 3")).toBeLessThan(row("Shape 2"));
  expect(row("Shape 2")).toBeLessThan(row("Text 1"));
  for (const label of ["Layers: add text", "Layers: add shape", "Layers: add badge", "Seek to sequence scene-two"]) {
    expect(app.count(`label:${label}`), label).toBe(1);
  }
  expect(app.count("label:Bring Badge 3 forward")).toBe(1);
  expect(app.count("label:Bring Text 1 forward")).toBe(0);
  await app.press("label:Send Badge 3 backward");
  expect(text(app, "id:harness-order")).toBe("layer-1,layer-3,layer-2");
  await app.press("label:Select layer Text 1");
  expect(text(app, "id:harness-selection")).toBe("layer-1");
  await app.press("label:Bring Text 1 forward");
  expect(text(app, "id:harness-order")).toBe("layer-3,layer-1,layer-2");
  await app.press("label:Send Text 1 backward");
  expect(text(app, "id:harness-order")).toBe("layer-1,layer-3,layer-2");
  await app.press("label:Send Text 1 backward");
  expect(text(app, "id:harness-order")).toBe("layer-1,layer-3,layer-2");
  await app.press("label:Bring Text 1 to front");
  expect(text(app, "id:harness-order")).toBe("layer-3,layer-2,layer-1");
  await app.press("label:Send Text 1 to back");
  expect(text(app, "id:harness-order")).toBe("layer-1,layer-3,layer-2");
  await app.press("label:Lock Text 1");
  expect([has(app, "1", "l:1"), app.count("label:Unlock Text 1")]).toEqual([true, 1]);
  await app.press("label:Unlock Text 1");
  await app.press("label:Visibility of Text 1");
  expect(has(app, "1", "v:0")).toBe(true);
  await app.press("label:Seek to sequence scene-two");
  expect(text(app, "id:harness-frame")).toBe("20");
  await shot(app, "layers");
  await app.press("label:Style tab");
  await app.press("label:Delete layer");
  expect([text(app, "id:harness-layers"), text(app, "id:harness-order")]).toEqual(["2", "layer-3,layer-2"]);
});

test("the Project tab shows the composition, the sidecar status, the TSX preview and the preview switches", async () => {
  const app = await sidebar();
  await app.press("label:Project tab");
  expect([app.shows("text:320 × 180"), app.shows("text:30 fps"), app.shows("text:60 frames · 00:02.00")]).toEqual([true, true, true]);
  expect([app.count("label:Show composition main"), app.accessibility("label:Show composition main")?.selected]).toEqual([1, true]);
  expect(app.shows("text:No entry: this window was not opened by supermotion preview")).toBe(true);
  expect([app.shows("text:No sidecar yet"), app.shows("text:Unsaved changes"), app.shows("text:Saved")]).toEqual([true, false, false]);
  await app.press("label:Save the sidecar");
  expect([app.shows("text:the studio has no sidecar path"), app.shows("text:Unsaved changes")]).toEqual([true, false]);
  await app.press("label:Layers tab");
  await app.press("label:Layers: add text");
  await app.press("label:Project tab");
  expect(app.shows("text:Unsaved changes")).toBe(true);
  expect(app.accessibility("id:tsx-preview")?.name).toContain('import { Text, View } from "nsh";');
  expect(app.accessibility("id:tsx-preview")?.name).toContain("export function StudioOverlay");
  await app.press("label:Copy the overlay as TSX");
  expect([app.clipboard()?.includes("export function StudioOverlay"), app.texts().filter((t) => t.startsWith("Copied ")).length]).toEqual([true, 1]);
  expect(checked(app, "Safe guides")).toBe(true);
  await app.press("label:Safe guides");
  expect([checked(app, "Safe guides"), text(app, "id:harness-safe")]).toEqual([false, "false"]);
  await app.press("label:Background grid");
  expect([checked(app, "Background grid"), text(app, "id:harness-grid")]).toEqual([true, "true"]);
  await app.press("label:Loop the preview");
  expect([checked(app, "Loop the preview"), text(app, "id:harness-loop")]).toEqual([true, "true"]);
  await shot(app, "project");
});

test("the text and name fields keep a draft: clearing then typing replaces the text, and an empty draft restores the layer's text on blur", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Hello QA");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text")]).toEqual(["Hello QA", "Hello QA"]);
  await app.clear("id:inspector-text");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text")]).toEqual(["", "Hello QA"]);
  await app.type("id:inspector-text", "Title again");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text")]).toEqual(["Title again", "Title again"]);
  await app.clear("id:inspector-text");
  await app.submit("id:inspector-text");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text")]).toEqual(["Title again", "Title again"]);
  await app.clear("id:inspector-name");
  await app.type("id:inspector-name", "Hero");
  expect([app.value("id:inspector-name"), styleField(app, "1", "name")]).toEqual(["Hero", "Hero"]);
  await app.clear("id:inspector-name");
  expect([app.value("id:inspector-name"), styleField(app, "1", "name")]).toEqual(["", "Hero"]);
  await app.type("id:inspector-name", "Villain");
  expect(styleField(app, "1", "name")).toBe("Villain");
  await app.clear("id:inspector-name");
  await app.submit("id:inspector-name");
  expect([app.value("id:inspector-name"), styleField(app, "1", "name")]).toEqual(["Villain", "Villain"]);
  await app.press("label:Undo");
  expect([app.value("id:inspector-name"), styleField(app, "1", "name"), styleField(app, "1", "text")]).toEqual(["Text 1", "Text 1", "Title again"]);
  await app.press("label:Undo");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text")]).toEqual(["Title", "Title"]);
});

test("the Motion tab shows the sampled value at the playhead and stores it when a keyframe is added", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Keyframe x 0 to 300");
  await app.press("label:Seek 15");
  await app.press("label:Motion tab");
  expect([app.shows("text:Frame 15 · local 15"), app.shows("text:x 150")]).toEqual([true, true]);
  await app.press("label:Toggle keyframe on x");
  expect([has(app, "1", "kf:x=3,y=0"), app.shows("text:f15 →"), app.value("id:keyframe-value-x-15")]).toEqual([true, true, "150"]);
});

test("a keyframe's value can be edited and a property un-animated; edits on an animated property write the keyframe at the playhead", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Keyframe x 0 to 300");
  await app.press("label:Motion tab");
  expect(app.value("id:keyframe-value-x-0")).toBe("0");
  expect(app.value("id:keyframe-value-x-30")).toBe("300");
  await app.clear("id:keyframe-value-x-30");
  await app.type("id:keyframe-value-x-30", "900");
  await app.submit("id:keyframe-value-x-30");
  expect([app.value("id:keyframe-value-x-30"), has(app, "1", "kf:x=2,y=0")]).toEqual(["900", true]);
  await app.press("label:Seek 15");
  expect(app.shows("text:x 450")).toBe(true);
  await app.press("label:Style tab");
  await dragSlider(app, "id:inspector-x", "X", 0.1);
  const x = Number(text(app, "id:x-value"));
  expect(x).toBeGreaterThan(0);
  expect(has(app, "1", "kf:x=3,y=0")).toBe(true);
  await app.press("label:Motion tab");
  expect(app.shows(`text:x ${x}`)).toBe(true);
  await app.press("label:Keyframe x 0 to 300");
  await app.press("label:Motion tab");
  expect(has(app, "1", "kf:x=2,y=0")).toBe(true);
  const undoBefore = Number(text(app, "id:harness-undo"));
  await app.press("label:Remove keyframes on x");
  expect([has(app, "1", "kf:x=0,y=0"), app.count("id:keyframe-value-x-0"), app.count("label:Remove keyframes on x"), Number(text(app, "id:harness-undo"))]).toEqual([true, 0, 0, undoBefore + 1]);
  await app.press("label:Undo");
  expect(has(app, "1", "kf:x=2,y=0")).toBe(true);
});

test("a locked layer's inspector controls are disabled while its lock and visibility switches work, and its reorder buttons too", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Lock layer");
  expect(app.enabled("id:inspector-x")).toBe(false);
  expect(app.enabled("id:inspector-text")).toBe(false);
  expect(app.enabled("id:inspector-name")).toBe(false);
  expect(app.enabled("id:inspector-start")).toBe(false);
  expect(app.enabled("id:inspector-opacity")).toBe(false);
  for (const label of ["Shape filled", "Layer shadow", "Color #f5b541", "Title preset", "Font Inter", "Weight 700", "Align text center", "Duplicate layer", "Delete layer", "Remove keyframes on x"]) {
    if (app.count(`label:${label}`) > 0) expect(app.enabled(`label:${label}`), label).toBe(false);
  }
  expect(app.enabled("label:Layer visible")).toBe(true);
  await app.press("label:Layer visible");
  expect(app.accessibility("label:Layer visible")?.checked, "visibility works on a locked layer").toBe("false");
  await app.press("label:Layer visible");
  await app.press("label:Unlock layer");
  expect(app.enabled("id:inspector-x")).toBe(true);
  await app.press("label:Layers tab");
  await app.press("label:Lock Text 1");
  await app.press("label:Select layer Text 1");
  expect(app.enabled("label:Bring Text 1 forward")).toBe(false);
  expect(app.enabled("label:Send Text 1 to back")).toBe(false);
  expect(app.enabled("id:layer-lock-layer-1")).toBe(true);
});

test("the Duration field bakes a transition the shorter clip would re-time", async () => {
  const app = await sidebar();
  await app.press("label:Add shape layer");
  await app.press("label:Motion tab");
  await app.press("label:Transition in fade");
  expect(has(app, "1", "in:fade 12 easeOut")).toBe(true);
  await app.press("label:Style tab");
  await dragSlider(app, "id:inspector-duration", "Duration", -1);
  expect([text(app, "id:duration-value"), has(app, "1", "in:null"), has(app, "1", "rotation=0,opacity=1")]).toEqual(["1", true, true]);
  await app.press("label:Undo");
  expect(has(app, "1", "in:fade 12 easeOut")).toBe(true);
});

test("Export MP4 is disabled without an entry, while a render runs, while a Save is in flight and while the sidecar loads or fails to load", () => {
  expect(exportDisabled({ mp4Status: () => "idle" }, [])).toBe(true);
  expect(exportDisabled({ mp4Status: () => "idle" }, ["out/main.mp4"])).toBe(false);
  expect(exportDisabled({ mp4Status: () => "rendering" }, ["out/main.mp4"])).toBe(true);
  expect(exportDisabled({ mp4Status: () => "done" }, ["out/main.mp4"])).toBe(false);
  expect(exportDisabled({ mp4Status: () => "error" }, ["out/main.mp4"])).toBe(false);
  expect(exportDisabled({ mp4Status: () => "idle", loadStatus: () => "loaded", saveStatus: () => "saving" }, ["out/main.mp4"])).toBe(true);
  expect(exportDisabled({ mp4Status: () => "idle", loadStatus: () => "loaded", saveStatus: () => "saved" }, ["out/main.mp4"])).toBe(false);
  expect(exportDisabled({ mp4Status: () => "idle", loadStatus: () => "error" }, ["out/main.mp4"])).toBe(true);
  expect(exportDisabled({ mp4Status: () => "idle", loadStatus: () => "idle" }, ["out/main.mp4"])).toBe(true);
  expect(exportDisabled({ mp4Status: () => "idle", loadStatus: () => "missing" }, ["out/main.mp4"])).toBe(false);
  expect(exportDisabled({ mp4Status: () => "idle", loadStatus: () => "loaded" }, ["out/main.mp4"])).toBe(false);
});

test("while the sidecar fails to load, Save and Export MP4 are off and Copy TSX stays on, and the window says why", async () => {
  const app = await sidebar();
  await app.press("label:Break the sidecar");
  await app.waitUntil(() => text(app, "id:harness-broken-load") === "error", { timeout: 5000 });
  expect(text(app, "id:harness-broken-load-error")).toBe('main: layers[0].kind must be text, shape, badge or image, got "sticker"');
  await app.press("label:Project tab");
  expect([app.enabled("id:project-save"), app.enabled("id:project-export"), app.enabled("id:project-copy")]).toEqual([false, false, true]);
  expect([app.shows("text:Not loaded"), app.shows('text:Not loaded: main: layers[0].kind must be text, shape, badge or image, got "sticker". The file was left unchanged; Save and Export are off until it loads.')]).toEqual([true, true]);
  await app.press("id:project-copy");
  expect(app.texts().filter((t) => t.startsWith("Copied ")).length).toBe(1);
  await app.press("label:Break the sidecar");
  await app.waitUntil(() => text(app, "id:harness-broken-load") === "", { timeout: 5000 });
  await app.press("label:Project tab");
  expect([app.enabled("id:project-save"), app.enabled("id:project-copy"), app.shows("text:Not loaded")]).toEqual([true, true, false]);
});

test("a sidecar whose read is still pending keeps Save and Export off on the Project tab until it settles, keeps Copy TSX on and says it is loading", async () => {
  const app = await sidebar();
  await app.press("label:Set export paths");
  await app.press("label:Hold a broken sidecar read");
  expect([text(app, "id:harness-held-load"), app.count("id:project-save")]).toEqual(["idle", 0]);
  await app.press("label:Project tab");
  expect([app.enabled("id:project-save"), app.enabled("id:project-export"), app.enabled("id:project-copy"), app.shows("text:Not loaded"), app.shows("text:Loading…")]).toEqual([false, false, true, false, true]);
  await app.press("id:project-copy");
  expect(app.texts().filter((t) => t.startsWith("Copied ")).length).toBe(1);
  await app.press("label:Settle the held sidecar read");
  await app.waitUntil(() => text(app, "id:harness-held-load") === "error", { timeout: 5000 });
  expect(text(app, "id:harness-held-load-error")).toBe('main: layers[0].kind must be text, shape, badge or image, got "sticker"');
  expect([app.accessibility("label:Project tab")?.selected, app.count("id:project-save"), app.enabled("id:project-save"), app.enabled("id:project-export"), app.enabled("id:project-copy")]).toEqual([true, 1, false, false, true]);
  expect([app.shows("text:Not loaded"), app.shows("text:Loading…"), app.shows('text:Not loaded: main: layers[0].kind must be text, shape, badge or image, got "sticker". The file was left unchanged; Save and Export are off until it loads.')]).toEqual([true, false, true]);
});

// why: the words are tied to exact.html by tests/studio_words.rs; this is the behaviour around them.
test("the transform and shadow sliders drag by their labels and read back in the page's units", async () => {
  const app = await sidebar();
  await app.press("label:Add shape layer");
  expect([text(app, "id:scale-value"), text(app, "id:opacity-value")]).toEqual(["100%", "100%"]);
  await app.press("label:Layer shadow");
  const position = [text(app, "id:x-value"), text(app, "id:y-value")];
  await dragSlider(app, "id:inspector-shadow-x", "Shadow X", 0.9);
  await dragSlider(app, "id:inspector-shadow-y", "Shadow Y", -0.9);
  expect([text(app, "id:shadow-x-value"), text(app, "id:shadow-y-value"), text(app, "id:x-value"), text(app, "id:y-value")]).toEqual(["50", "-50", position[0], position[1]]);
  await dragSlider(app, "id:inspector-rotation", "Rotation", 0.25);
  expect(Math.abs(Number(text(app, "id:rotation-value")) - 180)).toBeLessThanOrEqual(4);
  await dragSlider(app, "id:inspector-scale", "Scale", -1);
  expect([text(app, "id:scale-value"), numbers(app, "1")[7]]).toEqual(["10%", 0.1]);
  await dragSlider(app, "id:inspector-opacity", "Opacity", -1);
  expect([text(app, "id:opacity-value"), numbers(app, "1")[8]]).toEqual(["0%", 0]);
  await dragSlider(app, "id:inspector-opacity", "Opacity", 0.5);
  expect([Number(text(app, "id:opacity-value").replace("%", "")) > 40, numbers(app, "1")[8] > 0.4]).toEqual([true, true]);
  await app.press("label:Motion tab");
  await app.press("label:Transition in fade");
  await app.press("label:Transition out fade");
  expect([app.count("label:In duration"), app.count("label:Out duration")]).toEqual([1, 1]);
});

test("on the Style tab with a shadow on, every control has a label of its own: the shadow's Blur is Shadow Blur, beside Appearance's Blur", async () => {
  const app = await sidebar();
  for (const add of ["Add text layer", "Add shape layer", "Add badge layer"]) {
    await app.press(`label:${add}`);
    await app.press("label:Layer shadow");
    expect([app.count("label:Blur"), app.count("label:Shadow Blur"), repeatedLabels(app)], add).toEqual([1, 1, []]);
    await app.press("label:Delete layer");
  }
  await selectSupersetLayer(app, "image-1", "Logo");
  expect([app.count("label:Layer shadow"), app.count("label:Blur"), app.count("label:Shadow Blur"), repeatedLabels(app)]).toEqual([1, 1, 1, []]);
  await dragSlider(app, "id:inspector-shadow-blur", "Shadow Blur", 0.5);
  expect([Math.abs(Number(text(app, "id:shadow-blur-value")) - 108) <= 3, text(app, "id:blur-value")]).toEqual([true, "0"]);
});

const styleHas = (app: App, id: string, needle: string): boolean => text(app, `id:harness-style-${id}`).includes(needle);

async function selectSupersetLayer(app: App, id: string, name: string): Promise<void> {
  await app.press("label:Load the superset sidecar");
  await app.waitUntil(() => text(app, "id:harness-selection") === "" && text(app, "id:harness-undo") === "0", { timeout: 2000 });
  await app.press("label:Layers tab");
  await app.press(`label:Select layer ${name}`);
  await app.waitUntil(() => text(app, "id:harness-selection") === id, { timeout: 2000 });
  await app.press("label:Style tab");
  await app.waitUntil(() => app.value("id:inspector-name") === name && app.count("label:Blend normal") === 1, { timeout: 2000 });
}

test("the Style tab edits blend, blur and backdrop blur as the sidecar keeps them, shows an image's file and fit, and locks them with the layer", async () => {
  const app = await sidebar();
  await selectSupersetLayer(app, "glass", "Glass");
  expect([selected(app, "Blend multiply"), text(app, "id:blur-value"), text(app, "id:backdrop-blur-value"), app.count("label:Blend plus-lighter"), app.count("label:Fit cover")]).toEqual([true, "2", "4", 1, 0]);
  await app.press("label:Blend screen");
  await dragSlider(app, "id:inspector-blur", "Blur", 0.5);
  await dragSlider(app, "id:inspector-backdrop-blur", "Backdrop blur", 1);
  const blur = styleField(app, "glass", "blur");
  expect([styleHas(app, "glass", "blend:screen"), blur !== "" && Math.abs(Number(blur) - 50) <= 3, styleHas(app, "glass", "backdrop:100"), text(app, "id:blur-value")]).toEqual([true, true, true, blur]);
  await app.press("label:Lock layer");
  expect([app.enabled("label:Blend multiply"), app.enabled("label:Blend normal"), app.enabled("label:Blur"), app.enabled("label:Backdrop blur")]).toEqual([false, false, false, false]);
  await app.press("label:Unlock layer");
  await app.waitUntil(() => app.enabled("label:Blend multiply"), { timeout: 2000 });
  await selectSupersetLayer(app, "image-1", "Logo");
  expect([app.value("id:inspector-src"), selected(app, "Fit cover"), app.count("label:Backdrop blur"), app.count("label:Fit scale-down")]).toEqual(["assets/logo.png", true, 0, 1]);
  await app.clear("id:inspector-src");
  await app.type("id:inspector-src", "img/Logo.PNG");
  await app.keyboard.press("Enter");
  expect([styleHas(app, "image-1", "src:img/Logo.PNG"), app.value("id:inspector-src")]).toEqual([true, "img/Logo.PNG"]);
  await app.clear("id:inspector-src");
  await app.type("id:inspector-src", "/etc/passwd");
  await app.keyboard.press("Enter");
  expect([styleHas(app, "image-1", "src:img/Logo.PNG"), app.value("id:inspector-src")], "a path outside the project stays off the sidecar").toEqual([true, "img/Logo.PNG"]);
  await app.press("label:Fit scale-down");
  expect(styleHas(app, "image-1", "fit:scale-down")).toBe(true);
  await app.press("label:Lock layer");
  expect([app.enabled("id:inspector-src"), app.enabled("label:Fit cover")]).toEqual([false, false]);
});

test("an image's Style tab shows its file, fit, radius, stroke colour with a None state and stroke width, edits each as one undo step, locks them with the layer, and has no fill switch or colour swatches", async () => {
  const app = await sidebar();
  await selectSupersetLayer(app, "image-1", "Logo");
  expect([app.count("id:inspector-src"), app.count("label:Fit cover"), text(app, "id:radius-value"), text(app, "id:stroke-value"), app.count("label:Stroke none"), app.count("label:Stroke #34d399")]).toEqual([1, 1, "6", "2", 1, 1]);
  expect([app.count("label:Shape filled"), app.count("label:Color #34d399"), app.count("label:Color #ffffff"), app.texts().includes("Shape"), app.texts().includes("#FFFFFF")], "no fill switch, no colour swatches and no colour caption").toEqual([0, 0, 0, false, false]);
  expect([selected(app, "Stroke none"), selected(app, "Stroke #ffffff"), app.shows("text:#FFFFFF40")], "the stroke readout names the stored colour").toEqual([false, false, true]);
  const undo = Number(text(app, "id:harness-undo"));
  await dragSlider(app, "id:inspector-radius", "Radius", 0.5);
  expect([Number(text(app, "id:radius-value")) > 6, styleField(app, "image-1", "radius") === text(app, "id:radius-value"), text(app, "id:harness-undo")]).toEqual([true, true, String(undo + 1)]);
  await app.press("label:Stroke #34d399");
  expect([styleField(app, "image-1", "stroke"), selected(app, "Stroke #34d399"), app.shows("text:#34D399"), text(app, "id:harness-undo")]).toEqual(["#34d399", true, true, String(undo + 2)]);
  await dragSlider(app, "id:inspector-stroke", "Stroke width", 0.5);
  expect([Number(text(app, "id:stroke-value")) > 2, styleField(app, "image-1", "strokeW") === text(app, "id:stroke-value"), text(app, "id:harness-undo")]).toEqual([true, true, String(undo + 3)]);
  await app.press("label:Stroke none");
  expect([styleField(app, "image-1", "stroke"), selected(app, "Stroke none"), selected(app, "Stroke #34d399"), text(app, "id:harness-undo")]).toEqual(["null", true, false, String(undo + 4)]);
  await app.press("label:Lock layer");
  expect([app.enabled("id:inspector-src"), app.enabled("label:Fit cover"), app.enabled("id:inspector-radius"), app.enabled("label:Stroke none"), app.enabled("label:Stroke #34d399"), app.enabled("id:inspector-stroke")]).toEqual([false, false, false, false, false, false]);
});

test("the Style tab edits a text's style, transform, decoration and max width", async () => {
  const app = await sidebar();
  await selectSupersetLayer(app, "note", "Note");
  expect([selected(app, "Style italic"), selected(app, "Transform uppercase"), app.shows("text:UPPERCASE"), selected(app, "Decoration underline"), app.value("id:inspector-max-width"), app.count("label:No width limit")]).toEqual([true, true, true, true, "100", 1]);
  await app.press("label:Style normal");
  await app.press("label:Transform capitalize");
  await app.press("label:Decoration line-through");
  await app.clear("id:inspector-max-width");
  await app.type("id:inspector-max-width", "240");
  await app.keyboard.press("Enter");
  expect([styleHas(app, "note", "style:normal"), styleHas(app, "note", "transform:capitalize"), styleHas(app, "note", "decoration:line-through"), styleHas(app, "note", "maxW:240")]).toEqual([true, true, true, true]);
  await app.press("label:No width limit");
  expect([styleHas(app, "note", "maxW:-"), app.value("id:inspector-max-width")]).toEqual([true, "200"]);
  await app.press("label:Lock layer");
  expect([app.enabled("label:Style italic"), app.enabled("label:Decoration none"), app.enabled("id:inspector-max-width"), app.enabled("label:No width limit")]).toEqual([false, false, false, false]);
});

test("a gradient fill reads as one, with its angle and stops, and a colour can replace it", async () => {
  const app = await sidebar();
  await selectSupersetLayer(app, "glass", "Glass");
  expect([app.shows("text:Gradient"), app.shows("text:90° · #ff0000 0% · #0000ff 100%"), app.count("label:Use a colour instead"), app.count("label:Shape filled")]).toEqual([true, true, 1, 1]);
  expect(app.shows("text:#FF0000"), "the colour section shows the gradient's first stop").toBe(true);
  await app.press("label:Use a colour instead");
  expect([styleField(app, "glass", "fill"), app.shows("text:Gradient"), app.count("label:Use a colour instead")]).toEqual(["#ff0000", false, 0]);
  await app.press("label:Color #34d399");
  expect(styleField(app, "glass", "fill")).toBe("#34d399");
  await selectSupersetLayer(app, "tag", "Tag");
  expect([app.shows("text:Gradient"), app.shows("text:0° · #ff0000 0% · #0000ff 100%")]).toEqual([true, true]);
  await app.press("label:Use a colour instead");
  expect(styleField(app, "tag", "fill")).toBe("#ff0000");
});

test("each sidebar tab scrolls on its own, so a switch starts at the top", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  const tabs = app.layout("id:tab-inspector")!;
  const top = tabs.y + tabs.height;
  await app.press("label:Motion tab");
  await app.scroll("label:Transition out fade", 400);
  await app.press("label:Style tab");
  const name = app.layout("id:inspector-name");
  expect(name, "the name field is on screen").not.toBeNull();
  expect([name!.clipped, name!.hidden, name!.y >= top, name!.y + name!.height <= 800]).toEqual([false, false, true, true]);
  await app.scroll("label:Caption preset", 400);
  await app.press("label:Motion tab");
  const header = app.layout("text:Frame 0 · local 0");
  expect(header, "the Motion tab starts at its top").not.toBeNull();
  expect([header!.clipped, header!.y >= top]).toEqual([false, true]);
});

test("the transition length field spans MAX_TRANSITION", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Long transition in");
  await app.press("label:Motion tab");
  expect([text(app, "id:in-duration-value"), has(app, "1", "in:fade 180 easeOut")]).toEqual(["180", true]);
  await dragSlider(app, "id:inspector-in-duration", "In duration", 0.5);
  expect([text(app, "id:in-duration-value"), has(app, "1", "in:fade 240 easeOut")]).toEqual(["240", true]);
  await dragSlider(app, "id:inspector-in-duration", "In duration", -1);
  expect([text(app, "id:in-duration-value"), has(app, "1", "in:fade 1 easeOut")]).toEqual(["1", true]);
});

test("Export MP4 saves the sidecar first, refuses to spawn after a failed save and reports the export in words", async () => {
  const app = await sidebar();
  await app.press("label:Set export paths");
  await app.press("label:Add text layer");
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Exported edit");
  await app.press("label:Project tab");
  expect([app.texts().some((t) => t === "/tmp/nsp-inspector/scene.studio.json"), app.enabled("label:Export an MP4 with the overlay")]).toEqual([true, true]);
  await app.press("id:project-export");
  await app.waitUntil(() => text(app, "id:harness-mp4").startsWith("error|"), { timeout: 5000 });
  expect([text(app, "id:harness-save-log"), text(app, "id:harness-save-status")]).toEqual(["idle:Exported edit", "saved"]);
  const failed = text(app, "id:project-mp4");
  expect(failed.startsWith("Export failed: ") && failed.length > "Export failed: ".length + 3, failed).toBe(true);
  expect(app.spanStyle(`text:${failed}`).color).toBe("#fb7185ff");
  const failedStatus = text(app, "id:harness-mp4");
  await app.press("label:Fail saves");
  await app.press("id:project-export");
  await app.waitUntil(() => text(app, "id:project-export-error") !== "", { timeout: 5000 });
  expect([text(app, "id:project-export-error"), app.spanStyle("text:Export needs the sidecar: disk full").color]).toEqual(["Export needs the sidecar: disk full", "#fb7185ff"]);
  expect([app.count("id:project-mp4"), text(app, "id:harness-mp4"), text(app, "id:harness-save-status")]).toEqual([1, failedStatus, "error"]);
});

test("a long export failure shows at least its first 160 characters", async () => {
  const app = await sidebar();
  await app.press("label:Project tab");
  await app.press("label:Long mp4 failure");
  const message = text(app, "id:project-mp4");
  expect(message.startsWith("Export failed: ") && message.length >= 200, message).toBe(true);
  const box = app.layout("id:project-mp4")!;
  expect(box.height, `${message.length} characters in ${JSON.stringify(box)}`).toBeGreaterThanOrEqual(54);
});

test("one drag of an inspector slider is one undo step", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  const undo = Number(text(app, "id:harness-undo"));
  await dragSlider(app, "id:inspector-x", "X", 0.1);
  const dragged = Number(text(app, "id:x-value"));
  expect(dragged).toBeGreaterThan(32);
  expect([Number(text(app, "id:harness-undo")), text(app, "id:harness-dirty")]).toEqual([undo + 1, "true"]);
  await app.press("label:Undo");
  expect([text(app, "id:x-value"), Number(text(app, "id:harness-undo"))]).toEqual(["32", undo]);
  await app.press("label:Motion tab");
  await app.press("label:Transition in slideUp");
  const before = Number(text(app, "id:harness-undo"));
  await dragSlider(app, "id:inspector-in-duration", "In duration", 0.5);
  expect(Number(text(app, "id:in-duration-value"))).toBeGreaterThanOrEqual(40);
  expect(Number(text(app, "id:harness-undo"))).toBe(before + 1);
  await app.press("label:Undo");
  expect([text(app, "id:in-duration-value"), Number(text(app, "id:harness-undo"))]).toEqual(["12", before]);
});

test("a typing session on the text field is one undo step whatever its length, and so is one on the name field", async () => {
  const app = await sidebar();
  await app.press("label:Add badge layer");
  const undo = Number(text(app, "id:harness-undo"));
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Iris badge");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Iris badge", "Iris badge", String(undo + 1)]);
  await app.press("label:Undo");
  expect([app.value("id:inspector-text"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Badge", "Badge", String(undo)]);
  await app.press("label:Redo");
  expect(styleField(app, "1", "text")).toBe("Iris badge");
  await app.clear("id:inspector-name");
  await app.type("id:inspector-name", "Lower third");
  expect([app.value("id:inspector-name"), styleField(app, "1", "name"), text(app, "id:harness-undo")]).toEqual(["Lower third", "Lower third", String(undo + 2)]);
  await app.press("label:Undo");
  expect([app.value("id:inspector-name"), styleField(app, "1", "name"), styleField(app, "1", "text")]).toEqual(["Badge 1", "Badge 1", "Iris badge"]);
});

test("a typing session ends on submit, and one left without a blur swallows neither the next chip nor a slider drag", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  const undo = Number(text(app, "id:harness-undo"));
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Iris badge");
  await app.submit("id:inspector-text");
  expect([styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Iris badge", String(undo + 1)]);
  await app.press("label:Weight 300");
  expect(text(app, "id:harness-undo")).toBe(String(undo + 2));
  await app.press("label:Undo");
  expect([styleField(app, "1", "weight"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["700", "Iris badge", String(undo + 1)]);
  await app.type("id:inspector-text", " again");
  expect([styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Iris badge again", String(undo + 2)]);
  await dragSlider(app, "id:inspector-x", "X", 0.4);
  expect([Number(text(app, "id:x-value")) > 150, text(app, "id:harness-undo")]).toEqual([true, String(undo + 3)]);
  await app.press("label:Undo");
  expect([text(app, "id:x-value"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["32", "Iris badge again", String(undo + 2)]);
});

test("a gesture another editor left open ends at the Inspector's next chip, typing session or drag, each its own undo step", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  const undo = Number(text(app, "id:harness-undo"));
  await app.press("label:Leave a gesture open");
  expect([styleField(app, "1", "weight"), text(app, "id:harness-undo")]).toEqual(["300", String(undo + 1)]);
  await app.press("label:Weight 500");
  expect(text(app, "id:harness-undo")).toBe(String(undo + 2));
  await app.press("label:Undo");
  expect([styleField(app, "1", "weight"), text(app, "id:harness-undo")]).toEqual(["300", String(undo + 1)]);
  await app.press("label:Leave a gesture open");
  expect([styleField(app, "1", "weight"), text(app, "id:harness-undo")]).toEqual(["600", String(undo + 2)]);
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "Iris badge");
  expect([styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Iris badge", String(undo + 3)]);
  await app.press("label:Undo");
  expect([styleField(app, "1", "text"), styleField(app, "1", "weight"), text(app, "id:harness-undo")]).toEqual(["Title", "600", String(undo + 2)]);
  await app.press("label:Leave a gesture open");
  expect([styleField(app, "1", "weight"), text(app, "id:harness-undo")]).toEqual(["300", String(undo + 3)]);
  await dragSlider(app, "id:inspector-x", "X", 0.4);
  expect([Number(text(app, "id:x-value")) > 150, text(app, "id:harness-undo")]).toEqual([true, String(undo + 4)]);
  await app.press("label:Undo");
  expect([text(app, "id:x-value"), styleField(app, "1", "weight"), text(app, "id:harness-undo")]).toEqual(["32", "300", String(undo + 3)]);
});

test("a keyframe value typed into the Motion tab is one undo step whatever its length, and the edit after it is its own step", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Motion tab");
  await app.press("label:Toggle keyframe on x");
  const undo = Number(text(app, "id:harness-undo"));
  expect([app.value("id:keyframe-value-x-0"), undo]).toEqual(["32", 2]);
  await app.clear("id:keyframe-value-x-0");
  await app.type("id:keyframe-value-x-0", "120");
  expect([app.value("id:keyframe-value-x-0"), has(app, "1", "kf:x=1,y=0"), text(app, "id:harness-undo")], "three digits, one step").toEqual(["120", true, String(undo + 1)]);
  await app.press("label:Undo");
  expect([app.value("id:keyframe-value-x-0"), has(app, "1", "kf:x=1,y=0"), text(app, "id:harness-undo")], "one undo restores the value and keeps the key").toEqual(["32", true, String(undo)]);
  await app.press("label:Redo");
  expect(app.value("id:keyframe-value-x-0")).toBe("120");
  await app.press("label:Easing of x at 0 easeIn");
  expect(text(app, "id:harness-undo")).toBe(String(undo + 2));
  await app.press("label:Undo");
  expect([app.value("id:keyframe-value-x-0"), selected(app, "Easing of x at 0 linear"), text(app, "id:harness-undo")]).toEqual(["120", true, String(undo + 1)]);
});

test("a keyframe value typed while the text field's session is left open is its own undo step: Enter ends it, and one undo reverts only the keyframe", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Motion tab");
  await app.press("label:Toggle keyframe on y");
  await app.press("label:Style tab");
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "abc");
  const undo = Number(text(app, "id:harness-undo"));
  expect([styleField(app, "1", "text"), undo]).toEqual(["abc", 3]);
  await app.press("label:Motion tab");
  await app.clear("id:keyframe-value-y-0");
  await app.type("id:keyframe-value-y-0", "77");
  await app.submit("id:keyframe-value-y-0");
  expect([app.value("id:keyframe-value-y-0"), has(app, "1", ",y=1,"), text(app, "id:harness-undo")]).toEqual(["77", true, String(undo + 1)]);
  await app.press("label:Undo");
  expect([app.value("id:keyframe-value-y-0"), styleField(app, "1", "text"), has(app, "1", ",y=1,"), text(app, "id:harness-undo")], "one undo reverts only the keyframe").toEqual(["79.2", "abc", true, String(undo)]);
  await app.press("label:Undo");
  expect([styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Title", String(undo - 1)]);
});

test("a text-typing session left open swallows neither the Layers tab's reorder icons, its eye nor its lock: each is one undo step that reverts only itself", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Add shape layer");
  await app.press("label:Layers tab");
  await app.press("label:Select layer Text 1");
  await app.press("label:Style tab");
  await app.clear("id:inspector-text");
  await app.type("id:inspector-text", "abc");
  const undo = Number(text(app, "id:harness-undo"));
  expect([styleField(app, "1", "text"), text(app, "id:harness-selection"), undo]).toEqual(["abc", "layer-1", 3]);
  await app.press("label:Layers tab");
  await app.press("label:Bring Text 1 forward");
  expect([text(app, "id:harness-order"), text(app, "id:harness-undo")]).toEqual(["layer-2,layer-1", String(undo + 1)]);
  await app.press("label:Undo");
  expect([text(app, "id:harness-order"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["layer-1,layer-2", "abc", String(undo)]);
  await app.press("label:Visibility of Text 1");
  expect([has(app, "1", "v:0"), text(app, "id:harness-undo")]).toEqual([true, String(undo + 1)]);
  await app.press("label:Undo");
  expect([has(app, "1", "v:1"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual([true, "abc", String(undo)]);
  await app.press("label:Lock Text 1");
  expect([has(app, "1", "l:1"), text(app, "id:harness-undo")]).toEqual([true, String(undo + 1)]);
  await app.press("label:Undo");
  expect([has(app, "1", "l:0"), styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual([true, "abc", String(undo)]);
  await app.press("label:Undo");
  expect([styleField(app, "1", "text"), text(app, "id:harness-undo")]).toEqual(["Title", String(undo - 1)]);
});

test("the Transform fields read a keyframed property at the playhead", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Keyframe x 32 to 100");
  expect([text(app, "id:x-value"), text(app, "id:y-value")]).toEqual(["32", "79"]);
  await app.press("label:Seek 30");
  expect([text(app, "id:x-value"), text(app, "id:w-value"), numbers(app, "1")[2]]).toEqual(["100", "256", 32]);
  await app.press("label:Motion tab");
  expect(app.shows("text:x 100")).toBe(true);
  await app.press("label:Seek 15");
  expect(app.shows("text:x 66")).toBe(true);
});

test("a locked layer's Motion tab controls are disabled, and pressing one changes nothing", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Keyframe x 0 to 300");
  await app.press("label:Long transition in");
  await app.press("label:Lock layer");
  await app.press("label:Motion tab");
  for (const label of ["Toggle keyframe on x", "Remove keyframes on x", "Delete keyframe x at 0", "Easing of x at 0 easeIn", "Transition in fade", "No transition in", "Transition out fade", "In easing spring"]) {
    expect(app.enabled(`label:${label}`), label).toBe(false);
  }
  expect([app.enabled("id:keyframe-value-x-30"), app.enabled("id:inspector-in-duration")]).toEqual([false, false]);
  await expect(app.press("label:Transition in slideUp")).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });
  expect([has(app, "1", "in:fade 180 easeOut"), has(app, "1", "kf:x=2,y=0")]).toEqual([true, true]);
  await app.press("label:Style tab");
  await app.press("label:Unlock layer");
  await app.press("label:Motion tab");
  expect([app.enabled("label:Transition in slideUp"), app.enabled("id:keyframe-value-x-30")]).toEqual([true, true]);
});

test("the keyframe value field shows a rounded value in a field wide enough, and keeps the stored value until it is edited", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Noisy keyframe");
  await app.press("label:Motion tab");
  expect([app.value("id:keyframe-value-x-30"), has(app, "1", "51.41000000000001"), app.layout("id:keyframe-value-x-30")?.width]).toEqual(["51.41", true, 96]);
  await app.clear("id:keyframe-value-x-30");
  await app.type("id:keyframe-value-x-30", "60.5");
  await app.submit("id:keyframe-value-x-30");
  expect([app.value("id:keyframe-value-x-30"), has(app, "1", "kf:x=1,y=0"), has(app, "1", "eval:60.5,")]).toEqual(["60.5", true, true]);
  await app.press("label:Seek 30");
  expect(app.shows("text:x 60.5")).toBe(true);
});

test("a keyframe value typed with more than two decimals reads back rounded once committed, while the stored value keeps what was typed", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Keyframe x 0 to 300");
  await app.press("label:Motion tab");
  await app.clear("id:keyframe-value-x-30");
  await app.type("id:keyframe-value-x-30", "0.30000000000000004");
  expect(app.value("id:keyframe-value-x-30")).toBe("0.30000000000000004");
  await app.submit("id:keyframe-value-x-30");
  expect([app.value("id:keyframe-value-x-30"), has(app, "1", "kf:x=2,y=0")]).toEqual(["0.3", true]);
  await app.press("label:Seek 30");
  expect([app.shows("text:x 0.3"), has(app, "1", "eval:0.30000000000000004,")], "the header rounds, the key keeps the typed value").toEqual([true, true]);
  await app.clear("id:keyframe-value-x-30");
  await app.type("id:keyframe-value-x-30", "1.23456");
  await app.submit("id:keyframe-value-x-30");
  expect([app.value("id:keyframe-value-x-30"), has(app, "1", "eval:1.23456,")]).toEqual(["1.23", true]);
});

test("the Color section recolours the stroke a line or an arrow draws with, and keeps editing the fill of every other shape", async () => {
  const app = await sidebar();
  await app.press("label:Add shape layer");
  await app.press("label:arrow shape");
  expect([app.shows("text:#86AAFF"), styleField(app, "1", "stroke"), styleField(app, "1", "fill")], "an unfilled-stroke arrow reads the colour it draws with").toEqual([true, "null", "#86aaff"]);
  await app.press("label:Color #fb7185");
  expect([app.shows("text:#FB7185"), styleField(app, "1", "stroke"), styleField(app, "1", "fill")]).toEqual([true, "#fb7185", "#86aaff"]);
  await app.press("label:line shape");
  await app.press("label:Color #34d399");
  expect([app.shows("text:#34D399"), styleField(app, "1", "stroke"), styleField(app, "1", "fill")]).toEqual([true, "#34d399", "#86aaff"]);
  await app.press("label:rect shape");
  await app.press("label:Color #f5b541");
  expect([app.shows("text:#F5B541"), styleField(app, "1", "stroke"), styleField(app, "1", "fill")], "a rect edits its fill").toEqual([true, "#34d399", "#f5b541"]);
  await app.press("label:ellipse shape");
  await app.press("label:Color #2dd4bf");
  expect([styleField(app, "1", "stroke"), styleField(app, "1", "fill")]).toEqual(["#34d399", "#2dd4bf"]);
  await app.press("label:star shape");
  await app.press("label:Color #a78bfa");
  expect([styleField(app, "1", "stroke"), styleField(app, "1", "fill")]).toEqual(["#34d399", "#a78bfa"]);
  await app.press("label:triangle shape");
  await app.press("label:Color #f97316");
  expect([styleField(app, "1", "stroke"), styleField(app, "1", "fill")]).toEqual(["#34d399", "#f97316"]);
});

test("the Layers tab keeps the align icons and a selected layer's reorder icons on one row each", async () => {
  const app = await sidebar();
  await app.press("label:Add text layer");
  await app.press("label:Layers tab");
  const tops = (labels: string[]): number[] => labels.map((label) => app.layout(`label:${label}`)!.y);
  const align = tops(["Align left", "Align center horizontally", "Align right", "Align top", "Align center vertically", "Align bottom"]);
  const reorder = tops(["Bring Text 1 forward", "Send Text 1 backward", "Bring Text 1 to front", "Send Text 1 to back"]);
  expect([new Set(align).size, new Set(reorder).size]).toEqual([1, 1]);
  expect(Math.max(...align)).toBeLessThan(Math.min(...reorder));
  const sizes = ["Align left", "Align bottom", "Bring Text 1 forward", "Send Text 1 to back"].map((label) => {
    const box = app.layout(`label:${label}`)!;
    return [box.width, box.height];
  });
  expect(sizes).toEqual([[28, 28], [28, 28], [28, 28], [28, 28]]);
  expect([app.texts().includes("Left"), app.texts().includes("Move up"), app.texts().includes("To front")]).toEqual([false, false, false]);
  const rowOpacity = (): number => app.viewStyle("label:Select layer Text 1")?.opacity ?? -1;
  expect(rowOpacity()).toBe(1);
  await app.press("label:Visibility of Text 1");
  expect(Math.abs(rowOpacity() - 0.55)).toBeLessThan(1e-6);
  await app.press("label:Lock Text 1");
  expect(app.spanStyle("text:▣").color).toBe("#f5b541ff");
});

test("displayNumber rounds to two decimals, drops trailing zeros and never shows a negative zero", () => {
  expect([51.41000000000001, 0.1 + 0.2, 120, -0, 1.005, -1536.5, 0.155, 2.5].map(displayNumber)).toEqual(["51.41", "0.3", "120", "0", "1", "-1536.5", "0.16", "2.5"]);
});

test("the Style, Layers and locked Motion tabs screenshot at 1280 by 800", async () => {
  const app = await open("./inspector.tsx", { width: 1280, height: 800, platform: "macos" });
  await app.press("label:Add text layer");
  await app.press("label:Layer shadow");
  await ui4Shot(app, "style");
  await app.scroll("label:Color #f5b541", 600);
  await ui4Shot(app, "style-transform");
  const rotate = app.layout("label:Rotation");
  expect(rotate, "the Rotation field is on screen").not.toBeNull();
  expect(rotate!.clipped).toBe(false);
  await app.press("label:Style tab");
  await app.press("label:Add shape layer");
  await app.press("label:Layers tab");
  await app.press("label:Visibility of Text 1");
  await app.press("label:Lock Text 1");
  await ui4Shot(app, "layers");
  await app.press("label:Lock Shape 2");
  await app.press("label:Motion tab");
  await ui4Shot(app, "motion-locked");
  expect(app.enabled("label:Toggle keyframe on x")).toBe(false);
});
