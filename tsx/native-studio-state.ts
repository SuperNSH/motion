import { clampFrame, clampMarks, PLAYBACK_RATES } from "./playback";

// why: every limit here is the one crates/nsh-motion/src/studio_edits.rs reads a sidecar with, so Save never writes a file it refuses.
export const MAX_LAYERS = 1024;
export const MAX_UNDO = 100;
export const MAX_KEYFRAMES = 512;
export const MAX_TRANSITION = 240;
export const DEFAULT_TRANSITION = 12;
export const SIDECAR_FORMAT = 1;
export const MAX_DOCUMENT_BYTES = 2 * 1024 * 1024;
export const MAX_MARKER_LABEL = 120;
export const MAX_COORDINATE = 100_000;
export const MAX_ROTATION = 36_000;
export const MAX_FRAMES = 10_000_000;
export const MAX_IMAGE_SRC = 512;
export const MAX_BLUR = 100;
export const MAX_SHADOW_BLUR = 200;
export const MAX_STROKE_WIDTH = 200;
export const MAX_PADDING = 400;
export const MAX_RADIUS = 400;
export const MAX_TEXT_LENGTH = 4000;
export const MAX_FONT_FAMILY_LENGTH = 40;
export const MAX_FONT_SIZE = 2000;
export const MAX_LETTER_SPACING = 40;
export const MAX_TEXT_WIDTH = 100_000;
export const MIN_SCALE = 0.01;
export const MAX_SCALE = 100;
export const MIN_STAR_POINTS = 3;
export const MAX_STAR_POINTS = 24;
export const MIN_STAR_INNER = 0.05;
export const MAX_STAR_INNER = 0.95;
export const MIN_HEAD_LENGTH = 4;
export const MAX_HEAD_LENGTH = 120;
export const MIN_HEAD_ANGLE = 5;
export const MAX_HEAD_ANGLE = 80;
export const BLUR_SIGMA = 24;
export const CSS_BLUR_RADIUS_PER_SIGMA = 1;
export const BACK_TENSION = 1.70158;
export const STAR_INNER = 0.45;
export const ARROW_HEAD = 24;
export const ARROW_ANGLE = Math.PI / 6;
export const STUDIO_FONT_FAMILIES = ["Inter", "Space Grotesk", "Newsreader", "Oswald", "JetBrains Mono"];
export const BLEND_MODES = ["normal", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity", "plus-darker", "plus-lighter"] as const;
export const FITS = ["fill", "cover", "contain", "none", "scale-down"] as const;
export const FONT_STYLES = ["normal", "italic"] as const;
export const TEXT_TRANSFORMS = ["none", "uppercase", "lowercase", "capitalize"] as const;
export const DECORATIONS = ["none", "underline", "line-through"] as const;
export const SNAP_MARGIN = 6;
export const NUDGE = 1;
export const NUDGE_BIG = 10;
export const DEFAULT_LAYER_DURATION = 90;
// why: the sidecar refuses a scale keyframe below 0.01, and the frames a spring pop dips under it are already at opacity 0.
const BAKED_SCALE_FLOOR = MIN_SCALE;
const COPY_OFFSET = 16;

const LINE_WIDTH = 4;
const LINE_COLOR = "#ffffff";
const TSX_INDENT = "    ";
const KINDS: readonly StudioKind[] = ["text", "shape", "badge", "image"];
const SHAPES: readonly StudioShape[] = ["rect", "ellipse", "triangle", "star", "line", "arrow"];
const ALIGNMENTS: readonly StudioAlign[] = ["left", "center", "right"];
const EASINGS: readonly StudioEasing[] = ["linear", "easeIn", "easeOut", "easeInOut", "spring"];
const TRANSITION_KINDS: readonly TransitionKind[] = ["fade", "slideUp", "slideDown", "slideLeft", "slideRight", "scalePop", "blur", "wipe", "circleIris"];
const KEYFRAME_PROPS: readonly KeyframeProp[] = ["x", "y", "scale", "rotation", "opacity"];
const TOOLS: readonly StudioTool[] = ["select", "text", "shape", "badge", "hand", "razor"];
const TABS: readonly StudioTab[] = ["inspector", "animate", "layers", "project"];
const EDGES: readonly StudioAlignEdge[] = ["left", "centerH", "right", "top", "centerV", "bottom"];
const DIRECTIONS: readonly ("up" | "down" | "front" | "back")[] = ["up", "down", "front", "back"];
const EMPTY_DOCUMENT: StudioDocument = { layers: [], markers: [] };
const NO_KEYFRAMES: readonly Keyframe[] = [];

export type StudioTool = "select" | "text" | "shape" | "badge" | "hand" | "razor";
export type StudioKind = "text" | "shape" | "badge" | "image";
export type StudioShape = "rect" | "ellipse" | "triangle" | "star" | "line" | "arrow";
export type StudioAlign = "left" | "center" | "right";
export type StudioEasing = "linear" | "easeIn" | "easeOut" | "easeInOut" | "spring";
export type TransitionKind = "fade" | "slideUp" | "slideDown" | "slideLeft" | "slideRight" | "scalePop" | "blur" | "wipe" | "circleIris";
export type KeyframeProp = "x" | "y" | "scale" | "rotation" | "opacity";
export type Keyframe = { frame: number; value: number; easing: StudioEasing };
export type StudioKeyframes = Partial<Record<KeyframeProp, Keyframe[]>>;
export type StudioTransition = { kind: TransitionKind; duration: number; easing: StudioEasing };
export type StudioShadow = { color: string; x: number; y: number; blur: number };
export type StudioBlendMode = (typeof BLEND_MODES)[number];
export type StudioFit = (typeof FITS)[number];
export type StudioFontStyle = (typeof FONT_STYLES)[number];
export type StudioTextTransform = (typeof TEXT_TRANSFORMS)[number];
export type StudioTextDecoration = (typeof DECORATIONS)[number];
export type StudioGradientStop = { at: number; color: string };
export type StudioGradient = { angle: number; stops: StudioGradientStop[] };
export type StudioFill = string | StudioGradient | null;
export type StudioTextStyle = {
  text: string;
  fontFamily: string;
  fontSize: number;
  fontWeight: number;
  letterSpacing: number;
  lineHeight: number;
  align: StudioAlign;
  color: string;
  fontStyle: StudioFontStyle;
  textTransform: StudioTextTransform;
  textDecoration: StudioTextDecoration;
  maxWidth: number | null;
};
export type StudioBoxStyle = { fill: StudioFill; stroke: string | null; strokeWidth: number; radius: number | null };
export type StudioLayer = {
  id: string;
  kind: StudioKind;
  name: string;
  visible: boolean;
  locked: boolean;
  from: number;
  duration: number;
  x: number;
  y: number;
  width: number;
  height: number;
  rotation: number;
  opacity: number;
  scale: number;
  blend: StudioBlendMode;
  blur: number;
  backdropBlur: number;
  src: string | null;
  fit: StudioFit;
  starPoints: number;
  starInner: number;
  headLength: number;
  headAngle: number;
  text: StudioTextStyle | null;
  box: StudioBoxStyle | null;
  shape: StudioShape | null;
  padding: number | null;
  shadow: StudioShadow | null;
  keyframes: StudioKeyframes;
  transitionIn: StudioTransition | null;
  transitionOut: StudioTransition | null;
};
export type StudioLayerPatch = {
  name?: string;
  visible?: boolean;
  from?: number;
  duration?: number;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  rotation?: number;
  opacity?: number;
  scale?: number;
  blend?: StudioBlendMode;
  blur?: number;
  backdropBlur?: number;
  src?: string;
  fit?: StudioFit;
  starPoints?: number;
  starInner?: number;
  headLength?: number;
  headAngle?: number;
  text?: Partial<StudioTextStyle>;
  box?: Partial<StudioBoxStyle>;
  shape?: StudioShape;
  padding?: number;
  shadow?: StudioShadow | null;
  keyframes?: StudioKeyframes;
  transitionIn?: StudioTransition | null;
  transitionOut?: StudioTransition | null;
};
export type StudioMarker = { frame: number; label: string };
export type StudioTab = "inspector" | "animate" | "layers" | "project";
export type StudioAlignEdge = "left" | "centerH" | "right" | "top" | "centerV" | "bottom";
export type StudioComp = { id: string; width: number; height: number; fps: number; duration: number };
export type StudioDocument = { layers: StudioLayer[]; markers: StudioMarker[] };
export type StudioDocuments = Record<string, StudioDocument>;
export type StudioSnapshot = { compId: string; layers: StudioLayer[]; selectedIds: string[]; markers: StudioMarker[] };
export type StudioGesture = { pushed: boolean };
export type StudioState = {
  comps: StudioComp[];
  activeCompId: string | null;
  documents: Record<string, StudioDocument>;
  tool: StudioTool;
  selectedIds: string[];
  frame: number;
  playing: boolean;
  loop: boolean;
  rate: number;
  inFrame: number | null;
  outFrame: number | null;
  marksByComp: Record<string, { in: number | null; out: number | null }>;
  zoom: "fit" | number;
  pan: { x: number; y: number };
  safeAreas: boolean;
  grid: boolean;
  activeTab: StudioTab;
  clipboard: StudioLayer[];
  undoStack: StudioSnapshot[];
  redoStack: StudioSnapshot[];
  dirty: boolean;
  saved: StudioDocuments | null;
  nextId: number;
  gesture: StudioGesture | null;
  copies: number;
};
export type StudioAction =
  | { type: "SELECT_TOOL"; tool: StudioTool }
  | { type: "ADD_LAYER"; kind: StudioKind; shape?: StudioShape; at?: { x: number; y: number } }
  | { type: "UPDATE_LAYER"; id: string; patch: StudioLayerPatch }
  | { type: "DELETE_SELECTED" }
  | { type: "DUPLICATE_SELECTED" }
  | { type: "COPY_SELECTED" }
  | { type: "PASTE_CLIPBOARD" }
  | { type: "SELECT_LAYER"; id: string; extend?: boolean }
  | { type: "TOGGLE_SELECT_LAYER"; id: string }
  | { type: "CLEAR_SELECTION" }
  | { type: "MOVE_SELECTED"; dx: number; dy: number }
  | { type: "RESIZE_LAYER"; id: string; x: number; y: number; width: number; height: number }
  | { type: "ROTATE_LAYER"; id: string; rotation: number }
  | { type: "NUDGE_SELECTED"; dx: number; dy: number }
  | { type: "ALIGN_SELECTED"; edge: StudioAlignEdge }
  | { type: "REORDER_LAYER"; id: string; dir: "up" | "down" | "front" | "back" }
  | { type: "TOGGLE_VISIBLE"; id: string }
  | { type: "TOGGLE_LOCK"; id: string }
  | { type: "SPLIT_CLIP_AT"; id: string; frame: number }
  | { type: "TRIM_CLIP_START"; id: string; from: number }
  | { type: "TRIM_CLIP_END"; id: string; end: number }
  | { type: "MOVE_CLIP"; id: string; from: number }
  | { type: "SET_KEYFRAME"; id: string; prop: KeyframeProp; frame: number; value: number; easing?: StudioEasing }
  | { type: "DELETE_KEYFRAME"; id: string; prop: KeyframeProp; frame: number }
  | { type: "SET_KEYFRAME_EASING"; id: string; prop: KeyframeProp; frame: number; easing: StudioEasing }
  | { type: "SET_TRANSITION"; id: string; edge: "in" | "out"; transition: StudioTransition | null }
  | { type: "ADD_MARKER"; frame: number; label?: string }
  | { type: "DELETE_MARKER"; frame: number }
  | { type: "SEEK"; frame: number }
  | { type: "SET_IN" }
  | { type: "SET_OUT" }
  | { type: "CLEAR_MARKS" }
  | { type: "TOGGLE_PLAY" }
  | { type: "PLAY" }
  | { type: "PAUSE" }
  | { type: "TOGGLE_LOOP" }
  | { type: "SET_RATE"; rate: number }
  | { type: "SET_ZOOM"; zoom: "fit" | number }
  | { type: "SET_PAN"; x: number; y: number }
  | { type: "UNDO" }
  | { type: "REDO" }
  | { type: "SWITCH_COMP"; id: string }
  | { type: "SET_TAB"; tab: StudioTab }
  | { type: "TOGGLE_SAFE" }
  | { type: "TOGGLE_GRID" }
  | { type: "LOAD_SIDECAR"; json: unknown; documents?: undefined }
  | { type: "LOAD_SIDECAR"; documents: StudioDocuments; format: number; json?: undefined }
  | { type: "MARK_SAVED" }
  | { type: "SYNC_PLAYBACK"; frame?: number; playing?: boolean; loop?: boolean; rate?: number; inFrame?: number | null; outFrame?: number | null; compId?: string }
  | { type: "LOAD_COMPS"; comps: StudioComp[] }
  | { type: "BEGIN_GESTURE" }
  | { type: "END_GESTURE" };
export type PlacedLayer = {
  local: number;
  left: number;
  top: number;
  width: number;
  height: number;
  rotation: number;
  scale: number;
  opacity: number;
  blur: number;
  wipe: number | null;
  iris: number | null;
};
export type LayerBounds = { left: number; top: number; right: number; bottom: number };

export function initialStudioState(overrides: Partial<StudioState> = {}): StudioState {
  return {
    comps: [],
    activeCompId: null,
    documents: {},
    tool: "select",
    selectedIds: [],
    frame: 0,
    playing: false,
    loop: false,
    rate: 1,
    inFrame: null,
    outFrame: null,
    marksByComp: {},
    zoom: "fit",
    pan: { x: 0, y: 0 },
    safeAreas: true,
    grid: false,
    activeTab: "inspector",
    clipboard: [],
    undoStack: [],
    redoStack: [],
    dirty: false,
    saved: null,
    nextId: 1,
    gesture: null,
    copies: 0,
    ...overrides,
  };
}

type FieldKind = "string" | "number" | "number|string" | "number|null" | "boolean" | "object" | "array" | "object|null" | "any";
type ActionFields = { required: [string, FieldKind][]; optional: [string, FieldKind][]; either?: readonly (readonly string[])[] };
const ACTION_FIELDS: Record<StudioAction["type"], ActionFields> = {
  SELECT_TOOL: { required: [["tool", "string"]], optional: [] },
  ADD_LAYER: { required: [["kind", "string"]], optional: [["shape", "string"], ["at", "object"]] },
  UPDATE_LAYER: { required: [["id", "string"], ["patch", "object"]], optional: [] },
  DELETE_SELECTED: { required: [], optional: [] },
  DUPLICATE_SELECTED: { required: [], optional: [] },
  COPY_SELECTED: { required: [], optional: [] },
  PASTE_CLIPBOARD: { required: [], optional: [] },
  SELECT_LAYER: { required: [["id", "string"]], optional: [["extend", "boolean"]] },
  TOGGLE_SELECT_LAYER: { required: [["id", "string"]], optional: [] },
  CLEAR_SELECTION: { required: [], optional: [] },
  MOVE_SELECTED: { required: [["dx", "number"], ["dy", "number"]], optional: [] },
  RESIZE_LAYER: { required: [["id", "string"], ["x", "number"], ["y", "number"], ["width", "number"], ["height", "number"]], optional: [] },
  ROTATE_LAYER: { required: [["id", "string"], ["rotation", "number"]], optional: [] },
  NUDGE_SELECTED: { required: [["dx", "number"], ["dy", "number"]], optional: [] },
  ALIGN_SELECTED: { required: [["edge", "string"]], optional: [] },
  REORDER_LAYER: { required: [["id", "string"], ["dir", "string"]], optional: [] },
  TOGGLE_VISIBLE: { required: [["id", "string"]], optional: [] },
  TOGGLE_LOCK: { required: [["id", "string"]], optional: [] },
  SPLIT_CLIP_AT: { required: [["id", "string"], ["frame", "number"]], optional: [] },
  TRIM_CLIP_START: { required: [["id", "string"], ["from", "number"]], optional: [] },
  TRIM_CLIP_END: { required: [["id", "string"], ["end", "number"]], optional: [] },
  MOVE_CLIP: { required: [["id", "string"], ["from", "number"]], optional: [] },
  SET_KEYFRAME: { required: [["id", "string"], ["prop", "string"], ["frame", "number"], ["value", "number"]], optional: [["easing", "string"]] },
  DELETE_KEYFRAME: { required: [["id", "string"], ["prop", "string"], ["frame", "number"]], optional: [] },
  SET_KEYFRAME_EASING: { required: [["id", "string"], ["prop", "string"], ["frame", "number"], ["easing", "string"]], optional: [] },
  SET_TRANSITION: { required: [["id", "string"], ["edge", "string"]], optional: [["transition", "object|null"]] },
  ADD_MARKER: { required: [["frame", "number"]], optional: [["label", "string"]] },
  DELETE_MARKER: { required: [["frame", "number"]], optional: [] },
  SEEK: { required: [["frame", "number"]], optional: [] },
  SET_IN: { required: [], optional: [] },
  SET_OUT: { required: [], optional: [] },
  CLEAR_MARKS: { required: [], optional: [] },
  TOGGLE_PLAY: { required: [], optional: [] },
  PLAY: { required: [], optional: [] },
  PAUSE: { required: [], optional: [] },
  TOGGLE_LOOP: { required: [], optional: [] },
  SET_RATE: { required: [["rate", "number"]], optional: [] },
  SET_ZOOM: { required: [["zoom", "number|string"]], optional: [] },
  SET_PAN: { required: [["x", "number"], ["y", "number"]], optional: [] },
  UNDO: { required: [], optional: [] },
  REDO: { required: [], optional: [] },
  SWITCH_COMP: { required: [["id", "string"]], optional: [] },
  SET_TAB: { required: [["tab", "string"]], optional: [] },
  TOGGLE_SAFE: { required: [], optional: [] },
  TOGGLE_GRID: { required: [], optional: [] },
  // why: the store hands LOAD_SIDECAR documents it parsed between macrotasks; json stays for one-call callers such as the model-checker mirror and the tests.
  LOAD_SIDECAR: { required: [], optional: [["json", "any"], ["documents", "object"], ["format", "number"]], either: [["json"], ["documents", "format"]] },
  MARK_SAVED: { required: [], optional: [] },
  SYNC_PLAYBACK: {
    required: [],
    optional: [["frame", "number"], ["playing", "boolean"], ["loop", "boolean"], ["rate", "number"], ["inFrame", "number|null"], ["outFrame", "number|null"], ["compId", "string"]],
  },
  LOAD_COMPS: { required: [["comps", "array"]], optional: [] },
  BEGIN_GESTURE: { required: [], optional: [] },
  END_GESTURE: { required: [], optional: [] },
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function fieldMatches(value: unknown, kind: FieldKind): boolean {
  switch (kind) {
    case "string":
      return typeof value === "string";
    case "number":
      return typeof value === "number";
    case "number|string":
      return typeof value === "number" || typeof value === "string";
    case "number|null":
      return typeof value === "number" || value === null;
    case "boolean":
      return typeof value === "boolean";
    case "object":
      return isRecord(value);
    case "array":
      return Array.isArray(value);
    case "object|null":
      return value === null || isRecord(value);
    case "any":
      return true;
  }
}

function payloadProblem(action: Record<string, unknown>, fields: ActionFields): string | null {
  for (const [key, kind] of [...fields.required, ...fields.optional]) {
    if (!(key in action)) {
      if (fields.required.some(([name]) => name === key)) return `${key} is required`;
      continue;
    }
    if (!fieldMatches(action[key], kind)) return `${key} must be ${describeKind(kind)}`;
  }
  const groups = fields.either ?? [];
  const complete = groups.filter((keys) => keys.every((key) => key in action));
  const touched = groups.filter((keys) => keys.some((key) => key in action));
  if (groups.length > 0 && (complete.length !== 1 || touched.length !== 1)) return `exactly one of ${groups.map((keys) => keys.join(" and ")).join(" or ")} is required`;
  return null;
}

function describeKind(kind: FieldKind): string {
  switch (kind) {
    case "string":
      return "a string";
    case "number":
      return "a number";
    case "number|string":
      return "a number or a string";
    case "number|null":
      return "a number or null";
    case "boolean":
      return "a boolean";
    case "object":
      return "an object";
    case "array":
      return "an array";
    case "object|null":
      return "an object or null";
    case "any":
      return "given";
  }
}

export function isStudioAction(value: unknown): value is StudioAction {
  if (!isRecord(value) || typeof value.type !== "string") return false;
  const fields = ACTION_FIELDS[value.type as StudioAction["type"]];
  return fields !== undefined && payloadProblem(value, fields) === null;
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function isKind(value: unknown): value is StudioKind {
  return KINDS.includes(value as StudioKind);
}

function isShape(value: unknown): value is StudioShape {
  return SHAPES.includes(value as StudioShape);
}

function isEasing(value: unknown): value is StudioEasing {
  return EASINGS.includes(value as StudioEasing);
}

function isTransitionKind(value: unknown): value is TransitionKind {
  return TRANSITION_KINDS.includes(value as TransitionKind);
}

function isAlign(value: unknown): value is StudioAlign {
  return ALIGNMENTS.includes(value as StudioAlign);
}

function isBlend(value: unknown): value is StudioBlendMode {
  return BLEND_MODES.includes(value as StudioBlendMode);
}

function isFit(value: unknown): value is StudioFit {
  return FITS.includes(value as StudioFit);
}

function isFontStyle(value: unknown): value is StudioFontStyle {
  return FONT_STYLES.includes(value as StudioFontStyle);
}

function isTextTransform(value: unknown): value is StudioTextTransform {
  return TEXT_TRANSFORMS.includes(value as StudioTextTransform);
}

function isDecoration(value: unknown): value is StudioTextDecoration {
  return DECORATIONS.includes(value as StudioTextDecoration);
}

function isGradient(value: unknown): value is StudioGradient {
  return isRecord(value) && finite(value.angle) && Array.isArray(value.stops);
}

function isPrintableText(text: string): boolean {
  for (const char of text) {
    const code = char.charCodeAt(0);
    if (code < 32 || (code >= 127 && code <= 159)) return false;
  }
  return true;
}

const IMAGE_EXTENSIONS: readonly string[] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

function isImageName(name: string): boolean {
  const dot = name.lastIndexOf(".");
  return dot >= 0 && IMAGE_EXTENSIONS.includes(name.slice(dot + 1).toLowerCase());
}

export function isProjectImagePath(src: string): boolean {
  if (src.startsWith("/") || src.includes("\\") || src.includes(":")) return false;
  const segments = src.split("/");
  return segments.every((segment) => segment !== "" && segment !== "." && segment !== "..") && isImageName(src);
}

function isKeyframeProp(value: unknown): value is KeyframeProp {
  return KEYFRAME_PROPS.includes(value as KeyframeProp);
}

function hexDigit(code: number): number {
  if (code >= 48 && code <= 57) return code - 48;
  if (code >= 97 && code <= 102) return code - 87;
  if (code >= 65 && code <= 70) return code - 55;
  return -1;
}

export function parseColor(text: string): number | null {
  if (text.charCodeAt(0) !== 35) return null;
  const length = text.length - 1;
  if (length !== 6 && length !== 8) return null;
  let value = 0;
  for (let index = 1; index < text.length; index++) {
    const digit = hexDigit(text.charCodeAt(index));
    if (digit < 0) return null;
    value = value * 16 + digit;
  }
  return length === 6 ? value * 256 + 255 : value;
}

function isIdText(text: string): boolean {
  if (text.length < 1 || text.length > 64) return false;
  for (let index = 0; index < text.length; index++) {
    const code = text.charCodeAt(index);
    const ok = (code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122) || code === 95 || code === 45;
    if (!ok) return false;
  }
  return true;
}

export function hexColor(value: number): string {
  const body = (value & 0xff) === 0xff ? (value >>> 8).toString(16).padStart(6, "0") : value.toString(16).padStart(8, "0");
  return `#${body}`;
}

function normalizeColor(text: string): string | null {
  const value = parseColor(text);
  return value === null ? null : hexColor(value);
}

function activeComp(state: StudioState): StudioComp | null {
  return state.comps.find((comp) => comp.id === state.activeCompId) ?? null;
}

function documentOf(state: StudioState): StudioDocument {
  const id = state.activeCompId;
  return (id !== null && state.documents[id]) || EMPTY_DOCUMENT;
}

function sameList<T>(a: readonly T[], b: readonly T[]): boolean {
  return a === b || (a.length === b.length && a.every((item, index) => Object.is(item, b[index])));
}

function sameStrings(a: readonly string[], b: readonly string[]): boolean {
  return a === b || (a.length === b.length && a.every((item, index) => item === b[index]));
}

function sameRecord<A extends object>(a: A, b: A): boolean {
  const keys = Object.keys(b) as (keyof A)[];
  return Object.keys(a).length === keys.length && keys.every((key) => Object.is(a[key], b[key]));
}

function sameComps(a: readonly StudioComp[], b: readonly StudioComp[]): boolean {
  return (
    a === b ||
    (a.length === b.length && a.every((comp, index) => {
      const other = b[index];
      return comp.id === other.id && comp.width === other.width && comp.height === other.height && comp.fps === other.fps && comp.duration === other.duration;
    }))
  );
}

function sameLayers(a: readonly StudioLayer[], b: readonly StudioLayer[]): boolean {
  return a === b || (a.length === b.length && a.every((layer, index) => layerEquals(layer, b[index])));
}

function sameMarkers(a: readonly StudioMarker[], b: readonly StudioMarker[]): boolean {
  return a === b || (a.length === b.length && a.every((marker, index) => marker.frame === b[index].frame && marker.label === b[index].label));
}

function documentsEqual(a: StudioDocuments, b: StudioDocuments): boolean {
  for (const id of new Set([...Object.keys(a), ...Object.keys(b)])) {
    const x = a[id] ?? EMPTY_DOCUMENT;
    const y = b[id] ?? EMPTY_DOCUMENT;
    if (!sameLayers(x.layers, y.layers) || !sameMarkers(x.markers, y.markers)) return false;
  }
  return true;
}

function documentsDirty(state: StudioState): boolean {
  if (state.saved !== null) return !documentsEqual(state.documents, state.saved);
  return Object.values(state.documents).some((doc) => doc.layers.length > 0 || doc.markers.length > 0);
}

function sameKeyframes(a: StudioKeyframes, b: StudioKeyframes): boolean {
  const keys = KEYFRAME_PROPS.filter((prop) => a[prop] !== undefined || b[prop] !== undefined);
  return keys.every((prop) => {
    const x = a[prop] ?? NO_KEYFRAMES;
    const y = b[prop] ?? NO_KEYFRAMES;
    return x.length === y.length && x.every((keyframe, index) => keyframe.frame === y[index].frame && keyframe.value === y[index].value && keyframe.easing === y[index].easing);
  });
}

function sameTransition(a: StudioTransition | null, b: StudioTransition | null): boolean {
  return a === b || (a !== null && b !== null && a.kind === b.kind && a.duration === b.duration && a.easing === b.easing);
}

function sameFill(a: StudioFill, b: StudioFill): boolean {
  if (a === b) return true;
  if (!isGradient(a) || !isGradient(b)) return false;
  return a.angle === b.angle && a.stops.length === b.stops.length && a.stops.every((stop, index) => stop.at === b.stops[index].at && stop.color === b.stops[index].color);
}

function sameBox(a: StudioBoxStyle, b: StudioBoxStyle): boolean {
  return a === b || (sameFill(a.fill, b.fill) && a.stroke === b.stroke && a.strokeWidth === b.strokeWidth && a.radius === b.radius);
}

function layerEquals(a: StudioLayer, b: StudioLayer): boolean {
  return (
    a === b ||
    (a.id === b.id &&
      a.kind === b.kind &&
      a.name === b.name &&
      a.visible === b.visible &&
      a.locked === b.locked &&
      a.from === b.from &&
      a.duration === b.duration &&
      a.x === b.x &&
      a.y === b.y &&
      a.width === b.width &&
      a.height === b.height &&
      a.rotation === b.rotation &&
      a.opacity === b.opacity &&
      a.scale === b.scale &&
      a.blend === b.blend &&
      a.blur === b.blur &&
      a.backdropBlur === b.backdropBlur &&
      a.src === b.src &&
      a.fit === b.fit &&
      a.starPoints === b.starPoints &&
      a.starInner === b.starInner &&
      a.headLength === b.headLength &&
      a.headAngle === b.headAngle &&
      (a.text === b.text || (a.text !== null && b.text !== null && sameRecord(a.text, b.text))) &&
      (a.box === b.box || (a.box !== null && b.box !== null && sameBox(a.box, b.box))) &&
      a.shape === b.shape &&
      a.padding === b.padding &&
      (a.shadow === b.shadow || (a.shadow !== null && b.shadow !== null && sameRecord(a.shadow, b.shadow))) &&
      sameKeyframes(a.keyframes, b.keyframes) &&
      sameTransition(a.transitionIn, b.transitionIn) &&
      sameTransition(a.transitionOut, b.transitionOut))
  );
}

function cloneGradient(gradient: StudioGradient): StudioGradient {
  return { angle: gradient.angle, stops: gradient.stops.map((stop) => ({ at: stop.at, color: stop.color })) };
}

function cloneLayer(layer: StudioLayer): StudioLayer {
  return {
    ...layer,
    text: layer.text === null ? null : { ...layer.text },
    box: layer.box === null ? null : { ...layer.box, fill: isGradient(layer.box.fill) ? cloneGradient(layer.box.fill) : layer.box.fill },
    shadow: layer.shadow === null ? null : { ...layer.shadow },
    keyframes: cloneKeyframes(layer.keyframes),
    transitionIn: layer.transitionIn === null ? null : { ...layer.transitionIn },
    transitionOut: layer.transitionOut === null ? null : { ...layer.transitionOut },
  };
}

function cloneKeyframes(keyframes: StudioKeyframes): StudioKeyframes {
  const out: StudioKeyframes = {};
  for (const prop of KEYFRAME_PROPS) {
    const list = keyframes[prop];
    if (list !== undefined && list.length > 0) out[prop] = list.map((keyframe) => ({ ...keyframe }));
  }
  return out;
}

function upsertKeyframe(list: Keyframe[], frame: number, value: number, easing: StudioEasing): Keyframe[] | null {
  const others = list.filter((keyframe) => keyframe.frame !== frame);
  if (others.length >= MAX_KEYFRAMES) return null;
  const current = list.find((keyframe) => keyframe.frame === frame);
  if (current !== undefined && current.value === value && current.easing === easing) return list;
  const entry: Keyframe = { frame, value, easing };
  const index = others.findIndex((keyframe) => keyframe.frame > frame);
  return index < 0 ? [...others, entry] : [...others.slice(0, index), entry, ...others.slice(index)];
}

function animatedValue(prop: KeyframeProp, value: number): number {
  switch (prop) {
    case "x":
    case "y":
      return clamp(value, -MAX_COORDINATE, MAX_COORDINATE);
    case "rotation":
      return clamp(value, -MAX_ROTATION, MAX_ROTATION);
    case "scale":
      return clamp(value, MIN_SCALE, MAX_SCALE);
    case "opacity":
      return clamp(value, 0, 1);
  }
}

export function setAnimated(layer: StudioLayer, prop: KeyframeProp, value: number, localFrame: number): StudioLayer {
  const bounded = animatedValue(prop, value);
  const list = layer.keyframes[prop];
  if (list === undefined || list.length === 0) return withLayer(layer, { [prop]: bounded } as Partial<StudioLayer>);
  // why: a keyframe on the clip's last frame is the farthest the sidecar accepts, so a playhead past the end lands there.
  const frame = clamp(Math.round(localFrame), 0, layer.duration - 1);
  const merged = upsertKeyframe(list, frame, bounded, list.find((keyframe) => keyframe.frame === frame)?.easing ?? "linear");
  if (merged === null) return layer;
  return withLayer(layer, { [prop]: bounded, keyframes: merged === list ? layer.keyframes : { ...layer.keyframes, [prop]: merged } } as Partial<StudioLayer>);
}

function valueAt(layer: StudioLayer, prop: KeyframeProp, frame: number): number {
  return sample(layer.keyframes[prop], clamp(Math.round(frame) - layer.from, 0, layer.duration - 1), layer[prop]);
}

function withLayer<L extends object>(layer: L, changes: Partial<L>): L {
  const keys = Object.keys(changes) as (keyof L)[];
  return keys.some((key) => changes[key] !== undefined && !Object.is(layer[key], changes[key])) ? { ...layer, ...changes } : layer;
}

function defined(values: object): object {
  return Object.fromEntries(Object.entries(values).filter(([, value]) => value !== undefined));
}

function apply(state: StudioState, changes: Partial<StudioState>): StudioState {
  const next = defined(changes) as Partial<StudioState>;
  const keys = Object.keys(next) as (keyof StudioState)[];
  return keys.some((key) => !Object.is(state[key], next[key])) ? { ...state, ...next } : state;
}

function replaceLayer(layers: StudioLayer[], id: string, make: (layer: StudioLayer) => StudioLayer): StudioLayer[] {
  for (let index = 0; index < layers.length; index++) {
    const layer = layers[index];
    if (layer.id !== id) continue;
    const next = make(layer);
    if (next === layer) return layers;
    const out = layers.slice();
    out[index] = next;
    return out;
  }
  return layers;
}

function mapSelected(layers: StudioLayer[], ids: readonly string[], make: (layer: StudioLayer) => StudioLayer): StudioLayer[] {
  const chosen = new Set(ids);
  let out: StudioLayer[] | null = null;
  for (let index = 0; index < layers.length; index++) {
    const layer = layers[index];
    if (!chosen.has(layer.id) || layer.locked) continue;
    const next = make(layer);
    if (next === layer) continue;
    if (out === null) out = layers.slice();
    out[index] = next;
  }
  return out ?? layers;
}

function selectedUnlocked(layers: readonly StudioLayer[], ids: readonly string[]): StudioLayer[] {
  const chosen = new Set(ids);
  return layers.filter((layer) => chosen.has(layer.id) && !layer.locked);
}

function snapshotOf(state: StudioState, doc: StudioDocument): StudioSnapshot {
  return {
    compId: state.activeCompId ?? "",
    layers: doc.layers.map(cloneLayer),
    selectedIds: [...state.selectedIds],
    markers: doc.markers.map((marker) => ({ ...marker })),
  };
}

function push(stack: StudioSnapshot[], snapshot: StudioSnapshot): StudioSnapshot[] {
  const next = [...stack, snapshot];
  return next.length > MAX_UNDO ? next.slice(next.length - MAX_UNDO) : next;
}

function commit(
  state: StudioState,
  edit: (layers: StudioLayer[]) => StudioLayer[],
  selection?: string[],
  markers?: StudioMarker[],
  extra: Partial<StudioState> = {},
): StudioState {
  if (state.activeCompId === null) return state;
  const doc = documentOf(state);
  const layers = edit(doc.layers);
  const selectedIds = selection === undefined ? state.selectedIds : sameStrings(selection, state.selectedIds) ? state.selectedIds : selection;
  const nextMarkers = markers === undefined ? doc.markers : sameList(markers, doc.markers) ? doc.markers : markers;
  const documentChanged = layers !== doc.layers || selectedIds !== state.selectedIds || nextMarkers !== doc.markers;
  if (!documentChanged) return apply(state, extra);
  const pushSnapshot = state.gesture === null || !state.gesture.pushed;
  return {
    ...state,
    ...defined(extra),
    documents: { ...state.documents, [state.activeCompId]: { layers, markers: nextMarkers } },
    selectedIds,
    undoStack: pushSnapshot ? push(state.undoStack, snapshotOf(state, doc)) : state.undoStack,
    redoStack: pushSnapshot ? [] : state.redoStack,
    gesture: pushSnapshot && state.gesture !== null ? { pushed: true } : state.gesture,
  };
}

function restore(state: StudioState, snapshot: StudioSnapshot, undoStack: StudioSnapshot[], redoStack: StudioSnapshot[]): StudioState {
  return {
    ...state,
    activeCompId: snapshot.compId,
    documents: { ...state.documents, [snapshot.compId]: { layers: snapshot.layers, markers: snapshot.markers } },
    selectedIds: snapshot.selectedIds,
    undoStack,
    redoStack,
    gesture: null,
  };
}

function cap(value: string): string {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

export function defaultLayer(kind: StudioKind, shape: StudioShape, fps: number): StudioLayer {
  const text =
    kind === "text" || kind === "badge"
      ? {
          text: kind === "badge" ? "Badge" : "Text",
          fontFamily: "Inter",
          fontSize: kind === "text" ? 48 : 20,
          fontWeight: kind === "text" ? 700 : 600,
          letterSpacing: 0,
          lineHeight: 1.2,
          align: kind === "text" ? ("left" as const) : ("center" as const),
          color: kind === "text" ? "#ffffff" : "#0b0d11",
          fontStyle: "normal" as const,
          textTransform: "none" as const,
          textDecoration: "none" as const,
          maxWidth: null,
        }
      : null;
  const box = kind === "text" ? null : { fill: (kind === "shape" || kind === "badge" ? (kind === "badge" ? "#ffffff" : "#86aaff") : null) as StudioFill, stroke: null, strokeWidth: 0, radius: kind === "badge" ? 8 : 12 };
  return {
    id: "",
    kind,
    name: cap(kind),
    visible: true,
    locked: false,
    from: 0,
    duration: Math.max(1, Math.round(fps)),
    x: 0,
    y: 0,
    width: kind === "text" ? 320 : kind === "badge" ? 360 : 240,
    height: kind === "text" ? 80 : kind === "badge" ? 56 : 240,
    rotation: 0,
    opacity: 1,
    scale: 1,
    blend: "normal",
    blur: 0,
    backdropBlur: 0,
    src: null,
    fit: "fill",
    starPoints: 5,
    starInner: STAR_INNER,
    headLength: ARROW_HEAD,
    headAngle: 30,
    text,
    box,
    shape: kind === "shape" ? shape : null,
    padding: kind === "badge" ? 16 : null,
    shadow: null,
    keyframes: {},
    transitionIn: null,
    transitionOut: null,
  };
}

function newLayer(state: StudioState, comp: StudioComp, kind: StudioKind, shape: StudioShape, at: { x: number; y: number } | undefined): StudioLayer {
  const n = state.nextId;
  const total = comp.duration;
  const from = clampFrame(state.frame, total);
  const base = defaultLayer(kind, shape, comp.fps);
  const layer: StudioLayer =
    kind === "text"
      ? {
          ...base,
          text: { ...(base.text as StudioTextStyle), text: "Title", fontSize: Math.round(comp.height / 11) },
          x: comp.width * 0.1,
          y: comp.height * 0.44,
          width: comp.width * 0.8,
          height: comp.height * 0.12,
        }
      : kind === "shape"
        ? {
            ...base,
            box: {
              fill: "#86aaff",
              stroke: null,
              strokeWidth: Math.max(2, Math.round(comp.height / 90)),
              radius: shape === "rect" ? Math.round(comp.height * 0.04) : null,
            },
            x: comp.width * 0.36,
            y: comp.height * 0.3,
            width: comp.width * 0.28,
            height: comp.height * 0.4,
          }
        : {
            ...base,
            x: comp.width * 0.4,
            y: comp.height * 0.1,
            width: 180,
            height: 40,
          };
  let placed = layer;
  if (at !== undefined && finite(at.x) && finite(at.y)) {
    const fontSize = Math.round(comp.height / 11);
    const box =
      kind === "text"
        ? { width: Math.min(comp.width * 0.5, 480), height: Math.round(fontSize * 1.3), text: { ...(layer.text as StudioTextStyle), fontSize, align: "center" as const } }
        : kind === "badge"
          ? { width: 180, height: 40 }
          : { width: Math.min(240, comp.width / 2, comp.height / 2), height: Math.min(240, comp.width / 2, comp.height / 2) };
    placed = { ...layer, ...box, x: clamp(at.x - box.width / 2, 0, comp.width - box.width), y: clamp(at.y - box.height / 2, 0, comp.height - box.height) };
  }
  return { ...placed, id: `layer-${n}`, name: `${cap(kind)} ${n}`, from, duration: Math.max(1, Math.min(DEFAULT_LAYER_DURATION, total - from)) };
}

function normalizeKeyframes(input: unknown): StudioKeyframes {
  const out: StudioKeyframes = {};
  if (!isRecord(input)) return out;
  for (const prop of KEYFRAME_PROPS) {
    const raw = input[prop];
    if (!Array.isArray(raw)) continue;
    const list: Keyframe[] = [];
    for (const entry of raw) {
      if (!isRecord(entry) || !Number.isInteger(entry.frame) || (entry.frame as number) < 0 || !finite(entry.value)) continue;
      if (prop === "scale" && (entry.value < MIN_SCALE || entry.value > MAX_SCALE)) continue;
      const value = prop === "opacity" ? clamp(entry.value, 0, 1) : entry.value;
      const easing = isEasing(entry.easing) ? entry.easing : "linear";
      const frame = entry.frame as number;
      const existing = list.findIndex((keyframe) => keyframe.frame === frame);
      if (existing >= 0) list[existing] = { frame, value, easing };
      else list.push({ frame, value, easing });
    }
    list.sort((a, b) => a.frame - b.frame);
    if (list.length > 0) out[prop] = list.slice(0, MAX_KEYFRAMES);
  }
  return out;
}

function normalizeTransition(input: unknown): StudioTransition | null | undefined {
  if (input === null) return null;
  if (!isRecord(input) || !isTransitionKind(input.kind) || (input.duration !== undefined && !finite(input.duration))) return undefined;
  return {
    kind: input.kind,
    duration: clamp(Math.round(input.duration ?? DEFAULT_TRANSITION), 1, MAX_TRANSITION),
    easing: isEasing(input.easing) ? input.easing : "easeOut",
  };
}

function mergeText(base: StudioTextStyle, patch: Partial<StudioTextStyle>): StudioTextStyle {
  const next: StudioTextStyle = { ...base };
  if (typeof patch.text === "string" && patch.text.length > 0) next.text = [...patch.text].slice(0, MAX_TEXT_LENGTH).join("");
  if (typeof patch.fontFamily === "string") {
    const family = [...patch.fontFamily];
    if (family.length >= 1 && family.length <= MAX_FONT_FAMILY_LENGTH && isPrintableText(patch.fontFamily)) next.fontFamily = patch.fontFamily;
  }
  if (finite(patch.fontSize)) next.fontSize = clamp(patch.fontSize, 1, MAX_FONT_SIZE);
  if (finite(patch.fontWeight)) next.fontWeight = clamp(Math.round(patch.fontWeight / 100) * 100, 100, 900);
  if (finite(patch.letterSpacing)) next.letterSpacing = clamp(patch.letterSpacing, -20, MAX_LETTER_SPACING);
  if (finite(patch.lineHeight)) next.lineHeight = clamp(patch.lineHeight, 0.5, 3);
  if (isAlign(patch.align)) next.align = patch.align;
  if (typeof patch.color === "string") {
    const color = normalizeColor(patch.color);
    if (color !== null) next.color = color;
  }
  if (isFontStyle(patch.fontStyle)) next.fontStyle = patch.fontStyle;
  if (isTextTransform(patch.textTransform)) next.textTransform = patch.textTransform;
  if (isDecoration(patch.textDecoration)) next.textDecoration = patch.textDecoration;
  if (patch.maxWidth === null) next.maxWidth = null;
  else if (finite(patch.maxWidth)) next.maxWidth = clamp(patch.maxWidth, 1, MAX_TEXT_WIDTH);
  return sameRecord(base, next) ? base : next;
}

// why: the sidecar reads a fill on a shape or badge only, and a gradient on a rect or badge only, so anything else keeps what it had.
function mergeFill(current: StudioFill, patch: StudioFill | undefined, fills: boolean, rounds: boolean): StudioFill {
  if (patch === undefined || !fills) return current;
  if (patch === null) return null;
  if (typeof patch === "string") return normalizeColor(patch) ?? current;
  if (!rounds) return current;
  const gradient = gradientFrom(patch);
  return gradient === null || sameFill(current, gradient) ? current : gradient;
}

function mergeBox(base: StudioBoxStyle, patch: Partial<StudioBoxStyle>, fills: boolean, rounds: boolean): StudioBoxStyle {
  const next: StudioBoxStyle = { ...base, fill: mergeFill(base.fill, patch.fill, fills, rounds) };
  if (patch.stroke === null) next.stroke = null;
  else if (typeof patch.stroke === "string") {
    const color = normalizeColor(patch.stroke);
    if (color !== null) next.stroke = color;
  }
  if (finite(patch.strokeWidth)) next.strokeWidth = clamp(patch.strokeWidth, 0, MAX_STROKE_WIDTH);
  if (finite(patch.radius)) next.radius = clamp(patch.radius, 0, MAX_RADIUS);
  if (!rounds && next.radius !== null) next.radius = null;
  return sameRecord(base, next) ? base : next;
}

function applyPatch(layer: StudioLayer, patch: StudioLayerPatch, total: number, frame: number, comp: StudioComp | null): StudioLayer {
  if (layer.locked) return layer;
  const changes: Record<string, unknown> = {};
  if (typeof patch.name === "string" && patch.name.length > 0) changes.name = [...patch.name].slice(0, 80).join("");
  if (typeof patch.visible === "boolean") changes.visible = patch.visible;
  let duration = layer.duration;
  let base = layer;
  if ((patch.from !== undefined || patch.duration !== undefined) && total >= 1) {
    const from = finite(patch.from) ? clamp(Math.round(patch.from), 0, total - 1) : layer.from;
    duration = Math.min(finite(patch.duration) ? Math.max(1, Math.round(patch.duration)) : layer.duration, total - from);
    if (duration !== layer.duration && comp !== null) {
      const inWindow = layer.transitionIn === null ? 0 : transitionWindow(layer.transitionIn, layer.duration);
      base = pieceOf(layer, 0, duration, { from, duration, transitionIn: inWindow > duration ? null : layer.transitionIn, transitionOut: duration < layer.duration ? null : layer.transitionOut }, comp, { in: "keep", out: "keep" });
    }
    changes.from = from;
    changes.duration = duration;
  }
  const local = frame - (base.from as number);
  let edited: StudioLayer = isRecord(patch.keyframes) ? { ...base, keyframes: normalizeKeyframes(patch.keyframes) } : base;
  for (const key of ["x", "y", "rotation"] as const) if (finite(patch[key])) edited = setAnimated(edited, key, patch[key], local);
  if (finite(patch.opacity)) edited = setAnimated(edited, "opacity", patch.opacity, local);
  if (finite(patch.scale) && patch.scale >= MIN_SCALE) edited = setAnimated(edited, "scale", patch.scale, local);
  for (const key of KEYFRAME_PROPS) if (edited[key] !== base[key]) changes[key] = edited[key];
  for (const key of ["width", "height"] as const) if (finite(patch[key])) changes[key] = Math.max(1, patch[key]);
  if (isRecord(patch.text) && layer.text !== null) {
    const text = mergeText(layer.text, patch.text as Partial<StudioTextStyle>);
    if (text !== layer.text) changes.text = text;
  }
  const shape = layer.kind === "shape" ? (isShape(patch.shape) ? patch.shape : (layer.shape ?? "rect")) : null;
  if (shape !== null && shape !== layer.shape) changes.shape = shape;
  if (isBlend(patch.blend)) changes.blend = patch.blend;
  if (finite(patch.blur)) changes.blur = clamp(patch.blur, 0, MAX_BLUR);
  if (finite(patch.backdropBlur)) changes.backdropBlur = clamp(patch.backdropBlur, 0, MAX_BLUR);
  if (layer.kind !== "badge" && shape !== "rect" && (changes.backdropBlur !== undefined || layer.backdropBlur !== 0)) changes.backdropBlur = 0;
  if (layer.kind === "image") {
    if (typeof patch.src === "string" && [...patch.src].length <= MAX_IMAGE_SRC && isPrintableText(patch.src) && isProjectImagePath(patch.src)) changes.src = patch.src;
    if (isFit(patch.fit)) changes.fit = patch.fit;
  }
  if (layer.kind === "shape") {
    if (finite(patch.starPoints)) changes.starPoints = clamp(Math.round(patch.starPoints), MIN_STAR_POINTS, MAX_STAR_POINTS);
    if (finite(patch.starInner)) changes.starInner = clamp(patch.starInner, MIN_STAR_INNER, MAX_STAR_INNER);
    if (finite(patch.headLength)) changes.headLength = clamp(patch.headLength, MIN_HEAD_LENGTH, MAX_HEAD_LENGTH);
    if (finite(patch.headAngle)) changes.headAngle = clamp(patch.headAngle, MIN_HEAD_ANGLE, MAX_HEAD_ANGLE);
  }
  let box = layer.box;
  if (isRecord(patch.box) && box !== null) box = mergeBox(box, patch.box as Partial<StudioBoxStyle>, layer.kind === "shape" || layer.kind === "badge", layer.kind === "badge" || layer.kind === "image" || shape === "rect");
  if (box !== null && layer.kind !== "badge" && layer.kind !== "image" && shape !== "rect" && box.radius !== null) box = { ...box, radius: null };
  if (box !== null && shape !== "rect" && layer.kind === "shape" && isGradient(box.fill)) box = { ...box, fill: null };
  if (box !== layer.box) changes.box = box;
  if (finite(patch.padding) && layer.padding !== null) changes.padding = clamp(patch.padding, 0, MAX_PADDING);
  if (patch.shadow === null) changes.shadow = null;
  else if (isRecord(patch.shadow) && typeof patch.shadow.color === "string") {
    const color = normalizeColor(patch.shadow.color);
    if (color !== null) {
      changes.shadow = { color, x: finite(patch.shadow.x) ? clamp(patch.shadow.x, -MAX_COORDINATE, MAX_COORDINATE) : 0, y: finite(patch.shadow.y) ? clamp(patch.shadow.y, -MAX_COORDINATE, MAX_COORDINATE) : 0, blur: clamp(finite(patch.shadow.blur) ? patch.shadow.blur : 0, 0, MAX_SHADOW_BLUR) };
    }
  }
  if (base !== layer) {
    if (!sameKeyframes(layer.keyframes, base.keyframes)) changes.keyframes = base.keyframes;
    if (base.transitionIn !== layer.transitionIn) changes.transitionIn = base.transitionIn;
    if (base.transitionOut !== layer.transitionOut) changes.transitionOut = base.transitionOut;
  }
  if (edited !== base) {
    const clipped = clipAllKeyframes(edited.keyframes, 0, duration, 0);
    if (!sameKeyframes(base.keyframes, clipped)) changes.keyframes = clipped;
  }
  for (const edge of ["transitionIn", "transitionOut"] as const) {
    const transition = normalizeTransition(patch[edge]);
    if (transition === undefined) continue;
    if (!sameTransition(layer[edge], transition)) changes[edge] = transition;
  }
  return withLayer(layer, changes as Partial<StudioLayer>);
}

function bakeKeyframes(list: readonly Keyframe[], lo: number, hi: number): Keyframe[] {
  const kept = list.filter((keyframe) => keyframe.frame >= lo && keyframe.frame <= hi);
  const first = kept[0];
  const last = kept[kept.length - 1];
  const atLo = sample(list, lo, 0);
  const atHi = sample(list, hi, 0);
  const out: Keyframe[] = [];
  if (list.some((keyframe) => keyframe.frame < lo) && first?.frame !== lo && (first === undefined || atLo !== first.value)) {
    out.push({ frame: lo, value: atLo, easing: segmentEasing(list, lo) });
  }
  out.push(...kept);
  if (list.some((keyframe) => keyframe.frame > hi) && last?.frame !== hi && (last === undefined || atHi !== last.value)) {
    out.push({ frame: hi, value: atHi, easing: "linear" });
  }
  return out;
}

// why: hi is the piece's end, so no keyframe lands on it: the sidecar refuses a keyframe on or past a clip's duration.
function clipKeyframes(list: readonly Keyframe[], lo: number, hi: number, shift: number): Keyframe[] {
  if (list.length === 0) return [];
  const kept = list.filter((keyframe) => keyframe.frame >= lo && keyframe.frame < hi);
  const first = kept[0];
  const last = kept[kept.length - 1];
  const before = list.some((keyframe) => keyframe.frame < lo);
  const after = list.some((keyframe) => keyframe.frame >= hi);
  const resampled: Keyframe[] = [];
  const resample = (from: number, to: number): void => {
    for (let frame = from; frame <= to; frame++) resampled.push({ frame, value: sample(list, frame, 0), easing: "linear" });
  };
  if (kept.length === 0) {
    if (before && after) resample(lo, hi - 1);
    else resampled.push({ frame: lo, value: sample(list, lo, 0), easing: "linear" });
  } else {
    if (before) resample(lo, first.frame - 1);
    resampled.push(...kept);
    if (after) resample(last.frame + 1, hi - 1);
  }
  const out = resampled.length <= MAX_KEYFRAMES ? resampled : bakeKeyframes(list, lo, hi - 1);
  return shift === 0 ? out : out.map((keyframe) => ({ ...keyframe, frame: keyframe.frame - shift }));
}

function segmentEasing(list: readonly Keyframe[], frame: number): StudioEasing {
  let easing = list[0].easing;
  for (const keyframe of list) {
    if (keyframe.frame > frame) break;
    easing = keyframe.easing;
  }
  return easing;
}

function clipAllKeyframes(keyframes: StudioKeyframes, lo: number, hi: number, shift: number): StudioKeyframes {
  const out: StudioKeyframes = {};
  for (const prop of KEYFRAME_PROPS) {
    const list = keyframes[prop];
    if (list === undefined) continue;
    const clipped = clipKeyframes(list, lo, hi, shift);
    if (clipped.length > 0) out[prop] = clipped;
  }
  return out;
}

function cutTo(layer: StudioLayer, duration: number, comp: StudioComp | null): Partial<StudioLayer> {
  if (duration >= layer.duration) return {};
  if (comp === null) {
    const fits = (transition: StudioTransition | null): StudioTransition | null => (transition === null || transitionWindow(transition, layer.duration) <= duration ? transition : null);
    return { keyframes: clipAllKeyframes(layer.keyframes, 0, duration, 0), transitionIn: fits(layer.transitionIn), transitionOut: fits(layer.transitionOut) };
  }
  const inWindow = layer.transitionIn === null ? 0 : transitionWindow(layer.transitionIn, layer.duration);
  return pieceOf(layer, 0, duration, { duration, transitionIn: inWindow > duration ? null : layer.transitionIn, transitionOut: null }, comp, { in: "keep", out: "keep" });
}

function splitLayer(layers: StudioLayer[], layer: StudioLayer, frame: number, nextId: number, comp: { width: number; height: number }): StudioLayer[] | null {
  const from = layer.from;
  const end = from + layer.duration;
  if (layers.length >= MAX_LAYERS || layer.locked || !Number.isInteger(frame) || !(from < frame && frame < end)) return null;
  const cut = frame - from;
  const index = layers.indexOf(layer);
  const inWindow = layer.transitionIn === null ? 0 : transitionWindow(layer.transitionIn, layer.duration);
  const outWindow = layer.transitionOut === null ? 0 : transitionWindow(layer.transitionOut, layer.duration);
  const left = pieceOf(layer, 0, cut, { duration: cut, transitionIn: inWindow > cut ? null : layer.transitionIn, transitionOut: null }, comp, { in: "keep", out: "drop" });
  const right = pieceOf(
    layer,
    cut,
    layer.duration,
    { id: `layer-${nextId}`, name: uniquePieceName(layers, layer.name), from: frame, duration: end - frame, transitionIn: null, transitionOut: outWindow > layer.duration - cut ? null : layer.transitionOut },
    comp,
    { in: "drop", out: "keep" },
  );
  return [...layers.slice(0, index + 1), right, ...layers.slice(index + 1)].map((item) => (item === layer ? left : item));
}

function withSelection(state: StudioState, selected: string[]): StudioState {
  return sameStrings(selected, state.selectedIds) ? state : { ...state, selectedIds: selected };
}

function toggleMembership(selected: readonly string[], id: string): string[] {
  return selected.includes(id) ? selected.filter((item) => item !== id) : [...selected, id];
}

export function rotatedBounds(placed: PlacedLayer): { left: number; top: number; right: number; bottom: number } {
  const radians = (placed.rotation * Math.PI) / 180;
  const cos = Math.cos(radians);
  const sin = Math.sin(radians);
  const halfWidth = (placed.width * placed.scale) / 2;
  const halfHeight = (placed.height * placed.scale) / 2;
  const reachX = Math.abs(halfWidth * cos) + Math.abs(halfHeight * sin);
  const reachY = Math.abs(halfWidth * sin) + Math.abs(halfHeight * cos);
  const centreX = placed.left + placed.width / 2;
  const centreY = placed.top + placed.height / 2;
  return { left: centreX - reachX, top: centreY - reachY, right: centreX + reachX, bottom: centreY + reachY };
}

function drawnBoxOf(layer: StudioLayer, frame: number): { left: number; top: number; right: number; bottom: number; width: number; height: number } {
  const box = rotatedBounds(samplePlaced(layer, frame));
  return { ...box, width: box.right - box.left, height: box.bottom - box.top };
}

function samplePlaced(layer: StudioLayer, frame: number): PlacedLayer {
  const local = clamp(Math.round(frame - layer.from), 0, layer.duration);
  return {
    local,
    left: sample(layer.keyframes.x, local, layer.x),
    top: sample(layer.keyframes.y, local, layer.y),
    width: layer.width,
    height: layer.height,
    rotation: sample(layer.keyframes.rotation, local, layer.rotation),
    scale: sample(layer.keyframes.scale, local, layer.scale),
    opacity: 1,
    blur: 0,
    wipe: null,
    iris: null,
  };
}

function alignLayers(layers: StudioLayer[], targets: StudioLayer[], edge: StudioAlignEdge, width: number, height: number, frame: number): StudioLayer[] {
  const drawn = new Map(targets.map((layer) => [layer.id, drawnBoxOf(layer, frame)]));
  const boxes = [...drawn.values()];
  const box =
    targets.length === 1
      ? { left: 0, top: 0, right: width, bottom: height }
      : {
          left: Math.min(...boxes.map((item) => item.left)),
          top: Math.min(...boxes.map((item) => item.top)),
          right: Math.max(...boxes.map((item) => item.right)),
          bottom: Math.max(...boxes.map((item) => item.bottom)),
        };
  const size = (layer: StudioLayer): { width: number; height: number } => drawn.get(layer.id) ?? { width: layer.width, height: layer.height };
  const xFor = (layer: StudioLayer, drawnLeft: number): number => {
    const box = drawn.get(layer.id);
    return (box === undefined ? layer.x : sample(layer.keyframes.x, frame - layer.from, layer.x) + (drawnLeft - box.left));
  };
  const yFor = (layer: StudioLayer, drawnTop: number): number => {
    const box = drawn.get(layer.id);
    return box === undefined ? layer.y : sample(layer.keyframes.y, frame - layer.from, layer.y) + (drawnTop - box.top);
  };
  return layers.map((layer) => {
    if (!drawn.has(layer.id) || layer.locked) return layer;
    const local = frame - layer.from;
    switch (edge) {
      case "left":
        return setAnimated(layer, "x", xFor(layer, box.left), local);
      case "centerH":
        return setAnimated(layer, "x", xFor(layer, box.left + (box.right - box.left) / 2 - size(layer).width / 2), local);
      case "right":
        return setAnimated(layer, "x", xFor(layer, box.right - size(layer).width), local);
      case "top":
        return setAnimated(layer, "y", yFor(layer, box.top), local);
      case "centerV":
        return setAnimated(layer, "y", yFor(layer, box.top + (box.bottom - box.top) / 2 - size(layer).height / 2), local);
      case "bottom":
        return setAnimated(layer, "y", yFor(layer, box.bottom - size(layer).height), local);
    }
  });
}

function normalizeRotation(rotation: number): number {
  const turn = 360;
  const wrapped = rotation - turn * Math.floor(rotation / turn);
  return wrapped === 0 && rotation !== 0 ? turn : wrapped;
}

export function reduceStudio(state: StudioState, action: StudioAction): StudioState {
  if (!isStudioAction(action)) {
    const raw: unknown = action;
    const record = isRecord(raw) ? raw : null;
    const type = record !== null && typeof record.type === "string" ? record.type : String(raw);
    const spec = record !== null && Object.hasOwn(ACTION_FIELDS, type) ? ACTION_FIELDS[type as StudioAction["type"]] : null;
    const problem = record !== null && spec !== null ? payloadProblem(record, spec) : null;
    throw new Error(problem === null ? `unknown studio action "${type}"` : `invalid studio action "${type}": ${problem}`);
  }
  const next = step(state, action);
  const dirty = documentsDirty(next);
  return dirty === next.dirty ? next : { ...next, dirty };
}

function step(state: StudioState, action: StudioAction): StudioState {
  const comp = activeComp(state);
  const doc = documentOf(state);
  const total = comp?.duration ?? 0;
  const ids = state.selectedIds;
  switch (action.type) {
    case "SELECT_TOOL":
      return TOOLS.includes(action.tool) ? apply(state, { tool: action.tool }) : state;
    case "ADD_LAYER": {
      // why: an image layer needs a project image for its source, which no tool in this window picks yet.
      if (comp === null || doc.layers.length >= MAX_LAYERS || !isKind(action.kind) || action.kind === "image") return state;
      const layer = newLayer(state, comp, action.kind, isShape(action.shape) ? action.shape : "rect", action.at);
      return commit(state, (layers) => [...layers, layer], [layer.id], undefined, { nextId: state.nextId + 1, activeTab: "inspector" });
    }
    case "UPDATE_LAYER":
      return commit(state, (layers) => replaceLayer(layers, action.id, (layer) => applyPatch(layer, action.patch, total, state.frame, comp)));
    case "DELETE_SELECTED": {
      const doomed = new Set(selectedUnlocked(doc.layers, ids).map((layer) => layer.id));
      if (doomed.size === 0) return state;
      return commit(state, (layers) => layers.filter((layer) => !doomed.has(layer.id)), []);
    }
    case "DUPLICATE_SELECTED":
    case "PASTE_CLIPBOARD": {
      const sources = action.type === "DUPLICATE_SELECTED" ? selectedUnlocked(doc.layers, ids) : state.clipboard;
      const room = MAX_LAYERS - doc.layers.length;
      if (sources.length === 0 || room <= 0) return state;
      let n = state.nextId;
      const offset = COPY_OFFSET * (state.copies + 1);
      const used = new Set(doc.layers.map((layer) => layer.name));
      const copies = sources.slice(0, room).map((source) => {
        let name = `${cap(source.kind)} ${n}`;
        while (used.has(name)) name = `${cap(source.kind)} ${Number(name.slice(name.lastIndexOf(" ") + 1)) + 1}`;
        used.add(name);
        const from = clamp(source.from, 0, Math.max(0, total - 1));
        const duration = Math.min(source.duration, Math.max(1, total - from));
        const copy: StudioLayer = { ...cloneLayer(source), ...cutTo(source, duration, comp), id: `layer-${n}`, name, from, duration, x: source.x + offset, y: source.y + offset, locked: false };
        const shifted = (prop: "x" | "y"): StudioKeyframes => {
          const list = copy.keyframes[prop];
          return list === undefined ? {} : { [prop]: list.map((keyframe) => ({ ...keyframe, value: keyframe.value + offset })) };
        };
        copy.keyframes = { ...copy.keyframes, ...shifted("x"), ...shifted("y") };
        n += 1;
        return copy;
      });
      return commit(state, (layers) => [...layers, ...copies], copies.map((copy) => copy.id), undefined, { nextId: n, copies: state.copies + 1 });
    }
    case "COPY_SELECTED": {
      const sources = selectedUnlocked(doc.layers, ids).map(cloneLayer);
      return apply(state, { clipboard: sameLayers(state.clipboard, sources) ? state.clipboard : sources, copies: 0 });
    }
    case "SELECT_LAYER":
      if (!doc.layers.some((layer) => layer.id === action.id)) return state;
      return withSelection(state, action.extend === true ? toggleMembership(ids, action.id) : [action.id]);
    case "TOGGLE_SELECT_LAYER":
      if (!doc.layers.some((layer) => layer.id === action.id)) return state;
      return withSelection(state, toggleMembership(ids, action.id));
    case "CLEAR_SELECTION":
      return withSelection(state, []);
    case "MOVE_SELECTED":
    case "NUDGE_SELECTED": {
      if (!finite(action.dx) || !finite(action.dy)) return state;
      return commit(state, (layers) =>
        mapSelected(layers, ids, (layer) => {
          const moved = action.dx === 0 ? layer : setAnimated(layer, "x", valueAt(layer, "x", state.frame) + action.dx, state.frame - layer.from);
          return action.dy === 0 ? moved : setAnimated(moved, "y", valueAt(layer, "y", state.frame) + action.dy, state.frame - layer.from);
        }),
      );
    }
    case "RESIZE_LAYER": {
      const { x, y, width, height } = action;
      if (![x, y, width, height].every(finite)) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const local = state.frame - layer.from;
          const scale = sample(layer.keyframes.scale, local, layer.scale);
          const drawnWidth = Math.max(1, width);
          const drawnHeight = Math.max(1, height);
          const baseWidth = Math.max(1, drawnWidth / scale);
          const baseHeight = Math.max(1, drawnHeight / scale);
          const baseX = x - (baseWidth - drawnWidth) / 2;
          const baseY = y - (baseHeight - drawnHeight) / 2;
          const moved = (layer.keyframes.x?.length ?? 0) === 0 && baseX === layer.x ? layer : setAnimated(layer, "x", baseX, local);
          const placed = (layer.keyframes.y?.length ?? 0) === 0 && baseY === layer.y ? moved : setAnimated(moved, "y", baseY, local);
          return withLayer(placed, { width: baseWidth, height: baseHeight });
        }),
      );
    }
    case "ROTATE_LAYER": {
      if (!finite(action.rotation)) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const local = state.frame - layer.from;
          const current = sample(layer.keyframes.rotation, local, layer.rotation);
          const target = normalizeRotation(action.rotation);
          const delta = ((((target - current + 540) % 360) + 360) % 360) - 180;
          return setAnimated(layer, "rotation", current + delta, local);
        }),
      );
    }
    case "ALIGN_SELECTED": {
      if (comp === null || !EDGES.includes(action.edge)) return state;
      const targets = selectedUnlocked(doc.layers, ids);
      if (targets.length === 0) return state;
      return commit(state, (layers) => alignLayers(layers, targets, action.edge, comp.width, comp.height, state.frame));
    }
    case "REORDER_LAYER": {
      const index = doc.layers.findIndex((layer) => layer.id === action.id);
      if (index < 0 || doc.layers[index].locked || !DIRECTIONS.includes(action.dir)) return state;
      const last = doc.layers.length - 1;
      const target = action.dir === "up" ? Math.min(index + 1, last) : action.dir === "down" ? Math.max(index - 1, 0) : action.dir === "front" ? last : 0;
      if (target === index) return state;
      const next = doc.layers.slice();
      next.splice(index, 1);
      next.splice(target, 0, doc.layers[index]);
      return commit(state, () => next);
    }
    case "TOGGLE_VISIBLE":
      return commit(state, (layers) => replaceLayer(layers, action.id, (layer) => withLayer(layer, { visible: !layer.visible })));
    case "TOGGLE_LOCK":
      return commit(state, (layers) => replaceLayer(layers, action.id, (layer) => withLayer(layer, { locked: !layer.locked })));
    case "SPLIT_CLIP_AT": {
      const layer = doc.layers.find((item) => item.id === action.id);
      if (layer === undefined || comp === null) return state;
      const next = splitLayer(doc.layers, layer, action.frame, state.nextId, comp);
      if (next === null) return state;
      return commit(state, () => next, [`layer-${state.nextId}`], undefined, { nextId: state.nextId + 1 });
    }
    case "TRIM_CLIP_START": {
      if (!finite(action.from) || comp === null) return state;
      const end = (layer: StudioLayer) => layer.from + layer.duration;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const from = clamp(Math.round(action.from), 0, end(layer) - 1);
          if (from === layer.from) return layer;
          const duration = end(layer) - from;
          const outWindow = layer.transitionOut === null ? 0 : transitionWindow(layer.transitionOut, layer.duration);
          return pieceOf(layer, from - layer.from, layer.duration, { from, duration, transitionIn: null, transitionOut: outWindow > duration ? null : layer.transitionOut }, comp, { in: "keep", out: "keep" });
        }),
      );
    }
    case "TRIM_CLIP_END": {
      if (!finite(action.end) || comp === null) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const until = clamp(Math.round(action.end), layer.from + 1, Math.max(layer.from + 1, total));
          if (until === layer.from + layer.duration) return layer;
          const kept = until - layer.from;
          const inWindow = layer.transitionIn === null ? 0 : transitionWindow(layer.transitionIn, layer.duration);
          return pieceOf(layer, 0, kept, { duration: kept, transitionIn: inWindow > kept ? null : layer.transitionIn, transitionOut: kept < layer.duration ? null : layer.transitionOut }, comp, { in: "keep", out: "keep" });
        }),
      );
    }
    case "MOVE_CLIP": {
      if (!finite(action.from) || comp === null) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const from = clamp(Math.round(action.from), 0, Math.max(0, total - layer.duration));
          return withLayer(layer, { from });
        }),
      );
    }
    case "SET_KEYFRAME": {
      const { prop, value, easing } = action;
      if (!isKeyframeProp(prop) || !finite(value) || !finite(action.frame) || (easing !== undefined && !isEasing(easing)) || (prop === "scale" && (value < MIN_SCALE || value > MAX_SCALE))) return state;
      const nextEasing = easing ?? "linear";
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const frame = clamp(Math.round(action.frame), 0, layer.duration - 1);
          const merged = upsertKeyframe(layer.keyframes[prop] ?? [], frame, prop === "opacity" ? clamp(value, 0, 1) : value, nextEasing);
          if (merged === null || merged === (layer.keyframes[prop] ?? [])) return layer;
          return withLayer(layer, { keyframes: { ...layer.keyframes, [prop]: merged } });
        }),
      );
    }
    case "DELETE_KEYFRAME": {
      if (!isKeyframeProp(action.prop)) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const list = layer.keyframes[action.prop];
          if (list === undefined) return layer;
          const kept = list.filter((keyframe) => keyframe.frame !== action.frame);
          if (kept.length === list.length) return layer;
          const { [action.prop]: _dropped, ...rest } = layer.keyframes;
          return withLayer(layer, { keyframes: kept.length === 0 ? rest : { ...rest, [action.prop]: kept } });
        }),
      );
    }
    case "SET_KEYFRAME_EASING": {
      if (!isKeyframeProp(action.prop) || !isEasing(action.easing)) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked) return layer;
          const list = layer.keyframes[action.prop];
          if (list === undefined) return layer;
          const index = list.findIndex((keyframe) => keyframe.frame === action.frame);
          if (index < 0 || list[index].easing === action.easing) return layer;
          const merged = list.slice();
          merged[index] = { ...list[index], easing: action.easing };
          return withLayer(layer, { keyframes: { ...layer.keyframes, [action.prop]: merged } });
        }),
      );
    }
    case "SET_TRANSITION": {
      const transition = action.transition === null ? null : normalizeTransition(action.transition);
      if (transition === undefined) return state;
      return commit(state, (layers) =>
        replaceLayer(layers, action.id, (layer) => {
          if (layer.locked || sameTransition(layer[action.edge === "in" ? "transitionIn" : "transitionOut"], transition)) return layer;
          return withLayer(layer, action.edge === "in" ? { transitionIn: transition } : { transitionOut: transition });
        }),
      );
    }
    case "ADD_MARKER": {
      if (comp === null) return state;
      const frame = clampFrame(action.frame, total);
      const existing = doc.markers.findIndex((marker) => marker.frame === frame);
      if (existing >= 0) return commit(state, (layers) => layers, undefined, doc.markers.filter((_, index) => index !== existing));
      const given = typeof action.label === "string" ? [...action.label].slice(0, MAX_MARKER_LABEL).join("") : "";
      const label = given.trim().length > 0 && isPrintableText(given) ? given : `Marker ${nextMarkerNumber(doc.markers)}`;
      const markers = [...doc.markers, { frame, label }].sort((a, b) => a.frame - b.frame);
      return commit(state, (layers) => layers, undefined, markers);
    }
    case "DELETE_MARKER": {
      const markers = doc.markers.filter((marker) => marker.frame !== action.frame);
      return markers.length === doc.markers.length ? state : commit(state, (layers) => layers, undefined, markers);
    }
    case "SEEK":
      return apply(state, { frame: clampFrame(action.frame, total) });
    case "SET_IN": {
      const at = clampFrame(state.frame, total);
      return apply(state, { inFrame: at, outFrame: state.outFrame !== null && state.outFrame < at ? at : state.outFrame });
    }
    case "SET_OUT": {
      const at = clampFrame(state.frame, total);
      return apply(state, { outFrame: at, inFrame: state.inFrame !== null && state.inFrame > at ? at : state.inFrame });
    }
    case "CLEAR_MARKS":
      return apply(state, { inFrame: null, outFrame: null });
    case "TOGGLE_PLAY": {
      const playing = !state.playing;
      if (!playing) return apply(state, { playing: false });
      return startPlaying(state, total);
    }
    case "PLAY":
      return startPlaying(state, total);
    case "PAUSE":
      return apply(state, { playing: false });
    case "TOGGLE_LOOP":
      return apply(state, { loop: !state.loop });
    case "SET_RATE":
      return PLAYBACK_RATES.includes(action.rate) ? apply(state, { rate: action.rate }) : state;
    case "SET_ZOOM": {
      const zoom = action.zoom;
      if (zoom === "fit") return apply(state, { zoom: "fit" });
      return finite(zoom) && zoom >= 0.05 && zoom <= 8 ? apply(state, { zoom }) : state;
    }
    case "SET_PAN": {
      const { x, y } = action;
      if (!finite(x) || !finite(y)) return state;
      return apply(state, { pan: state.pan.x === x && state.pan.y === y ? state.pan : { x, y } });
    }
    case "SET_TAB":
      return TABS.includes(action.tab) ? apply(state, { activeTab: action.tab }) : state;
    case "TOGGLE_SAFE":
      return apply(state, { safeAreas: !state.safeAreas });
    case "TOGGLE_GRID":
      return apply(state, { grid: !state.grid });
    case "UNDO": {
      const snapshot = state.undoStack[state.undoStack.length - 1];
      if (snapshot === undefined) return state;
      return restore(state, snapshot, state.undoStack.slice(0, -1), push(state.redoStack, snapshotOf(state, doc)));
    }
    case "REDO": {
      const snapshot = state.redoStack[state.redoStack.length - 1];
      if (snapshot === undefined) return state;
      return restore(state, snapshot, push(state.undoStack, snapshotOf(state, doc)), state.redoStack.slice(0, -1));
    }
    case "SWITCH_COMP": {
      if (state.activeCompId === action.id || !state.comps.some((item) => item.id === action.id)) return state;
      return withActiveComp(state, action.id, state.comps.find((item) => item.id === action.id) ?? null, true);
    }
    case "LOAD_SIDECAR":
      if (action.documents !== undefined) {
        if (action.format !== SIDECAR_FORMAT) fail(`the sidecar's format must be ${SIDECAR_FORMAT}`);
        return loadSidecar(state, action.documents);
      }
      return loadSidecar(state, parseStudioSidecar(action.json, (id) => state.comps.find((item) => item.id === id)?.fps ?? 30));
    case "MARK_SAVED":
      return state.saved !== null && documentsEqual(state.documents, state.saved) ? state : apply(state, { saved: state.documents });
    case "SYNC_PLAYBACK": {
      const compId = action.compId === undefined ? state.activeCompId : state.comps.some((item) => item.id === action.compId) ? action.compId : state.activeCompId;
      const target = state.comps.find((item) => item.id === compId) ?? null;
      const switched = compId !== state.activeCompId;
      const length = target?.duration ?? 0;
      const frame = action.frame !== undefined ? clampFrame(action.frame, length) : switched ? clampFrame(state.frame, length) : state.frame;
      const remembered = switched && compId !== null ? switchMarks(state, compId, length) : null;
      const marks = clampMarks(
        action.inFrame !== undefined ? action.inFrame : remembered === null ? state.inFrame : remembered.inFrame,
        action.outFrame !== undefined ? action.outFrame : remembered === null ? state.outFrame : remembered.outFrame,
        length,
      );
      const marksChanged = switched || action.inFrame !== undefined || action.outFrame !== undefined;
      const rate = action.rate !== undefined && PLAYBACK_RATES.includes(action.rate) ? action.rate : state.rate;
      return apply(state, {
        activeCompId: compId,
        frame,
        playing: action.playing !== undefined ? action.playing && length >= 1 : state.playing,
        loop: action.loop ?? state.loop,
        rate,
        inFrame: marksChanged ? marks.inPoint : state.inFrame,
        outFrame: marksChanged ? marks.outPoint : state.outFrame,
        selectedIds: switched ? [] : state.selectedIds,
        undoStack: switched ? [] : state.undoStack,
        redoStack: switched ? [] : state.redoStack,
        gesture: switched ? null : state.gesture,
        marksByComp: remembered === null ? state.marksByComp : remembered.marksByComp,
      });
    }
    case "LOAD_COMPS": {
      const comps = action.comps.filter((item) => isRecord(item) && typeof item.id === "string").map((item) => ({ id: item.id, width: item.width, height: item.height, fps: item.fps, duration: item.duration }));
      if (sameComps(comps, state.comps)) return state;
      const documents: Record<string, StudioDocument> = {};
      for (const item of comps) documents[item.id] = state.documents[item.id] ?? { layers: [], markers: [] };
      const active = state.activeCompId !== null && comps.some((item) => item.id === state.activeCompId) ? state.activeCompId : (comps[0]?.id ?? null);
      const known = new Set(comps.map((item) => item.id));
      const next = withActiveComp({ ...state, comps, documents }, active, comps.find((item) => item.id === active) ?? null, active !== state.activeCompId);
      return { ...next, undoStack: next.undoStack.filter((snapshot) => known.has(snapshot.compId)), redoStack: next.redoStack.filter((snapshot) => known.has(snapshot.compId)) };
    }
    case "BEGIN_GESTURE":
      return state.gesture !== null && !state.gesture.pushed ? state : apply(state, { gesture: { pushed: false } });
    case "END_GESTURE":
      return apply(state, { gesture: null });
  }
}

// why: both LOAD_SIDECAR payloads share this tail, so LoadSidecar in docs/specs/native_studio.tla stays one step.
function loadSidecar(state: StudioState, parsed: StudioDocuments): StudioState {
  const documents: StudioDocuments = {};
  let highest = 0;
  for (const item of state.comps) {
    const parsedDocument = parsed[item.id];
    documents[item.id] = { layers: parsedDocument?.layers ?? [], markers: parsedDocument?.markers ?? [] };
    for (const layer of documents[item.id].layers) {
      const match = /^layer-(\d+)$/.exec(layer.id);
      if (match !== null) highest = Math.max(highest, Number(match[1]));
    }
  }
  return { ...state, documents, saved: documents, undoStack: [], redoStack: [], selectedIds: [], gesture: null, copies: 0, nextId: Math.max(1, highest + 1) };
}

function nextMarkerNumber(markers: readonly StudioMarker[]): number {
  let highest = 0;
  for (const marker of markers) {
    const match = /^Marker (\d+)$/.exec(marker.label);
    if (match !== null) highest = Math.max(highest, Number(match[1]));
  }
  return highest + 1;
}

function switchMarks(state: StudioState, compId: string, duration: number): { inFrame: number | null; outFrame: number | null; marksByComp: Record<string, { in: number | null; out: number | null }> } {
  const marksByComp = state.activeCompId === null ? state.marksByComp : { ...state.marksByComp, [state.activeCompId]: { in: state.inFrame, out: state.outFrame } };
  const remembered = marksByComp[compId] ?? { in: state.inFrame, out: state.outFrame };
  const marks = clampMarks(remembered.in, remembered.out, duration);
  return { inFrame: marks.inPoint, outFrame: marks.outPoint, marksByComp };
}

function withActiveComp(state: StudioState, compId: string | null, comp: StudioComp | null, switched: boolean): StudioState {
  const marks = switched && compId !== null ? switchMarks(state, compId, comp?.duration ?? 0) : null;
  return {
    ...state,
    activeCompId: compId,
    frame: switched ? clampFrame(state.frame, comp?.duration ?? 0) : state.frame,
    inFrame: marks === null ? state.inFrame : marks.inFrame,
    outFrame: marks === null ? state.outFrame : marks.outFrame,
    marksByComp: marks === null ? state.marksByComp : marks.marksByComp,
    selectedIds: switched ? [] : state.selectedIds,
    undoStack: switched ? [] : state.undoStack,
    redoStack: switched ? [] : state.redoStack,
    gesture: switched ? null : state.gesture,
  };
}

function startPlaying(state: StudioState, total: number): StudioState {
  if (total < 1) return apply(state, { playing: false });
  const end = state.outFrame ?? total - 1;
  const rewind = !state.loop && state.frame >= end;
  return apply(state, { playing: true, frame: rewind ? (state.inFrame ?? 0) : state.frame });
}

export function ease(easing: StudioEasing, p: number): number {
  switch (easing) {
    case "linear":
      return p;
    case "easeIn":
      return p * p * p;
    case "easeOut":
      return 1 - (1 - p) ** 3;
    case "easeInOut":
      return p < 0.5 ? 4 * p * p * p : 1 - (-2 * p + 2) ** 3 / 2;
    case "spring":
      return 1 - Math.exp(-6 * p) * Math.cos(2.5 * Math.PI * p);
  }
}

export function sample(keyframes: readonly Keyframe[] | undefined, frame: number, fallback: number): number {
  if (keyframes === undefined || keyframes.length === 0) return fallback;
  const first = keyframes[0];
  const last = keyframes[keyframes.length - 1];
  if (frame <= first.frame) return first.value;
  if (frame >= last.frame) return last.value;
  let index = 0;
  while (index + 2 < keyframes.length && keyframes[index + 1].frame <= frame) index++;
  const from = keyframes[index];
  const to = keyframes[index + 1];
  const p = (frame - from.frame) / (to.frame - from.frame);
  return from.value + (to.value - from.value) * ease(from.easing, p);
}

export function transitionProgress(transition: StudioTransition, local: number, duration: number, out: boolean): number | null {
  const window = Math.min(transition.duration, duration);
  const start = out ? duration - window : 0;
  if (local < start || local - start >= window) return null;
  const q = (local - start) / window;
  return out ? 1 - ease(transition.easing, q) : ease(transition.easing, q);
}

type SampledValues = { x: number; y: number; scale: number; opacity: number; blur: number; wipe: number | null; iris: number | null };

function sampleValues(layer: StudioLayer, local: number): SampledValues {
  return {
    x: sample(layer.keyframes.x, local, layer.x),
    y: sample(layer.keyframes.y, local, layer.y),
    scale: sample(layer.keyframes.scale, local, layer.scale),
    opacity: sample(layer.keyframes.opacity, local, layer.opacity),
    blur: 0,
    wipe: null,
    iris: null,
  };
}

function applyTransition(kind: TransitionKind, p: number, values: SampledValues, layer: StudioLayer, comp: { width: number; height: number }): SampledValues {
  switch (kind) {
    case "fade":
      return { ...values, opacity: values.opacity * p };
    case "slideUp":
      return { ...values, y: values.y + (1 - p) * (comp.height - values.y), opacity: values.opacity * Math.min(1, 2 * p) };
    case "slideDown":
      return { ...values, y: values.y - (1 - p) * (values.y + layer.height), opacity: values.opacity * Math.min(1, 2 * p) };
    case "slideLeft":
      return { ...values, x: values.x + (1 - p) * (comp.width - values.x), opacity: values.opacity * Math.min(1, 2 * p) };
    case "slideRight":
      return { ...values, x: values.x - (1 - p) * (values.x + layer.width), opacity: values.opacity * Math.min(1, 2 * p) };
    case "scalePop": {
      const u = p - 1;
      return { ...values, scale: values.scale * (1 + (BACK_TENSION + 1) * u * u * u + BACK_TENSION * u * u), opacity: values.opacity * Math.min(1, 2.5 * p) };
    }
    case "blur":
      return { ...values, blur: values.blur + (1 - p) * BLUR_SIGMA, opacity: values.opacity * Math.min(1, 1.5 * p) };
    case "wipe":
      return { ...values, wipe: p };
    case "circleIris":
      return { ...values, iris: p * Math.hypot(layer.width / 2, layer.height / 2) };
  }
}

export function evalLayerAtFrame(layer: StudioLayer, frame: number, comp: { width: number; height: number }): PlacedLayer | null {
  if (!layer.visible) return null;
  const local = frame - layer.from;
  if (!(local >= 0) || local >= layer.duration) return null;
  let values = sampleValues(layer, local);
  const rotation = sample(layer.keyframes.rotation, local, layer.rotation);
  for (const [transition, out] of [[layer.transitionIn, false], [layer.transitionOut, true]] as const) {
    if (transition === null) continue;
    const p = transitionProgress(transition, local, layer.duration, out);
    if (p === null) continue;
    values = applyTransition(transition.kind, p, values, layer, comp);
  }
  if (values.wipe === 0 || values.iris === 0 || values.opacity <= 0) return null;
  return {
    local,
    left: values.x,
    top: values.y,
    width: layer.width,
    height: layer.height,
    rotation,
    scale: values.scale,
    opacity: clamp(values.opacity, 0, 1),
    blur: Math.max(0, values.blur),
    wipe: values.wipe,
    iris: values.iris,
  };
}

type BakeableProp = "x" | "y" | "scale" | "opacity";

const BAKEABLE: Partial<Record<TransitionKind, BakeableProp[]>> = {
  fade: ["opacity"],
  slideUp: ["y", "opacity"],
  slideDown: ["y", "opacity"],
  slideLeft: ["x", "opacity"],
  slideRight: ["x", "opacity"],
  scalePop: ["scale", "opacity"],
};

function transitionWindow(transition: StudioTransition, duration: number): number {
  return Math.min(transition.duration, duration);
}

function bakeTransition(layer: StudioLayer, edge: "in" | "out", from: number, to: number, end: number, comp: { width: number; height: number }): Partial<Record<KeyframeProp, Keyframe[]>> | null {
  const transition = edge === "in" ? layer.transitionIn : layer.transitionOut;
  if (transition === null || !(to > from)) return null;
  const props = BAKEABLE[transition.kind];
  if (props === undefined) return null;
  // why: the piece ends at end, and a keyframe there would sit on its duration, so the bake stops one frame short.
  const last = Math.min(to, end - 1);
  const stride = Math.max(1, Math.ceil((last - from + 1) / MAX_KEYFRAMES));
  const frames: number[] = [];
  for (let local = from; local < last; local += stride) frames.push(local);
  frames.push(last);
  const out: Partial<Record<KeyframeProp, Keyframe[]>> = {};
  for (const prop of props as BakeableProp[]) out[prop] = [];
  for (const local of frames) {
    // why: at the window's last frame the progress is past 1 and reads as null, but the piece must still settle there.
    const p = transitionProgress(transition, local, layer.duration, edge === "out") ?? (local === last ? 1 : null);
    if (p === null) continue;
    const values = applyTransition(transition.kind, p, sampleValues(layer, local), layer, comp);
    for (const prop of props) out[prop]?.push({ frame: local, value: bakedValue(prop, values), easing: "linear" });
  }
  return out;
}

function bakedValue(prop: BakeableProp, values: SampledValues): number {
  if (prop === "opacity") return clamp(values.opacity, 0, 1);
  // why: the sidecar refuses scale keyframes at or below 0, and the frames a spring pop goes negative are already at opacity 0.
  return prop === "scale" ? Math.max(values.scale, BAKED_SCALE_FLOOR) : values[prop];
}

function mergeBaked(keyframes: StudioKeyframes, baked: Partial<Record<KeyframeProp, Keyframe[]>>, from: number, to: number, shift: number): StudioKeyframes {
  const out: StudioKeyframes = { ...keyframes };
  for (const prop of KEYFRAME_PROPS) {
    const list = baked[prop];
    if (list === undefined || list.length === 0) continue;
    const kept = (out[prop] ?? []).filter((keyframe) => keyframe.frame < from - shift || keyframe.frame > to - shift);
    out[prop] = [...kept, ...list.map((keyframe) => ({ ...keyframe, frame: keyframe.frame - shift }))].sort((a, b) => a.frame - b.frame);
  }
  return out;
}

function pieceOf(
  layer: StudioLayer,
  lo: number,
  hi: number,
  changes: Partial<StudioLayer>,
  comp: { width: number; height: number },
  unbakeable: { in: "keep" | "drop"; out: "keep" | "drop" },
): StudioLayer {
  let out: StudioLayer = { ...cloneLayer(layer), ...changes, keyframes: clipAllKeyframes(layer.keyframes, lo, hi, lo) };
  if (changes.transitionIn === null && layer.transitionIn !== null) {
    const to = Math.min(hi, transitionWindow(layer.transitionIn, layer.duration));
    const baked = bakeTransition(layer, "in", lo, to, hi, comp);
    if (baked !== null) out = { ...out, keyframes: mergeBaked(out.keyframes, baked, lo, to, lo) };
    else if (unbakeable.in === "keep" && to > lo) out = { ...out, transitionIn: layer.transitionIn };
  }
  if (changes.transitionOut === null && layer.transitionOut !== null) {
    const start = Math.max(lo, layer.duration - transitionWindow(layer.transitionOut, layer.duration));
    const baked = bakeTransition(layer, "out", start, hi, hi, comp);
    if (baked !== null) out = { ...out, keyframes: mergeBaked(out.keyframes, baked, start, hi, lo) };
    else if (unbakeable.out === "keep" && start < hi) out = { ...out, transitionOut: layer.transitionOut };
  }
  return out;
}

function uniquePieceName(layers: StudioLayer[], name: string): string {
  const base = name.replace(/ \d+$/, "");
  const used = new Set(layers.map((layer) => layer.name));
  for (let n = 2; ; n++) {
    const candidate = [...`${base} ${n}`].slice(0, 80).join("");
    if (!used.has(candidate)) return candidate;
  }
}

export function layerBounds(placed: PlacedLayer): LayerBounds {
  const halfWidth = (placed.width * placed.scale) / 2;
  const halfHeight = (placed.height * placed.scale) / 2;
  const cx = placed.left + placed.width / 2;
  const cy = placed.top + placed.height / 2;
  return { left: cx - halfWidth, top: cy - halfHeight, right: cx + halfWidth, bottom: cy + halfHeight };
}

export function selectionBounds(boxes: readonly LayerBounds[]): LayerBounds | null {
  if (boxes.length === 0) return null;
  return {
    left: Math.min(...boxes.map((box) => box.left)),
    top: Math.min(...boxes.map((box) => box.top)),
    right: Math.max(...boxes.map((box) => box.right)),
    bottom: Math.max(...boxes.map((box) => box.bottom)),
  };
}

function plainNumber(value: number): number {
  return Object.is(value, -0) ? 0 : value;
}

export function solidFill(fill: StudioFill | undefined): string | null {
  return typeof fill === "string" ? fill : null;
}

function storedColor(color: string): string {
  const parsed = parseColor(color);
  return parsed === null ? color : hexColor(parsed);
}

function storedFill(fill: StudioFill): unknown {
  if (fill === null) return null;
  if (typeof fill === "string") return storedColor(fill);
  return { angle: plainNumber(fill.angle), stops: fill.stops.map((stop) => ({ at: plainNumber(stop.at), color: storedColor(stop.color) })) };
}

export function serializeLayer(layer: StudioLayer): Record<string, unknown> {
  const out: Record<string, unknown> = {
    id: layer.id,
    kind: layer.kind,
    name: layer.name,
    visible: layer.visible,
    locked: layer.locked,
    from: layer.from,
    duration: layer.duration,
    x: plainNumber(layer.x),
    y: plainNumber(layer.y),
    width: plainNumber(layer.width),
    height: plainNumber(layer.height),
    rotation: plainNumber(layer.rotation),
    opacity: plainNumber(layer.opacity),
    scale: plainNumber(layer.scale),
    shadow:
      layer.shadow === null
        ? null
        : { color: storedColor(layer.shadow.color), x: plainNumber(layer.shadow.x), y: plainNumber(layer.shadow.y), blur: plainNumber(layer.shadow.blur) },
    keyframes: serializeKeyframes(layer.keyframes),
    transitionIn: layer.transitionIn === null ? null : { kind: layer.transitionIn.kind, duration: layer.transitionIn.duration, easing: layer.transitionIn.easing },
    transitionOut: layer.transitionOut === null ? null : { kind: layer.transitionOut.kind, duration: layer.transitionOut.duration, easing: layer.transitionOut.easing },
  };
  if (layer.blend !== "normal") out.blend = layer.blend;
  if (layer.blur > 0) out.blur = plainNumber(layer.blur);
  if (layer.backdropBlur > 0) out.backdropBlur = plainNumber(layer.backdropBlur);
  if (layer.text !== null) {
    out.text = layer.text.text;
    out.fontFamily = layer.text.fontFamily;
    out.fontSize = plainNumber(layer.text.fontSize);
    out.fontWeight = layer.text.fontWeight;
    out.letterSpacing = plainNumber(layer.text.letterSpacing);
    out.lineHeight = plainNumber(layer.text.lineHeight);
    out.align = layer.text.align;
    out.color = storedColor(layer.text.color);
    if (layer.text.fontStyle !== "normal") out.fontStyle = layer.text.fontStyle;
    if (layer.text.textTransform !== "none") out.textTransform = layer.text.textTransform;
    if (layer.text.textDecoration !== "none") out.textDecoration = layer.text.textDecoration;
    if (layer.text.maxWidth !== null) out.maxWidth = plainNumber(layer.text.maxWidth);
  }
  if (layer.box !== null) {
    out.fill = storedFill(layer.box.fill);
    out.stroke = layer.box.stroke === null ? null : storedColor(layer.box.stroke);
    out.strokeWidth = plainNumber(layer.box.strokeWidth);
    const radius = layer.box.radius ?? (layer.kind === "badge" || layer.kind === "image" || layer.shape === "rect" ? 0 : null);
    if (radius !== null) out.radius = plainNumber(radius);
  }
  if (layer.shape !== null) {
    out.shape = layer.shape;
    if (layer.shape === "star") {
      out.starPoints = layer.starPoints;
      out.starInner = plainNumber(layer.starInner);
    } else if (layer.shape === "arrow") {
      out.headLength = plainNumber(layer.headLength);
      out.headAngle = plainNumber(layer.headAngle);
    }
  }
  if (layer.padding !== null) out.padding = plainNumber(layer.padding);
  if (layer.src !== null) {
    out.src = layer.src;
    out.fit = layer.fit;
  }
  return out;
}

function serializeKeyframes(keyframes: StudioKeyframes): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const prop of KEYFRAME_PROPS) {
    const list = keyframes[prop];
    if (list === undefined || list.length === 0) continue;
    out[prop] = list.map((keyframe) => ({ frame: keyframe.frame, value: plainNumber(keyframe.value), easing: keyframe.easing }));
  }
  return out;
}

export function serializeDocument(document: StudioDocument): { layers: Record<string, unknown>[]; markers?: Record<string, unknown>[] } {
  const out: { layers: Record<string, unknown>[]; markers?: Record<string, unknown>[] } = { layers: document.layers.map(serializeLayer) };
  if (document.markers.length > 0) out.markers = document.markers.map((marker) => ({ frame: marker.frame, label: marker.label }));
  return out;
}

export function serializeStudioSidecar(state: StudioState, compIds?: readonly string[]): { format: number; compositions: Record<string, { layers: Record<string, unknown>[]; markers?: Record<string, unknown>[] }> } {
  const ids = [...new Set(compIds ?? state.comps.map((comp) => comp.id))].sort();
  const compositions: Record<string, { layers: Record<string, unknown>[]; markers?: Record<string, unknown>[] }> = {};
  for (const id of ids) compositions[id] = serializeDocument(state.documents[id] ?? EMPTY_DOCUMENT);
  return { format: SIDECAR_FORMAT, compositions };
}

export function serializeStudioSidecarText(state: StudioState, compIds?: readonly string[]): string {
  return sidecarText(serializeStudioSidecar(state, compIds));
}

export function sidecarText(sidecar: ReturnType<typeof serializeStudioSidecar>): string {
  return `${JSON.stringify(sidecar, null, 2)}\n`;
}

function utf8Length(text: string): number {
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return bytes;
}

// why: the document is posted and read as UTF-8 while NSH's JS has no TextEncoder, so bytes are summed per code point, iterated like the codec's other length limits.
function documentTooLarge(subject: string, document: unknown): string | null {
  const bytes = utf8Length(JSON.stringify(document));
  return bytes > MAX_DOCUMENT_BYTES ? `${subject} is ${bytes} bytes; the limit is ${MAX_DOCUMENT_BYTES}` : null;
}

// why: nsh stops a JS call that runs 2000 ms, and parsing or UTF-8-counting several 2 MiB compositions in one call runs past that on a loaded machine, so each long step gets its own macrotask.
const breathe = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));
const CHUNK_LAYERS = 64;
const CHUNK_MS = 250;

// why: the browser Studio's 2 MiB is the body limit of POST /api/edits, whose body is one composition's document (50-edits.js editPayload), so it is counted per composition and never on the file.
export async function sidecarTooLarge(sidecar: ReturnType<typeof serializeStudioSidecar>): Promise<string | null> {
  for (const [id, document] of Object.entries(sidecar.compositions)) {
    await breathe();
    const tooLarge = documentTooLarge(`composition ${id}`, document);
    if (tooLarge !== null) return tooLarge;
  }
  return null;
}

class SidecarError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "SidecarError";
  }
}

function fail(message: string): never {
  throw new SidecarError(message);
}

function quoted(text: string): string {
  return JSON.stringify(text);
}

function objectAt(value: unknown, at: string): Record<string, unknown> {
  if (!isRecord(value)) fail(`${at} must be a JSON object`);
  return value;
}

function noUnknown(fields: Record<string, unknown>, allowed: readonly string[], at: string): void {
  for (const key of Object.keys(fields)) {
    if (!allowed.includes(key)) fail(`${at}.${key} is not a studio document field`);
  }
}

function numberAt(value: unknown, at: string): number {
  if (typeof value !== "number") fail(`${at} must be a number`);
  if (!Number.isFinite(value) || !Number.isFinite(Math.fround(value))) fail(`${at} must be a finite number`);
  return value;
}

function rangedAt(value: unknown, at: string, min: number, max: number): number {
  const number = numberAt(value, at);
  if (number < min || number > max) fail(`${at} must be between ${min} and ${max}, got ${plainNumber(number)}`);
  return number;
}

function positiveAt(value: unknown, at: string): number {
  const number = numberAt(value, at);
  if (number <= 0) fail(`${at} must be above 0, got ${plainNumber(number)}`);
  return number;
}

function unsignedAt(value: unknown, at: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 0xffffffff) fail(`${at} must be a whole number`);
  return value;
}

function booleanAt(value: unknown, at: string): boolean {
  if (typeof value !== "boolean") fail(`${at} must be true or false`);
  return value;
}

function textAt(value: unknown, at: string, min: number, max: number): string {
  if (typeof value !== "string") fail(`${at} must be a string`);
  const length = [...value].length;
  if (length < min || length > max) fail(`${at} must be ${min} to ${max} characters, got ${length}`);
  return value;
}

function colorAt(value: unknown, at: string): number {
  if (typeof value !== "string") fail(`${at} must be a color`);
  const parsed = parseColor(value);
  if (parsed === null) fail(`${at} must be #RRGGBB or #RRGGBBAA, got ${quoted(value)}`);
  return parsed;
}

function optionalColorAt(value: unknown, at: string): string | null {
  return value === null ? null : hexColor(colorAt(value, at));
}

const EASING_NAMES = "linear, easeIn, easeOut, easeInOut or spring";
const TRANSITION_NAMES = "fade, slideUp, slideDown, slideLeft, slideRight, scalePop, blur, wipe or circleIris";
const SHAPE_NAMES = "rect, ellipse, triangle, star, line or arrow";

function enumAt<T extends string>(value: unknown, at: string, options: readonly T[], names: string): T {
  if (typeof value !== "string") fail(`${at} must be one of ${names}`);
  if (!(options as readonly string[]).includes(value)) fail(`${at} must be one of ${names}, got ${quoted(value)}`);
  return value as T;
}

function framesAt(value: unknown, at: string): number {
  const frames = unsignedAt(value, at);
  if (frames > MAX_FRAMES) fail(`${at} must be at most ${MAX_FRAMES}, got ${frames}`);
  return frames;
}

function printableAt(value: unknown, at: string, min: number, max: number): string {
  const text = textAt(value, at, min, max);
  if (!isPrintableText(text)) fail(`${at} must hold printable characters only`);
  return text;
}

const IMAGE_NAMES = "a project-relative POSIX path to a png, jpg, jpeg, webp, gif or bmp file";

function imageSrcAt(value: unknown, at: string): string {
  const path = printableAt(value, at, 1, MAX_IMAGE_SRC);
  if (!isProjectImagePath(path)) fail(`${at} must be ${IMAGE_NAMES}, got ${quoted(path)}`);
  return path;
}

function parseGradientAt(value: unknown, at: string): StudioGradient {
  const fields = objectAt(value, at);
  noUnknown(fields, ["angle", "stops"], at);
  if (fields.angle === undefined) fail(`${at}.angle is required`);
  const angle = rangedAt(fields.angle, `${at}.angle`, 0, 360);
  const stops = fields.stops;
  if (!Array.isArray(stops)) fail(`${at}.stops must be an array of 2 to 8 stops`);
  if (stops.length < 2 || stops.length > 8) fail(`${at}.stops must hold 2 to 8 stops, got ${stops.length}`);
  const parsed: StudioGradientStop[] = [];
  stops.forEach((stop, index) => {
    const here = `${at}.stops[${index}]`;
    const item = objectAt(stop, here);
    noUnknown(item, ["at", "color"], here);
    if (item.at === undefined) fail(`${here}.at is required`);
    if (item.color === undefined) fail(`${here}.color is required`);
    parsed.push({ at: rangedAt(item.at, `${here}.at`, 0, 1), color: hexColor(colorAt(item.color, `${here}.color`)) });
  });
  if (parsed[0].at !== 0 || parsed[parsed.length - 1].at !== 1) fail(`${at}.stops must start at 0 and end at 1`);
  if (parsed.some((stop, index) => index > 0 && parsed[index - 1].at >= stop.at)) fail(`${at}.stops must increase from 0 to 1`);
  return { angle, stops: parsed };
}

function gradientFrom(value: unknown): StudioGradient | null {
  if (!isGradient(value)) return null;
  try {
    return parseGradientAt(value, "fill");
  } catch (error) {
    if (error instanceof SidecarError) return null;
    throw error;
  }
}

function parseShadow(value: unknown, at: string): StudioShadow | null {
  if (value === null) return null;
  const fields = objectAt(value, at);
  noUnknown(fields, ["color", "x", "y", "blur"], at);
  const coordinate = (name: string): number => {
    const item = fields[name];
    return item === undefined || item === null ? 0 : rangedAt(item, `${at}.${name}`, -MAX_COORDINATE, MAX_COORDINATE);
  };
  const color = fields.color;
  if (color === undefined) fail(`${at}.color is required`);
  const shadow: StudioShadow = { color: hexColor(colorAt(color, `${at}.color`)), x: coordinate("x"), y: coordinate("y"), blur: coordinate("blur") };
  if (shadow.blur < 0 || shadow.blur > MAX_SHADOW_BLUR) fail(`${at}.blur must be between 0 and ${MAX_SHADOW_BLUR}, got ${plainNumber(shadow.blur)}`);
  return shadow;
}

function parseKeyframes(value: unknown, at: string): StudioKeyframes {
  const fields = objectAt(value, at);
  const out: StudioKeyframes = {};
  for (const key of Object.keys(fields)) {
    const field = `${at}.${key}`;
    if (!isKeyframeProp(key)) fail(`${field} is not a keyframed property`);
    const raw = fields[key];
    if (!Array.isArray(raw)) fail(`${field} must be an array of keyframes`);
    if (raw.length < 1 || raw.length > MAX_KEYFRAMES) fail(`${field} must hold 1 to ${MAX_KEYFRAMES} keyframes, got ${raw.length}`);
    const list: Keyframe[] = [];
    raw.forEach((entry, index) => {
      const here = `${field}[${index}]`;
      const item = objectAt(entry, here);
      noUnknown(item, ["frame", "value", "easing"], here);
      if (item.frame === undefined) fail(`${here}.frame is required`);
      if (item.value === undefined) fail(`${here}.value is required`);
      list.push({
        frame: framesAt(item.frame, `${here}.frame`),
        value: numberAt(item.value, `${here}.value`),
        easing: item.easing === undefined || item.easing === null ? "linear" : enumAt(item.easing, `${here}.easing`, EASINGS, EASING_NAMES),
      });
    });
    list.sort((a, b) => a.frame - b.frame);
    if (list.some((keyframe, index) => index > 0 && list[index - 1].frame === keyframe.frame)) fail(`${field} holds two keyframes at one frame`);
    if (key === "opacity" && list.some((keyframe) => keyframe.value < 0 || keyframe.value > 1)) fail(`${field} values must be between 0 and 1`);
    if (key === "scale" && list.some((keyframe) => keyframe.value < MIN_SCALE || keyframe.value > MAX_SCALE)) fail(`${field} values must be between ${MIN_SCALE} and ${MAX_SCALE}`);
    out[key as KeyframeProp] = list;
  }
  return out;
}

function parseTransition(value: unknown, at: string): StudioTransition | null {
  if (value === null) return null;
  const fields = objectAt(value, at);
  noUnknown(fields, ["kind", "duration", "easing"], at);
  const kind = fields.kind;
  if (kind === undefined) fail(`${at}.kind is required`);
  let duration = DEFAULT_TRANSITION;
  if (fields.duration !== undefined && fields.duration !== null) {
    duration = unsignedAt(fields.duration, `${at}.duration`);
    if (duration < 1 || duration > MAX_TRANSITION) fail(`${at}.duration must be 1 to ${MAX_TRANSITION} frames, got ${duration}`);
  }
  const easing = fields.easing === undefined || fields.easing === null ? "easeOut" : enumAt(fields.easing, `${at}.easing`, EASINGS, EASING_NAMES);
  return { kind: enumAt(kind, `${at}.kind`, TRANSITION_KINDS, TRANSITION_NAMES), duration, easing };
}

function parseLayer(value: unknown, at: string, fps: number): StudioLayer {
  const fields = objectAt(value, at);
  const kindValue = fields.kind;
  if (typeof kindValue !== "string") fail(`${at}.kind must be text, shape, badge or image`);
  if (!isKind(kindValue)) fail(`${at}.kind must be text, shape, badge or image, got ${quoted(kindValue)}`);
  const kind = kindValue;
  const layer = defaultLayer(kind, "rect", fps);
  const styled = kind === "text" || kind === "badge";
  const boxed = kind === "shape" || kind === "badge";
  const hasBox = kind !== "text";
  const text = layer.text as StudioTextStyle | null;
  const box = layer.box as StudioBoxStyle | null;
  let keyframes: StudioKeyframes | null = null;
  let transitionIn: StudioTransition | null = null;
  let transitionOut: StudioTransition | null = null;
  let radius: number | undefined;
  let fill: StudioFill | undefined;
  let id = "";
  for (const key of Object.keys(fields)) {
    const value = fields[key];
    const field = `${at}.${key}`;
    switch (key) {
      case "kind":
        break;
      case "id":
        id = textAt(value, field, 1, 64);
        if (!isIdText(id)) fail(`${field} may use letters, digits, _ and - only, got ${quoted(id)}`);
        break;
      case "name":
        layer.name = textAt(value, field, 1, 80);
        break;
      case "visible":
        layer.visible = booleanAt(value, field);
        break;
      case "locked":
        layer.locked = booleanAt(value, field);
        break;
      case "from":
        layer.from = framesAt(value, field);
        break;
      case "duration":
        layer.duration = framesAt(value, field);
        if (layer.duration < 1) fail(`${field} must be at least 1`);
        break;
      case "x":
        layer.x = rangedAt(value, field, -MAX_COORDINATE, MAX_COORDINATE);
        break;
      case "y":
        layer.y = rangedAt(value, field, -MAX_COORDINATE, MAX_COORDINATE);
        break;
      case "width":
        layer.width = positiveAt(value, field);
        break;
      case "height":
        layer.height = positiveAt(value, field);
        break;
      case "rotation":
        layer.rotation = rangedAt(value, field, -MAX_ROTATION, MAX_ROTATION);
        break;
      case "opacity":
        layer.opacity = rangedAt(value, field, 0, 1);
        break;
      case "scale":
        layer.scale = rangedAt(value, field, MIN_SCALE, MAX_SCALE);
        break;
      case "blend":
        layer.blend = enumAt(value, field, BLEND_MODES, "a CSS mix-blend-mode name");
        break;
      case "blur":
        layer.blur = rangedAt(value, field, 0, MAX_BLUR);
        break;
      case "backdropBlur":
        if (boxed) layer.backdropBlur = rangedAt(value, field, 0, MAX_BLUR);
        break;
      case "src":
        if (kind === "image") layer.src = imageSrcAt(value, field);
        break;
      case "fit":
        if (kind === "image") layer.fit = enumAt(value, field, FITS, "fill, cover, contain, none or scale-down");
        break;
      case "starPoints": {
        if (kind !== "shape") break;
        const points = unsignedAt(value, field);
        if (points < MIN_STAR_POINTS || points > MAX_STAR_POINTS) fail(`${field} must be ${MIN_STAR_POINTS} to ${MAX_STAR_POINTS}, got ${points}`);
        layer.starPoints = points;
        break;
      }
      case "starInner":
        if (kind === "shape") layer.starInner = rangedAt(value, field, MIN_STAR_INNER, MAX_STAR_INNER);
        break;
      case "headLength":
        if (kind === "shape") layer.headLength = rangedAt(value, field, MIN_HEAD_LENGTH, MAX_HEAD_LENGTH);
        break;
      case "headAngle":
        if (kind === "shape") layer.headAngle = rangedAt(value, field, MIN_HEAD_ANGLE, MAX_HEAD_ANGLE);
        break;
      case "text":
        if (styled) (text as StudioTextStyle).text = textAt(value, field, 0, MAX_TEXT_LENGTH);
        break;
      case "fontFamily":
        if (styled) (text as StudioTextStyle).fontFamily = printableAt(value, field, 1, MAX_FONT_FAMILY_LENGTH);
        break;
      case "fontStyle":
        if (styled) (text as StudioTextStyle).fontStyle = enumAt(value, field, FONT_STYLES, "normal or italic");
        break;
      case "textTransform":
        if (styled) (text as StudioTextStyle).textTransform = enumAt(value, field, TEXT_TRANSFORMS, "none, uppercase, lowercase or capitalize");
        break;
      case "textDecoration":
        if (styled) (text as StudioTextStyle).textDecoration = enumAt(value, field, DECORATIONS, "none, underline or line-through");
        break;
      case "maxWidth":
        if (styled) (text as StudioTextStyle).maxWidth = rangedAt(value, field, 1, MAX_TEXT_WIDTH);
        break;
      case "fontSize":
        if (styled) (text as StudioTextStyle).fontSize = rangedAt(value, field, 1, MAX_FONT_SIZE);
        break;
      case "fontWeight": {
        if (!styled) break;
        const weight = unsignedAt(value, field);
        if (weight < 100 || weight > 900 || weight % 100 !== 0) fail(`${field} must be 100 to 900 in steps of 100, got ${weight}`);
        (text as StudioTextStyle).fontWeight = weight;
        break;
      }
      case "letterSpacing":
        if (styled) (text as StudioTextStyle).letterSpacing = rangedAt(value, field, -20, MAX_LETTER_SPACING);
        break;
      case "lineHeight":
        if (styled) (text as StudioTextStyle).lineHeight = rangedAt(value, field, 0.5, 3);
        break;
      case "align":
        if (styled) (text as StudioTextStyle).align = enumAt(value, field, ALIGNMENTS, "left, center or right");
        break;
      case "color":
        if (styled) (text as StudioTextStyle).color = hexColor(colorAt(value, field));
        break;
      case "fill":
        if (boxed) fill = value === null ? null : typeof value === "string" ? hexColor(colorAt(value, field)) : parseGradientAt(value, field);
        break;
      case "stroke":
        if (hasBox) (box as StudioBoxStyle).stroke = optionalColorAt(value, field);
        break;
      case "strokeWidth":
        if (hasBox) (box as StudioBoxStyle).strokeWidth = rangedAt(value, field, 0, MAX_STROKE_WIDTH);
        break;
      case "radius":
        if (hasBox) radius = value === null ? 0 : rangedAt(value, field, 0, MAX_RADIUS);
        break;
      case "shape":
        if (kind === "shape") layer.shape = enumAt(value, field, SHAPES, SHAPE_NAMES);
        break;
      case "padding":
        if (kind === "badge") layer.padding = value === null ? 0 : rangedAt(value, field, 0, MAX_PADDING);
        break;
      case "shadow":
        layer.shadow = parseShadow(value, field);
        break;
      case "keyframes":
        keyframes = parseKeyframes(value, field);
        break;
      case "transitionIn":
        transitionIn = parseTransition(value, field);
        break;
      case "transitionOut":
        transitionOut = parseTransition(value, field);
        break;
      default:
        fail(`${field} is not a layer field`);
    }
  }
  if (id.length === 0) fail(`${at}.id is required`);
  if (kind === "image" && layer.src === null) fail(`${at}.src is required on an image layer`);
  layer.id = id;
  layer.keyframes = keyframes ?? {};
  layer.transitionIn = transitionIn;
  layer.transitionOut = transitionOut;
  for (const prop of KEYFRAME_PROPS) {
    const list = layer.keyframes[prop];
    const index = list?.findIndex((keyframe) => keyframe.frame >= layer.duration) ?? -1;
    if (index >= 0) fail(`${at}.keyframes.${prop}[${index}].frame is beyond the layer's duration`);
  }
  const rounds = kind === "badge" || kind === "image" || layer.shape === "rect";
  if (fill !== undefined && isGradient(fill) && !rounds) fail(`${at}.fill gradients are for rect and badge`);
  if (box !== null) {
    if (fill !== undefined) box.fill = fill;
    box.radius = rounds ? (radius ?? box.radius) : null;
  }
  if (!rounds) layer.backdropBlur = 0;
  return layer;
}

function parseMarker(value: unknown, at: string): StudioMarker {
  const fields = objectAt(value, at);
  noUnknown(fields, ["frame", "label"], at);
  if (fields.frame === undefined) fail(`${at}.frame is required`);
  const label = fields.label;
  if (label !== undefined && label !== null) {
    const text = textAt(label, `${at}.label`, 0, MAX_MARKER_LABEL);
    if (!isPrintableText(text)) fail(`${at}.label must hold no control characters`);
    return { frame: framesAt(fields.frame, `${at}.frame`), label: text };
  }
  return { frame: framesAt(fields.frame, `${at}.frame`), label: "" };
}

function parseMarkers(value: unknown, at: string): StudioMarker[] {
  if (!Array.isArray(value)) fail(`${at} must be an array of markers`);
  if (value.length > MAX_LAYERS) fail(`${at} holds more than ${MAX_LAYERS} markers`);
  const markers = value.map((entry, index) => parseMarker(entry, `${at}[${index}]`));
  markers.sort((a, b) => a.frame - b.frame);
  const pair = markers.findIndex((marker, index) => index > 0 && markers[index - 1].frame === marker.frame);
  if (pair >= 0) fail(`${at}[${pair}] is on the frame of ${at}[${pair - 1}]`);
  return markers;
}

// why: the yields are the checkpoints parseStudioSidecarText hops at; the synchronous codec drains them without hopping, so both paths parse and fail the same.
function* documentSteps(value: unknown, fps: number): Generator<void, StudioDocument, void> {
  const fields = objectAt(value, "document");
  noUnknown(fields, ["layers", "markers"], "document");
  const raw = fields.layers;
  const layers = raw === undefined || raw === null ? [] : raw;
  if (!Array.isArray(layers)) fail("document.layers must be an array");
  if (layers.length > MAX_LAYERS) fail(`document.layers holds more than ${MAX_LAYERS} layers`);
  const ids = new Set<string>();
  const parsed: StudioLayer[] = [];
  for (let index = 0; index < layers.length; index += 1) {
    const layer = parseLayer(layers[index], `layers[${index}]`, fps);
    if (ids.has(layer.id)) fail(`layers[${index}].id ${quoted(layer.id)} is used by an earlier layer`);
    ids.add(layer.id);
    parsed.push(layer);
    yield;
  }
  const rawMarkers = fields.markers;
  const markers = rawMarkers === undefined || rawMarkers === null ? [] : parseMarkers(rawMarkers, "document.markers");
  return { layers: parsed, markers };
}

function* sidecarSteps(json: unknown, fpsOf: (id: string) => number): Generator<"composition" | void, StudioDocuments, void> {
  const value = typeof json === "string" ? parseJson(json, "the sidecar is not JSON") : json;
  const fields = objectAt(value, "sidecar");
  if (fields.format !== SIDECAR_FORMAT) fail(`the sidecar's format must be ${SIDECAR_FORMAT}`);
  const compositions = fields.compositions;
  if (!isRecord(compositions)) fail("the sidecar names no compositions");
  const out: StudioDocuments = {};
  for (const id of Object.keys(compositions)) {
    yield "composition";
    try {
      const tooLarge = documentTooLarge("the document", compositions[id]);
      if (tooLarge !== null) fail(tooLarge);
      out[id] = yield* documentSteps(compositions[id], fpsOf(id));
    } catch (error) {
      if (error instanceof SidecarError) fail(`${id}: ${error.message}`);
      throw error;
    }
  }
  return out;
}

function drained<T>(steps: Generator<unknown, T, void>): T {
  let next = steps.next();
  while (!next.done) next = steps.next();
  return next.value;
}

export function parseStudioDocument(value: unknown, fps: number): StudioDocument {
  return drained(documentSteps(value, fps));
}

export function parseStudioSidecar(json: unknown, fpsOf: (id: string) => number): StudioDocuments {
  return drained(sidecarSteps(json, fpsOf));
}

export async function parseStudioSidecarText(json: unknown, fpsOf: (id: string) => number): Promise<{ format: number; documents: StudioDocuments }> {
  const steps = sidecarSteps(json, fpsOf);
  let next = steps.next();
  let layers = 0;
  let resumedAt = Date.now();
  while (!next.done) {
    if (next.value === "composition" || layers >= CHUNK_LAYERS || Date.now() - resumedAt >= CHUNK_MS) {
      await breathe();
      layers = 0;
      resumedAt = Date.now();
    } else {
      layers += 1;
    }
    next = steps.next();
  }
  return { format: SIDECAR_FORMAT, documents: next.value };
}

function parseJson(text: string, message: string): unknown {
  try {
    return JSON.parse(text);
  } catch (error) {
    fail(`${message}: ${error instanceof Error ? error.message : String(error)}`);
  }
}

function num(value: number): string {
  const single = Math.fround(value);
  if (single === 0) return "0";
  for (let precision = 1; precision <= 9; precision += 1) {
    const text = single.toPrecision(precision);
    if (Math.fround(Number(text)) === single) return positional(text);
  }
  return positional(single.toPrecision(9));
}

// why: Rust prints every sidecar number as an f32 in positional notation, and Copy TSX is that export.
function positional(text: string): string {
  const at = text.indexOf("e");
  if (at < 0) return text;
  const sign = text.startsWith("-") ? "-" : "";
  const [base, exponent] = text.slice(sign.length).split("e");
  const [whole, fraction = ""] = base.split(".");
  const digits = whole + fraction;
  const point = whole.length + Number(exponent);
  if (point <= 0) return `${sign}0.${"0".repeat(-point)}${digits}`;
  if (point >= digits.length) return `${sign}${digits}${"0".repeat(point - digits.length)}`;
  return `${sign}${digits.slice(0, point)}.${digits.slice(point)}`;
}

function clamp01(expression: string): string {
  return `Math.max(0, Math.min(1, ${expression}))`;
}

function slide(offset: string, extent: number, progress: string): string {
  return offset === "0" ? `(1 - ${progress}) * ${num(extent)}` : `${offset} + (1 - ${progress}) * (${num(extent)} - ${offset})`;
}

function slideBack(offset: string, extent: string, progress: string): string {
  return offset === "0" ? `-(1 - ${progress}) * ${extent}` : `${offset} - (1 - ${progress}) * (${offset} + ${extent})`;
}

function literal(expression: string): string {
  const bare = /^[-.\d]/.test(expression);
  return bare ? expression : `\${${expression}}`;
}

function shapeTag(shape: StudioShape): string {
  return shape === "rect" ? "Rect" : shape === "ellipse" ? "Ellipse" : shape === "triangle" ? "Triangle" : shape === "star" ? "Star" : shape === "line" ? "Line" : "Arrow";
}

function strokeLine(layer: StudioLayer): { color: string; width: number } {
  const box = layer.box as StudioBoxStyle;
  const color = box.stroke ?? solidFill(box.fill) ?? LINE_COLOR;
  const width = box.stroke !== null && box.strokeWidth > 0 ? box.strokeWidth : LINE_WIDTH;
  return { color, width };
}

export function gradientCss(gradient: StudioGradient): string {
  const stops = gradient.stops.map((stop) => `${stop.color} ${num(Math.fround(stop.at) * 100)}%`).join(", ");
  return `linear-gradient(${num(gradient.angle)}deg, ${stops})`;
}

function effectiveRadius(layer: StudioLayer): number {
  const radius = layer.box?.radius;
  return radius === null || radius === undefined ? 0 : Math.min(radius, layer.width / 2, layer.height / 2);
}

function shadowCss(shadow: StudioShadow): string {
  return `${num(shadow.x)}px ${num(shadow.y)}px ${num(shadow.blur)}px ${shadow.color}`;
}

function componentNames(layers: readonly StudioLayer[]): string[] {
  const names: string[] = [];
  for (const layer of layers) {
    const stem = layer.name.replace(/[^a-zA-Z0-9]/gu, "_").replace(/_+$/, "") || "Unnamed";
    let name = `Layer_${stem}`;
    for (let suffix = 2; names.includes(name); suffix += 1) name = `Layer_${stem}_${suffix}`;
    names.push(name);
  }
  return names;
}

function textJsx(layer: StudioLayer): string {
  const text = layer.text as StudioTextStyle;
  const props: string[] = [];
  // why: the painter lays a text out at its max width inside the layer's own box and transforms that box.
  if (layer.kind === "text" && text.maxWidth !== null) props.push(`width: ${num(Math.min(layer.width, text.maxWidth))}`);
  props.push(`fontSize: ${num(text.fontSize)}`, `fontFamily: ${JSON.stringify(text.fontFamily)}`, `fontWeight: ${text.fontWeight}`);
  if (text.fontStyle !== "normal") props.push(`fontStyle: "${text.fontStyle}"`);
  if (text.textTransform !== "none") props.push(`textTransform: "${text.textTransform}"`);
  if (text.textDecoration !== "none") props.push(`textDecorationLine: "${text.textDecoration}"`);
  if (text.letterSpacing !== 0) props.push(`letterSpacing: ${num(text.letterSpacing)}`);
  // why: nsh reads a numeric lineHeight as points (nsh-core's line_height_numbers_are_points); f32 operands, as Rust multiplies them.
  props.push(`lineHeight: ${num(Math.fround(text.fontSize) * Math.fround(text.lineHeight))}`);
  props.push(`textAlign: "${text.align}"`);
  props.push(`color: "${text.color}"`);
  if (layer.shadow !== null && layer.kind === "text") props.push(`textShadow: "${shadowCss(layer.shadow)}"`);
  return `<Text style={{ ${props.join(", ")} }}>{${JSON.stringify(text.text)}}</Text>`;
}

function shapeJsx(layer: StudioLayer, imports: Set<string>): string {
  const shape = layer.shape ?? "rect";
  imports.add(shapeTag(shape));
  const box = layer.box as StudioBoxStyle;
  const strokeShape = shape === "line" || shape === "arrow";
  const fill = strokeShape ? "none" : (solidFill(box.fill) ?? "none");
  const stroke = strokeShape ? strokeLine(layer).color : box.stroke ?? "none";
  const strokeWidth = strokeShape ? strokeLine(layer).width : box.stroke !== null ? box.strokeWidth : 0;
  const halfW = num(layer.width / 2);
  const halfH = num(layer.height / 2);
  const fullW = num(layer.width);
  const fullH = num(layer.height);
  let props: string[];
  switch (shape) {
    case "ellipse":
      props = [`cx={${halfW}} cy={${halfH}} radiusX={${halfW}} radiusY={${halfH}}`];
      break;
    case "star": {
      const outer = Math.min(layer.width, layer.height) / 2;
      props = [`cx={${halfW}} cy={${halfH}} outerRadius={${num(outer)}} innerRadius={${num(Math.fround(outer) * Math.fround(layer.starInner))}}`, `points={${layer.starPoints}}`];
      break;
    }
    case "line":
    case "arrow":
      props = [`from={[0, ${halfH}]} to={[${fullW}, ${halfH}]}`];
      break;
    default:
      props = [`x={0} y={0} width={${fullW}} height={${fullH}}`];
  }
  if (shape === "arrow") props.push(`headLength={${num(layer.headLength)}} headAngle={${num(layer.headAngle)}}`);
  props.unshift(`fill="${fill}"`);
  if (strokeWidth > 0) props.push(`stroke="${stroke}"`, `strokeWidth={${num(strokeWidth)}}`);
  else props.push('stroke="none"');
  if (strokeShape) props.push('cap="round"');
  if (shape === "arrow") props.push('join="round"');
  if (layer.shadow !== null) props.push(`style={{ filter: "drop-shadow(${shadowCss(layer.shadow)})" }}`);
  return `<${shapeTag(shape)} ${props.join(" ")} />`;
}

function imageJsx(layer: StudioLayer): string {
  const box = layer.box as StudioBoxStyle;
  const border = box.stroke !== null && box.strokeWidth > 0 ? box.strokeWidth : 0;
  const style = ["width: \"100%\"", "height: \"100%\"", `objectFit: "${layer.fit}"`];
  if (box.radius !== null) style.push(`borderRadius: ${num(Math.max(effectiveRadius(layer) - border, 0))}`);
  return `<Img src=${JSON.stringify(`asset:/${layer.src ?? ""}`)} style={{ ${style.join(", ")} }} />`;
}

type TsxClip = { kind: "wipe"; expression: string } | { kind: "iris"; name: string };
type Offset = { constant: number; terms: [plus: boolean, term: string][] };

const offset = (constant: number, ...terms: [plus: boolean, term: string][]): Offset => ({ constant, terms });
const sum = (a: Offset, b: Offset): Offset => ({ constant: a.constant + b.constant, terms: [...a.terms, ...b.terms] });

function placed(origin: Offset): string {
  let out = origin.constant === 0 && origin.terms.length > 0 ? "" : num(origin.constant);
  origin.terms.forEach(([plus, term], index) => {
    out += index > 0 || origin.constant !== 0 ? (plus ? " + " : " - ") : plus ? "" : "-";
    out += term;
  });
  return out;
}

function boxProps(layer: StudioLayer): string[] {
  const props: string[] = [];
  const styled = layer.box as StudioBoxStyle | null;
  const labelled = layer.kind === "badge" && layer.text !== null && layer.text.text !== "";
  if (styled !== null) {
    const border = styled.stroke !== null && styled.strokeWidth > 0 ? [`borderWidth: ${num(styled.strokeWidth)}`, `borderColor: "${styled.stroke}"`] : [];
    if ((layer.kind === "shape" && layer.shape === "rect") || labelled) {
      if (typeof styled.fill === "string") props.push(`backgroundColor: "${styled.fill}"`);
      else if (styled.fill !== null) props.push(`backgroundImage: "${gradientCss(styled.fill)}"`);
      if (styled.radius !== null) props.push(`borderRadius: ${num(effectiveRadius(layer))}`);
      props.push(...border);
      if (layer.shadow !== null) props.push(`boxShadow: "${shadowCss(layer.shadow)}"`);
      if (layer.backdropBlur > 0) props.push(`backdropFilter: "blur(${num(layer.backdropBlur * CSS_BLUR_RADIUS_PER_SIGMA)}px)"`);
    }
    if (labelled) {
      props.push(`padding: ${num(layer.padding ?? 0)}`);
      if (layer.text?.maxWidth != null) props.push(`maxWidth: ${num(layer.text.maxWidth)}`);
    }
    if (layer.kind === "image") {
      props.push('overflow: "hidden"');
      if (styled.radius !== null) props.push(`borderRadius: ${num(effectiveRadius(layer))}`);
      props.push(...border);
      if (layer.shadow !== null) props.push(`boxShadow: "${shadowCss(layer.shadow)}"`);
    }
  }
  if (layer.kind !== "shape") props.push('justifyContent: "center"');
  return props;
}

function viewJsx(indent: string, props: string[], children: string[] | null): string {
  let out = `<View\n${indent}  style={{\n`;
  for (const prop of props) out += `${indent}    ${prop},\n`;
  out += `${indent}  }}\n${indent}`;
  if (children === null) return `${out}/>`;
  out += ">\n";
  for (const child of children) out += `${indent}  ${child}\n`;
  return `${out}${indent}</View>`;
}

function layerJsx(layer: StudioLayer, indent: string, frame: string[], clips: TsxClip[], imports: Set<string>, width: number, height: number): string {
  const props = boxProps(layer);
  const rect = layer.kind === "shape" && layer.shape === "rect";
  const children = layer.kind === "shape" ? (rect ? [] : [shapeJsx(layer, imports)]) : layer.kind === "image" ? [imageJsx(layer)] : [textJsx(layer)];
  let out = `${indent}<View\n${indent}  style={{\n`;
  for (const prop of clips.length === 0 ? [...frame, ...props] : frame) out += `${indent}    ${prop},\n`;
  out += `${indent}  }}\n${indent}`;
  if (children.length === 0 && clips.length === 0) return `${out}/>\n`;
  out += ">\n";
  let origin = [offset(0), offset(0)];
  let level = indent;
  for (const clip of clips) {
    const inner = `${level}  `;
    if (clip.kind === "wipe") {
      out += `${inner}<View style={{ position: "absolute", left: ${placed(origin[0])}, top: ${placed(origin[1])}, width: ${num(width)}, height: ${num(height)}, clipPath: ${clip.expression} }}>\n`;
      origin = [offset(0), offset(0)];
    } else {
      const call = `${clip.name}()`;
      const back = offset(0, [false, call]);
      const left = sum(sum(origin[0], offset(width / 2)), back);
      const top = sum(sum(origin[1], offset(height / 2)), back);
      out += `${inner}<View style={{ position: "absolute", left: ${placed(left)}, top: ${placed(top)}, borderRadius: ${call}, width: ${call} * 2, height: ${call} * 2, overflow: "hidden" }}>\n`;
      origin = [offset(-(width / 2), [true, call]), offset(-(height / 2), [true, call])];
    }
    level = `${inner}  `;
  }
  const inner = `${level}  `;
  if (clips.length === 0) {
    for (const child of children) out += `${inner}${child}\n`;
  } else {
    const content = ['position: "absolute"', `left: ${placed(origin[0])}`, `top: ${placed(origin[1])}`, `width: ${num(width)}`, `height: ${num(height)}`, ...props];
    out += `${inner}<View\n${inner}  style={{`;
    if (content.length === 0) out += "}}\n";
    else {
      out += "\n";
      for (const prop of content) out += `${inner}    ${prop},\n`;
      out += `${inner}  }}\n`;
    }
    if (children.length === 0) out += `${inner}/>\n`;
    else {
      out += `${inner}>\n`;
      for (const child of children) out += `${inner}  ${child}\n`;
      out += `${inner}</View>\n`;
    }
    for (let depth = clips.length; depth > 0; depth -= 1) {
      level = level.slice(2);
      out += `${level}</View>\n`;
    }
  }
  return `${out}${indent}</View>\n`;
}

// why: only the painter measures a badge, so the copied TSX grows its plate by layout inside the frame view and clips with the stage's formula from the stored halves.
function badgeJsx(layer: StudioLayer, indent: string, frame: string[], innerClip: string | null): string {
  const inner = `${indent}  `;
  const deep = innerClip === null ? inner : `${inner}  `;
  const plate = viewJsx(deep, [`minWidth: ${num(layer.width)}`, `minHeight: ${num(layer.height)}`, ...boxProps(layer)], [textJsx(layer)]);
  const cover = 'position: "absolute", left: 0, top: 0, width: "100%", height: "100%"';
  const child = innerClip === null ? plate : `<View style={{ ${cover}, clipPath: ${innerClip} }}>\n${deep}${plate}\n${inner}</View>`;
  return `${indent}${viewJsx(indent, frame, [child])}\n`;
}

function layerComponent(layer: StudioLayer, name: string, width: number, height: number, imports: Set<string>): string {
  const badge = layer.kind === "badge";
  const consts: string[] = [];
  let needsFrame = false;
  const value = (prop: KeyframeProp, fallback: number): string => {
    const frames = layer.keyframes[prop];
    if (frames === undefined || frames.length === 0) return num(fallback);
    needsFrame = true;
    for (const item of ["keyframes", "useCurrentFrame", "Easing"]) imports.add(item);
    const list = frames.map((keyframe) => `{ at: ${keyframe.frame}, value: ${num(keyframe.value)}${keyframe.easing === "linear" ? "" : `, easing: EASE.${keyframe.easing}`} }`).join(", ");
    consts.push(`  const ${prop}At = keyframes([${list}]);\n`);
    return `${prop}At(frame())`;
  };
  const progress = (transition: StudioTransition, out: boolean): string => {
    const window = Math.min(transition.duration, layer.duration);
    const start = out ? layer.duration - window : 0;
    const label = out ? "leave" : "enter";
    needsFrame = true;
    for (const item of ["interpolate", "Easing", "useCurrentFrame"]) imports.add(item);
    const eased = `{ easing: EASE.${transition.easing}, extrapolateLeft: "clamp", extrapolateRight: "clamp" }`;
    consts.push(`  const ${label} = () => ${out ? "1 - " : ""}interpolate(frame(), [${start}, ${start + window}], [0, 1], ${eased});\n`);
    return `${label}()`;
  };
  let left = value("x", layer.x);
  let top = value("y", layer.y);
  const scale = value("scale", layer.scale);
  const rotation = value("rotation", layer.rotation);
  const opacity = value("opacity", layer.opacity);
  const factors: string[] = [];
  const scales: string[] = [];
  const blurs: string[] = [];
  const clips: TsxClip[] = [];
  let clipIn: string | null = null;
  let clipOut: string | null = null;
  const clip = (out: boolean, text: string): void => {
    if (out) clipOut = text;
    else clipIn = text;
  };
  for (const [transition, out] of [[layer.transitionIn, false], [layer.transitionOut, true]] as const) {
    if (transition === null) continue;
    const p = progress(transition, out);
    switch (transition.kind) {
      case "fade":
        factors.push(p);
        break;
      case "slideUp":
        top = slide(top, height, p);
        factors.push(clamp01(`2 * ${p}`));
        break;
      case "slideDown":
        top = slideBack(top, num(layer.height), p);
        factors.push(clamp01(`2 * ${p}`));
        break;
      case "slideLeft":
        left = slide(left, width, p);
        factors.push(clamp01(`2 * ${p}`));
        break;
      case "slideRight":
        left = slideBack(left, num(layer.width), p);
        factors.push(clamp01(`2 * ${p}`));
        break;
      case "scalePop": {
        const pop = `pop${out ? "Leave" : "Enter"}`;
        consts.push(`  const ${pop} = () => 1 + 2.70158 * Math.pow(${p} - 1, 3) + 1.70158 * Math.pow(${p} - 1, 2);\n`);
        scales.push(`${pop}()`);
        factors.push(clamp01(`2.5 * ${p}`));
        break;
      }
      case "blur":
        blurs.push(`(1 - ${p}) * ${num(BLUR_SIGMA * CSS_BLUR_RADIUS_PER_SIGMA)}`);
        factors.push(clamp01(`1.5 * ${p}`));
        break;
      case "wipe":
        if (badge) clip(out, "`inset(0 ${(1 - " + p + ") * 100}% 0 0)`");
        else clips.push({ kind: "wipe", expression: "`inset(0 ${(1 - " + p + ") * 100}% 0 0)`" });
        break;
      case "circleIris": {
        const iris = `iris${out ? "Leave" : "Enter"}`;
        const halfW = num(layer.width / 2);
        const halfH = num(layer.height / 2);
        consts.push(`  const ${iris} = () => ${p} * Math.hypot(${halfW}, ${halfH});\n`);
        if (!badge) {
          clips.push({ kind: "iris", name: iris });
          break;
        }
        const smaller = halfW === halfH ? halfW : `Math.min(${halfW}, ${halfH})`;
        consts.push(`  const ${iris}Round = () => { const r = ${iris}(); const m = ${smaller}; return Math.max(0, r <= m ? r : (m * (Math.hypot(${halfW}, ${halfH}) - r)) / (Math.hypot(${halfW}, ${halfH}) - m)); };\n`);
        const inset = (half: string): string => `${half} - Math.min(${half}, ${iris}())`;
        clip(out, "`inset(${" + inset(halfH) + "}px ${" + inset(halfW) + "}px ${" + inset(halfH) + "}px ${" + inset(halfW) + "}px round ${" + iris + "Round()}px)`");
        break;
      }
    }
  }
  const box = badge ? [] : [`width: ${num(layer.width)}`, `height: ${num(layer.height)}`];
  const style = ["position: \"absolute\"", ...(layer.visible ? [] : ["display: \"none\""]), `left: ${left}`, `top: ${top}`, ...box];
  const opacityParts: string[] = [];
  if (opacity !== "1" || factors.length === 0) opacityParts.push(opacity);
  opacityParts.push(...factors);
  if (opacityParts.some((part) => part !== "1")) style.push(`opacity: ${opacityParts.join(" * ")}`);
  const rotate = rotation !== "0" ? [`rotate(${literal(rotation)}deg)`] : [];
  const scaleFactor = scales.length === 0 ? "" : ` * ${scales.join(" * ")}`;
  const scaled = scale !== "1" || scales.length > 0 ? [`scale(${literal(`${scale}${scaleFactor}`)})`] : [];
  const transform = [...rotate, ...scaled];
  if (transform.length > 0) style.push(`transform: \`${transform.join(" ")}\``);
  const blurTerms = [...(layer.blur > 0 ? [num(layer.blur * CSS_BLUR_RADIUS_PER_SIGMA)] : []), ...blurs];
  if (blurTerms.length > 0) {
    style.push(blurTerms.every((term) => !term.includes("(")) ? `filter: "blur(${blurTerms.join(" + ")}px)"` : `filter: \`blur(\${${blurTerms.join(" + ")}}px)\``);
  }
  if (layer.blend !== "normal") style.push(`mixBlendMode: "${layer.blend}"`);
  let out = `function ${name}() {\n`;
  if (needsFrame) out += "  const frame = useCurrentFrame();\n";
  out += consts.join("");
  out += "  return (\n";
  if (badge) {
    const outer = clipIn ?? clipOut;
    if (outer !== null) style.push(`clipPath: ${outer}`);
    out += badgeJsx(layer, TSX_INDENT, style, clipIn !== null ? clipOut : null);
  } else {
    out += layerJsx(layer, TSX_INDENT, style, clips, imports, layer.width, layer.height);
  }
  out += "  );\n}\n\n";
  return out;
}

export const EMPTY_OVERLAY_TSX = "export function StudioOverlay() {\n  return null;\n}\n";

export function exportStudioTsx(state: StudioState, compName?: string): string {
  const comp = compName === undefined ? activeComp(state) : (state.comps.find((item) => item.id === compName) ?? null);
  const doc = comp === null ? EMPTY_DOCUMENT : (state.documents[comp.id] ?? EMPTY_DOCUMENT);
  const layers = doc.layers;
  if (layers.length === 0) return EMPTY_OVERLAY_TSX;
  const width = comp?.width ?? 0;
  const height = comp?.height ?? 0;
  const imports = new Set<string>();
  const names = componentNames(layers);
  const usesText = layers.some((layer) => layer.kind === "text" || layer.kind === "badge");
  const usesImage = layers.some((layer) => layer.kind === "image");
  let body = "";
  layers.forEach((layer, index) => {
    body += layerComponent(layer, names[index], width, height, imports);
  });
  const motion = ["AbsoluteFill", "Sequence", ...(usesImage ? ["Img"] : []), ...[...imports].sort()];
  let out = `import { ${usesText ? "Text, View" : "View"} } from "nsh";\n`;
  out += `import { ${motion.join(", ")} } from "nsh-motion";\n`;
  if (imports.has("Easing")) {
    out += "\nconst EASE = {\n  linear: Easing.linear,\n  easeIn: Easing.in(Easing.cubic),\n  easeOut: Easing.out(Easing.cubic),\n  easeInOut: Easing.inOut(Easing.cubic),\n  spring: (t: number) => 1 - Math.exp(-6 * t) * Math.cos(2.5 * Math.PI * t),\n};\n";
  }
  out += "\n";
  out += body;
  out += "export function StudioOverlay() {\n  return (\n    <AbsoluteFill>\n";
  layers.forEach((layer, index) => {
    out += `      <Sequence from={${layer.from}} durationInFrames={${layer.duration}} name={${JSON.stringify(layer.name)}}>\n        <${names[index]} />\n      </Sequence>\n`;
  });
  out += "    </AbsoluteFill>\n  );\n}\n";
  return out;
}
