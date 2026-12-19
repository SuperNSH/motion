import { Scroll, Text, View, effect, signal, untracked, type JSX, type Signal } from "nsh";
import { Input } from "nsh/base";

import { previewSequences } from "./host";
import { timecode } from "./playback";
import { copyStudioTsx, exportStudioMp4, mp4StatusText, outputSuggestions, saveBlocked, saveStudioSidecar, type LoadStatus, type Mp4Status, type StudioStore } from "./native-studio-store";
import {
  BLEND_MODES,
  DEFAULT_TRANSITION,
  DECORATIONS,
  exportStudioTsx,
  FITS,
  FONT_STYLES,
  isProjectImagePath,
  MAX_BLUR,
  MAX_PADDING,
  MAX_SHADOW_BLUR,
  MAX_STROKE_WIDTH,
  MAX_TEXT_WIDTH,
  MAX_TRANSITION,
  sample,
  TEXT_TRANSFORMS,
  STUDIO_FONT_FAMILIES,
  type KeyframeProp,
  type StudioAlign,
  type StudioAlignEdge,
  type StudioBlendMode,
  type StudioEasing,
  type StudioFill,
  type StudioFit,
  type StudioFontStyle,
  type StudioGradient,
  type StudioKind,
  type StudioLayer,
  type StudioLayerPatch,
  type StudioShape,
  type StudioTab,
  type StudioTextDecoration,
  type StudioTextTransform,
  type StudioTransition,
  type TransitionKind,
} from "./native-studio-state";
import { LayerEye, LayerLock } from "./native-studio-timeline";
import { ChipRow, Dot, Field, INK, INPUT_STYLE, LABEL, MUTED, NumberField, PANEL_STYLE, Row, Section, StudioButton, StudioSwitch, StudioTabs, TABULAR, displayNumber, percent, type DragHandlers, type Typing } from "./native-studio-ui";

type FrameSize = { width: number; height: number };

const SWATCHES = ["#ffffff", "#0b1220", "#4f8cff", "#34d399", "#f5b541", "#fb7185", "#a78bfa", "#2dd4bf", "#f97316", "#94a3b8"];
const SHAPES: readonly StudioShape[] = ["rect", "ellipse", "triangle", "star", "line", "arrow"];
const WEIGHTS = [300, 400, 500, 600, 700, 800];
const ALIGNS: readonly StudioAlign[] = ["left", "center", "right"];
const EASINGS: readonly StudioEasing[] = ["linear", "easeIn", "easeOut", "easeInOut", "spring"];
const TRANSITIONS: readonly TransitionKind[] = ["fade", "slideUp", "slideDown", "slideLeft", "slideRight", "scalePop", "blur", "wipe", "circleIris"];
const KEYFRAME_PROPS: readonly KeyframeProp[] = ["x", "y", "scale", "rotation", "opacity"];
const ALIGNMENTS: readonly (readonly [StudioAlignEdge, string, string])[] = [
  ["left", "Align left", "⇤"],
  ["centerH", "Align center horizontally", "⇔"],
  ["right", "Align right", "⇥"],
  ["top", "Align top", "⇡"],
  ["centerV", "Align center vertically", "⇕"],
  ["bottom", "Align bottom", "⇣"],
];
const REORDERS: readonly (readonly ["up" | "down" | "front" | "back", string, (name: string) => string])[] = [
  ["up", "↑", (name) => `Bring ${name} forward`],
  ["down", "↓", (name) => `Send ${name} backward`],
  ["front", "⤒", (name) => `Bring ${name} to front`],
  ["back", "⤓", (name) => `Send ${name} to back`],
];
const TABS: [StudioTab, string][] = [
  ["inspector", "Style"],
  ["animate", "Motion"],
  ["layers", "Layers"],
  ["project", "Project"],
];
const KIND_COLORS: Record<StudioKind, string> = { text: INK.amber, shape: INK.violet, badge: INK.emerald, image: INK.image };
const TEXT_PRESETS: [string, (size: FrameSize) => StudioLayerPatch][] = [
  ["Title", (size) => ({ text: { fontSize: Math.round(size.height / 11), fontWeight: 700 }, y: size.height * 0.44, height: size.height * 0.12 })],
  ["Subtitle", (size) => ({ text: { fontSize: Math.round(size.height / 16), fontWeight: 500 }, y: size.height * 0.57, height: size.height * 0.08 })],
  ["Caption", (size) => ({ text: { fontSize: Math.round(size.height / 22), fontWeight: 400 }, y: size.height * 0.88, height: size.height * 0.06 })],
  ["Watermark", (size) => ({ text: { fontSize: Math.round(size.height / 26), fontWeight: 600 }, x: size.width * 0.8, y: size.height * 0.06, width: size.width * 0.16, height: size.height * 0.07 })],
];
const BLEND_CAPTIONS: Record<StudioBlendMode, string> = {
  normal: "Normal", multiply: "Multiply", screen: "Screen", overlay: "Overlay", darken: "Darken", lighten: "Lighten", "color-dodge": "Color dodge", "color-burn": "Color burn",
  "hard-light": "Hard light", "soft-light": "Soft light", difference: "Difference", exclusion: "Exclusion", hue: "Hue", saturation: "Saturation", color: "Color", luminosity: "Luminosity",
  "plus-darker": "Plus darker", "plus-lighter": "Plus lighter",
};
const FIT_CAPTIONS: Record<StudioFit, string> = { fill: "Fill (stretch)", cover: "Cover (crop)", contain: "Contain (letterbox)", none: "None (natural size)", "scale-down": "Scale down" };
const STYLE_CAPTIONS: Record<StudioFontStyle, string> = { normal: "Normal", italic: "Italic" };
const TRANSFORM_CAPTIONS: Record<StudioTextTransform, string> = { none: "None", uppercase: "UPPERCASE", lowercase: "lowercase", capitalize: "Capitalize" };
const DECORATION_CAPTIONS: Record<StudioTextDecoration, string> = { none: "None", underline: "Underline", "line-through": "Line through" };
// why: the browser page's words for the same identifiers (exact.html's selects and TRANSITION_LABELS), so both studios name a transition or easing alike.
const TRANSITION_CAPTIONS: Record<TransitionKind, string> = { fade: "Fade", slideUp: "Slide Up", slideDown: "Slide Down", slideLeft: "Slide Left", slideRight: "Slide Right", scalePop: "Scale Pop", blur: "Blur", wipe: "Wipe", circleIris: "Circle Iris" };
const EASING_CAPTIONS: Record<StudioEasing, string> = { linear: "Linear", easeIn: "Ease in", easeOut: "Ease out", easeInOut: "Ease in out", spring: "Spring" };
const DEFAULT_SHADOW = { color: "#00000080", x: 0, y: 4, blur: 12 };
const percentWithUnit = (value: number): string => `${percent(value)}%`;
const FALLBACK_TRANSITION: StudioTransition = { kind: "fade", duration: DEFAULT_TRANSITION, easing: "easeOut" };
const DEFAULT_FILL = "#86aaff";
const LAST_FILL = new WeakMap<StudioStore, Map<string, string>>();
const TEXT_STYLE = { color: INK.text, fontSize: 12 } as const;
const CARD_STYLE = { gap: 6, padding: 8, borderRadius: 6, backgroundColor: INK.card } as const;
const ROW_STYLE = { flexDirection: "row", alignItems: "center", gap: 8, padding: 8, borderRadius: 6, backgroundColor: INK.card, cursor: "pointer" } as const;
const PREVIEW_LINES = 40;
const FAILURE_LINES = 8;
const TAB_CONTENT = { padding: 12, gap: 14 } as const;
const MP4_COLOR: Record<Mp4Status, string> = { idle: INK.muted, rendering: INK.muted, done: INK.emerald, error: INK.rose };

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function only<T>(items: T[]): T[] {
  return items.length === 1 ? items : [];
}

function gradientOf(fill: StudioFill | undefined): StudioGradient | null {
  return typeof fill === "object" && fill !== null ? fill : null;
}

// why: the colour section names a gradient by its first stop, as the browser Studio's colour input does.
function shownColor(fill: StudioFill | undefined): string | null {
  return gradientOf(fill)?.stops[0]?.color ?? (typeof fill === "string" ? fill : null);
}

function gradientLine(gradient: StudioGradient): string {
  return `${displayNumber(gradient.angle)}° · ${gradient.stops.map((stop) => `${stop.color} ${displayNumber(stop.at * 100)}%`).join(" · ")}`;
}

function tap(store: StudioStore, run: () => void): void {
  store.endGesture();
  run();
}

function dragGesture(store: StudioStore): DragHandlers {
  return {
    onDragStart: () => {
      store.endGesture();
      store.dispatch({ type: "BEGIN_GESTURE" });
    },
    onDragEnd: () => store.dispatch({ type: "END_GESTURE" }),
  };
}

function typingGesture(store: StudioStore): Typing {
  return {
    onFocus: () => {
      store.endGesture();
      store.dispatch({ type: "BEGIN_GESTURE" });
    },
    onChange: () => {
      if (!store.gesture()) store.dispatch({ type: "BEGIN_GESTURE" });
    },
    onSubmit: () => store.endGesture(),
  };
}

function TabScroll(props: { children: JSX.Element }) {
  return (
    <Scroll style={{ flex: 1 }} contentStyle={TAB_CONTENT}>
      {props.children}
    </Scroll>
  );
}

export function StudioSidebar(props: { store: StudioStore }) {
  const store = props.store;
  const copyStatus = signal("");
  return (
    <View style={{ ...PANEL_STYLE, width: 300, overflow: "hidden" }}>
      <StudioTabs tabs={TABS} active={store.activeTab} onSelect={(tab) => store.dispatch({ type: "SET_TAB", tab })} />
      <If when={store.activeTab() === "inspector"}>
        {() => (
          <TabScroll>
            <InspectorTab store={store} />
          </TabScroll>
        )}
      </If>
      <If when={store.activeTab() === "animate"}>
        {() => (
          <TabScroll>
            <AnimateTab store={store} />
          </TabScroll>
        )}
      </If>
      <If when={store.activeTab() === "layers"}>
        {() => (
          <TabScroll>
            <LayersTab store={store} />
          </TabScroll>
        )}
      </If>
      <If when={store.activeTab() === "project"}>
        {() => (
          <TabScroll>
            <ProjectTab store={store} copyStatus={copyStatus} />
          </TabScroll>
        )}
      </If>
    </View>
  );
}

function AlignBar(props: { store: StudioStore }) {
  return (
    <Row gap={4}>
      {ALIGNMENTS.map(([edge, label, glyph]) => (
        <StudioButton label={label} square onPress={() => tap(props.store, () => props.store.dispatch({ type: "ALIGN_SELECTED", edge }))}>
          {glyph}
        </StudioButton>
      ))}
    </Row>
  );
}

function InspectorTab(props: { store: StudioStore }) {
  const store = props.store;
  const count = () => store.selected().length;
  const single = () => only(store.selected());
  return (
    <>
      <If when={count() === 0}>{() => <Text style={MUTED}>Select a layer to edit it</Text>}</If>
      <If when={count() > 1}>{() => <MultiSelection store={store} />}</If>
      <Each of={single()} key={(layer) => layer.id}>
        {(layer) => <SingleLayer store={store} layer={layer} />}
      </Each>
    </>
  );
}

function MultiSelection(props: { store: StudioStore }) {
  const store = props.store;
  return (
    <>
      <Text style={{ color: INK.text, fontSize: 14, fontWeight: 700 }}>{`${store.selected().length} layers selected`}</Text>
      <AlignBar store={store} />
      <ChipRow>
        <StudioButton label="Duplicate layer" onPress={() => tap(store, () => store.dispatch({ type: "DUPLICATE_SELECTED" }))}>
          Duplicate
        </StudioButton>
        <StudioButton label="Delete layer" tone="danger" onPress={() => tap(store, () => store.dispatch({ type: "DELETE_SELECTED" }))}>
          Delete
        </StudioButton>
      </ChipRow>
    </>
  );
}

function SingleLayer(props: { store: StudioStore; layer: () => StudioLayer }) {
  const store = props.store;
  const l = props.layer;
  const comp = () => store.comp();
  const size = () => ({ width: comp()?.width ?? 0, height: comp()?.height ?? 0 });
  const total = () => comp()?.duration ?? 1;
  const patch = (changes: StudioLayerPatch) => store.dispatch({ type: "UPDATE_LAYER", id: l().id, patch: changes });
  const drag = dragGesture(store);
  const nameTyping = typingGesture(store);
  const textTyping = typingGesture(store);
  const srcTyping = typingGesture(store);
  const local = () => clamp(store.state().frame - l().from, 0, l().duration - 1);
  const at = (prop: KeyframeProp): number => sample(l().keyframes[prop], local(), l()[prop]);
  const lastFill = (): Map<string, string> => {
    let fills = LAST_FILL.get(store);
    if (fills === undefined) {
      fills = new Map();
      LAST_FILL.set(store, fills);
    }
    return fills;
  };
  const toggleFill = () => {
    const fill = l().box?.fill ?? null;
    if (fill !== null) {
      if (typeof fill === "string") lastFill().set(l().id, fill);
      patch({ box: { fill: null } });
    } else {
      patch({ box: { fill: lastFill().get(l().id) ?? DEFAULT_FILL } });
    }
  };
  const toggleShadow = (on: boolean) => patch({ shadow: on ? { ...DEFAULT_SHADOW } : null });
  const setLocked = (locked: boolean) => {
    if (locked !== l().locked) store.dispatch({ type: "TOGGLE_LOCK", id: l().id });
  };
  const locked = () => l().locked;
  const styled = () => l().text !== null;
  const boxed = () => l().box !== null;
  const rounded = () => l().kind === "badge" || l().shape === "rect";
  const stroked = () => l().kind === "shape" && (l().shape === "line" || l().shape === "arrow");
  const color = () => (stroked() ? (l().box?.stroke ?? shownColor(l().box?.fill) ?? "#000000") : l().kind === "shape" ? (shownColor(l().box?.fill) ?? "#000000") : (l().text?.color ?? "#ffffff"));
  const applyColor = (swatch: string) => patch(stroked() ? { box: { stroke: swatch } } : l().kind === "shape" ? { box: { fill: swatch } } : { text: { color: swatch } });
  const nameDraft = signal(l().name);
  const textDraft = signal(l().text?.text ?? "");
  const srcDraft = signal(l().src ?? "");
  const restoreDrafts = (): void => {
    nameDraft.set(l().name);
    textDraft.set(l().text?.text ?? "");
    srcDraft.set(l().src ?? "");
  };
  const submit = (): void => {
    store.endGesture();
    restoreDrafts();
  };
  // why: nsh re-runs an effect for every signal it reads, so the drafts are read untracked or a cleared field would refill at once.
  effect(() => {
    const name = l().name;
    untracked(() => {
      if (nameDraft() !== name) nameDraft.set(name);
    });
  });
  effect(() => {
    const text = l().text?.text;
    untracked(() => {
      if (text !== undefined && textDraft() !== text) textDraft.set(text);
    });
  });
  effect(() => {
    const src = l().src;
    untracked(() => {
      if (src !== null && srcDraft() !== src) srcDraft.set(src);
    });
  });
  return (
    <>
      <Row style={{ gap: 8 }}>
        <Dot color={KIND_COLORS[l().kind]} />
        <Input
          testID="inspector-name"
          accessibilityLabel="Layer name"
          disabled={locked()}
          value={nameDraft()}
          maxLength={80}
          style={{ ...INPUT_STYLE, flex: 1, height: 28, minWidth: 0 }}
          onFocus={nameTyping.onFocus}
          onChange={(e) => {
            nameTyping.onChange();
            nameDraft.set(e.value);
            if (e.value !== "") patch({ name: e.value });
          }}
          // why: a dispatch from an Input's blur re-renders the thunk child under the pointer and nsh drops that press, so a blur ends no session.
          onBlur={restoreDrafts}
          onSubmit={submit}
        />
        <StudioSwitch label="Layer visible" checked={() => l().visible} onChange={() => tap(store, () => store.dispatch({ type: "TOGGLE_VISIBLE", id: l().id }))} />
      </Row>
      <ChipRow>
        <StudioButton label="Duplicate layer" disabled={locked} onPress={() => tap(store, () => store.dispatch({ type: "DUPLICATE_SELECTED" }))}>
          Duplicate
        </StudioButton>
        <StudioButton label="Delete layer" tone="danger" disabled={locked} onPress={() => tap(store, () => store.dispatch({ type: "DELETE_SELECTED" }))}>
          Delete
        </StudioButton>
      </ChipRow>
      <SwitchRow label="Lock" switchLabel={l().locked ? "Unlock layer" : "Lock layer"} checked={() => l().locked} onChange={(locked) => tap(store, () => setLocked(locked))} />
      <Section title="Timing">
        <Field {...drag} id="start" label="Start" min={0} max={total() - 1} step={1} value={() => l().from} onChange={(from) => patch({ from: Math.round(from) })}  disabled={locked()} />
        <Field {...drag} id="duration" label="Duration" min={1} max={total() - l().from} step={1} value={() => l().duration} onChange={(duration) => patch({ duration: Math.round(duration) })}  disabled={locked()} />
      </Section>
      <If when={styled()}>
        {() => (
          <Section title="Text">
            <Input
              testID="inspector-text"
              accessibilityLabel="Layer text"
              disabled={locked()}
              value={textDraft()}
              placeholder="Text"
              maxLength={4000}
              style={INPUT_STYLE}
              onFocus={textTyping.onFocus}
              onChange={(e) => {
                textTyping.onChange();
                textDraft.set(e.value);
                if (e.value !== "") patch({ text: { text: e.value } });
              }}
              onBlur={restoreDrafts}
              onSubmit={submit}
            />
            <ChipRow>
              {TEXT_PRESETS.map(([title, preset]) => (
                <StudioButton disabled={() => locked()} label={`${title} preset`} onPress={() => tap(store, () => patch(preset(size())))}>
                  {title}
                </StudioButton>
              ))}
            </ChipRow>
            <ChipRow>
              {STUDIO_FONT_FAMILIES.map((family) => (
                <StudioButton disabled={() => locked()} label={`Font ${family}`} selected={() => l().text?.fontFamily === family} onPress={() => tap(store, () => patch({ text: { fontFamily: family } }))}>
                  {family}
                </StudioButton>
              ))}
            </ChipRow>
            <Field {...drag} id="font-size" label="Size" min={6} max={Math.round(size().height / 3)} step={1} value={() => l().text?.fontSize ?? 12} onChange={(fontSize) => patch({ text: { fontSize: Math.round(fontSize) } })}  disabled={locked()} />
            <ChipRow>
              {WEIGHTS.map((weight) => (
                <StudioButton disabled={() => locked()} label={`Weight ${weight}`} selected={() => l().text?.fontWeight === weight} onPress={() => tap(store, () => patch({ text: { fontWeight: weight } }))}>
                  {String(weight)}
                </StudioButton>
              ))}
            </ChipRow>
            <Field {...drag} id="letter-spacing" label="Letter spacing" min={-5} max={10} step={0.5} value={() => l().text?.letterSpacing ?? 0} onChange={(letterSpacing) => patch({ text: { letterSpacing } })}  disabled={locked()} />
            <Field {...drag} id="line-height" label="Line height" min={0.5} max={3} step={0.05} value={() => l().text?.lineHeight ?? 1} onChange={(lineHeight) => patch({ text: { lineHeight } })}  disabled={locked()} />
            <ChipRow>
              {ALIGNS.map((align) => (
                <StudioButton disabled={() => locked()} label={`Align text ${align}`} selected={() => l().text?.align === align} onPress={() => tap(store, () => patch({ text: { align } }))}>
                  {`${align[0].toUpperCase()}${align.slice(1)}`}
                </StudioButton>
              ))}
            </ChipRow>
            <ChoiceRow name="Style" options={FONT_STYLES} captions={STYLE_CAPTIONS} current={() => l().text?.fontStyle} disabled={locked} choose={(fontStyle) => tap(store, () => patch({ text: { fontStyle } }))} />
            <ChoiceRow name="Transform" options={TEXT_TRANSFORMS} captions={TRANSFORM_CAPTIONS} current={() => l().text?.textTransform} disabled={locked} choose={(textTransform) => tap(store, () => patch({ text: { textTransform } }))} />
            <ChoiceRow name="Decoration" options={DECORATIONS} captions={DECORATION_CAPTIONS} current={() => l().text?.textDecoration} disabled={locked} choose={(textDecoration) => tap(store, () => patch({ text: { textDecoration } }))} />
            <Row style={{ justifyContent: "space-between" }}>
              <NumberField
                id="inspector-max-width"
                label="Max width"
                name="Max width"
                value={() => l().text?.maxWidth ?? l().width}
                min={1}
                max={MAX_TEXT_WIDTH}
                integer
                disabled={locked()}
                typing={textTyping}
                onChange={(maxWidth) => patch({ text: { maxWidth } })}
              />
              <StudioButton label="No width limit" selected={() => l().text?.maxWidth === null} disabled={locked} onPress={() => tap(store, () => patch({ text: { maxWidth: null } }))}>
                No limit
              </StudioButton>
            </Row>
          </Section>
        )}
      </If>
      <If when={boxed() && l().kind !== "image"}>
        {() => (
          <Section title="Shape">
            <If when={l().kind === "shape"}>
              {() => (
                <ChipRow>
                  {SHAPES.map((shape) => (
                    <StudioButton disabled={() => locked()} label={`${shape} shape`} selected={() => l().shape === shape} onPress={() => tap(store, () => patch({ shape }))}>
                      {shape}
                    </StudioButton>
                  ))}
                </ChipRow>
              )}
            </If>
            <If when={!stroked()}>
              {() => <SwitchRow label="Filled" switchLabel="Shape filled" checked={() => (l().box?.fill ?? null) !== null} onChange={() => tap(store, toggleFill)} disabled={locked()} />}
            </If>
            <If when={gradientOf(l().box?.fill)}>
              {(gradient) => (
                <>
                  <Row style={{ justifyContent: "space-between" }}>
                    <Text style={{ color: INK.text, fontSize: 12 }}>Gradient</Text>
                    <StudioButton label="Use a colour instead" disabled={locked} onPress={() => tap(store, () => patch({ box: { fill: gradient().stops[0]?.color ?? DEFAULT_FILL } }))}>
                      Use a colour instead
                    </StudioButton>
                  </Row>
                  <Text testID="inspector-gradient" style={{ color: INK.muted, fontSize: 11, ...TABULAR, numberOfLines: 2 }}>{gradientLine(gradient())}</Text>
                </>
              )}
            </If>
            <Field {...drag} id="stroke" label="Stroke width" min={0} max={MAX_STROKE_WIDTH} step={1} value={() => l().box?.strokeWidth ?? 0} onChange={(strokeWidth) => patch({ box: { strokeWidth: Math.round(strokeWidth) } })}  disabled={locked()} />
            <If when={rounded()}>
              {() => <Field {...drag} id="radius" label="Radius" min={0} max={Math.round(Math.min(l().width, l().height) / 2)} step={1} value={() => l().box?.radius ?? 0} onChange={(radius) => patch({ box: { radius: Math.round(radius) } })}  disabled={locked()} />}
            </If>
          </Section>
        )}
      </If>
      <If when={l().kind === "badge"}>
        {() => (
          <Section title="Badge">
            <Field {...drag} id="padding" label="Padding" min={0} max={MAX_PADDING} step={1} value={() => l().padding ?? 0} onChange={(padding) => patch({ padding: Math.round(padding) })}  disabled={locked()} />
          </Section>
        )}
      </If>
      <If when={l().kind === "image"}>
        {() => (
          <Section title="Image">
            <Input
              testID="inspector-src"
              accessibilityLabel="Image file"
              disabled={locked()}
              value={srcDraft()}
              placeholder="assets/logo.png"
              maxLength={512}
              style={INPUT_STYLE}
              onFocus={srcTyping.onFocus}
              onChange={(e) => {
                srcTyping.onChange();
                srcDraft.set(e.value);
                if (isProjectImagePath(e.value)) patch({ src: e.value });
              }}
              onBlur={restoreDrafts}
              onSubmit={submit}
            />
            <ChoiceRow name="Fit" options={FITS} captions={FIT_CAPTIONS} current={() => l().fit} disabled={locked} choose={(fit) => tap(store, () => patch({ fit }))} />
            <Field {...drag} id="radius" label="Radius" min={0} max={Math.round(Math.min(l().width, l().height) / 2)} step={1} value={() => l().box?.radius ?? 0} onChange={(radius) => patch({ box: { radius: Math.round(radius) } })} disabled={locked()} />
            <Row style={{ justifyContent: "space-between" }}>
              <Text style={{ color: INK.text, fontSize: 12 }}>Stroke</Text>
              <StudioButton label="Stroke none" selected={() => l().box?.stroke === null} disabled={locked} onPress={() => tap(store, () => patch({ box: { stroke: null } }))}>
                None
              </StudioButton>
            </Row>
            <ChipRow>
              {SWATCHES.map((swatch) => (
                <Swatch label={`Stroke ${swatch}`} color={swatch} selected={() => l().box?.stroke === swatch} disabled={locked} onPress={() => tap(store, () => patch({ box: { stroke: swatch } }))} />
              ))}
            </ChipRow>
            <Text style={{ color: INK.muted, fontSize: 11, ...TABULAR }}>{(l().box?.stroke ?? "none").toUpperCase()}</Text>
            <Field {...drag} id="stroke" label="Stroke width" min={0} max={MAX_STROKE_WIDTH} step={1} value={() => l().box?.strokeWidth ?? 0} onChange={(strokeWidth) => patch({ box: { strokeWidth: Math.round(strokeWidth) } })} disabled={locked()} />
          </Section>
        )}
      </If>
      <If when={l().kind !== "image"}>
        {() => (
          <Section title="Color">
            <ChipRow>
              {SWATCHES.map((swatch) => (
                <Swatch label={`Color ${swatch}`} color={swatch} selected={() => color() === swatch} disabled={locked} onPress={() => tap(store, () => applyColor(swatch))} />
              ))}
            </ChipRow>
            <Text style={{ color: INK.muted, fontSize: 11, ...TABULAR }}>{color().toUpperCase()}</Text>
          </Section>
        )}
      </If>
      <Section title="Shadow">
        <SwitchRow label="Enabled" switchLabel="Layer shadow" checked={() => l().shadow !== null} onChange={(on) => tap(store, () => toggleShadow(on))} disabled={locked()} />
        <If when={l().shadow !== null}>
          {() => (
            <>
              <Field {...drag} id="shadow-x" label="Shadow X" min={-50} max={50} step={1} value={() => l().shadow?.x ?? 0} onChange={(x) => patch({ shadow: { ...(l().shadow ?? DEFAULT_SHADOW), x: Math.round(x) } })}  disabled={locked()} />
              <Field {...drag} id="shadow-y" label="Shadow Y" min={-50} max={50} step={1} value={() => l().shadow?.y ?? 0} onChange={(y) => patch({ shadow: { ...(l().shadow ?? DEFAULT_SHADOW), y: Math.round(y) } })}  disabled={locked()} />
              <Field {...drag} id="shadow-blur" label="Shadow Blur" min={0} max={MAX_SHADOW_BLUR} step={1} value={() => l().shadow?.blur ?? 0} onChange={(blur) => patch({ shadow: { ...(l().shadow ?? DEFAULT_SHADOW), blur: Math.round(blur) } })}  disabled={locked()} />
            </>
          )}
        </If>
      </Section>
      <Section title="Transform">
        <Field {...drag} id="x" label="X" min={-Math.round(size().width)} max={Math.round(size().width) * 2} step={1} value={() => Math.round(at("x"))} onChange={(x) => patch({ x: Math.round(x) })} disabled={locked()} />
        <Field {...drag} id="y" label="Y" min={-Math.round(size().height)} max={Math.round(size().height) * 2} step={1} value={() => Math.round(at("y"))} onChange={(y) => patch({ y: Math.round(y) })} disabled={locked()} />
        <Field {...drag} id="w" label="W" min={8} max={Math.round(size().width)} step={1} value={() => Math.round(l().width)} onChange={(width) => patch({ width: Math.round(width) })}  disabled={locked()} />
        <Field {...drag} id="h" label="H" min={8} max={Math.round(size().height)} step={1} value={() => Math.round(l().height)} onChange={(height) => patch({ height: Math.round(height) })}  disabled={locked()} />
        <Field {...drag} id="rotation" label="Rotation" min={-360} max={360} step={1} value={() => Math.round(at("rotation"))} onChange={(rotation) => patch({ rotation: Math.round(rotation) })} disabled={locked()} />
        <Field {...drag} id="scale" label="Scale" min={0.1} max={3} step={0.01} value={() => at("scale")} format={percentWithUnit} onChange={(scale) => patch({ scale })}  disabled={locked()} />
        <Field {...drag} id="opacity" label="Opacity" min={0} max={1} step={0.01} value={() => at("opacity")} format={percentWithUnit} onChange={(opacity) => patch({ opacity })}  disabled={locked()} />
      </Section>
      <Section title="Appearance">
        <ChoiceRow name="Blend" options={BLEND_MODES} captions={BLEND_CAPTIONS} current={() => l().blend} disabled={locked} choose={(blend) => tap(store, () => patch({ blend }))} />
        <Field {...drag} id="blur" label="Blur" min={0} max={MAX_BLUR} step={1} value={() => l().blur} onChange={(blur) => patch({ blur: Math.round(blur) })}  disabled={locked()} />
        <If when={rounded()}>
          {() => <Field {...drag} id="backdrop-blur" label="Backdrop blur" min={0} max={MAX_BLUR} step={1} value={() => l().backdropBlur} onChange={(backdropBlur) => patch({ backdropBlur: Math.round(backdropBlur) })}  disabled={locked()} />}
        </If>
      </Section>
    </>
  );
}

function AnimateTab(props: { store: StudioStore }) {
  const store = props.store;
  return (
    <>
      <If when={store.selected().length === 0}>{() => <Text style={MUTED}>Select a layer to animate it</Text>}</If>
      <Each of={only(store.selected())} key={(layer) => layer.id}>
        {(layer) => <AnimateLayer store={store} layer={layer} />}
      </Each>
    </>
  );
}

function AnimateLayer(props: { store: StudioStore; layer: () => StudioLayer }) {
  const store = props.store;
  const l = props.layer;
  const local = () => store.state().frame - l().from;
  return (
    <>
      <Text style={{ color: INK.muted, fontSize: 11, ...TABULAR }}>{`Frame ${store.state().frame} · local ${local()}`}</Text>
      <Section title="Keyframes">
        {KEYFRAME_PROPS.map((prop) => (
          <KeyframeCard store={store} layer={l} prop={prop} />
        ))}
      </Section>
      <Section title="Transitions">
        <TransitionCard store={store} layer={l} edge="in" />
        <TransitionCard store={store} layer={l} edge="out" />
      </Section>
      <Text style={{ color: INK.faint, fontSize: 11 }}>Keyframes live on the layer's own clock: frame 0 is its start.</Text>
    </>
  );
}

function KeyframeCard(props: { store: StudioStore; layer: () => StudioLayer; prop: KeyframeProp }) {
  const store = props.store;
  const l = props.layer;
  const prop = props.prop;
  const locked = () => l().locked;
  const list = () => l().keyframes[prop] ?? [];
  const at = () => clamp(Math.round(store.state().frame - l().from), 0, l().duration - 1);
  const sampled = () => sample(list(), at(), l()[prop]);
  const valueTyping = typingGesture(store);
  const toggle = () => {
    const frame = at();
    if (list().some((keyframe) => keyframe.frame === frame)) store.dispatch({ type: "DELETE_KEYFRAME", id: l().id, prop, frame });
    else store.dispatch({ type: "SET_KEYFRAME", id: l().id, prop, frame, value: sampled() });
  };
  return (
    <View style={CARD_STYLE}>
      <Row style={{ justifyContent: "space-between" }}>
        <Text style={{ color: INK.text, fontSize: 12, fontWeight: 600, ...TABULAR }}>{`${prop} ${displayNumber(sampled())}`}</Text>
        <StudioButton label={`Toggle keyframe on ${prop}`} selected={() => list().some((keyframe) => keyframe.frame === at())} disabled={locked} onPress={() => tap(store, toggle)}>
          {`Keyframe ${prop}`}
        </StudioButton>
      </Row>
      <Text style={{ color: INK.faint, fontSize: 11 }}>{`${list().length} keys`}</Text>
      <If when={list().length > 0}>
        {() => (
          <>
            <Text style={{ color: INK.faint, fontSize: 11 }}>Edits write a keyframe at the playhead.</Text>
            <StudioButton
              label={`Remove keyframes on ${prop}`}
              tone="danger"
              disabled={locked}
              onPress={() =>
                tap(store, () => {
                  store.dispatch({ type: "BEGIN_GESTURE" });
                  list().forEach((keyframe) => store.dispatch({ type: "DELETE_KEYFRAME", id: l().id, prop, frame: keyframe.frame }));
                  store.dispatch({ type: "END_GESTURE" });
                })
              }
            >
              {`Remove keyframes on ${prop}`}
            </StudioButton>
          </>
        )}
      </If>
      <Each of={list()} key={(keyframe) => keyframe.frame}>
        {(keyframe) => (
          <View style={{ gap: 4 }}>
            <Row style={{ justifyContent: "space-between" }}>
              <NumberField
                id={`keyframe-value-${prop}-${keyframe().frame}`}
                label={`f${keyframe().frame} →`}
                name={`Value of ${prop} at frame ${keyframe().frame}`}
                value={() => keyframe().value}
                min={prop === "opacity" ? 0 : prop === "scale" ? 0.01 : undefined}
                max={prop === "opacity" ? 1 : undefined}
                disabled={locked()}
                typing={valueTyping}
                onChange={(value) => store.dispatch({ type: "SET_KEYFRAME", id: l().id, prop, frame: keyframe().frame, value, easing: keyframe().easing })}
              />
              <StudioButton label={`Delete keyframe ${prop} at ${keyframe().frame}`} tone="danger" disabled={locked} onPress={() => tap(store, () => store.dispatch({ type: "DELETE_KEYFRAME", id: l().id, prop, frame: keyframe().frame }))}>
                Delete
              </StudioButton>
            </Row>
            <ChipRow>
              {EASINGS.map((easing) => (
                <StudioButton label={`Easing of ${prop} at ${keyframe().frame} ${easing}`} selected={() => keyframe().easing === easing} disabled={locked} onPress={() => tap(store, () => store.dispatch({ type: "SET_KEYFRAME_EASING", id: l().id, prop, frame: keyframe().frame, easing }))}>
                  {EASING_CAPTIONS[easing]}
                </StudioButton>
              ))}
            </ChipRow>
          </View>
        )}
      </Each>
    </View>
  );
}

function TransitionCard(props: { store: StudioStore; layer: () => StudioLayer; edge: "in" | "out" }) {
  const store = props.store;
  const l = props.layer;
  const edge = props.edge;
  const title = edge === "in" ? "In" : "Out";
  const current = () => (edge === "in" ? l().transitionIn : l().transitionOut);
  const locked = () => l().locked;
  const set = (transition: StudioTransition | null) => store.dispatch({ type: "SET_TRANSITION", id: l().id, edge, transition });
  const change = (changes: Partial<StudioTransition>) => set({ ...FALLBACK_TRANSITION, ...current(), ...changes });
  return (
    <View style={CARD_STYLE}>
      <Text style={LABEL}>{title}</Text>
      <ChipRow>
        <StudioButton label={`No transition ${edge}`} selected={() => current() === null} disabled={locked} onPress={() => tap(store, () => set(null))}>
          None
        </StudioButton>
        {TRANSITIONS.map((kind) => (
          <StudioButton label={`Transition ${edge} ${kind}`} selected={() => current()?.kind === kind} disabled={locked} onPress={() => tap(store, () => change({ kind }))}>
            {TRANSITION_CAPTIONS[kind]}
          </StudioButton>
        ))}
      </ChipRow>
      <If when={current() !== null}>
        {() => (
          <>
            <Field {...dragGesture(store)} id={`${edge}-duration`} label={`${title} duration`} min={1} max={MAX_TRANSITION} step={1} value={() => current()?.duration ?? DEFAULT_TRANSITION} onChange={(duration) => change({ duration: Math.round(duration) })} disabled={locked()} />
            <ChipRow>
              {EASINGS.map((easing) => (
                <StudioButton label={`${title} easing ${easing}`} selected={() => current()?.easing === easing} disabled={locked} onPress={() => tap(store, () => change({ easing }))}>
                  {EASING_CAPTIONS[easing]}
                </StudioButton>
              ))}
            </ChipRow>
          </>
        )}
      </If>
    </View>
  );
}

function LayersTab(props: { store: StudioStore }) {
  const store = props.store;
  const layers = () => store.layers();
  const topmost = () => layers().slice().reverse();
  return (
    <>
      <ChipRow>
        <StudioButton label="Layers: add text" onPress={() => tap(store, () => store.dispatch({ type: "ADD_LAYER", kind: "text" }))}>
          + Text
        </StudioButton>
        <StudioButton label="Layers: add shape" onPress={() => tap(store, () => store.dispatch({ type: "ADD_LAYER", kind: "shape" }))}>
          + Shape
        </StudioButton>
        <StudioButton label="Layers: add badge" onPress={() => tap(store, () => store.dispatch({ type: "ADD_LAYER", kind: "badge" }))}>
          + Badge
        </StudioButton>
      </ChipRow>
      <Section title={`Overlay layers · ${layers().length}`}>
        <If when={store.selection().length > 0}>{() => <AlignBar store={store} />}</If>
        <If when={layers().length === 0}>{() => <Text style={MUTED}>No overlay layers yet</Text>}</If>
        <Each of={topmost()} key={(layer) => layer.id}>
          {(layer) => <LayerRow store={store} layer={layer} />}
        </Each>
      </Section>
      <Section title="Sequences">
        <If when={previewSequences().length === 0}>{() => <Text style={MUTED}>No named sequences in this composition</Text>}</If>
        <Each of={previewSequences()} key={(seq, index) => `${seq.name ?? "sequence"}-${index}`}>
          {(seq, index) => (
            <View
              accessibilityLabel={`Seek to sequence ${seq().name ?? index() + 1}`}
              role="button"
              onPress={() => store.dispatch({ type: "SEEK", frame: seq().from })}
              style={ROW_STYLE}
            >
              <Dot color={INK.teal} />
              <Text style={{ flex: 1, color: INK.text, fontSize: 12, numberOfLines: 1 }}>{seq().name ?? `Sequence ${index() + 1}`}</Text>
              <Text style={{ color: INK.muted, fontSize: 10, ...TABULAR }}>{`${seq().from} → ${seq().end ?? "end"}`}</Text>
            </View>
          )}
        </Each>
      </Section>
    </>
  );
}

function LayerRow(props: { store: StudioStore; layer: () => StudioLayer }) {
  const store = props.store;
  const l = props.layer;
  const selected = () => store.selection().includes(l().id);
  const reorder = (dir: "up" | "down" | "front" | "back") => store.dispatch({ type: "REORDER_LAYER", id: l().id, dir });
  return (
    <View style={{ gap: 4 }}>
      <Row style={{ gap: 0 }}>
        <View
          accessibilityLabel={`Select layer ${l().name}`}
          role="button"
          onPress={(e) => store.dispatch({ type: "SELECT_LAYER", id: l().id, extend: e.modifiers.shift })}
          style={{ flex: 1, flexDirection: "row", alignItems: "center", gap: 8, padding: 6, borderRadius: 6, backgroundColor: selected() ? INK.blueSoft : INK.card, opacity: l().visible ? 1 : 0.55, cursor: "pointer" }}
        >
          <Dot color={KIND_COLORS[l().kind]} />
          <View style={{ flex: 1 }}>
            <Text style={{ color: INK.text, fontSize: 12, fontWeight: 600, numberOfLines: 1 }}>{l().name}</Text>
            <Text style={{ color: INK.muted, fontSize: 10, ...TABULAR }}>{`${l().from} · ${l().duration} frames`}</Text>
          </View>
        </View>
        <LayerEye store={store} layer={l} testPrefix="layer-eye" />
        <LayerLock store={store} layer={l} testPrefix="layer-lock" />
      </Row>
      <If when={selected()}>
        {() => (
          <Row gap={4}>
            {REORDERS.map(([dir, glyph, label]) => (
              <StudioButton label={label(l().name)} square disabled={() => l().locked} onPress={() => tap(store, () => reorder(dir))}>
                {glyph}
              </StudioButton>
            ))}
          </Row>
        )}
      </If>
    </View>
  );
}

export function exportDisabled(store: Pick<StudioStore, "mp4Status"> & Partial<Pick<StudioStore, "loadStatus" | "saveStatus">>, suggestions: readonly string[]): boolean {
  const load: LoadStatus = store.loadStatus?.() ?? "loaded";
  return suggestions.length === 0 || store.mp4Status() === "rendering" || saveBlocked(load, store.saveStatus?.() ?? "idle");
}

function ProjectTab(props: { store: StudioStore; copyStatus: Signal<string> }) {
  const store = props.store;
  const player = store.player;
  const entry = () => player.current();
  const duration = () => store.comp()?.duration ?? 0;
  const tsx = () => exportStudioTsx(store.state());
  const preview = () => tsx().split("\n").slice(0, PREVIEW_LINES).join("\n");
  const mp4Line = () => mp4StatusText(store.mp4Status(), store.mp4Message());
  const exportError = signal("");
  const saveError = () => (store.saveStatus() === "error" ? (store.saveError() ?? "") : "");
  const status = () => {
    if (store.loadStatus() === "error") return { text: "Not loaded", color: INK.rose };
    if (store.loadStatus() === "idle") return { text: "Loading…", color: INK.muted };
    if (store.dirty()) return { text: "Unsaved changes", color: INK.amber };
    if (store.saveStatus() === "saved" || store.loadStatus() === "loaded") return { text: "Saved", color: INK.emerald };
    return { text: "No sidecar yet", color: INK.faint };
  };
  const copy = () => {
    const text = tsx();
    void copyStudioTsx(store).then((result) => props.copyStatus.set(result === "failed" ? "Clipboard refused" : `Copied ${text.length} chars`));
  };
  const exportMp4 = () => {
    const target = outputSuggestions(store)[0];
    if (target === undefined) return;
    exportError.set("");
    void saveStudioSidecar(store).then(() => {
      if (store.saveStatus() === "error") {
        exportError.set(`Export needs the sidecar: ${store.saveError() ?? "unknown error"}`);
        return;
      }
      return exportStudioMp4(store, target).catch(() => {});
    });
  };
  return (
    <>
      <Section title="Composition">
        <ChipRow>
          <Each of={player.entries()} key={(item) => item.id}>
            {(item) => (
              <StudioButton label={`Show composition ${item().id}`} selected={() => store.state().activeCompId === item().id} onPress={() => store.dispatch({ type: "SWITCH_COMP", id: item().id })}>
                {item().id}
              </StudioButton>
            )}
          </Each>
        </ChipRow>
      </Section>
      <Section title="Frame">
        <Text style={TEXT_STYLE}>{`${entry()?.width ?? 0} × ${entry()?.height ?? 0}`}</Text>
        <Text style={TEXT_STYLE}>{`${player.fps()} fps`}</Text>
        <Text style={{ ...TEXT_STYLE, ...TABULAR }}>{`${duration()} frames · ${timecode(duration(), player.fps())}`}</Text>
        <Row>
          <View style={{ width: 14, height: 14, borderRadius: 3, backgroundColor: entry()?.background ?? "#000000", borderWidth: 1, borderColor: INK.border }} />
          <Text style={{ color: INK.muted, fontSize: 11 }}>{entry()?.background ?? "default"}</Text>
        </Row>
      </Section>
      <Section title="Sidecar">
        <Text style={{ color: INK.muted, fontSize: 11, numberOfLines: 2 }}>{store.sidecarPath() ?? "No entry: this window was not opened by supermotion preview"}</Text>
        <Text testID="project-status" style={{ color: status().color, fontSize: 11 }}>{status().text}</Text>
        <If when={store.loadStatus() === "error"}>
          {() => <Text style={{ color: INK.rose, fontSize: 11, numberOfLines: 3 }}>{`Not loaded: ${store.loadError() ?? "unknown error"}. The file was left unchanged; Save and Export are off until it loads.`}</Text>}
        </If>
        <If when={saveError() !== ""}>
          {() => <Text style={{ color: INK.rose, fontSize: 11, numberOfLines: 3 }}>{saveError()}</Text>}
        </If>
        <ChipRow>
          <StudioButton testID="project-save" label="Save the sidecar" disabled={() => saveBlocked(store.loadStatus(), store.saveStatus())} onPress={() => void saveStudioSidecar(store)}>
            Save
          </StudioButton>
          <StudioButton testID="project-copy" label="Copy the overlay as TSX" onPress={copy}>
            Copy TSX
          </StudioButton>
          <StudioButton testID="project-export" label="Export an MP4 with the overlay" disabled={() => exportDisabled(store, outputSuggestions(store))} onPress={exportMp4}>
            Export MP4
          </StudioButton>
        </ChipRow>
        <Text style={{ color: INK.muted, fontSize: 11, numberOfLines: 1 }}>{props.copyStatus()}</Text>
        <If when={mp4Line() !== null}>
          {() => (
            <Text testID="project-mp4" style={{ color: MP4_COLOR[store.mp4Status()], fontSize: 11, numberOfLines: FAILURE_LINES }}>
              {mp4Line()}
            </Text>
          )}
        </If>
        <If when={exportError() !== ""}>
          {() => (
            <Text testID="project-export-error" style={{ color: INK.rose, fontSize: 11, numberOfLines: FAILURE_LINES }}>
              {exportError()}
            </Text>
          )}
        </If>
      </Section>
      <Section title="TSX preview">
        <Scroll style={{ maxHeight: 160, borderRadius: 6, backgroundColor: INK.card }} contentStyle={{ padding: 8 }}>
          <Text testID="tsx-preview" style={{ color: INK.muted, fontFamily: "JetBrains Mono", fontSize: 10 }}>
            {preview()}
          </Text>
        </Scroll>
      </Section>
      <Section title="Preview">
        <SwitchRow label="Loop the preview" checked={() => store.state().loop} onChange={(on) => { if (on !== store.state().loop) store.dispatch({ type: "TOGGLE_LOOP" }); }} />
        <SwitchRow label="Safe guides" checked={() => store.state().safeAreas} onChange={() => store.dispatch({ type: "TOGGLE_SAFE" })} />
        <SwitchRow label="Background grid" checked={() => store.state().grid} onChange={() => store.dispatch({ type: "TOGGLE_GRID" })} />
      </Section>
    </>
  );
}

function ChoiceRow<T extends string>(props: { name: string; options: readonly T[]; captions: Record<T, string>; current: () => T | undefined; disabled: () => boolean; choose: (value: T) => void }) {
  return (
    <ChipRow>
      {props.options.map((value) => (
        <StudioButton disabled={props.disabled} label={`${props.name} ${value}`} selected={() => props.current() === value} onPress={() => props.choose(value)}>
          {props.captions[value]}
        </StudioButton>
      ))}
    </ChipRow>
  );
}

function SwitchRow(props: { label: string; switchLabel?: string; checked: () => boolean; onChange: (on: boolean) => void; disabled?: boolean }) {
  return (
    <Row style={{ justifyContent: "space-between" }}>
      <Text style={{ color: INK.text, fontSize: 12, flexShrink: 1, numberOfLines: 1 }}>{props.label}</Text>
      <StudioSwitch label={props.switchLabel ?? props.label} checked={props.checked} onChange={props.onChange} disabled={props.disabled ?? false} />
    </Row>
  );
}

function Swatch(props: { label: string; color: string; selected: () => boolean; disabled: () => boolean; onPress: () => void }) {
  return (
    <View
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.selected(), disabled: props.disabled() || undefined }}
      role="button"
      onPress={() => {
        if (!props.disabled()) props.onPress();
      }}
      style={{ width: 20, height: 20, borderRadius: 10, backgroundColor: props.color, borderWidth: 2, borderColor: props.selected() ? INK.text : INK.border, cursor: "pointer" }}
    />
  );
}
