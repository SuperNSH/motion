// The player: a stage that shows a composition at a playhead, with transport controls. The preview window
// (preview.ts) and apps that embed <Player> use it; a render never imports it.
import { AudioPlayer, cleanup, createAnimatedValue, effect, keymap, signal, Text, token, untracked, View, type JSX, type Signal, type ViewStyle } from "nsh";
import { Button, Slider } from "nsh/base";

import { absoluteFrame, type CompositionEntry, ConfigContext, enableLive, FrameContext, type FrameInfo } from "./host";
import { clampFrame, clampMarks, fitStage, PLAYBACK_RATES, playbackFrame, playheadLabel, playRange } from "./playback";

enableLive();

export type AudioStatus = "none" | "ready" | "playing" | "paused" | "muted" | "unavailable" | "error";

type PreviewAudioGlobals = {
  __superMotionPreviewAudio?: Record<string, string>;
  __superMotionPreviewMuted?: boolean;
};

export type PlayerOptions = {
  entries: () => CompositionEntry[];
  start?: number;
  autoPlay?: boolean;
  loop?: boolean;
  muted?: boolean;
  volume?: number;
  audioSrc?: string | (() => string | undefined);
  inFrame?: number;
  outFrame?: number;
  onPlay?: () => void;
  onPause?: () => void;
  onEnded?: () => void;
  onMuteChange?: (muted: boolean) => void;
  onVolumeChange?: (volume: number) => void;
};

export type PlayerState = {
  entries: () => CompositionEntry[];
  current: () => CompositionEntry | undefined;
  duration: () => number;
  fps: () => number;
  frame: Signal<number>;
  playing: Signal<boolean>;
  loop: Signal<boolean>;
  muted: Signal<boolean>;
  volume: Signal<number>;
  hasAudio: () => boolean;
  audioState: () => AudioStatus;
  audioError: () => string | null;
  inPoint: Signal<number | null>;
  outPoint: Signal<number | null>;
  rate: Signal<number>;
  selected: Signal<string | null>;
  play: () => void;
  pause: () => void;
  toggle: () => void;
  seek: (frame: number) => void;
  step: (by: number) => void;
  toEnd: () => void;
  setRate: (rate: number) => void;
  setLoop: (on: boolean) => void;
  toggleLoop: () => void;
  setMuted: (muted: boolean) => void;
  toggleMute: () => void;
  setVolume: (volume: number) => void;
  atEnd: () => boolean;
  markIn: () => void;
  markOut: () => void;
  clearMarks: () => void;
};

function checkMarks(inFrame: number | undefined, outFrame: number | undefined): void {
  if (inFrame !== undefined && !(Number.isFinite(inFrame) && inFrame >= 0)) {
    throw new Error(`Player: inFrame must be a finite frame from 0 up, got ${inFrame}`);
  }
  if (outFrame !== undefined && !(Number.isFinite(outFrame) && outFrame >= 0)) {
    throw new Error(`Player: outFrame must be a finite frame from 0 up, got ${outFrame}`);
  }
  if (inFrame !== undefined && outFrame !== undefined && inFrame > outFrame) {
    throw new Error(`Player: inFrame ${inFrame} is after outFrame ${outFrame}`);
  }
}

function checkVolume(value: number): number {
  if (!(Number.isFinite(value) && value >= 0 && value <= 1)) {
    throw new Error(`Player: volume must be a finite number from 0 to 1, got ${value}`);
  }
  return value;
}

const GAP_MS = 1000;
const AUDIO_MIN_RATE = 0.5;
const AUDIO_MAX_RATE = 2.0;
const AUDIO_DRIFT_S = 0.18;

function frameToSeconds(frameIndex: number, fpsValue: number): number {
  const safeFps = Number.isFinite(fpsValue) && fpsValue > 0 ? fpsValue : 30;
  return Number.isFinite(frameIndex) && frameIndex > 0 ? frameIndex / safeFps : 0;
}

function previewAudioSrc(entry: CompositionEntry | undefined, custom: PlayerOptions["audioSrc"]): string | undefined {
  const direct = typeof custom === "function" ? custom() : custom;
  if (typeof direct === "string" && direct.length > 0) return direct;
  const map = (globalThis as PreviewAudioGlobals).__superMotionPreviewAudio;
  if (!map || !entry) return undefined;
  const matched = map[entry.id] ?? map["*"];
  return typeof matched === "string" && matched.length > 0 ? matched : undefined;
}

export function createPlayer(options: PlayerOptions): PlayerState {
  checkMarks(options.inFrame, options.outFrame);
  const selected = signal<string | null>(null);
  const current = (): CompositionEntry | undefined => {
    const entries = options.entries();
    const id = selected();
    return entries.find((entry) => entry.id === id) ?? entries[0];
  };
  const duration = () => current()?.durationInFrames ?? 0;
  const fps = () => current()?.fps ?? 30;
  const initialMarks = clampMarks(options.inFrame ?? null, options.outFrame ?? null, untracked(duration));
  const frame = signal(clampFrame(options.start ?? options.inFrame ?? 0, untracked(duration)));
  const playing = signal(false);
  const loop = signal(options.loop ?? false);
  const muted = signal(options.muted ?? (globalThis as PreviewAudioGlobals).__superMotionPreviewMuted === true);
  const volume = signal(checkVolume(options.volume ?? 1));
  const inPoint = signal<number | null>(initialMarks.inPoint);
  const outPoint = signal<number | null>(initialMarks.outPoint);
  const rate = signal(1);
  const span = () => playRange(inPoint(), outPoint(), duration());

  const audioUnavailable = signal(false);
  const audioError = signal<string | null>(null);
  let activeAudio: AudioPlayer | null = null;
  let activeSrc: string | undefined;
  let unsubs: (() => void)[] = [];
  let availabilityChecked = false;

  const resolvedSrc = (): string | undefined => previewAudioSrc(current(), options.audioSrc);
  const hasAudio = (): boolean => resolvedSrc() !== undefined;
  const rateSupported = (value: number): boolean => value >= AUDIO_MIN_RATE && value <= AUDIO_MAX_RATE;

  const teardownAudio = () => {
    for (const stop of unsubs) {
      try {
        stop();
      } catch {}
    }
    unsubs = [];
    if (activeAudio !== null) {
      try {
        activeAudio.pause();
      } catch {}
      activeAudio = null;
    }
    activeSrc = undefined;
  };

  const ensureAudio = (src: string): AudioPlayer | null => {
    if (activeSrc === src && activeAudio !== null) return activeAudio;
    teardownAudio();
    if (!availabilityChecked) {
      availabilityChecked = true;
      try {
        void AudioPlayer.available()
          .then((ok) => {
            if (!ok) {
              audioUnavailable.set(true);
              teardownAudio();
            }
          })
          .catch(() => {});
      } catch {}
    }
    if (audioUnavailable()) return null;
    try {
      const currentRate = rate();
      const player = new AudioPlayer(src, {
        volume: muted() ? 0 : volume(),
        rate: rateSupported(currentRate) ? currentRate : 1,
        loop: false,
      });
      activeAudio = player;
      activeSrc = src;
      audioError.set(null);
      unsubs.push(
        player.on("error", (info) => {
          audioError.set(info.message);
          if (info.code === "unavailable") {
            audioUnavailable.set(true);
            teardownAudio();
          }
        }),
      );
      return player;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      const code = (error as { code?: unknown } | null)?.code;
      audioError.set(message);
      if (code === "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM") audioUnavailable.set(true);
      return null;
    }
  };

  const syncAudioPosition = (seconds: number, forceSeek: boolean) => {
    const src = resolvedSrc();
    if (src === undefined) {
      if (activeAudio !== null) teardownAudio();
      return;
    }
    const player = ensureAudio(src);
    if (player === null) return;
    const isMuted = muted();
    const vol = volume();
    const currentRate = rate();
    const audible = !isMuted && vol > 0;
    const canPlay = playing() && audible && rateSupported(currentRate);
    try {
      player.volume = audible ? vol : 0;
      if (rateSupported(currentRate) && player.rate !== currentRate) {
        // why: AudioPlayer throws RangeError outside 0.5..=2.0, so rate updates only apply within that range.
        player.rate = currentRate;
      }
      if (forceSeek || Math.abs(player.currentTime - seconds) > AUDIO_DRIFT_S) {
        player.seek(Math.max(0, seconds));
      }
      if (canPlay) {
        if (player.state !== "playing") {
          void player.play().catch((error) => {
            audioError.set(error instanceof Error ? error.message : String(error));
          });
        }
      } else {
        player.pause();
      }
    } catch (error) {
      audioError.set(error instanceof Error ? error.message : String(error));
    }
  };

  const audioState = (): AudioStatus => {
    if (!hasAudio()) return muted() ? "muted" : "none";
    if (audioUnavailable()) return "unavailable";
    if (audioError() !== null) return "error";
    if (muted() || volume() <= 0) return "muted";
    if (playing()) return rateSupported(rate()) ? "playing" : "paused";
    return frame() > 0 ? "paused" : "ready";
  };

  let anchorFrame = 0;
  let anchorTime = 0;
  let lastTick = 0;
  let schedule = 0;
  const anchor = () => {
    anchorFrame = frame();
    anchorTime = performance.now();
  };
  const tick = (id: number) => {
    if (id !== schedule || !playing()) return;
    const now = performance.now();
    if (now - lastTick > GAP_MS) {
      anchorFrame = frame();
      anchorTime = now;
    }
    lastTick = now;
    const prevFrame = frame();
    const next = playbackFrame(anchorFrame, now - anchorTime, fps(), rate(), span(), loop());
    frame.set(next.frame);
    if (!next.playing) {
      playing.set(false);
      syncAudioPosition(frameToSeconds(next.frame, fps()), true);
      options.onEnded?.();
      return;
    }
    if (next.frame < prevFrame && activeAudio !== null) {
      syncAudioPosition(frameToSeconds(next.frame, fps()), true);
    } else if (
      activeAudio !== null &&
      activeAudio.state === "playing" &&
      !muted() &&
      volume() > 0 &&
      rateSupported(rate()) &&
      Math.abs(activeAudio.currentTime - frameToSeconds(next.frame, fps())) > AUDIO_DRIFT_S
    ) {
      syncAudioPosition(frameToSeconds(next.frame, fps()), true);
    }
    requestAnimationFrame(() => tick(id));
  };
  const play = () => {
    if (playing() || duration() < 1) return;
    const range = span();
    const at = frame();
    if (at < range.first || at > range.last || (!loop() && at >= range.last)) frame.set(range.first);
    anchor();
    lastTick = performance.now();
    playing.set(true);
    syncAudioPosition(frameToSeconds(frame(), fps()), true);
    const id = ++schedule;
    requestAnimationFrame(() => tick(id));
  };
  const pause = () => {
    playing.set(false);
    syncAudioPosition(frameToSeconds(frame(), fps()), false);
  };
  const seek = (to: number) => {
    const next = clampFrame(to, duration());
    frame.set(next);
    if (playing()) anchor();
    syncAudioPosition(frameToSeconds(next, fps()), true);
  };
  const step = (by: number) => {
    pause();
    seek(frame() + by);
  };
  const toEnd = () => {
    pause();
    seek(Infinity);
  };
  const setRate = (value: number) => {
    if (!(Number.isFinite(value) && value > 0)) {
      throw new Error(`Player: playback rate must be a positive finite number, got ${value}`);
    }
    if (playing()) anchor();
    rate.set(value);
    syncAudioPosition(frameToSeconds(frame(), fps()), true);
  };
  const setLoop = (on: boolean) => {
    if (playing()) anchor();
    loop.set(on);
  };
  const setMuted = (on: boolean) => {
    if (muted() === on) return;
    muted.set(on);
    syncAudioPosition(frameToSeconds(frame(), fps()), true);
    options.onMuteChange?.(on);
  };
  const setVolume = (value: number) => {
    const valid = checkVolume(value);
    volume.set(valid);
    syncAudioPosition(frameToSeconds(frame(), fps()), false);
    options.onVolumeChange?.(valid);
  };
  const atEnd = () => !loop() && frame() >= span().last;
  const markIn = () => {
    const at = frame();
    inPoint.set(at);
    const out = outPoint();
    if (out !== null && out < at) outPoint.set(at);
  };
  const markOut = () => {
    const at = frame();
    outPoint.set(at);
    const start = inPoint();
    if (start !== null && start > at) inPoint.set(at);
  };
  const clearMarks = () => {
    inPoint.set(null);
    outPoint.set(null);
  };

  effect(() => {
    const entry = current();
    const src = resolvedSrc();
    untracked(() => {
      const length = entry?.durationInFrames ?? 0;
      frame.set(clampFrame(frame(), length));
      const marks = clampMarks(inPoint(), outPoint(), length);
      inPoint.set(marks.inPoint);
      outPoint.set(marks.outPoint);
      if (playing()) anchor();
      if (src !== activeSrc) {
        audioError.set(null);
        if (src === undefined) teardownAudio();
        else syncAudioPosition(frameToSeconds(frame(), fps()), true);
      }
    });
  });

  let announced = false;
  effect(() => {
    const now = playing();
    untracked(() => {
      if (now === announced) return;
      announced = now;
      if (now) options.onPlay?.();
      else options.onPause?.();
    });
  });

  cleanup(() => {
    schedule++;
    playing.set(false);
    teardownAudio();
  });

  if (options.autoPlay) play();
  return {
    entries: options.entries,
    current,
    duration,
    fps,
    frame,
    playing,
    loop,
    muted,
    volume,
    hasAudio,
    audioState,
    audioError,
    inPoint,
    outPoint,
    rate,
    selected,
    play,
    pause,
    toggle: () => (playing() ? pause() : play()),
    seek,
    step,
    toEnd,
    setRate,
    setLoop,
    toggleLoop: () => setLoop(!loop()),
    setMuted,
    toggleMute: () => setMuted(!muted()),
    setVolume,
    atEnd,
    markIn,
    markOut,
    clearMarks,
  };
}

export type PlayerController = {
  play: () => void;
  pause: () => void;
  toggle: () => void;
  seekTo: (frame: number) => void;
  currentFrame: () => number;
  isPlaying: () => boolean;
  setPlaybackRate: (rate: number) => void;
  setMuted: (muted: boolean) => void;
  toggleMute: () => void;
  isMuted: () => boolean;
  setVolume: (volume: number) => void;
  getVolume: () => number;
  audioState: () => AudioStatus;
};

const links = new WeakMap<PlayerController, Signal<PlayerState | null>>();

export function createPlayerController(): PlayerController {
  const link = signal<PlayerState | null>(null);
  const controller: PlayerController = {
    play: () => command(link, (state) => state.play()),
    pause: () => command(link, (state) => state.pause()),
    toggle: () => command(link, (state) => state.toggle()),
    seekTo: (frame: number) => {
      if (!Number.isFinite(frame)) throw new Error(`Player: seekTo needs a finite frame, got ${frame}`);
      command(link, (state) => state.seek(frame));
    },
    currentFrame: () => link()?.frame() ?? 0,
    isPlaying: () => link()?.playing() ?? false,
    setPlaybackRate: (rate: number) => command(link, (state) => state.setRate(rate)),
    setMuted: (muted: boolean) => command(link, (state) => state.setMuted(muted)),
    toggleMute: () => command(link, (state) => state.toggleMute()),
    isMuted: () => link()?.muted() ?? false,
    setVolume: (volume: number) => command(link, (state) => state.setVolume(volume)),
    getVolume: () => link()?.volume() ?? 1,
    audioState: () => link()?.audioState() ?? "none",
  };
  links.set(controller, link);
  return controller;
}

function command(link: Signal<PlayerState | null>, run: (state: PlayerState) => void): void {
  const state = untracked(link);
  if (state === null) {
    throw new Error("the player controller is not attached to a <Player>: pass it to the player's controller prop");
  }
  run(state);
}

export function attachPlayerController(controller: PlayerController, state: PlayerState | null): void {
  const link = links.get(controller);
  if (link === undefined) throw new Error("the controller was not made by createPlayerController()");
  link.set(state);
}

/** A transport button: its screen reader label, whether it is on, its press, and the text it shows. */
function Control(props: { label: string; active?: boolean; onPress: () => void; children: string }) {
  return (
    <Button
      accessibilityLabel={props.label}
      selected={props.active ?? false}
      onPress={props.onPress}
      selectedStyle={{ backgroundColor: token("accent") }}
      style={{
        minWidth: 34,
        height: 30,
        paddingLeft: 10,
        paddingRight: 10,
        borderRadius: 8,
        borderWidth: 1,
        borderColor: token("border"),
        backgroundColor: "transparent",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <Text style={{ color: token("foreground"), fontSize: 13, fontWeight: 500 }}>{props.children}</Text>
    </Button>
  );
}

function checkedProps(entry: CompositionEntry): { props: Record<string, unknown> } | { error: string } {
  if (entry.schema === undefined) return { props: entry.defaultProps };
  try {
    return { props: entry.schema.parse(entry.defaultProps) as Record<string, unknown> };
  } catch (error) {
    return { error: `Composition "${entry.id}": ${error instanceof Error ? error.message : String(error)}` };
  }
}

/** A composition rendered at `frame`: its clock follows the playhead, and its frame reads the playhead. */
export function CompositionStage(props: { entry: CompositionEntry; frame: () => number }) {
  const entry = props.entry;
  // The clock is set, never timed: a scrub or a step moves it at once, as a tick moves it while playing.
  const clock = createAnimatedValue(props.frame());
  effect(() => clock.set(props.frame()));
  const config = {
    width: entry.width,
    height: entry.height,
    fps: entry.fps,
    durationInFrames: entry.durationInFrames,
  };
  const info: FrameInfo = {
    frame: props.frame,
    start: 0,
    end: Infinity,
    rate: 1,
    trimBefore: 0,
    toAbsolute: absoluteFrame,
    animated: clock,
    looped: false,
  };
  const Component = entry.component;
  const values = checkedProps(entry);
  return (
    <ConfigContext.Provider value={config}>
      <FrameContext.Provider value={info}>
        {"error" in values ? (
          <Text style={{ color: token("foreground"), fontSize: 14 }}>{values.error}</Text>
        ) : (
          <Component {...values.props} />
        )}
      </FrameContext.Provider>
    </ConfigContext.Provider>
  );
}

/** The stage: the composition scaled to fit its box, centred, and clipped to its own bounds. */
function StageView(props: { state: PlayerState; style: ViewStyle }) {
  const s = props.state;
  const box = signal({ width: 0, height: 0 });
  const fit = () => {
    const entry = s.current();
    const size = box();
    return entry ? fitStage(entry.width, entry.height, size.width, size.height) : { scale: 0, left: 0, top: 0 };
  };
  return (
    <View
      style={{ ...props.style, backgroundColor: token("muted"), borderRadius: 10, overflow: "hidden" }}
      onLayout={({ bounds }) => box.set({ width: bounds.size.width, height: bounds.size.height })}
    >
      <View
        style={{
          position: "absolute",
          left: fit().left,
          top: fit().top,
          width: s.current()?.width ?? 0,
          height: s.current()?.height ?? 0,
          transform: `scale(${fit().scale})`,
          transformOrigin: "top left",
          overflow: "hidden",
          backgroundColor: s.current()?.background ?? "#000000",
        }}
      >
        {() => {
          const entry = s.current();
          return entry ? <CompositionStage entry={entry} frame={s.frame} /> : null;
        }}
      </View>
    </View>
  );
}

/** The composition picker: one button per entry, shown when there is more than one. */
function Picker(props: { state: PlayerState }) {
  const s = props.state;
  return (
    <If when={s.entries().length > 1}>
      {() => (
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 6 }}>
          {s.entries().map((entry) => (
            <Control
              label={`Show composition ${entry.id}`}
              active={s.current()?.id === entry.id}
              onPress={() => s.selected.set(entry.id)}
            >
              {entry.id}
            </Control>
          ))}
        </View>
      )}
    </If>
  );
}

function audioReadout(s: PlayerState): string {
  const state = s.audioState();
  if (state === "none") return "Silent";
  if (state === "unavailable") return "No audio";
  if (state === "error") return "Audio error";
  if (state === "muted") return "Muted";
  return `${Math.round(s.volume() * 100)}%`;
}

function Transport(props: { state: PlayerState }) {
  const s = props.state;
  let resume = false;
  return (
    <View style={{ gap: 10 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
        <Slider
          accessibilityLabel="Scrub the playhead"
          style={{ flex: 1 }}
          min={0}
          max={Math.max(0, s.duration() - 1)}
          step={1}
          value={s.frame()}
          onChange={({ value }) => {
            if (!resume && s.playing()) {
              resume = true;
              s.pause();
            }
            s.seek(value as number);
          }}
          onChangeEnd={() => {
            if (resume) {
              resume = false;
              if (!s.atEnd()) s.play();
            }
          }}
          trackStyle={{ height: 24, justifyContent: "center" }}
          indicatorStyle={{ height: 4, borderRadius: 2, backgroundColor: token("muted-foreground") }}
          rangeStyle={{ height: 4, borderRadius: 2, backgroundColor: token("primary") }}
          thumbStyle={{ width: 14, height: 14, borderRadius: 7, backgroundColor: token("primary") }}
        />
        <Text
          style={{
            color: token("foreground"),
            fontSize: 14,
            fontVariant: ["tabular-nums"],
            minWidth: 230,
            textAlign: "right",
          }}
        >
          {playheadLabel(s.frame(), s.fps(), s.duration())}
        </Text>
      </View>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
        <Control label="Jump to start" onPress={() => s.seek(0)}>
          Start
        </Control>
        <Control label="Previous frame" onPress={() => s.step(-1)}>
          Prev
        </Control>
        <Control label={s.playing() ? "Pause" : "Play"} onPress={() => s.toggle()}>
          {s.playing() ? "Pause" : "Play"}
        </Control>
        <Control label="Next frame" onPress={() => s.step(1)}>
          Next
        </Control>
        <Control label="Jump to end" onPress={() => s.toEnd()}>
          End
        </Control>
        <View style={{ width: 12 }} />
        <Control label="Loop playback" active={s.loop()} onPress={() => s.toggleLoop()}>
          Loop
        </Control>
        <Control label="Set in point at the playhead" onPress={() => s.markIn()}>
          In
        </Control>
        <Control label="Set out point at the playhead" onPress={() => s.markOut()}>
          Out
        </Control>
        <Control label="Clear in and out points" onPress={() => s.clearMarks()}>
          Clear
        </Control>
        <View style={{ width: 12 }} />
        {PLAYBACK_RATES.map((value) => (
          <Control label={`Playback speed ${value}x`} active={s.rate() === value} onPress={() => s.setRate(value)}>
            {`${value}x`}
          </Control>
        ))}
        <View style={{ width: 12 }} />
        <Control label={s.muted() ? "Unmute sound" : "Mute sound"} active={s.muted()} onPress={() => s.toggleMute()}>
          {s.muted() ? "Muted" : "Sound"}
        </Control>
        <Slider
          accessibilityLabel="Audio volume"
          style={{ width: 84 }}
          min={0}
          max={1}
          step={0.05}
          value={s.muted() ? 0 : s.volume()}
          onChange={({ value }) => {
            const level = value as number;
            if (s.muted() && level > 0) s.setMuted(false);
            s.setVolume(level);
          }}
          trackStyle={{ height: 24, justifyContent: "center" }}
          indicatorStyle={{ height: 4, borderRadius: 2, backgroundColor: token("muted-foreground") }}
          rangeStyle={{ height: 4, borderRadius: 2, backgroundColor: token("primary") }}
          thumbStyle={{ width: 12, height: 12, borderRadius: 6, backgroundColor: token("primary") }}
        />
        <Text
          accessibilityLabel={s.audioError() ?? `Audio ${audioReadout(s)}`}
          style={{
            color: token("muted-foreground"),
            fontSize: 12,
            fontVariant: ["tabular-nums"],
            minWidth: 52,
          }}
        >
          {audioReadout(s)}
        </Text>
      </View>
    </View>
  );
}

const HINTS =
  "Space play or pause · Left and Right: a frame, Shift for ten · Home and End · I and O: in and out points · L loop";

/** The preview window's view over `state`, which preview.ts hands to the composition that owns the window. */
export function previewWindow(state: PlayerState): () => JSX.Element {
  return () => <PreviewWindow state={state} />;
}

function PreviewWindow(props: { state: PlayerState }) {
  const s = props.state;
  return (
    <View style={{ flex: 1, padding: 16, gap: 12, backgroundColor: token("background") }}>
      <Picker state={s} />
      <StageView state={s} style={{ flex: 1, minHeight: 120 }} />
      <Transport state={s} />
      <Text style={{ color: token("muted-foreground"), fontSize: 12 }}>{HINTS}</Text>
    </View>
  );
}

export type PlayerSize = {
  width: number;
  height: number;
  fps: number;
  durationInFrames: number;
};

export type PlayerProps<P extends object = Record<string, unknown>> = PlayerSize & {
  component: (props: P) => unknown;
  inputProps?: P;
  autoPlay?: boolean;
  loop?: boolean;
  muted?: boolean;
  volume?: number;
  audioSrc?: string;
  controls?: boolean;
  initialFrame?: number;
  inFrame?: number;
  outFrame?: number;
  clickToPlay?: boolean;
  spaceKey?: boolean;
  controller?: PlayerController;
  style?: ViewStyle;
  onFrame?: (frame: number) => void;
  onPlay?: () => void;
  onPause?: () => void;
  onEnded?: () => void;
  onMuteChange?: (muted: boolean) => void;
  onVolumeChange?: (volume: number) => void;
};

function checkPlayerSize(name: string, size: PlayerSize): void {
  if (!(size.width > 0 && size.height > 0 && size.fps > 0 && size.durationInFrames >= 1)) {
    throw new Error(
      `${name}: width ${size.width}, height ${size.height} and fps ${size.fps} must be positive, and durationInFrames ${size.durationInFrames} at least 1`,
    );
  }
}

function playerEntry<P extends object>(
  id: string,
  size: PlayerSize,
  component: (props: P) => unknown,
  inputProps: P | undefined,
): CompositionEntry {
  return {
    id,
    width: size.width,
    height: size.height,
    fps: size.fps,
    durationInFrames: size.durationInFrames,
    component: component as unknown as CompositionEntry["component"],
    defaultProps: (inputProps ?? {}) as Record<string, unknown>,
  };
}

let spaceTarget: PlayerState | null = null;
let spaceBound = false;

function claimSpace(state: PlayerState): void {
  spaceTarget = state;
  if (spaceBound) return;
  spaceBound = true;
  keymap.bind("space", () => spaceTarget?.toggle());
}

export function Player<P extends object>(props: PlayerProps<P>) {
  checkPlayerSize("Player", props);
  const state = createPlayer({
    entries: () => [playerEntry("player", props, props.component, props.inputProps)],
    start: props.initialFrame,
    autoPlay: props.autoPlay,
    loop: props.loop,
    muted: props.muted,
    volume: props.volume,
    audioSrc: () => props.audioSrc,
    inFrame: props.inFrame,
    outFrame: props.outFrame,
    onPlay: () => props.onPlay?.(),
    onPause: () => props.onPause?.(),
    onEnded: () => props.onEnded?.(),
    onMuteChange: (on) => props.onMuteChange?.(on),
    onVolumeChange: (level) => props.onVolumeChange?.(level),
  });
  let prevPropMuted = props.muted;
  effect(() => {
    const nextMuted = props.muted;
    if (nextMuted !== undefined && nextMuted !== prevPropMuted) {
      prevPropMuted = nextMuted;
      untracked(() => state.setMuted(nextMuted));
    }
  });
  let prevPropVolume = props.volume;
  effect(() => {
    const nextVolume = props.volume;
    if (nextVolume !== undefined && nextVolume !== prevPropVolume) {
      prevPropVolume = nextVolume;
      untracked(() => state.setVolume(nextVolume));
    }
  });
  if (props.controller !== undefined) {
    const controller = props.controller;
    attachPlayerController(controller, state);
    cleanup(() => attachPlayerController(controller, null));
  }
  if (props.spaceKey === true) {
    claimSpace(state);
    cleanup(() => {
      if (spaceTarget === state) spaceTarget = null;
    });
  }
  effect(() => {
    const at = state.frame();
    untracked(() => props.onFrame?.(at));
  });
  const stage = <StageView state={state} style={{ width: "100%", aspectRatio: props.width / props.height }} />;
  return (
    <View style={{ gap: 10, ...props.style }}>
      {props.clickToPlay === true ? (
        <Button accessibilityLabel="Play or pause" onPress={() => state.toggle()} style={{ width: "100%" }}>
          {stage}
        </Button>
      ) : (
        stage
      )}
      <If when={props.controls !== false}>{() => <Transport state={state} />}</If>
    </View>
  );
}

export type ThumbnailProps<P extends object = Record<string, unknown>> = PlayerSize & {
  component: (props: P) => unknown;
  frame: number;
  inputProps?: P;
  style?: ViewStyle;
};

export function Thumbnail<P extends object>(props: ThumbnailProps<P>) {
  checkPlayerSize("Thumbnail", props);
  if (!Number.isFinite(props.frame)) throw new Error(`Thumbnail: frame must be a finite number, got ${props.frame}`);
  const state = createPlayer({
    entries: () => [playerEntry("thumbnail", props, props.component, props.inputProps)],
    start: props.frame,
  });
  effect(() => {
    const at = props.frame;
    untracked(() => state.seek(at));
  });
  return <StageView state={state} style={props.style ?? { width: "100%", aspectRatio: props.width / props.height }} />;
}
