import { Scroll, Text, View, effect, signal, untracked, type GestureResponderEvent, type JSX, type MouseEvent, type PressEvent, type Signal, type ViewStyle } from "nsh";
import { Slider, type ScrollbarTheme } from "nsh/base";

import { previewSequences } from "./host";
import { clampFrame, PLAYBACK_RATES, timecode } from "./playback";
import type { StudioStore } from "./native-studio-store";
import type { KeyframeProp, StudioLayer, StudioTransition } from "./native-studio-state";
import { INK, LABEL, PANEL_STYLE, StudioButton, StudioSlider, TABULAR, TRACK_HEIGHT } from "./native-studio-ui";

export const TIMELINE_GUTTER = 120;
export type TimelineView = { start: number; span: number };
export type ClipSpan = { from: number; duration: number };
type DragMode = "scrub" | "pan" | "razor" | "locked" | "move" | "trim-start" | "trim-end";
type Drag = { mode: DragMode; id: string; startX: number; pageOrigin: number; clip: ClipSpan; viewStart: number; moved: boolean; done: boolean };
type LaneHandlers = {
  onPressDown: (e: PressEvent, lane: StudioLayer | undefined, scrub: boolean) => void;
  onPress: (e: PressEvent) => void;
  onTouchMove: (e: GestureResponderEvent) => void;
  onMouseMove: (e: MouseEvent) => void;
  onMouseUp: (e: MouseEvent) => void;
  onTouchEnd: (e: GestureResponderEvent) => void;
};
type TrackHandlers = Omit<LaneHandlers, "onPressDown" | "onPress">;

const DOCK_HEIGHT = 286;
const TRANSPORT_ROW_HEIGHT = 26;
const TRANSPORT_GAP = 8;
const TRANSPORT_HEIGHT = TRANSPORT_ROW_HEIGHT * 2 + TRANSPORT_GAP;
const RULER_HEIGHT = 34;
const TRACK_HEIGHTS = 6;
const TRACK_GAP = 2;
const TRACKS_HEIGHT = TRACK_HEIGHTS * (TRACK_HEIGHT + TRACK_GAP);
const EDGE = 6;
const SNAP_PX = 4;
const TRANSITION_HEIGHT = 4;
const KEYFRAME_LANES = 5;
const KEYFRAME_LANE = 2;
const DIAMOND = 4;
const MARKER_WIDTH = 8;
const ZOOM_WIDTH = 96;
const VOLUME_WIDTH = 72;
const TIMECODE_WIDTH = 150;
const CLIP_TEXT = "#0b0d12";
const TICK_LABEL_WIDTH = 56;
const MINOR_TICK_PX = 8;
const RULER_STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1500, 3000, 6000];
const KEYFRAME_PROPS: readonly KeyframeProp[] = ["x", "y", "scale", "rotation", "opacity"];
const KEYFRAME_COLORS: Record<KeyframeProp, string> = { x: INK.blue, y: INK.violet, scale: INK.emerald, rotation: INK.amber, opacity: INK.rose };
const FILL_STYLE = { position: "absolute", left: 0, right: 0, top: 0, bottom: 0 } as const;
const SLOT_STYLE = { width: 18, height: TRACK_HEIGHT, alignItems: "center", justifyContent: "center", cursor: "pointer" } as const;
const LABEL_STYLE = { color: INK.muted, fontSize: 11, numberOfLines: 1 } as const;
const LANE_STYLE: ViewStyle = { flex: 1, height: TRACK_HEIGHT, borderRadius: 4, backgroundColor: INK.card, position: "relative", overflow: "hidden" };
const SCROLLBAR_ROOM = 8;
const TRACKS_SCROLLBAR: ScrollbarTheme = { mode: "always", vertical: { style: { position: "absolute", top: 0, bottom: 0, right: 0, width: SCROLLBAR_ROOM, padding: 2 }, thumbStyle: { borderRadius: 2, backgroundColor: INK.muted } } };
const SCRUB_TRACK: ViewStyle = { height: 14, justifyContent: "center", backgroundColor: "transparent" };
const TRANSPORT_ROW: ViewStyle = { height: TRANSPORT_ROW_HEIGHT, flexDirection: "row", alignItems: "center", gap: 6 };
const PLAYHEAD_WIDTH = 1;
const PLAYHEAD_HEAD = 7;
const GRIP_STYLE: ViewStyle = { position: "absolute", top: 0, bottom: 0, width: 3, backgroundColor: "#00000055" };
const MARK_BRACKET: ViewStyle = { position: "absolute", bottom: 0, width: 1, height: 8, backgroundColor: INK.amber, pointerEvents: "none" };

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

export function clipX(frame: number, laneWidth: number, view: TimelineView): number {
  return laneWidth > 0 && view.span > 0 ? ((frame - view.start) / view.span) * laneWidth : 0;
}

function clipHit(layer: StudioLayer, x: number, laneWidth: number, view: TimelineView): boolean {
  return x >= clipX(layer.from, laneWidth, view) - 1 && x <= clipX(layer.from + layer.duration, laneWidth, view) + 1;
}

export function frameAtX(x: number, laneWidth: number, view: TimelineView): number {
  return laneWidth > 0 ? view.start + (x / laneWidth) * view.span : view.start;
}

export function rulerStep(span: number, width: number): number {
  const frameWidth = span > 0 && width > 0 ? width / span : 0;
  return RULER_STEPS.find((step) => step * frameWidth >= 64) ?? RULER_STEPS[RULER_STEPS.length - 1];
}

export function rulerLabels(view: TimelineView, laneWidth: number, step: number): number[] {
  const out: number[] = [];
  for (let f = Math.ceil(view.start / step) * step; f <= view.start + view.span && out.length < 400; f += step) {
    const x = clipX(f, laneWidth, view);
    if (x > 0 && x + TICK_LABEL_WIDTH > laneWidth) break;
    out.push(f);
  }
  return out;
}

export function rulerMinorTicks(view: TimelineView, laneWidth: number, labels: readonly number[]): number[] {
  if (laneWidth <= 0 || view.span <= 0 || laneWidth / view.span < MINOR_TICK_PX) return [];
  const majors = new Set(labels);
  const out: number[] = [];
  for (let f = Math.max(0, Math.ceil(view.start)); f < view.start + view.span && out.length < 400; f++) {
    if (!majors.has(f)) out.push(f);
  }
  return out;
}

export function timecodeLabel(frame: number, fps: number, duration: number): string {
  return `${timecode(frame, fps)} · f ${frame} / ${duration}`;
}

export function trimStart(orig: ClipSpan, frame: number): ClipSpan {
  const end = orig.from + orig.duration;
  const from = Math.min(Math.max(orig.from, Math.round(frame)), end - 1);
  return { from, duration: end - from };
}

export function trimEnd(orig: ClipSpan, frame: number, total: number): ClipSpan {
  const end = Math.min(Math.max(orig.from + 1, Math.round(frame)), Math.max(orig.from + 1, total));
  return { from: orig.from, duration: end - orig.from };
}

export function fitView(duration: number): TimelineView {
  return { start: 0, span: Math.max(1, duration) };
}

export function clampStart(start: number, span: number, duration: number): number {
  return Math.min(Math.max(0, start), Math.max(0, duration - span));
}

export function zoomValue(view: TimelineView, duration: number): number {
  const fit = Math.max(1, duration);
  const floor = Math.max(10, fit / 12) / fit;
  if (view.span >= fit || floor >= 1) return 0;
  return clamp(Math.log(view.span / fit) / Math.log(floor), 0, 1);
}

export function zoomView(value: number, frame: number, laneWidth: number, current: TimelineView, duration: number): TimelineView {
  const fit = Math.max(1, duration);
  const floor = Math.max(10, fit / 12) / fit;
  const span = fit * floor ** clamp(value, 0, 1);
  const start = laneWidth > 0 ? frame - (clipX(frame, laneWidth, current) / laneWidth) * span : current.start;
  return { start: clampStart(start, span, fit), span };
}

export function followPlayhead(frame: number, view: TimelineView, duration: number): TimelineView {
  if (frame > view.start + view.span) return { start: clampStart(frame - view.span / 8, view.span, duration), span: view.span };
  if (frame < view.start) return { start: clampStart(frame - (view.span * 7) / 8, view.span, duration), span: view.span };
  return view;
}

export function snapFrame(frame: number, edges: readonly number[], laneWidth: number, view: TimelineView, alt: boolean): number {
  if (alt) return frame;
  let best = frame;
  let gap = SNAP_PX;
  for (const edge of edges) {
    const distance = Math.abs(clipX(edge, laneWidth, view) - clipX(frame, laneWidth, view));
    if (distance <= gap) {
      gap = distance;
      best = edge;
    }
  }
  return best;
}

export function snapMove(from: number, duration: number, edges: readonly number[], laneWidth: number, view: TimelineView, alt: boolean): number {
  const start = snapFrame(from, edges, laneWidth, view, alt);
  return start !== from ? start : snapFrame(from + duration, edges, laneWidth, view, alt) - duration;
}

function playheadX(frame: number, laneWidth: number, view: TimelineView): number {
  return Math.round(clipX(frame, laneWidth, view));
}

function splitTargetsAtPlayhead(store: StudioStore): string[] {
  const frame = store.state().frame;
  return store.selected().filter((layer) => !layer.locked && frame > layer.from && frame < layer.from + layer.duration).map((layer) => layer.id);
}

export function splitAtPlayhead(store: StudioStore): void {
  const targets = splitTargetsAtPlayhead(store);
  if (targets.length === 0) return;
  store.endGesture();
  store.dispatch({ type: "BEGIN_GESTURE" });
  for (const id of targets) store.dispatch({ type: "SPLIT_CLIP_AT", id, frame: store.state().frame });
  store.dispatch({ type: "END_GESTURE" });
}

function clipColor(kind: StudioLayer["kind"]): string {
  return kind === "text" ? INK.amber : kind === "shape" ? INK.violet : kind === "image" ? INK.image : INK.emerald;
}

function clipLabel(layer: StudioLayer): string {
  if (layer.kind === "text") return layer.text?.text ?? "";
  if (layer.kind === "badge") return `badge: ${layer.text?.text ?? ""}`;
  if (layer.kind === "image") return `image: ${layer.src ?? ""}`;
  return layer.shape ?? "rect";
}

function keyframeLabel(layer: StudioLayer): string {
  const parts = KEYFRAME_PROPS.filter((prop) => (layer.keyframes[prop]?.length ?? 0) > 0).map((prop) => `${prop} ${layer.keyframes[prop]?.length}`);
  return parts.length === 0 ? `No keyframes on ${layer.name}` : `Keyframes of ${layer.name}: ${parts.join(", ")}`;
}

export function StudioTimeline(props: { store: StudioStore }) {
  const store = props.store;
  const state = store.state;
  const laneWidth = signal(0);
  const duration = () => Math.max(1, store.comp()?.duration ?? 0);
  const compKey = () => {
    const comp = store.comp();
    return comp === null ? "" : `${comp.id}:${comp.duration}`;
  };
  const view = signal<TimelineView>(fitView(duration()));
  const frame = () => state().frame;
  const fps = () => store.comp()?.fps ?? 30;
  const playheadLeft = () => TIMELINE_GUTTER + playheadX(frame(), laneWidth(), view());

  let keyed = compKey();
  effect(() => {
    const key = compKey();
    if (key === keyed) return;
    keyed = key;
    untracked(() => view.set(fitView(duration())));
  });

  let seen = frame();
  effect(() => {
    const at = frame();
    if (at === seen) return;
    seen = at;
    const current = untracked(view);
    const next = followPlayhead(at, current, untracked(duration));
    if (next !== current) view.set(next);
  });

  const snapEdges = (skip: string): number[] => {
    const out = [0, duration()];
    for (const layer of store.layers()) {
      if (layer.id !== skip) out.push(layer.from, layer.from + layer.duration);
    }
    for (const seq of previewSequences()) out.push(seq.from, seq.end ?? duration());
    return out;
  };
  let drag: Drag | null = null;
  const begin = (e: PressEvent, lane: StudioLayer | undefined, scrub: boolean): void => {
    store.endGesture();
    const idle: Drag = { mode: "scrub", id: "", startX: e.position.x, pageOrigin: e.pagePosition.x - e.position.x, clip: { from: 0, duration: 0 }, viewStart: 0, moved: false, done: false };
    if (store.tool() === "hand" || e.modifiers.alt) {
      drag = { ...idle, mode: "pan", viewStart: view().start };
      return;
    }
    if (scrub) {
      drag = idle;
      return;
    }
    const width = laneWidth();
    const current = view();
    if (lane === undefined || !clipHit(lane, e.position.x, width, current)) {
      drag = null;
      return;
    }
    if (store.tool() === "razor") {
      drag = { ...idle, mode: "razor", id: lane.id };
      return;
    }
    if (lane.locked) {
      drag = { ...idle, mode: "locked", id: lane.id };
      return;
    }
    const left = clipX(lane.from, width, current);
    const right = clipX(lane.from + lane.duration, width, current);
    const mode: DragMode = e.position.x - left <= EDGE ? "trim-start" : right - e.position.x <= EDGE ? "trim-end" : "move";
    drag = { ...idle, mode, id: lane.id, clip: { from: lane.from, duration: lane.duration } };
  };
  const seekAt = (x: number) => store.dispatch({ type: "SEEK", frame: clampFrame(frameAtX(x, laneWidth(), view()), duration()) });
  const moveTo = (x: number, alt: boolean): void => {
    if (drag === null || drag.done) return;
    const width = laneWidth();
    const current = view();
    if (width <= 0) return;
    if (drag.mode === "pan") {
      view.set({ start: clampStart(drag.viewStart - ((x - drag.startX) / width) * current.span, current.span, duration()), span: current.span });
      return;
    }
    if (drag.mode === "scrub") {
      seekAt(x);
      return;
    }
    if (drag.mode === "razor" || drag.mode === "locked") return;
    if (!drag.moved) {
      if (!store.selection().includes(drag.id)) store.dispatch({ type: "SELECT_LAYER", id: drag.id });
      store.dispatch({ type: "BEGIN_GESTURE" });
      drag.moved = true;
    }
    const delta = Math.round(((x - drag.startX) / width) * current.span);
    const edges = snapEdges(drag.id);
    if (drag.mode === "trim-start") {
      const next = trimStart(drag.clip, drag.clip.from + delta);
      store.dispatch({ type: "TRIM_CLIP_START", id: drag.id, from: snapFrame(next.from, edges, width, current, alt) });
    } else if (drag.mode === "trim-end") {
      const next = trimEnd(drag.clip, drag.clip.from + drag.clip.duration + delta, duration());
      store.dispatch({ type: "TRIM_CLIP_END", id: drag.id, end: snapFrame(next.from + next.duration, edges, width, current, alt) });
    } else {
      store.dispatch({ type: "MOVE_CLIP", id: drag.id, from: snapMove(drag.clip.from + delta, drag.clip.duration, edges, width, current, alt) });
    }
  };
  const click = (e: PressEvent): void => {
    if (drag === null) return;
    const current = drag;
    drag.done = true;
    if (current.mode === "scrub") seekAt(e.position.x);
    else if (current.mode === "razor") store.dispatch({ type: "SPLIT_CLIP_AT", id: current.id, frame: Math.round(frameAtX(e.position.x, laneWidth(), view())) });
    else if (current.mode !== "pan") store.dispatch({ type: "SELECT_LAYER", id: current.id, extend: e.modifiers.shift });
  };
  const release = (): void => {
    if (drag === null) return;
    if (drag.moved) store.dispatch({ type: "END_GESTURE" });
    drag.done = true;
  };
  const touchX = (e: GestureResponderEvent): number => e.pageX - (drag?.pageOrigin ?? 0);
  const laneHandlers: LaneHandlers = {
    onPressDown: begin,
    onPress: click,
    onTouchMove: (e) => moveTo(touchX(e), e.modifiers.alt),
    onMouseMove: (e) => {
      if (e.pressedButton !== null) moveTo(e.position.x, e.modifiers.alt);
      else release();
    },
    onMouseUp: release,
    onTouchEnd: release,
  };
  const trackHandlers: TrackHandlers = {
    onTouchMove: (e) => moveTo(touchX(e), e.modifiers.alt),
    onMouseMove: (e) => {
      if (e.pressedButton !== null) moveTo(e.position.x - TIMELINE_GUTTER, e.modifiers.alt);
      else release();
    },
    onMouseUp: release,
    onTouchEnd: release,
  };

  return (
    <View style={{ ...PANEL_STYLE, height: DOCK_HEIGHT, padding: 12, gap: 8 }}>
      <Transport store={store} view={view} duration={duration} onZoom={(value) => view.set(zoomView(value, frame(), laneWidth(), view(), duration()))} onFit={() => view.set(fitView(duration()))} />
      <View style={{ position: "relative", gap: 2 }}>
        <Ruler store={store} laneWidth={laneWidth} view={view} duration={duration} fps={fps} handlers={laneHandlers} />
        <Tracks store={store} laneWidth={laneWidth} view={view} duration={duration} laneHandlers={laneHandlers} trackHandlers={trackHandlers} />
        <View testID="playhead" style={{ pointerEvents: "none", position: "absolute", left: playheadLeft(), top: 0, bottom: 0, width: PLAYHEAD_WIDTH, backgroundColor: INK.blue }} />
        <View
          testID="playhead-head"
          style={{
            pointerEvents: "none",
            position: "absolute",
            left: playheadLeft() - PLAYHEAD_HEAD / 2,
            top: 0,
            width: 0,
            height: 0,
            borderLeftWidth: PLAYHEAD_HEAD / 2,
            borderRightWidth: PLAYHEAD_HEAD / 2,
            borderTopWidth: PLAYHEAD_HEAD,
            borderLeftColor: "transparent",
            borderRightColor: "transparent",
            borderTopColor: INK.blue,
          }}
        />
      </View>
    </View>
  );
}

function Transport(props: { store: StudioStore; view: () => TimelineView; duration: () => number; onZoom: (value: number) => void; onFit: () => void }) {
  const store = props.store;
  const state = store.state;
  const player = store.player;
  const playing = () => state().playing;
  const flagged = () => store.markers().some((marker) => marker.frame === state().frame);
  const marked = () => state().inFrame !== null || state().outFrame !== null;
  const muted = () => player.muted();
  const step = (by: number) => {
    store.dispatch({ type: "PAUSE" });
    store.dispatch({ type: "SEEK", frame: state().frame + by });
  };
  return (
    <View testID="transport" style={{ height: TRANSPORT_HEIGHT, gap: TRANSPORT_GAP }}>
      <View testID="transport-buttons" style={TRANSPORT_ROW}>
        <StudioButton label="Jump to start" onPress={() => store.dispatch({ type: "SEEK", frame: 0 })} width={56}>
          Start
        </StudioButton>
        <StudioButton label="Previous frame" onPress={() => step(-1)} width={40}>
          -1f
        </StudioButton>
        <StudioButton label={playing() ? "Pause" : "Play"} selected={playing} onPress={() => store.dispatch({ type: "TOGGLE_PLAY" })} width={56}>
          {playing() ? "Pause" : "Play"}
        </StudioButton>
        <StudioButton label="Next frame" onPress={() => step(1)} width={40}>
          +1f
        </StudioButton>
        <StudioButton label="Jump to end" onPress={() => store.dispatch({ type: "SEEK", frame: props.duration() - 1 })} width={48}>
          End
        </StudioButton>
        <View style={{ width: 4 }} />
        <StudioButton label="Loop playback" selected={() => state().loop} onPress={() => store.dispatch({ type: "TOGGLE_LOOP" })} width={52}>
          Loop
        </StudioButton>
        {PLAYBACK_RATES.map((value) => (
          <StudioButton label={`Playback speed ${value}x`} selected={() => state().rate === value} onPress={() => store.dispatch({ type: "SET_RATE", rate: value })} width={44}>
            {`${value}x`}
          </StudioButton>
        ))}
        <View style={{ width: 4 }} />
        <StudioButton label="Set in point at the playhead" selected={() => state().inFrame !== null} onPress={() => store.dispatch({ type: "SET_IN" })} width={36}>
          In
        </StudioButton>
        <StudioButton label="Set out point at the playhead" selected={() => state().outFrame !== null} onPress={() => store.dispatch({ type: "SET_OUT" })} width={40}>
          Out
        </StudioButton>
        <If when={marked()}>
          {() => (
            <StudioButton label="Clear in and out points" onPress={() => store.dispatch({ type: "CLEAR_MARKS" })} width={44}>
              Clear
            </StudioButton>
          )}
        </If>
        <StudioButton label="Split at playhead" disabled={() => splitTargetsAtPlayhead(store).length === 0} onPress={() => splitAtPlayhead(store)}>
          ✂ Split
        </StudioButton>
        <StudioButton label={flagged() ? "Remove the marker at the playhead" : "Add a marker at the playhead"} onPress={() => { store.endGesture(); store.dispatch({ type: "ADD_MARKER", frame: state().frame }); }}>
          {flagged() ? "− Marker" : "+ Marker"}
        </StudioButton>
      </View>
      <View testID="transport-options" style={TRANSPORT_ROW}>
        <View testID="transport-spacer" style={{ flex: 1 }} />
        <StudioSlider testID="timeline-zoom" label="Timeline zoom" style={{ width: ZOOM_WIDTH }} min={0} max={1} step={0.01} value={() => zoomValue(props.view(), props.duration())} onChange={props.onZoom} />
        <StudioButton label="Fit the timeline" testID="timeline-fit" onPress={props.onFit}>
          Fit
        </StudioButton>
        <If when={player.hasAudio()}>
          {() => (
            <>
              <StudioButton label={muted() ? "Unmute sound" : "Mute sound"} selected={muted} onPress={() => player.toggleMute()} width={44}>
                {muted() ? "Muted" : "Sound"}
              </StudioButton>
              <StudioSlider label="Audio volume" style={{ width: VOLUME_WIDTH }} min={0} max={1} step={0.05} value={() => (muted() ? 0 : player.volume())} onChange={(level) => {
                if (player.muted() && level > 0) player.setMuted(false);
                player.setVolume(level);
              }} />
            </>
          )}
        </If>
        <View testID="timecode" style={{ minWidth: TIMECODE_WIDTH, flexShrink: 0, alignItems: "flex-end" }}>
          <Text style={{ color: INK.text, fontSize: 13, fontWeight: 600, ...TABULAR }}>{timecodeLabel(state().frame, player.fps(), props.duration())}</Text>
        </View>
      </View>
    </View>
  );
}

function Ruler(props: { store: StudioStore; laneWidth: Signal<number>; view: () => TimelineView; duration: () => number; fps: () => number; handlers: LaneHandlers }) {
  const store = props.store;
  const state = store.state;
  const width = props.laneWidth;
  const view = props.view;
  const step = () => rulerStep(view().span, width());
  const labels = () => rulerLabels(view(), width(), step());
  const minors = () => rulerMinorTicks(view(), width(), labels());
  const range = () => (state().inFrame === null && state().outFrame === null ? null : { from: state().inFrame ?? 0, to: state().outFrame ?? props.duration() });
  return (
    <View style={{ flexDirection: "row", height: RULER_HEIGHT }}>
      <View style={{ width: TIMELINE_GUTTER, justifyContent: "center" }}>
        <Text style={LABEL}>Timeline</Text>
      </View>
      <View
        testID="ruler"
        style={{ flex: 1, position: "relative", paddingRight: SCROLLBAR_ROOM, cursor: store.tool() === "hand" ? "grab" : "pointer" }}
        onLayout={({ bounds }) => width.set(Math.max(0, bounds.size.width - SCROLLBAR_ROOM))}
        onPressDown={(e) => props.handlers.onPressDown(e, undefined, true)}
        onPress={props.handlers.onPress}
        onTouchMove={props.handlers.onTouchMove}
        onMouseMove={props.handlers.onMouseMove}
        onMouseUp={props.handlers.onMouseUp}
        onTouchEnd={props.handlers.onTouchEnd}
      >
        {minors().map((f) => (
          <View testID={`ruler-tick-${f}`} style={{ pointerEvents: "none", position: "absolute", left: clipX(f, width(), view()), top: 0, width: 1, height: 3, backgroundColor: INK.faint }} />
        ))}
        {labels().map((f) => (
          <View style={{ pointerEvents: "none", position: "absolute", left: clipX(f, width(), view()), top: 0, width: TICK_LABEL_WIDTH, height: 20 }}>
            <View style={{ position: "absolute", left: 0, top: 0, width: 1, height: 6, backgroundColor: INK.muted }} />
            <Text testID={`ruler-label-${f}`} style={{ position: "absolute", left: 4, top: 6, width: 50, color: INK.muted, fontSize: 10, ...TABULAR, numberOfLines: 1 }}>
              {timecode(f, props.fps())}
            </Text>
          </View>
        ))}
        <Each of={store.markers()} key={(marker) => marker.frame}>
          {(marker) => (
            <View
              testID={`marker-${marker().frame}`}
              accessibilityLabel={`Marker ${marker().frame} ${marker().label}`}
              role="button"
              onPress={(e) => {
                if (e.modifiers.alt) store.endGesture();
                store.dispatch(e.modifiers.alt ? { type: "DELETE_MARKER", frame: marker().frame } : { type: "SEEK", frame: marker().frame });
              }}
              style={{ position: "absolute", left: clipX(marker().frame, width(), view()) - MARKER_WIDTH / 2, top: 0, width: MARKER_WIDTH, height: 34, alignItems: "center", cursor: "pointer" }}
            >
              <View style={{ width: 7, height: 5, backgroundColor: INK.rose, borderTopRightRadius: 3, borderBottomRightRadius: 3 }} />
              <View style={{ width: 1.5, height: 29, backgroundColor: INK.rose, opacity: 0.6 }} />
            </View>
          )}
        </Each>
        <Slider
          testID="scrub"
          accessibilityLabel="Scrub the playhead"
          style={{ position: "absolute", left: 0, right: 0, bottom: 0 }}
          min={view().start}
          max={view().start + view().span}
          step={1}
          value={Math.min(Math.max(state().frame, view().start), view().start + view().span)}
          onChange={(e) => store.dispatch({ type: "SEEK", frame: clampFrame(e.value as number, props.duration()) })}
          trackStyle={SCRUB_TRACK}
          indicatorStyle={{ height: 2, borderRadius: 1, backgroundColor: INK.faint }}
          rangeStyle={{ height: 2, borderRadius: 1, backgroundColor: INK.blue }}
          thumbStyle={{ width: 10, height: 10, borderRadius: 5, backgroundColor: "transparent" }}
        />
        <If when={range()}>
          {(r) => (
            <>
              <View testID="inout-range" style={{ pointerEvents: "none", position: "absolute", left: clipX(r().from, width(), view()), width: Math.max(1, clipX(r().to, width(), view()) - clipX(r().from, width(), view())), bottom: 0, height: 3, backgroundColor: INK.amber }} />
              <View testID="inout-start" style={{ ...MARK_BRACKET, left: clipX(r().from, width(), view()) }} />
              <View testID="inout-end" style={{ ...MARK_BRACKET, left: clipX(r().to, width(), view()) - 1 }} />
            </>
          )}
        </If>
      </View>
    </View>
  );
}

function Tracks(props: { store: StudioStore; laneWidth: () => number; view: () => TimelineView; duration: () => number; laneHandlers: LaneHandlers; trackHandlers: TrackHandlers }) {
  const store = props.store;
  const comp = () => store.comp();
  return (
    <Scroll
      testID="tracks"
      style={{ height: TRACKS_HEIGHT }}
      contentStyle={{ gap: TRACK_GAP }}
      scrollbar={TRACKS_SCROLLBAR}
      onTouchMove={props.trackHandlers.onTouchMove}
      onMouseMove={props.trackHandlers.onMouseMove}
      onMouseUp={props.trackHandlers.onMouseUp}
      onTouchEnd={props.trackHandlers.onTouchEnd}
    >
      <TrackRow gutter={<Text style={LABEL_STYLE}>Composition</Text>}>
        <ClipBar from={0} span={props.duration()} laneWidth={props.laneWidth} view={props.view} color={INK.teal} label="Composition track">
          {`${comp()?.id ?? ""} · ${props.duration()} frames`}
        </ClipBar>
      </TrackRow>
      <Each of={previewSequences()} key={(seq, index) => `${seq.name ?? "sequence"}-${index}`}>
        {(seq, index) => (
          <TrackRow gutter={<Text style={LABEL_STYLE}>{`${seq().depth > 1 ? "↳ " : ""}${seq().name ?? `Sequence ${index() + 1}`}`}</Text>}>
            <ClipBar
              from={seq().from}
              span={(seq().end ?? props.duration()) - seq().from}
              laneWidth={props.laneWidth}
              view={props.view}
              color={INK.teal}
              label={`Sequence ${seq().name ?? index() + 1}`}
              onPress={() => store.dispatch({ type: "SEEK", frame: seq().from })}
            >
              {seq().name ?? `Sequence ${index() + 1}`}
            </ClipBar>
          </TrackRow>
        )}
      </Each>
      <Each of={store.layers()} key={(layer) => layer.id}>
        {(layer) => (
          <TrackRow gutter={<LayerGutter store={store} layer={layer} />}>
            <View testID={`lane-${layer().id}`} style={FILL_STYLE} onPressDown={(e) => props.laneHandlers.onPressDown(e, layer(), false)} onPress={props.laneHandlers.onPress} onTouchMove={props.laneHandlers.onTouchMove} onMouseMove={props.laneHandlers.onMouseMove} onMouseUp={props.laneHandlers.onMouseUp} onTouchEnd={props.laneHandlers.onTouchEnd}>
              <LayerClip layer={layer} selected={() => store.selection().includes(layer().id)} laneWidth={props.laneWidth} view={props.view} />
            </View>
          </TrackRow>
        )}
      </Each>
    </Scroll>
  );
}

function TrackRow(props: { gutter: JSX.Element; children?: JSX.Element }) {
  return (
    <View style={{ flexDirection: "row", height: TRACK_HEIGHT, alignItems: "center", paddingRight: SCROLLBAR_ROOM }}>
      <View style={{ width: TIMELINE_GUTTER, height: TRACK_HEIGHT, flexDirection: "row", alignItems: "center", paddingRight: 6 }}>{props.gutter}</View>
      <View style={LANE_STYLE}>{props.children}</View>
    </View>
  );
}

export function LayerEye(props: { store: StudioStore; layer: () => StudioLayer; testPrefix?: string }) {
  const layer = props.layer;
  const toggle = (): void => {
    props.store.endGesture();
    props.store.dispatch({ type: "TOGGLE_VISIBLE", id: layer().id });
  };
  return (
    <View testID={`${props.testPrefix ?? "eye"}-${layer().id}`} accessibilityLabel={`Visibility of ${layer().name}`} role="button" onPress={toggle} style={SLOT_STYLE}>
      <Text style={{ color: layer().visible ? INK.text : INK.faint, fontSize: 12, lineHeight: 14 }}>{layer().visible ? "◉" : "○"}</Text>
    </View>
  );
}

export function LayerLock(props: { store: StudioStore; layer: () => StudioLayer; testPrefix?: string }) {
  const layer = props.layer;
  const toggle = (): void => {
    props.store.endGesture();
    props.store.dispatch({ type: "TOGGLE_LOCK", id: layer().id });
  };
  return (
    <View testID={`${props.testPrefix ?? "lock"}-${layer().id}`} accessibilityLabel={layer().locked ? `Unlock ${layer().name}` : `Lock ${layer().name}`} role="button" onPress={toggle} style={SLOT_STYLE}>
      <Text style={{ color: layer().locked ? INK.amber : INK.faint, fontSize: 12, lineHeight: 14 }}>{layer().locked ? "▣" : "□"}</Text>
    </View>
  );
}

function LayerGutter(props: { store: StudioStore; layer: () => StudioLayer }) {
  const layer = props.layer;
  return (
    <>
      <LayerEye store={props.store} layer={layer} />
      <LayerLock store={props.store} layer={layer} />
      <Text style={{ flex: 1, color: INK.muted, fontSize: 11, numberOfLines: 1 }}>{layer().name}</Text>
    </>
  );
}

function ClipBar(props: { from: number; span: number; laneWidth: () => number; view: () => TimelineView; color: string; label: string; onPress?: () => void; children?: string }) {
  const left = () => clipX(props.from, props.laneWidth(), props.view());
  const width = () => Math.max(2, clipX(props.from + props.span, props.laneWidth(), props.view()) - left());
  return (
    <View
      accessibilityLabel={props.label}
      role={props.onPress === undefined ? undefined : "button"}
      onPress={props.onPress}
      style={{
        position: "absolute",
        left: left(),
        width: width(),
        top: 0,
        bottom: 0,
        borderRadius: 3,
        backgroundColor: props.color,
        borderWidth: 1,
        borderColor: `${props.color}cc`,
        paddingHorizontal: 6,
        justifyContent: "center",
        overflow: "hidden",
        cursor: "pointer",
      }}
    >
      <Text style={{ color: CLIP_TEXT, fontSize: 10, fontWeight: 700, lineHeight: 12, numberOfLines: 1 }}>{props.children ?? ""}</Text>
    </View>
  );
}

export function LayerClip(props: { layer: () => StudioLayer; selected: () => boolean; laneWidth: () => number; view: () => TimelineView }) {
  const layer = props.layer;
  const left = () => clipX(layer().from, props.laneWidth(), props.view());
  const width = () => Math.max(2, clipX(layer().from + layer().duration, props.laneWidth(), props.view()) - left());
  const color = () => clipColor(layer().kind);
  return (
    <View
      testID={`clip-${layer().id}`}
      accessibilityLabel={`Layer ${layer().name}`}
      style={{
        position: "absolute",
        left: left(),
        width: width(),
        top: 0,
        bottom: 0,
        borderRadius: 3,
        backgroundColor: color(),
        borderWidth: 1,
        borderColor: `${color()}cc`,
        opacity: layer().visible ? 1 : 0.55,
        overflow: "hidden",
        cursor: "grab",
      }}
    >
      <TransitionStrip edge="in" transition={() => layer().transitionIn} clipDuration={() => layer().duration} laneWidth={props.laneWidth} view={props.view} />
      <TransitionStrip edge="out" transition={() => layer().transitionOut} clipDuration={() => layer().duration} laneWidth={props.laneWidth} view={props.view} />
      <View style={{ position: "absolute", left: 8, right: 8, top: TRANSITION_HEIGHT, height: TRACK_HEIGHT - TRANSITION_HEIGHT * 2, justifyContent: "center" }}>
        <Text style={{ color: CLIP_TEXT, fontSize: 10, fontWeight: 700, lineHeight: 12, numberOfLines: 1 }}>{clipLabel(layer())}</Text>
      </View>
      <KeyframeStrip layer={layer} laneWidth={props.laneWidth} view={props.view} />
      <If when={props.selected()}>
        {() => (
          <>
            <View testID={`clip-${layer().id}-ring`} style={{ pointerEvents: "none", position: "absolute", left: 0, top: 0, right: 0, bottom: 0, borderWidth: 2, borderColor: INK.white, borderRadius: 2 }} />
            <View testID={`clip-${layer().id}-grip-start`} style={{ ...GRIP_STYLE, left: 2 }} />
            <View testID={`clip-${layer().id}-grip-end`} style={{ ...GRIP_STYLE, right: 2 }} />
          </>
        )}
      </If>
      <View testID={`clip-${layer().id}-start`} style={{ position: "absolute", left: 0, top: 0, bottom: 0, width: EDGE, cursor: "ew-resize" }} />
      <View testID={`clip-${layer().id}-end`} style={{ position: "absolute", right: 0, top: 0, bottom: 0, width: EDGE, cursor: "ew-resize" }} />
    </View>
  );
}

function TransitionStrip(props: { edge: "in" | "out"; transition: () => StudioTransition | null; clipDuration: () => number; laneWidth: () => number; view: () => TimelineView }) {
  const width = (frames: number) => Math.max(2, clipX(frames, props.laneWidth(), props.view()) - clipX(0, props.laneWidth(), props.view()));
  return (
    <If when={props.transition()}>
      {(t) => (
        <View
          accessibilityLabel={`Transition ${props.edge} ${t().kind} ${t().duration}f`}
          style={{ position: "absolute", ...(props.edge === "in" ? { left: 0 } : { right: 0 }), top: 0, width: width(Math.min(t().duration, props.clipDuration())), height: TRANSITION_HEIGHT, backgroundColor: props.edge === "in" ? INK.amber : INK.cyan, borderWidth: 1, borderColor: CLIP_TEXT, pointerEvents: "none" }}
        />
      )}
    </If>
  );
}

function KeyframeStrip(props: { layer: () => StudioLayer; laneWidth: () => number; view: () => TimelineView }) {
  const layer = props.layer;
  const diamonds = () => {
    const width = props.laneWidth();
    const view = props.view();
    const base = clipX(layer().from, width, view);
    const clipWidth = clipX(layer().from + layer().duration, width, view) - base;
    const inside = (x: number): number => clamp(x, 0, Math.max(0, clipWidth - DIAMOND));
    return KEYFRAME_PROPS.flatMap((prop, row) =>
      (layer().keyframes[prop] ?? []).map((keyframe) => ({ prop, row, x: inside(clipX(layer().from + keyframe.frame, width, view) - base - DIAMOND / 2) })),
    );
  };
  return (
    <View testID={`keyframes-${layer().id}`} accessibilityLabel={keyframeLabel(layer())} style={{ position: "absolute", left: 0, right: 0, bottom: 0, height: KEYFRAME_LANES * KEYFRAME_LANE, pointerEvents: "none" }}>
      {diamonds().map((diamond) => (
        <View style={{ position: "absolute", left: diamond.x, top: diamond.row * KEYFRAME_LANE + KEYFRAME_LANE / 2 - DIAMOND / 2, width: DIAMOND, height: DIAMOND, backgroundColor: KEYFRAME_COLORS[diamond.prop], transform: "rotate(45deg)" }} />
      ))}
    </View>
  );
}
