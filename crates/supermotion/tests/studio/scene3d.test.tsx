import { expect, open, test } from "nsh/test";
import { createPreview3dClient, previewPathsFrom, type Preview3dPaths } from "../../../../tsx/three.tsx";

type MockChild = {
  pid: number;
  written: string[];
  killed: boolean;
  emitStdout: (line: string) => void;
  emitStderr: (line: string) => void;
  emitExit: (result: { code: number | null; signal?: string | null; error?: string }) => void;
  on: (event: "stdout" | "stderr" | "exit", handler: (payload: never) => void) => MockChild;
  write: (text: string) => void;
  kill: () => void;
};

function makeMockChild(): MockChild {
  const listeners: Record<"stdout" | "stderr" | "exit", ((payload: never) => void)[]> = {
    stdout: [],
    stderr: [],
    exit: [],
  };
  const child: MockChild = {
    pid: 1,
    written: [],
    killed: false,
    emitStdout: (line) => {
      for (const listener of listeners.stdout) listener(line as never);
    },
    emitStderr: (line) => {
      for (const listener of listeners.stderr) listener(line as never);
    },
    emitExit: (result) => {
      for (const listener of listeners.exit) listener(result as never);
    },
    on: (event, handler) => {
      listeners[event].push(handler);
      return child;
    },
    write: (text) => {
      child.written.push(text);
    },
    kill: () => {
      child.killed = true;
    },
  };
  return child;
}

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

const PATHS: Preview3dPaths = {
  entry: "/app/src/video.tsx",
  appDir: "/app",
  outDir: "/app/.supermotion/preview-3d",
};

test("live preview renders a Scene3D error viewport instead of an empty box when no entry path is published", async () => {
  const app = await open("./scene3d.tsx", { width: 1175, height: 800, platform: "macos" });
  await app.waitUntil(() => app.count("id:scene3d-preview-error") === 1, { timeout: 3000 });
  expect(app.texts().some((t) => t.includes("supermotion preview"))).toBe(true);
});

test("preview studio with no Scene3D mounts no preview viewport", async () => {
  const app = await open("./studio.tsx", { width: 1175, height: 800, platform: "macos" });
  expect(app.count("id:scene3d-preview-image")).toBe(0);
  expect(app.count("id:scene3d-preview-error")).toBe(0);
  expect(app.count("id:scene3d-preview-loading")).toBe(0);
});

test("previewPathsFrom derives appDir and preview-3d outDir from fontsDir or entry", () => {
  expect(
    previewPathsFrom({
      entry: "/proj/src/video.tsx",
      fontsDir: "/proj/.supermotion/fonts",
    }),
  ).toEqual({
    entry: "/proj/src/video.tsx",
    appDir: "/proj",
    outDir: "/proj/.supermotion/preview-3d",
  });
  expect(previewPathsFrom({ entry: "/proj/video.tsx" })).toEqual({
    entry: "/proj/video.tsx",
    appDir: "/proj",
    outDir: "/proj/.supermotion/preview-3d",
  });
  expect(previewPathsFrom({ entry: "C:\\proj\\video.tsx", fontsDir: "C:\\proj\\.supermotion\\fonts" })).toEqual({
    entry: "C:\\proj\\video.tsx",
    appDir: "C:\\proj",
    outDir: "C:\\proj\\.supermotion/preview-3d",
  });
  expect(previewPathsFrom({})).toBeNull();
});

test("preview3d client coalesces rapid scrubs, caches repeat frames, ignores stale ids, and recovers from errors", async () => {
  const children: MockChild[] = [];
  const sceneFiles: { path: string; content: string }[] = [];
  const client = createPreview3dClient({
    spawn: async () => {
      const child = makeMockChild();
      children.push(child);
      return child;
    },
    writeSceneFile: async (path, content) => {
      sceneFiles.push({ path, content });
    },
  });

  const events: string[] = [];
  client.request("s1", '{"f":0}', 320, 180, PATHS, (url) => events.push(`ok:${url}`), (e) => events.push(`err:${e}`));
  await flush();
  expect(children.length).toBe(1);
  expect(children[0].written.length).toBe(1);
  const firstReq = JSON.parse(children[0].written[0]);
  expect(firstReq).toMatchObject({ op: "render", width: 320, height: 180, scene: '{"f":0}' });

  client.request("s1", '{"f":1}', 320, 180, PATHS, (url) => events.push(`ok:${url}`), (e) => events.push(`err:${e}`));
  client.request("s1", '{"f":2}', 320, 180, PATHS, (url) => events.push(`ok:${url}`), (e) => events.push(`err:${e}`));
  client.request("s1", '{"f":3}', 320, 180, PATHS, (url) => events.push(`ok:${url}`), (e) => events.push(`err:${e}`));
  expect(children[0].written.length, "rapid scrubs wait for the active frame").toBe(1);

  children[0].emitStdout(JSON.stringify({ id: 999, ok: true, url: "file:///stale.png" }));
  expect(events, "stale id is ignored").toEqual([]);

  children[0].emitStdout(JSON.stringify({ id: firstReq.id, ok: true, url: "file:///f0.png" }));
  expect(events).toEqual(["ok:file:///f0.png"]);
  expect(children[0].written.length, "coalesced scrub dispatches only the latest frame").toBe(2);
  const latestReq = JSON.parse(children[0].written[1]);
  expect(latestReq.scene).toBe('{"f":3}');

  children[0].emitStdout(JSON.stringify({ id: latestReq.id, ok: false, error: "Mesh: bad geometry" }));
  expect(events).toEqual(["ok:file:///f0.png", "err:Mesh: bad geometry"]);

  client.request("s1", '{"f":0}', 320, 180, PATHS, (url) => events.push(`hit:${url}`), (e) => events.push(`err:${e}`));
  expect(events[2]).toBe("hit:file:///f0.png");
  expect(children[0].written.length, "cached frame does not send IPC").toBe(2);

  const bigScene = `{"pad":"${"x".repeat(600 * 1024)}"}`;
  client.request("s1", bigScene, 320, 180, PATHS, (url) => events.push(`big:${url}`), (e) => events.push(`err:${e}`));
  await flush();
  expect(sceneFiles.length).toBe(1);
  expect(sceneFiles[0].path).toContain("/app/.supermotion/preview-3d/req-");
  const bigReq = JSON.parse(children[0].written[2]);
  expect(bigReq.sceneFile).toBe(sceneFiles[0].path);
  expect(bigReq.scene).toBeUndefined();
  children[0].emitStdout(JSON.stringify({ id: bigReq.id, ok: true, url: "file:///big.png" }));
  expect(events[3]).toBe("big:file:///big.png");

  client.dispose();
  expect(children[0].killed).toBe(true);
});

test("preview3d client reports stderr when the helper exits unexpectedly", async () => {
  let active: MockChild | null = null;
  const client = createPreview3dClient({
    spawn: async () => {
      active = makeMockChild();
      return active;
    },
    writeSceneFile: async () => {},
  });
  let error = "";
  client.request("s1", '{"f":0}', 320, 180, PATHS, () => {}, (message) => { error = message; });
  await flush();
  active!.emitStderr("boom: missing adapter");
  active!.emitExit({ code: 1 });
  expect(error).toContain("boom: missing adapter");
});
