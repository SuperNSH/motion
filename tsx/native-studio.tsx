import { Scroll, Text, View, signal, type JSX, type Signal, type ViewStyle } from "nsh";
import { Button, Input, Slider, Switch, Tab, Tabs, Toggle } from "nsh/base";

import { previewSequences } from "./host";
import { PLAYBACK_RATES, clampFrame, fitStage, timecode } from "./playback";
import { CompositionStage, type PlayerState } from "./player";
import { Path } from "./shapes";

const INK = {
  bg: "#0e1014",
  panel: "#15181e",
  raised: "#1d212a",
  border: "#272c36",
  text: "#e8eaf0",
  muted: "#8b92a3",
  faint: "#5c6373",
  accent: "#4f8cff",
  accentSoft: "#4f8cff2e",
  amber: "#f5b541",
  violet: "#a78bfa",
  teal: "#2dd4bf",
} as const;

const SWATCHES = ["#ffffff", "#0b1220", "#4f8cff", "#34d399", "#f5b541", "#fb7185", "#a78bfa", "#2dd4bf", "#f97316", "#94a3b8"];

const GUTTER = 96;
const FILL: ViewStyle = { position: "absolute", left: 0, top: 0, right: 0, bottom: 0 };
const TRACK_HEIGHT = 24;
const TRACKS_HEIGHT = 136;
const LABEL: ViewStyle = { color: INK.muted, fontSize: 11, fontWeight: 600, letterSpacing: 0.4 };
const MUTED: ViewStyle = { color: INK.muted, fontSize: 12 };
const TRACK_STYLE: ViewStyle = { height: 18, justifyContent: "center" };
const INDICATOR_STYLE: ViewStyle = { height: 3, borderRadius: 2, backgroundColor: INK.border };
const RANGE_STYLE: ViewStyle = { height: 3, borderRadius: 2, backgroundColor: INK.accent };
const THUMB_STYLE: ViewStyle = { width: 12, height: 12, borderRadius: 6, backgroundColor: INK.text };
const INPUT_STYLE: ViewStyle = {
  height: 30,
  paddingHorizontal: 10,
  borderRadius: 6,
  borderWidth: 1,
  borderColor: INK.border,
  backgroundColor: INK.raised,
  color: INK.text,
  fontSize: 13,
};

export type ShapeKind = "rect" | "ellipse" | "line" | "triangle" | "star";

export type OverlayLayer = {
  id: string;
  kind: "text" | "shape";
  name: string;
  visible: boolean;
  from: number;
  duration: number;
  x: number;
  y: number;
  width: number;
  height: number;
  opacity: number;
  color: string;
  text: string;
  fontSize: number;
  fontWeight: number;
  shape: ShapeKind;
  filled: boolean;
  strokeWidth: number;
  radius: number;
};

export type Zoom = "fit" | 0.5 | 1;
export type StudioTab = "inspector" | "layers" | "composition";

type FrameSize = { width: number; height: number };

export type StudioOptions = {
  frame: () => number;
  duration: () => number;
  size: () => FrameSize;
};

export type StudioState = {
  layers: Signal<OverlayLayer[]>;
  selected: Signal<string | null>;
  zoom: Signal<Zoom>;
  safeAreas: Signal<boolean>;
  grid: Signal<boolean>;
  tab: Signal<StudioTab>;
  addText: () => void;
  addShape: (shape?: ShapeKind) => void;
  select: (id: string | null) => void;
  update: (id: string, patch: Partial<OverlayLayer>) => void;
  duplicate: (id: string) => void;
  remove: (id: string) => void;
  toggleVisible: (id: string) => void;
  setZoom: (zoom: Zoom) => void;
  setSafeAreas: (on: boolean) => void;
  setGrid: (on: boolean) => void;
  setTab: (tab: StudioTab) => void;
};

export function layerIsVisible(layer: OverlayLayer, frame: number): boolean {
  return layer.visible && frame >= layer.from && frame < layer.from + layer.duration;
}

const RULER_STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1500, 3000, 6000];

export function rulerStep(duration: number, width: number): number {
  const frameWidth = duration > 0 && width > 0 ? width / duration : 0;
  return RULER_STEPS.find((step) => step * frameWidth >= 64) ?? RULER_STEPS[RULER_STEPS.length - 1];
}

export function barSpan(from: number, span: number, duration: number, laneWidth: number): { left: number; width: number } {
  if (!(duration > 0) || !(laneWidth > 0)) return { left: 0, width: 0 };
  const width = Math.max(2, (span / duration) * laneWidth);
  return { left: Math.min((from / duration) * laneWidth, laneWidth - width), width };
}

export function frameAtPosition(x: number, width: number, duration: number): number {
  if (!(width > 0)) return 0;
  return clampFrame((x / width) * duration, duration);
}

export function trianglePath(width: number, height: number): string {
  return `M ${width / 2} 0 L ${width} ${height} L 0 ${height} Z`;
}

export function starPath(width: number, height: number, points = 5, inner = 0.45): string {
  const cx = width / 2;
  const cy = height / 2;
  const parts: string[] = [];
  for (let i = 0; i < points * 2; i++) {
    const radius = (i % 2 === 0 ? 1 : inner) * Math.min(cx, cy);
    const angle = -Math.PI / 2 + (i * Math.PI) / points;
    parts.push(`${i === 0 ? "M" : "L"} ${(cx + Math.cos(angle) * radius).toFixed(2)} ${(cy + Math.sin(angle) * radius * (height / width)).toFixed(2)}`);
  }
  return `${parts.join(" ")} Z`;
}

export function timecodeLabel(frame: number, fps: number, duration: number): string {
  return `${timecode(frame, fps)} · f ${frame} / ${duration}`;
}

const DEFAULT_LAYER_DURATION = 90;

const SHAPES: ShapeKind[] = ["rect", "ellipse", "line", "triangle", "star"];
const TEXT_PRESETS: [string, (size: FrameSize) => Partial<OverlayLayer>][] = [
  ["Title", (size) => ({ fontSize: Math.round(size.height / 11), fontWeight: 700, y: size.height * 0.44, height: size.height * 0.12 })],
  ["Subtitle", (size) => ({ fontSize: Math.round(size.height / 16), fontWeight: 500, y: size.height * 0.57, height: size.height * 0.08 })],
  ["Caption", (size) => ({ fontSize: Math.round(size.height / 22), fontWeight: 400, y: size.height * 0.88, height: size.height * 0.06 })],
  ["Watermark", (size) => ({ fontSize: Math.round(size.height / 26), fontWeight: 600, x: size.width * 0.8, y: size.height * 0.06, width: size.width * 0.16, height: size.height * 0.07 })],
];

export function createStudio(options: StudioOptions): StudioState {
  const layers = signal<OverlayLayer[]>([]);
  const selected = signal<string | null>(null);
  const zoom = signal<Zoom>("fit");
  const safeAreas = signal(true);
  const grid = signal(false);
  const tab = signal<StudioTab>("inspector");
  let count = 0;

  const spawn = (kind: "text" | "shape", shape: ShapeKind): OverlayLayer => {
    const { width, height } = options.size();
    const total = options.duration();
    const from = clampFrame(options.frame(), total);
    const duration = Math.max(1, Math.min(DEFAULT_LAYER_DURATION, total - from));
    count += 1;
    const base = {
      id: `layer-${count}`,
      kind,
      name: `${kind === "text" ? "Text" : "Shape"} ${count}`,
      visible: true,
      from,
      duration,
      opacity: 1,
      color: kind === "text" ? "#ffffff" : INK.accent,
    };
    if (kind === "text") {
      return {
        ...base,
        x: width * 0.1,
        y: height * 0.44,
        width: width * 0.8,
        height: height * 0.12,
        text: "Title",
        fontSize: Math.round(height / 11),
        fontWeight: 700,
        shape: "rect",
        filled: true,
        strokeWidth: 0,
        radius: 0,
      };
    }
    return {
      ...base,
      x: width * 0.36,
      y: height * 0.3,
      width: width * 0.28,
      height: height * 0.4,
      text: "",
      fontSize: 0,
      fontWeight: 400,
      shape,
      filled: true,
      strokeWidth: Math.max(2, Math.round(height / 90)),
      radius: Math.round(height * 0.04),
    };
  };

  const add = (kind: "text" | "shape", shape: ShapeKind = "rect") => {
    const layer = spawn(kind, shape);
    layers.set([...layers(), layer]);
    selected.set(layer.id);
    tab.set("inspector");
  };

  const update = (id: string, patch: Partial<OverlayLayer>) => {
    const total = Math.max(1, options.duration());
    layers.set(
      layers().map((layer) => {
        if (layer.id !== id) return layer;
        const next = { ...layer, ...patch };
        if (patch.from !== undefined || patch.duration !== undefined) {
          next.from = clampFrame(next.from, total);
          next.duration = Math.max(1, Math.min(Math.round(next.duration), total - next.from));
        }
        return next;
      }),
    );
  };

  const duplicate = (id: string) => {
    const list = layers();
    const source = list.find((layer) => layer.id === id);
    if (source === undefined) return;
    count += 1;
    const copy = { ...source, id: `layer-${count}`, name: `${source.kind === "text" ? "Text" : "Shape"} ${count}`, x: source.x + 16, y: source.y + 16 };
    layers.set([...list, copy]);
    selected.set(copy.id);
    tab.set("inspector");
  };

  const remove = (id: string) => {
    layers.set(layers().filter((layer) => layer.id !== id));
    if (selected() === id) selected.set(null);
  };

  const toggleVisible = (id: string) => {
    layers.set(layers().map((layer) => (layer.id === id ? { ...layer, visible: !layer.visible } : layer)));
  };

  return {
    layers,
    selected,
    zoom,
    safeAreas,
    grid,
    tab,
    addText: () => add("text"),
    addShape: (shape) => add("shape", shape ?? "rect"),
    select: (id) => selected.set(id),
    update,
    duplicate,
    remove,
    toggleVisible,
    setZoom: (value) => zoom.set(value),
    setSafeAreas: (on) => safeAreas.set(on),
    setGrid: (on) => grid.set(on),
    setTab: (value) => tab.set(value),
  };
}

export function nativeStudioWindow(state: PlayerState): () => JSX.Element {
  const studio = createStudio({
    frame: state.frame,
    duration: state.duration,
    size: () => {
      const entry = state.current();
      return { width: entry?.width ?? 1920, height: entry?.height ?? 1080 };
    },
  });
  return () => <NativeStudio state={state} studio={studio} />;
}

export function NativeStudio(props: { state: PlayerState; studio: StudioState }) {
  return (
    <View style={{ flex: 1, backgroundColor: INK.bg, padding: 12, gap: 12 }}>
      <TopBar state={props.state} studio={props.studio} />
      <View style={{ flexDirection: "row", flex: 1, gap: 12, minHeight: 0 }}>
        <StudioStage state={props.state} studio={props.studio} style={{ flex: 1 }} />
        <Sidebar state={props.state} studio={props.studio} style={{ width: 300 }} />
      </View>
      <Dock state={props.state} studio={props.studio} />
    </View>
  );
}

function ChromeButton(props: { label: string; onPress: () => void; selected?: () => boolean; testID?: string; children: string; width?: number }) {
  const selected = props.selected ?? (() => false);
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      onPress={props.onPress}
      selected={selected()}
      style={{
        minWidth: props.width,
        height: 28,
        paddingLeft: 10,
        paddingRight: 10,
        borderRadius: 6,
        borderWidth: 1,
        borderColor: selected() ? INK.accent : INK.border,
        backgroundColor: selected() ? INK.accentSoft : INK.raised,
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <Text style={{ color: selected() ? INK.text : INK.muted, fontSize: 12, fontWeight: 600 }}>{props.children}</Text>
    </Button>
  );
}

function StudioSwitch(props: { label: string; checked: () => boolean; onChange: (checked: boolean) => void; testID?: string }) {
  return (
    <Switch
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={props.checked()}
      onChange={(e) => props.onChange(e.checked)}
      trackStyle={{ width: 30, height: 16, borderRadius: 8, backgroundColor: props.checked() ? INK.accent : INK.border, padding: 2 }}
      thumbStyle={{ width: 12, height: 12, borderRadius: 6, backgroundColor: "#ffffff", transform: `translateX(${props.checked() ? 14 : 0}px)` }}
    />
  );
}

function TopBar(props: { state: PlayerState; studio: StudioState }) {
  const s = props.state;
  const st = props.studio;
  return (
    <View style={{ height: 44, flexDirection: "row", alignItems: "center", gap: 8 }}>
      <View style={{ width: 10, height: 10, borderRadius: 5, backgroundColor: INK.accent }} />
      <Text style={{ color: INK.text, fontSize: 13, fontWeight: 700, letterSpacing: 0.6 }}>NSH Studio</Text>
      <View style={{ width: 6 }} />
      <Each of={s.entries()} key={(entry) => entry.id}>
        {(entry) => (
          <ChromeButton label={`Show composition ${entry().id}`} selected={() => s.current()?.id === entry().id} onPress={() => s.selected.set(entry().id)}>
            {entry().id}
          </ChromeButton>
        )}
      </Each>
      <View style={{ flex: 1 }} />
      <ChromeButton label="Fit zoom" selected={() => st.zoom() === "fit"} onPress={() => st.setZoom("fit")}>
        Fit
      </ChromeButton>
      <ChromeButton label="50% zoom" selected={() => st.zoom() === 0.5} onPress={() => st.setZoom(0.5)}>
        50%
      </ChromeButton>
      <ChromeButton label="100% zoom" selected={() => st.zoom() === 1} onPress={() => st.setZoom(1)}>
        100%
      </ChromeButton>
      <View style={{ width: 6 }} />
      <ChromeButton label="Add a text layer" onPress={st.addText}>
        + Text
      </ChromeButton>
      <ChromeButton label="Add a shape layer" onPress={() => st.addShape()}>
        + Shape
      </ChromeButton>
      <View style={{ width: 6 }} />
      <StudioSwitch label="Safe areas" checked={st.safeAreas} onChange={st.setSafeAreas} />
      <Text style={MUTED}>Safe areas</Text>
    </View>
  );
}

function StudioStage(props: { state: PlayerState; studio: StudioState; style: ViewStyle }) {
  const s = props.state;
  const st = props.studio;
  const box = signal<FrameSize>({ width: 0, height: 0 });
  const placed = () => {
    const entry = s.current();
    const size = box();
    const zoom = st.zoom();
    if (entry === undefined || !(size.width > 0 && size.height > 0)) return { scale: 0, left: 0, top: 0, width: 0, height: 0 };
    const scale = typeof zoom === "number" ? zoom : fitStage(entry.width, entry.height, size.width, size.height).scale;
    const width = entry.width * scale;
    const height = entry.height * scale;
    return { scale, left: (size.width - width) / 2, top: (size.height - height) / 2, width, height };
  };
  return (
    <View
      style={{ ...props.style, backgroundColor: INK.bg, borderRadius: 10, borderWidth: 1, borderColor: INK.border, overflow: "hidden", minHeight: 0 }}
      onLayout={({ bounds }) => box.set({ width: bounds.size.width, height: bounds.size.height })}
    >
      {() => {
        const entry = s.current();
        const p = placed();
        if (entry === undefined) return <Text style={{ ...MUTED, textAlign: "center" }}>No composition registered</Text>;
        return (
          <View
            testID="stage-frame"
            style={{ position: "absolute", left: p.left, top: p.top, width: p.width, height: p.height, overflow: "hidden", backgroundColor: entry.background ?? "#000000" }}
          >
            <View style={{ width: entry.width, height: entry.height, transform: `scale(${p.scale})`, transformOrigin: "top left", overflow: "hidden" }}>
              <View style={FILL}>
                <CompositionStage entry={entry} frame={s.frame} />
              </View>
              <View style={{ ...FILL, pointerEvents: "box-none" }}>
                <Each of={st.layers()} key={(layer) => layer.id}>
                  {(layer) => <OverlayItem layer={layer()} selected={() => st.selected() === layer().id} scale={p.scale} frame={s.frame} onPress={() => st.select(layer().id)} />}
                </Each>
                <Guides show={st.safeAreas()} grid={st.grid()} scale={p.scale} width={entry.width} height={entry.height} />
              </View>
            </View>
          </View>
        );
      }}
    </View>
  );
}

function OverlayItem(props: { layer: OverlayLayer; selected: () => boolean; scale: number; frame: () => number; onPress: () => void }) {
  const l = () => props.layer;
  const hair = () => 1.5 / props.scale;
  const handle = () => 7 / props.scale;
    return (
    <If when={layerIsVisible(props.layer, props.frame())}>
      {() => (
        <View
          accessibilityLabel={`Overlay ${l().name}`}
          role="button"
          onPress={props.onPress}
          style={{ position: "absolute", left: l().x, top: l().y, width: l().width, height: l().height, opacity: l().opacity, cursor: "pointer" }}
        >
          <If when={l().kind === "text"}>
            {() => (
              <Text
                style={{
                  width: "100%",
                  height: "100%",
                  numberOfLines: 1,
                  color: l().color,
                  fontSize: l().fontSize,
                  fontWeight: l().fontWeight,
                  lineHeight: l().fontSize * 1.1,
                  textAlign: "center",
                  textAlignVertical: "center",
                }}
              >
                {l().text}
              </Text>
            )}
          </If>
          <If when={l().kind === "shape"}>{() => <ShapeBody layer={l} />}</If>
          <If when={props.selected()}>
            {() => (
              <View style={{ pointerEvents: "none", position: "absolute", left: -hair(), top: -hair(), right: -hair(), bottom: -hair(), borderWidth: hair(), borderColor: INK.accent }}>
                {[
                  { left: -handle() / 2, top: -handle() / 2 },
                  { right: -handle() / 2, top: -handle() / 2 },
                  { left: -handle() / 2, bottom: -handle() / 2 },
                  { right: -handle() / 2, bottom: -handle() / 2 },
                ].map((at) => (
                  <View style={{ position: "absolute", ...at, width: handle(), height: handle(), backgroundColor: "#ffffff", borderWidth: hair(), borderColor: INK.accent, borderRadius: 1 }} />
                ))}
              </View>
            )}
          </If>
        </View>
      )}
    </If>
  );
}

function ShapeBody(props: { layer: () => OverlayLayer }) {
  const outline = () => ({ backgroundColor: "transparent", borderWidth: props.layer().strokeWidth, borderColor: props.layer().color });
  const path = () => (props.layer().shape === "triangle" ? trianglePath(props.layer().width, props.layer().height) : starPath(props.layer().width, props.layer().height));
  return (
    <>
      <If when={props.layer().shape === "rect"}>
        {() => <View testID={`shape-${props.layer().id}`} style={{ width: "100%", height: "100%", borderRadius: props.layer().radius, backgroundColor: props.layer().color, ...(props.layer().filled ? {} : outline()) }} />}
      </If>
      <If when={props.layer().shape === "ellipse"}>
        {() => <View style={{ width: "100%", height: "100%", borderRadius: Math.min(props.layer().width, props.layer().height) / 2, backgroundColor: props.layer().color, ...(props.layer().filled ? {} : outline()) }} />}
      </If>
      <If when={props.layer().shape === "line"}>
        {() => (
          <View
            style={{
              position: "absolute",
              left: 0,
              right: 0,
              top: props.layer().height / 2 - props.layer().strokeWidth / 2,
              height: props.layer().strokeWidth,
              borderRadius: props.layer().strokeWidth / 2,
              backgroundColor: props.layer().color,
            }}
          />
        )}
      </If>
      <If when={props.layer().shape === "triangle" || props.layer().shape === "star"}>
        {() => <Path d={path()} fill={props.layer().color} stroke={props.layer().filled ? undefined : props.layer().color} strokeWidth={props.layer().strokeWidth} />}
      </If>
    </>
  );
}

function Guides(props: { show: boolean; grid: boolean; scale: number; width: number; height: number }) {
  const hair = 1 / props.scale;
  const rect = (inset: number) => ({ position: "absolute" as const, left: inset, top: inset, width: props.width - inset * 2, height: props.height - inset * 2, borderWidth: hair, borderColor: "#ffffff88" });
  return (
    <>
      <If when={props.grid}>
        {() => (
          <>
            {[1, 2].map((i) => (
              <>
                <View style={{ pointerEvents: "none", position: "absolute", left: (props.width / 3) * i, top: 0, width: hair, height: props.height, backgroundColor: "#ffffff3c" }} />
                <View style={{ pointerEvents: "none", position: "absolute", top: (props.height / 3) * i, left: 0, height: hair, width: props.width, backgroundColor: "#ffffff3c" }} />
              </>
            ))}
          </>
        )}
      </If>
      <If when={props.show}>
        {() => (
          <>
            <View style={{ pointerEvents: "none", ...rect(props.width * 0.035) }}>
              <Text style={{ position: "absolute", left: 6 / props.scale, top: 4 / props.scale, color: "#ffffffaa", fontSize: 11 / props.scale }}>Action safe</Text>
            </View>
            <View style={{ pointerEvents: "none", ...rect(props.width * 0.05) }}>
              <Text style={{ position: "absolute", left: 6 / props.scale, top: 4 / props.scale, color: "#ffffffaa", fontSize: 11 / props.scale }}>Title safe</Text>
            </View>
          </>
        )}
      </If>
    </>
  );
}

function Dock(props: { state: PlayerState; studio: StudioState }) {
  const s = props.state;
  const lane = signal<FrameSize>({ width: 0, height: 0 });
  const duration = () => Math.max(1, s.duration());
  const playheadLeft = () => GUTTER + (s.frame() / duration()) * lane().width;
  return (
    <View style={{ height: 236, backgroundColor: INK.panel, borderRadius: 10, borderWidth: 1, borderColor: INK.border, padding: 12, gap: 10 }}>
      <Transport state={s} />
      <View style={{ position: "relative", gap: 2 }}>
        <Ruler state={s} lane={lane} duration={duration} />
        <Tracks state={s} studio={props.studio} lane={lane} duration={duration} />
        <View
          style={{ pointerEvents: "none", position: "absolute", left: playheadLeft(), top: 0, bottom: 0, width: 2, marginLeft: -1, backgroundColor: INK.text }}
        />
      </View>
    </View>
  );
}

function Transport(props: { state: PlayerState }) {
  const s = props.state;
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
      <ChromeButton label="Jump to start" onPress={() => s.seek(0)} width={56}>
        Start
      </ChromeButton>
      <ChromeButton label="Previous frame" onPress={() => s.step(-1)} width={40}>
        -1f
      </ChromeButton>
      <ChromeButton label={s.playing() ? "Pause" : "Play"} onPress={() => s.toggle()} width={56} selected={() => s.playing()}>
        {s.playing() ? "Pause" : "Play"}
      </ChromeButton>
      <ChromeButton label="Next frame" onPress={() => s.step(1)} width={40}>
        +1f
      </ChromeButton>
      <ChromeButton label="Jump to end" onPress={() => s.toEnd()} width={48}>
        End
      </ChromeButton>
      <View style={{ width: 8 }} />
      <ChromeButton label="Loop playback" onPress={() => s.toggleLoop()} selected={() => s.loop()} width={52}>
        Loop
      </ChromeButton>
      {PLAYBACK_RATES.map((value) => (
        <ChromeButton label={`Playback speed ${value}x`} onPress={() => s.setRate(value)} selected={() => s.rate() === value} width={44}>
          {`${value}x`}
        </ChromeButton>
      ))}
      <View style={{ width: 8 }} />
      <ChromeButton label="Set in point at the playhead" onPress={() => s.markIn()} selected={() => s.inPoint() !== null} width={36}>
        In
      </ChromeButton>
      <ChromeButton label="Set out point at the playhead" onPress={() => s.markOut()} selected={() => s.outPoint() !== null} width={40}>
        Out
      </ChromeButton>
      <If when={s.inPoint() !== null || s.outPoint() !== null}>
        {() => (
          <ChromeButton label="Clear in and out points" onPress={() => s.clearMarks()} width={44}>
            Clear
          </ChromeButton>
        )}
      </If>
      <View style={{ flex: 1 }} />
      <If when={s.hasAudio()}>
        {() => (
          <>
            <ChromeButton label={s.muted() ? "Unmute sound" : "Mute sound"} onPress={() => s.toggleMute()} selected={() => s.muted()} width={44}>
              {s.muted() ? "Muted" : "Sound"}
            </ChromeButton>
            <Slider
              accessibilityLabel="Audio volume"
              style={{ width: 72 }}
              min={0}
              max={1}
              step={0.05}
              value={s.muted() ? 0 : s.volume()}
              onChange={(e) => {
                const level = e.value as number;
                if (s.muted() && level > 0) s.setMuted(false);
                s.setVolume(level);
              }}
              trackStyle={TRACK_STYLE}
              indicatorStyle={INDICATOR_STYLE}
              rangeStyle={RANGE_STYLE}
              thumbStyle={THUMB_STYLE}
            />
          </>
        )}
      </If>
      <View testID="timecode" style={{ minWidth: 150, alignItems: "flex-end" }}>
        <Text style={{ color: INK.text, fontSize: 13, fontWeight: 600, fontVariant: ["tabular-nums"] }}>{timecodeLabel(s.frame(), s.fps(), s.duration())}</Text>
      </View>
    </View>
  );
}

function Ruler(props: { state: PlayerState; lane: Signal<FrameSize>; duration: () => number }) {
  const s = props.state;
  const width = () => props.lane().width;
  const step = () => rulerStep(props.duration(), width());
  const ticks = () => {
    const out: number[] = [];
    const w = width();
    for (let f = 0; f <= props.duration(); f += step()) {
      if (f > 0 && (f / props.duration()) * w + 56 > w) break;
      out.push(f);
    }
    return out;
  };
  const seekAt = (x: number) => s.seek(frameAtPosition(x, width(), props.duration()));
  const first = () => s.inPoint() ?? 0;
  const last = () => s.outPoint() ?? props.duration() - 1;
  return (
    <View style={{ flexDirection: "row", height: 34 }}>
      <View style={{ width: GUTTER, justifyContent: "center" }}>
        <Text style={LABEL}>Timeline</Text>
      </View>
      <View
        testID="ruler"
        style={{ flex: 1, position: "relative" }}
        onLayout={({ bounds }) => props.lane.set({ width: bounds.size.width, height: bounds.size.height })}
        onPress={(e) => seekAt(e.position.x)}
        onMouseMove={(e) => {
          if (e.pressedButton !== null) seekAt(e.position.x);
        }}
      >
        {ticks().map((f) => (
          <View style={{ pointerEvents: "none", position: "absolute", left: (f / props.duration()) * width(), top: 0, width: 56, height: 20 }}>
            <View style={{ position: "absolute", left: 0, top: 0, width: 1, height: 5, backgroundColor: INK.faint }} />
            <Text style={{ position: "absolute", left: 4, top: 6, width: 52, color: INK.muted, fontSize: 10, fontVariant: ["tabular-nums"], numberOfLines: 1 }}>
              {timecode(f, s.fps())}
            </Text>
          </View>
        ))}
        <If when={s.inPoint() !== null || s.outPoint() !== null}>
          {() => <View style={{ pointerEvents: "none", position: "absolute", left: (first() / props.duration()) * width(), width: ((last() - first()) / props.duration()) * width(), top: 0, bottom: 0, backgroundColor: INK.accentSoft }} />}
        </If>
        <Slider
          testID="scrub"
          accessibilityLabel="Scrub the playhead"
          style={{ position: "absolute", left: 0, right: 0, bottom: 0 }}
          min={0}
          max={Math.max(0, props.duration() - 1)}
          step={1}
          value={s.frame()}
          onChange={(e) => s.seek(e.value as number)}
          trackStyle={{ height: 14, justifyContent: "center", backgroundColor: "transparent" }}
          indicatorStyle={{ height: 2, borderRadius: 1, backgroundColor: INK.faint }}
          rangeStyle={{ height: 2, borderRadius: 1, backgroundColor: INK.accent }}
          thumbStyle={{ width: 10, height: 10, borderRadius: 5, backgroundColor: INK.text }}
        />
      </View>
    </View>
  );
}

function TrackRow(props: { label: string; children?: JSX.Element }) {
  return (
    <View style={{ flexDirection: "row", height: TRACK_HEIGHT, alignItems: "center" }}>
      <View style={{ width: GUTTER, paddingRight: 8, justifyContent: "center" }}>
        <Text style={{ color: INK.muted, fontSize: 11, numberOfLines: 1 }}>
          {props.label}
        </Text>
      </View>
      <View style={{ flex: 1, height: TRACK_HEIGHT - 4, borderRadius: 4, backgroundColor: INK.raised }}>{props.children}</View>
    </View>
  );
}

function ClipBar(props: { from: number; span: number; duration: number; lane: Signal<FrameSize>; color: string; selected?: () => boolean; label: string; onPress: () => void; children?: string }) {
  const span = () => barSpan(props.from, props.span, props.duration, props.lane().width);
  return (
    <View
      accessibilityLabel={props.label}
      role="button"
      onPress={props.onPress}
      style={{
        position: "absolute",
        left: span().left,
        width: span().width,
        top: 0,
        bottom: 0,
        borderRadius: 3,
        backgroundColor: (props.selected?.() ?? false) ? INK.text : props.color,
        borderWidth: (props.selected?.() ?? false) ? 1.5 : 1,
        borderColor: (props.selected?.() ?? false) ? INK.accent : `${props.color}cc`,
        paddingHorizontal: 6,
        justifyContent: "center",
        overflow: "hidden",
        cursor: "pointer",
      }}
    >
      <Text style={{ color: (props.selected?.() ?? false) ? INK.bg : "#0b0d12", fontSize: 10, fontWeight: 700, numberOfLines: 1 }}>
        {props.children ?? ""}
      </Text>
    </View>
  );
}

function Tracks(props: { state: PlayerState; studio: StudioState; lane: Signal<FrameSize>; duration: () => number }) {
  const s = props.state;
  const st = props.studio;
  return (
    <Scroll style={{ height: TRACKS_HEIGHT }} contentStyle={{ gap: 2 }}>
      <TrackRow label="Composition">
        <ClipBar from={0} span={props.duration()} duration={props.duration()} lane={props.lane} color={INK.teal} label="Composition track" onPress={() => {}}>
          {`${s.current()?.id ?? ""} · ${props.duration()} frames`}
        </ClipBar>
      </TrackRow>
      <Each of={previewSequences()} key={(seq, index) => `${seq.name ?? "sequence"}-${index}`}>
        {(seq, index) => (
          <TrackRow label={`${seq().depth > 1 ? "↳ " : ""}${seq().name ?? `Sequence ${index() + 1}`}`}>
            <ClipBar from={seq().from} span={(seq().end ?? props.duration()) - seq().from} duration={props.duration()} lane={props.lane} color={INK.teal} label={`Sequence ${seq().name ?? index() + 1}`} onPress={() => s.seek(seq().from)}>
              {seq().name ?? `Sequence ${index() + 1}`}
            </ClipBar>
          </TrackRow>
        )}
      </Each>
      <Each of={st.layers()} key={(layer) => layer.id}>
        {(layer) => (
          <TrackRow label={layer().name}>
            <ClipBar
              from={layer().from}
              span={layer().duration}
              duration={props.duration()}
              lane={props.lane}
              color={layer().kind === "text" ? INK.amber : INK.violet}
              selected={() => st.selected() === layer().id}
              label={`Layer ${layer().name}`}
              onPress={() => st.select(layer().id)}
            >
              {layer().kind === "text" ? layer().text : layer().shape}
            </ClipBar>
          </TrackRow>
        )}
      </Each>
    </Scroll>
  );
}

function Sidebar(props: { state: PlayerState; studio: StudioState; style: ViewStyle }) {
  const st = props.studio;
  const tabs: [StudioTab, string][] = [
    ["inspector", "Inspector"],
    ["layers", "Layers"],
    ["composition", "Composition"],
  ];
  return (
    <View style={{ ...props.style, backgroundColor: INK.panel, borderRadius: 10, borderWidth: 1, borderColor: INK.border, overflow: "hidden" }}>
      <Tabs style={{ flexDirection: "row", borderBottomWidth: 1, borderBottomColor: INK.border }} indicatorStyle={{ height: 2, backgroundColor: INK.accent, marginBottom: -1 }}>
        {tabs.map(([id, title]) => (
          <Tab
            accessibilityLabel={`${title} tab`}
            selected={st.tab() === id}
            onPress={() => st.setTab(id)}
            style={{ flex: 1, paddingVertical: 10, alignItems: "center" }}
          >
            <Text style={{ color: st.tab() === id ? INK.text : INK.muted, fontSize: 12, fontWeight: 600 }}>{title}</Text>
          </Tab>
        ))}
      </Tabs>
      <Scroll style={{ flex: 1 }} contentStyle={{ padding: 12, gap: 14 }}>
        <If when={st.tab() === "inspector"}>{() => <InspectorPanel state={props.state} studio={st} />}</If>
        <If when={st.tab() === "layers"}>{() => <LayersPanel state={props.state} studio={st} />}</If>
        <If when={st.tab() === "composition"}>{() => <CompositionPanel state={props.state} studio={st} />}</If>
      </Scroll>
    </View>
  );
}

function Section(props: { title: string; children?: JSX.Element }) {
  return (
    <View style={{ gap: 8 }}>
      <Text style={LABEL}>{props.title}</Text>
      {props.children}
    </View>
  );
}

function Field(props: { id: string; label: string; min: number; max: number; step: number; value: () => number; format?: (value: number) => string; onChange: (value: number) => void }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
      <Text style={{ width: 56, color: INK.muted, fontSize: 11 }}>{props.label}</Text>
      <Slider
        testID={`inspector-${props.id}`}
        accessibilityLabel={props.label}
        style={{ flex: 1 }}
        min={props.min}
        max={props.max}
        step={props.step}
        value={props.value()}
        onChange={(e) => props.onChange(e.value as number)}
        trackStyle={TRACK_STYLE}
        indicatorStyle={INDICATOR_STYLE}
        rangeStyle={RANGE_STYLE}
        thumbStyle={THUMB_STYLE}
      />
      <View testID={`${props.id}-value`} style={{ width: 44, alignItems: "flex-end" }}>
        <Text style={{ color: INK.text, fontSize: 11, fontVariant: ["tabular-nums"] }}>{(props.format ?? String)(props.value())}</Text>
      </View>
    </View>
  );
}

function InspectorPanel(props: { state: PlayerState; studio: StudioState }) {
  const st = props.studio;
  const layer = () => st.layers().find((item) => item.id === st.selected());
  return (
    <If when={layer()} else={<Text style={MUTED}>Select a layer to edit it</Text>}>
      {(l) => {
        const s = props.state;
        const size = () => {
          const entry = s.current();
          return { width: entry?.width ?? 0, height: entry?.height ?? 0 };
        };
        const total = () => Math.max(1, s.duration());
        const patch = (changes: Partial<OverlayLayer>) => st.update(l().id, changes);
        const isText = () => l().kind === "text";
        return (
          <>
            <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
              <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: isText() ? INK.amber : INK.violet }} />
              <Text style={{ flex: 1, color: INK.text, fontSize: 14, fontWeight: 700, numberOfLines: 1 }}>{l().name}</Text>
              <StudioSwitch label="Layer visible" checked={() => l().visible} onChange={(visible) => patch({ visible })} />
            </View>
            <View style={{ flexDirection: "row", gap: 8 }}>
              <ChromeButton label="Duplicate layer" onPress={() => st.duplicate(l().id)}>
                Duplicate
              </ChromeButton>
              <ChromeButton label="Delete layer" onPress={() => st.remove(l().id)}>
                Delete
              </ChromeButton>
            </View>
            <Section title="Timing">
              <Field id="start" label="Start" min={0} max={total() - 1} step={1} value={() => l().from} onChange={(from) => patch({ from })} />
              <Field id="duration" label="Duration" min={1} max={total() - l().from} step={1} value={() => l().duration} onChange={(duration) => patch({ duration })} />
            </Section>
            <If when={isText()}>
              {() => (
                <Section title="Text">
                  <Input
                    testID="inspector-text"
                    accessibilityLabel="Layer text"
                    value={l().text}
                    placeholder="Text"
                    style={INPUT_STYLE}
                    onChange={(e) => patch({ text: e.value })}
                  />
                  <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>
                    {TEXT_PRESETS.map(([title, preset]) => (
                      <ChromeButton label={`${title} preset`} onPress={() => patch(preset(size()))}>
                        {title}
                      </ChromeButton>
                    ))}
                  </View>
                  <Field id="font-size" label="Size" min={6} max={Math.round(size().height / 3)} step={1} value={() => l().fontSize} onChange={(fontSize) => patch({ fontSize: Math.round(fontSize) })} />
                </Section>
              )}
            </If>
            <If when={!isText()}>
              {() => (
                <Section title="Shape">
                  <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>
                    {SHAPES.map((shape) => (
                      <Toggle
                        accessibilityLabel={`${shape} shape`}
                        pressed={l().shape === shape}
                        onChange={() => patch({ shape })}
                        style={{
                          height: 26,
                          paddingRight: 9,
                          paddingLeft: 9,
                          borderRadius: 6,
                          borderWidth: 1,
                          borderColor: l().shape === shape ? INK.accent : INK.border,
                          backgroundColor: l().shape === shape ? INK.accentSoft : INK.raised,
                          alignItems: "center",
                          justifyContent: "center",
                        }}
                      >
                        <Text style={{ color: l().shape === shape ? INK.text : INK.muted, fontSize: 11, fontWeight: 600 }}>{shape}</Text>
                      </Toggle>
                    ))}
                  </View>
                  <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
                    <Text style={{ width: 56, color: INK.muted, fontSize: 11 }}>Filled</Text>
                    <StudioSwitch label="Shape filled" checked={() => l().filled} onChange={(filled) => patch({ filled })} />
                  </View>
                  <Field id="stroke" label="Stroke" min={0} max={Math.round(size().height / 40)} step={1} value={() => l().strokeWidth} onChange={(strokeWidth) => patch({ strokeWidth })} />
                  <Field id="radius" label="Radius" min={0} max={Math.round(l().height / 2)} step={1} value={() => l().radius} onChange={(radius) => patch({ radius })} />
                </Section>
              )}
            </If>
            <Section title="Color">
              <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>
                {SWATCHES.map((color) => (
                  <View
                    accessibilityLabel={`Color ${color}`}
                    role="button"
                    onPress={() => patch({ color })}
                    style={{ width: 20, height: 20, borderRadius: 10, backgroundColor: color, borderWidth: 2, borderColor: l().color === color ? INK.text : INK.border, cursor: "pointer" }}
                  />
                ))}
              </View>
              <Text style={{ color: INK.muted, fontSize: 11, fontVariant: ["tabular-nums"] }}>{l().color.toUpperCase()}</Text>
            </Section>
            <Section title="Transform">
              <Field id="x" label="X" min={0} max={Math.round(size().width)} step={1} value={() => Math.round(l().x)} onChange={(x) => patch({ x })} />
              <Field id="y" label="Y" min={0} max={Math.round(size().height)} step={1} value={() => Math.round(l().y)} onChange={(y) => patch({ y })} />
              <Field id="w" label="W" min={8} max={Math.round(size().width)} step={1} value={() => Math.round(l().width)} onChange={(width) => patch({ width })} />
              <Field id="h" label="H" min={8} max={Math.round(size().height)} step={1} value={() => Math.round(l().height)} onChange={(height) => patch({ height })} />
              <Field id="opacity" label="Opacity" min={0} max={1} step={0.01} value={() => l().opacity} format={(value) => value.toFixed(2)} onChange={(opacity) => patch({ opacity })} />
            </Section>
          </>
        );
      }}
    </If>
  );
}

function LayersPanel(props: { state: PlayerState; studio: StudioState }) {
  const s = props.state;
  const st = props.studio;
  return (
    <>
      <View style={{ flexDirection: "row", gap: 8 }}>
        <ChromeButton label="Layers: add text" onPress={st.addText}>
          + Text
        </ChromeButton>
        <ChromeButton label="Layers: add shape" onPress={() => st.addShape()}>
          + Shape
        </ChromeButton>
      </View>
      <Section title={`Overlay layers · ${st.layers().length}`}>
        <If when={st.layers().length === 0}>
          {() => <Text style={MUTED}>No overlay layers yet</Text>}
        </If>
        <Each of={st.layers()} key={(layer) => layer.id}>
          {(layer) => (
            <View
              accessibilityLabel={`Select layer ${layer().name}`}
              role="button"
              onPress={() => st.select(layer().id)}
              style={{ flexDirection: "row", alignItems: "center", gap: 8, padding: 8, borderRadius: 6, backgroundColor: st.selected() === layer().id ? INK.accentSoft : INK.raised, cursor: "pointer" }}
            >
              <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: layer().kind === "text" ? INK.amber : INK.violet }} />
              <View style={{ flex: 1 }}>
                <Text style={{ color: INK.text, fontSize: 12, fontWeight: 600, numberOfLines: 1 }}>
                  {layer().name}
                </Text>
                <Text style={{ color: INK.muted, fontSize: 10, fontVariant: ["tabular-nums"] }}>{`${layer().from} · ${layer().duration} frames`}</Text>
              </View>
              <StudioSwitch label={`Visibility of ${layer().name}`} checked={() => layer().visible} onChange={() => st.toggleVisible(layer().id)} />
            </View>
          )}
        </Each>
      </Section>
      <Section title="Sequences">
        <If when={previewSequences().length === 0}>
          {() => <Text style={MUTED}>No named sequences in this composition</Text>}
        </If>
        <Each of={previewSequences()} key={(seq, index) => `${seq.name ?? "sequence"}-${index}`}>
          {(seq, index) => (
            <View accessibilityLabel={`Seek to sequence ${seq().name ?? index() + 1}`} role="button" onPress={() => s.seek(seq().from)} style={{ flexDirection: "row", alignItems: "center", gap: 8, padding: 8, borderRadius: 6, backgroundColor: INK.raised, cursor: "pointer" }}>
              <View style={{ width: 8, height: 8, borderRadius: 4, backgroundColor: INK.teal }} />
              <Text style={{ flex: 1, color: INK.text, fontSize: 12, numberOfLines: 1 }}>
                {seq().name ?? `Sequence ${index() + 1}`}
              </Text>
              <Text style={{ color: INK.muted, fontSize: 10, fontVariant: ["tabular-nums"] }}>{`${seq().from} → ${seq().end ?? "end"}`}</Text>
            </View>
          )}
        </Each>
      </Section>
    </>
  );
}

function CompositionPanel(props: { state: PlayerState; studio: StudioState }) {
  const s = props.state;
  const st = props.studio;
  const entry = () => s.current();
  return (
    <>
      <Section title="Composition">
        <Each of={s.entries()} key={(item) => item.id}>
          {(item) => (
            <ChromeButton label={`Show composition ${item().id}`} selected={() => entry()?.id === item().id} onPress={() => s.selected.set(item().id)}>
              {item().id}
            </ChromeButton>
          )}
        </Each>
      </Section>
      <Section title="Frame">
        <Text style={{ color: INK.text, fontSize: 12 }}>{`${entry()?.width ?? 0} × ${entry()?.height ?? 0}`}</Text>
        <Text style={{ color: INK.text, fontSize: 12 }}>{`${s.fps()} fps`}</Text>
        <Text style={{ color: INK.text, fontSize: 12, fontVariant: ["tabular-nums"] }}>{`${s.duration()} frames · ${timecode(s.duration(), s.fps())}`}</Text>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <View style={{ width: 14, height: 14, borderRadius: 3, backgroundColor: entry()?.background ?? "#000000", borderWidth: 1, borderColor: INK.border }} />
          <Text style={{ color: INK.muted, fontSize: 11 }}>{entry()?.background ?? "default"}</Text>
        </View>
      </Section>
      <Section title="Preview">
        <SwitchRow label="Loop the preview" checked={() => s.loop()} onChange={(on) => s.setLoop(on)} />
        <SwitchRow label="Safe guides" checked={st.safeAreas} onChange={st.setSafeAreas} />
        <SwitchRow label="Background grid" checked={st.grid} onChange={st.setGrid} />
      </Section>
    </>
  );
}

function SwitchRow(props: { label: string; checked: () => boolean; onChange: (checked: boolean) => void }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
      <Text style={{ color: INK.text, fontSize: 12 }}>{props.label}</Text>
      <StudioSwitch label={props.label} checked={props.checked} onChange={props.onChange} />
    </View>
  );
}
