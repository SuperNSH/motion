import { expect, open, test, type App } from "nsh/test";

async function shot(app: App, name: string): Promise<void> {
  try {
    await app.screenshot(`/tmp/nsh-native-pro-shell-${name}.png`);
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
  await shot(app, "animate");
  await app.press("label:Sequence scene-two");
  await app.press("label:Inspector tab");
  await app.press("label:100% zoom");
  await app.press("id:overlay-layer-2");
  await app.wait(200);
  await shot(app, "inspector");
  await app.press("label:Project tab");
  await app.press("label:Shortcuts");
  await app.wait(200);
  await shot(app, "shortcuts");
  await app.press("label:Close shortcuts");
  expect(app.count("id:shortcuts-modal")).toBe(0);
});
