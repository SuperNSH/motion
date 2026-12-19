import { Text, View, effect, signal, untracked, type JSX, type TextStyle, type ViewStyle } from "nsh";
import { Button, Input, Slider, Switch, Tab, Tabs } from "nsh/base";

export const INK = {
  bg: "#090b10",
  panel: "#11141c",
  card: "#191e2b",
  border: "#23293a",
  text: "#e8eaf0",
  muted: "#8b92a3",
  faint: "#5c6373",
  blue: "#4f8cff",
  blueSoft: "#4f8cff2e",
  amber: "#f5b541",
  amberSoft: "#f5b54126",
  emerald: "#34d399",
  emeraldSoft: "#34d39926",
  violet: "#a78bfa",
  teal: "#2dd4bf",
  // why: the browser Studio's timeline tints an image layer this colour (30-timeline.js kindColor).
  image: "#4fcfb0",
  cyan: "#22d3ee",
  rose: "#fb7185",
  white: "#ffffff",
  stage: "#0b0d11",
  stageBorder: "#1f2533",
} as const;

export const STUDIO_FONT_SIZE = 12;
export const TRACK_HEIGHT = 24;
const ICON_SIZE = 28;
const NUMBER_WIDTH = 96;
const FIELD_LABEL_WIDTH = 80;
const FIELD_VALUE_WIDTH = 44;

export const LABEL: TextStyle = { color: INK.muted, fontSize: 11, fontWeight: 600, letterSpacing: 0.4 };
export const MUTED: TextStyle = { color: INK.muted, fontSize: STUDIO_FONT_SIZE };
export const TABULAR: TextStyle = { fontVariant: ["tabular-nums"] };
export const TRACK_STYLE: ViewStyle = { height: 18, justifyContent: "center" };
export const INDICATOR_STYLE: ViewStyle = { height: 3, borderRadius: 2, backgroundColor: INK.border };
export const RANGE_STYLE: ViewStyle = { height: 3, borderRadius: 2, backgroundColor: INK.blue };
export const THUMB_STYLE: ViewStyle = { width: 12, height: 12, borderRadius: 6, backgroundColor: INK.text };
export const INPUT_STYLE: TextStyle = {
  height: 30,
  paddingHorizontal: 10,
  borderRadius: 6,
  borderWidth: 1,
  borderColor: INK.border,
  backgroundColor: INK.card,
  color: INK.text,
  fontSize: 13,
};
export const PANEL_STYLE: ViewStyle = { backgroundColor: INK.panel, borderRadius: 10, borderWidth: 1, borderColor: INK.border };

export function disabled(is: boolean): ViewStyle {
  return is ? { opacity: 0.38 } : {};
}

export function displayNumber(value: number): string {
  const rounded = Math.round(value * 100) / 100;
  return rounded === 0 ? "0" : String(rounded);
}

export function percent(value: number): string {
  return displayNumber(value * 100);
}

type ButtonTone = "default" | "accent" | "danger";

function buttonOn(props: { selected?: () => boolean }): boolean {
  return props.selected?.() ?? false;
}

function buttonOff(props: { disabled?: () => boolean }): boolean {
  return props.disabled?.() ?? false;
}

function buttonStyle(on: boolean, off: boolean, tone: ButtonTone, width: number | undefined, square: boolean): ViewStyle {
  const border = on || tone === "accent" ? INK.blue : tone === "danger" ? INK.rose : INK.border;
  const background = on || tone === "accent" ? INK.blueSoft : INK.card;
  const box: ViewStyle = square ? { width: ICON_SIZE, height: ICON_SIZE, paddingLeft: 0, paddingRight: 0 } : { minWidth: width, height: 28, paddingLeft: 10, paddingRight: 10 };
  return {
    ...box,
    borderRadius: 6,
    borderWidth: 1,
    borderColor: border,
    backgroundColor: background,
    alignItems: "center",
    justifyContent: "center",
    ...disabled(off),
  };
}

function buttonTextStyle(on: boolean, off: boolean, tone: ButtonTone, square: boolean): TextStyle {
  if (square) return { color: INK.text, fontSize: 14, fontWeight: 500 };
  const color = off ? INK.faint : on || tone === "accent" ? INK.text : tone === "danger" ? INK.rose : INK.muted;
  return { color, fontSize: STUDIO_FONT_SIZE, fontWeight: 600 };
}

export function StudioButton(props: {
  label: string;
  onPress: () => void;
  selected?: () => boolean;
  disabled?: () => boolean;
  testID?: string;
  children: string;
  width?: number;
  square?: boolean;
  tone?: ButtonTone;
}) {
  const tone = props.tone ?? "default";
  const square = props.square === true;
  return (
    <Button
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityState={{ selected: buttonOn(props), disabled: buttonOff(props) || undefined }}
      selected={buttonOn(props)}
      disabled={buttonOff(props)}
      onPress={props.onPress}
      style={buttonStyle(buttonOn(props), buttonOff(props), tone, props.width, square)}
    >
      <Text style={buttonTextStyle(buttonOn(props), buttonOff(props), tone, square)}>{props.children}</Text>
    </Button>
  );
}

function switchOn(props: { checked: () => boolean }): boolean {
  return props.checked();
}

function switchOff(props: { disabled?: boolean }): boolean {
  return props.disabled ?? false;
}

export function StudioSwitch(props: { label: string; checked: () => boolean; onChange: (checked: boolean) => void; testID?: string; disabled?: boolean }) {
  return (
    <Switch
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={switchOn(props)}
      disabled={switchOff(props)}
      onChange={(e) => props.onChange(e.checked)}
      trackStyle={{ width: 30, height: 16, borderRadius: 8, backgroundColor: switchOn(props) ? INK.blue : INK.border, padding: 2 }}
      thumbStyle={{ width: 12, height: 12, borderRadius: 6, backgroundColor: INK.white, transform: `translateX(${switchOn(props) ? 14 : 0}px)` }}
    />
  );
}

export function Section(props: { title: string; children?: JSX.Element; right?: JSX.Element }) {
  return (
    <View style={{ gap: 8 }}>
      <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
        <Text style={LABEL}>{props.title}</Text>
        {props.right}
      </View>
      {props.children}
    </View>
  );
}

export type DragHandlers = { onDragStart?: () => void; onDragEnd?: () => void };

export function StudioSlider(props: {
  testID?: string;
  label: string;
  style?: ViewStyle;
  min: number;
  max: number;
  step: number;
  value: () => number;
  onChange: (value: number) => void;
  thumbStyle?: ViewStyle;
  disabled?: boolean;
} & DragHandlers) {
  let dragging = false;
  return (
    <Slider
      testID={props.testID}
      accessibilityLabel={props.label}
      style={props.style}
      min={props.min}
      max={props.max}
      step={props.step}
      value={props.value()}
      disabled={props.disabled ?? false}
      onChange={(e) => {
        if (props.disabled === true) return;
        // why: nsh's Slider reports no drag start, so the first change of a press opens the gesture.
        if (!dragging) {
          dragging = true;
          props.onDragStart?.();
        }
        props.onChange(e.value as number);
      }}
      onChangeEnd={() => {
        if (!dragging) return;
        dragging = false;
        props.onDragEnd?.();
      }}
      trackStyle={TRACK_STYLE}
      indicatorStyle={INDICATOR_STYLE}
      rangeStyle={RANGE_STYLE}
      thumbStyle={props.thumbStyle ?? THUMB_STYLE}
    />
  );
}

export function Field(props: {
  id: string;
  label: string;
  min: number;
  max: number;
  step: number;
  value: () => number;
  format?: (value: number) => string;
  onChange: (value: number) => void;
  disabled?: boolean;
} & DragHandlers) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 8, ...disabled(props.disabled ?? false) }}>
      <Text style={{ width: FIELD_LABEL_WIDTH, color: INK.muted, fontSize: 11, numberOfLines: 1 }}>{props.label}</Text>
      <StudioSlider testID={`inspector-${props.id}`} label={props.label} style={{ flex: 1 }} min={props.min} max={props.max} step={props.step} value={props.value} onChange={props.onChange} onDragStart={props.onDragStart} onDragEnd={props.onDragEnd} disabled={props.disabled ?? false} />
      <View testID={`${props.id}-value`} style={{ width: FIELD_VALUE_WIDTH, alignItems: "flex-end" }}>
        <Text style={{ color: INK.text, fontSize: 11, ...TABULAR }}>{(props.format ?? displayNumber)(props.value())}</Text>
      </View>
    </View>
  );
}

export type Typing = { onFocus: () => void; onChange: () => void; onSubmit: () => void };

export function NumberField(props: { id: string; label: string; name?: string; value: () => number; onChange: (value: number) => void; width?: number; min?: number; max?: number; integer?: boolean; disabled?: boolean; typing?: Typing }) {
  const draft = signal(displayNumber(props.value()));
  effect(() => {
    const current = props.value();
    untracked(() => {
      if (Number(untracked(draft)) !== current) draft.set(displayNumber(current));
    });
  });
  const reseed = (): void => draft.set(displayNumber(props.value()));
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 6, ...disabled(props.disabled ?? false) }}>
      <Text style={{ width: 52, color: INK.muted, fontSize: 11, numberOfLines: 1, ...TABULAR }}>{props.label}</Text>
      <Input
        testID={props.id}
        accessibilityLabel={props.name ?? props.label}
        disabled={props.disabled ?? false}
        value={draft()}
        style={{ ...INPUT_STYLE, width: props.width ?? NUMBER_WIDTH, height: 26, paddingHorizontal: 8, fontSize: 12, ...TABULAR }}
        onFocus={props.typing?.onFocus}
        onChange={(e) => {
          props.typing?.onChange();
          draft.set(e.value);
          const parsed = Number(e.value);
          if (e.value.trim() === "" || !Number.isFinite(parsed)) return;
          let next = props.integer ? Math.round(parsed) : parsed;
          if (props.min !== undefined) next = Math.max(props.min, next);
          if (props.max !== undefined) next = Math.min(props.max, next);
          props.onChange(next);
        }}
        // why: a dispatch from an Input's blur re-renders the thunk child under the pointer and nsh drops that press, so a blur ends no session.
        onBlur={reseed}
        onSubmit={() => {
          props.typing?.onSubmit();
          reseed();
        }}
      />
    </View>
  );
}

export function ChipRow(props: { children: JSX.Element }) {
  return <View style={{ flexDirection: "row", gap: 6, flexWrap: "wrap" }}>{props.children}</View>;
}

export function StudioTabs<T extends string>(props: { tabs: [T, string][]; active: () => T; onSelect: (tab: T) => void }) {
  return (
    <Tabs style={{ flexDirection: "row", borderBottomWidth: 1, borderBottomColor: INK.border }} indicatorStyle={{ height: 2, backgroundColor: INK.blue, marginBottom: -1 }}>
      {props.tabs.map(([id, title]) => (
        <Tab
          testID={`tab-${id}`}
          accessibilityLabel={`${title} tab`}
          selected={props.active() === id}
          onPress={() => props.onSelect(id)}
          style={{ flex: 1, paddingVertical: 10, alignItems: "center" }}
        >
          <Text style={{ color: props.active() === id ? INK.text : INK.muted, fontSize: STUDIO_FONT_SIZE, fontWeight: props.active() === id ? 700 : 600 }}>{title}</Text>
        </Tab>
      ))}
    </Tabs>
  );
}

export function Kbd(props: { children: string }) {
  return (
    <View style={{ paddingHorizontal: 6, height: 20, borderRadius: 4, borderWidth: 1, borderColor: INK.border, backgroundColor: INK.card, alignItems: "center", justifyContent: "center", minWidth: 20 }}>
      <Text style={{ color: INK.text, fontSize: 11, fontWeight: 600 }}>{props.children}</Text>
    </View>
  );
}

export function Row(props: { children: JSX.Element; gap?: number; style?: ViewStyle }) {
  return <View style={{ flexDirection: "row", alignItems: "center", gap: props.gap ?? 8, ...props.style }}>{props.children}</View>;
}

export function Spacer(props: { width?: number }) {
  return <View style={{ width: props.width ?? 8 }} />;
}

export function Dot(props: { color: string; size?: number }) {
  return <View style={{ width: props.size ?? 8, height: props.size ?? 8, borderRadius: (props.size ?? 8) / 2, backgroundColor: props.color }} />;
}
