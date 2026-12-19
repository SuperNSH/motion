import { context, View, type JSX } from "nsh";

import type { CaptionWord } from "./caption-io";
import type { SoundProps } from "./gain";
import { ConfigContext } from "./host";
import { Audio, Sequence } from "./index";

export type VoiceSceneTiming = { id: string; text: string; start: number; end: number; words: CaptionWord[] };

export type VoiceTimings = { duration: number; wordTiming?: string; scenes: VoiceSceneTiming[] };

export type SceneWindow = { from: number; durationInFrames: number };

export type SceneSlot = { id: string; durationInFrames: number; offset: number };

export type NarrationProps = Omit<SoundProps, "playbackRate"> & {
  timings?: VoiceTimings;
  src: string;
  children?: JSX.Element;
};

export type NarrationSceneProps = { id: string; children?: JSX.Element };

type NarrationState = { timings: VoiceTimings | null; fps: number };

const NarrationContext = context<NarrationState | null>(null);

export function Narration(props: NarrationProps) {
  const config = ConfigContext();
  if ("playbackRate" in props && props.playbackRate !== undefined) {
    throw new Error(
      "<Narration>: playbackRate is not supported: the scene windows are timed at 1x and would drift from the sound"
    );
  }
  const timings = props.timings === undefined ? null : checkTimings(props.timings, "<Narration>");
  if (typeof props.src !== "string" || props.src === "") {
    throw new Error(`<Narration>: src must be the path of the WAV from supermotion voice, got ${describe(props.src)}`);
  }
  const state: NarrationState = { timings, fps: config.fps };
  return (
    <NarrationContext.Provider value={state}>
      <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%" }}>
        <Audio
          src={props.src}
          volume={props.volume}
          fadeIn={props.fadeIn}
          fadeOut={props.fadeOut}
          pan={props.pan}
          pitch={props.pitch}
          lowpass={props.lowpass}
          highpass={props.highpass}
          preservePitch={props.preservePitch}
          loopVolumeCurveBehavior={props.loopVolumeCurveBehavior}
          audioStreamIndex={props.audioStreamIndex}
          voice={props.voice ?? true}
          duckUnderVoice={props.duckUnderVoice}
        />
        {props.children}
      </View>
    </NarrationContext.Provider>
  );
}

export function NarrationScene(props: NarrationSceneProps) {
  const state = NarrationContext();
  if (state === null) throw new Error(`<NarrationScene id="${props.id}"> must be inside <Narration>`);
  if (state.timings === null) {
    throw new Error(`<NarrationScene id="${props.id}"> requires timings on its enclosing <Narration>`);
  }
  const window = sceneWindow(findScene(state.timings, props.id, "<NarrationScene>"), state.fps);
  return (
    <Sequence from={window.from} durationInFrames={window.durationInFrames}>
      {props.children}
    </Sequence>
  );
}

export function useScene(id: string): SceneWindow {
  const state = NarrationContext();
  if (state === null) throw new Error(`useScene("${id}") must run inside <Narration>`);
  if (state.timings === null) throw new Error(`useScene("${id}") requires timings on its enclosing <Narration>`);
  return sceneWindow(findScene(state.timings, id, "useScene"), state.fps);
}

export function sceneSequence(timings: VoiceTimings, fps: number, options: { pad?: number } = {}): SceneSlot[] {
  const checked = checkTimings(timings, "sceneSequence");
  checkFps("sceneSequence", fps);
  const pad = options.pad ?? 0;
  if (!Number.isInteger(pad) || pad < 0) {
    throw new Error(`sceneSequence: pad must be a whole number of frames, 0 or more; got ${pad}`);
  }
  let cursor = 0;
  return checked.scenes.map((scene) => {
    const window = sceneWindow(scene, fps);
    const slot: SceneSlot = {
      id: scene.id,
      durationInFrames: window.durationInFrames + pad,
      offset: window.from - cursor,
    };
    cursor = window.from + slot.durationInFrames;
    return slot;
  });
}

export function narrationDuration(timings: VoiceTimings, fps: number): number {
  const checked = checkTimings(timings, "narrationDuration");
  checkFps("narrationDuration", fps);
  return Math.max(1, Math.ceil(checked.duration * fps - 1e-6));
}

export function narrationWords(timings: VoiceTimings): CaptionWord[] {
  return checkTimings(timings, "narrationWords").scenes.flatMap((scene) => scene.words.map((word) => ({ ...word })));
}

function sceneWindow(scene: VoiceSceneTiming, fps: number): SceneWindow {
  const from = Math.round(scene.start * fps);
  return { from, durationInFrames: Math.max(1, Math.round(scene.end * fps) - from) };
}

function findScene(timings: VoiceTimings, id: string, where: string): VoiceSceneTiming {
  const scene = timings.scenes.find((item) => item.id === id);
  if (scene === undefined) {
    const known = timings.scenes.map((item) => item.id).join(", ");
    throw new Error(`${where}: no scene "${id}" in the timings; the scenes are ${known}`);
  }
  return scene;
}

function checkFps(where: string, fps: number): void {
  if (!Number.isFinite(fps) || fps <= 0) throw new Error(`${where}: fps must be a positive number, got ${fps}`);
}

function checkTimings(value: unknown, where: string): { duration: number; scenes: VoiceSceneTiming[] } {
  const timings = recordOf(value, where, "the timings");
  const duration = finiteOf(timings.duration, where, "duration");
  if (duration < 0) throw new Error(`${where}: duration must be 0 or more, got ${duration}`);
  if (!Array.isArray(timings.scenes)) {
    throw new Error(`${where}: the timings need a scenes array, got ${describe(timings.scenes)}`);
  }
  const list: unknown[] = timings.scenes;
  const ids = new Set<string>();
  const scenes = list.map((item, index): VoiceSceneTiming => {
    const scene = recordOf(item, where, `scenes[${index}]`);
    const id = textOf(scene.id, where, `scenes[${index}].id`);
    if (ids.has(id)) throw new Error(`${where}: the scene "${id}" appears twice in the timings`);
    ids.add(id);
    const start = finiteOf(scene.start, where, `scene "${id}" start`);
    const end = finiteOf(scene.end, where, `scene "${id}" end`);
    if (start < 0 || end < start) {
      throw new Error(`${where}: scene "${id}" needs 0 <= start <= end, got start ${start} and end ${end}`);
    }
    if (!Array.isArray(scene.words)) throw new Error(`${where}: scene "${id}" needs a words array`);
    const words: unknown[] = scene.words;
    return {
      id,
      text: textOf(scene.text, where, `scene "${id}" text`),
      start,
      end,
      words: words.map((word, wordIndex) => wordOf(word, where, id, wordIndex)),
    };
  });
  return { duration, scenes };
}

function wordOf(value: unknown, where: string, scene: string, index: number): CaptionWord {
  const word = recordOf(value, where, `scene "${scene}" word ${index}`);
  const startMs = finiteOf(word.startMs, where, `scene "${scene}" word ${index} startMs`);
  const endMs = finiteOf(word.endMs, where, `scene "${scene}" word ${index} endMs`);
  return { text: textOf(word.text, where, `scene "${scene}" word ${index} text`), startMs, endMs };
}

function recordOf(value: unknown, where: string, what: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${where}: ${what} must be an object, got ${describe(value)}`);
  }
  return value as Record<string, unknown>;
}

function finiteOf(value: unknown, where: string, what: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`${where}: ${what} must be a finite number, got ${describe(value)}`);
  }
  return value;
}

function textOf(value: unknown, where: string, what: string): string {
  if (typeof value !== "string" || value === "") {
    throw new Error(`${where}: ${what} must be a non-empty string, got ${describe(value)}`);
  }
  return value;
}

function describe(value: unknown): string {
  return value === undefined ? "nothing" : JSON.stringify(value);
}
