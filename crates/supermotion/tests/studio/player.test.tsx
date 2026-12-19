import { expect, open, test } from "nsh/test";

test("<Player> keeps its stage and transport", async () => {
  const app = await open("./player.tsx", { width: 800, height: 600, platform: "macos" });
  expect(app.shows("text:f 0")).toBe(true);
  for (const label of ["Jump to start", "Previous frame", "Play", "Next frame", "Jump to end", "Loop playback"]) {
    expect(app.count(`label:${label}`)).toBe(1);
  }
  await app.press("label:Jump to end");
  expect(app.shows("text:f 9")).toBe(true);
  await app.press("label:Previous frame");
  expect(app.shows("text:f 8")).toBe(true);
  await app.press("label:Jump to start");
  await app.press("label:Next frame");
  expect(app.shows("text:f 1")).toBe(true);
  await app.press("label:Playback speed 2x");
  expect(app.accessibility("label:Playback speed 2x")?.selected).toBe(true);
});
