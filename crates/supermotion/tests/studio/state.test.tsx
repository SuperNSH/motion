import { expect, open, test, type App } from "nsh/test";
import { createPlayer, type PlayerState } from "../../../../tsx/player.tsx";
import {
  copyStudioTsx,
  createStudioStore,
  exportStudioMp4,
  mp4StatusText,
  outputSuggestions,
  saveStudioSidecar,
  type StudioStore,
} from "../../../../tsx/native-studio-store.ts";
import { PLAYBACK_RATES } from "../../../../tsx/playback.ts";
import * as S from "../../../../tsx/native-studio-state.ts";
import { clipOf } from "../../../../tsx/native-studio-stage.tsx";
import { saveStatusText } from "../../../../tsx/native-studio.tsx";
import { INK } from "../../../../tsx/native-studio-ui.tsx";
import { isUndoable } from "./undoable.ts";
import parity from "../fixtures/studio/export-parity.studio.json";
import golden from "../fixtures/studio/export-parity.golden.json";

let checks = 0;
function check(value: unknown): ReturnType<typeof expect> {
  checks += 1;
  return expect(value);
}
function counted(name: string, body: () => unknown, timeout?: number): void {
  test(name, async () => {
    checks = 0;
    await body();
    console.log(`CHECKS ${name}: ${checks}`);
  }, timeout);
}

const FIXTURE = `{
  "format": 1,
  "compositions": {
    "reel": {
      "layers": [
        {
          "id": "title",
          "kind": "text",
          "name": "Title",
          "visible": true,
          "locked": false,
          "from": 0,
          "duration": 40,
          "x": 40,
          "y": 60,
          "width": 400,
          "height": 90,
          "rotation": 0,
          "opacity": 1,
          "scale": 1,
          "text": "Reel",
          "fontFamily": "Space Grotesk",
          "fontSize": 64,
          "fontWeight": 700,
          "letterSpacing": -1,
          "lineHeight": 1.1,
          "align": "left",
          "color": "#ffffff",
          "shadow": null,
          "keyframes": {
            "x": [
              { "frame": 0, "value": 40, "easing": "easeOut" },
              { "frame": 20, "value": 120, "easing": "easeIn" },
              { "frame": 39, "value": 200 }
            ],
            "opacity": [
              { "frame": 0, "value": 0 },
              { "frame": 10, "value": 1, "easing": "easeInOut" }
            ]
          },
          "transitionIn": { "kind": "slideUp", "duration": 10, "easing": "easeOut" },
          "transitionOut": { "kind": "fade", "duration": 8, "easing": "easeInOut" }
        },
        {
          "id": "badge-1",
          "kind": "badge",
          "name": "Badge",
          "from": 5,
          "duration": 30,
          "x": 300,
          "y": 20,
          "width": 120,
          "height": 40,
          "text": "NEW",
          "fontFamily": "Inter",
          "fontSize": 20,
          "fontWeight": 600,
          "letterSpacing": 0,
          "lineHeight": 1.2,
          "align": "center",
          "color": "#0b0d11",
          "fill": "#f5b541",
          "stroke": "#00000040",
          "strokeWidth": 1,
          "radius": 8,
          "padding": 12,
          "shadow": { "color": "#00000080", "x": 2, "y": 3, "blur": 4 },
          "keyframes": { "scale": [{ "frame": 0, "value": 0.8, "easing": "spring" }, { "frame": 12, "value": 1 }] },
          "transitionIn": { "kind": "scalePop", "duration": 12, "easing": "spring" },
          "transitionOut": null
        },
        {
          "id": "shape-1",
          "kind": "shape",
          "name": "Bar",
          "from": 10,
          "duration": 30,
          "x": 20,
          "y": 500,
          "width": 300,
          "height": 24,
          "opacity": 0.9,
          "fill": "#4f8cff",
          "stroke": null,
          "strokeWidth": 0,
          "radius": 6,
          "shape": "rect",
          "keyframes": { "rotation": [{ "frame": 0, "value": 0 }, { "frame": 29, "value": 45, "easing": "easeInOut" }] },
          "transitionIn": { "kind": "slideDown", "duration": 10, "easing": "easeOut" },
          "transitionOut": { "kind": "slideRight", "duration": 10 }
        },
        {
          "id": "star",
          "kind": "shape",
          "name": "Star",
          "from": 0,
          "duration": 60,
          "x": 800,
          "y": 100,
          "width": 120,
          "height": 120,
          "fill": "#34d399",
          "strokeWidth": 0,
          "shape": "star",
          "transitionIn": { "kind": "circleIris", "duration": 15, "easing": "easeInOut" },
          "transitionOut": { "kind": "blur", "duration": 10, "easing": "linear" }
        },
        {
          "id": "arrow",
          "kind": "shape",
          "name": "Arrow",
          "from": 20,
          "duration": 20,
          "x": 100,
          "y": 300,
          "width": 200,
          "height": 20,
          "fill": "#a78bfa",
          "stroke": "#a78bfa",
          "strokeWidth": 4,
          "shape": "arrow",
          "transitionIn": { "kind": "wipe", "duration": 8 }
        },
        {
          "id": "watermark",
          "kind": "text",
          "name": "Watermark",
          "locked": true,
          "from": 0,
          "duration": 60,
          "x": 40,
          "y": 1000,
          "width": 300,
          "height": 40,
          "opacity": 0.6,
          "text": "nsh",
          "fontFamily": "JetBrains Mono",
          "fontSize": 24,
          "fontWeight": 500,
          "lineHeight": 1.2,
          "align": "left",
          "color": "#ffffff"
        }
      ],
      "markers": [
        { "frame": 12, "label": "Intro" },
        { "frame": 50 }
      ]
    },
    "still": {
      "layers": [
        {
          "id": "pill",
          "kind": "shape",
          "name": "Pill",
          "duration": 30,
          "x": 10,
          "y": 10,
          "width": 60,
          "height": 30,
          "shape": "ellipse"
        }
      ]
    }
  }
}
`;

const fpsOf = (): number => 30;
const json = (value: unknown): string => JSON.stringify(value);
const REEL: S.StudioComp = { id: "reel", width: 1920, height: 1080, fps: 30, duration: 120 };
const STILL: S.StudioComp = { id: "still", width: 1920, height: 1080, fps: 30, duration: 60 };

function studio(overrides: Partial<S.StudioState> = {}): S.StudioState {
  const documents = overrides.documents ?? { reel: { layers: [], markers: [] }, still: { layers: [], markers: [] } };
  return S.initialStudioState({
    comps: [REEL, STILL],
    activeCompId: "reel",
    documents,
    saved: documents,
    ...overrides,
  });
}

function layer(id: string, kind: S.StudioKind = "text", patch: Partial<S.StudioLayer> = {}): S.StudioLayer {
  return { ...S.defaultLayer(kind, "rect", 30), id, name: id, duration: 20, ...patch };
}

function withLayers(layers: S.StudioLayer[], overrides: Partial<S.StudioState> = {}): S.StudioState {
  return studio({ documents: { reel: { layers, markers: [] }, still: { layers: [], markers: [] } }, ...overrides });
}

const layersOf = (state: S.StudioState): S.StudioLayer[] => state.documents[state.activeCompId ?? ""]?.layers ?? [];
const markersOf = (state: S.StudioState): S.StudioMarker[] => state.documents[state.activeCompId ?? ""]?.markers ?? [];

function fixtureState(): S.StudioState {
  const parsed = S.parseStudioSidecar(FIXTURE, fpsOf);
  return studio({ documents: { reel: parsed.reel, still: parsed.still } });
}

const GRADIENT = { angle: 90, stops: [{ at: 0, color: "#000000" }, { at: 1, color: "#ffffff" }] };
const WEB_COMMON = { visible: true, locked: false, from: 0, duration: 30, x: 10, y: 10, width: 120, height: 60, rotation: 0, opacity: 1, scale: 1, shadow: null, keyframes: {}, transitionIn: null, transitionOut: null };
const WEB_TEXT: Record<string, unknown> = { id: "l_text01", kind: "text", name: "Headline", ...WEB_COMMON, text: "Studio title", fontFamily: "Inter", fontSize: 36, fontWeight: 700, letterSpacing: 0, lineHeight: 1.2, align: "left", color: "#ffd166" };
const WEB_RECT: Record<string, unknown> = { id: "l_rect01", kind: "shape", name: "Plate", ...WEB_COMMON, shape: "rect", fill: "#86aaff", stroke: null, strokeWidth: 0, radius: 12 };
const WEB_IMAGE: Record<string, unknown> = { id: "l_logo01", kind: "image", name: "Logo", ...WEB_COMMON, width: 64, height: 48, fill: null, stroke: null, strokeWidth: 0, radius: 12, src: "assets/logo.png", fit: "cover" };
const WEB_BADGE: Record<string, unknown> = { id: "l_badge1", kind: "badge", name: "Tag", ...WEB_COMMON, text: "NEW", fontFamily: "Inter", fontSize: 20, fontWeight: 600, letterSpacing: 0, lineHeight: 1.2, align: "center", color: "#0b0d11", fill: "#ffffff", stroke: null, strokeWidth: 0, radius: 8, padding: 12 };
const webRamp = (count: number): Record<string, unknown>[] => Array.from({ length: count }, (_, index) => ({ frame: index, value: index, easing: "linear" }));
const WEB_CASES: [string, Record<string, unknown>][] = [
  ["control (text + badge + rect, no superset fields)", { layers: [WEB_TEXT, WEB_BADGE, WEB_RECT] }],
  ["one marker", { layers: [WEB_TEXT], markers: [{ frame: 10, label: "Intro" }] }],
  ["kind image", { layers: [WEB_TEXT, WEB_IMAGE] }],
  ["blend", { layers: [WEB_TEXT, { ...WEB_RECT, blend: "screen" }] }],
  ["blur", { layers: [WEB_TEXT, { ...WEB_RECT, blur: 2 }] }],
  ["backdropBlur", { layers: [WEB_TEXT, { ...WEB_RECT, backdropBlur: 4 }] }],
  ["gradient fill", { layers: [WEB_TEXT, { ...WEB_RECT, fill: { angle: 90, stops: [{ at: 0, color: "#ff000080" }, { at: 1, color: "#0000ff80" }] } }] }],
  ["star points", { layers: [WEB_TEXT, { ...WEB_RECT, shape: "star", starPoints: 6, starInner: 0.3, radius: undefined }] }],
  ["arrow head", { layers: [WEB_TEXT, { ...WEB_RECT, shape: "arrow", headLength: 40, headAngle: 20, stroke: "#ff8800", strokeWidth: 3, radius: undefined }] }],
  ["fontStyle italic", { layers: [{ ...WEB_TEXT, fontStyle: "italic" }] }],
  ["textTransform uppercase", { layers: [{ ...WEB_TEXT, textTransform: "uppercase" }] }],
  ["textDecoration underline", { layers: [{ ...WEB_TEXT, textDecoration: "underline" }] }],
  ["maxWidth", { layers: [{ ...WEB_TEXT, maxWidth: 300 }] }],
  ["empty text", { layers: [{ ...WEB_TEXT, text: "" }] }],
  ["fontFamily Comic Sans", { layers: [{ ...WEB_TEXT, fontFamily: "Comic Sans" }] }],
  ["strokeWidth 60 (Rust max 200)", { layers: [{ ...WEB_RECT, stroke: "#000000", strokeWidth: 60 }] }],
  ["padding 300 (Rust max 400)", { layers: [{ ...WEB_BADGE, padding: 300 }] }],
  ["shadow blur 150 (Rust max 200)", { layers: [{ ...WEB_RECT, shadow: { color: "#00000080", x: 0, y: 4, blur: 150 } }] }],
  ["100 keyframes on x (Rust max 512)", { layers: [{ ...WEB_TEXT, duration: 100, keyframes: { x: webRamp(100) } }] }],
  ["hidden layer", { layers: [{ ...WEB_TEXT, visible: false }] }],
  ["locked layer", { layers: [{ ...WEB_TEXT, locked: true }] }],
];
const FAMILY_40 = "Custom Family Name That Is Exactly 40 Chars".slice(0, 40);
const LABEL_120 = "L".repeat(120);
const WEB_RICH = {
  format: 1,
  compositions: {
    reel: {
      layers: [
        { id: "headline", kind: "text", name: "Headline", visible: true, locked: false, from: 0, duration: 600, x: -100000, y: 100000, width: 320, height: 80, rotation: 36000, opacity: 1, scale: 100,
          shadow: { color: "#abcdef80", x: -100000, y: 100000, blur: 200 },
          keyframes: { x: webRamp(512), scale: [{ frame: 0, value: 0.01, easing: "linear" }, { frame: 599, value: 100, easing: "spring" }], opacity: [{ frame: 0, value: 0, easing: "linear" }, { frame: 599, value: 1, easing: "easeInOut" }] },
          transitionIn: { kind: "scalePop", duration: 240, easing: "spring" }, transitionOut: null, blend: "plus-lighter", blur: 100,
          text: "é".repeat(2000) + "a".repeat(2000), fontFamily: FAMILY_40, fontSize: 2000, fontWeight: 900, letterSpacing: 40, lineHeight: 3, align: "right", color: "#abcdef80", fontStyle: "italic", textTransform: "capitalize", textDecoration: "line-through", maxWidth: 100000 },
        { id: "plate", kind: "shape", name: "Plate", visible: false, locked: true, from: 10000000, duration: 1, x: 0, y: 0, width: 240, height: 240, rotation: 0, opacity: 0, scale: 0.01,
          shadow: null, keyframes: {}, transitionIn: null, transitionOut: { kind: "wipe", duration: 1, easing: "linear" }, backdropBlur: 100,
          fill: { angle: 360, stops: [{ at: 0, color: "#ff000080" }, { at: 0.5, color: "#00ff00" }, { at: 1, color: "#0000ff" }] }, stroke: "#000000", strokeWidth: 200, radius: 400, shape: "rect" },
        { id: "burst", kind: "shape", name: "Burst", visible: true, locked: false, from: 0, duration: 30, x: 10, y: 10, width: 120, height: 60, rotation: 0, opacity: 1, scale: 1,
          shadow: null, keyframes: {}, transitionIn: null, transitionOut: null, blend: "color-dodge",
          fill: null, stroke: null, strokeWidth: 0, shape: "star", starPoints: 24, starInner: 0.95 },
        { id: "pointer", kind: "shape", name: "Pointer", visible: true, locked: false, from: 0, duration: 30, x: 10, y: 10, width: 120, height: 60, rotation: 0, opacity: 1, scale: 1,
          shadow: null, keyframes: {}, transitionIn: null, transitionOut: null, blur: 0.5,
          fill: "#ff8800", stroke: "#ff8800", strokeWidth: 4, shape: "arrow", headLength: 120, headAngle: 80 },
        { id: "tag", kind: "badge", name: "Tag", visible: true, locked: false, from: 0, duration: 30, x: 10, y: 10, width: 120, height: 60, rotation: 0, opacity: 1, scale: 1,
          shadow: { color: "#000000", x: 0, y: 0, blur: 200 }, keyframes: {}, transitionIn: { kind: "circleIris", duration: 240, easing: "easeOut" }, transitionOut: { kind: "fade", duration: 240, easing: "linear" }, blend: "multiply", blur: 1.5, backdropBlur: 4,
          text: "", fontFamily: "Inter", fontSize: 1, fontWeight: 100, letterSpacing: -20, lineHeight: 0.5, align: "center", color: "#0b0d11", textTransform: "lowercase", textDecoration: "underline",
          fill: { angle: 0, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, stroke: null, strokeWidth: 0, radius: 0, padding: 400 },
        { id: "logo", kind: "image", name: "Logo", visible: true, locked: false, from: 5, duration: 30, x: 10, y: 10, width: 64, height: 48, rotation: 0, opacity: 1, scale: 1,
          shadow: { color: "#ffffff40", x: 2, y: -2, blur: 0 }, keyframes: {}, transitionIn: null, transitionOut: null, blend: "screen",
          fill: null, stroke: "#ffffff40", strokeWidth: 2, radius: 12, src: "assets/Logo.PNG", fit: "scale-down" },
      ],
      markers: [{ frame: 0, label: "" }, { frame: 12, label: "Intro" }, { frame: 10000000, label: LABEL_120 }],
    },
  },
};

function sidecarOf(document: unknown): string {
  return `${JSON.stringify({ format: 1, compositions: { reel: document } }, null, 2)}\n`;
}

function stateOf(sidecar: unknown): S.StudioState {
  return S.initialStudioState({ comps: [REEL], activeCompId: "reel", documents: S.parseStudioSidecar(sidecar, fpsOf) });
}

function throws(action: unknown, needle: string): void {
  check(() => S.reduceStudio(studio(), action as S.StudioAction)).toThrow(needle);
}

function rejects(document: unknown, needle: string): void {
  check(() => S.parseStudioSidecar({ format: 1, compositions: { reel: document } }, fpsOf)).toThrow(needle);
}
const parseDocument = (value: unknown): S.StudioDocument => S.parseStudioSidecar({ format: 1, compositions: { reel: value } }, fpsOf).reel;

function expectClose(actual: number, expected: number, label: string): void {
  check(Math.abs(actual - expected)).toBeLessThan(1e-6);
  if (Math.abs(actual - expected) >= 1e-6) throw new Error(`${label}: ${actual} vs ${expected}`);
}

function checkInvariants(state: S.StudioState, label: string): void {
  const fail = (message: string): never => {
    throw new Error(`${label}: ${message}`);
  };
  const isText = (value: unknown): boolean => typeof value === "string" && value.length > 0;
  const noNaN = (value: unknown, path: string): void => {
    if (typeof value === "number") {
      if (!Number.isFinite(value)) fail(`${path} is not finite (${value})`);
      return;
    }
    if (value === null || typeof value !== "object") return;
    for (const key of Object.keys(value)) noNaN((value as Record<string, unknown>)[key], `${path}.${key}`);
  };
  noNaN([state.documents, state.clipboard, state.pan, state.frame, state.rate, state.inFrame, state.outFrame, state.zoom], "state");
  const active = state.comps.find((comp) => comp.id === state.activeCompId) ?? null;
  const total = active?.duration ?? 0;
  if (!Number.isInteger(state.nextId) || state.nextId < 1) fail("TypeOK: nextId");
  if (!["select", "text", "shape", "badge", "hand", "razor"].includes(state.tool)) fail("TypeOK: tool");
  if (!["inspector", "animate", "layers", "project"].includes(state.activeTab)) fail("TypeOK: activeTab");
  if (state.zoom !== "fit" && !(Number.isFinite(state.zoom) && state.zoom >= 0.05 && state.zoom <= 8)) fail("TypeOK: zoom");
  if (!PLAYBACK_RATES.includes(state.rate)) fail("TypeOK: rate");
  if (total >= 1 && !(Number.isInteger(state.frame) && state.frame >= 0 && state.frame < total)) fail(`TypeOK: frame ${state.frame} of ${total}`);
  if (state.inFrame !== null && !(Number.isInteger(state.inFrame) && state.inFrame >= 0 && (total < 1 || state.inFrame < total))) fail("TypeOK: inFrame");
  if (state.outFrame !== null && !(Number.isInteger(state.outFrame) && state.outFrame >= 0 && (total < 1 || state.outFrame < total))) fail("TypeOK: outFrame");
  if (state.inFrame !== null && state.outFrame !== null && state.inFrame > state.outFrame) fail("TypeOK: inFrame after outFrame");
  const mark = (value: unknown): boolean => value === null || (Number.isInteger(value) && (value as number) >= 0);
  if (Object.values(state.marksByComp).some((marks) => typeof marks !== "object" || marks === null || !mark(marks.in) || !mark(marks.out))) fail("TypeOK: marksByComp");
  for (const comp of state.comps) {
    if (!(isText(comp.id) && comp.width > 0 && comp.height > 0 && comp.fps > 0 && Number.isInteger(comp.duration) && comp.duration >= 1)) fail(`TypeOK: comp ${comp.id}`);
    const doc = state.documents[comp.id];
    if (doc === undefined) fail(`TypeOK: document ${comp.id} missing`);
  }
  for (const id of Object.keys(state.documents)) if (!state.comps.some((comp) => comp.id === id)) fail(`TypeOK: document ${id} has no comp`);
  for (const [id, doc] of Object.entries(state.documents)) {
    if (doc.layers.length > S.MAX_LAYERS) fail(`TypeOK: ${id} holds more than MAX_LAYERS layers`);
    const ids = new Set<string>();
    for (const layer of doc.layers) {
      const at = `${id}.${layer.id}`;
      if (ids.has(layer.id)) fail(`UniqueLayerIds: ${layer.id} twice in ${id}`);
      ids.add(layer.id);
      if (!["text", "shape", "badge", "image"].includes(layer.kind)) fail(`TypeOK: ${at} kind`);
      if (!isId(layer.id)) fail(`TypeOK: ${at} id`);
      if (!isText(layer.name) || [...layer.name].length > 80) fail(`TypeOK: ${at} name`);
      if (!Number.isInteger(layer.from) || layer.from < 0) fail(`TypeOK: ${at} from`);
      if (!Number.isInteger(layer.duration) || layer.duration < 1) fail(`TypeOK: ${at} duration`);
      if (!(layer.width >= 1 && layer.height >= 1)) fail(`TypeOK: ${at} size`);
      if (!(layer.x >= -S.MAX_COORDINATE && layer.x <= S.MAX_COORDINATE && layer.y >= -S.MAX_COORDINATE && layer.y <= S.MAX_COORDINATE)) fail(`TypeOK: ${at} place`);
      if (!(layer.rotation >= -S.MAX_ROTATION && layer.rotation <= S.MAX_ROTATION)) fail(`TypeOK: ${at} rotation`);
      if (!(layer.opacity >= 0 && layer.opacity <= 1)) fail(`TypeOK: ${at} opacity`);
      if (!(layer.scale >= S.MIN_SCALE && layer.scale <= S.MAX_SCALE)) fail(`TypeOK: ${at} scale`);
      if (!S.BLEND_MODES.includes(layer.blend) || !(layer.blur >= 0 && layer.blur <= S.MAX_BLUR) || !(layer.backdropBlur >= 0 && layer.backdropBlur <= S.MAX_BLUR)) fail(`TypeOK: ${at} appearance`);
      const rounds = layer.kind === "badge" || layer.kind === "image" || layer.shape === "rect";
      if (layer.backdropBlur > 0 && !(layer.kind === "badge" || layer.shape === "rect")) fail(`TypeOK: ${at} backdropBlur on a ${layer.shape}`);
      if ((layer.kind !== "shape" && layer.kind !== "image") !== (layer.text !== null)) fail(`TypeOK: ${at} text presence`);
      if ((layer.kind !== "text") !== (layer.box !== null)) fail(`TypeOK: ${at} box presence`);
      if ((layer.kind === "shape") !== (layer.shape !== null)) fail(`TypeOK: ${at} shape presence`);
      if ((layer.kind === "badge") !== (layer.padding !== null)) fail(`TypeOK: ${at} padding presence`);
      if ((layer.kind === "image") !== (layer.src !== null)) fail(`TypeOK: ${at} src presence`);
      if (layer.src !== null && !isImageSrc(layer.src)) fail(`TypeOK: ${at} src`);
      if (!S.FITS.includes(layer.fit)) fail(`TypeOK: ${at} fit`);
      if (!(Number.isInteger(layer.starPoints) && layer.starPoints >= S.MIN_STAR_POINTS && layer.starPoints <= S.MAX_STAR_POINTS && layer.starInner >= S.MIN_STAR_INNER && layer.starInner <= S.MAX_STAR_INNER && layer.headLength >= S.MIN_HEAD_LENGTH && layer.headLength <= S.MAX_HEAD_LENGTH && layer.headAngle >= S.MIN_HEAD_ANGLE && layer.headAngle <= S.MAX_HEAD_ANGLE)) fail(`TypeOK: ${at} star/arrow`);
      if (layer.text !== null) {
        const text = layer.text;
        if (typeof text.text !== "string" || [...text.text].length > S.MAX_TEXT_LENGTH) fail(`TypeOK: ${at} text`);
        if (!isPrintable(text.fontFamily) || [...text.fontFamily].length > S.MAX_FONT_FAMILY_LENGTH) fail(`TypeOK: ${at} fontFamily`);
        if (!(text.fontSize >= 1 && text.fontSize <= S.MAX_FONT_SIZE) || text.fontWeight < 100 || text.fontWeight > 900 || text.fontWeight % 100 !== 0) fail(`TypeOK: ${at} fontSize/weight`);
        if (!(text.letterSpacing >= -20 && text.letterSpacing <= S.MAX_LETTER_SPACING && text.lineHeight >= 0.5 && text.lineHeight <= 3)) fail(`TypeOK: ${at} spacing`);
        if (!["left", "center", "right"].includes(text.align) || !isColor(text.color)) fail(`TypeOK: ${at} align/color`);
        if (!S.FONT_STYLES.includes(text.fontStyle) || !S.TEXT_TRANSFORMS.includes(text.textTransform) || !S.DECORATIONS.includes(text.textDecoration)) fail(`TypeOK: ${at} text style`);
        if (text.maxWidth !== null && !(text.maxWidth >= 1 && text.maxWidth <= S.MAX_TEXT_WIDTH)) fail(`TypeOK: ${at} maxWidth`);
      }
      if (layer.box !== null) {
        const box = layer.box;
        if (!(box.strokeWidth >= 0 && box.strokeWidth <= S.MAX_STROKE_WIDTH)) fail(`TypeOK: ${at} strokeWidth`);
        if (box.radius !== null && !(box.radius >= 0 && box.radius <= S.MAX_RADIUS)) fail(`TypeOK: ${at} radius`);
        if (box.radius !== null && layer.kind !== "badge" && layer.kind !== "image" && layer.shape !== "rect") fail(`TypeOK: ${at} radius on a ${layer.shape}`);
        if ((box.fill !== null && !isFill(box.fill)) || (box.stroke !== null && !isColor(box.stroke))) fail(`TypeOK: ${at} colors`);
        if (box.fill !== null && typeof box.fill !== "string" && !rounds) fail(`TypeOK: ${at} gradient on a ${layer.shape}`);
      }
      if (layer.padding !== null && !(layer.padding >= 0 && layer.padding <= S.MAX_PADDING)) fail(`TypeOK: ${at} padding`);
      if (layer.shadow !== null && (!(layer.shadow.blur >= 0 && layer.shadow.blur <= S.MAX_SHADOW_BLUR) || !isColor(layer.shadow.color) || !(layer.shadow.x >= -S.MAX_COORDINATE && layer.shadow.x <= S.MAX_COORDINATE && layer.shadow.y >= -S.MAX_COORDINATE && layer.shadow.y <= S.MAX_COORDINATE))) fail(`TypeOK: ${at} shadow`);
      for (const prop of ["x", "y", "scale", "rotation", "opacity"] as const) {
        const list = layer.keyframes[prop];
        if (list === undefined) continue;
        if (list.length < 1 || list.length > S.MAX_KEYFRAMES) fail(`KeyframesSortedUnique: ${at}.${prop} holds ${list.length}`);
        list.forEach((keyframe, index) => {
          if (!Number.isInteger(keyframe.frame) || keyframe.frame < 0 || keyframe.frame >= layer.duration) fail(`KeyframesSortedUnique: ${at}.${prop}[${index}] frame ${keyframe.frame} outside 0..${layer.duration - 1}`);
          if (index > 0 && list[index - 1].frame >= keyframe.frame) fail(`KeyframesSortedUnique: ${at}.${prop} not strictly increasing`);
          if (!Number.isFinite(keyframe.value)) fail(`TypeOK: ${at}.${prop}[${index}] value`);
          if (!["linear", "easeIn", "easeOut", "easeInOut", "spring"].includes(keyframe.easing)) fail(`TypeOK: ${at}.${prop}[${index}] easing`);
          if (prop === "opacity" && !(keyframe.value >= 0 && keyframe.value <= 1)) fail(`TypeOK: ${at}.${prop}[${index}] opacity range`);
          if (prop === "scale" && !(keyframe.value >= S.MIN_SCALE && keyframe.value <= S.MAX_SCALE)) fail(`TypeOK: ${at}.${prop}[${index}] scale range`);
        });
      }
      for (const transition of [layer.transitionIn, layer.transitionOut]) {
        if (transition === null) continue;
        if (!["fade", "slideUp", "slideDown", "slideLeft", "slideRight", "scalePop", "blur", "wipe", "circleIris"].includes(transition.kind)) fail(`TypeOK: ${at} transition kind`);
        if (!(Number.isInteger(transition.duration) && transition.duration >= 1 && transition.duration <= S.MAX_TRANSITION)) fail(`TypeOK: ${at} transition duration`);
        if (!["linear", "easeIn", "easeOut", "easeInOut", "spring"].includes(transition.easing)) fail(`TypeOK: ${at} transition easing`);
      }
    }
    let previous = -1;
    const seen = new Set<number>();
    for (const marker of doc.markers) {
      if (!Number.isInteger(marker.frame) || marker.frame < 0 || marker.frame >= comp_duration(id)) fail(`MarkersValidUnique: ${id} marker frame ${marker.frame}`);
      if (seen.has(marker.frame)) fail(`MarkersValidUnique: ${id} marker ${marker.frame} twice`);
      if (marker.frame < previous) fail(`MarkersValidUnique: ${id} markers unsorted`);
      if (typeof marker.label !== "string" || [...marker.label].length > S.MAX_MARKER_LABEL || !isPrintable(marker.label)) fail(`MarkersValidUnique: ${id} marker label`);
      seen.add(marker.frame);
      previous = marker.frame;
    }
  }
  const activeLayers = active === null ? [] : state.documents[active.id]?.layers ?? [];
  const known = new Set(activeLayers.map((layer) => layer.id));
  if (state.selectedIds.some((id) => !known.has(id)) || new Set(state.selectedIds).size !== state.selectedIds.length) fail(`SelectionValid: ${json(state.selectedIds)}`);
  if (state.undoStack.length > S.MAX_UNDO || state.redoStack.length > S.MAX_UNDO) fail("structural: undo/redo over MAX_UNDO");
  for (const snapshot of [...state.undoStack, ...state.redoStack]) {
    if (!state.comps.some((comp) => comp.id === snapshot.compId)) fail(`structural: snapshot for ${snapshot.compId}`);
    if (new Set(snapshot.layers.map((layer) => layer.id)).size !== snapshot.layers.length) fail("UniqueLayerIds: snapshot");
    for (const suffix of numericSuffixes(snapshot.layers)) if (suffix >= state.nextId) fail(`structural: nextId ${state.nextId} reuses layer-${suffix}`);
  }
  for (const suffix of numericSuffixes(Object.values(state.documents).flatMap((doc) => doc.layers))) {
    if (suffix >= state.nextId) fail(`structural: nextId ${state.nextId} reuses layer-${suffix}`);
  }
  if (state.gesture !== null && typeof state.gesture.pushed !== "boolean") fail("TypeOK: gesture");
  if (!Number.isInteger(state.copies) || state.copies < 0) fail("TypeOK: copies");
  if (state.saved !== null && (typeof state.saved !== "object" || Object.values(state.saved).some((doc) => !Array.isArray(doc?.layers) || !Array.isArray(doc?.markers)))) fail("TypeOK: saved");
  if (state.dirty !== derivedDirty(state)) fail("DirtyDerived: dirty does not match the documents against the saved ones");

  function comp_duration(id: string): number {
    return state.comps.find((comp) => comp.id === id)?.duration ?? 0;
  }
}

function numericSuffixes(layers: S.StudioLayer[]): number[] {
  return layers.flatMap((layer) => {
    const match = /^layer-(\d+)$/.exec(layer.id);
    return match === null ? [] : [Number(match[1])];
  });
}

const layerJsonCache = new WeakMap<S.StudioLayer, string>();
const layerJson = (layer: S.StudioLayer): string => {
  let text = layerJsonCache.get(layer);
  if (text === undefined) {
    text = json(S.serializeLayer(layer));
    layerJsonCache.set(layer, text);
  }
  return text;
};
const isColor = (text: string): boolean => S.parseColor(text) !== null;
const isPrintable = (text: string): boolean => !Array.from(text).some((char) => { const code = char.charCodeAt(0); return code < 32 || (code >= 127 && code <= 159); });
const isFill = (fill: unknown): boolean =>
  typeof fill === "string" ? isColor(fill) : typeof fill === "object" && fill !== null && typeof (fill as S.StudioGradient).angle === "number" && Array.isArray((fill as S.StudioGradient).stops);
const isImageSrc = (src: string): boolean => src.length <= S.MAX_IMAGE_SRC && !/^\//.test(src) && !/[\\:]/.test(src) && src.split("/").every((segment) => segment !== "" && segment !== "." && segment !== "..") && /\.(png|jpe?g|webp|gif|bmp)$/i.test(src);
const isId = (id: string): boolean => id.length >= 1 && id.length <= 64 && Array.from(id).every((char) => char.charCodeAt(0) === 45 || char.charCodeAt(0) === 95 || (char.charCodeAt(0) >= 48 && char.charCodeAt(0) <= 57) || (char.charCodeAt(0) >= 65 && char.charCodeAt(0) <= 90) || (char.charCodeAt(0) >= 97 && char.charCodeAt(0) <= 122));
const pick = (state: S.StudioState): string => json([layersOf(state).map(layerJson), state.selectedIds, markersOf(state)]);
const snapshotJson = (snapshot: S.StudioSnapshot): string => json([snapshot.layers.map(layerJson), snapshot.selectedIds, snapshot.markers]);
const top = (stack: S.StudioSnapshot[]): S.StudioSnapshot | undefined => stack[stack.length - 1];

function derivedDirty(state: S.StudioState): boolean {
  const empty = { layers: [] as S.StudioLayer[], markers: [] as S.StudioMarker[] };
  if (state.saved === null) return Object.values(state.documents).some((doc) => doc.layers.length > 0 || doc.markers.length > 0);
  for (const id of new Set([...Object.keys(state.documents), ...Object.keys(state.saved)])) {
    const doc = state.documents[id] ?? empty;
    const saved = state.saved[id] ?? empty;
    if (json(doc.layers.map(layerJson)) !== json(saved.layers.map(layerJson)) || json(doc.markers) !== json(saved.markers)) return true;
  }
  return false;
}

function verifyLocked(before: S.StudioState, action: S.StudioAction, after: S.StudioState, label: string): void {
  if (after === before) return;
  const exempt =
    action.type === "UNDO" ||
    action.type === "REDO" ||
    action.type === "LOAD_SIDECAR" ||
    action.type === "SWITCH_COMP" ||
    action.type === "LOAD_COMPS" ||
    (action.type === "SYNC_PLAYBACK" && after.activeCompId !== before.activeCompId);
  if (exempt) return;
  const kept = new Map(layersOf(after).map((layer) => [layer.id, layer]));
  for (const layer of layersOf(before)) {
    if (!layer.locked || (action.type === "TOGGLE_LOCK" && action.id === layer.id) || (action.type === "TOGGLE_VISIBLE" && action.id === layer.id)) continue;
    const other = kept.get(layer.id);
    if (other === undefined || layerJson(other) !== layerJson(layer)) throw new Error(`${label}: LockedImmutable broke for ${layer.id}`);
  }
}

function verifySplit(before: S.StudioState, action: S.StudioAction, after: S.StudioState, label: string): void {
  if (action.type !== "SPLIT_CLIP_AT") throw new Error(`${label}: verifySplit on a ${action.type}`);
  const original = layersOf(before).find((layer) => layer.id === action.id);
  const rightId = `layer-${before.nextId}`;
  const left = layersOf(after).find((layer) => layer.id === action.id);
  const right = layersOf(after).find((layer) => layer.id === rightId);
  if (original === undefined || left === undefined || right === undefined) throw new Error(`${label}: ClipSplitConservation lost a piece`);
  const ok =
    left.from === original.from &&
    left.from + left.duration === right.from &&
    right.from === action.frame &&
    left.duration + right.duration === original.duration &&
    left.duration >= 1 &&
    right.duration >= 1 &&
    left.id !== right.id &&
    layersOf(after).indexOf(right) === layersOf(after).indexOf(left) + 1 &&
    layersOf(after).length === layersOf(before).length + 1 &&
    left.transitionOut === null &&
    right.transitionIn === null &&
    (left.transitionIn === null || left.transitionIn.kind === original.transitionIn?.kind) &&
    (right.transitionOut === null || right.transitionOut.kind === original.transitionOut?.kind);
  if (!ok) throw new Error(`${label}: ClipSplitConservation failed`);
}

const BAKED_BY: Partial<Record<S.TransitionKind, S.KeyframeProp[]>> = { fade: ["opacity"], slideUp: ["y", "opacity"], slideDown: ["y", "opacity"], slideLeft: ["x", "opacity"], slideRight: ["x", "opacity"], scalePop: ["scale", "opacity"] };

function bakedInto(piece: S.StudioLayer, original: S.StudioLayer): boolean {
  return (["transitionIn", "transitionOut"] as const).some((edge) => original[edge] !== null && piece[edge] === null && (BAKED_BY[original[edge]!.kind]?.length ?? 0) > 0);
}

function verifyCurve(walk: Walk, before: S.StudioState, action: S.StudioAction, after: S.StudioState, label: string): void {
  const original = layersOf(before).find((layer) => layer.id === action.id);
  if (original === undefined) throw new Error(`${label}: the cut layer is gone`);
  const comp = before.comps.find((item) => item.id === before.activeCompId);
  if (comp === undefined) throw new Error(`${label}: no active composition`);
  const split = action.type === "SPLIT_CLIP_AT";
  const pieces = layersOf(after).filter((layer) => layer.id === action.id || (split && layer.id === `layer-${before.nextId}`));
  if (pieces.length === 0) throw new Error(`${label}: the cut produced no piece`);
  const cut = split ? pieces[pieces.length - 1].from : action.type === "TRIM_CLIP_START" ? pieces[0].from : pieces[0].from + pieces[0].duration;
  const value = (layer: S.StudioLayer, prop: S.KeyframeProp, frame: number): number => S.sample(layer.keyframes[prop], frame - layer.from, layer[prop]);
  for (const prop of PROPS) {
    const keys = original.keyframes[prop];
    if (keys === undefined) continue;
    const linear = keys.every((keyframe) => keyframe.easing === "linear");
    for (const piece of pieces) {
      const frames = new Set<number>([cut]);
      if (linear) {
        for (let frame = piece.from; frame < piece.from + piece.duration; frame++) frames.add(frame);
      } else {
        for (const keyframe of keys) {
          const frame = keyframe.frame + original.from;
          if (frame >= piece.from && frame < piece.from + piece.duration) frames.add(frame);
        }
      }
      for (const frame of frames) {
        if (bakedInto(piece, original)) {
          walk.baked += 1;
          if (frame < piece.from || frame >= piece.from + piece.duration) continue;
          const a = S.evalLayerAtFrame(piece, frame, comp);
          const b = S.evalLayerAtFrame(original, frame, comp);
          if (b === null) continue;
          if (a === null) throw new Error(`${label}: ClipKeepsBaked: ${piece.id} is not drawn at frame ${frame} where the original is`);
          for (const key of ["left", "top", "scale", "rotation", "opacity"] as const) {
            if (Math.abs(a[key] - b[key]) > 1e-9) throw new Error(`${label}: ClipKeepsBaked ${key} of ${piece.id} at frame ${frame}: ${a[key]} vs ${b[key]}`);
          }
        } else if (frame >= piece.from && frame < piece.from + piece.duration && Math.abs(value(piece, prop, frame) - value(original, prop, frame)) > 1e-9) {
          throw new Error(`${label}: ${linear ? "ClipKeepsCurve" : "ClipKeepsKeys"} ${prop} of ${piece.id} at frame ${frame}: ${value(piece, prop, frame)} vs ${value(original, prop, frame)}`);
        }
      }
    }
  }
}

function verifyRoundTrip(state: S.StudioState, label: string): void {
  const text = json(S.serializeStudioSidecar(state));
  const parsed = S.parseStudioSidecar(text, (id) => state.comps.find((comp) => comp.id === id)?.fps ?? 30);
  for (const comp of state.comps) {
    const doc = state.documents[comp.id];
    const again = parsed[comp.id];
    if (again === undefined || json(again.layers.map(S.serializeLayer)) !== json(doc.layers.map(S.serializeLayer))) throw new Error(`${label}: SidecarRoundTrip changed ${comp.id}`);
    doc.layers.forEach((layer, index) => {
      if (!animated(layer)) return;
      for (let frame = 0; frame < comp.duration; frame++) {
        const a = S.evalLayerAtFrame(layer, frame, comp);
        const b = S.evalLayerAtFrame(again.layers[index], frame, comp);
        if ((a === null) !== (b === null)) throw new Error(`${label}: SidecarRoundTrip eval presence at ${frame}`);
        if (a === null || b === null) continue;
        for (const key of ["left", "top", "width", "height", "rotation", "scale", "opacity", "blur"] as const) {
          if (Math.abs(a[key] - b[key]) > 1e-9) throw new Error(`${label}: SidecarRoundTrip eval ${key} at ${frame}`);
        }
        if ((a.wipe === null) !== (b.wipe === null) || (a.iris === null) !== (b.iris === null)) throw new Error(`${label}: SidecarRoundTrip eval clip at ${frame}`);
      }
    });
  }
}

const animated = (layer: S.StudioLayer): boolean => layer.transitionIn !== null || layer.transitionOut !== null || Object.keys(layer.keyframes).length > 0;

type Walk = { counts: Record<string, number>; transitions: number; gestures: number; pushes: number; splits: number; baked: number; undoAfterUndo: number };

function verifyUndoRedo(walk: Walk, before: S.StudioState, action: S.StudioAction, after: S.StudioState, label: string): void {
  if (after === before) {
    if (isUndoable(action) || action.type === "UNDO" || action.type === "REDO") {
      if (after.undoStack !== before.undoStack || after.redoStack !== before.redoStack) throw new Error(`${label}: a no-op moved the stacks`);
    }
    return;
  }
  if (isUndoable(action)) {
    const pushed = before.gesture === null || !before.gesture.pushed;
    const pushedSnapshot = top(after.undoStack);
    if (pushedSnapshot === undefined) throw new Error(`${label}: a mutation pushed nothing`);
    const undone = S.reduceStudio(after, { type: "UNDO" });
    if (pick(undone) !== snapshotJson(pushedSnapshot)) throw new Error(`${label}: UndoRedoExactInverse: UNDO does not restore the pushed snapshot`);
    const redone = S.reduceStudio(undone, { type: "REDO" });
    if (pick(redone) !== pick(after) || redone.undoStack.length !== after.undoStack.length || redone.redoStack.length !== after.redoStack.length) {
      throw new Error(`${label}: UndoRedoExactInverse: REDO does not restore the result`);
    }
    if (after.redoStack.length !== 0) throw new Error(`${label}: a mutation kept the redo stack`);
    if (pushed) {
      walk.pushes += 1;
      if (snapshotJson(pushedSnapshot) !== pick(before)) throw new Error(`${label}: UndoRedoExactInverse: the snapshot is not the state before ${action.type}`);
      if (after.undoStack.length !== Math.min(S.MAX_UNDO, before.undoStack.length + 1)) throw new Error(`${label}: undo stack did not grow by one`);
      if (after.gesture !== null && !after.gesture.pushed) throw new Error(`${label}: the gesture did not record its push`);
    } else {
      if (after.undoStack !== before.undoStack || after.redoStack !== before.redoStack) throw new Error(`${label}: GesturePushed: a second push inside a gesture`);
      if (after.gesture !== before.gesture) throw new Error(`${label}: the gesture changed mid-drag`);
    }
    return;
  }
  if (action.type === "UNDO") {
    const redone = S.reduceStudio(after, { type: "REDO" });
    if (pick(redone) !== pick(before) || redone.undoStack.length !== before.undoStack.length || redone.redoStack.length !== before.redoStack.length) {
      throw new Error(`${label}: UndoRedoExactInverse: REDO after UNDO does not return`);
    }
    const probe = S.reduceStudio(after, { type: "ADD_MARKER", frame: 0 });
    if (probe !== after && probe.redoStack.length !== 0) throw new Error(`${label}: a mutation after UNDO kept the redo stack`);
    if (probe !== after) walk.undoAfterUndo += 1;
    return;
  }
  if (action.type === "REDO") {
    const undone = S.reduceStudio(after, { type: "UNDO" });
    if (pick(undone) !== pick(before) || undone.undoStack.length !== before.undoStack.length || undone.redoStack.length !== before.redoStack.length) {
      throw new Error(`${label}: UndoRedoExactInverse: UNDO after REDO does not return`);
    }
  }
}

function verifyAnimatedEdit(before: S.StudioState, action: S.StudioAction, after: S.StudioState, label: string): void {
  const asks = (layer: S.StudioLayer, prop: KeyframeProp): boolean => {
    switch (action.type) {
      case "UPDATE_LAYER":
        return Number.isFinite(action.patch[prop]) && (prop !== "scale" || (action.patch.scale ?? 0) > 0);
      case "MOVE_SELECTED":
      case "NUDGE_SELECTED":
        return prop === "x" ? action.dx !== 0 : prop === "y" ? action.dy !== 0 : false;
      case "RESIZE_LAYER":
        return prop === "x" ? action.x !== layer.x : prop === "y" ? action.y !== layer.y : false;
      case "ROTATE_LAYER":
        return prop === "rotation";
      case "ALIGN_SELECTED":
        return prop === "x" ? ["left", "centerH", "right"].includes(action.edge) : prop === "y" && ["top", "centerV", "bottom"].includes(action.edge);
      default:
        return false;
    }
  };
  if (action.type === "UPDATE_LAYER" && (action.patch.from !== undefined || action.patch.duration !== undefined)) return;
  const bySelection = action.type === "MOVE_SELECTED" || action.type === "NUDGE_SELECTED" || action.type === "ALIGN_SELECTED";
  const kept = new Map(layersOf(after).map((layer) => [layer.id, layer]));
  for (const layer of layersOf(before)) {
    const next = kept.get(layer.id);
    if (layer.locked || next === undefined || next === layer) continue;
    if (bySelection ? !before.selectedIds.includes(layer.id) : !("id" in action) || action.id !== layer.id) continue;
    const local = Math.min(Math.max(before.frame - next.from, 0), next.duration);
    for (const prop of PROPS) {
      const list = next.keyframes[prop];
      if (list === undefined || list.length === 0 || !asks(layer, prop)) continue;
      const drawn = S.sample(list, local, next[prop]);
      if (drawn !== next[prop]) throw new Error(`${label}: AnimatedEditAtPlayhead ${prop} of ${layer.id} at ${local}: drawn ${drawn} vs edited ${next[prop]}`);
    }
  }
}

function step(walk: Walk, before: S.StudioState, action: S.StudioAction): S.StudioState {
  const label = `${action.type} #${walk.transitions}`;
  const after = S.reduceStudio(before, action);
  walk.transitions += 1;
  walk.counts[action.type] = (walk.counts[action.type] ?? 0) + 1;
  checkInvariants(after, label);
  if (after === before) return after;
  verifyLocked(before, action, after, label);
  verifyAnimatedEdit(before, action, after, label);
  if (action.type === "SPLIT_CLIP_AT" || action.type === "TRIM_CLIP_START" || action.type === "TRIM_CLIP_END") verifyCurve(walk, before, action, after, label);
  if (action.type === "SPLIT_CLIP_AT") {
    walk.splits += 1;
    verifySplit(before, action, after, label);
  }
  verifyRoundTrip(after, label);
  verifyUndoRedo(walk, before, action, after, label);
  return after;
}

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const MAIN: S.StudioComp = { id: "main", width: 320, height: 180, fps: 30, duration: 6 };
const SECOND: S.StudioComp = { id: "second", width: 320, height: 180, fps: 30, duration: 4 };
const EMPTY_SIDECAR = '{"format":1,"compositions":{}}';
const SMALL_SIDECAR = JSON.stringify({
  format: 1,
  compositions: {
    main: {
      layers: [
        { id: "layer-7", kind: "text", text: "Hi", from: 1, duration: 4, keyframes: { x: [{ frame: 0, value: 0, easing: "easeIn" }, { frame: 3, value: 9 }] }, transitionIn: { kind: "slideDown", duration: 2 } },
        { id: "title", kind: "shape", shape: "star", width: 20, height: 20, locked: true, shadow: { color: "#00000080", blur: 2 }, transitionOut: { kind: "circleIris", duration: 3, easing: "spring" } },
        { id: "layer-9", kind: "image", src: "assets/logo.png", fit: "cover", from: 1, duration: 4, x: 4, y: 4, width: 8, height: 8, radius: 2, blend: "screen", blur: 1, transitionIn: { kind: "fade", duration: 2 } },
        { id: "layer-10", kind: "shape", shape: "rect", from: 0, duration: 6, x: 0, y: 0, width: 6, height: 6, fill: { angle: 45, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, backdropBlur: 2, starPoints: 7, text: "", keyframes: { scale: [{ frame: 0, value: 0.5, easing: "spring" }, { frame: 5, value: 1 }] } },
      ],
      markers: [{ frame: 2, label: "Intro" }, { frame: 5 }],
    },
    second: { layers: [{ id: "badge-3", kind: "badge", text: "Go", duration: 2, from: 2, fontFamily: "Comic Sans", fontStyle: "italic", textTransform: "uppercase", textDecoration: "underline", maxWidth: 40 }], markers: [{ frame: 1, label: "Second" }] },
  },
});

function smallState(): S.StudioState {
  return S.initialStudioState({ comps: [MAIN, SECOND], activeCompId: "main", documents: { main: { layers: [], markers: [] }, second: { layers: [], markers: [] } } });
}

type Gen = { type: S.StudioAction["type"]; make: (state: S.StudioState, rng: () => number) => S.StudioAction };
const TOOLS: readonly S.StudioTool[] = ["select", "text", "shape", "badge", "hand", "razor"];
const KINDS: readonly S.StudioKind[] = ["text", "shape", "badge"];
const SHAPES: readonly S.StudioShape[] = ["rect", "ellipse", "triangle", "star", "line", "arrow"];
const EASINGS: readonly S.StudioEasing[] = ["linear", "easeIn", "easeOut", "easeInOut", "spring"];
const TRANSITIONS: readonly S.TransitionKind[] = ["fade", "slideUp", "slideDown", "slideLeft", "slideRight", "scalePop", "blur", "wipe", "circleIris"];
const EDGES: readonly S.StudioAlignEdge[] = ["left", "centerH", "right", "top", "centerV", "bottom"];
const TABS: readonly S.StudioTab[] = ["inspector", "animate", "layers", "project"];
const PROPS: readonly S.KeyframeProp[] = ["x", "y", "scale", "rotation", "opacity"];

function pickFrom<T>(rng: () => number, items: readonly T[]): T {
  return items[Math.floor(rng() * items.length) % items.length];
}

function wildNumber(rng: () => number): number {
  const roll = rng();
  if (roll < 0.08) return Number.NaN;
  if (roll < 0.12) return Number.POSITIVE_INFINITY;
  if (roll < 0.2) return -50;
  if (roll < 0.3) return 500;
  if (roll < 0.4) return Math.round(rng() * 10) / 4;
  return Math.round(rng() * 200) / 2;
}

function layerId(rng: () => number, state: S.StudioState): string {
  const layers = layersOf(state);
  const roll = rng();
  if (layers.length === 0 || roll < 0.1) return `bogus-${Math.floor(rng() * 3)}`;
  if (roll < 0.2) return pickFrom(rng, state.clipboard.map((layer) => layer.id).concat("layer-999"));
  return pickFrom(rng, layers).id;
}

function randomFrame(rng: () => number, total: number): number {
  const roll = rng();
  if (roll < 0.1) return 0;
  if (roll < 0.2) return total - 1;
  if (roll < 0.25) return total;
  if (roll < 0.3) return total + 2;
  if (roll < 0.34) return -3;
  if (roll < 0.38) return rng() * 10;
  return Math.floor(rng() * total);
}

function someLayers(rng: () => number, state: S.StudioState): string[] {
  const chosen = layersOf(state).filter(() => rng() < 0.5).map((layer) => layer.id);
  if (rng() < 0.2) chosen.push("ghost");
  return chosen;
}

function someKeyframes(rng: () => number): S.StudioKeyframes {
  const out: S.StudioKeyframes = {};
  for (const prop of PROPS) {
    if (rng() < 0.5) continue;
    const list: S.Keyframe[] = [];
    for (let i = 0; i < 1 + Math.floor(rng() * 3); i++) list.push({ frame: Math.floor(rng() * 25), value: wildNumber(rng), easing: rng() < 0.85 ? pickFrom(rng, EASINGS) : ("bounce" as S.StudioEasing) });
    out[prop as S.KeyframeProp] = list;
  }
  return out;
}

function transition(rng: () => number): S.StudioTransition | null {
  const roll = rng();
  if (roll < 0.15) return null;
  const record: Record<string, unknown> = { kind: rng() < 0.9 ? pickFrom(rng, TRANSITIONS) : "zoom" };
  if (rng() < 0.8) record.duration = rng() < 0.85 ? 1 + Math.floor(rng() * 20) : pickFrom(rng, [0, 241, -4, 400]);
  if (rng() < 0.7) record.easing = rng() < 0.85 ? pickFrom(rng, EASINGS) : "bounce";
  return record as unknown as S.StudioTransition;
}

function patch(rng: () => number): S.StudioLayerPatch {
  const out: S.StudioLayerPatch = {};
  const maybe = (key: keyof S.StudioLayerPatch, make: () => unknown) => {
    if (rng() < 0.35) (out as Record<string, unknown>)[key] = make();
  };
  maybe("name", () => (rng() < 0.8 ? `N${Math.floor(rng() * 99)}` : rng() < 0.5 ? "" : "x".repeat(90)));
  maybe("visible", () => rng() < 0.5);
  maybe("from", () => wildNumber(rng));
  maybe("duration", () => wildNumber(rng));
  for (const key of ["x", "y", "rotation", "opacity", "scale", "width", "height"] as const) maybe(key, () => wildNumber(rng));
  maybe("text", () => {
    const record: Record<string, unknown> = {};
    if (rng() < 0.6) record.text = rng() < 0.8 ? `t${Math.floor(rng() * 9)}` : "";
    if (rng() < 0.5) record.fontSize = wildNumber(rng);
    if (rng() < 0.5) record.fontWeight = rng() < 0.7 ? pickFrom(rng, [100, 400, 650, 50, 900, 950]) : wildNumber(rng);
    if (rng() < 0.4) record.letterSpacing = wildNumber(rng);
    if (rng() < 0.4) record.lineHeight = wildNumber(rng);
    if (rng() < 0.4) record.align = rng() < 0.8 ? pickFrom(rng, ["left", "center", "right"]) : "justify";
    if (rng() < 0.4) record.color = rng() < 0.7 ? "#AABBCC80" : "red";
    if (rng() < 0.4) record.fontFamily = rng() < 0.5 ? pickFrom(rng, S.STUDIO_FONT_FAMILIES) : rng() < 0.5 ? "Comic Sans" : rng() < 0.5 ? "x".repeat(41) : "bad\nfamily";
    if (rng() < 0.4) record.fontStyle = rng() < 0.8 ? pickFrom(rng, S.FONT_STYLES) : "oblique";
    if (rng() < 0.4) record.textTransform = rng() < 0.8 ? pickFrom(rng, S.TEXT_TRANSFORMS) : "title";
    if (rng() < 0.4) record.textDecoration = rng() < 0.8 ? pickFrom(rng, S.DECORATIONS) : "blink";
    if (rng() < 0.4) record.maxWidth = wildNumber(rng);
    return record;
  });
  maybe("box", () => {
    const record: Record<string, unknown> = {};
    const fill = rng();
    if (fill < 0.6) record.fill = fill < 0.2 ? null : fill < 0.4 ? "#86AAFF" : fill < 0.5 ? { angle: 90, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] } : fill < 0.55 ? { angle: 400, stops: [] } : "blue";
    if (rng() < 0.5) record.stroke = rng() < 0.4 ? null : "#00000040";
    if (rng() < 0.5) record.strokeWidth = wildNumber(rng);
    if (rng() < 0.5) record.radius = wildNumber(rng);
    return record;
  });
  maybe("shape", () => pickFrom(rng, SHAPES));
  maybe("blend", () => (rng() < 0.8 ? pickFrom(rng, S.BLEND_MODES) : "dodge"));
  maybe("blur", () => wildNumber(rng));
  maybe("backdropBlur", () => wildNumber(rng));
  maybe("src", () => (rng() < 0.5 ? "img/Logo.PNG" : rng() < 0.5 ? "/etc/x.png" : "x.svg"));
  maybe("fit", () => (rng() < 0.8 ? pickFrom(rng, S.FITS) : "stretch"));
  maybe("starPoints", () => wildNumber(rng));
  maybe("starInner", () => wildNumber(rng));
  maybe("headLength", () => wildNumber(rng));
  maybe("headAngle", () => wildNumber(rng));
  maybe("padding", () => wildNumber(rng));
  maybe("shadow", () => {
    if (rng() < 0.3) return null;
    return { color: rng() < 0.8 ? "#00000080" : "purple", x: wildNumber(rng), y: wildNumber(rng), blur: wildNumber(rng) };
  });
  maybe("keyframes", () => someKeyframes(rng));
  maybe("transitionIn", () => transition(rng));
  maybe("transitionOut", () => transition(rng));
  return out;
}

function animatedEdit(state: S.StudioState, rng: () => number): S.StudioAction | null {
  const animated = layersOf(state).filter((layer) => PROPS.some((prop) => (layer.keyframes[prop]?.length ?? 0) > 0));
  if (animated.length === 0 || rng() < 0.5) return null;
  const layer = pickFrom(rng, animated);
  const prop = pickFrom(rng, PROPS.filter((item) => (layer.keyframes[item]?.length ?? 0) > 0));
  const value = prop === "opacity" ? pickFrom(rng, [0, 0.25, 1]) : prop === "scale" ? 2 : Math.round(rng() * 200) / 2;
  return { type: "UPDATE_LAYER", id: layer.id, patch: { [prop]: value } };
}

const GENERATORS: Gen[] = [
  { type: "SELECT_TOOL", make: (s, r) => ({ type: "SELECT_TOOL", tool: r() < 0.9 ? pickFrom(r, TOOLS) : ("pen" as S.StudioTool) }) },
  { type: "ADD_LAYER", make: (s, r) => ({ type: "ADD_LAYER", kind: r() < 0.9 ? pickFrom(r, KINDS) : ("sticker" as S.StudioKind), ...(r() < 0.5 ? { shape: pickFrom(r, SHAPES) } : {}), ...(r() < 0.4 ? { at: { x: wildNumber(r), y: wildNumber(r) } } : {}) }) },
  { type: "UPDATE_LAYER", make: (s, r) => animatedEdit(s, r) ?? { type: "UPDATE_LAYER", id: layerId(r, s), patch: patch(r) } },
  { type: "DELETE_SELECTED", make: () => ({ type: "DELETE_SELECTED" }) },
  { type: "DUPLICATE_SELECTED", make: () => ({ type: "DUPLICATE_SELECTED" }) },
  { type: "COPY_SELECTED", make: () => ({ type: "COPY_SELECTED" }) },
  { type: "PASTE_CLIPBOARD", make: () => ({ type: "PASTE_CLIPBOARD" }) },
  { type: "SELECT_LAYER", make: (s, r) => ({ type: "SELECT_LAYER", id: layerId(r, s), ...(r() < 0.5 ? { extend: r() < 0.5 } : {}) }) },
  { type: "TOGGLE_SELECT_LAYER", make: (s, r) => ({ type: "TOGGLE_SELECT_LAYER", id: layerId(r, s) }) },
  { type: "CLEAR_SELECTION", make: () => ({ type: "CLEAR_SELECTION" }) },
  { type: "MOVE_SELECTED", make: (s, r) => ({ type: "MOVE_SELECTED", dx: r() < 0.8 ? Math.round(r() * 20) - 10 : wildNumber(r), dy: r() < 0.8 ? Math.round(r() * 20) - 10 : wildNumber(r) }) },
  { type: "RESIZE_LAYER", make: (s, r) => ({ type: "RESIZE_LAYER", id: layerId(r, s), x: wildNumber(r), y: wildNumber(r), width: wildNumber(r), height: wildNumber(r) }) },
  { type: "ROTATE_LAYER", make: (s, r) => ({ type: "ROTATE_LAYER", id: layerId(r, s), rotation: pickFrom(r, [0, 15, -30, 360, 361, -360, 720, -721, 45.5]) }) },
  { type: "NUDGE_SELECTED", make: (s, r) => ({ type: "NUDGE_SELECTED", dx: pickFrom(r, [1, -1, 10, -10] as const), dy: 0 }) },
  { type: "ALIGN_SELECTED", make: (s, r) => ({ type: "ALIGN_SELECTED", edge: pickFrom(r, EDGES) }) },
  { type: "REORDER_LAYER", make: (s, r) => ({ type: "REORDER_LAYER", id: layerId(r, s), dir: pickFrom(r, ["up", "down", "front", "back"] as const) }) },
  { type: "TOGGLE_VISIBLE", make: (s, r) => ({ type: "TOGGLE_VISIBLE", id: layerId(r, s) }) },
  { type: "TOGGLE_LOCK", make: (s, r) => ({ type: "TOGGLE_LOCK", id: layerId(r, s) }) },
  { type: "SPLIT_CLIP_AT", make: (s, r) => ({ type: "SPLIT_CLIP_AT", id: layerId(r, s), frame: r() < 0.85 ? Math.floor(r() * 10) : r() * 10 }) },
  { type: "TRIM_CLIP_START", make: (s, r) => ({ type: "TRIM_CLIP_START", id: layerId(r, s), from: r() < 0.8 ? Math.floor(r() * 10) - 2 : wildNumber(r) }) },
  { type: "TRIM_CLIP_END", make: (s, r) => ({ type: "TRIM_CLIP_END", id: layerId(r, s), end: r() < 0.8 ? Math.floor(r() * 12) - 1 : wildNumber(r) }) },
  { type: "MOVE_CLIP", make: (s, r) => ({ type: "MOVE_CLIP", id: layerId(r, s), from: r() < 0.8 ? Math.floor(r() * 10) - 2 : wildNumber(r) }) },
  { type: "SET_KEYFRAME", make: (s, r) => ({ type: "SET_KEYFRAME", id: layerId(r, s), prop: r() < 0.9 ? pickFrom(r, PROPS) : ("hue" as S.KeyframeProp), frame: r() < 0.8 ? Math.floor(r() * 8) : wildNumber(r), value: r() < 0.7 ? Math.round(r() * 4) / 2 : wildNumber(r), ...(r() < 0.6 ? { easing: r() < 0.85 ? pickFrom(r, EASINGS) : ("bounce" as S.StudioEasing) } : {}) }) },
  { type: "DELETE_KEYFRAME", make: (s, r) => ({ type: "DELETE_KEYFRAME", id: layerId(r, s), prop: pickFrom(r, PROPS), frame: Math.floor(r() * 8) }) },
  { type: "SET_KEYFRAME_EASING", make: (s, r) => ({ type: "SET_KEYFRAME_EASING", id: layerId(r, s), prop: pickFrom(r, PROPS), frame: Math.floor(r() * 8), easing: r() < 0.85 ? pickFrom(r, EASINGS) : ("bounce" as S.StudioEasing) }) },
  { type: "SET_TRANSITION", make: (s, r) => ({ type: "SET_TRANSITION", id: layerId(r, s), edge: r() < 0.5 ? ("in" as const) : ("out" as const), transition: transition(r) }) },
  { type: "ADD_MARKER", make: (s, r) => ({ type: "ADD_MARKER", frame: randomFrame(r, 6), ...(r() < 0.5 ? { label: r() < 0.8 ? `M${Math.floor(r() * 5)}` : "" } : {}) }) },
  { type: "DELETE_MARKER", make: (s, r) => ({ type: "DELETE_MARKER", frame: Math.floor(r() * 8) }) },
  { type: "SEEK", make: (s, r) => ({ type: "SEEK", frame: randomFrame(r, 6) }) },
  { type: "SET_IN", make: () => ({ type: "SET_IN" }) },
  { type: "SET_OUT", make: () => ({ type: "SET_OUT" }) },
  { type: "CLEAR_MARKS", make: () => ({ type: "CLEAR_MARKS" }) },
  { type: "TOGGLE_PLAY", make: () => ({ type: "TOGGLE_PLAY" }) },
  { type: "PLAY", make: () => ({ type: "PLAY" }) },
  { type: "PAUSE", make: () => ({ type: "PAUSE" }) },
  { type: "TOGGLE_LOOP", make: () => ({ type: "TOGGLE_LOOP" }) },
  { type: "SET_RATE", make: (s, r) => ({ type: "SET_RATE", rate: r() < 0.8 ? pickFrom(r, PLAYBACK_RATES) : 1.5 }) },
  { type: "SET_ZOOM", make: (s, r) => ({ type: "SET_ZOOM", zoom: r() < 0.3 ? "fit" : pickFrom(r, [0.5, 1, 8, 0.01, 9]) }) },
  { type: "SET_PAN", make: (s, r) => ({ type: "SET_PAN", x: wildNumber(r), y: wildNumber(r) }) },
  { type: "SWITCH_COMP", make: (s, r) => ({ type: "SWITCH_COMP", id: r() < 0.85 ? pickFrom(r, s.comps.map((comp) => comp.id)) : "ghost" }) },
  { type: "SET_TAB", make: (s, r) => ({ type: "SET_TAB", tab: r() < 0.9 ? pickFrom(r, TABS) : ("render" as S.StudioTab) }) },
  { type: "TOGGLE_SAFE", make: () => ({ type: "TOGGLE_SAFE" }) },
  { type: "TOGGLE_GRID", make: () => ({ type: "TOGGLE_GRID" }) },
  { type: "LOAD_SIDECAR", make: (s, r) => ({ type: "LOAD_SIDECAR", json: r() < 0.5 ? SMALL_SIDECAR : r() < 0.7 ? JSON.parse(EMPTY_SIDECAR) : EMPTY_SIDECAR }) },
  { type: "MARK_SAVED", make: () => ({ type: "MARK_SAVED" }) },
  { type: "SYNC_PLAYBACK", make: (s, r) => {
    const action: S.StudioAction = { type: "SYNC_PLAYBACK" };
    if (r() < 0.5) action.frame = randomFrame(r, 6);
    if (r() < 0.3) action.playing = r() < 0.5;
    if (r() < 0.2) action.loop = r() < 0.5;
    if (r() < 0.2) action.rate = pickFrom(r, PLAYBACK_RATES);
    if (r() < 0.3) action.inFrame = r() < 0.8 ? Math.floor(r() * 8) : null;
    if (r() < 0.3) action.outFrame = r() < 0.8 ? Math.floor(r() * 8) : null;
    if (r() < 0.25) action.compId = pickFrom(r, s.comps.map((comp) => comp.id));
    return action;
  } },
  { type: "LOAD_COMPS", make: (s, r) => {
    const roll = r();
    const comps = roll < 0.4 ? [MAIN, SECOND] : roll < 0.6 ? [SECOND] : roll < 0.8 ? [MAIN, SECOND, { id: "third", width: 100, height: 50, fps: 60, duration: 2 }] : [MAIN];
    return { type: "LOAD_COMPS", comps };
  } },
  { type: "BEGIN_GESTURE", make: () => ({ type: "BEGIN_GESTURE" }) },
  { type: "END_GESTURE", make: () => ({ type: "END_GESTURE" }) },
];

const breathe = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));
// why: nsh stops a JS call that runs past 2000 ms, so the walk yields by elapsed time; a transition count lets a loaded machine outrun the budget.
const CHUNK_MS = 250;
type Pace = { resumedAt: number };
async function settle(pace: Pace): Promise<void> {
  if (Date.now() - pace.resumedAt < CHUNK_MS) return;
  await breathe();
  pace.resumedAt = Date.now();
}

// why: nsh fails a test at 30 s unless it names its own limit, and this walk takes 26–30 s on a loaded machine.
counted("TLA_MODEL_CHECKER: every transition keeps every invariant", async () => {
  const walk: Walk = { counts: {}, transitions: 0, gestures: 0, pushes: 0, splits: 0, baked: 0, undoAfterUndo: 0 };
  const seen = new Set<string>();
  let queue: S.StudioState[] = [];
  const enqueue = (state: S.StudioState): void => {
    const key = json(state);
    if (seen.has(key) || queue.length + seen.size > 400) return;
    seen.add(key);
    queue.push(state);
  };
  const pace: Pace = { resumedAt: Date.now() };
  const advance = (before: S.StudioState, action: S.StudioAction): Promise<S.StudioState> => settle(pace).then(() => step(walk, before, action));
  const bfsRng = mulberry32(1);
  let current = step(walk, smallState(), { type: "LOAD_COMPS", comps: [MAIN, SECOND] });
  enqueue(current);
  const bfsBudget = 12000;
  while (queue.length > 0 && walk.transitions < bfsBudget) {
    current = queue.shift()!;
    for (let round = 0; round < 2; round++) {
      for (const gen of GENERATORS) {
        if (walk.transitions >= bfsBudget) break;
        const action = gen.make(current, bfsRng);
        enqueue(await advance(current, action));
      }
      if (current.undoStack.length > 0) enqueue(await advance(current, { type: "UNDO" }));
      if (current.redoStack.length > 0) enqueue(await advance(current, { type: "REDO" }));
    }
  }
  const bfs = walk.transitions;
  const rng = mulberry32(20261215);
  let state = step(walk, smallState(), { type: "LOAD_COMPS", comps: [MAIN, SECOND] });
  const randomBudget = 50000;
  while (walk.transitions - bfs < randomBudget) {
    const roll = rng();
    if (roll < 0.15) {
      state = await advance(state, { type: "UNDO" });
    } else if (roll < 0.3) {
      state = await advance(state, { type: "REDO" });
    } else if (roll < 0.38 && state.gesture === null) {
      walk.gestures += 1;
      const before = state;
      const moves = 1 + Math.floor(rng() * 5);
      state = await advance(state, { type: "BEGIN_GESTURE" });
      let changed = false;
      for (let i = 0; i < moves; i++) {
        const previous = state;
        state = await advance(state, { type: "MOVE_SELECTED", dx: Math.round(rng() * 9) - 4, dy: Math.round(rng() * 9) - 4 });
        changed = changed || state !== previous;
      }
      if (state.gesture !== null) state = await advance(state, { type: "END_GESTURE" });
      const grew = state.undoStack.length - before.undoStack.length;
      const expected = changed ? 1 : 0;
      const restored = pick(S.reduceStudio(state, { type: "UNDO" })) === pick(before);
      if (grew !== expected || (expected === 1 && !restored)) {
        throw new Error(`gesture #${walk.gestures} pushed ${grew} snapshots (expected ${expected}) and UNDO ${restored ? "did" : "did not"} restore the pre-gesture state`);
      }
      if (grew === 1) state = await advance(state, { type: "UNDO" });
      if (pick(state) !== pick(before)) throw new Error(`gesture #${walk.gestures}: the walk did not return to the pre-gesture state`);
    } else {
      const gen = GENERATORS[Math.floor(rng() * GENERATORS.length) % GENERATORS.length];
      state = await advance(state, gen.make(state, rng));
    }
  }
  const random = walk.transitions - bfs;
  const types = Object.keys(walk.counts).sort();
  const missing = GENERATORS.filter((gen) => (walk.counts[gen.type] ?? 0) < 20).map((gen) => gen.type);
  check(missing).toEqual([]);
  check(types).toEqual([...GENERATORS.map((gen) => gen.type), "UNDO", "REDO"].sort());
  check(walk.transitions).toBeGreaterThanOrEqual(50000);
  check(walk.splits).toBeGreaterThan(20);
  check(walk.baked).toBeGreaterThan(20);
  check(walk.gestures).toBeGreaterThan(100);
  check(walk.undoAfterUndo).toBeGreaterThan(20);
  console.log(`TLA_MODEL_CHECKER transitions=${walk.transitions} bfs=${bfs} random=${random} actions=${json(walk.counts)}`);
  console.log(`TLA_MODEL_CHECKER gestures=${walk.gestures} pushes=${walk.pushes} splits=${walk.splits} baked=${walk.baked} redo_cleared_after_undo=${walk.undoAfterUndo}`);
}, 240_000);

counted("initialStudioState and isStudioAction", () => {
  const state = S.initialStudioState();
  check(state).toEqual({
    comps: [], activeCompId: null, documents: {}, tool: "select", selectedIds: [], frame: 0, playing: false, loop: false, rate: 1,
    inFrame: null, outFrame: null, marksByComp: {}, zoom: "fit", pan: { x: 0, y: 0 }, safeAreas: true, grid: false, activeTab: "inspector",
    clipboard: [], undoStack: [], redoStack: [], dirty: false, saved: null, nextId: 1, gesture: null, copies: 0,
  });
  check(S.isStudioAction({ type: "SEEK", frame: 3 })).toBe(true);
  check(S.isStudioAction({ type: "SEEK", frame: Number.NaN })).toBe(true);
  check(S.isStudioAction({ type: "SEEK", frame: "1" })).toBe(false);
  check(S.isStudioAction({ type: "SEEK" })).toBe(false);
  check(S.isStudioAction({ type: "NOPE" })).toBe(false);
  check(S.isStudioAction("SEEK")).toBe(false);
  check(S.isStudioAction({ type: "SET_TRANSITION", id: "a", edge: "in", transition: null })).toBe(true);
  check(S.isStudioAction({ type: "SET_TRANSITION", id: "a", edge: "in", transition: "fade" })).toBe(false);
  check(S.isStudioAction({ type: "LOAD_SIDECAR", json: 5 })).toBe(true);
});

counted("SELECT_TOOL switches tools and ignores unknown ones", () => {
  const state = studio();
  const next = S.reduceStudio(state, { type: "SELECT_TOOL", tool: "razor" });
  check(next.tool).toBe("razor");
  check(next.undoStack).toEqual([]);
  check(next.dirty).toBe(false);
  check(S.reduceStudio(next, { type: "SELECT_TOOL", tool: "razor" })).toBe(next);
  check(S.reduceStudio(next, { type: "SELECT_TOOL", tool: "pen" as S.StudioTool })).toBe(next);
});

counted("ADD_LAYER appends a defaulted layer at the playhead, selects it and stops at MAX_LAYERS", () => {
  const state = studio({ frame: 100, nextId: 4 });
  const next = S.reduceStudio(state, { type: "ADD_LAYER", kind: "text" });
  const added = layersOf(next)[0];
  check(added.id).toBe("layer-4");
  check(added.name).toBe("Text 4");
  check([added.from, added.duration]).toEqual([100, 20]);
  check([added.x, added.y, added.width, added.height]).toEqual([1920 * 0.1, 1080 * 0.44, 1920 * 0.8, 1080 * 0.12]);
  check(added.text).toMatchObject({ text: "Title", fontFamily: "Inter", fontSize: 98, fontWeight: 700, lineHeight: 1.2, align: "left", color: "#ffffff" });
  check(added.keyframes).toEqual({});
  check([added.transitionIn, added.transitionOut, added.shadow, added.box, added.shape, added.padding]).toEqual([null, null, null, null, null, null]);
  check([next.selectedIds, next.activeTab, next.nextId, next.dirty]).toEqual([["layer-4"], "inspector", 5, true]);
  check(next.undoStack.map((snap) => snap.layers.length)).toEqual([0]);
  const shape = S.reduceStudio(S.reduceStudio(next, { type: "SEEK", frame: 119 }), { type: "ADD_LAYER", kind: "shape", shape: "ellipse", at: { x: 100, y: 50 } });
  const bar = layersOf(shape)[1];
  check([bar.from, bar.duration, bar.name, bar.shape]).toEqual([119, 1, "Shape 5", "ellipse"]);
  check([bar.x, bar.y, bar.width, bar.height]).toEqual([0, 0, 240, 240]);
  check(bar.box).toEqual({ fill: "#86aaff", stroke: null, strokeWidth: Math.max(2, Math.round(1080 / 90)), radius: null });
  const rect = layersOf(S.reduceStudio(shape, { type: "ADD_LAYER", kind: "shape" }))[2];
  check(rect.box?.radius).toBe(Math.round(1080 * 0.04));
  const badge = layersOf(S.reduceStudio(shape, { type: "ADD_LAYER", kind: "badge" }))[2];
  check(badge).toMatchObject({ kind: "badge", x: 768, y: 108, width: 180, height: 40, padding: 16, name: "Badge 6" });
  check(badge.text).toMatchObject({ text: "Badge", fontSize: 20, fontWeight: 600, align: "center", color: "#0b0d11" });
  check(badge.box).toEqual({ fill: "#ffffff", stroke: null, strokeWidth: 0, radius: 8 });
  const late = S.reduceStudio(studio({ frame: 119 }), { type: "ADD_LAYER", kind: "text" });
  check([layersOf(late)[0].from, layersOf(late)[0].duration]).toEqual([119, 1]);
  const early = S.reduceStudio(studio({ frame: 30 }), { type: "ADD_LAYER", kind: "text" });
  check([layersOf(early)[0].from, layersOf(early)[0].duration]).toEqual([30, 90]);
  const full = withLayers(Array.from({ length: S.MAX_LAYERS }, (_, i) => layer(`layer-${i + 1}`)), { nextId: S.MAX_LAYERS + 1 });
  check(S.reduceStudio(full, { type: "ADD_LAYER", kind: "text" })).toBe(full);
  check(S.reduceStudio(S.initialStudioState(), { type: "ADD_LAYER", kind: "text" }).documents).toEqual({});
});

counted("ADD_LAYER with at centres the layer on the click", () => {
  const next = S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text", at: { x: 960, y: 540 } });
  const added = layersOf(next)[0];
  check([added.x, added.y, added.width, added.height]).toEqual([720, 476.5, 480, 127]);
  const nan = S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text", at: { x: Number.NaN, y: 5 } });
  check(layersOf(nan)[0].x).toBe(192);
});

counted("UPDATE_LAYER clamps every field, skips locked and missing layers and merges styles", () => {
  const base = withLayers([layer("a"), layer("b", "shape"), layer("c", "badge"), layer("d", "text", { locked: true })]);
  const next = S.reduceStudio(base, {
    type: "UPDATE_LAYER",
    id: "a",
    patch: { opacity: 2, scale: 0, width: 0.2, height: -5, text: { fontWeight: 650, fontSize: 0, letterSpacing: 99, lineHeight: 0.1, fontFamily: "Oswald", color: "#ABCDEF", align: "center", text: "" }, name: "", from: 500, duration: 1000, x: Number.NaN, rotation: 45 },
  });
  const a = layersOf(next)[0];
  check([a.opacity, a.scale, a.width, a.height, a.rotation, a.from, a.duration]).toEqual([1, 1, 1, 1, 45, 119, 1]);
  check(a.text).toMatchObject({ text: "Text", fontWeight: 700, fontSize: 1, letterSpacing: 40, lineHeight: 0.5, fontFamily: "Oswald", color: "#abcdef", align: "center" });
  check(a.name).toBe("a");
  check([next.dirty, next.undoStack.length]).toEqual([true, 1]);
  check(layersOf(next)[1]).toBe(base.documents.reel.layers[1]);
  check(S.reduceStudio(next, { type: "UPDATE_LAYER", id: "d", patch: { x: 99 } })).toBe(next);
  check(S.reduceStudio(next, { type: "UPDATE_LAYER", id: "ghost", patch: { x: 99 } })).toBe(next);
  check(S.reduceStudio(next, { type: "UPDATE_LAYER", id: "a", patch: { x: a.x, opacity: a.opacity, text: { color: a.text?.color } } })).toBe(next);
  const shaped = layersOf(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "b", patch: { shape: "ellipse", box: { radius: 30, fill: "red", strokeWidth: 500 } } }))[1];
  check(shaped.box).toEqual({ fill: "#86aaff", stroke: null, strokeWidth: S.MAX_STROKE_WIDTH, radius: null });
  check(shaped.shape).toBe("ellipse");
  const backToRect = layersOf(S.reduceStudio(withLayers([shaped]), { type: "UPDATE_LAYER", id: "b", patch: { shape: "rect" } }))[0];
  check([backToRect.shape, backToRect.box?.radius]).toEqual(["rect", null]);
  const unrounded = layersOf(S.reduceStudio(withLayers([layer("r", "shape", { box: { fill: "#86aaff", stroke: null, strokeWidth: 0, radius: 12 } })]), { type: "UPDATE_LAYER", id: "r", patch: { shape: "arrow" } }))[0];
  check([unrounded.shape, unrounded.box?.radius]).toEqual(["arrow", null]);
  const rounded = layersOf(S.reduceStudio(withLayers([backToRect]), { type: "UPDATE_LAYER", id: "b", patch: { box: { radius: 12.6 } } }))[0];
  check(rounded.box?.radius).toBe(12.6);
  const padded = layersOf(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "c", patch: { padding: 500, shadow: { color: "#000000", x: 1, y: 2, blur: 400 } } }))[2];
  check([padded.padding, padded.shadow]).toEqual([S.MAX_PADDING, { color: "#000000", x: 1, y: 2, blur: S.MAX_SHADOW_BLUR }]);
  const textPad = layersOf(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "a", patch: { padding: 10 } }))[0];
  check(textPad.padding).toBeNull();
  const badShadow = S.reduceStudio(base, { type: "UPDATE_LAYER", id: "a", patch: { shadow: { color: "purple", x: 1, y: 2, blur: 3 } } });
  check(layersOf(badShadow)[0].shadow).toBeNull();
  const shrunk = layersOf(S.reduceStudio(withLayers([layer("a", "text", { keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 15, value: 1, easing: "linear" }] } })]), { type: "UPDATE_LAYER", id: "a", patch: { duration: 10 } }))[0];
  check(shrunk.keyframes).toEqual({ x: Array.from({ length: 10 }, (_, f) => ({ frame: f, value: f / 15, easing: "linear" })) });
  const huePatch = { y: [{ frame: 3, value: 2, easing: "spring" }, { frame: 1, value: 1, easing: "bounce" as S.StudioEasing }, { frame: 1, value: 5 } as unknown as S.Keyframe], hue: [] } as unknown as S.StudioKeyframes;
  const replaced = layersOf(S.reduceStudio(withLayers([shrunk]), { type: "UPDATE_LAYER", id: "a", patch: { keyframes: huePatch } }))[0];
  check(replaced.keyframes).toEqual({ y: [{ frame: 1, value: 5, easing: "linear" }, { frame: 3, value: 2, easing: "spring" }] });
  check(S.reduceStudio(withLayers([layer("a", "text", { duration: 30 })]), { type: "UPDATE_LAYER", id: "a", patch: { from: 110, duration: 50 } }).documents.reel.layers[0]).toMatchObject({ from: 110, duration: 10 });
});

counted("editing an animated property writes the keyframe at the playhead", () => {
  const keys = [{ frame: 0, value: 0, easing: "linear" as const }, { frame: 30, value: 300, easing: "easeInOut" as const }];
  const keyed = layer("a", "shape", { duration: 40, keyframes: { x: keys } });
  const comp = REEL;
  const xAt = (state: S.StudioState, frame: number): number | null => S.evalLayerAtFrame(layersOf(state)[0], frame, comp)?.left ?? null;
  const at15 = S.reduceStudio(withLayers([keyed]), { type: "SEEK", frame: 15 });
  const edited = S.reduceStudio(at15, { type: "UPDATE_LAYER", id: "a", patch: { x: 200 } });
  check(layersOf(edited)[0].keyframes.x).toEqual([{ frame: 0, value: 0, easing: "linear" }, { frame: 15, value: 200, easing: "linear" }, { frame: 30, value: 300, easing: "easeInOut" }]);
  check([layersOf(edited)[0].x, xAt(edited, 15), xAt(edited, 30), edited.undoStack.length]).toEqual([200, 200, 300, 1]);
  check(pick(S.reduceStudio(edited, { type: "UNDO" }))).toBe(pick(at15));
  const onKey = S.reduceStudio(S.reduceStudio(edited, { type: "SEEK", frame: 30 }), { type: "UPDATE_LAYER", id: "a", patch: { x: 400 } });
  check([layersOf(onKey)[0].keyframes.x, layersOf(onKey)[0].x, xAt(onKey, 30)]).toEqual([[{ frame: 0, value: 0, easing: "linear" }, { frame: 15, value: 200, easing: "linear" }, { frame: 30, value: 400, easing: "easeInOut" }], 400, 400]);
  const after = layersOf(S.reduceStudio(S.reduceStudio(withLayers([keyed]), { type: "SEEK", frame: 119 }), { type: "UPDATE_LAYER", id: "a", patch: { x: 7 } }))[0];
  check([after.keyframes.x!.at(-1), after.keyframes.x!.length]).toEqual([{ frame: 39, value: 7, easing: "linear" }, 3]);
  check(S.reduceStudio(edited, { type: "UPDATE_LAYER", id: "a", patch: { x: 200 } })).toBe(edited);
  const plain = layersOf(S.reduceStudio(withLayers([layer("p")]), { type: "UPDATE_LAYER", id: "p", patch: { x: 50 } }))[0];
  check([plain.x, plain.keyframes]).toEqual([50, {}]);
  const faded = layersOf(S.reduceStudio(withLayers([layer("o", "shape", { keyframes: { opacity: [{ frame: 0, value: 1, easing: "linear" }] } })]), { type: "UPDATE_LAYER", id: "o", patch: { opacity: 4 } }))[0];
  check([faded.opacity, faded.keyframes.opacity]).toEqual([1, [{ frame: 0, value: 1, easing: "linear" }]]);
  const moved = S.reduceStudio(S.reduceStudio(withLayers([keyed], { selectedIds: ["a"] }), { type: "SEEK", frame: 15 }), { type: "MOVE_SELECTED", dx: 50, dy: 0 });
  check([layersOf(moved)[0].keyframes.x![1], layersOf(moved)[0].x, xAt(moved, 15), xAt(moved, 30)]).toEqual([{ frame: 15, value: 200, easing: "linear" }, 200, 200, 300]);
  check(S.reduceStudio(S.reduceStudio(withLayers([keyed], { selectedIds: ["a"] }), { type: "SEEK", frame: 15 }), { type: "MOVE_SELECTED", dx: 0, dy: 0 }).documents.reel.layers[0].keyframes.x).toEqual(keys);
  const nudged = layersOf(S.reduceStudio(S.reduceStudio(withLayers([keyed], { selectedIds: ["a"] }), { type: "SEEK", frame: 30 }), { type: "NUDGE_SELECTED", dx: 10, dy: 0 }))[0];
  check([nudged.keyframes.x![1], xAt(withLayers([nudged]), 30)]).toEqual([{ frame: 30, value: 310, easing: "easeInOut" }, 310]);
  const resized = layersOf(S.reduceStudio(S.reduceStudio(withLayers([keyed], { selectedIds: ["a"] }), { type: "SEEK", frame: 15 }), { type: "RESIZE_LAYER", id: "a", x: 20, y: 30, width: 100, height: 50 }))[0];
  check([resized.keyframes.x![1], resized.y, resized.keyframes.y, resized.width, resized.height]).toEqual([{ frame: 15, value: 20, easing: "linear" }, 30, undefined, 100, 50]);
  const spun = layer("r", "shape", { duration: 41, keyframes: { rotation: [{ frame: 0, value: 0, easing: "linear" }, { frame: 40, value: 90, easing: "spring" }] } });
  const rotated = layersOf(S.reduceStudio(S.reduceStudio(withLayers([spun]), { type: "SEEK", frame: 20 }), { type: "ROTATE_LAYER", id: "r", rotation: 380 }))[0];
  check([rotated.keyframes.rotation![1], rotated.rotation, S.evalLayerAtFrame(rotated, 20, comp)?.rotation]).toEqual([{ frame: 20, value: 20, easing: "linear" }, 20, 20]);
  const aligned = layersOf(S.reduceStudio(S.reduceStudio(withLayers([keyed], { selectedIds: ["a"] }), { type: "SEEK", frame: 10 }), { type: "ALIGN_SELECTED", edge: "right" }))[0];
  check([aligned.keyframes.x![1], aligned.x]).toEqual([{ frame: 10, value: 1920 - 240, easing: "linear" }, 1680]);
  const helper = S.setAnimated(keyed, "x", 75, 9.6);
  check([helper.x, helper.keyframes.x![1]]).toEqual([75, { frame: 10, value: 75, easing: "linear" }]);
  check([S.setAnimated(layer("p"), "x", 5, 3).x, S.setAnimated(layer("p"), "x", 5, 3).keyframes]).toEqual([5, {}]);
  const full = layer("f", "shape", { duration: 600, keyframes: { x: Array.from({ length: S.MAX_KEYFRAMES }, (_, i) => ({ frame: i, value: i, easing: "linear" as const })) } });
  check(S.setAnimated(full, "x", 9, 550)).toBe(full);
  check(S.setAnimated(full, "x", 9, 30).keyframes.x![30]).toEqual({ frame: 30, value: 9, easing: "linear" });
});

counted("a rect that came back from another shape serialises its square corners, so a reload draws the same box", () => {
  const back = layersOf(S.reduceStudio(S.reduceStudio(S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "shape", shape: "rect" }), { type: "UPDATE_LAYER", id: "layer-1", patch: { shape: "ellipse" } }), { type: "UPDATE_LAYER", id: "layer-1", patch: { shape: "rect" } }))[0];
  check([back.shape, back.box?.radius]).toEqual(["rect", null]);
  const text = S.sidecarText(S.serializeStudioSidecar(withLayers([back])));
  const reloaded = S.parseStudioSidecar(text, fpsOf).reel.layers[0];
  check([S.serializeLayer(back).radius, reloaded.box?.radius, json(S.serializeLayer(reloaded))]).toEqual([0, 0, json(S.serializeLayer(back))]);
  check(S.sidecarText(S.serializeStudioSidecar(withLayers([layer("star", "shape", { shape: "star", box: { fill: "#86aaff", stroke: null, strokeWidth: 0, radius: null } })])))).not.toContain("radius");
});

counted("DELETE_SELECTED removes unlocked selections and clears the selection", () => {
  const base = withLayers([layer("a"), layer("b", "shape", { locked: true }), layer("c")], { selectedIds: ["a", "b"] });
  const next = S.reduceStudio(base, { type: "DELETE_SELECTED" });
  check(layersOf(next).map((item) => item.id)).toEqual(["b", "c"]);
  check([next.selectedIds, next.dirty, next.undoStack[0].layers.length]).toEqual([[], true, 3]);
  const lockedOnly = withLayers([layer("b", "shape", { locked: true })], { selectedIds: ["b"] });
  check(S.reduceStudio(lockedOnly, { type: "DELETE_SELECTED" })).toBe(lockedOnly);
});

counted("DUPLICATE_SELECTED appends renumbered copies and selects only them", () => {
  const base = withLayers([layer("a"), layer("b"), layer("c", "shape", { locked: true })], { selectedIds: ["a", "c"], nextId: 7 });
  const next = S.reduceStudio(base, { type: "DUPLICATE_SELECTED" });
  check(layersOf(next).map((item) => [item.id, item.name, item.x, item.y])).toEqual([["a", "a", 0, 0], ["b", "b", 0, 0], ["c", "c", 0, 0], ["layer-7", "Text 7", 16, 16]]);
  check([next.selectedIds, next.nextId, next.undoStack.length]).toEqual([["layer-7"], 8, 1]);
  check(S.reduceStudio(withLayers([layer("a")]), { type: "DUPLICATE_SELECTED" }).documents.reel.layers).toEqual(withLayers([layer("a")]).documents.reel.layers);
  const lockedOnly = withLayers([layer("c", "shape", { locked: true })], { selectedIds: ["c"] });
  check(S.reduceStudio(lockedOnly, { type: "DUPLICATE_SELECTED" })).toBe(lockedOnly);
  const full = withLayers(Array.from({ length: S.MAX_LAYERS }, (_, i) => layer(`layer-${i + 1}`)), { selectedIds: ["layer-1", "layer-2"] });
  check(S.reduceStudio(full, { type: "DUPLICATE_SELECTED" })).toBe(full);
});

counted("COPY_SELECTED fills the clipboard without undo and PASTE_CLIPBOARD appends new ids", () => {
  const base = withLayers([layer("a"), layer("b", "shape", { locked: true })], { selectedIds: ["a", "b"] });
  const copied = S.reduceStudio(base, { type: "COPY_SELECTED" });
  check(copied.clipboard.map((item) => item.id)).toEqual(["a"]);
  check([copied.dirty, copied.undoStack, copied.selectedIds]).toEqual([false, [], ["a", "b"]]);
  check(copied).not.toBe(base);
  check(S.reduceStudio(copied, { type: "COPY_SELECTED" })).toBe(copied);
  check(S.reduceStudio(base, { type: "PASTE_CLIPBOARD" })).toBe(base);
  const pasted = S.reduceStudio(copied, { type: "PASTE_CLIPBOARD" });
  check(layersOf(pasted).map((item) => [item.id, item.name, item.x])).toEqual([["a", "a", 0], ["b", "b", 0], ["layer-1", "Text 1", 16]]);
  check([pasted.selectedIds, pasted.dirty, pasted.nextId, pasted.undoStack.length]).toEqual([["layer-1"], true, 2, 1]);
  const twice = S.reduceStudio(pasted, { type: "PASTE_CLIPBOARD" });
  check(layersOf(twice).map((item) => [item.id, item.name, item.x])).toEqual([["a", "a", 0], ["b", "b", 0], ["layer-1", "Text 1", 16], ["layer-2", "Text 2", 32]]);
  copied.clipboard[0].name = "mutated";
  check([layersOf(copied)[0].name, layersOf(S.reduceStudio(copied, { type: "PASTE_CLIPBOARD" }))[2].name]).toEqual(["a", "Text 1"]);
  const mixed = withLayers([layer("s", "shape", { name: "Shape 1" }), layer("p", "badge", { name: "Pill" })], { selectedIds: ["s", "p"], nextId: 5 });
  const mixedPasted = layersOf(S.reduceStudio(S.reduceStudio(mixed, { type: "COPY_SELECTED" }), { type: "PASTE_CLIPBOARD" }));
  check(mixedPasted.map((item) => [item.id, item.name])).toEqual([["s", "Shape 1"], ["p", "Pill"], ["layer-5", "Shape 5"], ["layer-6", "Badge 6"]]);
});

counted("pasting or duplicating again stacks each copy 16 px past the last, and copying resets the stack", () => {
  const keyed = layer("a", "shape", { x: 100, y: 50, duration: 60, keyframes: { x: [{ frame: 0, value: 100, easing: "linear" }, { frame: 59, value: 300, easing: "linear" }] } });
  const base = withLayers([keyed], { selectedIds: ["a"] });
  check(base.copies).toBe(0);
  const pasted = S.reduceStudio(S.reduceStudio(base, { type: "COPY_SELECTED" }), { type: "PASTE_CLIPBOARD" });
  const twice = S.reduceStudio(pasted, { type: "PASTE_CLIPBOARD" });
  check(layersOf(twice).map((item) => [item.id, item.x, item.y, item.keyframes.x?.[0].value, item.keyframes.x?.[1].value])).toEqual([
    ["a", 100, 50, 100, 300],
    ["layer-1", 116, 66, 116, 316],
    ["layer-2", 132, 82, 132, 332],
  ]);
  check([pasted.copies, twice.copies]).toEqual([1, 2]);
  expectClose((S.evalLayerAtFrame(layersOf(twice)[1], 30, REEL)?.left ?? Number.NaN) - (S.evalLayerAtFrame(layersOf(twice)[0], 30, REEL)?.left ?? Number.NaN), 16, "the first paste draws 16 px right at 30");
  expectClose((S.evalLayerAtFrame(layersOf(twice)[2], 30, REEL)?.left ?? Number.NaN) - (S.evalLayerAtFrame(layersOf(twice)[0], 30, REEL)?.left ?? Number.NaN), 32, "the second paste draws 32 px right at 30");
  const recopied = S.reduceStudio(S.reduceStudio(twice, { type: "SELECT_LAYER", id: "a" }), { type: "COPY_SELECTED" });
  check(recopied.copies).toBe(0);
  const third = layersOf(S.reduceStudio(recopied, { type: "PASTE_CLIPBOARD" }));
  check([third[3].id, third[3].x, third[3].y]).toEqual(["layer-3", 116, 66]);
  const undone = S.reduceStudio(S.reduceStudio(S.reduceStudio(base, { type: "COPY_SELECTED" }), { type: "PASTE_CLIPBOARD" }), { type: "UNDO" });
  check([undone.copies, layersOf(undone).length]).toEqual([1, 1]);
  check(S.reduceStudio(undone, { type: "COPY_SELECTED" }).copies).toBe(0);
  const once = S.reduceStudio(base, { type: "DUPLICATE_SELECTED" });
  const twiceDup = S.reduceStudio(S.reduceStudio(once, { type: "SELECT_LAYER", id: "a" }), { type: "DUPLICATE_SELECTED" });
  check(layersOf(twiceDup).map((item) => [item.id, item.x, item.y])).toEqual([["a", 100, 50], ["layer-1", 116, 66], ["layer-2", 132, 82]]);
  const copyOfCopy = layersOf(S.reduceStudio(once, { type: "DUPLICATE_SELECTED" }))[2];
  check([copyOfCopy.id, copyOfCopy.x, copyOfCopy.y]).toEqual(["layer-2", 148, 98]);
  const loaded = S.reduceStudio({ ...twice, copies: 3 }, { type: "LOAD_SIDECAR", json: FIXTURE });
  check(loaded.copies).toBe(0);
  check(S.reduceStudio({ ...twice, copies: 3 }, { type: "SEEK", frame: 4 }).copies).toBe(3);
  check(S.reduceStudio(twice, { type: "COPY_SELECTED" }).copies).toBe(0);
  const copiedOnce = S.reduceStudio(base, { type: "COPY_SELECTED" });
  check(S.reduceStudio(copiedOnce, { type: "COPY_SELECTED" })).toBe(copiedOnce);
  const pastedEmpty = S.reduceStudio(twice, { type: "DELETE_SELECTED" });
  const afterDelete = S.reduceStudio(pastedEmpty, { type: "PASTE_CLIPBOARD" });
  check([layersOf(pastedEmpty).map((item) => item.id), afterDelete.copies, layersOf(afterDelete)[2]]).toEqual([["a", "layer-1"], 3, { ...layersOf(afterDelete)[2], id: "layer-3", x: 148, y: 98 }]);
});

counted("SELECT_LAYER, TOGGLE_SELECT_LAYER and CLEAR_SELECTION manage the selection without undo", () => {
  const base = withLayers([layer("a"), layer("b")]);
  const one = S.reduceStudio(base, { type: "SELECT_LAYER", id: "b" });
  check([one.selectedIds, one.dirty, one.undoStack]).toEqual([["b"], false, []]);
  check(S.reduceStudio(one, { type: "SELECT_LAYER", id: "b" })).toBe(one);
  const extended = S.reduceStudio(one, { type: "SELECT_LAYER", id: "a", extend: true });
  check(extended.selectedIds).toEqual(["b", "a"]);
  const toggled = S.reduceStudio(extended, { type: "TOGGLE_SELECT_LAYER", id: "b" });
  check(toggled.selectedIds).toEqual(["a"]);
  check(S.reduceStudio(toggled, { type: "TOGGLE_SELECT_LAYER", id: "a" }).selectedIds).toEqual([]);
  check(S.reduceStudio(toggled, { type: "CLEAR_SELECTION" }).selectedIds).toEqual([]);
  check(S.reduceStudio(toggled, { type: "SELECT_LAYER", id: "ghost" })).toBe(toggled);
  check(S.reduceStudio(toggled, { type: "TOGGLE_SELECT_LAYER", id: "ghost" })).toBe(toggled);
  const empty = S.reduceStudio(toggled, { type: "CLEAR_SELECTION" });
  check(S.reduceStudio(empty, { type: "CLEAR_SELECTION" })).toBe(empty);
});

counted("MOVE_SELECTED and NUDGE_SELECTED move every selected unlocked layer", () => {
  const base = withLayers([layer("a"), layer("b", "shape", { locked: true }), layer("c")], { selectedIds: ["a", "b"] });
  const moved = S.reduceStudio(base, { type: "MOVE_SELECTED", dx: 12, dy: -3 });
  check(layersOf(moved).map((item) => [item.x, item.y])).toEqual([[12, -3], [0, 0], [0, 0]]);
  check([moved.dirty, moved.undoStack.length]).toEqual([true, 1]);
  check(S.reduceStudio(moved, { type: "MOVE_SELECTED", dx: 0, dy: 0 })).toBe(moved);
  check(S.reduceStudio(moved, { type: "MOVE_SELECTED", dx: Number.NaN, dy: 1 })).toBe(moved);
  check(S.reduceStudio(moved, { type: "MOVE_SELECTED", dx: Number.POSITIVE_INFINITY, dy: 1 })).toBe(moved);
  const nudged = S.reduceStudio(base, { type: "NUDGE_SELECTED", dx: S.NUDGE_BIG, dy: 0 });
  check(layersOf(nudged)[0].x).toBe(10);
  check(S.NUDGE).toBe(1);
  check(S.reduceStudio(withLayers([layer("a")]), { type: "MOVE_SELECTED", dx: 1, dy: 1 }).dirty).toBe(false);
});

counted("ALIGN_SELECTED aligns one layer to the stage and several to their box", () => {
  const a = layer("a", "text", { x: 10, y: 10, width: 100, height: 50 });
  const b = layer("b", "shape", { x: 300, y: 200, width: 50, height: 30 });
  const single = (edge: S.StudioAlignEdge): S.StudioLayer => layersOf(S.reduceStudio(withLayers([a], { selectedIds: ["a"] }), { type: "ALIGN_SELECTED", edge }))[0];
  check([single("left").x, single("centerH").x, single("right").x]).toEqual([0, 910, 1820]);
  check([single("top").y, single("centerV").y, single("bottom").y]).toEqual([0, 515, 1030]);
  const both = withLayers([a, b], { selectedIds: ["a", "b"] });
  const pair = (edge: S.StudioAlignEdge): number[] => layersOf(S.reduceStudio(both, { type: "ALIGN_SELECTED", edge })).flatMap((item) => [item.x, item.y]);
  check(pair("left")).toEqual([10, 10, 10, 200]);
  check(pair("right")).toEqual([250, 10, 300, 200]);
  check(pair("centerH")).toEqual([130, 10, 155, 200]);
  check(pair("top")).toEqual([10, 10, 300, 10]);
  check(pair("bottom")).toEqual([10, 180, 300, 200]);
  check(pair("centerV")).toEqual([10, 95, 300, 105]);
  const unselected = withLayers([a, b]);
  check(S.reduceStudio(unselected, { type: "ALIGN_SELECTED", edge: "left" })).toBe(unselected);
  const locked = withLayers([a, b], { selectedIds: ["a", "b"] });
  locked.documents.reel.layers[1].locked = true;
  check(layersOf(S.reduceStudio(locked, { type: "ALIGN_SELECTED", edge: "left" }))[1].x).toBe(300);
});

counted("RESIZE_LAYER clamps to one and ROTATE_LAYER normalises to (-360, 360]", () => {
  const base = withLayers([layer("a"), layer("b", "shape", { locked: true })]);
  const resized = S.reduceStudio(base, { type: "RESIZE_LAYER", id: "a", x: 5, y: 6, width: 0, height: -2 });
  check(layersOf(resized)[0]).toMatchObject({ x: 5, y: 6, width: 1, height: 1 });
  check(S.reduceStudio(resized, { type: "RESIZE_LAYER", id: "b", x: 5, y: 6, width: 10, height: 10 })).toBe(resized);
  check(S.reduceStudio(resized, { type: "RESIZE_LAYER", id: "a", x: Number.NaN, y: 6, width: 10, height: 10 })).toBe(resized);
  check(S.reduceStudio(resized, { type: "RESIZE_LAYER", id: "a", x: 5, y: 6, width: 1, height: 1 })).toBe(resized);
  for (const [rotation, expected] of [[0, 0], [361, 1], [-361, -1], [360, 0], [-360, 0], [720, 0], [-90, -90], [45.5, 45.5], [270, -90]] as const) {
    check(layersOf(S.reduceStudio(base, { type: "ROTATE_LAYER", id: "a", rotation }))[0].rotation).toBe(expected);
  }
  const turned = withLayers([layer("r", "shape", { duration: 40, keyframes: { rotation: [{ frame: 0, value: 350, easing: "linear" }] } })], { frame: 10, selectedIds: ["r"] });
  const spun = layersOf(S.reduceStudio(turned, { type: "ROTATE_LAYER", id: "r", rotation: 10 }));
  check([spun[0].keyframes.rotation, S.evalLayerAtFrame(spun[0], 5, REEL)?.rotation]).toEqual([[{ frame: 0, value: 350, easing: "linear" }, { frame: 10, value: 370, easing: "linear" }], 360]);
  check(S.reduceStudio(base, { type: "ROTATE_LAYER", id: "b", rotation: 10 })).toBe(base);
});

counted("REORDER_LAYER moves one step, to the front or the back and stops at the bounds", () => {
  const base = withLayers([layer("a"), layer("b"), layer("c")]);
  const ids = (state: S.StudioState): string[] => layersOf(state).map((item) => item.id);
  check(ids(S.reduceStudio(base, { type: "REORDER_LAYER", id: "a", dir: "up" }))).toEqual(["b", "a", "c"]);
  check(ids(S.reduceStudio(base, { type: "REORDER_LAYER", id: "b", dir: "down" }))).toEqual(["b", "a", "c"]);
  check(ids(S.reduceStudio(base, { type: "REORDER_LAYER", id: "a", dir: "front" }))).toEqual(["b", "c", "a"]);
  check(ids(S.reduceStudio(base, { type: "REORDER_LAYER", id: "c", dir: "back" }))).toEqual(["c", "a", "b"]);
  check(S.reduceStudio(base, { type: "REORDER_LAYER", id: "c", dir: "up" })).toBe(base);
  check(S.reduceStudio(base, { type: "REORDER_LAYER", id: "a", dir: "down" })).toBe(base);
  check(S.reduceStudio(base, { type: "REORDER_LAYER", id: "c", dir: "front" })).toBe(base);
  check(S.reduceStudio(base, { type: "REORDER_LAYER", id: "ghost", dir: "up" })).toBe(base);
  const locked = withLayers([layer("a"), layer("b", "shape", { locked: true })]);
  check(S.reduceStudio(locked, { type: "REORDER_LAYER", id: "b", dir: "up" })).toBe(locked);
});

counted("TOGGLE_VISIBLE and TOGGLE_LOCK work on any layer and are undoable", () => {
  const base = withLayers([layer("a"), layer("b", "shape", { locked: true })]);
  const hidden = S.reduceStudio(base, { type: "TOGGLE_VISIBLE", id: "a" });
  check([layersOf(hidden)[0].visible, layersOf(hidden)[1].visible, hidden.undoStack.length]).toEqual([false, true, 1]);
  check(layersOf(S.reduceStudio(hidden, { type: "TOGGLE_VISIBLE", id: "a" }))[0].visible).toBe(true);
  const unlocked = S.reduceStudio(hidden, { type: "TOGGLE_LOCK", id: "b" });
  check([layersOf(unlocked)[1].locked, layersOf(unlocked)[0].visible]).toEqual([false, false]);
  check(layersOf(S.reduceStudio(unlocked, { type: "TOGGLE_LOCK", id: "b" }))[1].locked).toBe(true);
  check(S.reduceStudio(base, { type: "TOGGLE_VISIBLE", id: "ghost" })).toBe(base);
  check(S.reduceStudio(base, { type: "TOGGLE_LOCK", id: "ghost" })).toBe(base);
  check(S.reduceStudio(S.reduceStudio(base, { type: "TOGGLE_VISIBLE", id: "a" }), { type: "UPDATE_LAYER", id: "a", patch: { visible: true } }).documents.reel.layers[0].visible).toBe(true);
  check(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "b", patch: { visible: false } })).toBe(base);
});

counted("ADD_LAYER at a click centres a compact box on the click and keeps it on stage", () => {
  const text = S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text", at: { x: 300, y: 200 } });
  const placed = layersOf(text)[0];
  const fontSize = Math.round(1080 / 11);
  check(placed.width).toBe(Math.min(1920 * 0.5, 480));
  check(placed.height).toBe(Math.round(fontSize * 1.3));
  check([placed.x, placed.y]).toEqual([300 - placed.width / 2, 200 - placed.height / 2]);
  check(placed.text?.align).toBe("center");
  const corner = layersOf(S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text", at: { x: 10, y: 10 } }))[0];
  check([corner.x, corner.y]).toEqual([0, 0]);
  const far = layersOf(S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text", at: { x: 1900, y: 1070 } }))[0];
  check(far.x + far.width).toBeLessThanOrEqual(1920);
  check(far.y + far.height).toBeLessThanOrEqual(1080);
  const badge = layersOf(S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "badge", at: { x: 960, y: 540 } }))[0];
  check([badge.width, badge.height, badge.x, badge.y]).toEqual([180, 40, 870, 520]);
  const shape = layersOf(S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "shape", shape: "star", at: { x: 100, y: 540 } }))[0];
  check([shape.width, shape.height, shape.x, shape.y]).toEqual([240, 240, 0, 420]);
  const untouched = layersOf(S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text" }))[0];
  check([untouched.x, untouched.width, untouched.text?.align]).toEqual([192, 1536, "left"]);
});

counted("editing an animated property writes the keyframe at the playhead", () => {
  const source = layer("a", "text", { duration: 60, keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 30, value: 300, easing: "linear" }] } });
  const base = withLayers([source]);
  const between = S.reduceStudio(S.reduceStudio(base, { type: "SEEK", frame: 15 }), { type: "UPDATE_LAYER", id: "a", patch: { x: 200 } });
  check(between).not.toBe(base);
  check(layersOf(between)[0].keyframes.x).toEqual([{ frame: 0, value: 0, easing: "linear" }, { frame: 15, value: 200, easing: "linear" }, { frame: 30, value: 300, easing: "linear" }]);
  check(layersOf(between)[0].x).toBe(200);
  const onKey = S.reduceStudio(S.reduceStudio(base, { type: "SEEK", frame: 30 }), { type: "UPDATE_LAYER", id: "a", patch: { x: 400 } });
  check(layersOf(onKey)[0].keyframes.x).toEqual([{ frame: 0, value: 0, easing: "linear" }, { frame: 30, value: 400, easing: "linear" }]);
  const plain = layer("b", "text");
  const moved = S.reduceStudio(withLayers([plain]), { type: "UPDATE_LAYER", id: "b", patch: { x: 77 } });
  check([layersOf(moved)[0].x, layersOf(moved)[0].keyframes]).toEqual([77, {}]);
  const dragged = S.reduceStudio(withLayers([source], { frame: 15, selectedIds: ["a"] }), { type: "MOVE_SELECTED", dx: 10, dy: 0 });
  check([S.evalLayerAtFrame(layersOf(dragged)[0], 15, REEL)?.left, layersOf(dragged)[0].keyframes.x?.[1]]).toEqual([160, { frame: 15, value: 160, easing: "linear" }]);
  check(S.evalLayerAtFrame(layersOf(dragged)[0], 30, REEL)?.left).toBe(300);
  const nudged = S.reduceStudio(withLayers([source], { frame: 15, selectedIds: ["a"] }), { type: "NUDGE_SELECTED", dx: 0, dy: 5 });
  check([layersOf(nudged)[0].y, layersOf(nudged)[0].keyframes.y]).toEqual([5, undefined]);
  const nudgedX = S.reduceStudio(withLayers([source], { frame: 15, selectedIds: ["a"] }), { type: "NUDGE_SELECTED", dx: 1, dy: 0 });
  check(layersOf(nudgedX)[0].keyframes.x?.[1]).toEqual({ frame: 15, value: 151, easing: "linear" });
  const resized = S.reduceStudio(withLayers([source], { frame: 0 }), { type: "RESIZE_LAYER", id: "a", x: 50, y: 0, width: 100, height: 20 });
  check([layersOf(resized)[0].keyframes.x?.[0].value, layersOf(resized)[0].width]).toEqual([50, 100]);
  const rotated = S.reduceStudio(withLayers([source], { frame: 20 }), { type: "ROTATE_LAYER", id: "a", rotation: 45 });
  check([layersOf(rotated)[0].rotation, layersOf(rotated)[0].keyframes.rotation]).toEqual([45, undefined]);
  const aligned = S.reduceStudio(withLayers([source, layer("b", "text", { x: 500, duration: 60 })], { frame: 15, selectedIds: ["a", "b"] }), { type: "ALIGN_SELECTED", edge: "right" });
  check(layersOf(aligned).map((item) => item.keyframes.x?.map((keyframe) => keyframe.frame))).toEqual([[0, 15, 30], undefined]);
  check(S.evalLayerAtFrame(layersOf(aligned)[0], 15, REEL)?.left).toBe(500);
});

counted("split and trim resample eased keyframes exactly at every frame", () => {
  const source = layer("a", "text", {
    duration: 60,
    keyframes: { x: [{ frame: 0, value: 100, easing: "easeInOut" }, { frame: 59, value: 500, easing: "linear" }] },
  });
  const base = withLayers([source]);
  const before = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(base)[0], frame, REEL)?.left;
  const split = S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "a", frame: 30 });
  const [left, right] = [layersOf(split)[0], layersOf(split)[1]];
  check([left.duration, right.duration]).toEqual([30, 30]);
  for (let frame = 0; frame < 30; frame++) expectClose(S.evalLayerAtFrame(left, frame, REEL)?.left ?? Number.NaN, before(frame) ?? Number.NaN, `left ${frame}`);
  for (let frame = 30; frame < 60; frame++) expectClose(S.evalLayerAtFrame(right, frame, REEL)?.left ?? Number.NaN, before(frame) ?? Number.NaN, `right ${frame}`);
  const trimStart = S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "a", from: 15 });
  for (let frame = 15; frame < 60; frame++) expectClose(S.evalLayerAtFrame(layersOf(trimStart)[0], frame, REEL)?.left ?? Number.NaN, before(frame) ?? Number.NaN, `trim start ${frame}`);
  const trimEnd = S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 45 });
  for (let frame = 0; frame < 45; frame++) expectClose(S.evalLayerAtFrame(layersOf(trimEnd)[0], frame, REEL)?.left ?? Number.NaN, before(frame) ?? Number.NaN, `trim end ${frame}`);
  const long = withLayers([layer("b", "text", { duration: 1200, keyframes: { x: [{ frame: 0, value: 0, easing: "easeOut" }, { frame: 1199, value: 400, easing: "linear" }] } })]);
  const cutLong = S.reduceStudio(long, { type: "SPLIT_CLIP_AT", id: "b", frame: 600 });
  check([layersOf(cutLong)[0].keyframes.x?.length, layersOf(cutLong)[1].keyframes.x?.length]).toEqual([2, 2]);
  check(layersOf(cutLong)[0].keyframes.x?.length).toBeLessThanOrEqual(S.MAX_KEYFRAMES);
  expectClose(S.evalLayerAtFrame(layersOf(cutLong)[1], 600, REEL)?.left ?? Number.NaN, S.evalLayerAtFrame(layersOf(long)[0], 600, REEL)?.left ?? Number.NaN, "a segment too long to resample is still continuous at the cut");
});

counted("a split inside a transition window bakes the transition into keyframes", () => {
  const fade = layer("a", "text", { duration: 20, transitionIn: { kind: "fade", duration: 12, easing: "easeOut" } });
  const base = withLayers([fade]);
  const opacityBefore = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(base)[0], frame, REEL)?.opacity;
  const split = S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "a", frame: 6 });
  const [left, right] = [layersOf(split)[0], layersOf(split)[1]];
  check([left.transitionIn, right.transitionIn]).toEqual([null, null]);
  for (const frame of [1, 2, 3, 4, 5]) {
    const original = S.evalLayerAtFrame(layersOf(base)[0], frame, REEL);
    const baked = S.evalLayerAtFrame(left, frame, REEL);
    if (original === null || baked === null) check(original).toBe(baked);
    else expectClose(baked.opacity, original.opacity, `fade left ${frame}`);
  }
  check([S.evalLayerAtFrame(layersOf(base)[0], 0, REEL), S.evalLayerAtFrame(left, 0, REEL)]).toEqual([null, null]);
  expectClose(right.keyframes.opacity?.[0]?.value ?? Number.NaN, opacityBefore(6) ?? Number.NaN, "the right piece starts at the original frame-6 opacity");
  expectClose(S.evalLayerAtFrame(right, 6, REEL)?.opacity ?? Number.NaN, opacityBefore(6) ?? Number.NaN, "the right piece at the cut");
  expectClose(S.evalLayerAtFrame(right, 11, REEL)?.opacity ?? Number.NaN, opacityBefore(11) ?? Number.NaN, "the right piece at the end of the window");
  const slide = layer("b", "text", { duration: 20, transitionIn: { kind: "slideUp", duration: 12, easing: "easeOut" } });
  const slideSplit = S.reduceStudio(withLayers([slide]), { type: "SPLIT_CLIP_AT", id: "b", frame: 6 });
  const slideLeft = layersOf(slideSplit)[0];
  const slideBase = withLayers([slide]);
  for (const frame of [0, 2, 4]) {
    const original = S.evalLayerAtFrame(layersOf(slideBase)[0], frame, REEL);
    const baked = S.evalLayerAtFrame(slideLeft, frame, REEL);
    if (original === null || baked === null) {
      check(original).toBe(baked);
      continue;
    }
    expectClose(baked.top, original.top, `slide left top ${frame}`);
    expectClose(baked.opacity, original.opacity, `slide left opacity ${frame}`);
  }
  const wipe = layer("c", "text", { duration: 20, transitionIn: { kind: "wipe", duration: 12, easing: "easeOut" } });
  const wipeSplit = S.reduceStudio(withLayers([wipe]), { type: "SPLIT_CLIP_AT", id: "c", frame: 6 });
  check([layersOf(wipeSplit)[0].transitionIn?.kind, layersOf(wipeSplit)[0].keyframes.opacity]).toEqual(["wipe", undefined]);
});

counted("a baked transition settles at its last frame, and a long bakeable transition is baked with at most MAX_KEYFRAMES samples", () => {
  const fade = layer("a", "text", { duration: 60, transitionIn: { kind: "fade", duration: 20, easing: "linear" } });
  const base = withLayers([fade]);
  const opacityBefore = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(base)[0], frame, REEL)?.opacity;
  const split = S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "a", frame: 10 });
  const right = layersOf(split)[1];
  for (const frame of [10, 15, 19, 20, 21, 59]) expectClose(S.evalLayerAtFrame(right, frame, REEL)?.opacity ?? Number.NaN, opacityBefore(frame) ?? Number.NaN, `fade right ${frame}`);
  const trimmed = layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "a", from: 10 }))[0];
  for (const frame of [10, 19, 20, 59]) expectClose(S.evalLayerAtFrame(trimmed, frame, REEL)?.opacity ?? Number.NaN, opacityBefore(frame) ?? Number.NaN, `fade trimmed ${frame}`);
  const slide = layer("b", "text", { duration: 60, transitionIn: { kind: "slideUp", duration: 20, easing: "easeOut" } });
  const slideBase = withLayers([slide]);
  const slideTrimmed = layersOf(S.reduceStudio(slideBase, { type: "TRIM_CLIP_START", id: "b", from: 10 }))[0];
  for (const frame of [10, 19, 20, 59]) expectClose(S.evalLayerAtFrame(slideTrimmed, frame, REEL)?.top ?? Number.NaN, S.evalLayerAtFrame(layersOf(slideBase)[0], frame, REEL)?.top ?? Number.NaN, `slide trimmed ${frame}`);
  const long = layer("c", "text", { duration: 200, transitionIn: { kind: "fade", duration: 100, easing: "linear" } });
  const longBase = withLayers([long]);
  const longTrimmed = layersOf(S.reduceStudio(longBase, { type: "TRIM_CLIP_START", id: "c", from: 20 }))[0];
  check([longTrimmed.transitionIn, (longTrimmed.keyframes.opacity?.length ?? 0) <= S.MAX_KEYFRAMES]).toEqual([null, true]);
  for (const frame of [20, 70, 119, 120, 199]) expectClose(S.evalLayerAtFrame(longTrimmed, frame, REEL)?.opacity ?? Number.NaN, S.evalLayerAtFrame(layersOf(longBase)[0], frame, REEL)?.opacity ?? Number.NaN, `long fade ${frame}`);
});

counted("a trim that shortens a clip below its transition window bakes the transition instead of re-timing it", () => {
  const fadeIn = layer("a", "shape", { duration: 20, transitionIn: { kind: "fade", duration: 12, easing: "easeOut" } });
  const base = withLayers([fadeIn]);
  const opacityBefore = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(base)[0], frame, REEL)?.opacity;
  const trimmed = layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 5 }))[0];
  check([trimmed.duration, trimmed.transitionIn]).toEqual([5, null]);
  for (const frame of [1, 2, 4]) expectClose(S.evalLayerAtFrame(trimmed, frame, REEL)?.opacity ?? Number.NaN, opacityBefore(frame) ?? Number.NaN, `fade-in trimmed ${frame}`);
  expectClose(S.evalLayerAtFrame(trimmed, 2, REEL)?.opacity ?? Number.NaN, 1 - (1 - 2 / 12) ** 3, "fade-in trimmed to 5 keeps opacity 0.421 at frame 2");
  const kept = layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 12 }))[0];
  check([kept.duration, kept.transitionIn, kept.keyframes]).toEqual([12, { kind: "fade", duration: 12, easing: "easeOut" }, {}]);
  for (const frame of [1, 2, 4, 11]) expectClose(S.evalLayerAtFrame(kept, frame, REEL)?.opacity ?? Number.NaN, opacityBefore(frame) ?? Number.NaN, `fade-in kept ${frame}`);
  const fadeOut = layer("b", "shape", { duration: 60, transitionOut: { kind: "fade", duration: 20, easing: "linear" } });
  const outBase = withLayers([fadeOut]);
  const outBefore = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(outBase)[0], frame, REEL)?.opacity;
  const startTrimmed = layersOf(S.reduceStudio(outBase, { type: "TRIM_CLIP_START", id: "b", from: 50 }))[0];
  check([startTrimmed.from, startTrimmed.duration, startTrimmed.transitionOut]).toEqual([50, 10, null]);
  for (const frame of [50, 55, 59]) expectClose(S.evalLayerAtFrame(startTrimmed, frame, REEL)?.opacity ?? Number.NaN, outBefore(frame) ?? Number.NaN, `fade-out trimmed ${frame}`);
  check([S.evalLayerAtFrame(startTrimmed, 55, REEL)?.opacity, S.evalLayerAtFrame(startTrimmed, 59, REEL)?.opacity]).toEqual([0.25, 0.050000000000000044]);
  const startKept = layersOf(S.reduceStudio(outBase, { type: "TRIM_CLIP_START", id: "b", from: 30 }))[0];
  check([startKept.duration, startKept.transitionOut, startKept.keyframes]).toEqual([30, { kind: "fade", duration: 20, easing: "linear" }, {}]);
  for (const frame of [30, 50, 55, 59]) expectClose(S.evalLayerAtFrame(startKept, frame, REEL)?.opacity ?? Number.NaN, outBefore(frame) ?? Number.NaN, `fade-out kept ${frame}`);
  const slid = layer("c", "shape", { duration: 30, transitionIn: { kind: "slideUp", duration: 20, easing: "easeOut" } });
  const slideBase = withLayers([slid]);
  const slideTrimmed = layersOf(S.reduceStudio(slideBase, { type: "TRIM_CLIP_END", id: "c", end: 8 }))[0];
  check([slideTrimmed.transitionIn, Object.keys(slideTrimmed.keyframes).sort()]).toEqual([null, ["opacity", "y"]]);
  for (const frame of [0, 3, 7]) {
    const original = S.evalLayerAtFrame(layersOf(slideBase)[0], frame, REEL);
    const baked = S.evalLayerAtFrame(slideTrimmed, frame, REEL);
    if (original === null || baked === null) {
      check(original).toBe(baked);
      continue;
    }
    expectClose(baked.top, original.top, `slide trimmed top ${frame}`);
    expectClose(baked.opacity, original.opacity, `slide trimmed opacity ${frame}`);
  }
  const popped = layer("p", "shape", { duration: 12, scale: 2, transitionOut: { kind: "scalePop", duration: 8, easing: "spring" } });
  const popTrimmed = layersOf(S.reduceStudio(withLayers([popped]), { type: "TRIM_CLIP_START", id: "p", from: 5 }))[0];
  check([popTrimmed.duration, popTrimmed.transitionOut, Object.keys(popTrimmed.keyframes).sort()]).toEqual([7, null, ["opacity", "scale"]]);
  const popBase = withLayers([popped]);
  for (let frame = 5; frame < 12; frame++) {
    const original = S.evalLayerAtFrame(layersOf(popBase)[0], frame, REEL);
    const baked = S.evalLayerAtFrame(popTrimmed, frame, REEL);
    if (original === null || original.opacity <= 0) {
      check(baked === null || baked.opacity <= 0).toBe(true);
      continue;
    }
    expectClose(baked?.scale ?? Number.NaN, original.scale, `pop trimmed scale ${frame}`);
  }
  check(popTrimmed.keyframes.scale?.every((keyframe) => keyframe.value > 0)).toBe(true);
  check(S.parseStudioSidecar(S.sidecarText(S.serializeStudioSidecar(withLayers([popTrimmed]))), fpsOf).reel.layers[0].keyframes.scale).toEqual(popTrimmed.keyframes.scale);
});

counted("duplicate and paste offset a keyframed copy by 16 px at every frame", () => {
  const keyed = layer("a", "shape", { duration: 60, keyframes: { x: [{ frame: 0, value: 100, easing: "linear" }, { frame: 59, value: 700, easing: "linear" }] } });
  const base = withLayers([keyed], { selectedIds: ["a"] });
  const copy = layersOf(S.reduceStudio(base, { type: "DUPLICATE_SELECTED" }))[1];
  for (const frame of [0, 30, 59]) {
    const original = S.evalLayerAtFrame(layersOf(base)[0], frame, REEL)?.left ?? Number.NaN;
    expectClose((S.evalLayerAtFrame(copy, frame, REEL)?.left ?? Number.NaN) - original, 16, `duplicate at ${frame}`);
  }
  const pasted = layersOf(S.reduceStudio(S.reduceStudio(base, { type: "COPY_SELECTED" }), { type: "PASTE_CLIPBOARD" }))[1];
  expectClose((S.evalLayerAtFrame(pasted, 30, REEL)?.left ?? Number.NaN) - (S.evalLayerAtFrame(layersOf(base)[0], 30, REEL)?.left ?? Number.NaN), 16, "paste at 30");
});

counted("the Start and Duration fields bake a transition the shorter clip would re-time, and keep keyframes local to the clip", () => {
  const fade = layer("a", "shape", { duration: 60, transitionIn: { kind: "fade", duration: 12, easing: "easeOut" } });
  const base = withLayers([fade]);
  const before = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(base)[0], frame, REEL)?.opacity;
  const shorter = layersOf(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "a", patch: { duration: 5 } }))[0];
  check(shorter.transitionIn).toBeNull();
  for (const frame of [0, 2, 4]) expectClose(S.evalLayerAtFrame(shorter, frame, REEL)?.opacity ?? 0, before(frame) ?? 0, `shorter ${frame}`);
  const kept = layersOf(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "a", patch: { duration: 12 } }))[0];
  check(kept.transitionIn).toEqual({ kind: "fade", duration: 12, easing: "easeOut" });
  const out = layer("b", "shape", { duration: 60, transitionOut: { kind: "fade", duration: 20, easing: "linear" } });
  const outBase = withLayers([out]);
  const outBefore = (frame: number): number | undefined => S.evalLayerAtFrame(layersOf(outBase)[0], frame, REEL)?.opacity ?? 0;
  const late = layersOf(S.reduceStudio(outBase, { type: "UPDATE_LAYER", id: "b", patch: { duration: 50 } }))[0];
  check(late.transitionOut).toBeNull();
  for (const frame of [0, 40, 45, 49]) expectClose(S.evalLayerAtFrame(late, frame, REEL)?.opacity ?? 0, outBefore(frame), `late ${frame}`);
  const early = layersOf(S.reduceStudio(outBase, { type: "UPDATE_LAYER", id: "b", patch: { duration: 10 } }))[0];
  check([early.transitionOut, S.evalLayerAtFrame(early, 9, REEL)?.opacity]).toEqual([null, 1]);
  const keyed = layer("c", "text", { duration: 60, keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 30, value: 300, easing: "linear" }] } });
  const moved = layersOf(S.reduceStudio(withLayers([keyed]), { type: "UPDATE_LAYER", id: "c", patch: { from: 20 } }))[0];
  check([moved.from, moved.duration, moved.keyframes.x]).toEqual([20, 60, keyed.keyframes.x]);
});

counted("align reads the drawn box of a scaled or keyframed layer", () => {
  const scaled = layer("a", "shape", { x: 1080, width: 240, height: 240, scale: 0.5 });
  const other = layer("b", "shape", { x: 280, width: 240, height: 240 });
  const base = withLayers([scaled, other], { selectedIds: ["a", "b"] });
  const aligned = layersOf(S.reduceStudio(base, { type: "ALIGN_SELECTED", edge: "right" }));
  check([aligned[0].x, aligned[1].x]).toEqual([1080, 1020]);
  const drawnRight = (item: S.StudioLayer): number => {
    const placed = S.evalLayerAtFrame(item, 0, REEL);
    return placed === null ? Number.NaN : placed.left + placed.width / 2 + (placed.width * placed.scale) / 2;
  };
  check([drawnRight(aligned[0]), drawnRight(aligned[1])]).toEqual([1260, 1260]);
  const keyedA = layer("k", "shape", { x: 480, width: 240, height: 240, duration: 60, keyframes: { x: [{ frame: 0, value: 480, easing: "linear" }, { frame: 30, value: 500, easing: "linear" }] } });
  const keyedB = layer("q", "shape", { x: 880, width: 240, height: 240, duration: 60 });
  const left = layersOf(S.reduceStudio(withLayers([keyedA, keyedB], { frame: 30, selectedIds: ["k", "q"] }), { type: "ALIGN_SELECTED", edge: "left" }));
  check([S.evalLayerAtFrame(left[0], 30, REEL)?.left, left[1].x, left[0].keyframes.x?.[1]?.value]).toEqual([500, 500, 500]);
});

counted("in and out points are remembered per composition and restored on the way back", () => {
  const marked = S.reduceStudio(S.reduceStudio(withLayers([], { frame: 100 }), { type: "SET_IN" }), { type: "SET_OUT" });
  check([marked.inFrame, marked.outFrame]).toEqual([100, 100]);
  const onStill = S.reduceStudio(marked, { type: "SWITCH_COMP", id: "still" });
  check([onStill.inFrame, onStill.outFrame, onStill.marksByComp.reel]).toEqual([59, 59, { in: 100, out: 100 }]);
  const back = S.reduceStudio(S.reduceStudio(onStill, { type: "SET_IN" }), { type: "SWITCH_COMP", id: "reel" });
  check([back.inFrame, back.outFrame, back.marksByComp.still]).toEqual([100, 100, { in: 59, out: 59 }]);
  const again = S.reduceStudio(back, { type: "SWITCH_COMP", id: "still" });
  check([again.inFrame, again.outFrame]).toEqual([59, 59]);
  const cleared = S.reduceStudio(S.reduceStudio(marked, { type: "CLEAR_MARKS" }), { type: "SWITCH_COMP", id: "still" });
  check([cleared.inFrame, cleared.outFrame]).toEqual([null, null]);
});

counted("a resize writes the animated x or y even when the edge lands on the base value, and copy names never collide", () => {
  const keyed = layer("a", "shape", { x: 480, width: 240, height: 240, duration: 60, keyframes: { x: [{ frame: 0, value: 480, easing: "linear" }, { frame: 20, value: 400, easing: "linear" }] } });
  const resized = layersOf(S.reduceStudio(withLayers([keyed], { frame: 20 }), { type: "RESIZE_LAYER", id: "a", x: 480, y: 0, width: 200, height: 240 }))[0];
  check([resized.width, resized.keyframes.x?.[1]?.value, S.evalLayerAtFrame(resized, 20, REEL)?.left]).toEqual([200, 480, 480]);
  const plain = layer("b", "shape", { x: 480, width: 240, height: 240 });
  const untouched = S.reduceStudio(withLayers([plain]), { type: "RESIZE_LAYER", id: "b", x: 480, y: 0, width: 200, height: 240 });
  check(layersOf(untouched)[0].keyframes).toEqual({});
  check(layersOf(untouched)[0].width).toBe(200);
  const named = withLayers([layer("a", "shape", { name: "Shape 2" })], { selectedIds: ["a"], nextId: 2 });
  const copies = layersOf(S.reduceStudio(S.reduceStudio(S.reduceStudio(named, { type: "DUPLICATE_SELECTED" }), { type: "COPY_SELECTED" }), { type: "PASTE_CLIPBOARD" }));
  check(copies.map((item) => item.name)).toEqual(["Shape 2", "Shape 3", "Shape 4"]);
});

counted("a handle resize on a scaled layer resizes the drawn box, which stays centred in the base box", () => {
  const scaled = layer("a", "shape", { x: 900, y: 100, width: 240, height: 240, scale: 0.5 });
  const base = withLayers([scaled]);
  const boxOf = (item: S.StudioLayer, frame: number): S.LayerBounds => S.layerBounds(S.evalLayerAtFrame(item, frame, REEL)!);
  const edges = (box: S.LayerBounds): number[] => [box.left, box.top, box.right, box.bottom];
  check([S.evalLayerAtFrame(layersOf(base)[0], 0, REEL)?.left, S.evalLayerAtFrame(layersOf(base)[0], 0, REEL)?.scale, ...edges(boxOf(layersOf(base)[0], 0))]).toEqual([900, 0.5, 960, 160, 1080, 280]);
  const resized = layersOf(S.reduceStudio(base, { type: "RESIZE_LAYER", id: "a", x: 960, y: 160, width: 240, height: 120 }))[0];
  check([resized.x, resized.y, resized.width, resized.height, resized.scale]).toEqual([840, 100, 480, 240, 0.5]);
  const after = boxOf(resized, 0);
  check(edges(after)).toEqual([960, 160, 1200, 280]);
  check([(after.left + after.right) / 2, (after.top + after.bottom) / 2, resized.x + resized.width / 2, resized.y + resized.height / 2]).toEqual([1080, 220, 1080, 220]);
  const grown = layer("k", "shape", { x: 0, y: 0, width: 100, height: 100, duration: 60, keyframes: { scale: [{ frame: 0, value: 1, easing: "linear" }, { frame: 30, value: 2, easing: "linear" }] } });
  const grownResized = layersOf(S.reduceStudio(withLayers([grown], { frame: 30 }), { type: "RESIZE_LAYER", id: "k", x: 0, y: 0, width: 400, height: 200 }))[0];
  check([grownResized.width, grownResized.height, grownResized.x, grownResized.y]).toEqual([200, 100, 100, 50]);
  check(edges(boxOf(grownResized, 30))).toEqual([0, 0, 400, 200]);
  check(edges(boxOf(grownResized, 0))).toEqual([100, 50, 300, 150]);
});

counted("extending a clip keeps its out transition at the new end, and shortening still bakes it", () => {
  const fade = layer("a", "shape", { duration: 30, transitionOut: { kind: "fade", duration: 8, easing: "linear" } });
  const base = withLayers([fade]);
  const longer = layersOf(S.reduceStudio(base, { type: "UPDATE_LAYER", id: "a", patch: { duration: 60 } }))[0];
  const fadeOut = { kind: "fade", duration: 8, easing: "linear" } as const;
  check([longer.transitionOut, longer.keyframes.opacity]).toEqual([fadeOut, undefined]);
  check([29, 51, 55, 59].map((frame) => S.evalLayerAtFrame(longer, frame, REEL)?.opacity)).toEqual([1, 1, 0.625, 0.125]);
  const extended = S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 60 });
  const trimmed = layersOf(extended)[0];
  check([trimmed.duration, trimmed.transitionOut]).toEqual([60, fadeOut]);
  const to56 = layersOf(S.reduceStudio(extended, { type: "TRIM_CLIP_END", id: "a", end: 56 }))[0];
  check([to56.duration, to56.transitionOut, to56.keyframes.opacity?.map((keyframe) => [keyframe.frame, keyframe.value])]).toEqual([56, null, [[52, 1], [53, 0.875], [54, 0.75], [55, 0.625]]]);
  const to20 = layersOf(S.reduceStudio(extended, { type: "TRIM_CLIP_END", id: "a", end: 20 }))[0];
  check([to20.duration, to20.transitionOut, to20.keyframes.opacity, S.evalLayerAtFrame(to20, 19, REEL)?.opacity]).toEqual([20, null, undefined, 1]);
  const slide = layer("s", "shape", { y: 324, duration: 30, transitionOut: { kind: "slideUp", duration: 8, easing: "linear" } });
  const slideBase = withLayers([slide]);
  const byHandle = layersOf(S.reduceStudio(slideBase, { type: "TRIM_CLIP_END", id: "s", end: 60 }))[0];
  const byField = layersOf(S.reduceStudio(slideBase, { type: "UPDATE_LAYER", id: "s", patch: { duration: 60 } }))[0];
  for (const slideLonger of [byHandle, byField]) {
    check([slideLonger.transitionOut, slideLonger.keyframes.y, [29, 51, 52, 59].map((frame) => S.evalLayerAtFrame(slideLonger, frame, REEL)?.top)]).toEqual([{ kind: "slideUp", duration: 8, easing: "linear" }, undefined, [324, 324, 324, 985.5]]);
  }
});

counted("align reads the rotated drawn box", () => {
  const turned = layer("a", "shape", { x: 100, y: 100, width: 400, height: 100, rotation: 90 });
  const other = layer("b", "shape", { x: 780, y: 0, width: 240, height: 240 });
  const rounded = (item: S.StudioLayer): number[] => {
    const box = S.rotatedBounds(S.evalLayerAtFrame(item, 0, REEL)!);
    return [box.left, box.top, box.right, box.bottom].map(Math.round);
  };
  check(rounded(turned)).toEqual([250, -50, 350, 350]);
  const aligned = layersOf(S.reduceStudio(withLayers([turned, other], { selectedIds: ["a", "b"] }), { type: "ALIGN_SELECTED", edge: "right" }));
  check([aligned[0].x, ...rounded(aligned[0])]).toEqual([770, 920, -50, 1020, 350]);
  check([aligned[1].x, aligned[1].y]).toEqual([780, 0]);
  const alone = layersOf(S.reduceStudio(withLayers([turned], { selectedIds: ["a"] }), { type: "ALIGN_SELECTED", edge: "right" }))[0];
  check([alone.x, ...rounded(alone)]).toEqual([1670, 1820, -50, 1920, 350]);
  const bottom = layersOf(S.reduceStudio(withLayers([turned], { selectedIds: ["a"] }), { type: "ALIGN_SELECTED", edge: "bottom" }))[0];
  check([bottom.y, ...rounded(bottom)]).toEqual([830, 250, 680, 350, 1080]);
});

counted("align measures the layer itself, not its entrance or exit transition", () => {
  const sliding = layer("a", "shape", { x: 100, y: 100, width: 400, height: 100, duration: 40, transitionIn: { kind: "slideRight", duration: 10, easing: "linear" } });
  check(S.evalLayerAtFrame(sliding, 5, REEL)?.left).toBe(-150);
  const aligned = layersOf(S.reduceStudio(withLayers([sliding], { selectedIds: ["a"], frame: 5 }), { type: "ALIGN_SELECTED", edge: "right" }))[0];
  check([aligned.x, S.evalLayerAtFrame(aligned, 5, REEL)?.left, S.evalLayerAtFrame(aligned, 20, REEL)?.left]).toEqual([1520, 560, 1520]);
  const popped = layer("p", "shape", { x: 0, y: 0, width: 400, height: 100, duration: 40, transitionIn: { kind: "scalePop", duration: 10, easing: "linear" } });
  const centered = layersOf(S.reduceStudio(withLayers([popped], { selectedIds: ["p"], frame: 5 }), { type: "ALIGN_SELECTED", edge: "right" }))[0];
  check([centered.x, centered.scale]).toEqual([1520, 1]);
});

counted("the rotation handle keeps taking the shortest turn after several full turns", () => {
  const seeded = layer("r", "shape", { duration: 120, keyframes: { rotation: [{ frame: 0, value: 0, easing: "linear" }] } });
  let state = withLayers([seeded], { selectedIds: ["r"] });
  for (let step = 1; step <= 16; step++) {
    state = S.reduceStudio(state, { type: "SEEK", frame: step * 5 });
    state = S.reduceStudio(state, { type: "ROTATE_LAYER", id: "r", rotation: (step * 45) % 360 });
  }
  state = S.reduceStudio(state, { type: "SEEK", frame: 85 });
  state = S.reduceStudio(state, { type: "ROTATE_LAYER", id: "r", rotation: 30 });
  const turned = layersOf(state)[0];
  const showing = (frame: number): number => S.evalLayerAtFrame(turned, frame, REEL)?.rotation ?? Number.NaN;
  check(turned.keyframes.rotation?.map((keyframe) => [keyframe.frame, keyframe.value])).toEqual([...Array(17)].map((_, i) => [i * 5, i * 45]).concat([[85, 750]]));
  check([turned.rotation, showing(80), showing(90) % 360]).toEqual([750, 720, 30]);
  expectClose(showing(82), 732, "two frames past the last full turn");
});

counted("a pasted clip lands inside the composition, with its keyframes and transitions clipped to it", () => {
  const tiny: S.StudioComp = { id: "tiny", width: 320, height: 180, fps: 30, duration: 30 };
  const comp = { width: 320, height: 180 };
  const late = layer("a", "shape", { from: 50, duration: 10 });
  const copied = S.reduceStudio(withLayers([late], { comps: [REEL, STILL, tiny], selectedIds: ["a"] }), { type: "COPY_SELECTED" });
  const inStill = layersOf(S.reduceStudio(S.reduceStudio(copied, { type: "SWITCH_COMP", id: "still" }), { type: "PASTE_CLIPBOARD" }))[0];
  check([inStill.from, inStill.duration, S.evalLayerAtFrame(inStill, 50, STILL) !== null]).toEqual([50, 10, true]);
  const inTiny = layersOf(S.reduceStudio(S.reduceStudio(copied, { type: "SWITCH_COMP", id: "tiny" }), { type: "PASTE_CLIPBOARD" }))[0];
  check([inTiny.from, inTiny.duration, S.evalLayerAtFrame(inTiny, 29, comp) !== null]).toEqual([29, 1, true]);
  const keyed = layer("k", "shape", {
    from: 19,
    duration: 41,
    keyframes: { x: [{ frame: 0, value: 100, easing: "linear" }, { frame: 20, value: 300, easing: "easeIn" }, { frame: 40, value: 500, easing: "linear" }] },
    transitionIn: { kind: "fade", duration: 4, easing: "easeOut" },
    transitionOut: { kind: "slideUp", duration: 12, easing: "linear" },
  });
  const keyedCopied = S.reduceStudio(withLayers([keyed], { comps: [REEL, STILL, tiny], selectedIds: ["k"] }), { type: "COPY_SELECTED" });
  const pasted = layersOf(S.reduceStudio(S.reduceStudio(keyedCopied, { type: "SWITCH_COMP", id: "tiny" }), { type: "PASTE_CLIPBOARD" }))[0];
  const frames = pasted.keyframes.x?.map((keyframe) => keyframe.frame) ?? [];
  check([pasted.from, pasted.duration, frames, new Set(frames).size === frames.length, frames.every((frame) => frame < 11)]).toEqual([19, 11, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], true, true]);
  check([pasted.transitionIn, pasted.transitionOut]).toEqual([{ kind: "fade", duration: 4, easing: "easeOut" }, null]);
  const left = (item: S.StudioLayer, frame: number): number => S.evalLayerAtFrame(item, frame, comp)?.left ?? Number.NaN;
  check([1, 5, 10].map((local) => left(pasted, 19 + local) - left(keyed, 19 + local))).toEqual([16, 16, 16]);
  const fitted = layer("f", "shape", { from: 0, duration: 60, transitionIn: { kind: "wipe", duration: 6, easing: "linear" }, transitionOut: { kind: "blur", duration: 8, easing: "linear" } });
  const fittedCopied = S.reduceStudio(withLayers([fitted], { comps: [REEL, STILL, tiny], selectedIds: ["f"] }), { type: "COPY_SELECTED" });
  const inTinyWhole = layersOf(S.reduceStudio(S.reduceStudio(fittedCopied, { type: "SWITCH_COMP", id: "tiny" }), { type: "PASTE_CLIPBOARD" }))[0];
  check([inTinyWhole.from, inTinyWhole.duration, inTinyWhole.transitionIn, inTinyWhole.transitionOut, Object.keys(inTinyWhole.keyframes)]).toEqual([0, 30, { kind: "wipe", duration: 6, easing: "linear" }, null, []]);
});

counted("a clip pasted into a shorter composition is cut like TRIM_CLIP_END, so every kept frame draws as the source's", () => {
  const short: S.StudioComp = { id: "short", width: 1920, height: 1080, fps: 30, duration: 30 };
  const comp = { width: 1920, height: 1080 };
  const pasteInto = (source: S.StudioLayer): S.StudioLayer => {
    const copied = S.reduceStudio(withLayers([source], { comps: [REEL, STILL, short], selectedIds: [source.id] }), { type: "COPY_SELECTED" });
    return layersOf(S.reduceStudio(S.reduceStudio(copied, { type: "SWITCH_COMP", id: "short" }), { type: "PASTE_CLIPBOARD" }))[0];
  };
  const drawsLikeTheSource = (piece: S.StudioLayer, source: S.StudioLayer, label: string): void => {
    check([piece.from, piece.from + piece.duration]).toEqual([source.from, Math.min(source.from + source.duration, short.duration)]);
    for (let frame = piece.from; frame < piece.from + piece.duration; frame++) {
      const a = S.evalLayerAtFrame(piece, frame, comp);
      const b = S.evalLayerAtFrame(source, frame, comp);
      if (a === null || b === null) {
        if ((a === null) !== (b === null)) throw new Error(`${label}: drawn at ${frame}: ${a === null} vs ${b === null}`);
        continue;
      }
      for (const key of ["scale", "rotation", "opacity", "blur", "wipe", "iris"] as const) {
        const x = a[key] as number | null;
        const y = b[key] as number | null;
        if (x === null || y === null ? x !== y : Math.abs(x - y) > 1e-9) throw new Error(`${label}: ${key} at ${frame}: ${x} vs ${y}`);
      }
      if (Math.abs(a.left - b.left - 16) > 1e-9 || Math.abs(a.top - b.top - 16) > 1e-9) throw new Error(`${label}: place at ${frame}`);
    }
  };
  const at = (item: S.StudioLayer, frame: number): number[] => {
    const placed = S.evalLayerAtFrame(item, frame, comp);
    return placed === null ? [Number.NaN] : [placed.opacity, placed.blur];
  };
  const star = layer("star", "shape", { shape: "star", width: 120, height: 120, duration: 60, transitionOut: { kind: "blur", duration: 10, easing: "linear" } });
  const starPiece = pasteInto(star);
  check([starPiece.from, starPiece.duration, starPiece.transitionOut, Object.keys(starPiece.keyframes)]).toEqual([0, 30, null, []]);
  check([20, 24, 28, 29].map((frame) => at(starPiece, frame))).toEqual([[1, 0], [1, 0], [1, 0], [1, 0]]);
  drawsLikeTheSource(starPiece, star, "star");
  const title = layer("title", "text", { duration: 40, transitionOut: { kind: "fade", duration: 8, easing: "easeInOut" } });
  const titlePiece = pasteInto(title);
  check([titlePiece.duration, titlePiece.transitionOut, Object.keys(titlePiece.keyframes)]).toEqual([30, null, []]);
  check([24, 28, 29].map((frame) => at(titlePiece, frame))).toEqual([[1, 0], [1, 0], [1, 0]]);
  drawsLikeTheSource(titlePiece, title, "title");
  const keyed = { x: [{ frame: 0, value: 100, easing: "linear" }, { frame: 39, value: 500, easing: "linear" }] };
  const clip = layer("clip", "shape", { from: 10, duration: 41, y: 324, keyframes: { x: [{ frame: 0, value: 100, easing: "linear" }, { frame: 40, value: 500, easing: "linear" }] }, transitionOut: { kind: "slideUp", duration: 12, easing: "linear" } });
  const clipPiece = pasteInto(clip);
  check([clipPiece.from, clipPiece.duration, clipPiece.transitionOut, Object.keys(clipPiece.keyframes)]).toEqual([10, 20, null, ["x"]]);
  check(clipPiece.keyframes.x?.map((keyframe) => [keyframe.frame, keyframe.value])).toEqual(Array.from({ length: 20 }, (_, frame) => [frame, 116 + 10 * frame]));
  check([20, 25, 29].map((frame) => S.evalLayerAtFrame(clipPiece, frame, comp)?.top)).toEqual([340, 340, 340]);
  drawsLikeTheSource(clipPiece, clip, "clip");
  const straddle = layer("straddle", "shape", { from: 10, duration: 40, y: 324, keyframes: keyed, transitionOut: { kind: "slideUp", duration: 22, easing: "linear" } });
  const straddlePiece = pasteInto(straddle);
  check([straddlePiece.from, straddlePiece.duration, straddlePiece.transitionOut, Object.keys(straddlePiece.keyframes)]).toEqual([10, 20, null, ["x", "y", "opacity"]]);
  check([straddlePiece.keyframes.y?.map((keyframe) => keyframe.frame), straddlePiece.keyframes.opacity?.map((keyframe) => keyframe.value)]).toEqual([[18, 19], [1, 1]]);
  drawsLikeTheSource(straddlePiece, straddle, "straddle");
  const fitted = layer("fitted", "shape", { from: 0, duration: 30, transitionIn: { kind: "wipe", duration: 6, easing: "linear" }, transitionOut: { kind: "blur", duration: 8, easing: "linear" } });
  const fittedPiece = pasteInto(fitted);
  check([fittedPiece.from, fittedPiece.duration, fittedPiece.transitionIn, fittedPiece.transitionOut, Object.keys(fittedPiece.keyframes)]).toEqual([0, 30, { kind: "wipe", duration: 6, easing: "linear" }, { kind: "blur", duration: 8, easing: "linear" }, []]);
  drawsLikeTheSource(fittedPiece, fitted, "fitted");
  check([S.reduceStudio(withLayers([layer("plain")], { comps: [REEL, STILL, short], selectedIds: ["plain"] }), { type: "DUPLICATE_SELECTED" }).documents.reel.layers[1].keyframes, Object.keys(pasteInto(layer("plain")).keyframes)]).toEqual([{}, []]);
  check(Object.keys(pasteInto(layer("yonly", "shape", { keyframes: { y: [{ frame: 0, value: 5, easing: "linear" }] } })).keyframes)).toEqual(["y"]);
});

counted("split names stay unique", () => {
  const base = withLayers([layer("a", "text", { name: "A", duration: 40 })], { nextId: 2 });
  const once = S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "a", frame: 20 });
  check(layersOf(once).map((item) => item.name)).toEqual(["A", "A 2"]);
  const twice = S.reduceStudio(once, { type: "SPLIT_CLIP_AT", id: "layer-2", frame: 30 });
  check(layersOf(twice).map((item) => item.name)).toEqual(["A", "A 2", "A 3"]);
  const named = withLayers([layer("a", "text", { name: "A", duration: 40 }), layer("b", "text", { name: "A 2" })], { nextId: 3 });
  check(layersOf(S.reduceStudio(named, { type: "SPLIT_CLIP_AT", id: "a", frame: 20 })).map((item) => item.name)).toEqual(["A", "A 3", "A 2"]);
});

counted("SPLIT_CLIP_AT conserves the clip and divides keyframes and transitions", () => {
  const source = layer("a", "text", {
    from: 10,
    duration: 30,
    name: "Clip",
    transitionIn: { kind: "fade", duration: 5, easing: "linear" },
    transitionOut: { kind: "wipe", duration: 6, easing: "spring" },
    keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 20, value: 40, easing: "easeOut" }, { frame: 29, value: 58, easing: "linear" }], opacity: [{ frame: 25, value: 0.5, easing: "linear" }] },
  });
  const base = withLayers([layer("z"), source, layer("q")], { nextId: 9 });
  const next = S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "a", frame: 30 });
  check(layersOf(next).map((item) => [item.id, item.name, item.from, item.duration])).toEqual([["z", "z", 0, 20], ["a", "Clip", 10, 20], ["layer-9", "Clip 2", 30, 10], ["q", "q", 0, 20]]);
  const [left, right] = [layersOf(next)[1], layersOf(next)[2]];
  check(left.keyframes).toEqual({ x: Array.from({ length: 20 }, (_, frame) => ({ frame, value: 2 * frame, easing: "linear" })), opacity: [{ frame: 0, value: 0.5, easing: "linear" }] });
  check(right.keyframes).toEqual({ x: [{ frame: 0, value: 40, easing: "easeOut" }, { frame: 9, value: 58, easing: "linear" }], opacity: [{ frame: 5, value: 0.5, easing: "linear" }] });
  check([left.transitionIn, left.transitionOut, right.transitionIn, right.transitionOut]).toEqual([
    { kind: "fade", duration: 5, easing: "linear" }, null, null, { kind: "wipe", duration: 6, easing: "spring" },
  ]);
  check([left.x, right.x, right.text?.text]).toEqual([0, 0, "Text"]);
  check([next.selectedIds, next.nextId, next.undoStack.length]).toEqual([["layer-9"], 10, 1]);
  for (const bad of [10, 40, 9, 41, 20.5, Number.NaN]) check(S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "a", frame: bad })).toBe(base);
  check(S.reduceStudio(base, { type: "SPLIT_CLIP_AT", id: "ghost", frame: 20 })).toBe(base);
  const locked = withLayers([layer("a", "text", { from: 10, duration: 30, locked: true })]);
  check(S.reduceStudio(locked, { type: "SPLIT_CLIP_AT", id: "a", frame: 20 })).toBe(locked);
  const full = withLayers(Array.from({ length: S.MAX_LAYERS - 1 }, (_, i) => layer(`layer-${i + 1}`)).concat([layer("layer-256", "text", { from: 10, duration: 30 })]));
  check(S.reduceStudio(full, { type: "SPLIT_CLIP_AT", id: "layer-256", frame: 20 })).toBe(full);
});

counted("TRIM_CLIP_START, TRIM_CLIP_END and MOVE_CLIP clamp and keep keyframes inside the clip", () => {
  const source = layer("a", "text", {
    from: 10,
    duration: 30,
    keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 10, value: 1, easing: "linear" }, { frame: 29, value: 2, easing: "linear" }], y: [{ frame: 35, value: 9, easing: "linear" }] },
  });
  const base = withLayers([source, layer("b", "shape", { locked: true, from: 10, duration: 30 })]);
  const start = layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "a", from: 20 }))[0];
  check([start.from, start.duration]).toEqual([20, 20]);
  check(start.keyframes).toEqual({ x: [{ frame: 0, value: 1, easing: "linear" }, { frame: 19, value: 2, easing: "linear" }], y: [{ frame: 0, value: 9, easing: "linear" }] });
  check(layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "a", from: 500 }))[0]).toMatchObject({ from: 39, duration: 1 });
  check(layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "a", from: -5 }))[0]).toMatchObject({ from: 0, duration: 40 });
  check(S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "a", from: 10 })).toBe(base);
  check(S.reduceStudio(base, { type: "TRIM_CLIP_START", id: "b", from: 20 })).toBe(base);
  const end = layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 25 }))[0];
  check([end.from, end.duration]).toEqual([10, 15]);
  check(end.keyframes).toEqual({
    x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 10, value: 1, easing: "linear" }, ...Array.from({ length: 4 }, (_, i) => ({ frame: 11 + i, value: 1 + (i + 1) / 19, easing: "linear" as const }))],
    y: [{ frame: 0, value: 9, easing: "linear" }],
  });
  check(layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 500 }))[0]).toMatchObject({ from: 10, duration: 110 });
  check(layersOf(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 0 }))[0]).toMatchObject({ from: 10, duration: 1 });
  check(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "a", end: 40 })).toBe(base);
  check(S.reduceStudio(base, { type: "TRIM_CLIP_END", id: "b", end: 20 })).toBe(base);
  const moved = layersOf(S.reduceStudio(base, { type: "MOVE_CLIP", id: "a", from: 200 }))[0];
  check([moved.from, moved.duration]).toEqual([90, 30]);
  check(layersOf(S.reduceStudio(base, { type: "MOVE_CLIP", id: "a", from: -3 }))[0].from).toBe(0);
  check(S.reduceStudio(base, { type: "MOVE_CLIP", id: "a", from: 10 })).toBe(base);
  check(S.reduceStudio(base, { type: "MOVE_CLIP", id: "b", from: 10 })).toBe(base);
});

counted("split and trim resample every frame of the cut segments so both pieces keep animating exactly; a segment too long to resample bakes the cut value", () => {
  const linear = layer("a", "shape", { duration: 31, keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 30, value: 300, easing: "linear" }] } });
  const xAt = (piece: S.StudioLayer, frame: number): number => S.sample(piece.keyframes.x, frame - piece.from, piece.x);
  const [left, right] = layersOf(S.reduceStudio(withLayers([linear]), { type: "SPLIT_CLIP_AT", id: "a", frame: 15 }));
  const ramp = (from: number, count: number, step: number): S.Keyframe[] => Array.from({ length: count }, (_, f) => ({ frame: f, value: from + f * step, easing: "linear" as const }));
  const matchesRamp = (list: S.Keyframe[] | undefined, expected: S.Keyframe[]): boolean => {
    if (list === undefined || list.length !== expected.length) return false;
    return list.every((keyframe, index) => keyframe.frame === expected[index].frame && keyframe.easing === "linear" && Math.abs(keyframe.value - expected[index].value) < 1e-9);
  };
  check(matchesRamp(left.keyframes.x, ramp(0, 15, 10))).toBe(true);
  check(matchesRamp(right.keyframes.x, ramp(150, 16, 10))).toBe(true);
  for (const [frame, value] of [[0, 0], [7, 70], [14, 140]] as const) expectClose(xAt(left, frame), value, `left ${frame}`);
  for (const [frame, value] of [[15, 150], [22, 220], [30, 300]] as const) expectClose(xAt(right, frame), value, `right ${frame}`);
  const start = layersOf(S.reduceStudio(withLayers([linear]), { type: "TRIM_CLIP_START", id: "a", from: 10 }))[0];
  check([start.from, start.duration, matchesRamp(start.keyframes.x, ramp(100, 21, 10))]).toEqual([10, 21, true]);
  check(xAt(start, 10)).toBe(100);
  const end = layersOf(S.reduceStudio(withLayers([linear]), { type: "TRIM_CLIP_END", id: "a", end: 20 }))[0];
  check([end.duration, matchesRamp(end.keyframes.x, ramp(0, 20, 10))]).toEqual([20, true]);
  check(xAt(end, 19)).toBe(190);
  const shorter = layersOf(S.reduceStudio(withLayers([linear]), { type: "UPDATE_LAYER", id: "a", patch: { duration: 12 } }))[0];
  check([shorter.duration, shorter.keyframes.x![1]]).toEqual([12, { frame: 1, value: 10, easing: "linear" }]);
  const eased = layer("e", "shape", { from: 5, duration: 31, keyframes: { x: [{ frame: 0, value: 0, easing: "easeIn" }, { frame: 30, value: 300, easing: "linear" }], opacity: [{ frame: 10, value: 0.5, easing: "linear" }] } });
  const [eLeft, eRight] = layersOf(S.reduceStudio(withLayers([eased]), { type: "SPLIT_CLIP_AT", id: "e", frame: 20 }));
  const cutValue = 300 * S.ease("easeIn", 0.5);
  check([eLeft.keyframes.x!.at(-1), eRight.keyframes.x![0]]).toEqual([
    { frame: 14, value: 300 * S.ease("easeIn", 14 / 30), easing: "linear" },
    { frame: 0, value: cutValue, easing: "linear" },
  ]);
  check(xAt(eRight, 20)).toBe(cutValue);
  check([eLeft.keyframes.opacity, eRight.keyframes.opacity]).toEqual([[{ frame: 10, value: 0.5, easing: "linear" }], [{ frame: 0, value: 0.5, easing: "linear" }]]);
  for (const frame of [20, 35]) expectClose(xAt(eRight, frame), xAt(eased, frame), `eased right at ${frame}`);
  expectClose(xAt(eRight, 27), xAt(eased, 27), "eased right at 27");
  const held = layer("h", "shape", { duration: 40, keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }, { frame: 10, value: 100, easing: "linear" }] } });
  const [hLeft, hRight] = layersOf(S.reduceStudio(withLayers([held]), { type: "SPLIT_CLIP_AT", id: "h", frame: 20 }));
  check(hLeft.keyframes.x).toEqual([{ frame: 0, value: 0, easing: "linear" }, { frame: 10, value: 100, easing: "linear" }]);
  check(hRight.keyframes.x).toEqual([{ frame: 0, value: 100, easing: "linear" }]);
  const edited = layersOf(S.reduceStudio(withLayers([held]), { type: "UPDATE_LAYER", id: "h", patch: { x: 7 } }))[0];
  check(edited.keyframes.x).toEqual([{ frame: 0, value: 7, easing: "linear" }, { frame: 10, value: 100, easing: "linear" }]);
  const late = layer("l", "shape", { duration: 40, keyframes: { x: [{ frame: 20, value: 50, easing: "linear" }, { frame: 30, value: 80, easing: "linear" }] } });
  const [lLeft, lRight] = layersOf(S.reduceStudio(withLayers([late]), { type: "SPLIT_CLIP_AT", id: "l", frame: 15 }));
  check(lLeft.keyframes.x).toEqual([{ frame: 0, value: 50, easing: "linear" }]);
  check(lRight.keyframes.x).toEqual([{ frame: 5, value: 50, easing: "linear" }, { frame: 15, value: 80, easing: "linear" }]);
  const capped = layer("c", "shape", { duration: 600, keyframes: { x: Array.from({ length: S.MAX_KEYFRAMES }, (_, i) => ({ frame: i, value: i, easing: "linear" as const })) } });
  const [cappedLeft, cappedRight] = layersOf(S.reduceStudio(withLayers([capped]), { type: "SPLIT_CLIP_AT", id: "c", frame: 40 }));
  check([cappedLeft.keyframes.x!.length, cappedLeft.keyframes.x!.at(-1), cappedRight.keyframes.x![0]]).toEqual([40, { frame: 39, value: 39, easing: "linear" }, { frame: 0, value: 40, easing: "linear" }]);
  check(layersOf(S.reduceStudio(S.reduceStudio(withLayers([capped]), { type: "TRIM_CLIP_START", id: "c", from: 30 }), { type: "TRIM_CLIP_END", id: "c", end: 32 }))[0].keyframes.x!.length).toBe(2);
});

counted("SET_KEYFRAME, DELETE_KEYFRAME and SET_KEYFRAME_EASING keep each property sorted and unique", () => {
  const base = withLayers([layer("a", "text", { duration: 20 }), layer("b", "shape", { locked: true })]);
  const first = S.reduceStudio(base, { type: "SET_KEYFRAME", id: "a", prop: "x", frame: 15, value: 100, easing: "easeIn" });
  const second = S.reduceStudio(first, { type: "SET_KEYFRAME", id: "a", prop: "x", frame: 3, value: 10 });
  const third = S.reduceStudio(second, { type: "SET_KEYFRAME", id: "a", prop: "x", frame: 15, value: 50, easing: "spring" });
  check(layersOf(third)[0].keyframes.x).toEqual([{ frame: 3, value: 10, easing: "linear" }, { frame: 15, value: 50, easing: "spring" }]);
  check([third.dirty, third.undoStack.length]).toEqual([true, 3]);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "x", frame: 15, value: 50, easing: "spring" })).toBe(third);
  const clamped = layersOf(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "opacity", frame: 99, value: 4 }))[0];
  check(clamped.keyframes.opacity).toEqual([{ frame: 19, value: 1, easing: "linear" }]);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "scale", frame: 1, value: 0 })).toBe(third);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "scale", frame: 1, value: 0.009 })).toBe(third);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "scale", frame: 1, value: 101 })).toBe(third);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "x", frame: Number.NaN, value: 1 })).toBe(third);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "a", prop: "hue" as S.KeyframeProp, frame: 1, value: 1 })).toBe(third);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME", id: "b", prop: "x", frame: 1, value: 1 })).toBe(third);
  let capped = withLayers([layer("a", "text", { duration: 1000 })]);
  for (let i = 0; i < S.MAX_KEYFRAMES; i++) capped = S.reduceStudio(capped, { type: "SET_KEYFRAME", id: "a", prop: "y", frame: i, value: i });
  const cappedY = layersOf(capped)[0].keyframes.y!;
  check([cappedY.length, cappedY[cappedY.length - 1].frame]).toEqual([S.MAX_KEYFRAMES, S.MAX_KEYFRAMES - 1]);
  check(S.reduceStudio(capped, { type: "SET_KEYFRAME", id: "a", prop: "y", frame: 5000, value: 1 })).toBe(capped);
  const eased = layersOf(S.reduceStudio(third, { type: "SET_KEYFRAME_EASING", id: "a", prop: "x", frame: 3, easing: "easeOut" }))[0];
  check(eased.keyframes.x?.[0].easing).toBe("easeOut");
  check(S.reduceStudio(third, { type: "SET_KEYFRAME_EASING", id: "a", prop: "x", frame: 4, easing: "easeOut" })).toBe(third);
  check(S.reduceStudio(third, { type: "SET_KEYFRAME_EASING", id: "a", prop: "x", frame: 15, easing: "spring" })).toBe(third);
  const removed = layersOf(S.reduceStudio(easedBase(), { type: "DELETE_KEYFRAME", id: "a", prop: "opacity", frame: 5 }))[0];
  check(removed.keyframes).toEqual({ x: [{ frame: 1, value: 0, easing: "linear" }, { frame: 2, value: 1, easing: "linear" }] });
  const emptied = layersOf(S.reduceStudio(easedBase(), { type: "DELETE_KEYFRAME", id: "a", prop: "x", frame: 1 }))[0];
  check(emptied.keyframes).toEqual({ x: [{ frame: 2, value: 1, easing: "linear" }], opacity: [{ frame: 5, value: 0.5, easing: "linear" }] });
  const keyed = easedBase();
  check(S.reduceStudio(keyed, { type: "DELETE_KEYFRAME", id: "a", prop: "x", frame: 9 })).toBe(keyed);
  check(S.reduceStudio(keyed, { type: "DELETE_KEYFRAME", id: "b", prop: "x", frame: 1 })).toBe(keyed);

  function easedBase(): S.StudioState {
    return withLayers([
      layer("a", "text", { keyframes: { x: [{ frame: 1, value: 0, easing: "linear" }, { frame: 2, value: 1, easing: "linear" }], opacity: [{ frame: 5, value: 0.5, easing: "linear" }] } }),
      layer("b", "shape", { locked: true, keyframes: { x: [{ frame: 1, value: 0, easing: "linear" }] } }),
    ]);
  }
});

counted("SET_TRANSITION validates the transition and stores null", () => {
  const base = withLayers([layer("a"), layer("b", "shape", { locked: true })]);
  const next = S.reduceStudio(base, { type: "SET_TRANSITION", id: "a", edge: "in", transition: { kind: "slideDown", duration: 900, easing: "easeIn" } });
  check([layersOf(next)[0].transitionIn, layersOf(next)[0].transitionOut]).toEqual([{ kind: "slideDown", duration: 240, easing: "easeIn" }, null]);
  check([next.dirty, next.undoStack.length]).toEqual([true, 1]);
  const defaulted = layersOf(S.reduceStudio(next, { type: "SET_TRANSITION", id: "a", edge: "out", transition: { kind: "blur", duration: 0, easing: "bounce" as S.StudioEasing } }))[0];
  check(defaulted.transitionOut).toEqual({ kind: "blur", duration: 1, easing: "easeOut" });
  check(S.reduceStudio(next, { type: "SET_TRANSITION", id: "a", edge: "in", transition: { kind: "zoom", duration: 4, easing: "linear" } as unknown as S.StudioTransition })).toBe(next);
  check(S.reduceStudio(next, { type: "SET_TRANSITION", id: "b", edge: "in", transition: null })).toBe(next);
  check(layersOf(S.reduceStudio(next, { type: "SET_TRANSITION", id: "a", edge: "in", transition: null }))[0].transitionIn).toBeNull();
  check(S.reduceStudio(base, { type: "SET_TRANSITION", id: "a", edge: "in", transition: null })).toBe(base);
});

counted("ADD_MARKER toggles at a frame and DELETE_MARKER removes by frame", () => {
  const seeked = S.reduceStudio(studio(), { type: "SEEK", frame: 44 });
  const first = S.reduceStudio(S.reduceStudio(seeked, { type: "ADD_MARKER", frame: 300, label: "End" }), { type: "ADD_MARKER", frame: -5 });
  check(markersOf(first)).toEqual([{ frame: 0, label: "Marker 1" }, { frame: 119, label: "End" }]);
  check([first.dirty, first.undoStack.length, first.frame]).toEqual([true, 2, 44]);
  const toggled = S.reduceStudio(first, { type: "ADD_MARKER", frame: 119 });
  check(markersOf(toggled)).toEqual([{ frame: 0, label: "Marker 1" }]);
  const third = S.reduceStudio(first, { type: "ADD_MARKER", frame: 44, label: "  " });
  check(markersOf(third)).toEqual([{ frame: 0, label: "Marker 1" }, { frame: 44, label: "Marker 2" }, { frame: 119, label: "End" }]);
  check(markersOf(S.reduceStudio(third, { type: "DELETE_MARKER", frame: 44 }))).toEqual([{ frame: 0, label: "Marker 1" }, { frame: 119, label: "End" }]);
  check(S.reduceStudio(third, { type: "DELETE_MARKER", frame: 45 })).toBe(third);
  check(S.reduceStudio(S.initialStudioState(), { type: "ADD_MARKER", frame: 3 })).toEqual(S.initialStudioState());
});

counted("ADD_MARKER numbers a default label past the largest existing one, so a deleted marker's label is not reused", () => {
  let state = studio();
  for (const frame of [5, 15, 25]) state = S.reduceStudio(state, { type: "ADD_MARKER", frame });
  check(markersOf(state).map((marker) => marker.label)).toEqual(["Marker 1", "Marker 2", "Marker 3"]);
  state = S.reduceStudio(S.reduceStudio(state, { type: "DELETE_MARKER", frame: 5 }), { type: "ADD_MARKER", frame: 35 });
  check(markersOf(state).map((marker) => marker.label)).toEqual(["Marker 2", "Marker 3", "Marker 4"]);
  state = S.reduceStudio(S.reduceStudio(S.reduceStudio(state, { type: "DELETE_MARKER", frame: 35 }), { type: "DELETE_MARKER", frame: 25 }), { type: "ADD_MARKER", frame: 45 });
  check(markersOf(state).map((marker) => marker.label)).toEqual(["Marker 2", "Marker 3"]);
  const custom = S.reduceStudio(S.reduceStudio(studio(), { type: "ADD_MARKER", frame: 5, label: "Marker 7" }), { type: "ADD_MARKER", frame: 15 });
  check(markersOf(custom).map((marker) => marker.label)).toEqual(["Marker 7", "Marker 8"]);
  const plain = S.reduceStudio(S.reduceStudio(S.reduceStudio(studio(), { type: "ADD_MARKER", frame: 5, label: "Marker" }), { type: "ADD_MARKER", frame: 15, label: "Markers 3" }), { type: "ADD_MARKER", frame: 25 });
  check(markersOf(plain).map((marker) => marker.label)).toEqual(["Marker", "Markers 3", "Marker 1"]);
  const reused = S.reduceStudio(S.reduceStudio(studio(), { type: "ADD_MARKER", frame: 5, label: "Marker 12" }), { type: "ADD_MARKER", frame: 119 });
  check(markersOf(S.reduceStudio(S.reduceStudio(reused, { type: "DELETE_MARKER", frame: 5 }), { type: "ADD_MARKER", frame: 5 })).map((marker) => marker.label)).toEqual(["Marker 14", "Marker 13"]);
});

counted("SEEK clamps, SET_IN and SET_OUT mirror clampMarks, CLEAR_MARKS clears", () => {
  check(S.reduceStudio(studio(), { type: "SEEK", frame: 500 }).frame).toBe(119);
  check(S.reduceStudio(studio(), { type: "SEEK", frame: -5 }).frame).toBe(0);
  check(S.reduceStudio(studio(), { type: "SEEK", frame: 12.6 }).frame).toBe(13);
  check(S.reduceStudio(studio({ frame: 7 }), { type: "SEEK", frame: Number.NaN }).frame).toBe(0);
  const base = S.reduceStudio(studio(), { type: "SEEK", frame: 50 });
  const marked = S.reduceStudio(S.reduceStudio(base, { type: "SET_OUT" }), { type: "SEEK", frame: 80 });
  check([marked.outFrame, marked.inFrame]).toEqual([50, null]);
  const both = S.reduceStudio(marked, { type: "SET_IN" });
  check([both.inFrame, both.outFrame]).toEqual([80, 80]);
  const earlier = S.reduceStudio(S.reduceStudio(S.reduceStudio(base, { type: "SET_IN" }), { type: "SEEK", frame: 20 }), { type: "SET_OUT" });
  check([earlier.inFrame, earlier.outFrame]).toEqual([20, 20]);
  check([earlier.dirty, earlier.undoStack]).toEqual([false, []]);
  check(S.reduceStudio(both, { type: "CLEAR_MARKS" })).toMatchObject({ inFrame: null, outFrame: null });
  const unmarked = studio();
  check(S.reduceStudio(unmarked, { type: "CLEAR_MARKS" })).toBe(unmarked);
});

counted("TOGGLE_PLAY, PLAY, PAUSE, TOGGLE_LOOP and SET_RATE run the transport", () => {
  const start = studio();
  const playing = S.reduceStudio(start, { type: "TOGGLE_PLAY" });
  check([playing.playing, playing.dirty, playing.undoStack]).toEqual([true, false, []]);
  check(S.reduceStudio(playing, { type: "TOGGLE_PLAY" }).playing).toBe(false);
  check(S.reduceStudio(S.reduceStudio(playing, { type: "PAUSE" }), { type: "PAUSE" })).toMatchObject({ playing: false });
  const atEnd = studio({ frame: 119, inFrame: 10, outFrame: 119 });
  const replay = S.reduceStudio(atEnd, { type: "PLAY" });
  check([replay.frame, replay.playing]).toEqual([10, true]);
  const looping = S.reduceStudio({ ...atEnd, loop: true }, { type: "PLAY" });
  check([looping.frame, looping.playing]).toEqual([119, true]);
  check(S.reduceStudio(studio({ frame: 119 }), { type: "TOGGLE_PLAY" }).frame).toBe(0);
  check(S.reduceStudio(studio(), { type: "TOGGLE_LOOP" }).loop).toBe(true);
  check(S.reduceStudio(S.initialStudioState({ comps: [REEL], activeCompId: "reel", documents: { reel: { layers: [], markers: [] } } }), { type: "PLAY" }).playing).toBe(true);
  check(S.reduceStudio(S.initialStudioState(), { type: "PLAY" })).toMatchObject({ playing: false, frame: 0 });
  check(S.reduceStudio(studio(), { type: "SET_RATE", rate: 2 }).rate).toBe(2);
  const rated = studio({ rate: 2 });
  check(S.reduceStudio(rated, { type: "SET_RATE", rate: 2 })).toBe(rated);
  check(S.reduceStudio(playing, { type: "SET_RATE", rate: 3 })).toBe(playing);
});

counted("SET_ZOOM, SET_PAN, SET_TAB, TOGGLE_SAFE and TOGGLE_GRID change the view without undo", () => {
  const base = studio();
  check(S.reduceStudio(base, { type: "SET_ZOOM", zoom: 2 }).zoom).toBe(2);
  check(S.reduceStudio(base, { type: "SET_ZOOM", zoom: "fit" })).toBe(base);
  const zoomed = studio({ zoom: 2 });
  check(S.reduceStudio(zoomed, { type: "SET_ZOOM", zoom: 2 })).toBe(zoomed);
  check(S.reduceStudio(base, { type: "SET_ZOOM", zoom: 0.01 })).toBe(base);
  check(S.reduceStudio(base, { type: "SET_ZOOM", zoom: 9 })).toBe(base);
  const panned = S.reduceStudio(base, { type: "SET_PAN", x: 4, y: -2 });
  check(panned.pan).toEqual({ x: 4, y: -2 });
  check(S.reduceStudio(panned, { type: "SET_PAN", x: 4, y: -2 })).toBe(panned);
  check(S.reduceStudio(base, { type: "SET_PAN", x: Number.POSITIVE_INFINITY, y: 0 })).toBe(base);
  check(S.reduceStudio(base, { type: "SET_TAB", tab: "animate" }).activeTab).toBe("animate");
  check(S.reduceStudio(base, { type: "SET_TAB", tab: "render" as S.StudioTab })).toBe(base);
  check([S.reduceStudio(base, { type: "TOGGLE_SAFE" }).safeAreas, S.reduceStudio(base, { type: "TOGGLE_GRID" }).grid]).toEqual([false, true]);
  for (const action of [{ type: "SET_TAB", tab: "layers" }, { type: "TOGGLE_GRID" }, { type: "SET_ZOOM", zoom: 1 }] as S.StudioAction[]) {
    check(S.reduceStudio(base, action).dirty).toBe(false);
  }
});

counted("UNDO and REDO are exact inverses, capped at MAX_UNDO, and a mutation after undo clears redo", () => {
  let state = studio();
  const trail: S.StudioState[] = [state];
  for (let i = 0; i < 3; i++) {
    state = S.reduceStudio(state, { type: "ADD_LAYER", kind: "text" });
    trail.push(state);
  }
  const undone = S.reduceStudio(state, { type: "UNDO" });
  check(pick(undone)).toBe(pick(trail[2]));
  check([undone.undoStack.length, undone.redoStack.length, undone.dirty]).toEqual([2, 1, true]);
  const redone = S.reduceStudio(undone, { type: "REDO" });
  check(pick(redone)).toBe(pick(trail[3]));
  check([redone.undoStack.length, redone.redoStack.length]).toEqual([3, 0]);
  const twice = S.reduceStudio(S.reduceStudio(S.reduceStudio(S.reduceStudio(state, { type: "UNDO" }), { type: "UNDO" }), { type: "UNDO" }), { type: "UNDO" });
  check(twice.undoStack.length).toBe(0);
  check(S.reduceStudio(twice, { type: "UNDO" })).toBe(twice);
  check(pick(S.reduceStudio(twice, { type: "REDO" }))).toBe(pick(trail[1]));
  const mutated = S.reduceStudio(S.reduceStudio(state, { type: "UNDO" }), { type: "ADD_MARKER", frame: 3 });
  check([mutated.redoStack.length, markersOf(mutated)]).toEqual([0, [{ frame: 3, label: "Marker 1" }]]);
  check(S.reduceStudio(twice, { type: "REDO" }).undoStack.length).toBe(1);
  const origin = studio();
  let deep = origin;
  for (let i = 0; i < 150; i++) deep = S.reduceStudio(deep, { type: "NUDGE_SELECTED", dx: 0, dy: 0 });
  check(deep).toBe(origin);
  let capped = studio();
  for (let i = 0; i < 120; i++) capped = S.reduceStudio(capped, { type: "ADD_MARKER", frame: i % 6 });
  check(capped.undoStack.length).toBe(S.MAX_UNDO);
  check(capped.undoStack[0].markers.length).toBeGreaterThan(0);
  check(capped.undoStack.map((snap) => snap.compId)).toEqual(Array.from({ length: S.MAX_UNDO }, () => "reel"));
});

counted("SWITCH_COMP resets the selection and the stacks; LOAD_COMPS adds documents and picks the active comp", () => {
  const base = S.reduceStudio(studio(), { type: "ADD_LAYER", kind: "text" });
  const switched = S.reduceStudio(base, { type: "SWITCH_COMP", id: "still" });
  check([switched.activeCompId, switched.selectedIds, switched.undoStack, switched.redoStack, switched.frame, switched.dirty]).toEqual(["still", [], [], [], 0, true]);
  const clamped = S.reduceStudio(studio({ frame: 100, inFrame: 90, outFrame: 110 }), { type: "SWITCH_COMP", id: "still" });
  check([clamped.frame, clamped.inFrame, clamped.outFrame]).toEqual([59, 59, 59]);
  check(switched.documents.reel.layers.length).toBe(1);
  const fresh = studio();
  check(S.reduceStudio(fresh, { type: "SWITCH_COMP", id: "reel" })).toBe(fresh);
  check(S.reduceStudio(fresh, { type: "SWITCH_COMP", id: "ghost" })).toBe(fresh);
  const loaded = S.reduceStudio(S.initialStudioState({ activeCompId: "still", documents: { ghost: { layers: [], markers: [] } }, selectedIds: ["x"] }), { type: "LOAD_COMPS", comps: [REEL, STILL] });
  check([loaded.activeCompId, loaded.selectedIds, Object.keys(loaded.documents)]).toEqual(["still", ["x"], ["reel", "still"]]);
  check(S.reduceStudio(loaded, { type: "LOAD_COMPS", comps: [REEL, STILL] })).toBe(loaded);
  const dropped = S.reduceStudio(loaded, { type: "LOAD_COMPS", comps: [REEL] });
  check([dropped.activeCompId, Object.keys(dropped.documents)]).toEqual(["reel", ["reel"]]);
  check(S.reduceStudio(S.initialStudioState(), { type: "LOAD_COMPS", comps: [] })).toEqual(S.initialStudioState());
});

counted("SWITCH_COMP to the active composition is the same state: selection, stacks, gesture and dirty stay", () => {
  const base = withLayers([layer("a"), layer("b")], { selectedIds: ["a"] });
  const edited = S.reduceStudio(base, { type: "MOVE_SELECTED", dx: 3, dy: 0 });
  const undone = S.reduceStudio(S.reduceStudio(edited, { type: "SET_KEYFRAME", id: "a", prop: "x", frame: 2, value: 9 }), { type: "UNDO" });
  check([undone.selectedIds, undone.undoStack.length, undone.redoStack.length, undone.dirty]).toEqual([["a"], 1, 1, true]);
  check(S.reduceStudio(undone, { type: "SWITCH_COMP", id: "reel" })).toBe(undone);
  const gesturing = S.reduceStudio(undone, { type: "BEGIN_GESTURE" });
  check(S.reduceStudio(gesturing, { type: "SWITCH_COMP", id: "reel" })).toBe(gesturing);
  const away = S.reduceStudio(undone, { type: "SWITCH_COMP", id: "still" });
  check([away.activeCompId, away.selectedIds, away.undoStack, away.redoStack]).toEqual(["still", [], [], []]);
  check(S.reduceStudio(away, { type: "SWITCH_COMP", id: "still" })).toBe(away);
  check(S.reduceStudio(undone, { type: "SWITCH_COMP", id: "ghost" })).toBe(undone);
});

counted("LOAD_SIDECAR fills the comps that the sidecar names, clears the stacks and sets nextId", () => {
  const base = S.reduceStudio(S.reduceStudio(studio({ frame: 20 }), { type: "ADD_LAYER", kind: "text" }), { type: "MARK_SAVED" });
  check(base.dirty).toBe(false);
  const loaded = S.reduceStudio(base, { type: "LOAD_SIDECAR", json: FIXTURE });
  check([loaded.documents.reel.layers.length, loaded.documents.still.layers.length, loaded.documents.reel.markers]).toEqual([6, 1, [{ frame: 12, label: "Intro" }, { frame: 50, label: "" }]]);
  check([loaded.selectedIds, loaded.undoStack, loaded.redoStack, loaded.dirty, loaded.nextId, loaded.frame]).toEqual([[], [], [], false, 1, 20]);
  const partial = S.reduceStudio(studio(), { type: "LOAD_SIDECAR", json: { format: 1, compositions: { still: { layers: [{ id: "layer-41", kind: "badge", text: "X" }] } } } });
  check([partial.documents.still.layers[0].id, partial.documents.reel.layers.length, partial.nextId]).toEqual(["layer-41", 0, 42]);
  check(() => S.reduceStudio(studio(), { type: "LOAD_SIDECAR", json: "{ not json" })).toThrow("the sidecar is not JSON");
  const dirty = S.reduceStudio(S.reduceStudio(loaded, { type: "ADD_LAYER", kind: "text" }), { type: "MARK_SAVED" });
  check([dirty.dirty, layersOf(dirty)[6].id]).toEqual([false, "layer-1"]);
});

counted("dirty is derived from the saved documents: an undo back to them cleans, a redo dirties, a selection never dirties", () => {
  const origin = studio();
  const added = S.reduceStudio(origin, { type: "ADD_LAYER", kind: "text" });
  const undone = S.reduceStudio(added, { type: "UNDO" });
  check(undone.dirty).toBe(false);
  check([added.dirty, added.saved, undone.saved]).toEqual([true, origin.documents, origin.documents]);
  check(S.reduceStudio(undone, { type: "REDO" }).dirty).toBe(true);
  const fresh = S.reduceStudio(smallState(), { type: "LOAD_COMPS", comps: [MAIN, SECOND] });
  check([fresh.dirty, fresh.saved]).toEqual([false, null]);
  const keyed = S.reduceStudio(fresh, { type: "ADD_LAYER", kind: "text" });
  check([keyed.dirty, keyed.saved]).toEqual([true, null]);
  check(S.reduceStudio(keyed, { type: "UNDO" }).dirty).toBe(false);
  const flagged = S.reduceStudio(fresh, { type: "ADD_MARKER", frame: 1 });
  const flagUndone = S.reduceStudio(flagged, { type: "UNDO" });
  check([flagged.dirty, flagUndone.dirty, flagUndone.saved, S.reduceStudio(flagUndone, { type: "REDO" }).dirty]).toEqual([true, false, null, true]);
  const saved = S.reduceStudio(added, { type: "MARK_SAVED" });
  check([saved.dirty, saved.saved]).toEqual([false, saved.documents]);
  check(S.reduceStudio(saved, { type: "MARK_SAVED" })).toBe(saved);
  check(S.reduceStudio(saved, { type: "MARK_SAVED", documents: saved.documents })).toBe(saved);
  check(S.reduceStudio(added, { type: "MARK_SAVED", documents: added.documents })).toEqual(saved);
  // why: the store marks saved the documents it wrote, which can be the window of an earlier moment; dirty is then that window against them.
  const overtaken = S.reduceStudio(undone, { type: "MARK_SAVED", documents: added.documents });
  check([overtaken.dirty, overtaken.saved === added.documents, S.reduceStudio(overtaken, { type: "REDO" }).dirty]).toEqual([true, true, false]);
  check(S.reduceStudio(saved, { type: "MARK_SAVED", documents: origin.documents }).dirty).toBe(true);
  const moved = S.reduceStudio(saved, { type: "MOVE_SELECTED", dx: 10, dy: 0 });
  check([moved.dirty, moved.saved]).toEqual([true, saved.documents]);
  const back = S.reduceStudio(moved, { type: "UNDO" });
  check([back.dirty, back.undoStack.length, back.redoStack.length]).toEqual([false, 1, 1]);
  check([S.reduceStudio(back, { type: "REDO" }).dirty, S.reduceStudio(S.reduceStudio(back, { type: "UNDO" }), { type: "UNDO" }).dirty]).toEqual([true, true]);
  const returned = S.reduceStudio(moved, { type: "MOVE_SELECTED", dx: -10, dy: 0 });
  check([returned.dirty, returned.undoStack.length]).toEqual([false, 3]);
  const selected = S.reduceStudio(saved, { type: "SELECT_LAYER", id: "layer-1" });
  check([selected.dirty, S.reduceStudio(selected, { type: "CLEAR_SELECTION" }).dirty]).toEqual([false, false]);
  const marked = S.reduceStudio(selected, { type: "ADD_MARKER", frame: 3 });
  check([marked.dirty, S.reduceStudio(S.reduceStudio(marked, { type: "MARK_SAVED" }), { type: "DELETE_MARKER", frame: 3 }).dirty]).toEqual([true, true]);
  const reloaded = S.reduceStudio(S.reduceStudio(marked, { type: "MOVE_SELECTED", dx: 1, dy: 0 }), { type: "LOAD_SIDECAR", json: EMPTY_SIDECAR });
  check([reloaded.dirty, reloaded.saved]).toEqual([false, reloaded.documents]);
  check(S.reduceStudio(S.reduceStudio(reloaded, { type: "ADD_LAYER", kind: "badge" }), { type: "UNDO" }).dirty).toBe(false);
  for (const action of [{ type: "SEEK", frame: 9 }, { type: "SET_TAB", tab: "layers" }, { type: "TOGGLE_LOOP" }, { type: "SET_ZOOM", zoom: 2 }, { type: "BEGIN_GESTURE" }, { type: "END_GESTURE" }] as S.StudioAction[]) {
    check(S.reduceStudio(moved, action).dirty).toBe(true);
  }
});

counted("SYNC_PLAYBACK applies only the fields it is given and follows the player's composition", () => {
  const base = studio({ frame: 10, playing: true, loop: false, rate: 1, inFrame: 4, outFrame: 9, selectedIds: ["gone"] });
  const seeked = S.reduceStudio(base, { type: "SYNC_PLAYBACK", frame: 500 });
  check([seeked.frame, seeked.playing, seeked.inFrame, seeked.outFrame, seeked.selectedIds, seeked.dirty]).toEqual([119, true, 4, 9, ["gone"], false]);
  check(S.reduceStudio(base, { type: "SYNC_PLAYBACK", frame: 10 })).toBe(base);
  check(S.reduceStudio(base, { type: "SYNC_PLAYBACK", frame: 3.2 }).frame).toBe(3);
  const paused = S.reduceStudio(base, { type: "SYNC_PLAYBACK", playing: false, rate: 0.5, loop: true });
  check([paused.playing, paused.rate, paused.loop, paused.frame]).toEqual([false, 0.5, true, 10]);
  check(S.reduceStudio(base, { type: "SYNC_PLAYBACK", rate: 3 }).rate).toBe(1);
  const marks = S.reduceStudio(base, { type: "SYNC_PLAYBACK", inFrame: 100, outFrame: 2 });
  check([marks.inFrame, marks.outFrame]).toEqual([100, 100]);
  const cleared = S.reduceStudio(base, { type: "SYNC_PLAYBACK", inFrame: null, outFrame: null });
  check([cleared.inFrame, cleared.outFrame]).toEqual([null, null]);
  const switched = S.reduceStudio(S.reduceStudio(base, { type: "ADD_LAYER", kind: "text" }), { type: "SYNC_PLAYBACK", compId: "still", frame: 70 });
  check([switched.activeCompId, switched.frame, switched.inFrame, switched.outFrame, switched.selectedIds, switched.undoStack]).toEqual(["still", 59, 4, 9, [], []]);
  check(S.reduceStudio(base, { type: "SYNC_PLAYBACK", compId: "ghost" })).toBe(base);
});

counted("BEGIN_GESTURE and END_GESTURE coalesce a drag into one undo step", () => {
  const base = withLayers([layer("a")], { selectedIds: ["a"] });
  const begun = S.reduceStudio(base, { type: "BEGIN_GESTURE" });
  check([begun.gesture, begun.dirty, begun.undoStack]).toEqual([{ pushed: false }, false, []]);
  check(S.reduceStudio(begun, { type: "BEGIN_GESTURE" })).toBe(begun);
  const first = S.reduceStudio(begun, { type: "MOVE_SELECTED", dx: 3, dy: 0 });
  const second = S.reduceStudio(first, { type: "MOVE_SELECTED", dx: 2, dy: 1 });
  const nudged = S.reduceStudio(second, { type: "NUDGE_SELECTED", dx: 0, dy: 0 });
  const third = S.reduceStudio(nudged, { type: "MOVE_SELECTED", dx: 0, dy: 10 });
  check([layersOf(third)[0].x, layersOf(third)[0].y, third.undoStack.length, third.gesture, third.dirty]).toEqual([5, 11, 1, { pushed: true }, true]);
  check(pick(S.reduceStudio(third, { type: "UNDO" }))).toBe(pick(base));
  const ended = S.reduceStudio(third, { type: "END_GESTURE" });
  check([ended.gesture, ended.undoStack.length]).toEqual([null, 1]);
  check(S.reduceStudio(ended, { type: "END_GESTURE" })).toBe(ended);
  check(S.reduceStudio(S.reduceStudio(ended, { type: "MOVE_SELECTED", dx: 1, dy: 0 }), { type: "UNDO" }).undoStack.length).toBe(1);
  const empty = S.reduceStudio(S.reduceStudio(begun, { type: "MOVE_SELECTED", dx: 0, dy: 0 }), { type: "END_GESTURE" });
  check(empty).toEqual(base);
  check(S.reduceStudio(begun, { type: "MOVE_SELECTED", dx: 0, dy: 0 })).toBe(begun);
  const undone = S.reduceStudio(S.reduceStudio(third, { type: "UNDO" }), { type: "UNDO" });
  check(undone.undoStack.length).toBe(0);
  check(S.reduceStudio(third, { type: "UNDO" }).gesture).toBeNull();
  check(S.reduceStudio(begun, { type: "UNDO" })).toBe(begun);
});

counted("unknown or malformed actions throw naming the action type", () => {
  throws({ type: "NOPE" }, 'unknown studio action "NOPE"');
  throws({ type: "SEEK", frame: "3" }, 'invalid studio action "SEEK": frame must be a number');
  throws({ type: "LOAD_COMPS", comps: {} }, 'invalid studio action "LOAD_COMPS": comps must be an array');
  check(S.reduceStudio(studio({ frame: 7 }), { type: "SEEK", frame: Number.NaN }).frame).toBe(0);
  throws({ type: "UPDATE_LAYER", id: "a" }, 'invalid studio action "UPDATE_LAYER": patch is required');
  throws({ type: "MOVE_SELECTED", dx: "1", dy: 1 }, 'invalid studio action "MOVE_SELECTED": dx must be a number');
  throws(null, 'unknown studio action "null"');
  throws("SEEK", 'unknown studio action "SEEK"');
});

counted("ease, sample and transitionProgress follow the Rust formulas", () => {
  check(S.ease("linear", 0.5)).toBe(0.5);
  check(S.ease("easeIn", 0.5)).toBe(0.125);
  check(S.ease("easeOut", 0.5)).toBe(0.875);
  check(S.ease("easeInOut", 0.25)).toBe(0.0625);
  check(S.ease("easeInOut", 0.75)).toBe(1 - 0.125 / 2);
  check(S.ease("spring", 0)).toBe(0);
  check(S.ease("spring", 1)).toBe(1);
  check(Math.abs(S.ease("spring", 0.5) - 1)).toBeLessThan(0.06);
  check(S.ease("spring", 0.4)).toBeGreaterThan(1);
  check(S.ease("easeIn", 1)).toBe(1);
  const x = ([{ frame: 24, value: 400, easing: "linear" }, { frame: 0, value: 100, easing: "easeOut" }] as S.Keyframe[]).sort((a, b) => a.frame - b.frame);
  check(S.sample(x, 0, 50)).toBe(100);
  expectClose(S.sample(x, 12, 50), 100 + 300 * S.ease("easeOut", 0.5), "sample mid");
  check(S.sample(x, 24, 50)).toBe(400);
  check(S.sample(x, 40, 50)).toBe(400);
  check(S.sample([], 3, 50)).toBe(50);
  check(S.sample(undefined, 3, 50)).toBe(50);
  const fade: S.StudioTransition = { kind: "fade", duration: 6, easing: "linear" };
  check(S.transitionProgress(fade, 0, 20, false)).toBe(0);
  check(S.transitionProgress(fade, 3, 20, false)).toBe(0.5);
  check(S.transitionProgress(fade, 6, 20, false)).toBeNull();
  check(S.transitionProgress(fade, 13, 20, true)).toBeNull();
  check(S.transitionProgress(fade, 14, 20, true)).toBe(1);
  expectClose(S.transitionProgress(fade, 15, 20, true) ?? 0, 5 / 6, "leave 15");
  expectClose(S.transitionProgress(fade, 17, 20, true) ?? 0, 0.5, "leave 17");
  expectClose(S.transitionProgress(fade, 19, 20, true) ?? 0, 1 / 6, "leave 19");
  check(S.transitionProgress({ ...fade, duration: 40 }, 0, 20, true)).toBe(1);
  check(S.transitionProgress({ ...fade, duration: 40 }, 10, 20, true)).toBe(0.5);
  check(S.transitionProgress(fade, 0, 0, false)).toBeNull();
});

counted("evalLayerAtFrame places the fixture layers as computed by hand", () => {
  const state = fixtureState();
  const comp = REEL;
  const at = (id: string, frame: number): S.PlacedLayer | null => S.evalLayerAtFrame(state.documents.reel.layers.find((item) => item.id === id)!, frame, comp);
  const title5 = at("title", 5)!;
  check([title5.local, title5.left, title5.top, title5.width, title5.height, title5.opacity, title5.scale, title5.rotation, title5.blur, title5.wipe, title5.iris]).toEqual([5, 86.25, 187.5, 400, 90, 0.5, 1, 0, 0, null, null]);
  expectClose(title5.left, 86.25, "title 5 left");
  expectClose(title5.top, 187.5, "title 5 top");
  expectClose(title5.opacity, 0.5, "title 5 opacity");
  const title20 = at("title", 20)!;
  check([title20.left, title20.top, title20.opacity]).toEqual([120, 60, 1]);
  const title38 = at("title", 38)!;
  expectClose(title38.left, 120 + 80 * (18 / 19) ** 3, "title 38 left");
  expectClose(at("title", 39)!.left, 200, "title 39 rests on its last keyframe");
  expectClose(title38.top, 60, "title 38 top");
  expectClose(title38.opacity, 0.5 ** 3 / 2, "title 38 opacity");
  check(at("title", 0)).toBeNull();
  check(at("title", 40)).toBeNull();
  check(at("title", -1)).toBeNull();
  const bar5 = at("shape-1", 15)!;
  expectClose(bar5.top, 500 - 0.125 * 524, "bar slides in from above");
  expectClose(bar5.left, 20, "bar left");
  expectClose(bar5.rotation, (45 * 5) / 29, "bar rotation");
  expectClose(bar5.opacity, 0.9, "bar opacity");
  const bar25 = at("shape-1", 35)!;
  expectClose(bar25.left, 20 - 0.875 * 320, "bar leaves to the left");
  expectClose(bar25.top, 500, "bar top stays");
  expectClose(bar25.opacity, 0.225, "bar leaving opacity");
  check(bar25.top).toBeLessThan(500 + 0.000001);
  check(bar5.top).toBeLessThan(500);
  check(at("shape-1", 10)).toBeNull();
  expectClose(at("badge-1", 10)!.scale, 1.029209688, "badge pop scale");
  let peak = 0;
  for (let frame = 0; frame < 120; frame++) peak = Math.max(peak, at("badge-1", frame)?.scale ?? 0);
  check(peak).toBeGreaterThan(1.05);
  check(at("badge-1", 5)).toBeNull();
  check(at("star", 0)).toBeNull();
  expectClose(at("star", 7)!.iris!, 34.494240135, "star iris radius");
  const star55 = at("star", 55)!;
  check([star55.blur, star55.opacity, star55.iris]).toEqual([12, 0.75, null]);
  check(at("arrow", 20)).toBeNull();
  check(at("arrow", 24)!.wipe).toBe(0.875);
  expectClose(at("arrow", 27)!.wipe!, 1 - (1 / 8) ** 3, "arrow wipe near the end");
  check(at("arrow", 28)!.wipe).toBeNull();
  check(at("watermark", 0)).toMatchObject({ left: 40, top: 1000, opacity: 0.6 });
  const hidden = S.evalLayerAtFrame({ ...state.documents.reel.layers[0], visible: false }, 5, comp);
  check(hidden).toBeNull();
  const bounds = S.layerBounds({ ...title5, scale: 2 });
  check([bounds.left, bounds.top, bounds.right, bounds.bottom]).toEqual([86.25 - 200, 187.5 - 45, 86.25 + 600, 187.5 + 135]);
  check(S.selectionBounds([])).toBeNull();
  check(S.selectionBounds([{ left: 0, top: 0, right: 10, bottom: 10 }, { left: -5, top: 4, right: 5, bottom: 20 }])).toEqual({ left: -5, top: 0, right: 10, bottom: 20 });
});

counted("the fixture parses, round-trips through the sidecar and serialises to its canonical form", () => {
  const parsed = S.parseStudioSidecar(FIXTURE, fpsOf);
  check(Object.keys(parsed)).toEqual(["reel", "still"]);
  check(parsed.reel.layers.map((item) => item.id)).toEqual(["title", "badge-1", "shape-1", "star", "arrow", "watermark"]);
  check(parsed.reel.layers[0].keyframes.x).toEqual([
    { frame: 0, value: 40, easing: "easeOut" },
    { frame: 20, value: 120, easing: "easeIn" },
    { frame: 39, value: 200, easing: "linear" },
  ]);
  check(parsed.reel.layers[2].transitionIn).toEqual({ kind: "slideDown", duration: 10, easing: "easeOut" });
  check(parsed.reel.layers[2].transitionOut).toEqual({ kind: "slideRight", duration: 10, easing: "easeOut" });
  check(parsed.reel.layers[0].text).toEqual({ text: "Reel", fontFamily: "Space Grotesk", fontSize: 64, fontWeight: 700, letterSpacing: -1, lineHeight: 1.1, align: "left", color: "#ffffff", fontStyle: "normal", textTransform: "none", textDecoration: "none", maxWidth: null });
  check(parsed.reel.layers[0].shadow).toBeNull();
  check(parsed.reel.layers[3].box).toEqual({ fill: "#34d399", stroke: null, strokeWidth: 0, radius: null });
  check(parsed.reel.layers[4].box).toMatchObject({ stroke: "#a78bfa", strokeWidth: 4 });
  check(parsed.reel.layers[5]).toMatchObject({ locked: true, opacity: 0.6, text: { fontWeight: 500 } });
  check(parsed.reel.markers).toEqual([{ frame: 12, label: "Intro" }, { frame: 50, label: "" }]);
  check(parsed.still.layers[0]).toMatchObject({ id: "pill", shape: "ellipse", duration: 30, box: { fill: "#86aaff", stroke: null, strokeWidth: 0, radius: null } });
  const state = fixtureState();
  const canonical = json(S.serializeStudioSidecar(state));
  const text = S.sidecarText(S.serializeStudioSidecar(state));
  check(text.endsWith("}\n")).toBe(true);
  check(text).toBe(`${JSON.stringify(S.serializeStudioSidecar(state), null, 2)}\n`);
  const reparsed = S.parseStudioSidecar(text, fpsOf);
  check(json(S.serializeStudioSidecar(studio({ documents: { reel: reparsed.reel, still: reparsed.still } })))).toBe(canonical);
  check(json(S.serializeStudioSidecar(studio({ documents: { reel: parsed.reel, still: parsed.still } })))).toBe(canonical);
  check(S.parseStudioSidecar(JSON.parse(FIXTURE), fpsOf)).toEqual(parsed);
  check(S.parseStudioSidecar(FIXTURE, fpsOf)).toEqual(parsed);
  const object = S.serializeStudioSidecar(state);
  check(object.format).toBe(1);
  check(Object.keys(object.compositions)).toEqual(["reel", "still"]);
  check(object.compositions.reel.markers).toEqual([{ frame: 12, label: "Intro" }, { frame: 50, label: "" }]);
  check(Object.keys(object.compositions.still)).toEqual(["layers"]);
  check(Object.keys(JSON.parse(text).compositions.reel)).toEqual(["layers", "markers"]);
  check(markersOf(S.reduceStudio(studio(), { type: "LOAD_SIDECAR", json: text }))).toEqual(parsed.reel.markers);
  check(json(S.serializeLayer(parsed.reel.layers[0]))).toBe(json(S.serializeLayer(reparsed.reel.layers[0])));
  const title = S.serializeLayer(parsed.reel.layers[0]);
  check(Object.keys(title)).toEqual(["id", "kind", "name", "visible", "locked", "from", "duration", "x", "y", "width", "height", "rotation", "opacity", "scale", "shadow", "keyframes", "transitionIn", "transitionOut", "text", "fontFamily", "fontSize", "fontWeight", "letterSpacing", "lineHeight", "align", "color"]);
  check(Object.keys(S.serializeLayer(parsed.reel.layers[1]))).toEqual(["id", "kind", "name", "visible", "locked", "from", "duration", "x", "y", "width", "height", "rotation", "opacity", "scale", "shadow", "keyframes", "transitionIn", "transitionOut", "text", "fontFamily", "fontSize", "fontWeight", "letterSpacing", "lineHeight", "align", "color", "fill", "stroke", "strokeWidth", "radius", "padding"]);
  check(Object.keys(S.serializeLayer(parsed.reel.layers[2]))).toEqual(["id", "kind", "name", "visible", "locked", "from", "duration", "x", "y", "width", "height", "rotation", "opacity", "scale", "shadow", "keyframes", "transitionIn", "transitionOut", "fill", "stroke", "strokeWidth", "radius", "shape"]);
  check(Object.keys(S.serializeLayer(parsed.reel.layers[3]))).not.toContain("radius");
  check(S.serializeLayer(parsed.reel.layers[4]).opacity).toBe(1);
  check(json(S.serializeLayer(parsed.reel.layers[1]).keyframes)).toBe('{"scale":[{"frame":0,"value":0.8,"easing":"spring"},{"frame":12,"value":1,"easing":"linear"}]}');
  check(S.serializeLayer(parsed.reel.layers[5]).shadow).toBeNull();
  const coloured = S.serializeLayer({ ...parsed.reel.layers[0], shadow: { color: "#AbCdEf80", x: 2, y: -0, blur: 3.5 } });
  check(coloured.shadow).toEqual({ color: "#abcdef80", x: 2, y: 0, blur: 3.5 });
  check(S.serializeStudioSidecar(studio(), ["still", "reel", "still"]).compositions).toEqual(S.serializeStudioSidecar(studio()).compositions);
});

counted("parse rejects every violation naming the field, as Rust does", () => {
  const cases: [unknown, string][] = [
    [{ layers: [], extra: 1 }, "document.extra"],
    [{ layers: {} }, "document.layers"],
    [[], "document must be a JSON object"],
    [{ layers: [{ id: "l_1", kind: "text", colour: "#fff" }] }, "layers[0].colour is not a layer field"],
    [{ layers: [{ id: "l_1", kind: "label" }] }, 'layers[0].kind must be text, shape, badge or image, got "label"'],
    [{ layers: [{ id: "l_1" }] }, "layers[0].kind must be text, shape, badge or image"],
    [{ layers: [{ kind: "text" }] }, "layers[0].id is required"],
    [{ layers: [{ id: "bad id!", kind: "text" }] }, "layers[0].id may use letters, digits, _ and - only"],
    [{ layers: [{ id: "l_1", kind: "text" }, { id: "l_1", kind: "shape", shape: "rect" }] }, 'layers[1].id "l_1" is used by an earlier layer'],
    [{ layers: [{ id: "l_1", kind: "text", opacity: 1.5 }] }, "layers[0].opacity must be between 0 and 1, got 1.5"],
    [{ layers: [{ id: "l_1", kind: "text", opacity: -0.1 }] }, "layers[0].opacity must be between 0 and 1, got -0.1"],
    [{ layers: [{ id: "l_1", kind: "text", scale: 0 }] }, "layers[0].scale must be between 0.01 and 100, got 0"],
    [{ layers: [{ id: "l_1", kind: "text", scale: 100.5 }] }, "layers[0].scale must be between 0.01 and 100, got 100.5"],
    [{ layers: [{ id: "l_1", kind: "text", width: 0 }] }, "layers[0].width must be above 0, got 0"],
    [{ layers: [{ id: "l_1", kind: "text", x: 1e39 }] }, "layers[0].x must be a finite number"],
    [{ layers: [{ id: "l_1", kind: "text", x: null }] }, "layers[0].x must be a number"],
    [{ layers: [{ id: "l_1", kind: "text", y: "12" }] }, "layers[0].y must be a number"],
    [{ layers: [{ id: "l_1", kind: "text", x: 100001 }] }, "layers[0].x must be between -100000 and 100000, got 100001"],
    [{ layers: [{ id: "l_1", kind: "text", rotation: 36001 }] }, "layers[0].rotation must be between -36000 and 36000, got 36001"],
    [{ layers: [{ id: "l_1", kind: "text", duration: 0 }] }, "layers[0].duration must be at least 1"],
    [{ layers: [{ id: "l_1", kind: "text", from: -1 }] }, "layers[0].from must be a whole number"],
    [{ layers: [{ id: "l_1", kind: "text", from: 1.5 }] }, "layers[0].from must be a whole number"],
    [{ layers: [{ id: "l_1", kind: "text", from: 10000001 }] }, "layers[0].from must be at most 10000000, got 10000001"],
    [{ layers: [{ id: "l_1", kind: "text", fontWeight: 650 }] }, "layers[0].fontWeight must be 100 to 900 in steps of 100, got 650"],
    [{ layers: [{ id: "l_1", kind: "text", fontWeight: 50 }] }, "layers[0].fontWeight must be 100 to 900 in steps of 100, got 50"],
    [{ layers: [{ id: "l_1", kind: "text", fontFamily: "x".repeat(41) }] }, "layers[0].fontFamily must be 1 to 40 characters, got 41"],
    [{ layers: [{ id: "l_1", kind: "text", fontFamily: "Comic\nSans" }] }, "layers[0].fontFamily must hold printable characters only"],
    [{ layers: [{ id: "l_1", kind: "text", fontSize: 0 }] }, "layers[0].fontSize must be between 1 and 2000, got 0"],
    [{ layers: [{ id: "l_1", kind: "text", fontSize: 2001 }] }, "layers[0].fontSize must be between 1 and 2000, got 2001"],
    [{ layers: [{ id: "l_1", kind: "text", letterSpacing: 41 }] }, "layers[0].letterSpacing must be between -20 and 40, got 41"],
    [{ layers: [{ id: "l_1", kind: "text", lineHeight: 0.4 }] }, "layers[0].lineHeight must be between 0.5 and 3, got 0.4"],
    [{ layers: [{ id: "l_1", kind: "text", align: "justify" }] }, 'layers[0].align must be one of left, center or right, got "justify"'],
    [{ layers: [{ id: "l_1", kind: "text", color: "#fff" }] }, 'layers[0].color must be #RRGGBB or #RRGGBBAA, got "#fff"'],
    [{ layers: [{ id: "l_1", kind: "text", fontStyle: "oblique" }] }, 'layers[0].fontStyle must be one of normal or italic, got "oblique"'],
    [{ layers: [{ id: "l_1", kind: "text", textTransform: "small-caps" }] }, 'layers[0].textTransform must be one of none, uppercase, lowercase or capitalize, got "small-caps"'],
    [{ layers: [{ id: "l_1", kind: "text", textDecoration: "overline" }] }, 'layers[0].textDecoration must be one of none, underline or line-through, got "overline"'],
    [{ layers: [{ id: "l_1", kind: "text", maxWidth: 0 }] }, "layers[0].maxWidth must be between 1 and 100000, got 0"],
    [{ layers: [{ id: "l_1", kind: "text", visible: "yes" }] }, "layers[0].visible must be true or false"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "hexagon" }] }, 'layers[0].shape must be one of rect, ellipse, triangle, star, line or arrow, got "hexagon"'],
    [{ layers: [{ id: "l_1", kind: "shape", strokeWidth: 201 }] }, "layers[0].strokeWidth must be between 0 and 200, got 201"],
    [{ layers: [{ id: "l_1", kind: "badge", padding: 401 }] }, "layers[0].padding must be between 0 and 400, got 401"],
    [{ layers: [{ id: "l_1", kind: "shape", radius: 401 }] }, "layers[0].radius must be between 0 and 400, got 401"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: "red" }] }, 'layers[0].fill must be #RRGGBB or #RRGGBBAA, got "red"'],
    [{ layers: [{ id: "l_1", kind: "shape", fill: 5 }] }, "layers[0].fill must be a JSON object"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { stops: GRADIENT.stops } }] }, "layers[0].fill.angle is required"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, angle: 361 } }] }, "layers[0].fill.angle must be between 0 and 360, got 361"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, extra: 1 } }] }, "layers[0].fill.extra is not a studio document field"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: "x" } }] }, "layers[0].fill.stops must be an array of 2 to 8 stops"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: GRADIENT.stops.slice(0, 1) } }] }, "layers[0].fill.stops must hold 2 to 8 stops, got 1"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: Array.from({ length: 9 }, (_, i) => ({ at: i / 8, color: "#000000" })) } }] }, "layers[0].fill.stops must hold 2 to 8 stops, got 9"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: [{ at: 0.1, color: "#000000" }, { at: 1, color: "#ffffff" }] } }] }, "layers[0].fill.stops must start at 0 and end at 1"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: [{ at: 0, color: "#000000" }, { at: 0.5, color: "#ffffff" }, { at: 0.5, color: "#ffffff" }, { at: 1, color: "#000000" }] } }] }, "layers[0].fill.stops must increase from 0 to 1"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: [{ at: 0, color: "#000000" }, { at: 1, color: "#fff" }] } }] }, 'layers[0].fill.stops[1].color must be #RRGGBB or #RRGGBBAA, got "#fff"'],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: [{ at: 0, color: "#000000" }, { color: "#ffffff" }] } }] }, "layers[0].fill.stops[1].at is required"],
    [{ layers: [{ id: "l_1", kind: "shape", fill: { ...GRADIENT, stops: [{ at: 0, color: "#000000" }, { at: 1, color: "#ffffff", opacity: 1 }] } }] }, "layers[0].fill.stops[1].opacity is not a studio document field"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "ellipse", fill: GRADIENT }] }, "layers[0].fill gradients are for rect and badge"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "star", starPoints: 2 }] }, "layers[0].starPoints must be 3 to 24, got 2"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "star", starPoints: 25 }] }, "layers[0].starPoints must be 3 to 24, got 25"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "star", starPoints: 2.5 }] }, "layers[0].starPoints must be a whole number"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "star", starInner: 0.04 }] }, "layers[0].starInner must be between 0.05 and 0.95, got 0.04"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "arrow", headLength: 3 }] }, "layers[0].headLength must be between 4 and 120, got 3"],
    [{ layers: [{ id: "l_1", kind: "shape", shape: "arrow", headAngle: 81 }] }, "layers[0].headAngle must be between 5 and 80, got 81"],
    [{ layers: [{ id: "l_1", kind: "shape", blend: "dodge" }] }, 'layers[0].blend must be one of a CSS mix-blend-mode name, got "dodge"'],
    [{ layers: [{ id: "l_1", kind: "shape", blur: 101 }] }, "layers[0].blur must be between 0 and 100, got 101"],
    [{ layers: [{ id: "l_1", kind: "shape", backdropBlur: 101 }] }, "layers[0].backdropBlur must be between 0 and 100, got 101"],
    [{ layers: [{ id: "l_1", kind: "image", src: "/abs/logo.png" }] }, 'layers[0].src must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got "/abs/logo.png"'],
    [{ layers: [{ id: "l_1", kind: "image", src: "assets/logo.svg" }] }, 'layers[0].src must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got "assets/logo.svg"'],
    [{ layers: [{ id: "l_1", kind: "image", src: "assets/../logo.png" }] }, 'layers[0].src must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got "assets/../logo.png"'],
    [{ layers: [{ id: "l_1", kind: "image", src: "assets//logo.png" }] }, 'layers[0].src must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got "assets//logo.png"'],
    [{ layers: [{ id: "l_1", kind: "image", src: "C:\\logo.png" }] }, 'layers[0].src must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got "C:\\\\logo.png"'],
    [{ layers: [{ id: "l_1", kind: "image", src: "logo" }] }, 'layers[0].src must be a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file, got "logo"'],
    [{ layers: [{ id: "l_1", kind: "image", src: "a".repeat(513) + ".png" }] }, "layers[0].src must be 1 to 512 characters, got 517"],
    [{ layers: [{ id: "l_1", kind: "image", fit: "stretch" }] }, 'layers[0].fit must be one of fill, cover, contain, none or scale-down, got "stretch"'],
    [{ layers: [{ id: "l_1", kind: "image" }] }, "layers[0].src is required on an image layer"],
    [{ layers: [{ id: "l_1", kind: "shape", shadow: { color: "#000000", blur: 201 } }] }, "layers[0].shadow.blur must be between 0 and 200, got 201"],
    [{ layers: [{ id: "l_1", kind: "shape", shadow: { color: "#000000", spread: 1 } }] }, "layers[0].shadow.spread is not a studio document field"],
    [{ layers: [{ id: "l_1", kind: "shape", shadow: { x: 1 } }] }, "layers[0].shadow.color is required"],
    [{ layers: [{ id: "l_1", kind: "shape", shadow: 5 }] }, "layers[0].shadow must be a JSON object"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: [{ frame: 0, value: 0 }, { frame: 0, value: 1 }] } }] }, "layers[0].keyframes.x holds two keyframes at one frame"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: [] } }] }, "layers[0].keyframes.x must hold 1 to 512 keyframes, got 0"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: Array.from({ length: 513 }, (_, i) => ({ frame: i, value: i })) } }] }, "layers[0].keyframes.x must hold 1 to 512 keyframes, got 513"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: [{ frame: 10000001, value: 0 }] } }] }, "layers[0].keyframes.x[0].frame must be at most 10000000, got 10000001"],
    [{ layers: [{ id: "l_1", kind: "text", text: "x", keyframes: { x: [{ frame: 30, value: 0 }] } }] }, "layers[0].keyframes.x[0].frame is beyond the layer's duration"],
    [{ layers: [{ id: "l_1", kind: "text", text: "x", duration: 20, keyframes: { opacity: [{ frame: 0, value: 0 }, { frame: 20, value: 1 }] } }] }, "layers[0].keyframes.opacity[1].frame is beyond the layer's duration"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { left: [] } }] }, "layers[0].keyframes.left is not a keyframed property"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: [{ frame: 0 }] } }] }, "layers[0].keyframes.x[0].value is required"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: [{ frame: 0, value: 1, ease: "spring" }] } }] }, "layers[0].keyframes.x[0].ease is not a studio document field"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { opacity: [{ frame: 0, value: 2 }] } }] }, "layers[0].keyframes.opacity values must be between 0 and 1"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { scale: [{ frame: 0, value: -1 }] } }] }, "layers[0].keyframes.scale values must be between 0.01 and 100"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { scale: [{ frame: 0, value: 0.009 }] } }] }, "layers[0].keyframes.scale values must be between 0.01 and 100"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { scale: [{ frame: 0, value: 100.5 }] } }] }, "layers[0].keyframes.scale values must be between 0.01 and 100"],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: { x: [{ frame: 0, value: 0, easing: "bounce" }] } }] }, 'layers[0].keyframes.x[0].easing must be one of linear, easeIn, easeOut, easeInOut or spring, got "bounce"'],
    [{ layers: [{ id: "l_1", kind: "text", keyframes: null }] }, "layers[0].keyframes must be a JSON object"],
    [{ layers: [{ id: "l_1", kind: "text", transitionIn: { kind: "zoom" } }] }, 'layers[0].transitionIn.kind must be one of fade, slideUp, slideDown, slideLeft, slideRight, scalePop, blur, wipe or circleIris, got "zoom"'],
    [{ layers: [{ id: "l_1", kind: "text", transitionIn: { kind: "fade", duration: 0 } }] }, "layers[0].transitionIn.duration must be 1 to 240 frames, got 0"],
    [{ layers: [{ id: "l_1", kind: "text", transitionIn: { kind: "fade", duration: 241 } }] }, "layers[0].transitionIn.duration must be 1 to 240 frames, got 241"],
    [{ layers: [{ id: "l_1", kind: "text", transitionIn: { kind: "fade", speed: 2 } }] }, "layers[0].transitionIn.speed is not a studio document field"],
    [{ layers: [{ id: "l_1", kind: "text", transitionIn: "fade" }] }, "layers[0].transitionIn must be a JSON object"],
    [{ layers: [{ id: "l_1", kind: "text", transitionOut: { duration: 4 } }] }, "layers[0].transitionOut.kind is required"],
    [{ layers: [{ id: "l_1", kind: "text", transitionOut: { kind: "wipe", easing: "snap" } }] }, 'layers[0].transitionOut.easing must be one of linear, easeIn, easeOut, easeInOut or spring, got "snap"'],
    [{ layers: [], markers: 5 }, "document.markers must be an array of markers"],
    [{ layers: [], markers: {} }, "document.markers must be an array of markers"],
    [{ layers: [], markers: [5] }, "document.markers[0] must be a JSON object"],
    [{ layers: [], markers: [{ label: "x" }] }, "document.markers[0].frame is required"],
    [{ layers: [], markers: [{ frame: 1.5 }] }, "document.markers[0].frame must be a whole number"],
    [{ layers: [], markers: [{ frame: 1, extra: 1 }] }, "document.markers[0].extra is not a studio document field"],
    [{ layers: [], markers: [{ frame: 1, label: 5 }] }, "document.markers[0].label must be a string"],
    [{ layers: [], markers: [{ frame: 1, label: "x".repeat(121) }] }, "document.markers[0].label must be 0 to 120 characters, got 121"],
    [{ layers: [], markers: [{ frame: 1, label: "a\tb" }] }, "document.markers[0].label must hold no control characters"],
    [{ layers: [], markers: [{ frame: 3 }, { frame: 3 }] }, "document.markers[1] is on the frame of document.markers[0]"],
    [{ layers: [], markers: [{ frame: 9 }, { frame: 3 }, { frame: 9 }] }, "document.markers[2] is on the frame of document.markers[1]"],
    [{ layers: [], markers: Array.from({ length: 1025 }, (_, i) => ({ frame: i })) }, "document.markers holds more than 1024 markers"],
    [{ layers: Array.from({ length: 1025 }, (_, i) => ({ id: `l_${i}`, kind: "text", text: "x" })) }, "document.layers holds more than 1024 layers"],
  ];
  for (const [document, needle] of cases) rejects(document, needle);
  check(cases.length).toBeGreaterThanOrEqual(100);
  check(() => S.parseStudioSidecar({ format: 2, compositions: {} }, fpsOf)).toThrow("the sidecar's format must be 1");
  check(() => S.parseStudioSidecar({ compositions: {} }, fpsOf)).toThrow("the sidecar's format must be 1");
  check(() => S.parseStudioSidecar({ format: 1 }, fpsOf)).toThrow("the sidecar names no compositions");
  check(() => S.parseStudioSidecar({ format: 1, compositions: [] }, fpsOf)).toThrow("the sidecar names no compositions");
  check(() => S.parseStudioSidecar([], fpsOf)).toThrow("sidecar must be a JSON object");
  check(() => S.parseStudioSidecar("{", fpsOf)).toThrow("the sidecar is not JSON");
  check(() => S.parseStudioSidecar({ format: 1, compositions: { reel: { layers: [{ id: "x", kind: "nope" }] } } }, fpsOf)).toThrow('reel: layers[0].kind must be text, shape, badge or image, got "nope"');
  const bulky = { layers: Array.from({ length: 520 }, (_, index) => ({ ...WEB_TEXT, id: `l_${index}`, text: "x".repeat(4000) })) };
  check(JSON.stringify(bulky).length > S.MAX_DOCUMENT_BYTES).toBe(true);
  check(() => S.parseStudioSidecar({ format: 1, compositions: { reel: { layers: [WEB_TEXT] }, extra: bulky } }, fpsOf)).toThrow(`extra: the document is ${JSON.stringify(bulky).length} bytes; the limit is ${S.MAX_DOCUMENT_BYTES}`);
  check(S.parseStudioSidecar('{"format":1,"compositions":{}}', fpsOf)).toEqual({});
  check(S.parseStudioSidecar({ format: 1, extra: true, compositions: {} }, fpsOf)).toEqual({});
  check(parseDocument({ layers: [{ id: "a", kind: "text", text: "hi", keyframes: { x: [{ frame: 3, value: 1 }, { frame: 1, value: 0 }] } }] }).layers[0].keyframes.x).toEqual([{ frame: 1, value: 0, easing: "linear" }, { frame: 3, value: 1, easing: "linear" }]);
  check(parseDocument({ layers: [{ id: "a", kind: "text", text: "hi", shadow: { color: "#000000" }, transitionIn: { kind: "wipe" }, transitionOut: null }] }).layers[0]).toMatchObject({ shadow: { color: "#000000", x: 0, y: 0, blur: 0 }, transitionIn: { kind: "wipe", duration: 12, easing: "easeOut" }, transitionOut: null });
  check(parseDocument({ markers: [{ frame: 9, label: "Last" }, { frame: 3 }] }).markers).toEqual([{ frame: 3, label: "" }, { frame: 9, label: "Last" }]);
  check(parseDocument({ layers: null, markers: null })).toEqual({ layers: [], markers: [] });
  const full = parseDocument({ layers: Array.from({ length: 1024 }, (_, i) => ({ id: `l_${i}`, kind: "text", text: "x" })), markers: Array.from({ length: 1024 }, (_, i) => ({ frame: i })) });
  check([full.layers.length, full.markers.length]).toEqual([1024, 1024]);
  check(parseDocument({ layers: [{ id: "a", kind: "text", text: "" }] }).layers[0].text?.text).toBe("");
});

counted("the sidecar limits mirror studio_edits.rs", () => {
  // why: these are the constants crates/supermotion/src/studio_edits.rs reads a sidecar with, so Save must write inside every one of them.
  check([S.MAX_LAYERS, S.MAX_UNDO, S.MAX_KEYFRAMES, S.MAX_TRANSITION, S.DEFAULT_TRANSITION, S.SIDECAR_FORMAT, S.MAX_DOCUMENT_BYTES, S.MAX_MARKER_LABEL]).toEqual([1024, 100, 512, 240, 12, 1, 2097152, 120]);
  check([S.MAX_COORDINATE, S.MAX_ROTATION, S.MAX_FRAMES, S.MAX_IMAGE_SRC, S.MIN_SCALE, S.MAX_SCALE, S.MAX_BLUR, S.MAX_SHADOW_BLUR]).toEqual([100000, 36000, 10000000, 512, 0.01, 100, 100, 200]);
  check([S.MAX_STROKE_WIDTH, S.MAX_PADDING, S.MAX_RADIUS, S.MAX_TEXT_LENGTH, S.MAX_FONT_FAMILY_LENGTH, S.MAX_FONT_SIZE, S.MAX_LETTER_SPACING, S.MAX_TEXT_WIDTH]).toEqual([200, 400, 400, 4000, 40, 2000, 40, 100000]);
  check([S.MIN_STAR_POINTS, S.MAX_STAR_POINTS, S.MIN_STAR_INNER, S.MAX_STAR_INNER, S.MIN_HEAD_LENGTH, S.MAX_HEAD_LENGTH, S.MIN_HEAD_ANGLE, S.MAX_HEAD_ANGLE]).toEqual([3, 24, 0.05, 0.95, 4, 120, 5, 80]);
  check(S.BLEND_MODES).toEqual(["normal", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity", "plus-darker", "plus-lighter"]);
  check([S.FITS, S.FONT_STYLES, S.TEXT_TRANSFORMS, S.DECORATIONS]).toEqual([
    ["fill", "cover", "contain", "none", "scale-down"],
    ["normal", "italic"],
    ["none", "uppercase", "lowercase", "capitalize"],
    ["none", "underline", "line-through"],
  ]);
  check(S.STUDIO_FONT_FAMILIES).toEqual(["Inter", "Space Grotesk", "Newsreader", "Oswald", "JetBrains Mono"]);
  check(FAMILY_40.length).toBe(40);
});

counted("every sidecar the Web Studio writes loads and serialises back unchanged", () => {
  for (const [label, document] of WEB_CASES) {
    let again: unknown;
    try {
      again = JSON.parse(json(S.serializeStudioSidecar(stateOf(sidecarOf(document)))));
      check(again).toEqual(JSON.parse(sidecarOf(document)));
    } catch (error) {
      throw new Error(`${label}: ${(error as Error).message}`);
    }
  }
  check(WEB_CASES.length).toBe(21);
  const rich = stateOf(WEB_RICH);
  check([rich.documents.reel.layers.length, rich.documents.reel.markers.length]).toEqual([6, 3]);
  check(json(S.serializeStudioSidecar(rich))).toBe(json(WEB_RICH));
  const [headline, plate, burst, pointer, tag, logo] = rich.documents.reel.layers;
  check(headline).toMatchObject({ kind: "text", blend: "plus-lighter", blur: 100, backdropBlur: 0, x: -100000, rotation: 36000, scale: 100, shadow: { x: -100000, blur: 200 }, text: { fontFamily: FAMILY_40, fontSize: 2000, fontStyle: "italic", textTransform: "capitalize", textDecoration: "line-through", maxWidth: 100000, color: "#abcdef80" }, keyframes: { scale: [{ frame: 0, value: 0.01, easing: "linear" }, { frame: 599, value: 100, easing: "spring" }] } });
  check([...headline.text!.text].length).toBe(4000);
  check(headline.keyframes.x?.length).toBe(S.MAX_KEYFRAMES);
  check(plate).toMatchObject({ kind: "shape", backdropBlur: 100, from: S.MAX_FRAMES, box: { fill: { angle: 360, stops: [{ at: 0, color: "#ff000080" }, { at: 0.5, color: "#00ff00" }, { at: 1, color: "#0000ff" }] }, stroke: "#000000", strokeWidth: 200, radius: 400 }, starPoints: 5, headLength: 24 });
  check([burst.shape, burst.starPoints, burst.starInner, burst.box?.radius, burst.blend]).toEqual(["star", 24, 0.95, null, "color-dodge"]);
  check([pointer.shape, pointer.headLength, pointer.headAngle, pointer.blur]).toEqual(["arrow", 120, 80, 0.5]);
  check(tag).toMatchObject({ kind: "badge", blend: "multiply", blur: 1.5, backdropBlur: 4, padding: 400, box: { fill: { angle: 0, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, radius: 0 }, text: { text: "", fontSize: 1, fontWeight: 100, letterSpacing: -20, lineHeight: 0.5, textTransform: "lowercase", textDecoration: "underline" }, shadow: { blur: 200 } });
  check(logo).toMatchObject({ kind: "image", src: "assets/Logo.PNG", fit: "scale-down", blend: "screen", box: { fill: null, stroke: "#ffffff40", strokeWidth: 2, radius: 12 } });
  check(Object.keys(S.serializeLayer(burst))).toEqual(["id", "kind", "name", "visible", "locked", "from", "duration", "x", "y", "width", "height", "rotation", "opacity", "scale", "shadow", "keyframes", "transitionIn", "transitionOut", "blend", "fill", "stroke", "strokeWidth", "shape", "starPoints", "starInner"]);
  check(Object.keys(S.serializeLayer(logo))).toEqual(["id", "kind", "name", "visible", "locked", "from", "duration", "x", "y", "width", "height", "rotation", "opacity", "scale", "shadow", "keyframes", "transitionIn", "transitionOut", "blend", "fill", "stroke", "strokeWidth", "radius", "src", "fit"]);
  check(Object.keys(S.serializeLayer(headline))).toEqual(["id", "kind", "name", "visible", "locked", "from", "duration", "x", "y", "width", "height", "rotation", "opacity", "scale", "shadow", "keyframes", "transitionIn", "transitionOut", "blend", "blur", "text", "fontFamily", "fontSize", "fontWeight", "letterSpacing", "lineHeight", "align", "color", "fontStyle", "textTransform", "textDecoration", "maxWidth"]);
  check(S.sidecarText(S.serializeStudioSidecar(S.initialStudioState({ comps: [REEL], activeCompId: "reel", documents: S.parseStudioSidecar(sidecarOf({ layers: [{ ...WEB_RECT, shape: "ellipse", blend: "normal", blur: 0, backdropBlur: 7 }], markers: [{ frame: 3, label: "a\u00e9" }] }), fpsOf) })))).not.toMatch(/"blend"|"blur"|"backdropBlur"|"radius"/);
  const defaults = S.defaultLayer("image", "rect", 30);
  check(defaults).toMatchObject({ kind: "image", name: "Image", width: 240, height: 240, blend: "normal", blur: 0, backdropBlur: 0, src: null, fit: "fill", starPoints: 5, starInner: 0.45, headLength: 24, headAngle: 30, box: { fill: null, stroke: null, strokeWidth: 0, radius: 12 }, text: null, padding: null });
  check(S.defaultLayer("badge", "rect", 30).text).toEqual({ text: "Badge", fontFamily: "Inter", fontSize: 20, fontWeight: 600, letterSpacing: 0, lineHeight: 1.2, align: "center", color: "#0b0d11", fontStyle: "normal", textTransform: "none", textDecoration: "none", maxWidth: null });
});

counted("markers survive Save and come back sorted, with or without a label", () => {
  const loaded = stateOf(sidecarOf({ layers: [WEB_TEXT], markers: [{ frame: 40, label: "Outro" }, { frame: 10 }] }));
  check(loaded.documents.reel.markers).toEqual([{ frame: 10, label: "" }, { frame: 40, label: "Outro" }]);
  const text = S.sidecarText(S.serializeStudioSidecar(loaded));
  check(JSON.parse(text).compositions.reel.markers).toEqual([{ frame: 10, label: "" }, { frame: 40, label: "Outro" }]);
  check(JSON.parse(S.sidecarText(S.serializeStudioSidecar(stateOf(sidecarOf({ layers: [WEB_TEXT] }))))).compositions.reel).toEqual({ layers: [WEB_TEXT] });
  const edited = S.reduceStudio(S.reduceStudio(S.reduceStudio(loaded, { type: "SEEK", frame: 30 }), { type: "ADD_MARKER", frame: 30, label: "M".repeat(130) }), { type: "DELETE_MARKER", frame: 40 });
  check(edited.documents.reel.markers).toEqual([{ frame: 10, label: "" }, { frame: 30, label: "M".repeat(120) }]);
  check(edited.dirty).toBe(true);
  const saved = S.reduceStudio(edited, { type: "MARK_SAVED" });
  check(S.parseStudioSidecar(S.sidecarText(S.serializeStudioSidecar(saved)), fpsOf).reel.markers).toEqual([{ frame: 10, label: "" }, { frame: 30, label: "M".repeat(120) }]);
  check(S.reduceStudio(saved, { type: "DELETE_MARKER", frame: 10 }).dirty).toBe(true);
});

counted("a split inside a scalePop window bakes scale keyframes the sidecar accepts", () => {
  let state = S.initialStudioState({ comps: [MAIN], activeCompId: "main", documents: { main: { layers: [], markers: [] } } });
  state = S.reduceStudio(state, { type: "ADD_LAYER", kind: "badge" });
  state = S.reduceStudio(state, { type: "UPDATE_LAYER", id: "layer-1", patch: { transitionIn: { kind: "scalePop", duration: 8, easing: "spring" }, scale: 0.5 } });
  const before = layersOf(state)[0];
  state = S.reduceStudio(state, { type: "SPLIT_CLIP_AT", id: "layer-1", frame: 3 });
  const pieces = state.documents.main.layers;
  check(pieces.map((piece) => [piece.from, piece.duration])).toEqual([[0, 3], [3, 3]]);
  for (const piece of pieces) {
    for (const [prop, list] of Object.entries(piece.keyframes)) {
      for (const keyframe of list) {
        check([keyframe.frame >= 0, keyframe.frame < piece.duration, prop === "scale" ? keyframe.value >= S.MIN_SCALE && keyframe.value <= S.MAX_SCALE : true]).toEqual([true, true, true]);
      }
    }
  }
  check(pieces[0].keyframes.scale?.[0]).toEqual({ frame: 0, value: S.MIN_SCALE, easing: "linear" });
  check(S.parseStudioSidecar(S.sidecarText(S.serializeStudioSidecar(state)), fpsOf).main.layers.map((layer) => layer.keyframes)).toEqual(pieces.map((piece) => piece.keyframes));
  check(before.transitionIn).toEqual({ kind: "scalePop", duration: 8, easing: "spring" });
});

counted("a keyframe at or past the clip's end lands on its last frame, and cuts keep every keyframe inside the clip", () => {
  const keyed = layersOf(S.reduceStudio(withLayers([layer("a", "text", { duration: 20 })]), { type: "SET_KEYFRAME", id: "a", prop: "x", frame: 99, value: 4 }))[0];
  check(keyed.keyframes.x).toEqual([{ frame: 19, value: 4, easing: "linear" }]);
  const animated = layer("b", "text", { duration: 40, keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }] } });
  const late = layersOf(S.reduceStudio(S.reduceStudio(withLayers([animated]), { type: "SEEK", frame: 119 }), { type: "UPDATE_LAYER", id: "b", patch: { x: 7 } }))[0];
  check([late.keyframes.x!.at(-1), late.x]).toEqual([{ frame: 39, value: 7, easing: "linear" }, 7]);
  const nudged = layersOf(S.reduceStudio(S.reduceStudio(withLayers([animated], { selectedIds: ["b"] }), { type: "SEEK", frame: 80 }), { type: "NUDGE_SELECTED", dx: 3, dy: 0 }))[0];
  check(nudged.keyframes.x!.at(-1)?.frame).toBe(39);
  check(S.setAnimated(animated, "y", 5, 100).keyframes.y).toBeUndefined();
  check(S.setAnimated({ ...animated, keyframes: { ...animated.keyframes, y: [{ frame: 0, value: 0, easing: "linear" }] } }, "y", 5, 100).keyframes.y?.at(-1)?.frame).toBe(39);
  const fadeOut = layer("f", "shape", { duration: 20, transitionOut: { kind: "fade", duration: 12, easing: "easeOut" } });
  const [left, right] = layersOf(S.reduceStudio(withLayers([fadeOut]), { type: "SPLIT_CLIP_AT", id: "f", frame: 12 }));
  const trimmed = layersOf(S.reduceStudio(withLayers([fadeOut]), { type: "TRIM_CLIP_START", id: "f", from: 10 }))[0];
  const endTrim = layersOf(S.reduceStudio(withLayers([layer("i", "shape", { duration: 20, transitionIn: { kind: "fade", duration: 12, easing: "easeOut" } })]), { type: "TRIM_CLIP_END", id: "i", end: 5 }))[0];
  for (const piece of [left, right, trimmed, endTrim]) {
    check(Object.values(piece.keyframes).flat().every((keyframe) => Number.isInteger(keyframe.frame) && keyframe.frame >= 0 && keyframe.frame < piece.duration)).toBe(true);
  }
  check([left.keyframes.opacity?.at(-1)?.frame, right.keyframes.opacity?.at(-1)?.frame, trimmed.keyframes.opacity?.at(-1)?.frame, endTrim.keyframes.opacity?.map((keyframe) => keyframe.frame)]).toEqual([11, 7, 9, [0, 1, 2, 3, 4]]);
  const pieces = [left, { ...right, id: "r" }, { ...trimmed, id: "t" }, endTrim];
  check(S.parseStudioSidecar(S.sidecarText(S.serializeStudioSidecar(withLayers(pieces))), fpsOf).reel.layers.map((layer) => layer.keyframes)).toEqual(pieces.map((piece) => piece.keyframes));
  check(S.evalLayerAtFrame(trimmed, 19, REEL)?.opacity).toBe(S.evalLayerAtFrame(fadeOut, 19, REEL)?.opacity);
  const wild = layer("w", "text", { duration: 10, keyframes: { x: [{ frame: 0, value: 0, easing: "linear" }] } });
  const patched = layersOf(S.reduceStudio(withLayers([wild]), { type: "UPDATE_LAYER", id: "w", patch: { keyframes: { x: [{ frame: 3, value: 1 }, { frame: 10, value: 2 }, { frame: 40, value: 3 }], scale: [{ frame: 0, value: 0.001 }, { frame: 1, value: 500 }, { frame: 2, value: 2 }] } } }))[0];
  check([patched.keyframes.x?.map((keyframe) => keyframe.frame), patched.keyframes.scale]).toEqual([[3, 4, 5, 6, 7, 8, 9], [{ frame: 2, value: 2, easing: "linear" }]]);
  check(S.reduceStudio(withLayers([wild]), { type: "SET_KEYFRAME", id: "w", prop: "scale", frame: 1, value: 0.009 }).documents.reel.layers[0].keyframes.scale).toBeUndefined();
  check(S.reduceStudio(withLayers([wild]), { type: "SET_KEYFRAME", id: "w", prop: "scale", frame: 1, value: 101 }).documents.reel.layers[0].keyframes.scale).toBeUndefined();
  check(S.reduceStudio(withLayers([wild]), { type: "SET_KEYFRAME", id: "w", prop: "scale", frame: 1, value: 0.01 }).documents.reel.layers[0].keyframes.scale).toEqual([{ frame: 1, value: 0.01, easing: "linear" }]);
  const clamped = layersOf(S.reduceStudio(withLayers([layer("c", "shape")]), { type: "UPDATE_LAYER", id: "c", patch: { x: 5e6, y: -5e6, rotation: 1e6, scale: 500, opacity: 3 } }))[0];
  check([clamped.x, clamped.y, clamped.rotation, clamped.scale, clamped.opacity]).toEqual([S.MAX_COORDINATE, -S.MAX_COORDINATE, S.MAX_ROTATION, S.MAX_SCALE, 1]);
  check(S.parseStudioSidecar(S.sidecarText(S.serializeStudioSidecar(withLayers([clamped]))), fpsOf).reel.layers[0]).toMatchObject({ x: S.MAX_COORDINATE, rotation: S.MAX_ROTATION, scale: S.MAX_SCALE });
});

counted("UPDATE_LAYER accepts the superset fields inside Rust's ranges and refuses an image layer without a source", () => {
  const base = withLayers([layer("a", "shape"), layer("b", "badge"), layer("c", "text"), layer("d", "image", { src: "assets/d.png" })]);
  const next = S.reduceStudio(base, { type: "UPDATE_LAYER", id: "a", patch: { blend: "multiply", blur: 400, backdropBlur: 12.5, starPoints: 40, starInner: 0.01, headAngle: 1, shape: "star", box: { fill: { angle: 90, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, strokeWidth: 500 } } });
  const a = layersOf(next)[0];
  check(a).toMatchObject({ blend: "multiply", blur: S.MAX_BLUR, backdropBlur: 0, starPoints: S.MAX_STAR_POINTS, starInner: S.MIN_STAR_INNER, headAngle: S.MIN_HEAD_ANGLE, headLength: 24, box: { strokeWidth: S.MAX_STROKE_WIDTH, fill: "#86aaff" } });
  check([layersOf(next)[1], layersOf(next)[2], layersOf(next)[3]]).toEqual([base.documents.reel.layers[1], base.documents.reel.layers[2], base.documents.reel.layers[3]]);
  const b = layersOf(S.reduceStudio(withLayers([layer("b", "badge")]), { type: "UPDATE_LAYER", id: "b", patch: { backdropBlur: 4, blend: "dodge", padding: 500, shadow: { color: "#000000", x: 5e5, blur: 300 }, box: { fill: { angle: 90, stops: [{ at: 0, color: "#FF0000" }, { at: 1, color: "#0000ff" }] } } } }))[0];
  check(b).toMatchObject({ backdropBlur: 4, blend: "normal", padding: S.MAX_PADDING, shadow: { color: "#000000", x: S.MAX_COORDINATE, y: 0, blur: S.MAX_SHADOW_BLUR }, box: { fill: { angle: 90, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, radius: 8 } });
  const lost = layersOf(S.reduceStudio(withLayers([layer("g", "shape", { box: { fill: { angle: 45, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, stroke: null, strokeWidth: 0, radius: 4 } })]), { type: "UPDATE_LAYER", id: "g", patch: { shape: "ellipse" } }))[0];
  check([lost.shape, lost.box]).toEqual(["ellipse", { fill: null, stroke: null, strokeWidth: 0, radius: null }]);
  const c = layersOf(S.reduceStudio(withLayers([layer("c", "text")]), { type: "UPDATE_LAYER", id: "c", patch: { text: { fontFamily: "Comic Sans", fontStyle: "italic", textTransform: "uppercase", textDecoration: "line-through", maxWidth: 2e5, fontSize: 3000 } } }))[0];
  check(c.text).toMatchObject({ fontFamily: "Comic Sans", fontStyle: "italic", textTransform: "uppercase", textDecoration: "line-through", maxWidth: S.MAX_TEXT_WIDTH, fontSize: S.MAX_FONT_SIZE });
  const kept = layersOf(S.reduceStudio(withLayers([layer("c", "text")]), { type: "UPDATE_LAYER", id: "c", patch: { text: { fontFamily: "x".repeat(41), fontStyle: "oblique", textTransform: "title", textDecoration: "blink", maxWidth: 0 } } }))[0];
  check(kept.text).toMatchObject({ fontFamily: "Inter", fontStyle: "normal", textTransform: "none", textDecoration: "none", maxWidth: 1 });
  const d = layersOf(S.reduceStudio(withLayers([layer("d", "image", { src: "assets/d.png" })]), { type: "UPDATE_LAYER", id: "d", patch: { fit: "contain", src: "/etc/passwd", backdropBlur: 3, box: { fill: "#ff0000", radius: 3 } } }))[0];
  check([d.fit, d.src, d.backdropBlur, d.box]).toEqual(["contain", "assets/d.png", 0, { fill: null, stroke: null, strokeWidth: 0, radius: 3 }]);
  check(layersOf(S.reduceStudio(withLayers([layer("d", "image", { src: "assets/d.png" })]), { type: "UPDATE_LAYER", id: "d", patch: { src: "img/Logo.JPEG" } }))[0].src).toBe("img/Logo.JPEG");
  check(layersOf(S.reduceStudio(withLayers([layer("a", "shape")]), { type: "UPDATE_LAYER", id: "a", patch: { src: "img/a.png", fit: "cover" } }))[0]).toMatchObject({ src: null, fit: "fill" });
  const squashed = layersOf(S.reduceStudio(withLayers([layer("a", "shape", { backdropBlur: 4, starPoints: 6 })]), { type: "UPDATE_LAYER", id: "a", patch: { shape: "ellipse" } }))[0];
  check([squashed.shape, squashed.backdropBlur, squashed.starPoints]).toEqual(["ellipse", 0, 6]);
  check(S.reduceStudio(withLayers([layer("t", "text")]), { type: "UPDATE_LAYER", id: "t", patch: { starPoints: 8, src: "a.png" } }).documents.reel.layers[0]).toMatchObject({ starPoints: 5, src: null });
  const empty = studio();
  check(S.reduceStudio(empty, { type: "ADD_LAYER", kind: "image" })).toBe(empty);
  const copied = layersOf(S.reduceStudio(withLayers([layer("d", "image", { src: "assets/d.png", fit: "cover" })], { selectedIds: ["d"] }), { type: "DUPLICATE_SELECTED" }))[1];
  check([copied.kind, copied.src, copied.fit, copied.name]).toEqual(["image", "assets/d.png", "cover", "Image 1"]);
});

const PARITY_COMP: S.StudioComp = { id: "main", width: 320, height: 180, fps: 30, duration: 60 };

function parityState(): S.StudioState {
  const documents = S.parseStudioSidecar(JSON.stringify(parity), () => 30);
  return S.initialStudioState({ comps: [PARITY_COMP], activeCompId: "main", documents, saved: documents });
}

counted("exportStudioTsx is byte for byte the Rust export of the parity fixture", () => {
  const state = parityState();
  check(S.exportStudioTsx(state)).toBe(golden.tsx);
  check(S.exportStudioTsx(state, "main")).toBe(golden.tsx);
  check(S.exportStudioTsx({ ...state, activeCompId: null }, "main")).toBe(golden.tsx);
});

counted("exportStudioTsx mirrors the Rust export for the fixture", () => {
  const state = fixtureState();
  const tsx = S.exportStudioTsx(state);
  check(tsx).toContain('import { Text, View } from "nsh";');
  check(tsx).toContain('import { AbsoluteFill, Sequence, Arrow, Easing, Star, interpolate, keyframes, useCurrentFrame } from "supermotion";');
  for (const name of ["Layer_Title", "Layer_Badge", "Layer_Bar", "Layer_Star", "Layer_Arrow", "Layer_Watermark"]) check(tsx).toContain(`function ${name}()`);
  for (const needle of [
    "  easeIn: Easing.in(Easing.cubic),\n",
    "const xAt = keyframes([{ at: 0, value: 40, easing: EASE.easeOut }, { at: 20, value: 120, easing: EASE.easeIn }, { at: 39, value: 200 }]);",
    "const opacityAt = keyframes([{ at: 0, value: 0 }, { at: 10, value: 1, easing: EASE.easeInOut }]);",
    "const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.easeOut, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });",
    "const leave = () => 1 - interpolate(frame(), [32, 40], [0, 1], { easing: EASE.easeInOut, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });",
    "top: 60 + (1 - enter()) * (1080 - 60),",
    "opacity: opacityAt(frame()) * Math.max(0, Math.min(1, 2 * enter())) * leave(),",
    "top: 500 - (1 - enter()) * (500 + 24),",
    "left: 20 - (1 - leave()) * (20 + 300),",
    "opacity: 0.9 * Math.max(0, Math.min(1, 2 * enter())) * Math.max(0, Math.min(1, 2 * leave())),",
    "transform: `rotate(${rotationAt(frame())}deg)`",
    "const popEnter = () => 1 + 2.70158 * Math.pow(enter() - 1, 3) + 1.70158 * Math.pow(enter() - 1, 2);",
    "transform: `scale(${scaleAt(frame()) * popEnter()})`",
    "const scaleAt = keyframes([{ at: 0, value: 0.8, easing: EASE.spring }, { at: 12, value: 1 }]);",
    "          minWidth: 120,\n          minHeight: 40,\n          backgroundColor: \"#f5b541\",\n          borderRadius: 8,\n          borderWidth: 1,\n          borderColor: \"#00000040\",\n          boxShadow: \"2px 3px 4px #00000080\",\n          padding: 12,\n          justifyContent: \"center\",\n        }}\n      >\n        <Text ",
    "<Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\" }}>{\"NEW\"}</Text>",
    "const irisEnter = () => enter() * Math.hypot(60, 60);",
    "<View style={{ position: \"absolute\", left: 60 - irisEnter(), top: 60 - irisEnter(), borderRadius: irisEnter(), width: irisEnter() * 2, height: irisEnter() * 2, overflow: \"hidden\" }}>",
    "left: -60 + irisEnter(),\n              top: -60 + irisEnter(),\n              width: 120,\n              height: 120,",
    "filter: `blur(${(1 - leave()) * 24}px)`",
    "<Star fill=\"#34d399\" cx={60} cy={60} outerRadius={60} innerRadius={27} points={5} stroke=\"none\" />",
    "<Arrow fill=\"none\" from={[0, 10]} to={[200, 10]} headLength={24} headAngle={30} stroke=\"#a78bfa\" strokeWidth={4} cap=\"round\" join=\"round\" />",
    "clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`",
    "<Text style={{ fontSize: 64, fontFamily: \"Space Grotesk\", fontWeight: 700, letterSpacing: -1, lineHeight: 70.4, textAlign: \"left\", color: \"#ffffff\" }}>{\"Reel\"}</Text>",
    "<Text style={{ fontSize: 24, fontFamily: \"JetBrains Mono\", fontWeight: 500, lineHeight: 28.800001, textAlign: \"left\", color: \"#ffffff\" }}>{\"nsh\"}</Text>",
    "        opacity: 0.6,\n",
    "<Sequence from={0} durationInFrames={40} name={\"Title\"}>",
    "<Sequence from={5} durationInFrames={30} name={\"Badge\"}>",
    "<Sequence from={10} durationInFrames={30} name={\"Bar\"}>",
    "<Sequence from={20} durationInFrames={20} name={\"Arrow\"}>",
    "export function StudioOverlay",
  ]) {
    check(tsx).toContain(needle);
  }
  check(tsx.match(/<Sequence /g)?.length).toBe(6);
  const component = (source: string, name: string): string => {
    const start = source.indexOf(`function ${name}()`);
    if (start < 0) throw new Error(`${name} is not exported`);
    const end = source.indexOf("\nfunction ", start + 1);
    return source.slice(start, end < 0 ? undefined : end);
  };
  for (const name of ["Layer_Title", "Layer_Watermark"]) check(component(tsx, name)).toContain('justifyContent: "center",');
  check(component(tsx, "Layer_Bar")).not.toContain("justifyContent");
  const badge = component(tsx, "Layer_Badge");
  check(badge.match(/<View/g)?.length).toBe(2);
  check([badge.includes("\n        width:"), badge.includes("\n        height:")]).toEqual([false, false]);
  check([tsx.includes("alignItems"), tsx.includes("flexShrink")]).toEqual([false, false]);
  check([component(tsx, "Layer_Star").match(/<View/g)?.length, component(tsx, "Layer_Star").includes("clipPath")]).toEqual([3, false]);
  check([component(tsx, "Layer_Arrow").match(/<View/g)?.length, component(tsx, "Layer_Arrow").match(/clipPath:/g)?.length]).toEqual([3, 1]);
  const still = S.exportStudioTsx(state, "still");
  check(still).toContain('import { View } from "nsh";');
  check(still).toContain('import { AbsoluteFill, Sequence, Ellipse } from "supermotion";');
  check(still).toContain("<Ellipse fill=\"#86aaff\" cx={30} cy={15} radiusX={30} radiusY={15} stroke=\"none\" />");
  check(still).not.toContain("EASE");
  check(S.exportStudioTsx(studio())).toBe("export function StudioOverlay() {\n  return null;\n}\n");
  check(S.exportStudioTsx(state, "ghost")).toBe(S.EMPTY_OVERLAY_TSX);
  const hiddenOnly = S.exportStudioTsx(withLayers([layer("h", "text", { visible: false })]));
  check([hiddenOnly.includes('display: "none",'), hiddenOnly.match(/<Sequence /g)?.length]).toEqual([true, 1]);
});

counted("the stage's iris clip is continuous at both ends of the window: the exact circle to the smaller half, then the clamped box with a radius that falls to 0", () => {
  const placed = (width: number, height: number, iris: number): S.PlacedLayer => ({ local: 0, left: 0, top: 0, width, height, rotation: 0, scale: 1, opacity: 1, blur: 0, wipe: null, iris });
  check(clipOf(placed(180, 40, 48.6))).toBe("inset(0px 41.4px 0px 41.4px round 12.08px)");
  check(clipOf(placed(180, 40, 12))).toBe("inset(8px 78px 8px 78px round 12px)");
  check(clipOf(placed(180, 40, 92.19544457292888))).toBe("inset(0px 0px 0px 0px round 0px)");
  check(clipOf(placed(40, 180, 30))).toBe("inset(60px 0px 60px 0px round 17.23px)");
  check(clipOf(placed(120, 120, 82.1))).toBe("inset(0px 0px 0px 0px round 6.65px)");
  check(clipOf(placed(120, 120, 30))).toBe("inset(30px 30px 30px 30px round 30px)");
  check(clipOf(placed(120, 120, 100.5))).toBe("inset(0px 0px 0px 0px round 0px)");
  check(clipOf(placed(180, 40, -8.3))).toBe("inset(20px 90px 20px 90px round 0px)");
});

counted("exportStudioTsx nests a layer's two clips as the Rust export does, writes an empty badge bare, and emits EASE for a linear keyframe alone", () => {
  const clipRect: S.StudioLayer = {
    ...S.defaultLayer("shape", "rect", 30),
    id: "clip-rect",
    name: "Clip rect",
    x: 300,
    y: 300,
    width: 400,
    height: 300,
    duration: 15,
    box: { fill: "#86aaff", stroke: null, strokeWidth: 0, radius: 0 },
    transitionIn: { kind: "wipe", duration: 10, easing: "linear" },
    transitionOut: { kind: "circleIris", duration: 10, easing: "linear" },
  };
  const component = (source: string, name: string): string => {
    const start = source.indexOf(`function ${name}()`);
    if (start < 0) throw new Error(`${name} is not exported`);
    const end = source.indexOf("\nfunction ", start + 1);
    return source.slice(start, end < 0 ? undefined : end);
  };
  const both = component(S.exportStudioTsx(withLayers([clipRect])), "Layer_Clip_rect");
  check(both.match(/<View/g)?.length).toBe(4);
  for (const needle of [
    "const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.linear, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });",
    "const leave = () => 1 - interpolate(frame(), [5, 15], [0, 1], { easing: EASE.linear, extrapolateLeft: \"clamp\", extrapolateRight: \"clamp\" });",
    "const irisLeave = () => leave() * Math.hypot(200, 150);",
    "        left: 300,\n        top: 300,\n        width: 400,\n        height: 300,\n      }}\n    >\n      <View style={{ position: \"absolute\", left: 0, top: 0, width: 400, height: 300, clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)` }}>\n          <View style={{ position: \"absolute\", left: 200 - irisLeave(), top: 150 - irisLeave(), borderRadius: irisLeave(), width: irisLeave() * 2, height: irisLeave() * 2, overflow: \"hidden\" }}>\n              <View\n                style={{\n                  position: \"absolute\",\n                  left: -200 + irisLeave(),\n                  top: -150 + irisLeave(),\n                  width: 400,\n                  height: 300,\n                  backgroundColor: \"#86aaff\",\n                  borderRadius: 0,\n                }}\n              />\n          </View>\n        </View>\n    </View>\n",
  ]) {
    check(both).toContain(needle);
  }
  const wiped = component(S.exportStudioTsx(withLayers([{ ...clipRect, transitionOut: null }])), "Layer_Clip_rect");
  check([wiped.match(/<View/g)?.length, wiped.match(/clipPath:/g)?.length, wiped.includes("irisLeave")]).toEqual([3, 1, false]);
  check(wiped).toContain("      <View style={{ position: \"absolute\", left: 0, top: 0, width: 400, height: 300, clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)` }}>\n          <View\n            style={{\n              position: \"absolute\",\n              left: 0,\n              top: 0,\n              width: 400,\n              height: 300,\n              backgroundColor: \"#86aaff\",\n              borderRadius: 0,\n            }}\n          />\n      </View>\n    </View>\n");
  const irised = component(S.exportStudioTsx(withLayers([{ ...clipRect, transitionIn: null }])), "Layer_Clip_rect");
  check([irised.match(/<View/g)?.length, irised.includes("clipPath"), irised.includes("const enter")]).toEqual([3, false, false]);
  check(irised).toContain("      <View style={{ position: \"absolute\", left: 200 - irisLeave(), top: 150 - irisLeave(), borderRadius: irisLeave(), width: irisLeave() * 2, height: irisLeave() * 2, overflow: \"hidden\" }}>\n          <View\n            style={{\n              position: \"absolute\",\n              left: -200 + irisLeave(),\n");
  const clipBadge: S.StudioLayer = {
    ...S.defaultLayer("badge", "rect", 30),
    id: "clip-badge",
    name: "Clip badge",
    x: 300,
    y: 700,
    width: 120,
    height: 40,
    duration: 15,
    text: { ...(S.defaultLayer("badge", "rect", 30).text as S.StudioTextStyle), text: "Both" },
    box: { fill: "#f5b541", stroke: "#00000040", strokeWidth: 1, radius: 8 },
    padding: 12,
    shadow: { color: "#00000080", x: 2, y: 3, blur: 4 },
    transitionIn: { kind: "wipe", duration: 10, easing: "linear" },
    transitionOut: { kind: "circleIris", duration: 10, easing: "linear" },
  };
  const bothBadge = component(S.exportStudioTsx(withLayers([clipBadge])), "Layer_Clip_badge");
  check([bothBadge.match(/<View/g)?.length, bothBadge.match(/clipPath:/g)?.length]).toEqual([3, 2]);
  for (const needle of [
    "const irisLeave = () => leave() * Math.hypot(60, 20);",
    "const irisLeaveRound = () => { const r = irisLeave(); const m = Math.min(60, 20); return Math.max(0, r <= m ? r : (m * (Math.hypot(60, 20) - r)) / (Math.hypot(60, 20) - m)); };",
    "        left: 300,\n        top: 700,\n        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n      }}\n    >\n      <View style={{ position: \"absolute\", left: 0, top: 0, width: \"100%\", height: \"100%\", clipPath: `inset(${20 - Math.min(20, irisLeave())}px ${60 - Math.min(60, irisLeave())}px ${20 - Math.min(20, irisLeave())}px ${60 - Math.min(60, irisLeave())}px round ${irisLeaveRound()}px)` }}>\n        <View\n          style={{\n            minWidth: 120,\n            minHeight: 40,\n            backgroundColor: \"#f5b541\",\n            borderRadius: 8,\n            borderWidth: 1,\n            borderColor: \"#00000040\",\n            boxShadow: \"2px 3px 4px #00000080\",\n            padding: 12,\n            justifyContent: \"center\",\n          }}\n        >\n          <Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\" }}>{\"Both\"}</Text>\n        </View>\n      </View>\n    </View>\n",
  ]) {
    check(bothBadge).toContain(needle);
  }
  const singleBadge = component(S.exportStudioTsx(withLayers([{ ...clipBadge, transitionOut: null }])), "Layer_Clip_badge");
  check([singleBadge.match(/<View/g)?.length, singleBadge.match(/clipPath:/g)?.length]).toEqual([2, 1]);
  check(singleBadge).toContain("        clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)`,\n      }}\n    >\n      <View\n        style={{\n          minWidth: 120,\n");
  const hollow = component(S.exportStudioTsx(withLayers([{ ...clipBadge, id: "hollow", name: "Hollow", text: { ...(clipBadge.text as S.StudioTextStyle), text: "" }, transitionIn: null, transitionOut: null }])), "Layer_Hollow");
  check(hollow).toContain("        top: 700,\n      }}\n    >\n      <View\n        style={{\n          minWidth: 120,\n          minHeight: 40,\n          justifyContent: \"center\",\n        }}\n      >\n        <Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\" }}>{\"\"}</Text>\n");
  check([hollow.includes("backgroundColor"), hollow.includes("padding"), hollow.includes("const frame")]).toEqual([false, false, false]);
  const linear = S.exportStudioTsx(withLayers([layer("lin", "text", { keyframes: { x: [{ frame: 0, value: 1, easing: "linear" }] } })]));
  check([linear.includes("const EASE = {"), linear.includes("left: xAt(frame())"), linear.includes("EASE.")]).toEqual([true, true, false]);
  check(linear).toContain('import { AbsoluteFill, Sequence, Easing, keyframes, useCurrentFrame } from "supermotion";');
});

counted("exportStudioTsx names components from the layer names, keeps hidden layers switched off and emits shadows for text and shapes", () => {
  const base = withLayers([
    layer("l_ab12", "text", { from: 3, x: 10, name: "Headline", shadow: { color: "#000000aa", x: 2, y: 3, blur: 6 }, text: { ...S.defaultLayer("text", "rect", 30).text!, text: "Hi\nthere" }, keyframes: { x: [{ frame: 0, value: 10, easing: "easeOut" }, { frame: 24, value: 110, easing: "linear" }] }, transitionIn: { kind: "slideUp", duration: 12, easing: "spring" } }),
    layer("9l", "shape", { shape: "star", scale: 1.5, shadow: { color: "#00000080", x: 2, y: 3, blur: 4 }, keyframes: { rotation: [{ frame: 0, value: 0, easing: "linear" }, { frame: 30, value: 360, easing: "spring" }] } }),
    layer("l_ab12", "badge", { text: { ...S.defaultLayer("badge", "rect", 30).text!, text: "New" }, box: { fill: "#ffffff", stroke: "#ff8800", strokeWidth: 2, radius: 8 }, shadow: { color: "#00000040", x: 0, y: 4, blur: 8 } }),
    layer("l_5", "badge", { text: { ...S.defaultLayer("badge", "rect", 30).text!, text: "Left", align: "left" } }),
    layer("l_4", "text", { name: "Hidden", visible: false, text: { ...S.defaultLayer("text", "rect", 30).text!, text: "Hidden" } }),
    layer("l_6", "shape", { name: "My Box!", shape: "arrow", headLength: 40, headAngle: 20, stroke: "#ff8800", strokeWidth: 3 }),
    layer("l_7", "shape", { name: "My Box", shape: "star", starPoints: 6, starInner: 0.3 }),
    layer("l_8", "text", { name: "///", text: { ...S.defaultLayer("text", "rect", 30).text!, text: "x", fontSize: 33, lineHeight: 1.15, letterSpacing: 0.1 } }),
    layer("l_9", "text", { name: "😀 emoji", text: { ...S.defaultLayer("text", "rect", 30).text!, text: "y" } }),
    layer("l_10", "text", { x: 0.1, width: 1e-7, height: 16777217, text: { ...S.defaultLayer("text", "rect", 30).text!, text: "z" } }),
  ]);
  base.documents.reel.layers[2].id = "l-ab12";
  const tsx = S.exportStudioTsx({ ...base, comps: [{ ...REEL, width: 320, height: 180 }] });
  check(tsx.match(/<Sequence /g)?.length).toBe(10);
  for (const name of ["Layer_Headline", "Layer_9l", "Layer_l_ab12", "Layer_l_5", "Layer_Hidden", "Layer_My_Box", "Layer_My_Box_2", "Layer_Unnamed", "Layer___emoji", "Layer_l_10"]) check(tsx).toContain(`function ${name}()`);
  for (const needle of [
    'import { Text, View } from "nsh";',
    'import { AbsoluteFill, Sequence, Arrow, Easing, Star, interpolate, keyframes, useCurrentFrame } from "supermotion";',
    "const xAt = keyframes([{ at: 0, value: 10, easing: EASE.easeOut }, { at: 24, value: 110 }]);",
    "left: xAt(frame())",
    "top: (1 - enter()) * 180,",
    "opacity: Math.max(0, Math.min(1, 2 * enter())),",
    "<Sequence from={3} durationInFrames={20} name={\"Headline\"}>",
    "transform: `rotate(${rotationAt(frame())}deg) scale(1.5)`",
    "const rotationAt = keyframes([{ at: 0, value: 0 }, { at: 30, value: 360, easing: EASE.spring }]);",
    "<Star fill=\"#86aaff\" cx={120} cy={120} outerRadius={120} innerRadius={54} points={5} stroke=\"none\" style={{ filter: \"drop-shadow(2px 3px 4px #00000080)\" }} />",
    "<Arrow fill=\"none\" from={[0, 120]} to={[240, 120]} headLength={40} headAngle={20} stroke=\"#86aaff\" strokeWidth={4} cap=\"round\" join=\"round\" />",
    "<Star fill=\"#86aaff\" cx={120} cy={120} outerRadius={120} innerRadius={36} points={6} stroke=\"none\" />",
    "borderWidth: 2,",
    "borderColor: \"#ff8800\",",
    "boxShadow: \"0px 4px 8px #00000040\"",
    "textShadow: \"2px 3px 6px #000000aa\"",
    "<Text style={{ fontSize: 48, fontFamily: \"Inter\", fontWeight: 700, lineHeight: 57.600002, textAlign: \"left\", color: \"#ffffff\", textShadow: \"2px 3px 6px #000000aa\" }}>{\"Hi\\nthere\"}</Text>",
    "<Text style={{ fontSize: 20, fontFamily: \"Inter\", fontWeight: 600, lineHeight: 24, textAlign: \"center\", color: \"#0b0d11\" }}>{\"New\"}</Text>",
    "          minWidth: 360,\n          minHeight: 56,\n          backgroundColor: \"#ffffff\",\n          borderRadius: 8,\n",
    "          padding: 16,\n          justifyContent: \"center\",\n        }}\n      >\n        <Text ",
    "textAlign: \"left\", color: \"#0b0d11\" }}>{\"Left\"}</Text>",
    "        display: \"none\",\n        left: 0,\n",
    "<Text style={{ fontSize: 33, fontFamily: \"Inter\", fontWeight: 700, letterSpacing: 0.1, lineHeight: 37.95, textAlign: \"left\", color: \"#ffffff\" }}>{\"x\"}</Text>",
    "        left: 0.1,\n        top: 0,\n        width: 0.0000001,\n        height: 16777216,\n",
    "export function StudioOverlay",
  ]) {
    check(tsx).toContain(needle);
  }
  check(tsx).not.toContain("Layer_l_4");
  check(tsx).not.toContain("Layer_Layer");
  check([tsx.includes("alignItems"), tsx.includes("flexShrink")]).toEqual([false, false]);
});

function runnerPlayer(comps: readonly S.StudioComp[] = [REEL, STILL]): PlayerState {
  const entries = comps.map((comp) => ({ id: comp.id, width: comp.width, height: comp.height, fps: comp.fps, durationInFrames: comp.duration, component: () => null, defaultProps: {} }));
  return createPlayer({ entries: () => entries });
}

counted("exportStudioTsx carries the superset fields the way Rust's layer_component writes them", () => {
  const logo: Record<string, unknown> = { ...WEB_IMAGE, id: "logo", blend: "screen", shadow: { color: "#00000080", x: 0, y: 4, blur: 8 }, strokeWidth: 2, stroke: "#ffffff40", radius: 6, transitionIn: { kind: "blur", duration: 10, easing: "linear" } };
  const glass: Record<string, unknown> = { ...WEB_RECT, id: "glass", blend: "multiply", blur: 2, backdropBlur: 4, fill: { angle: 90, stops: [{ at: 0, color: "#ff0000" }, { at: 1, color: "#0000ff" }] }, transitionIn: { kind: "blur", duration: 10, easing: "linear" } };
  const note: Record<string, unknown> = { ...WEB_TEXT, id: "note", width: 200, fontStyle: "italic", textTransform: "uppercase", textDecoration: "line-through", maxWidth: 100 };
  const tag: Record<string, unknown> = { ...WEB_BADGE, id: "tag", backdropBlur: 3, fill: { angle: 0, stops: [{ at: 0, color: "#ff000080" }, { at: 1, color: "#0000ff" }] }, maxWidth: 40 };
  const tsx = S.exportStudioTsx(stateOf(sidecarOf({ layers: [logo, glass, { ...WEB_TEXT, id: "soft", blur: 3 }, note, tag] })));
  for (const needle of [
    'import { Text, View } from "nsh";',
    'import { AbsoluteFill, Sequence, Img, Easing, interpolate, useCurrentFrame } from "supermotion";',
    "mixBlendMode: \"screen\",",
    "mixBlendMode: \"multiply\",",
    "filter: \"blur(3px)\",",
    "filter: `blur(${2 + (1 - enter()) * 24}px)`",
    "backdropFilter: \"blur(4px)\",",
    "backdropFilter: \"blur(3px)\",",
    "backgroundImage: \"linear-gradient(90deg, #ff0000 0%, #0000ff 100%)\",",
    "backgroundImage: \"linear-gradient(0deg, #ff000080 0%, #0000ff 100%)\",",
    'overflow: "hidden",',
    "borderRadius: 6,",
    "borderWidth: 2,",
    'borderColor: "#ffffff40",',
    'boxShadow: "0px 4px 8px #00000080",',
    '<Img src="asset:/assets/logo.png" style={{ width: "100%", height: "100%", objectFit: "cover", borderRadius: 4 }} />',
    'fontStyle: "italic", ',
    'textTransform: "uppercase", ',
    'textDecorationLine: "line-through", ',
    "<Text style={{ width: 100, fontSize: 36, fontFamily: \"Inter\", fontWeight: 700,",
    "maxWidth: 40,",
    "padding: 12,",
  ]) {
    check(tsx).toContain(needle);
  }
  check(tsx).toContain("width: 200,\n        height: 60,");
  const plain = S.exportStudioTsx(stateOf(sidecarOf({ layers: [WEB_TEXT, { ...WEB_RECT, id: "plain" }] })));
  check([plain.includes("mixBlendMode"), plain.includes("backdropFilter"), plain.includes("backgroundImage"), plain.includes("filter:"), plain.includes("fontStyle"), plain.includes("<Img")]).toEqual([false, false, false, false, false, false]);
  const onlyTransitionBlur = S.exportStudioTsx(stateOf(sidecarOf({ layers: [{ ...WEB_RECT, id: "wiped", transitionIn: { kind: "blur", duration: 6, easing: "linear" } }] })));
  check(onlyTransitionBlur).toContain("filter: `blur(${(1 - enter()) * 24}px)`");
  const noImage = S.exportStudioTsx(stateOf(sidecarOf({ layers: [WEB_TEXT] })));
  check(noImage).not.toContain("Img");
});

counted("the store projects the state onto the player and mirrors the player back", async () => {
  const player = runnerPlayer();
  const store = createStudioStore(player, { load: false });
  check([store.comp()?.id, store.sidecarPath(), store.entryPath()]).toEqual(["reel", null, null]);
  check(store.state().comps).toEqual([REEL, STILL]);
  store.dispatch({ type: "SEEK", frame: 30 });
  check([store.state().frame, player.frame()]).toEqual([30, 30]);
  player.toEnd();
  check([store.state().frame, player.frame()]).toEqual([119, 119]);
  player.seek(12);
  check(store.state().frame).toBe(12);
  player.play();
  check([store.state().playing, player.playing()]).toEqual([true, true]);
  player.pause();
  check(store.state().playing).toBe(false);
  player.toggleLoop();
  check(store.state().loop).toBe(true);
  player.setRate(0.5);
  check(store.state().rate).toBe(0.5);
  store.dispatch({ type: "SET_RATE", rate: 2 });
  check(player.rate()).toBe(2);
  store.dispatch({ type: "TOGGLE_LOOP" });
  check(player.loop()).toBe(false);
  store.dispatch({ type: "PLAY" });
  check(player.playing()).toBe(true);
  store.dispatch({ type: "PAUSE" });
  check(player.playing()).toBe(false);
  store.dispatch({ type: "SEEK", frame: 40 });
  store.dispatch({ type: "SET_IN" });
  check([store.state().inFrame, player.inPoint()]).toEqual([40, 40]);
  store.dispatch({ type: "SEEK", frame: 10 });
  store.dispatch({ type: "SET_OUT" });
  check([store.state().inFrame, store.state().outFrame, player.inPoint(), player.outPoint()]).toEqual([10, 10, 10, 10]);
  store.dispatch({ type: "CLEAR_MARKS" });
  check([player.inPoint(), player.outPoint()]).toEqual([null, null]);
  player.markIn();
  check(store.state().inFrame).toBe(10);
  store.dispatch({ type: "CLEAR_MARKS" });
  check([player.inPoint(), player.outPoint()]).toEqual([null, null]);
  store.dispatch({ type: "SWITCH_COMP", id: "still" });
  check([player.current()?.id, store.comp()?.id, store.state().frame]).toEqual(["still", "still", 10]);
  player.selected.set("reel");
  check([store.comp()?.id, store.state().frame]).toEqual(["reel", 10]);
  store.dispatch({ type: "SWITCH_COMP", id: "still" });
  check(store.state().frame).toBe(10);
  player.seek(50);
  player.selected.set("reel");
  check([store.comp()?.id, store.state().frame]).toEqual(["reel", 50]);
  store.dispatch({ type: "SWITCH_COMP", id: "still" });
  check(store.state().frame).toBe(50);
  player.selected.set("reel");
  player.seek(100);
  check(store.state().frame).toBe(100);
  store.dispatch({ type: "SWITCH_COMP", id: "still" });
  check(store.state().frame).toBe(59);
  player.seek(3);
  store.dispatch({ type: "SWITCH_COMP", id: "still" });
  check(store.state().frame).toBe(3);
  check(store.dirty()).toBe(false);
  check(store.gesture()).toBe(false);
  check(store.canUndo()).toBe(false);
});

counted("the store loads the sidecar, saves it and reports every status", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  let written = "";
  const writes: string[] = [];
  const player = runnerPlayer();
  const loaded = createStudioStore(player, { read: async () => FIXTURE, write: async (_path, text) => { written = text; } });
  await settled(loaded);
  check([loaded.loadStatus(), loaded.loadError(), loaded.layers().length, loaded.selection()]).toEqual(["loaded", null, 6, []]);
  check([loaded.sidecarPath(), loaded.entryPath()]).toEqual(["/tmp/project/video.studio.json", "/tmp/project/video.tsx"]);
  check(outputSuggestions(loaded)).toEqual(["out/reel.mp4"]);
  check(loaded.dirty()).toBe(false);
  loaded.dispatch({ type: "ADD_LAYER", kind: "text" });
  check([loaded.dirty(), loaded.layers().length, loaded.layers()[6].id]).toEqual([true, 7, "layer-1"]);
  await saveStudioSidecar(loaded);
  check([loaded.saveStatus(), loaded.saveError(), loaded.dirty()]).toEqual(["saved", null, false]);
  check(S.parseStudioSidecar(written, fpsOf).reel.layers.length).toBe(7);
  const failing = createStudioStore(runnerPlayer(), { read: async () => FIXTURE, write: async () => { throw Object.assign(new Error("disk full"), { code: "ENOSPC" }); } });
  await settled(failing);
  failing.dispatch({ type: "ADD_MARKER", frame: 2 });
  await saveStudioSidecar(failing);
  check([failing.saveStatus(), failing.saveError(), failing.dirty()]).toEqual(["error", "disk full", true]);
  const missing = createStudioStore(runnerPlayer(), { read: async () => { throw Object.assign(new Error("no file"), { code: "ENOENT" }); } });
  const denied = createStudioStore(runnerPlayer(), { read: async () => { throw Object.assign(new Error("filesystem read of `/x` is not granted by capabilities.fs.read"), { code: "ERR_ACCESS_DENIED" }); } });
  const broken = createStudioStore(runnerPlayer(), { read: async () => "{ nope" });
  const noLoad = createStudioStore(runnerPlayer(), { load: false });
  for (const store of [missing, denied, broken, noLoad]) await settled(store);
  check([missing.loadStatus(), missing.loadError()]).toEqual(["missing", "no file"]);
  check([denied.loadStatus(), denied.loadError()]).toEqual(["error", "filesystem read of `/x` is not granted by capabilities.fs.read"]);
  check([broken.loadStatus(), broken.loadError()?.startsWith("the sidecar is not JSON")]).toEqual(["error", true]);
  check([noLoad.loadStatus(), broken.layers().length]).toEqual(["missing", 0]);
  check(writes.length).toBe(0);
  const reloaded = createStudioStore(runnerPlayer(), { read: async () => written });
  await settled(reloaded);
  check([reloaded.loadStatus(), reloaded.layers().length, reloaded.state().nextId]).toEqual(["loaded", 7, 2]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
  const bare = createStudioStore(runnerPlayer(), { read: async () => FIXTURE });
  await settled(bare);
  check([bare.loadStatus(), bare.sidecarPath()]).toEqual(["missing", null]);
  check(["written", "failed", "requested"]).toContain(await copyStudioTsx(loaded));
});

counted("a sidecar that loads after an edit never wipes the edit", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
  let writes = 0;
  const store = createStudioStore(runnerPlayer(), { read: async () => FIXTURE, write: async () => { writes += 1; } });
  store.dispatch({ type: "ADD_LAYER", kind: "text" });
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  await settled(store);
  check([store.layers().length, store.layers()[0].id, store.state().undoStack.length, store.dirty()]).toEqual([1, "layer-1", 1, true]);
  check([store.loadStatus(), store.loadError()]).toEqual(["error", "edits began before /tmp/project/video.studio.json loaded, so it was not read; reopen to merge it"]);
  await saveStudioSidecar(store);
  check([writes, store.saveStatus(), store.dirty(), store.layers().length]).toEqual([0, "error", true, 1]);
  check(store.saveError()).toBe("the sidecar could not be loaded, so it was left unchanged (edits began before /tmp/project/video.studio.json loaded, so it was not read; reopen to merge it)");
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

counted("Save after a failed load writes nothing and says why, while a missing sidecar still saves", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const broken = createStudioStore(runnerPlayer(), { read: async () => sidecarOf({ layers: [{ ...WEB_TEXT, fontSize: "big" }] }), write: async (_path, text) => { writes.push(text); } });
  await settled(broken);
  check([broken.loadStatus(), broken.layers().length, broken.dirty()]).toEqual(["error", 0, false]);
  await saveStudioSidecar(broken);
  check([writes.length, broken.saveStatus(), broken.dirty()]).toEqual([0, "error", false]);
  check(broken.saveError()).toBe("the sidecar could not be loaded, so it was left unchanged (reel: layers[0].fontSize must be a number)");
  broken.dispatch({ type: "ADD_LAYER", kind: "text" });
  broken.dispatch({ type: "ADD_MARKER", frame: 4 });
  await saveStudioSidecar(broken);
  check([writes.length, broken.saveStatus(), broken.saveError(), broken.dirty(), broken.layers().length, broken.markers().length]).toEqual([0, "error", "the sidecar could not be loaded, so it was left unchanged (reel: layers[0].fontSize must be a number)", true, 1, 1]);
  check(await copyStudioTsx(broken)).not.toBe("failed");
  const missing = createStudioStore(runnerPlayer(), { read: async () => { throw Object.assign(new Error("no file"), { code: "ENOENT" }); }, write: async (_path, text) => { writes.push(text); } });
  await settled(missing);
  missing.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(missing);
  check([writes.length, missing.saveStatus(), missing.loadStatus()]).toEqual([1, "saved", "missing"]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

const bulkDocument = (count: number, fill: string, chars = 4000): unknown => ({ layers: Array.from({ length: count }, (_, index) => ({ ...WEB_TEXT, id: `l_${index}`, text: fill.repeat(chars) })) });
const bulkSidecar = (counts: Record<string, number>, fill = "x", chars = 4000): string => JSON.stringify({ format: 1, compositions: Object.fromEntries(Object.entries(counts).map(([id, count]) => [id, bulkDocument(count, fill, chars)])) });
const FIVE: S.StudioComp[] = ["reel", "still", "third", "fourth", "fifth"].map((id) => ({ id, width: 1920, height: 1080, fps: 30, duration: 120 }));
const compositionSizes = (text: string): number[] => Object.values((JSON.parse(text).compositions as Record<string, unknown>)).map((document) => JSON.stringify(document).length);

async function settled(store: StudioStore): Promise<void> {
  const start = Date.now();
  while (store.loadStatus() === "idle" && Date.now() - start < 20_000) await new Promise((resolve) => setTimeout(resolve, 10));
  if (store.loadStatus() === "idle") throw new Error("the sidecar load did not settle within 20 s");
}

// why: a bulk document is ASCII except for its fill, and "€" is one UTF-16 unit and three UTF-8 bytes, so UTF-8 size is JSON length plus two per euro.
const fileDocumentBytes = (text: string, id: string, euros = 0): number => JSON.stringify((JSON.parse(text).compositions as Record<string, unknown>)[id]).length + 2 * euros;
// why: Save counts what it would write per composition, the compact document the page would post, never the pretty-printed file.
const documentBytes = (store: StudioStore, id: string): number => JSON.stringify(S.serializeStudioSidecar(store.state()).compositions[id]).length;

counted("a composition past MAX_DOCUMENT_BYTES fails to load by its UTF-8 size and is named, so Save and Export stay off and nothing is written; two compositions under it load and save as one file past it", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const ascii = bulkSidecar({ reel: 520 });
  const euro = bulkSidecar({ reel: 175 }, "€");
  check([fileDocumentBytes(ascii, "reel") > S.MAX_DOCUMENT_BYTES, fileDocumentBytes(euro, "reel", 175 * 4000) > S.MAX_DOCUMENT_BYTES, euro.length < S.MAX_DOCUMENT_BYTES]).toEqual([true, true, true]);
  const opens = (text: string): StudioStore => createStudioStore(runnerPlayer(), { read: async () => text, write: async (_path, body) => { writes.push(body); } });
  const huge = opens(ascii);
  // why: "€" is one UTF-16 unit and three UTF-8 bytes, so a UTF-16 count would let this file through.
  const wide = opens(euro);
  await settled(huge);
  await settled(wide);
  check([huge.loadStatus(), huge.layers().length, huge.dirty()]).toEqual(["error", 0, false]);
  check(huge.loadError()).toBe(`reel: the document is ${fileDocumentBytes(ascii, "reel")} bytes; the limit is 2097152`);
  check([wide.loadStatus(), wide.loadError()]).toEqual(["error", `reel: the document is ${fileDocumentBytes(euro, "reel", 175 * 4000)} bytes; the limit is 2097152`]);
  huge.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(huge);
  check([writes.length, huge.saveStatus(), huge.dirty(), huge.layers().length]).toEqual([0, "error", true, 1]);
  check(huge.saveError()).toBe(`the sidecar could not be loaded, so it was left unchanged (reel: the document is ${fileDocumentBytes(ascii, "reel")} bytes; the limit is 2097152)`);
  check(await copyStudioTsx(huge)).not.toBe("failed");
  const fits = opens(bulkSidecar({ reel: 440 }));
  await settled(fits);
  check([fits.loadStatus(), fits.layers().length, documentBytes(fits, "reel") < S.MAX_DOCUMENT_BYTES]).toEqual(["loaded", 440, true]);
  await saveStudioSidecar(fits);
  check([writes.length, fits.saveStatus(), fits.saveError()]).toEqual([1, "saved", null]);
  // why: the browser Studio posts each composition on its own, so a 2.4 MB file of two 1.1 MiB compositions is editable there and must load here.
  const pairText = bulkSidecar({ reel: 260, still: 260 });
  const pair = opens(pairText);
  await settled(pair);
  check([pair.loadStatus(), pair.loadError(), pair.layers().length, pair.state().documents.still.layers.length]).toEqual(["loaded", null, 260, 260]);
  check([pairText.length > S.MAX_DOCUMENT_BYTES, fileDocumentBytes(pairText, "reel") < S.MAX_DOCUMENT_BYTES, fileDocumentBytes(pairText, "still") < S.MAX_DOCUMENT_BYTES]).toEqual([true, true, true]);
  pair.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(pair);
  check([writes.length, pair.saveStatus(), pair.saveError(), pair.dirty()]).toEqual([2, "saved", null, false]);
  const pairWritten = JSON.parse(writes[1]).compositions as Record<string, { layers: unknown[] }>;
  check([pairWritten.reel.layers.length, pairWritten.still.layers.length, writes[1].length > S.MAX_DOCUMENT_BYTES]).toEqual([261, 260, true]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

counted("an edit that pushes one composition past MAX_DOCUMENT_BYTES is refused on Save, which names it: nothing written, the document still dirty, and Undo lets it save again", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const store = createStudioStore(runnerPlayer(), { read: async () => bulkSidecar({ reel: 440, still: 460 }), write: async (_path, body) => { writes.push(body); } });
  await settled(store);
  store.dispatch({ type: "SWITCH_COMP", id: "still" });
  const before = documentBytes(store, "still");
  check([store.loadStatus(), store.comp()?.id, before < S.MAX_DOCUMENT_BYTES, documentBytes(store, "reel") < S.MAX_DOCUMENT_BYTES]).toEqual(["loaded", "still", true, true]);
  let added = 0;
  const addBulk = (): void => {
    store.dispatch({ type: "BEGIN_GESTURE" });
    store.dispatch({ type: "ADD_LAYER", kind: "text" });
    store.dispatch({ type: "UPDATE_LAYER", id: `layer-${++added}`, patch: { text: { text: "x".repeat(4000) } } });
    store.dispatch({ type: "END_GESTURE" });
  };
  // why: nsh stops a JS call past 2000 ms, and serialising a 2 MB document per added layer leaves the engine slow enough to stop the next parse, so the count comes from one added layer.
  addBulk();
  const needed = Math.ceil((S.MAX_DOCUMENT_BYTES - before) / (documentBytes(store, "still") - before)) + 1;
  check(needed > 1 && needed < 80).toBe(true);
  while (added < needed) addBulk();
  const size = documentBytes(store, "still");
  check(size > S.MAX_DOCUMENT_BYTES).toBe(true);
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.dirty(), store.layers().length]).toEqual([0, "error", true, 460 + added]);
  check(store.saveError()).toBe(`composition still is ${size} bytes; the limit is 2097152`);
  for (let i = 0; i < added; i++) store.dispatch({ type: "UNDO" });
  check([documentBytes(store, "still") < S.MAX_DOCUMENT_BYTES, store.canUndo()]).toEqual([true, false]);
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.saveError(), store.dirty()]).toEqual([1, "saved", null, false]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

counted("a compact file under MAX_DOCUMENT_BYTES whose pretty-printed form passes it loads and saves", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const wide = createStudioStore(runnerPlayer(), { read: async () => bulkSidecar({ reel: 450 }), write: async (_path, body) => { writes.push(body); } });
  await settled(wide);
  check([wide.loadStatus(), wide.dirty(), documentBytes(wide, "reel") < S.MAX_DOCUMENT_BYTES, S.sidecarText(S.serializeStudioSidecar(wide.state())).length > S.MAX_DOCUMENT_BYTES]).toEqual(["loaded", false, true, true]);
  await saveStudioSidecar(wide);
  check([writes.length, wide.saveStatus(), wide.saveError(), wide.dirty(), writes[0].length > S.MAX_DOCUMENT_BYTES]).toEqual([1, "saved", null, false, true]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

// why: 1024 layers of 1660 characters come to about 2.08 MB, so each of the five compositions is just under MAX_DOCUMENT_BYTES and the file is past 10 MB.
counted("a sidecar of five compositions near MAX_DOCUMENT_BYTES loads through the store, which parses between macrotasks, and saves again", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const text = bulkSidecar({ reel: 1024, still: 1024, third: 1024, fourth: 1024, fifth: 1024 }, "x", 1660);
  const sizes = compositionSizes(text);
  check([sizes.length, sizes.every((size) => size > 2_000_000 && size < S.MAX_DOCUMENT_BYTES), text.length > 4 * S.MAX_DOCUMENT_BYTES]).toEqual([5, true, true]);
  const store = createStudioStore(runnerPlayer(FIVE), { read: async () => text, write: async (_path, body) => { writes.push(body); } });
  await settled(store);
  check([store.loadStatus(), store.loadError(), store.dirty()]).toEqual(["loaded", null, false]);
  check(FIVE.map((comp) => store.state().documents[comp.id].layers.length)).toEqual([1024, 1024, 1024, 1024, 1024]);
  check([store.layers()[0].id, store.layers()[1023].text?.text.length, store.selection(), store.canUndo(), store.state().nextId]).toEqual(["l_0", 1660, [], false, 1]);
  check(saveStatusText(store).text).toBe("Loaded video.studio.json");
  // why: every composition is at MAX_LAYERS, so the edit that Save carries is a marker.
  store.dispatch({ type: "ADD_MARKER", frame: 2 });
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.saveError(), store.dirty()]).toEqual([1, "saved", null, false]);
  const written = JSON.parse(writes[0]).compositions as Record<string, { layers: unknown[]; markers?: unknown[] }>;
  check([writes[0].length > 4 * S.MAX_DOCUMENT_BYTES, Object.keys(written), Object.values(written).map((document) => document.layers.length), written.reel.markers]).toEqual([true, ["fifth", "fourth", "reel", "still", "third"], [1024, 1024, 1024, 1024, 1024], [{ frame: 2, label: "Marker 1" }]]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
}, 60_000);

counted("a 2 MiB composition of MAX_LAYERS layers loads through the store", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const text = bulkSidecar({ reel: S.MAX_LAYERS }, "x", 1660);
  const [size] = compositionSizes(text);
  check(size > 2_000_000 && size < S.MAX_DOCUMENT_BYTES).toBe(true);
  const store = createStudioStore(runnerPlayer(), { read: async () => text });
  await settled(store);
  check([store.loadStatus(), store.loadError(), store.layers().length, store.layers()[1023].id, store.dirty()]).toEqual(["loaded", null, S.MAX_LAYERS, "l_1023", false]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
}, 60_000);

// why: a timer due in 20 ms can only fire between two chunks of the parse, so on a load that never yields it lands after the sidecar is in.
counted("an edit that begins while a large sidecar is still parsing is kept: the sidecar is not loaded over it, the status says so and Save writes nothing", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const store = createStudioStore(runnerPlayer(FIVE), { read: async () => bulkSidecar({ reel: 1024, still: 1024, third: 1024, fourth: 1024, fifth: 1024 }, "x", 1660), write: async (_path, body) => { writes.push(body); } });
  await new Promise((resolve) => setTimeout(resolve, 20));
  store.dispatch({ type: "ADD_LAYER", kind: "text" });
  await settled(store);
  const reason = "edits began before /tmp/project/video.studio.json loaded, so it was not read; reopen to merge it";
  check([store.loadStatus(), store.loadError()]).toEqual(["error", reason]);
  check([store.layers().map((layer) => layer.id), store.dirty(), store.canUndo(), store.state().nextId]).toEqual([["layer-1"], true, true, 2]);
  check(saveStatusText(store).text).toBe(`Not loaded: ${reason}. The file was left unchanged; Save and Export are off until it loads.`);
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.saveError(), store.dirty(), saveStatusText(store).text]).toEqual([0, "error", `the sidecar could not be loaded, so it was left unchanged (${reason})`, true, `Not saved: the sidecar could not be loaded, so it was left unchanged (${reason})`]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
}, 60_000);

counted("LOAD_SIDECAR with the documents of a chunked parse reaches the state its json payload reaches", async () => {
  const moved = S.reduceStudio(S.reduceStudio(withLayers([layer("a"), layer("b")], { selectedIds: ["a"] }), { type: "MOVE_SELECTED", dx: 3, dy: 0 }), { type: "ADD_MARKER", frame: 4 });
  const base = S.reduceStudio(moved, { type: "UNDO" });
  check([base.undoStack.length, base.redoStack.length, base.dirty]).toEqual([1, 1, true]);
  const text = JSON.stringify({ format: 1, compositions: { reel: { layers: [WEB_TEXT, WEB_RECT], markers: [{ frame: 3, label: "Intro" }] }, still: { layers: [{ ...WEB_BADGE, id: "layer-7" }] }, ghost: { layers: [WEB_TEXT] } } });
  const parsed = await S.parseStudioSidecarText(text, fpsOf);
  check([parsed.format, json(parsed.documents) === json(S.parseStudioSidecar(text, fpsOf))]).toEqual([1, true]);
  const viaJson = S.reduceStudio(base, { type: "LOAD_SIDECAR", json: text });
  const viaDocuments = S.reduceStudio(base, { type: "LOAD_SIDECAR", documents: parsed.documents, format: parsed.format });
  check(viaDocuments).toEqual(viaJson);
  check([Object.keys(viaDocuments.documents), viaDocuments.documents.reel.layers.map((layer) => layer.id), viaDocuments.documents.still.layers[0].id, viaDocuments.documents.reel.markers, viaDocuments.selectedIds, viaDocuments.undoStack, viaDocuments.redoStack, viaDocuments.dirty, viaDocuments.saved === viaDocuments.documents, viaDocuments.nextId]).toEqual([["reel", "still"], ["l_text01", "l_rect01"], "layer-7", [{ frame: 3, label: "Intro" }], [], [], [], false, true, 8]);
  check(() => S.reduceStudio(base, { type: "LOAD_SIDECAR", documents: parsed.documents, format: 2 })).toThrow("the sidecar's format must be 1");
  check(() => S.reduceStudio(base, { type: "LOAD_SIDECAR", json: { ...JSON.parse(text), format: 2 } })).toThrow("the sidecar's format must be 1");
});

counted("isStudioAction takes LOAD_SIDECAR with json or with documents and format, never both or neither", async () => {
  const { documents, format } = await S.parseStudioSidecarText(FIXTURE, fpsOf);
  check([S.isStudioAction({ type: "LOAD_SIDECAR", json: FIXTURE }), S.isStudioAction({ type: "LOAD_SIDECAR", documents, format })]).toEqual([true, true]);
  const neither = 'invalid studio action "LOAD_SIDECAR": exactly one of json or documents and format is required';
  for (const payload of [{}, { documents }, { format }, { json: FIXTURE, documents, format }, { json: FIXTURE, documents }, { json: FIXTURE, format }, { documents, format, json: undefined }]) {
    check(S.isStudioAction({ type: "LOAD_SIDECAR", ...payload })).toBe(false);
    throws({ type: "LOAD_SIDECAR", ...payload }, neither);
  }
  check([S.isStudioAction({ type: "LOAD_SIDECAR", documents: [], format }), S.isStudioAction({ type: "LOAD_SIDECAR", documents, format: "1" }), S.isStudioAction({ type: "LOAD_SIDECAR", json: FIXTURE, documents: undefined })]).toEqual([false, false, false]);
  throws({ type: "LOAD_SIDECAR", documents: [], format }, 'invalid studio action "LOAD_SIDECAR": documents must be an object');
  throws({ type: "LOAD_SIDECAR", json: FIXTURE, documents: undefined }, 'invalid studio action "LOAD_SIDECAR": documents must be an object');
  throws({ type: "LOAD_SIDECAR", documents, format: "1" }, 'invalid studio action "LOAD_SIDECAR": format must be a number');
});

counted("isStudioAction takes MARK_SAVED bare or with documents, and refuses every other payload", () => {
  const documents = S.parseStudioSidecar(sidecarOf({ layers: [WEB_TEXT] }), fpsOf);
  check([S.isStudioAction({ type: "MARK_SAVED" }), S.isStudioAction({ type: "MARK_SAVED", documents }), S.isStudioAction({ type: "MARK_SAVED", documents: {} })]).toEqual([true, true, true]);
  for (const payload of [{ documents: [] }, { documents: null }, { documents: undefined }, { documents: "reel" }, { documents: 1 }]) {
    check(S.isStudioAction({ type: "MARK_SAVED", ...payload })).toBe(false);
    throws({ type: "MARK_SAVED", ...payload }, 'invalid studio action "MARK_SAVED": documents must be an object');
  }
});

counted("a bad composition in a chunked load fails with the json path's message and the file is left unchanged", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  const text = JSON.stringify({ format: 1, compositions: { reel: bulkDocument(200, "x"), still: bulkDocument(200, "x"), third: { layers: [...(bulkDocument(2, "x") as { layers: unknown[] }).layers, { ...WEB_TEXT, id: "bad", fontSize: "big" }] }, fourth: bulkDocument(200, "x") } });
  const expected = (() => {
    try {
      S.parseStudioSidecar(text, fpsOf);
      return "it loaded";
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  })();
  check(expected).toBe("third: layers[2].fontSize must be a number");
  const store = createStudioStore(runnerPlayer(FIVE), { read: async () => text, write: async (_path, body) => { writes.push(body); } });
  await settled(store);
  check([store.loadStatus(), store.loadError(), store.layers().length, store.dirty()]).toEqual(["error", expected, 0, false]);
  store.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.saveError(), store.dirty(), store.layers().length]).toEqual([0, "error", `the sidecar could not be loaded, so it was left unchanged (${expected})`, true, 1]);
  check(await copyStudioTsx(store)).not.toBe("failed");
  await check(S.parseStudioSidecarText(text, fpsOf)).rejects.toThrow(expected);
  await check(S.parseStudioSidecarText("{ nope", fpsOf)).rejects.toThrow("the sidecar is not JSON");
  check(() => S.parseStudioSidecar("{ nope", fpsOf)).toThrow("the sidecar is not JSON");
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
}, 60_000);

counted("a Save while the sidecar's first read is pending writes nothing and says so; once the read settles, Save writes the loaded document with the edit", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const writes: string[] = [];
  let settleRead: (() => void) | null = null;
  const original = sidecarOf({ layers: [{ ...WEB_TEXT, id: "original", text: "Keep me" }], markers: [{ frame: 5, label: "Keep me" }] });
  const store = createStudioStore(runnerPlayer(), { read: () => new Promise<string>((resolve) => { settleRead = () => resolve(original); }), write: async (_path, body) => { writes.push(body); } });
  await new Promise((resolve) => setTimeout(resolve, 20));
  check([store.loadStatus(), store.layers().length, settleRead !== null]).toEqual(["idle", 0, true]);
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.saveError(), store.dirty(), store.loadStatus()]).toEqual([0, "error", "the sidecar is still loading", false, "idle"]);
  check(await copyStudioTsx(store)).not.toBe("failed");
  settleRead!();
  await settled(store);
  check([store.loadStatus(), store.layers()[0]?.id, store.markers()[0]?.label, store.saveStatus(), store.saveError()]).toEqual(["loaded", "original", "Keep me", "idle", null]);
  store.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(store);
  check([writes.length, store.saveStatus(), store.saveError(), store.dirty()]).toEqual([1, "saved", null, false]);
  const written = S.parseStudioSidecar(writes[0], fpsOf).reel;
  check([written.layers.map((layer) => layer.id), written.markers]).toEqual([["original", "layer-1"], [{ frame: 5, label: "Keep me" }]]);
  const absent = createStudioStore(runnerPlayer(), { read: async () => { throw Object.assign(new Error("no file"), { code: "ENOENT" }); }, write: async (_path, body) => { writes.push(body); } });
  await settled(absent);
  absent.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(absent);
  check([absent.loadStatus(), writes.length, absent.saveStatus(), absent.dirty()]).toEqual(["missing", 2, "saved", false]);
  check(S.parseStudioSidecar(writes[1], fpsOf).reel.layers.map((layer) => layer.id)).toEqual(["layer-1"]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

counted("an edit that lands while a Save is in flight is not marked saved: the file lacks it, the window stays dirty and the status says so, and the next Save writes it", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const except = "Saved video.studio.json, except the changes made while it was saving";
  const original = sidecarOf({ layers: [{ ...WEB_TEXT, id: "original" }] });
  const ids = (text: string): string[] => S.parseStudioSidecar(text, fpsOf).reel.layers.map((layer) => layer.id);
  const opens = (write: (path: string, body: string) => Promise<void>): StudioStore => createStudioStore(runnerPlayer(), { read: async () => original, write });
  const writes: string[] = [];
  const atOnce = opens(async (_path, body) => { writes.push(body); });
  await settled(atOnce);
  const saving = saveStudioSidecar(atOnce);
  atOnce.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saving;
  check([writes.length, ids(writes[0]), atOnce.layers().map((layer) => layer.id), atOnce.saveStatus(), atOnce.saveError(), atOnce.dirty(), saveStatusText(atOnce).text]).toEqual([1, ["original"], ["original", "layer-1"], "saved", null, true, except]);
  await saveStudioSidecar(atOnce);
  check([writes.length, ids(writes[1]), atOnce.saveStatus(), atOnce.saveError(), atOnce.dirty(), saveStatusText(atOnce).text]).toEqual([2, ["original", "layer-1"], "saved", null, false, "Saved video.studio.json"]);
  let release: (() => void) | null = null;
  const duringWrite = opens((_path, body) => new Promise<void>((resolve) => { release = () => { writes.push(body); resolve(); }; }));
  await settled(duringWrite);
  const held = saveStudioSidecar(duringWrite);
  while (release === null) await new Promise((resolve) => setTimeout(resolve, 5));
  check([writes.length, duringWrite.saveStatus(), saveStatusText(duringWrite).text]).toEqual([2, "saving", "Saving…"]);
  duringWrite.dispatch({ type: "ADD_LAYER", kind: "text" });
  release();
  await held;
  check([writes.length, ids(writes[2]), duringWrite.layers().map((layer) => layer.id), duringWrite.saveStatus(), duringWrite.saveError(), duringWrite.dirty(), saveStatusText(duringWrite).text]).toEqual([3, ["original"], ["original", "layer-1"], "saved", null, true, except]);
  const untouched = opens(async (_path, body) => { writes.push(body); });
  await settled(untouched);
  untouched.dispatch({ type: "ADD_LAYER", kind: "text" });
  await saveStudioSidecar(untouched);
  check([writes.length, ids(writes[3]), untouched.saveStatus(), untouched.saveError(), untouched.dirty(), saveStatusText(untouched).text]).toEqual([4, ["original", "layer-1"], "saved", null, false, "Saved video.studio.json"]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

// why: a write that lands only when released models a slow disk, so an action can be slipped in while the Save is in flight.
type Disk = { landed: string[]; pending: { body: string; release: () => void; fail: () => void }[] };
const slowDisk =
  (disk: Disk): ((path: string, body: string) => Promise<void>) =>
  (_path, body) =>
    new Promise<void>((resolve, reject) => {
      disk.pending.push({ body, release: () => { disk.landed.push(body); resolve(); }, fail: () => reject(new Error("disk full")) });
    });
async function until(ready: () => boolean): Promise<void> {
  const start = Date.now();
  while (!ready() && Date.now() - start < 20_000) await new Promise((resolve) => setTimeout(resolve, 5));
  if (!ready()) throw new Error("the Save did not reach its write within 20 s");
}
const PATHS = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
const paths = (on: boolean): void => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = on ? PATHS : undefined;
};

counted("a change that brings the window back to the saved content while a Save is in flight is judged against the file: an undo, a delete, an edit back to the saved value or a marker removed again leaves the window dirty with the except wording, and the next Save writes it", async () => {
  paths(true);
  const except = "Saved video.studio.json, except the changes made while it was saving";
  const plain = "Saved video.studio.json";
  const original = sidecarOf({ layers: [{ ...WEB_TEXT, id: "original" }] });
  const missing = (): Promise<string> => Promise.reject(Object.assign(new Error("no file"), { code: "ENOENT" }));
  const content = (text: string): string => {
    const reel = S.parseStudioSidecar(text, fpsOf).reel;
    return json([reel.layers.map((layer) => layer.id), reel.layers[0]?.x, reel.markers]);
  };
  const shown = (store: StudioStore): string => json([store.layers().map((layer) => layer.id), store.layers()[0]?.x, store.markers()]);
  const view = (store: StudioStore): unknown[] => [store.dirty(), store.saveStatus(), store.saveError(), store.editedWhileSaving(), saveStatusText(store).text, saveStatusText(store).color];
  const overtaken = [true, "saved", null, true, except, INK.amber];
  const clean = [false, "saved", null, false, plain, INK.emerald];
  const unsaved = [true, "saved", null, false, "Unsaved changes", INK.amber];
  const add: S.StudioAction = { type: "ADD_LAYER", kind: "text" };
  const cases: [string, S.StudioAction[], S.StudioAction, boolean, boolean, unknown[]][] = [
    ["an undo of the saved edit", [add], { type: "UNDO" }, false, true, overtaken],
    ["an undo over a missing sidecar", [add], { type: "UNDO" }, true, false, overtaken],
    ["a delete of the saved layer", [add], { type: "DELETE_SELECTED" }, true, false, overtaken],
    ["an edit back to the saved value", [{ type: "UPDATE_LAYER", id: "original", patch: { x: 30 } }], { type: "UPDATE_LAYER", id: "original", patch: { x: 10 } }, false, true, overtaken],
    ["a marker removed again", [{ type: "ADD_MARKER", frame: 5, label: "gone" }], { type: "DELETE_MARKER", frame: 5 }, false, true, overtaken],
    ["an undo of one of two edits", [add, add], { type: "UNDO" }, false, false, overtaken],
    ["a redo", [add, { type: "UNDO" }], { type: "REDO" }, false, false, overtaken],
    ["no change", [add], { type: "SEEK", frame: 3 }, false, false, clean],
  ];
  for (const [label, edits, during, absent, back, outcome] of cases) {
    const disk: Disk = { landed: [], pending: [] };
    const store = createStudioStore(runnerPlayer(), { read: absent ? missing : async () => original, write: slowDisk(disk) });
    await settled(store);
    for (const edit of edits) store.dispatch(edit);
    const written = shown(store);
    const saving = saveStudioSidecar(store);
    await until(() => disk.pending.length === 1);
    check([store.saveStatus(), disk.landed.length], label).toEqual(["saving", 0]);
    store.dispatch(during);
    check(shown(store) !== written, `${label}: the window after the change`).toBe(outcome !== clean);
    disk.pending[0].release();
    await saving;
    check([content(disk.landed[0]), back ? shown(store) === content(original) : null, ...view(store)], label).toEqual([written, back ? true : null, ...outcome]);
    const again = saveStudioSidecar(store);
    await until(() => disk.pending.length === 2);
    check(store.saveStatus(), label).toBe("saving");
    disk.pending[1].release();
    await again;
    check([content(disk.landed[1]) === shown(store), ...view(store)], `${label}: the next Save`).toEqual([true, ...clean]);
  }
  const disk: Disk = { landed: [], pending: [] };
  const store = createStudioStore(runnerPlayer(), { read: async () => original, write: slowDisk(disk) });
  await settled(store);
  store.dispatch(add);
  const saving = saveStudioSidecar(store);
  await until(() => disk.pending.length === 1);
  store.dispatch(add);
  disk.pending[0].release();
  await saving;
  check([content(disk.landed[0]), shown(store), ...view(store)], "an edit during the Save").toEqual([json([["original", "layer-1"], 10, []]), json([["original", "layer-1", "layer-2"], 10, []]), ...overtaken]);
  store.dispatch({ type: "ADD_MARKER", frame: 3 });
  check(view(store), "a later edit").toEqual(unsaved);
  store.dispatch({ type: "UNDO" });
  check(view(store), "the later edit undone").toEqual(unsaved);
  store.dispatch({ type: "UNDO" });
  check([shown(store) === content(disk.landed[0]), ...view(store)], "back on the file's content").toEqual([true, ...clean]);
  store.dispatch({ type: "REDO" });
  check(view(store), "redo").toEqual(unsaved);
  store.dispatch({ type: "UNDO" });
  check(view(store), "undo").toEqual(clean);
  paths(false);
});

counted("a Save called while one is in flight waits for it and then writes the window itself: one write is pending at a time, each promise settles after its own write, and a failed write before does not stop the next", async () => {
  paths(true);
  const original = sidecarOf({ layers: [{ ...WEB_TEXT, id: "original" }] });
  const ids = (text: string): string[] => S.parseStudioSidecar(text, fpsOf).reel.layers.map((layer) => layer.id);
  const disk: Disk = { landed: [], pending: [] };
  const store = createStudioStore(runnerPlayer(), { read: async () => original, write: slowDisk(disk) });
  await settled(store);
  const done: number[] = [];
  const track = (order: number, saving: Promise<void>): Promise<void> => saving.then(() => { done.push(order); });
  const add = (): void => store.dispatch({ type: "ADD_LAYER", kind: "text" });
  add();
  const first = track(1, saveStudioSidecar(store));
  await until(() => disk.pending.length === 1);
  add();
  const second = track(2, saveStudioSidecar(store));
  const third = track(3, saveStudioSidecar(store));
  await new Promise((resolve) => setTimeout(resolve, 20));
  check([disk.pending.length, done, store.saveStatus(), saveStatusText(store).text]).toEqual([1, [], "saving", "Saving…"]);
  disk.pending[0].release();
  await first;
  await until(() => disk.pending.length === 2);
  check([done, ids(disk.landed[0]), store.saveStatus(), saveStatusText(store).text]).toEqual([[1], ["original", "layer-1"], "saving", "Saving…"]);
  disk.pending[1].release();
  await second;
  await until(() => disk.pending.length === 3);
  check([done, disk.landed.map(ids), store.saveStatus()]).toEqual([[1, 2], [["original", "layer-1"], ["original", "layer-1", "layer-2"]], "saving"]);
  disk.pending[2].release();
  await third;
  const written = ["original", "layer-1", "layer-2"];
  check([done, disk.landed.map(ids), store.dirty(), store.saveStatus(), store.saveError(), saveStatusText(store).text]).toEqual([[1, 2, 3], [["original", "layer-1"], written, written], false, "saved", null, "Saved video.studio.json"]);
  add();
  const failing = track(4, saveStudioSidecar(store));
  await until(() => disk.pending.length === 4);
  add();
  const queued = track(5, saveStudioSidecar(store));
  await new Promise((resolve) => setTimeout(resolve, 20));
  check(disk.pending.length).toBe(4);
  disk.pending[3].fail();
  await failing;
  await until(() => disk.pending.length === 5);
  check([done, store.saveStatus(), saveStatusText(store).text], "the queued Save starts once the failed one settles").toEqual([[1, 2, 3, 4], "saving", "Saving…"]);
  disk.pending[4].release();
  await queued;
  check([done, ids(disk.landed[3]), store.saveStatus(), store.saveError(), store.dirty(), saveStatusText(store).text]).toEqual([[1, 2, 3, 4, 5], ["original", "layer-1", "layer-2", "layer-3", "layer-4"], "saved", null, false, "Saved video.studio.json"]);
  paths(false);
});

counted("a store created with a known sidecar path starts reading it at once", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  let reads = 0;
  const store = createStudioStore(runnerPlayer(), { read: async () => { reads += 1; return FIXTURE; } });
  check(reads).toBe(1);
  await settled(store);
  check([store.loadStatus(), store.layers().length, store.dirty()]).toEqual(["loaded", 6, false]);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
});

counted("exportStudioMp4 reports an export that fails as an error with its reason", async () => {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/project/video.tsx", sidecar: "/tmp/project/video.studio.json" };
  const store = createStudioStore(runnerPlayer(), { load: false });
  check([store.mp4Status(), store.mp4Message()]).toEqual(["idle", null]);
  store.dispatch({ type: "ADD_LAYER", kind: "text" });
  await check(exportStudioMp4(store, "/tmp/nsp-out.mp4")).rejects.toThrow(/./);
  check(store.mp4Status()).toBe("error");
  check(store.mp4Message()).not.toBeNull();
  check(store.mp4Message()!.length).toBeGreaterThan(3);
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = undefined;
  const noEntry = createStudioStore(runnerPlayer(), { load: false });
  check(outputSuggestions(noEntry)).toEqual([]);
  await check(exportStudioMp4(noEntry, "/tmp/x.mp4")).rejects.toThrow("no entry path");
  check(noEntry.mp4Status()).toBe("error");
});

counted("mp4StatusText names each export status in words", () => {
  check([mp4StatusText("idle", null), mp4StatusText("idle", "/tmp/a.mp4"), mp4StatusText("rendering", null), mp4StatusText("error", null)]).toEqual([null, null, null, null]);
  check([mp4StatusText("rendering", "/tmp/a.mp4"), mp4StatusText("done", "/tmp/a.mp4"), mp4StatusText("error", "supermotion render exited with code 1")]).toEqual([
    "Rendering /tmp/a.mp4",
    "Exported /tmp/a.mp4",
    "Export failed: supermotion render exited with code 1",
  ]);
});

async function harness(options: Record<string, unknown>): Promise<App> {
  return open("./state.tsx", { width: 1175, height: 800, platform: "macos", host: { params: options } });
}

const text = (app: App, selector: string): string => app.accessibility(selector)?.name ?? "";

counted("the harness app binds the store to the preview player", async () => {
  const app = await harness({ sidecar: "/tmp/nsp-missing/state.studio.json", entry: "/tmp/project/video.tsx" });
  check(text(app, "id:state-comp")).toBe("main");
  check(text(app, "id:state-player-comp")).toBe("main");
  check(text(app, "id:state-frame")).toBe("0");
  check(text(app, "id:state-timecode")).toBe("00:00.00 | 0 / 60");
  check(text(app, "id:state-load-status")).toBe("error");
  check(text(app, "id:state-load-error")).toContain("not granted");
  check(text(app, "id:state-sidecar")).toBe("/tmp/nsp-missing/state.studio.json");
  check(text(app, "id:state-suggest")).toBe("out/main.mp4");
  check(text(app, "id:state-layers")).toBe("0");
  await app.press("label:Seek to 30");
  check(text(app, "id:state-frame")).toBe("30");
  check(text(app, "id:state-timecode")).toBe("00:01.00 | 30 / 60");
  await app.press("label:Jump to end");
  check(text(app, "id:state-frame")).toBe("59");
  check(text(app, "id:state-timecode")).toBe("00:01.29 | 59 / 60");
  await app.press("label:Jump to start");
  check(text(app, "id:state-frame")).toBe("0");
  await app.press("label:Switch to main");
  check([text(app, "id:state-comp"), text(app, "id:state-player-comp")]).toEqual(["main", "main"]);
  await app.press("label:Load fixture");
  check([text(app, "id:state-layers"), text(app, "id:state-selected"), text(app, "id:state-dirty")]).toEqual(["0", "", "false"]);
  await app.press("label:Add a text layer");
  check([text(app, "id:state-layers"), text(app, "id:state-selected"), text(app, "id:state-dirty"), text(app, "id:state-undo")]).toEqual(["1", "layer-1", "true", "1"]);
  await app.press("label:Mark saved");
  check(text(app, "id:state-dirty")).toBe("false");
  await app.press("label:Begin gesture");
  check(text(app, "id:state-gesture")).toBe("true");
  await app.press("label:Move selection");
  await app.press("label:Move selection");
  await app.press("label:End gesture");
  check([text(app, "id:state-gesture"), text(app, "id:state-undo")]).toEqual(["false", "2"]);
  await app.press("label:Undo");
  check(text(app, "id:state-undo")).toBe("1");
  await app.press("label:Redo");
  check(text(app, "id:state-undo")).toBe("2");
  await app.press("label:Set loop");
  check(text(app, "id:state-loop")).toBe("true");
  await app.press("label:Loop playback");
  check(text(app, "id:state-loop")).toBe("false");
  await app.press("label:Rate 2x");
  check(text(app, "id:state-player-rate")).toBe("2");
  await app.press("label:Export mp4");
  check(text(app, "id:state-mp4-status")).toBe("error");
  check(text(app, "id:state-mp4-message")!.length).toBeGreaterThan(3);
  await app.press("label:Add a shape layer");
  check([text(app, "id:state-layers"), text(app, "id:state-selected")]).toEqual(["2", "layer-2"]);
});

counted("the harness app reports a missing or loaded sidecar through the host params", async () => {
  const app = await harness({ sidecar: "/tmp/nsp-probe-fs/nsh.json" });
  check(text(app, "id:state-load-status")).toBe("error");
  check(text(app, "id:state-load-error")!.length).toBeGreaterThan(3);
  check(text(app, "id:state-suggest")).toBe("");
  const none = await harness({});
  check([text(none, "id:state-load-status"), text(none, "id:state-sidecar"), text(none, "id:state-load-error")]).toEqual(["missing", "", ""]);
});
