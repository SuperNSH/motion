import { expect, open, test, type App } from "nsh/test";

async function onRealHost(app: App): Promise<boolean> {
  try {
    await app.screenshot();
    return true;
  } catch (error) {
    return /real platform/i.test(error instanceof Error ? error.message : String(error)) ? false : true;
  }
}

test("the studio reads the wrapper's paths after the entry module has run, loads the sidecar and exports an MP4", async () => {
  const app = await open("./store-paths.tsx", { width: 1175, height: 800, platform: "macos" });
  const real = await onRealHost(app);
  const texts = () => app.texts();
  await app.waitUntil(() => texts().some((t) => t === "Loaded" || t.startsWith("Not loaded: filesystem read")), { timeout: 5000 });
  if (real) {
    expect(texts().filter((t) => t === "Loaded").length).toBe(2);
    await app.press("label:Layers tab");
    expect(texts().some((t) => t === "Overlay layers · 1")).toBe(true);
    expect(app.count("label:Select layer From sidecar")).toBe(1);
  } else {
    expect(texts().some((t) => t.startsWith("Not loaded: filesystem read")), "a headless engine cannot read files, and the studio says so").toBe(true);
  }
  await app.press("label:Project tab");
  expect(texts().some((t) => t.endsWith("/store-paths-scene.studio.json")), "the Project tab names the sidecar").toBe(true);
  expect(texts().some((t) => t.startsWith("No entry:"))).toBe(false);
  if (real) {
    expect(app.enabled("label:Export an MP4 with the overlay")).toBe(true);
    await app.press("id:project-export");
    await app.waitUntil(
      () => texts().some((t) => (t.includes("out/main.mp4") && !t.startsWith("Rendering ")) || t.includes("supermotion: ")),
      { timeout: 240_000 },
    );
    const line = texts().find((t) => (t.includes("out/main.mp4") && !t.startsWith("Rendering ")) || t.includes("supermotion: ")) ?? "";
    expect(line, "the export runs supermotion by the granted name, creates out/ and reports the file").toBe("Exported out/main.mp4");
  } else {
    expect([app.enabled("id:top-save"), app.enabled("id:project-save"), app.enabled("label:Export an MP4 with the overlay"), app.enabled("id:project-copy")], "a sidecar that failed to load is not saved over").toEqual([false, false, false, true]);
    expect(texts().some((t) => t.startsWith("Not loaded: filesystem read") && t.endsWith(". The file was left unchanged; Save and Export are off until it loads.")), "the status says what is off and why").toBe(true);
  }
}, 300_000);
