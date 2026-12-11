// The player: a stage that shows a composition at a playhead, with transport controls. The preview window
// (preview.ts) and apps that embed <Player> use it; a render never imports it.
import { cleanup, createAnimatedValue, effect, signal, Text, token, untracked, View, type JSX, type Signal, type ViewStyle } from "nsh";
import { Button, Slider } from "nsh/base";

import { absoluteFrame, type CompositionEntry, ConfigContext, enableLive, FrameContext, type FrameInfo } from "./host";
import { clampFrame, clampMarks, fitStage, PLAYBACK_RATES, playbackFrame, playheadLabel, playRange } from "./playback";

// Importing the player makes the app live: a Player is NSH's own player, so nothing is posted to a host and <Video>
// shows the player. A render never imports this module (bundle.rs keeps it out of the render's imports).
enableLive();

/** What a player plays and how it starts. */
export type PlayerOptions = {
  /** The entries it can show: the preview's registry, or the one an embedded <Player> gives. Read as they change. */
  entries: () => CompositionEntry[];
  /** The frame it starts at, held inside the composition. */
  start?: number;
  /** Starts playing when it is made. */
  autoPlay?: boolean;
  /** Wraps at the out point (or the end) instead of stopping. Read when the player is made. */
  loop?: boolean;
};

/**
 * One player's state. Each player has its own; the preview window's is top-level in preview.ts, so a
 * hot reload of the composition keeps the playhead.
 */
export type PlayerState = {
  entries: () => CompositionEntry[];
  /** The entry played: the picked one, else the first. */
  current: () => CompositionEntry | undefined;
  duration: () => number;
  fps: () => number;
  /** The playhead, in frames of the entry played. */
  frame: Signal<number>;
  playing: Signal<boolean>;
  loop: Signal<boolean>;
  inPoint: Signal<number | null>;
  outPoint: Signal<number | null>;
  rate: Signal<number>;
  /** The id picked in the composition picker; null: the first entry. */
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
  /** Whether the playhead is at the end of the range with no loop: playing again would start over. */
  atEnd: () => boolean;
  markIn: () => void;
  markOut: () => void;
  clearMarks: () => void;
};

/** A gap this long between two ticks is a sleep or a hidden window: playback resumes from the frame on screen. */
const GAP_MS = 1000;

/** A player's state over `options`: the playhead, its playback and its in and out points. */
export function createPlayer(options: PlayerOptions): PlayerState {
  const selected = signal<string | null>(null);
  const current = (): CompositionEntry | undefined => {
    const entries = options.entries();
    const id = selected();
    return entries.find((entry) => entry.id === id) ?? entries[0];
  };
  const duration = () => current()?.durationInFrames ?? 0;
  const fps = () => current()?.fps ?? 30;
  const frame = signal(clampFrame(options.start ?? 0, untracked(duration)));
  const playing = signal(false);
  const loop = signal(options.loop ?? false);
  const inPoint = signal<number | null>(null);
  const outPoint = signal<number | null>(null);
  const rate = signal(1);
  const span = () => playRange(inPoint(), outPoint(), duration());

  // Playback runs from the frame it was anchored at, so a late tick skips frames and never slows the clock.
  let anchorFrame = 0;
  let anchorTime = 0;
  let lastTick = 0;
  // A play starts a new schedule; a tick of an older one stops, so a pause and a play never run two loops.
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
    const next = playbackFrame(anchorFrame, now - anchorTime, fps(), rate(), span(), loop());
    frame.set(next.frame);
    if (!next.playing) {
      playing.set(false);
      return;
    }
    requestAnimationFrame(() => tick(id));
  };
  const play = () => {
    if (playing() || duration() < 1) return;
    const range = span();
    const at = frame();
    // Outside the range, or at its end without a loop, playback starts from the range's first frame.
    if (at < range.first || at > range.last || (!loop() && at >= range.last)) frame.set(range.first);
    anchor();
    lastTick = performance.now();
    playing.set(true);
    const id = ++schedule;
    requestAnimationFrame(() => tick(id));
  };
  const pause = () => playing.set(false);
  const seek = (to: number) => {
    frame.set(clampFrame(to, duration()));
    if (playing()) anchor();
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
    // Re-anchored first, so the new rate starts from the frame on screen.
    if (playing()) anchor();
    rate.set(value);
  };
  const setLoop = (on: boolean) => {
    if (playing()) anchor();
    loop.set(on);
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

  // A reload or a switch that changes the entry (its length or its frame rate) moves the playhead inside it,
  // and a running playback re-anchors to the new settings.
  effect(() => {
    const entry = current();
    untracked(() => {
      const length = entry?.durationInFrames ?? 0;
      frame.set(clampFrame(frame(), length));
      const marks = clampMarks(inPoint(), outPoint(), length);
      inPoint.set(marks.inPoint);
      outPoint.set(marks.outPoint);
      if (playing()) anchor();
    });
  });

  // Stops the loop when the player leaves the screen: a schedule nobody reads must not keep ticking.
  // At the top level of preview.ts there is no owner, so the cleanup never runs and nothing is lost.
  cleanup(() => {
    schedule++;
    playing.set(false);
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
    atEnd,
    markIn,
    markOut,
    clearMarks,
  };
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
function CompositionStage(props: { entry: CompositionEntry; frame: () => number }) {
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

/** The scrub bar, the readout, and the transport, marks, loop and rate controls. */
function Transport(props: { state: PlayerState }) {
  const s = props.state;
  // Set by a scrub that paused a playing playhead, so the release resumes it.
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
              // A scrub that ended at the last frame leaves the playhead there: only an earlier frame resumes.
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

export type PlayerProps<P extends object = Record<string, unknown>> = {
  /** The component to render, with `inputProps` as its props. */
  component: (props: P) => unknown;
  width: number;
  height: number;
  fps: number;
  durationInFrames: number;
  /** The component's props. */
  inputProps?: P;
  /** Starts playing when it is shown. */
  autoPlay?: boolean;
  /** Wraps at the end instead of stopping. Read when the player is made. */
  loop?: boolean;
  /** Shows the scrub bar and the transport; false for a player the app drives itself. */
  controls?: boolean;
  /** The frame it starts at. */
  initialFrame?: number;
  style?: ViewStyle;
  /** Called with the frame as it changes, and with the starting frame. */
  onFrame?: (frame: number) => void;
};

/**
 * A video player for an app: it plays `component` at `fps` for `durationInFrames`, with a scrub bar and
 * transport below it. Each player has its own state. Audio is not played: <Audio> renders nothing here.
 */
export function Player<P extends object>(props: PlayerProps<P>) {
  if (!(props.width > 0 && props.height > 0 && props.fps > 0 && props.durationInFrames >= 1)) {
    throw new Error("Player: width, height and fps must be positive and durationInFrames at least 1");
  }
  const state = createPlayer({
    entries: () => [
      {
        id: "player",
        width: props.width,
        height: props.height,
        fps: props.fps,
        durationInFrames: props.durationInFrames,
        component: props.component as unknown as CompositionEntry["component"],
        defaultProps: (props.inputProps ?? {}) as Record<string, unknown>,
      },
    ],
    start: props.initialFrame,
    autoPlay: props.autoPlay,
    loop: props.loop,
  });
  effect(() => {
    const at = state.frame();
    untracked(() => props.onFrame?.(at));
  });
  return (
    <View style={{ gap: 10, ...props.style }}>
      <StageView state={state} style={{ width: "100%", aspectRatio: props.width / props.height }} />
      <If when={props.controls !== false}>{() => <Transport state={state} />}</If>
    </View>
  );
}
