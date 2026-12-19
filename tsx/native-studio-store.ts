import { Clipboard, effect, signal, untracked, type Signal } from "nsh";

import type { PlayerState } from "./player";
import {
  exportStudioTsx,
  initialStudioState,
  parseStudioSidecarText,
  reduceStudio,
  serializeStudioSidecar,
  sidecarText,
  sidecarTooLarge,
  type StudioAction,
  type StudioComp,
  type StudioLayer,
  type StudioMarker,
  type StudioState,
  type StudioTab,
  type StudioTool,
} from "./native-studio-state";

export type LoadStatus = "idle" | "loaded" | "missing" | "error";
export type SaveStatus = "idle" | "saving" | "saved" | "error";
export type Mp4Status = "idle" | "rendering" | "done" | "error";

export function saveBlocked(status: LoadStatus, save: SaveStatus): boolean {
  return status === "idle" || status === "error" || save === "saving";
}

export type StudioStore = {
  state: Signal<StudioState>;
  dispatch: (action: StudioAction) => void;
  player: PlayerState;
  comp: () => StudioComp | null;
  layers: () => StudioLayer[];
  markers: () => StudioMarker[];
  selected: () => StudioLayer[];
  selection: () => string[];
  canUndo: () => boolean;
  canRedo: () => boolean;
  dirty: () => boolean;
  tool: () => StudioTool;
  zoom: () => "fit" | number;
  pan: () => { x: number; y: number };
  activeTab: () => StudioTab;
  gesture: () => boolean;
  endGesture: () => void;
  sidecarPath: () => string | null;
  entryPath: () => string | null;
  loadStatus: () => LoadStatus;
  loadError: () => string | null;
  saveStatus: () => SaveStatus;
  saveError: () => string | null;
  editedWhileSaving: () => boolean;
  mp4Status: () => Mp4Status;
  mp4Message: () => string | null;
};

export type StudioStoreOptions = {
  load?: boolean;
  read?: (path: string) => Promise<string>;
  write?: (path: string, text: string) => Promise<void>;
};

type StudioPaths = { entry: string | null; sidecar: string | null };
type Internals = {
  read: (path: string) => Promise<string>;
  write: (path: string, text: string) => Promise<void>;
  loadStatus: Signal<LoadStatus>;
  loadError: Signal<string | null>;
  saveStatus: Signal<SaveStatus>;
  saveError: Signal<string | null>;
  editedWhileSaving: Signal<boolean>;
  inFlight: Promise<void> | null;
  mp4Status: Signal<Mp4Status>;
  mp4Message: Signal<string | null>;
};

const internals = new WeakMap<StudioStore, Internals>();

function studioPaths(): StudioPaths {
  const raw = (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths;
  const record = typeof raw === "object" && raw !== null ? (raw as Record<string, unknown>) : {};
  const text = (value: unknown): string | null => (typeof value === "string" && value.length > 0 ? value : null);
  return { entry: text(record.entry), sidecar: text(record.sidecar) };
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function mp4StatusText(status: Mp4Status, message: string | null): string | null {
  if (status === "idle" || message === null) return null;
  if (status === "rendering") return `Rendering ${message}`;
  if (status === "done") return `Exported ${message}`;
  return `Export failed: ${message}`;
}

function pristine(state: StudioState): boolean {
  return !state.dirty && state.nextId === 1 && state.selectedIds.length === 0 && state.undoStack.length === 0 && state.redoStack.length === 0;
}

async function readFile(path: string): Promise<string> {
  const fs = await import("fs/promises");
  return fs.readFile(path, "utf8");
}

async function writeFile(path: string, text: string): Promise<void> {
  const fs = await import("fs/promises");
  await fs.writeFile(path, text);
}

async function makeDirectory(path: string): Promise<void> {
  const fs = await import("fs/promises");
  await fs.mkdir(path, { recursive: true });
}

function project(player: PlayerState, state: StudioState): void {
  if (state.activeCompId !== null && player.current()?.id !== state.activeCompId) player.selected.set(state.activeCompId);
  if (state.frame !== player.frame()) player.seek(state.frame);
  if (state.playing !== player.playing()) {
    if (state.playing) player.play();
    else player.pause();
  }
  if (state.loop !== player.loop()) player.setLoop(state.loop);
  if (state.rate !== player.rate()) player.setRate(state.rate);
  if (state.inFrame === null && state.outFrame === null) {
    if (player.inPoint() !== null || player.outPoint() !== null) player.clearMarks();
    return;
  }
  if (player.inPoint() !== state.inFrame) player.inPoint.set(state.inFrame);
  if (player.outPoint() !== state.outFrame) player.outPoint.set(state.outFrame);
}

export function createStudioStore(player: PlayerState, options: StudioStoreOptions = {}): StudioStore {
  const state = signal<StudioState>(initialStudioState());
  const loadStatus = signal<LoadStatus>(options.load === false ? "missing" : "idle");
  const loadError = signal<string | null>(null);
  const saveStatus = signal<SaveStatus>("idle");
  const saveError = signal<string | null>(null);
  const editedWhileSaving = signal(false);
  const mp4Status = signal<Mp4Status>("idle");
  const mp4Message = signal<string | null>(null);

  const dispatch = (action: StudioAction): void => {
    const current = untracked(state);
    const next = reduceStudio(current, action);
    if (next === current) return;
    state.set(next);
    // why: the except wording is for changes that overtook a Save; an edit after it settled is plain unsaved work.
    if (next.documents !== current.documents && untracked(saveStatus) !== "saving") editedWhileSaving.set(false);
  };

  effect(() => {
    const snapshot = state();
    untracked(() => project(player, snapshot));
  });

  effect(() => {
    const frame = player.frame();
    const playing = player.playing();
    const loop = player.loop();
    const rate = player.rate();
    const inFrame = player.inPoint();
    const outFrame = player.outPoint();
    const compId = player.current()?.id ?? null;
    untracked(() => {
      const snapshot = state();
      const action: StudioAction = { type: "SYNC_PLAYBACK" };
      let differs = false;
      if (compId !== null && compId !== snapshot.activeCompId) {
        action.compId = compId;
        differs = true;
      }
      if (frame !== snapshot.frame) {
        action.frame = frame;
        differs = true;
      }
      if (playing !== snapshot.playing) {
        action.playing = playing;
        differs = true;
      }
      if (loop !== snapshot.loop) {
        action.loop = loop;
        differs = true;
      }
      if (rate !== snapshot.rate) {
        action.rate = rate;
        differs = true;
      }
      if (inFrame !== snapshot.inFrame) {
        action.inFrame = inFrame;
        differs = true;
      }
      if (outFrame !== snapshot.outFrame) {
        action.outFrame = outFrame;
        differs = true;
      }
      if (differs) dispatch(action);
    });
  });

  effect(() => {
    const entries = player.entries();
    untracked(() => {
      dispatch({
        type: "LOAD_COMPS",
        comps: entries.map((entry) => ({ id: entry.id, width: entry.width, height: entry.height, fps: entry.fps, duration: entry.durationInFrames })),
      });
    });
  });

  const store: StudioStore = {
    state,
    dispatch,
    player,
    comp: () => state().comps.find((comp) => comp.id === state().activeCompId) ?? null,
    layers: () => documentOf(state()).layers,
    markers: () => documentOf(state()).markers,
    selected: () => {
      const snapshot = state();
      const ids = new Set(snapshot.selectedIds);
      return (snapshot.documents[snapshot.activeCompId ?? ""]?.layers ?? []).filter((layer) => ids.has(layer.id));
    },
    selection: () => state().selectedIds,
    canUndo: () => state().undoStack.length > 0,
    canRedo: () => state().redoStack.length > 0,
    dirty: () => state().dirty,
    tool: () => state().tool,
    zoom: () => state().zoom,
    pan: () => state().pan,
    activeTab: () => state().activeTab,
    gesture: () => state().gesture !== null,
    endGesture: () => dispatch({ type: "END_GESTURE" }),
    sidecarPath: () => studioPaths().sidecar,
    entryPath: () => studioPaths().entry,
    loadStatus,
    loadError,
    saveStatus,
    saveError,
    editedWhileSaving,
    mp4Status,
    mp4Message,
  };
  internals.set(store, {
    read: options.read ?? readFile,
    write: options.write ?? writeFile,
    loadStatus,
    loadError,
    saveStatus,
    saveError,
    editedWhileSaving,
    inFlight: null,
    mp4Status,
    mp4Message,
  });
  if (options.load !== false) {
    const path = store.sidecarPath();
    if (path !== null) void loadFrom(store, path);
    else {
      // why: the dev host renders the window before the entry module's body runs, so the wrapper's paths are read in a later microtask.
      queueMicrotask(() => {
        const late = store.sidecarPath();
        if (late !== null) void loadFrom(store, late);
        else loadStatus.set("missing");
      });
    }
  }
  return store;
}

function documentOf(state: StudioState): { layers: StudioLayer[]; markers: StudioMarker[] } {
  return state.documents[state.activeCompId ?? ""] ?? { layers: [], markers: [] };
}

const UNSAVED_SIDECAR = "the sidecar could not be loaded, so it was left unchanged";
const STILL_LOADING = "the sidecar is still loading";

async function loadFrom(store: StudioStore, path: string): Promise<void> {
  const io = internals.get(store);
  if (io === undefined) return;
  // why: the parse yields between macrotasks, so an edit can begin while it runs; loading over one would wipe it, so it is checked before and after.
  const preempted = (): boolean => {
    if (pristine(untracked(store.state))) return false;
    io.loadError.set(`edits began before ${path} loaded, so it was not read; reopen to merge it`);
    io.loadStatus.set("error");
    return true;
  };
  try {
    const text = await io.read(path);
    if (preempted()) return;
    const fpsOf = (id: string): number => untracked(store.state).comps.find((item) => item.id === id)?.fps ?? 30;
    const sidecar = await parseStudioSidecarText(text, fpsOf);
    if (preempted()) return;
    store.dispatch({ type: "LOAD_SIDECAR", documents: sidecar.documents, format: sidecar.format });
    io.loadError.set(null);
    io.loadStatus.set("loaded");
  } catch (error) {
    io.loadError.set(messageOf(error));
    io.loadStatus.set((error as { code?: unknown }).code === "ENOENT" ? "missing" : "error");
  } finally {
    // why: a settled read retires the still-loading refusal, or the status line would keep saying it once the file is in.
    if (untracked(io.saveError) === STILL_LOADING) {
      io.saveStatus.set("idle");
      io.saveError.set(null);
    }
  }
}

export function saveStudioSidecar(store: StudioStore): Promise<void> {
  const io = internals.get(store);
  if (io === undefined) return Promise.resolve();
  // why: two writes in flight can land in either order and leave the older body on disk, so a Save called during one waits for it, then writes the window as it stands then.
  if (io.inFlight !== null) return io.inFlight.then(() => saveStudioSidecar(store));
  const running = writeSidecar(store, io);
  io.inFlight = running;
  const settled = (): void => {
    if (io.inFlight === running) io.inFlight = null;
  };
  void running.then(settled, settled);
  return running;
}

async function writeSidecar(store: StudioStore, io: Internals): Promise<void> {
  const path = store.sidecarPath();
  if (path === null) {
    io.saveError.set("the studio has no sidecar path");
    io.saveStatus.set("error");
    return;
  }
  const load = untracked(io.loadStatus);
  // why: a sidecar that failed to load may hold layers this window cannot show, and one still loading has not shown them yet, so writing over either would erase them.
  const refused = load === "error" ? `${UNSAVED_SIDECAR} (${untracked(io.loadError) ?? "unknown error"})` : load === "idle" ? STILL_LOADING : null;
  if (refused !== null) {
    io.saveError.set(refused);
    io.saveStatus.set("error");
    return;
  }
  io.saveStatus.set("saving");
  io.saveError.set(null);
  io.editedWhileSaving.set(false);
  try {
    const snapshot = untracked(store.state);
    const sidecar = serializeStudioSidecar(snapshot);
    const tooLarge = await sidecarTooLarge(sidecar);
    if (tooLarge !== null) {
      io.saveError.set(tooLarge);
      io.saveStatus.set("error");
      return;
    }
    await io.write(path, sidecarText(sidecar));
    // why: the size count and the write span macrotasks, so an edit can land in between; the file is the snapshot, so that is what the window is judged against.
    store.dispatch({ type: "MARK_SAVED", documents: snapshot.documents });
    io.editedWhileSaving.set(untracked(store.state).dirty);
    io.saveStatus.set("saved");
  } catch (error) {
    io.saveError.set(messageOf(error));
    io.saveStatus.set("error");
  }
}

export async function copyStudioTsx(store: StudioStore): Promise<"written" | "failed" | "requested"> {
  try {
    return await Clipboard.writeText(exportStudioTsx(untracked(store.state)));
  } catch {
    return "failed";
  }
}

function entryDirectory(entry: string): string {
  const cut = Math.max(entry.lastIndexOf("/"), entry.lastIndexOf("\\"));
  return cut < 0 ? "" : entry.slice(0, cut + 1);
}

export function exportStudioMp4(store: StudioStore, outputPath: string): Promise<void> {
  const io = internals.get(store);
  if (io === undefined) return Promise.reject(new Error("the store is gone"));
  io.mp4Status.set("rendering");
  io.mp4Message.set(outputPath);
  const entry = store.entryPath();
  const compId = untracked(store.state).activeCompId;
  if (entry === null || compId === null) {
    const message = entry === null ? "the studio has no entry path" : "the studio has no active composition";
    io.mp4Status.set("error");
    io.mp4Message.set(message);
    return Promise.reject(new Error(message));
  }
  const sidecar = store.sidecarPath() ?? "";
  return new Promise((resolve, reject) => {
    void (async () => {
      try {
        const slash = outputPath.lastIndexOf("/");
        if (slash > 0) await makeDirectory(outputPath.slice(0, slash));
        const process = await import("process");
        const child = process.spawn("supermotion", ["render", entry, "--composition", compId, "--studio", sidecar, "--renderer", "gpu", "-o", outputPath], {
          cwd: entryDirectory(entry),
          lines: true,
        });
        let stderr = "";
        child.on("stderr", (text) => {
          stderr += `${text}\n`;
        });
        child.on("exit", (result) => {
          if (result.code === 0) {
            io.mp4Status.set("done");
            io.mp4Message.set(outputPath);
            resolve();
            return;
          }
          const message = stderr.trim() || result.error || `supermotion render exited with code ${String(result.code)}`;
          io.mp4Status.set("error");
          io.mp4Message.set(message);
          reject(new Error(message));
        });
      } catch (error) {
        const message = messageOf(error);
        io.mp4Status.set("error");
        io.mp4Message.set(message);
        reject(error);
      }
    })();
  });
}

export function outputSuggestions(store: StudioStore): string[] {
  const compId = store.state().activeCompId;
  return store.entryPath() === null || compId === null ? [] : [`out/${compId}.mp4`];
}
