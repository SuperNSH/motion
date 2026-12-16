"use strict";

const MAX_FRAME_SCALE = 1;
const SCALE_STEPS = [0.25, 0.5, 0.75, 1];
const ZOOM_LEVELS = { "0.5": 0.5, "1": 1, "2": 2 };
const LABEL_WIDTH = 246;
const TRACK_PADDING = 40;
const TICK_STEPS = [1, 2, 5, 10, 15, 30, 60, 90, 150, 300, 600, 900, 1800, 3600];
const MIN_TICK_PX = 72;
const MAX_PX_PER_FRAME = 60;
const MIN_PX_PER_FRAME = 0.1;
const ZOOM_STEP = 1.5;
const GAP_MS = 1000;
const SUPERSEDED_MS = 50;
const UNAVAILABLE_MS = 100;
const UNAVAILABLE_BANNER_MS = 3000;
const FAILED_MS = 500;
const PREFETCH_AHEAD = 6;
const PREFETCH_IDLE = 2;
const FRAME_CACHE_LIMIT = 90;
const PROPS_DEBOUNCE_MS = 220;
const STATE_POLL_MS = 2000;
const SPINNER_MS = 150;
const KIND_LABELS = { sequence: "SEQ", audio: "SND", video: "VID" };
const MAX_URL_PROPS = 4096;
const WAVEFORM_BUCKETS = 1200;
const FILMSTRIP_FRAMES = 12;
const FILMSTRIP_SCALE = 0.15;
const FILMSTRIP_RETRY_MS = 250;
const RENDER_POLL_MS = 400;
const CHECK_POLL_MS = 500;
const JSON_HEADERS = { "Content-Type": "application/json" };
const RENDER_EXTENSIONS = { h264: "mp4", hevc: "mp4", prores4444: "mov", gif: "gif", webp: "webp" };
const DRAG_SLOP = 4;
const SNAP_PX = 6;
const PAN_MARGIN = 80;
const INLINE_DOCUMENT_KEYS = ["Z", "Y", "S", "E", "D"];
const MAX_SHUTTLE = 8;
const TRANSITION_LABELS = { fade: "Fade", slideUp: "Slide Up", slideDown: "Slide Down", slideLeft: "Slide Left", slideRight: "Slide Right", scalePop: "Scale Pop", blur: "Blur", wipe: "Wipe", circleIris: "Circle Iris" };
const EASINGS = ["linear", "easeIn", "easeOut", "easeInOut", "spring"];
const ANIMATED_PROPS = ["x", "y", "scale", "rotation", "opacity"];
const KEYFRAME_COLORS = { x: "var(--kf-x)", y: "var(--kf-y)", scale: "var(--kf-scale)", rotation: "var(--kf-rotation)", opacity: "var(--kf-opacity)" };
const BUNDLED_FAMILIES = ["Inter", "Space Grotesk", "Newsreader", "Oswald", "JetBrains Mono"];
const GRID_SIZES = [24, 48, 96];
const IS_MAC = /Mac|iPhone|iPad|iPod/.test(navigator.platform || "");
const MOD = IS_MAC ? "⌘" : "Ctrl";
const HOTKEYS = [
  { title: "Tools", rows: [["V", "Select"], ["T", "Text"], ["R", "Shape"], ["H", "Hand"], ["C", "Razor"], ["Y", "Inspect: click the frame to select a composition layer"]] },
  { title: "Transport", rows: [["Space", "Play or pause"], ["J K L", "Shuttle reverse, pause, forward. Press again to double the speed"], [", .", "Previous and next frame"], ["< >", "Jump one second back and forward"], ["Home End", "First and last frame"]] },
  { title: "Arrows", rows: [["← → ↑ ↓", "With a Studio layer selected: nudge 1 px. Otherwise step 1 frame"], ["Shift + arrows", "Nudge 10 px, or step 10 frames"], ["Alt + arrows", "Nudge 1 px whatever the focus"], ["Alt+Shift+↑ ↓", "Nudge 10 px (Alt+Shift+← → steps keyframes)"]] },
  { title: "Marks", rows: [["I O", "Mark in and mark out at the playhead"], ["Shift+I Shift+O", "Go to the in point, to the out point"], ["\\", "Clear the marks"], ["Alt+\\", "Loop the range"]] },
  { title: "Markers", rows: [["M", "Add a marker at the playhead, or remove the one under it"], ["Shift+M Alt+M", "Next and previous marker"], ["double-click", "Label a marker. Drag it to move; right-click or Alt+click to delete"]] },
  { title: "Sound", rows: [["U", "Mute the sound"]] },
  { title: "View", rows: [["B G", "Checkerboard and safe areas"], ["Shift+G", "Pixel grid"], ["N", "Snap to the grid, the centre, the safe margins and siblings"], ["F", "Full screen"], ["Space", "Hold Space and drag to pan the canvas"], ["Shift+0 Shift+1 Shift+2", "Fit the canvas, 100 %, 200 %"], ["Ctrl/Cmd + wheel", "Zoom the canvas around the pointer"], ["pinch", "Zoom the canvas on a trackpad or touchscreen"]] },
  { title: "Timeline zoom", rows: [["+ - 0", "Zoom the timeline in, out, or to fit"], ["Ctrl/Cmd + wheel", "Zoom the timeline around the pointer"]] },
  { title: "Selection", rows: [["click Shift+click", "Select a layer; add or remove one from the selection"], ["drag", "Marquee on the canvas or the timeline (Shift adds to the selection)"], ["Ctrl/Cmd+A", "Select every Studio layer"], ["Shift+Ctrl/Cmd+A", "Select none"], ["Esc", "Clear the selection, close popovers, leave the current mode"]] },
  { title: "Arrange", rows: [["] [", "Bring forward, send backward"], ["Shift+] Shift+[", "Bring to front, send to back"]] },
  { title: "Edit", rows: [["Ctrl/Cmd+C X V", "Copy, cut, paste (16 px down and right)"], ["Ctrl/Cmd+D", "Duplicate"], ["Ctrl/Cmd+Z Shift+Ctrl/Cmd+Z Ctrl+Y", "Undo, redo, redo"], ["S", "Split the selected Studio layers at the playhead"], ["Ctrl/Cmd+S", "Save the Studio layers to the sidecar"], ["Ctrl/Cmd+E", "Open the render dialog"], ["Enter", "Edit the text of a text or badge layer"], ["Delete Backspace", "Delete the selection, or the active keyframe"]] },
  { title: "Align (2 or more layers)", rows: [["Ctrl/Cmd+Shift+arrows", "Align left, right, top, bottom"], ["Ctrl/Cmd+Shift+X Y", "Centre horizontally, vertically"], ["Ctrl/Cmd+Shift+H V", "Distribute horizontally, vertically"]] },
  { title: "Keyframes", rows: [["Alt+Shift+← →", "Previous and next keyframe of the primary layer"], ["click drag", "Activate a diamond; drag it to move"], ["Delete Esc", "Delete the active keyframe; clear the active diamond"]] },
  { title: "Help", rows: [["?", "Show or hide this list"]] },
];
const ICONS = {
  select: { d: "M3 2l10 7-4.5.6L6 14z", fill: true },
  text: { d: "M3 3h10v2.5h-3.75V13h-2.5V5.5H3z", fill: true },
  badge: { d: "M4.5 4.5h7a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2z", fill: true },
  shape: "M2.5 2.5h11v11h-11z",
  hand: "M5 8V3.5a1 1 0 0 1 2 0V7m0-3.5a1 1 0 0 1 2 0V7m0-2.5a1 1 0 0 1 2 0V8m0-1a1 1 0 0 1 2 0v3c0 3-2 4.5-4.5 4.5S4.5 13 3.5 11L2.3 8.6a 1 1 0 0 1 1.7-1L5 9.5",
  razor: "M4 3.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zm0 5a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM6 6.8l7 5.4M6 9.2l7-5.4",
  undo: "M3 6h7a3.5 3.5 0 0 1 0 7H6M3 6l3-3M3 6l3 3",
  redo: "M13 6H6a3.5 3.5 0 0 0 0 7h4M13 6l-3-3M13 6l-3 3",
  grid: "M2.5 5.5h11M2.5 10.5h11M5.5 2.5v11M10.5 2.5v11",
  safe: "M2 2.5h12v11H2z",
  duplicate: "M5.5 5.5h8v8h-8zM10.5 3.5h-7a1 1 0 0 0-1 1v7",
  delete: "M2.5 4.5h11M6 4.5V3h4v1.5M4 4.5l.7 9h6.6l.7-9M6.5 7v4.5M9.5 7v4.5",
  eye: "M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3",
  "eye-off": "M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 6.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3M2.5 13.5l11-11",
  lock: "M3.5 7h9v6.5h-9zM5.5 7V5a2.5 2.5 0 0 1 5 0v2",
  unlock: "M3.5 7h9v6.5h-9zM5.5 7V5a2.5 2.5 0 0 1 4.9-.7",
  keyframe: "M8 3 13 8 8 13 3 8z",
  transition: "M8 2.5 13.5 13.5h-11z",
  check: "M3 8.5 6.5 12 13 4.5",
  copy: "M5.5 5.5h8v8h-8zM10.5 3.5h-7a1 1 0 0 0-1 1v7",
  cut: "M6 4.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0zM14 4.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0zM7.5 7.5 13 13.5M8.5 7.5 3 13.5",
  paste: "M6 2.5h4v2H6zM4.5 4h-1v10h9V4h-1M6 8h4M6 10.5h4",
  "align-left": "M2 2.5v11M5 5h7v6H5z",
  "align-right": "M14 2.5v11M4 5h7v6H4z",
  "align-top": "M2.5 2h11M5 5h6v7H5z",
  "align-bottom": "M2.5 14h11M5 4h6v7H5z",
  "align-center-h": "M8 2v12M3 5h10v6H3z",
  "align-center-v": "M2 8h12M5 3h6v10H5z",
  "distribute-h": "M2 3v10M14 3v10M5.5 6h5v4h-5z",
  "distribute-v": "M3 2h10M3 14h10M6 5.5h4v5H6z",
  forward: "M3 11h6v2.5H3zM6 6.5h6V9H6zM9 2h6v2.5H9z",
  backward: "M3 11h6v2.5H3zM6 6.5h6V9H6zM9 2h6v2.5H9z",
  front: "M2.5 10.5h11v3h-11zM5 5.5h8v3H5z",
  back: "M2.5 2.5h11v3h-11zM5 8.5h8v3H5z",
  marker: "M4 2.5h8L8 9zM8 9v5",
  plus: "M8 3v10M3 8h10",
  close: "M3.5 3.5l9 9M12.5 3.5l-9 9",
  image: "M2.5 3.5h11v9h-11zM2.5 10.5l3.5-3 3 2.5 2-1.5 2.5 2",
  fullscreen: "M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10",
};

function $(id) { return document.getElementById(id); }
function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}
function button(className, text, title) {
  const node = element("button", className, text);
  node.type = "button";
  if (title) node.title = title;
  return node;
}
function iconButton(className, iconName, title) {
  const node = button(className, "", title);
  node.appendChild(svgIcon(iconName));
  return node;
}
function svgIcon(name, size = 16) {
  const ns = "http://www.w3.org/2000/svg";
  const spec = ICONS[name];
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.5");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  const path = document.createElementNS(ns, "path");
  path.setAttribute("d", typeof spec === "string" ? spec : spec.d);
  if (typeof spec === "object" && spec.fill) path.setAttribute("fill", "currentColor");
  svg.appendChild(path);
  return svg;
}
function clamp(value, low, high) { return Math.min(high, Math.max(low, value)); }
function pad(value) { return value < 10 ? "0" + value : "" + value; }
function sameJson(a, b) { return JSON.stringify(a) === JSON.stringify(b); }
function copyObject(value) { return JSON.parse(JSON.stringify(value)); }
function schemaDefaults(composition) {
  const out = {};
  const fields = composition && composition.schema && composition.schema.fields ? composition.schema.fields : {};
  Object.keys(fields).forEach((key) => {
    if (Object.prototype.hasOwnProperty.call(fields[key], "default")) out[key] = copyObject(fields[key].default);
  });
  return out;
}
function merged(base, overrides) {
  const out = copyObject(base || {});
  const keys = Object.keys(overrides || {});
  for (let i = 0; i < keys.length; i++) out[keys[i]] = overrides[keys[i]];
  return out;
}
function shellQuote(text) { return "'" + String(text).split("'").join("'\\''") + "'"; }
function isPrimitive(value) { return value === null || typeof value !== "object"; }
function storedFlag(key, fallback) {
  try {
    const value = sessionStorage.getItem(key);
    return value === null ? fallback : value === "1";
  } catch (error) {
    return fallback;
  }
}
function storeFlag(key, value) {
  try { sessionStorage.setItem(key, value ? "1" : "0"); } catch (error) {}
}
function storedValue(key, fallback) {
  try {
    const value = sessionStorage.getItem(key);
    return value === null ? fallback : value;
  } catch (error) {
    return fallback;
  }
}
function storeValue(key, value) {
  try { sessionStorage.setItem(key, String(value)); } catch (error) {}
}

function frameAt(startFrame, elapsedMs, fps, rate) { return startFrame + Math.floor((elapsedMs * fps * rate) / 1000); }
function mod(value, length) { return ((value % length) + length) % length; }
function playbackFrame(startFrame, elapsedMs, fps, rate, range, loop) {
  const length = range.last - range.first + 1;
  if (!(length >= 1)) return { frame: range.first, playing: false };
  const raw = frameAt(startFrame, elapsedMs, fps, rate);
  if (loop) return { frame: range.first + mod(raw - range.first, length), playing: true };
  if (rate < 0) {
    if (raw < range.first) return { frame: range.first, playing: false };
    return { frame: raw, playing: true };
  }
  if (raw > range.last) return { frame: range.last, playing: false };
  return { frame: Math.max(range.first, raw), playing: true };
}
function clampFrame(frame, duration) {
  const last = Math.floor(duration) - 1;
  if (!(last >= 0) || Number.isNaN(frame)) return 0;
  return Math.min(last, Math.max(0, Math.round(frame)));
}
function playRange(inPoint, outPoint, duration) {
  const first = inPoint === null ? 0 : clampFrame(inPoint, duration);
  const last = outPoint === null ? clampFrame(Infinity, duration) : clampFrame(outPoint, duration);
  return { first, last: Math.max(first, last) };
}
function timecode(frame, fps, mode) {
  const rate = Math.max(1, Math.round(fps));
  const count = Math.max(0, Math.floor(frame));
  if (mode === "frames") return String(count);
  if (mode === "ms") {
    const total = Math.round((count / fps) * 1000);
    return pad(Math.floor(total / 3600000)) + ":" + pad(Math.floor(total / 60000) % 60) + ":" + pad(Math.floor(total / 1000) % 60) + "." + String(total % 1000).padStart(3, "0");
  }
  const seconds = Math.floor(count / rate);
  return pad(Math.floor(seconds / 3600)) + ":" + pad(Math.floor(seconds / 60) % 60) + ":" + pad(seconds % 60) + ":" + pad(count % rate);
}
function quantizeScale(value) {
  for (let i = 0; i < SCALE_STEPS.length; i++) {
    if (SCALE_STEPS[i] >= value - 1e-9) return SCALE_STEPS[i];
  }
  return MAX_FRAME_SCALE;
}
function niceStep(span) {
  if (span >= 100) return 1;
  if (span >= 10) return 0.1;
  return 0.01;
}
function humanize(name) {
  const spaced = name.replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[_-]+/g, " ");
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}

const app = {
  version: null, entry: "", compositions: [], selected: null, stateError: null, fonts: BUNDLED_FAMILIES.slice(),
  serverProps: {}, defaults: {}, values: {}, pendingProps: null, propsTimer: null, propsRequest: null,
  formKey: null, tracks: [], timelineKey: null, tracksHasSound: false, waveform: null, waveformKey: null, waves: [],
  picking: false, layersKey: null, layersTree: null, layersRequest: null, selectedNode: null, pendingNodeName: null,
  renderTimer: null, renderFor: null, renderStatus: null, projectRoot: null, renderFocus: null, renderCrf: null, propsSource: null, propsSourceShown: false,
  filmstrip: false, thumbs: {}, thumbsKey: null, thumbQueue: [], thumbLoading: false, thumbNodes: {},
  frame: 0, playing: false, loop: false, rate: 1, inPoint: null, outPoint: null,
  zoom: "fit", pan: { x: 0, y: 0 }, checker: false, guides: false, snap: true, grid: false, gridSize: 24, muted: false, volume: 1,
  pxPerFrame: null, playhead: null, shade: null,
  frameError: null, shownKey: null, flights: [], frameCache: new Map(), epoch: 0, retryAt: 0, retryTimer: null, unavailableSince: 0,
  hideLayer: null, fontFaces: {},
  audioKey: null, soundOk: true, anchorFrame: 0, anchorTime: 0, lastTick: 0, schedule: 0,
  console: [], consoleSeenTexts: new Set(), consoleOpen: false, consoleCleared: 0, consoleFilter: "", consoleKey: null, clientConsole: [],
  tab: "edit", pickerKey: null, timecodeMode: "tc",
  urlProps: null, urlFrame: null, urlComposition: null, scrubbing: null, statusTimer: null, stickyStatus: false, qaRegion: null,
  tool: "select", spaceHeld: false, spaceArmed: false, spaceDragged: false, point: null, tsxCollapsed: false, dockHeight: null,
  backdropOk: null, propsError: null, helpFocus: null
};

function current() {
  for (let i = 0; i < app.compositions.length; i++) {
    if (app.compositions[i].id === app.selected) return app.compositions[i];
  }
  return app.compositions[0] || null;
}
function duration() { const c = current(); return c ? c.durationInFrames : 0; }
function fps() { const c = current(); return c ? c.fps : 30; }
function span() { return playRange(app.inPoint, app.outPoint, duration()); }
function viewportSize() {
  const viewport = $("viewport");
  return { width: viewport.clientWidth, height: viewport.clientHeight };
}
function displayFactor() {
  const c = current();
  if (!c) return 1;
  if (app.zoom !== "fit") return Number.isFinite(app.zoom) ? app.zoom : 1;
  const size = viewportSize();
  if (!(size.width > 0 && size.height > 0)) return 1;
  return Math.min(size.width / c.width, size.height / c.height);
}
function frameScale() {
  const dpr = window.devicePixelRatio || 1;
  return quantizeScale(Math.min(MAX_FRAME_SCALE, displayFactor() * dpr));
}
function frameUrl(frame, scale, format, hide) {
  const c = current();
  let url = "/frame/" + app.version + "/" + encodeURIComponent(c.id) + "/" + frame + "." + format + "?scale=" + scale + "&e=" + editsVersion();
  if (hide) url += "&hide=" + encodeURIComponent(hide);
  return url;
}
function displayFormat() {
  const c = current();
  return c && c.alpha ? "png" : "jpg";
}
function keyFor(frame, scale, hide) {
  const c = current();
  return app.version + "|" + (c ? c.id : "") + "|" + scale + "|" + frame + "|e" + editsVersion() + "|" + (hide || "");
}
function currentFrameKey() { return keyFor(app.frame, frameScale(), app.hideLayer); }

function ensureFrame() {
  const c = current();
  if (!c || app.version === null) return;
  if (!app.timelineLoaded) return;
  const scale = frameScale();
  const key = currentFrameKey();
  const entry = app.frameCache.get(key);
  if (entry) {
    if (app.shownKey !== key) showFrame(entry, key);
  } else if (Date.now() < app.retryAt) {
    scheduleRetry();
  } else if (!app.flights.some((flight) => flight.key === key)) {
    abortFlights(app.flights.slice());
    requestFrame(app.frame, scale, key, true);
  } else {
    const shared = app.flights.find((flight) => flight.key === key);
    if (shared) promoteFlight(shared);
  }
  prefetchFrames(scale);
  updateCaching();
}

function abortFlights(flights) {
  flights.forEach((flight) => {
    flight.controller.abort();
    removeFlight(flight);
  });
}

function prefetchFrames(scale) {
  if (Date.now() < app.retryAt) return;
  const last = span().last;
  const ahead = app.playing ? PREFETCH_AHEAD : PREFETCH_IDLE;
  abortFlights(app.flights.filter((flight) => !flight.current && !flight.sinks.length && (flight.frame <= app.frame || flight.frame > app.frame + ahead)));
  // why: the preview server paints only the newest queued frame request and drops the older ones, so a second frame request in flight aborts the one being painted.
  if (app.flights.length) return;
  for (let i = 1; i <= ahead; i++) {
    const frame = app.frame + i;
    if (frame > last) break;
    const key = keyFor(frame, scale, null);
    if (app.frameCache.has(key)) continue;
    requestFrame(frame, scale, key, false);
    return;
  }
}

function scheduleRetry() {
  if (app.retryTimer !== null) return;
  app.retryTimer = setTimeout(() => {
    app.retryTimer = null;
    ensureFrame();
  }, Math.max(0, app.retryAt - Date.now()));
}

function removeFlight(flight) {
  const index = app.flights.indexOf(flight);
  if (index >= 0) app.flights.splice(index, 1);
}

function promoteFlight(flight) {
  flight.current = true;
  if (!flight.spinner) flight.spinner = setTimeout(() => { if (app.flights.includes(flight)) $("spinner").hidden = false; }, SPINNER_MS);
}

function requestFrame(frame, scale, key, currentFlight, sink) {
  const url = frameUrl(frame, scale, sink ? "jpg" : displayFormat(), currentFlight ? app.hideLayer : null);
  const existing = app.flights.find((flight) => flight.url === url);
  if (existing) {
    if (currentFlight) promoteFlight(existing);
    if (sink) existing.sinks.push(sink);
    return;
  }
  const controller = new AbortController();
  const flight = { frame, key, url, scale, current: currentFlight, controller, epoch: app.epoch, version: app.version, selected: app.selected, spinner: null, sinks: sink ? [sink] : [] };
  app.flights.push(flight);
  if (currentFlight) flight.spinner = setTimeout(() => { if (app.flights.includes(flight)) $("spinner").hidden = false; }, SPINNER_MS);
  fetch(url, { cache: "no-store", signal: controller.signal }).then((response) => {
    if (response.status === 204) {
      app.retryAt = Date.now() + SUPERSEDED_MS;
      return null;
    }
    if (response.ok) return response.blob();
    return response.json().catch(() => null).then((body) => {
      if (controller.signal.aborted) return null;
      const error = body && body.error ? body.error : { code: "HTTP " + response.status, message: response.statusText };
      logFrameRefusal(response.status, error, url);
      if (response.status === 410) {
        if (currentFlight) refreshState();
        return null;
      }
      if (currentFlight) frameFailed(flight, error);
      return null;
    });
  }).then((blob) => {
    if (!blob) return;
    flight.sinks.forEach((sink) => sink(blob));
    if (!flight.sinks.length) cacheFrame(key, blob);
    if (flight.epoch === app.epoch && flight.version === app.version && flight.selected === app.selected && key === currentFrameKey()) {
      const entry = app.frameCache.get(key);
      if (entry && app.shownKey !== key) showFrame(entry, key);
    }
  }).catch((error) => {
    if (controller.signal.aborted) return;
    if (currentFlight) frameFailed(flight, { code: "NETWORK", message: String(error) });
  }).then(() => {
    clearTimeout(flight.spinner);
    const wasCurrent = flight.current;
    removeFlight(flight);
    if (wasCurrent && !app.flights.some((other) => other.current)) $("spinner").hidden = true;
    if (wasCurrent) renderError();
    ensureFrame();
    flight.sinks.forEach((sink) => sink.done());
  });
}

function logFrameRefusal(status, error, url) {
  app.clientConsole.push("frame request refused: " + status + " " + (error && error.code ? error.code : "") + " " + url);
  renderConsole();
}

function cacheFrame(key, blob) {
  const existing = app.frameCache.get(key);
  if (existing) return;
  app.frameCache.set(key, { url: URL.createObjectURL(blob) });
  while (app.frameCache.size > FRAME_CACHE_LIMIT) {
    const oldest = app.frameCache.keys().next().value;
    URL.revokeObjectURL(app.frameCache.get(oldest).url);
    app.frameCache.delete(oldest);
  }
}

function clearFrameCache() {
  app.frameCache.forEach((entry) => URL.revokeObjectURL(entry.url));
  app.frameCache.clear();
  app.flights.forEach((flight) => {
    flight.controller.abort();
  });
  app.flights = [];
  app.shownKey = null;
  $("spinner").hidden = true;
}

function updateCaching() {
  const pendingCurrent = app.flights.some((flight) => flight.current);
  $("caching").hidden = !(app.flights.length > 0 && !pendingCurrent && app.shownKey === currentFrameKey());
}

function frameFailed(flight, error) {
  if (flight.epoch !== app.epoch || flight.version !== app.version || flight.selected !== app.selected) return;
  if (error.code === "ERR_EXACT_UNAVAILABLE") {
    const now = Date.now();
    if (!app.unavailableSince) app.unavailableSince = now;
    app.retryAt = now + UNAVAILABLE_MS;
    if (now - app.unavailableSince >= UNAVAILABLE_BANNER_MS) {
      app.frameError = error;
      renderError();
    }
    return;
  }
  app.frameError = error;
  app.retryAt = Date.now() + FAILED_MS;
  renderError();
}

function showFrame(entry, key) {
  const image = $("frame");
  image.src = entry.url;
  image.hidden = false;
  app.shownKey = key;
  app.frameError = null;
  app.unavailableSince = 0;
  renderError();
  updateStill();
  if (editsLoaded() && studio.state && studio.state.composition !== app.selected && !editsBusy()) loadEdits();
}

function renderError() {
  const error = app.stateError || app.frameError;
  $("error").hidden = !error;
  $("error-code").textContent = error ? error.code : "";
  $("error-message").textContent = error ? error.message : "";
  markPropsError(error);
  renderCodeFrame(error && error.frame ? error.frame : null);
  $("empty").hidden = app.shownKey !== null || !!error;
}

function renderCodeFrame(frame) {
  const box = $("error-frame");
  box.replaceChildren();
  box.hidden = !frame;
  if (!frame) return;
  frame.lines.forEach((row) => {
    const line = element("div", row.current ? "code-row current" : "code-row");
    line.append(element("span", "num", String(row.number)), element("span", "", row.text));
    box.append(line);
  });
}

function setFrame(frame) {
  app.frame = frame;
  showHighlight();
  loadLayers();
  updateReadout();
  updatePlayhead();
  updateStill();
  syncAudio();
  syncEditorToFrame();
  ensureFrame();
}

function anchor() {
  app.anchorFrame = app.frame;
  app.anchorTime = performance.now();
}

function tick(id) {
  if (id !== app.schedule || !app.playing) return;
  const now = performance.now();
  if (now - app.lastTick > GAP_MS) anchor();
  app.lastTick = now;
  const next = playbackFrame(app.anchorFrame, now - app.anchorTime, fps(), app.rate, span(), app.loop);
  setFrame(next.frame);
  if (!next.playing) {
    setPlaying(false);
    return;
  }
  requestAnimationFrame(() => { tick(id); });
}

function setPlaying(on) {
  app.playing = on;
  if (!on) {
    app.schedule++;
    loadLayers();
    if (app.tab === "edit") renderEdit();
  }
  syncAudio();
  updateTransport();
  updateFsTransport();
}

function play() {
  if (app.playing || duration() < 1) return;
  const range = span();
  const reverse = app.rate < 0;
  const outside = app.frame < range.first || app.frame > range.last;
  if (outside || (!app.loop && (reverse ? app.frame <= range.first : app.frame >= range.last))) {
    setFrame(reverse ? range.last : range.first);
  }
  anchor();
  app.lastTick = performance.now();
  setPlaying(true);
  const id = ++app.schedule;
  ensureAudio();
  requestAnimationFrame(() => { tick(id); });
}

function pause() {
  if (!app.playing) return;
  setPlaying(false);
  replaceFrameUrl();
}

function togglePlay() { if (app.playing) pause(); else play(); }

function shuttle(direction) {
  if (direction === 0) {
    pause();
    setRate(1);
    return;
  }
  const sameDirection = app.playing && Math.sign(app.rate) === direction;
  if (sameDirection) setRate(clamp(app.rate * 2, -MAX_SHUTTLE, MAX_SHUTTLE));
  else setRate(direction);
  if (!app.playing) play();
}

function seek(to) {
  app.epoch++;
  setFrame(clampFrame(to, duration()));
  if (app.playing) anchor();
}

function step(by) {
  pause();
  seek(app.frame + by);
}

function toEnd() {
  pause();
  seek(Infinity);
}

function seekToMark(which) {
  const value = which === "in" ? app.inPoint : app.outPoint;
  if (value === null) {
    setStatus("No " + which + " point. Press " + (which === "in" ? "I" : "O") + " to set it.", "");
    return;
  }
  pause();
  seek(value);
}

function setRate(value) {
  if (app.playing) anchor();
  app.rate = value;
  syncAudio();
  updateTransport();
}

function toggleLoop() {
  if (app.playing) anchor();
  app.loop = !app.loop;
  updateTransport();
}

function markIn() {
  app.inPoint = app.frame;
  if (app.outPoint !== null && app.outPoint < app.frame) app.outPoint = app.frame;
  updateMarks();
}

function markOut() {
  app.outPoint = app.frame;
  if (app.inPoint !== null && app.inPoint > app.frame) app.inPoint = app.frame;
  updateMarks();
}

function clearMarks() {
  app.inPoint = null;
  app.outPoint = null;
  updateMarks();
}

function toggleMute() {
  app.muted = !app.muted;
  syncAudio();
  updateTransport();
}

function setVolume(value) {
  app.volume = clamp(value, 0, 1);
  syncAudio();
}

function atEnd() { return app.rate < 0 ? app.frame <= span().first : !app.loop && app.frame >= span().last; }

function ensureAudio() {
  const c = current();
  if (!c || !app.tracksHasSound || !app.soundOk) return;
  const key = app.version + "|" + c.id;
  if (app.audioKey === key) return;
  app.audioKey = key;
  const audio = $("audio");
  audio.preload = "auto";
  audio.src = "/audio/" + app.version + "/" + encodeURIComponent(c.id) + ".wav";
  audio.load();
}

function syncAudio() {
  const audio = $("audio");
  audio.muted = app.muted;
  audio.volume = app.volume;
  audio.playbackRate = Math.abs(app.rate) || 1;
  if (!app.tracksHasSound || !app.soundOk || app.audioKey === null) return;
  const expected = app.frame / fps();
  const past = Number.isFinite(audio.duration) && expected >= audio.duration;
  if (app.playing && app.rate > 0 && !past) {
    if (audio.paused || Math.abs(audio.currentTime - expected) > 0.15) audio.currentTime = expected;
    if (audio.paused) {
      const started = audio.play();
      if (started && started.catch) started.catch(() => {});
    }
  } else {
    if (!audio.paused) audio.pause();
    if (!past && Math.abs(audio.currentTime - expected) > 0.01) audio.currentTime = expected;
  }
}

function updateReadout() {
  const total = duration();
  const c = current();
  const text = c ? timecode(app.frame, fps(), app.timecodeMode) : "00:00:00:00";
  $("timecode").textContent = text;
  $("fs-timecode").textContent = text;
  $("frame-count").textContent = c ? "frame " + app.frame + " of " + total : "";
  $("frame").alt = c ? c.id + ", frame " + app.frame : "";
}

function updatePlayhead() {
  if (!app.playhead) return;
  const x = LABEL_WIDTH + app.frame * pxPerFrame();
  app.playhead.style.left = x + "px";
  const scroll = $("tl-scroll");
  const visibleLeft = scroll.scrollLeft + LABEL_WIDTH;
  const visibleRight = scroll.scrollLeft + scroll.clientWidth - 24;
  if (!(scroll.clientWidth > 0)) return;
  if (!app.suppressPlayheadScroll && (x > visibleRight || x < visibleLeft)) {
    scroll.scrollLeft = app.playing ? x - scroll.clientWidth * 0.3 : x < visibleLeft ? x - LABEL_WIDTH - 24 : x - scroll.clientWidth + 48;
  }
}

function updateMarks() {
  updateTransport();
  if (!app.shade) return;
  const ppf = pxPerFrame();
  const range = span();
  const hasIn = app.inPoint !== null;
  const hasOut = app.outPoint !== null;
  if (!hasIn && !hasOut) {
    app.shade.hidden = true;
  } else {
    app.shade.hidden = false;
    app.shade.style.left = LABEL_WIDTH + range.first * ppf + "px";
    app.shade.style.width = Math.max(2, (range.last - range.first + 1) * ppf) + "px";
  }
  const info = $("tl-info");
  const c = current();
  if (!c) {
    info.textContent = "";
    return;
  }
  const parts = [c.width + " x " + c.height, c.fps + " fps", c.durationInFrames + " frames"];
  if (hasIn || hasOut) parts.push("range " + range.first + " to " + range.last);
  info.textContent = parts.join("  |  ");
}

function updateTransport() {
  const playButton = $("play");
  playButton.textContent = app.playing ? "Pause" : "Play";
  playButton.setAttribute("aria-label", app.playing ? "Pause" : "Play");
  $("loop").setAttribute("aria-pressed", String(app.loop));
  $("mute").setAttribute("aria-pressed", String(app.muted));
  $("mute").textContent = app.muted ? "Muted" : "Sound";
  $("volume").value = String(app.volume);
  $("volume").disabled = !app.tracksHasSound;
  $("mute").disabled = !app.tracksHasSound;
  $("mark-in").setAttribute("aria-pressed", String(app.inPoint !== null));
  $("mark-out").setAttribute("aria-pressed", String(app.outPoint !== null));
  const buttons = document.querySelectorAll("[data-rate]");
  for (let i = 0; i < buttons.length; i++) {
    buttons[i].setAttribute("aria-pressed", String(Number(buttons[i].getAttribute("data-rate")) === app.rate));
  }
  const readout = $("rate-readout");
  readout.textContent = app.rate === 1 && !app.playing ? "" : (app.rate < 0 ? "◀ " : "") + Math.abs(app.rate) + "x";
  const soundStatus = !app.tracksHasSound ? "No sound" : !app.soundOk ? "Sound unavailable" : "";
  $("sound-status").textContent = soundStatus;
  updateReadout();
}

function updateFsTransport() {
  $("fs-play").textContent = app.playing ? "Pause" : "Play";
}

function updateZoomButtons() {
  const buttons = document.querySelectorAll("[data-zoom]");
  for (let i = 0; i < buttons.length; i++) {
    const value = buttons[i].getAttribute("data-zoom");
    buttons[i].setAttribute("aria-pressed", String(String(app.zoom) === value));
  }
  const readout = $("zoom-readout");
  readout.textContent = app.zoom === "fit" ? "Fit" : Math.round(app.zoom * 100) + " %";
  $("checker").setAttribute("aria-pressed", String(app.checker));
  $("safe").setAttribute("aria-pressed", String(app.guides));
  $("safe-areas").setAttribute("aria-pressed", String(app.guides));
  $("show-grid").setAttribute("aria-pressed", String(app.grid));
  $("grid").setAttribute("aria-pressed", String(app.snap));
  const canvas = $("canvas");
  canvas.classList.toggle("checker", app.checker);
  canvas.classList.toggle("guides", app.guides);
  canvas.classList.toggle("grid", app.grid);
  const c = current();
  canvas.classList.toggle("landscape", !!c && c.width > c.height);
}

function layoutCanvas() {
  const c = current();
  const canvas = $("canvas");
  const size = viewportSize();
  if (!c || !(size.width > 0)) return;
  const factor = displayFactor();
  const width = c.width * factor;
  const height = c.height * factor;
  const limitX = app.zoom === "fit" ? 0 : Math.max(0, (width + size.width) / 2 - PAN_MARGIN);
  const limitY = app.zoom === "fit" ? 0 : Math.max(0, (height + size.height) / 2 - PAN_MARGIN);
  app.pan.x = clamp(app.pan.x, -limitX, limitX);
  app.pan.y = clamp(app.pan.y, -limitY, limitY);
  canvas.style.width = width + "px";
  canvas.style.height = height + "px";
  canvas.style.left = (size.width - width) / 2 + app.pan.x + "px";
  canvas.style.top = (size.height - height) / 2 + app.pan.y + "px";
  canvas.style.setProperty("--grid-size", String(app.gridSize));
  canvas.style.setProperty("--canvas-width", String(c.width));
  canvas.style.setProperty("--canvas-height", String(c.height));
  drawRulers();
  layoutGizmo();
  layoutInlineEditor();
  ensureFrame();
}

function setZoom(value, anchorPoint) {
  const c = current();
  const size = viewportSize();
  if (value !== "fit" && !Number.isFinite(value)) return;
  let keep = null;
  if (anchorPoint && c) {
    const before = displayFactor();
    const canvasRect = $("canvas").getBoundingClientRect();
    const viewportRect = $("viewport").getBoundingClientRect();
    keep = { px: anchorPoint.x, py: anchorPoint.y, cx: (anchorPoint.x - (canvasRect.left - viewportRect.left)) / before, cy: (anchorPoint.y - (canvasRect.top - viewportRect.top)) / before };
  }
  app.zoom = value;
  if (value === "fit") app.pan = { x: 0, y: 0 };
  else if (keep) {
    const after = displayFactor();
    const width = c.width * after;
    const height = c.height * after;
    app.pan.x = keep.px - keep.cx * after - (size.width - width) / 2;
    app.pan.y = keep.py - keep.cy * after - (size.height - height) / 2;
  }
  app.epoch++;
  updateZoomButtons();
  layoutCanvas();
}

function zoomCanvasBy(factor, anchorPoint) {
  const next = clamp(displayFactor() * factor, 0.05, 16);
  setZoom(next >= 0.995 && next <= 1.005 ? 1 : Math.round(next * 1000) / 1000, anchorPoint);
}

function buildPickers() {
  const select = $("composition");
  const key = app.compositions.map((c) => c.id + "|" + c.width + "|" + c.height + "|" + c.fps + "|" + c.durationInFrames).join("\n");
  if (key === app.pickerKey) return;
  app.pickerKey = key;
  select.textContent = "";
  app.compositions.forEach((c) => {
    const option = element("option", "", c.id + " · " + c.width + "×" + c.height + " · " + c.fps + " fps · " + c.durationInFrames + " f");
    option.value = c.id;
    select.appendChild(option);
  });
  select.hidden = app.compositions.length < 2;
}

function updateEntry() {
  const entry = $("entry");
  entry.textContent = app.entry;
  entry.title = app.entry;
}

function updateStill() {
  const c = current();
  const link = $("still");
  if (!c || app.version === null) {
    link.removeAttribute("href");
    return;
  }
  link.href = frameUrl(app.frame, 1, "png", null);
  link.setAttribute("download", c.id + "-" + app.frame + ".png");
}

function consoleEntries() {
  const lines = app.console.slice(app.consoleCleared).concat(app.clientConsole);
  const out = [];
  const index = new Map();
  lines.forEach((line) => {
    const match = /^(.*?)\s*\(x(\d+)\)\s*$/.exec(String(line));
    const text = match ? match[1] : String(line);
    let entry = index.get(text);
    if (!entry) {
      entry = { text, count: 0, error: /^error/i.test(text) };
      index.set(text, entry);
      out.push(entry);
    }
    entry.count += match ? Number(match[2]) : 1;
  });
  return out;
}

function renderConsole() {
  const entries = consoleEntries();
  const filter = app.consoleFilter.toLowerCase();
  const shown = filter ? entries.filter((entry) => entry.text.toLowerCase().includes(filter)) : entries;
  if (app.consoleOpen) entries.forEach((entry) => app.consoleSeenTexts.add(entry.text));
  const unread = entries.filter((entry) => !app.consoleSeenTexts.has(entry.text)).length;
  const badge = $("console-count");
  badge.hidden = !(unread > 0 && !app.consoleOpen);
  badge.textContent = unread > 999 ? "999+" : String(unread);
  badge.classList.toggle("has-errors", entries.some((entry) => entry.error));
  if (!app.consoleOpen) return;
  const pane = $("console");
  const scroller = pane.parentNode;
  const atBottom = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 24;
  const key = JSON.stringify([filter, shown.map((entry) => [entry.text, entry.count])]);
  if (key !== app.consoleKey) {
    app.consoleKey = key;
    pane.textContent = "";
    shown.forEach((entry) => {
      const line = element("div", entry.error ? "error-line" : "");
      line.append(entry.text + " ");
      if (entry.count > 1) line.appendChild(element("span", "count", "(×" + entry.count + ")"));
      pane.appendChild(line);
    });
    if (!shown.length) pane.appendChild(element("div", "", filter ? "No lines match " + JSON.stringify(filter) + "." : "No lines."));
  }
  if (atBottom) scroller.scrollTop = scroller.scrollHeight;
}

function logClientError(message) {
  app.clientConsole.push("error: " + message);
  renderConsole();
}

function setTab(name) {
  if (name === "console") {
    setConsoleOpen(!app.consoleOpen);
    return;
  }
  app.tab = name;
  ["edit", "props", "layers", "qa"].forEach((tab) => {
    $("tab-" + tab).setAttribute("aria-selected", String(name === tab));
    $("panel-" + tab).hidden = name !== tab;
  });
  if (name === "layers") {
    loadLayers();
    renderStudioLayers();
    renderHistoryList();
    renderOrphans();
  }
  if (name === "edit") renderEdit();
}

function setConsoleOpen(open) {
  app.consoleOpen = open;
  $("tab-console").setAttribute("aria-selected", String(open));
  $("panel-console").hidden = !open;
  $("console-tools").hidden = !open;
  if (open) {
    app.consoleKey = null;
    renderConsole();
  } else {
    renderConsole();
  }
}

function inspectUrl(point) {
  const c = current();
  let url = "/api/inspect/" + app.version + "/" + encodeURIComponent(c.id) + "/" + app.frame;
  if (point) url += "?x=" + point.x.toFixed(2) + "&y=" + point.y.toFixed(2);
  return url;
}

function setStatus(text, kind, sticky) {
  const status = $("status");
  if (app.stickyStatus && !sticky) return;
  status.textContent = text;
  status.className = "status" + (kind ? " " + kind : "") + (sticky ? " sticky" : "");
  status.title = sticky ? text + " (click to dismiss)" : text;
  clearTimeout(app.statusTimer);
  app.stickyStatus = !!(text && sticky);
  if (text && !sticky) app.statusTimer = setTimeout(() => { status.textContent = ""; status.className = "status"; status.title = ""; }, 3200);
}

function clearStickyStatus() {
  if (!app.stickyStatus) return;
  clearTimeout(app.statusTimer);
  app.stickyStatus = false;
  $("status").textContent = "";
  $("status").className = "status";
  $("status").title = "";
}

function setPropsStatus(text, kind) {
  const node = $("props-status");
  node.textContent = text;
  node.className = "status" + (kind ? " " + kind : "");
}

function copyText(text, done) {
  function fallback() {
    const area = element("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    let ok = false;
    try { ok = document.execCommand("copy"); } catch (error) { ok = false; }
    area.remove();
    done(ok);
  }
  if (navigator.clipboard && window.isSecureContext) {
    navigator.clipboard.writeText(text).then(() => done(true), fallback);
  } else {
    fallback();
  }
}

function changedProps() {
  const source = app.pendingProps !== null ? app.pendingProps : app.serverProps;
  const out = {};
  Object.keys(source).forEach((key) => {
    if (!sameJson(source[key], app.defaults[key])) out[key] = source[key];
  });
  return out;
}

function sidecarPath() {
  if (studio.state && studio.state.saved) return studio.state.saved.relative;
  return app.entry.replace(/\.[a-z]+$/i, "") + ".studio.json";
}

function renderCommand() {
  const c = current();
  if (!c) return "";
  const parts = ["nsh-motion", "render", "--out", shellQuote(c.id + ".mp4"), "--composition", shellQuote(c.id)];
  if (studio.state && studio.state.saved && !studio.state.dirty) parts.push("--studio", shellQuote(sidecarPath()));
  if (app.inPoint !== null || app.outPoint !== null) {
    const range = span();
    parts.push("--frames", shellQuote(range.first + "-" + range.last));
  }
  const props = changedProps();
  if (Object.keys(props).length) parts.push("--props", shellQuote(JSON.stringify(props)));
  parts.push(shellQuote(app.entry));
  return parts.join(" ");
}

function replaceFrameUrl() {
  const c = current();
  if (!c) return;
  const params = ["composition=" + encodeURIComponent(c.id), "frame=" + app.frame];
  if (Object.keys(app.serverProps).length) {
    const encoded = encodeURIComponent(JSON.stringify(app.serverProps));
    if (encoded.length <= MAX_URL_PROPS) params.push("props=" + encoded);
  }
  const search = "?" + params.join("&");
  if (search !== window.location.search) history.replaceState(null, "", search);
}

function valueAt(path) {
  let holder = app.values;
  for (let i = 0; i < path.length; i++) {
    if (holder === null || typeof holder !== "object") return undefined;
    holder = holder[path[i]];
  }
  return holder;
}

function setAt(path, value) {
  let holder = app.values;
  for (let i = 0; i < path.length - 1; i++) {
    if (holder[path[i]] === null || typeof holder[path[i]] !== "object") holder[path[i]] = {};
    holder = holder[path[i]];
  }
  holder[path[path.length - 1]] = value;
  schedulePropsPost();
}

function schedulePropsPost() {
  app.pendingProps = copyObject(app.values);
  setPropsStatus("Applying", "");
  clearTimeout(app.propsTimer);
  app.propsTimer = setTimeout(postProps, PROPS_DEBOUNCE_MS);
}

function postProps() {
  app.propsTimer = null;
  const body = JSON.stringify(app.pendingProps);
  if (app.propsRequest) app.propsRequest.abort();
  const controller = new AbortController();
  app.propsRequest = controller;
  fetch("/api/props", { method: "POST", headers: JSON_HEADERS, body, cache: "no-store", signal: controller.signal }).then((response) => {
    return response.json().then((reply) => {
      if (!response.ok) {
        app.pendingProps = null;
        setPropsStatus(reply.error ? reply.error.message : "Props were refused", "bad");
        return;
      }
      setPropsStatus("Building", "");
    });
  }).catch((error) => {
    if (controller.signal.aborted) return;
    app.pendingProps = null;
    setPropsStatus(String(error), "bad");
  });
}

function saveProps() {
  const c = current();
  if (!c) return;
  setPropsStatus("Saving", "");
  const body = JSON.stringify({ composition: c.id, props: app.values });
  fetch("/api/props/save", { method: "POST", headers: JSON_HEADERS, body, cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, body: reply }));
  }).then((reply) => {
    if (!reply.ok) {
      setPropsStatus(reply.body.error ? reply.body.error.message : "The props were not saved", "bad");
      return;
    }
    setPropsStatus("Saved " + reply.body.relative + "; a restarted preview loads it", "ok");
    $("props-status").title = reply.body.path;
  }, (error) => {
    setPropsStatus(String(error), "bad");
  });
}

function syncValues() {
  const next = merged(app.defaults, app.serverProps);
  if (app.pendingProps === null) {
    if (!sameJson(next, app.values)) app.values = next;
  }
}

function applyState(next) {
  const changed = next.version !== app.version;
  app.version = next.version;
  app.entry = next.entry || "";
  app.compositions = next.compositions || [];
  app.stateError = next.error || null;
  app.console = next.console || [];
  if (Array.isArray(next.fonts) && next.fonts.length) app.fonts = BUNDLED_FAMILIES.concat(next.fonts.filter((family) => !BUNDLED_FAMILIES.includes(family)));
  const newProps = next.props || {};
  const wanted = app.pendingProps;
  if (wanted !== null && sameJson(wanted, newProps)) {
    app.pendingProps = null;
    setPropsStatus("Applied", "ok");
  } else if (wanted !== null && next.error) {
    setPropsStatus("The build with these props failed", "bad");
  }
  app.serverProps = newProps;
  if (typeof next.propsSource === "string" && next.propsSource && next.propsSource !== app.propsSource) {
    app.propsSource = next.propsSource;
    app.propsSourceShown = false;
  }
  if (app.propsSource && !app.propsSourceShown && app.pendingProps === null) {
    app.propsSourceShown = true;
    setPropsStatus("Loaded props from " + app.propsSource, "ok");
  }
  const stillThere = app.compositions.some((c) => c.id === app.selected);
  if (!stillThere) {
    app.epoch++;
    app.selected = app.urlComposition && app.compositions.some((c) => c.id === app.urlComposition)
      ? app.urlComposition
      : next.selected;
    app.urlComposition = null;
    app.timelineKey = null;
    resetLayers();
  }
  if (changed) {
    app.epoch++;
    app.frameError = null;
    app.retryAt = 0;
    app.timelineKey = null;
    app.audioKey = null;
    app.soundOk = true;
    resetLayers();
    clearFrameCache();
    invalidateAssets();
  }
  if (app.urlFrame !== null && current()) {
    app.frame = clampFrame(app.urlFrame, duration());
    app.urlFrame = null;
  }
  buildPickers();
  $("composition").value = app.selected || "";
  updateFontPicker();
  syncValues();
  syncFormWithState();
  if (app.pendingProps === null && app.urlProps !== null) {
    const pending = app.urlProps;
    app.urlProps = null;
    if (!sameJson(pending, app.serverProps)) {
      app.values = merged(app.defaults, pending);
      schedulePropsPost();
    }
  }
  app.frame = clampFrame(app.frame, duration());
  updateEntry();
  updateZoomButtons();
  updateTransport();
  updateMarks();
  renderError();
  renderConsole();
  liveCheck();
  $("empty").hidden = app.shownKey !== null || !!app.stateError || !!app.frameError;
  loadTimeline();
  layoutCanvas();
  replaceFrameUrl();
  ensureFrame();
  loadLayers();
  if (!editsLoaded() && current()) loadEdits();
  if (editsLoaded() && studio.state && studio.state.composition !== app.selected && !editsBusy()) loadEdits();
  if (typeof next.editsVersion === "number" && editsLoaded() && next.editsVersion !== editsVersion() && !editsBusy()) loadEdits();
}

function refreshState() {
  return fetch("/api/state", { cache: "no-store" }).then((response) => response.json()).then(applyState, (error) => {
    app.stateError = { code: "NETWORK", message: String(error) };
    renderError();
  });
}

function readUrl() {
  const params = new URLSearchParams(window.location.search);
  const composition = params.get("composition");
  const frame = params.get("frame");
  const props = params.get("props");
  app.urlComposition = composition;
  if (frame !== null && /^[0-9]+$/.test(frame)) app.urlFrame = Number(frame);
  if (props !== null) {
    try {
      const parsed = JSON.parse(props);
      if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) app.urlProps = parsed;
    } catch (error) {
      app.urlProps = null;
    }
  }
}

function connect() {
  const events = new EventSource("/api/events");
  events.onmessage = () => { refreshState(); };
}

function toggleFullscreen() {
  const appRoot = document.querySelector(".app");
  if (document.fullscreenElement) {
    document.exitFullscreen();
  } else {
    appRoot.requestFullscreen().catch(() => {});
  }
}

function toggleHelp() {
  const dialog = $("help-dialog");
  dialog.hidden = !dialog.hidden;
  if (!dialog.hidden) {
    app.helpFocus = document.activeElement;
    renderHelp();
    const body = $("help-body");
    body.scrollTop = 0;
    layoutHelpScroll();
    dialog.querySelector(".dialog-card").scrollIntoView({ block: "start" });
    $("help-close").focus();
  } else if (app.helpFocus && app.helpFocus.isConnected) {
    app.helpFocus.focus();
    app.helpFocus = null;
  }
}

function focusables(dialog) {
  return Array.from(dialog.querySelectorAll("button, a[href], input, select, textarea, [tabindex]:not([tabindex=\"-1\"])")).filter((node) => !node.disabled && node.offsetParent !== null);
}

function trapTab(event, dialog) {
  const nodes = focusables(dialog);
  if (!nodes.length) return;
  const index = nodes.indexOf(document.activeElement);
  if (event.shiftKey && index <= 0) nodes[nodes.length - 1].focus();
  else if (!event.shiftKey && index === nodes.length - 1) nodes[0].focus();
  else return;
  event.preventDefault();
}

function layoutHelpScroll() {
  const body = $("help-body");
  const track = $("help-scroll");
  if ($("help-dialog").hidden) return;
  const bodyRect = body.getBoundingClientRect();
  const range = body.scrollHeight - body.clientHeight;
  track.hidden = range <= 0;
  if (range <= 0) return;
  track.style.top = bodyRect.top - track.parentElement.getBoundingClientRect().top + "px";
  track.style.height = bodyRect.height + "px";
  const height = Math.max(24, (bodyRect.height * body.clientHeight) / body.scrollHeight);
  track.firstChild.style.height = height + "px";
  track.firstChild.style.top = ((body.scrollTop / range) * (bodyRect.height - height)) + "px";
}

function setupHelpScroll() {
  const body = $("help-body");
  const track = $("help-scroll");
  body.addEventListener("scroll", layoutHelpScroll);
  window.addEventListener("resize", layoutHelpScroll);
  track.addEventListener("pointerdown", (event) => {
    const rect = track.getBoundingClientRect();
    const thumb = track.firstChild.getBoundingClientRect();
    const range = body.scrollHeight - body.clientHeight;
    const offset = event.clientY < thumb.top || event.clientY > thumb.bottom ? thumb.height / 2 : event.clientY - thumb.top;
    const drag = (e) => { body.scrollTop = clamp((e.clientY - rect.top - offset) / (rect.height - thumb.height), 0, 1) * range; };
    const up = () => {
      track.classList.remove("dragging");
      track.removeEventListener("pointermove", drag);
      track.removeEventListener("pointerup", up);
      track.removeEventListener("pointercancel", up);
    };
    track.setPointerCapture(event.pointerId);
    track.classList.add("dragging");
    drag(event);
    track.addEventListener("pointermove", drag);
    track.addEventListener("pointerup", up);
    track.addEventListener("pointercancel", up);
  });
}

function appendKeys(container, keys) {
  keys.split(" ").forEach((chord, index) => {
    if (index) container.appendChild(document.createTextNode(" "));
    if (/^[a-z][a-z-]*$/.test(chord) && chord.length > 1) {
      container.appendChild(element("span", "keys-word", chord));
      return;
    }
    const glyphs = chord.split("+").map((part) => part === "Ctrl/Cmd" ? MOD : IS_MAC && part === "Alt" ? "⌥" : part);
    if (IS_MAC) glyphs.forEach((glyph) => container.appendChild(element("kbd", "", glyph)));
    else container.appendChild(element("kbd", "", glyphs.join("+")));
  });
}

function renderHelp() {
  const body = $("help-body");
  body.textContent = "";
  HOTKEYS.forEach((section) => {
    const box = element("div", "keys-section");
    box.appendChild(element("h3", "", section.title));
    const list = element("dl", "keys");
    section.rows.forEach(([keys, label]) => {
      const dt = element("dt");
      appendKeys(dt, keys);
      list.appendChild(dt);
      list.appendChild(element("dd", "", label));
    });
    box.appendChild(list);
    body.appendChild(box);
  });
}

function isTextEntry(target) {
  if (!target) return false;
  if (target.isContentEditable) return true;
  if (target.tagName === "TEXTAREA" || target.tagName === "SELECT") return true;
  if (target.tagName === "INPUT") return ["checkbox", "button", "radio"].indexOf(target.type) < 0;
  return false;
}

const KEY_NAMES = { Space: "Space", Comma: ",", Period: ".", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Minus: "-", Equal: "+", NumpadAdd: "+", NumpadSubtract: "-", NumpadEnter: "Enter" };

function baseKey(event) {
  const code = event.code || "";
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^Numpad[0-9]$/.test(code)) return code.slice(6);
  if (code === "Slash") return event.key === "?" ? "?" : "/";
  return KEY_NAMES[code] || event.key;
}

function onKey(event) {
  const target = event.target;
  const inline = !!target && target.id === "inline-editor";
  const guarded = isTextEntry(target) && !inline;
  const base = baseKey(event);
  if (base === "Space" && event.repeat) {
    if (!isTextEntry(target)) event.preventDefault();
    return;
  }
  if (event.key === "Escape" && document.fullscreenElement) {
    document.exitFullscreen();
    event.preventDefault();
    return;
  }
  if (!$("menu").hidden) {
    event.preventDefault();
    if (base === "Escape") closeMenu();
    else menuKey(base);
    return;
  }
  const modal = openModalDialog();
  if (modal) {
    const inside = !!target && !!target.closest && !!target.closest("#" + modal);
    const passes = inside && guarded && (event.metaKey || event.ctrlKey) && (base === "S" || base === "E");
    if (base === "Escape") {
      closeTopMostModal();
      event.preventDefault();
    } else if (base === "Tab") {
      trapTab(event, $(modal));
    } else if (base === "?" && modal === "help-dialog" && !guarded) {
      toggleHelp();
      event.preventDefault();
    } else if (passes) {
      if (base === "S") saveEdits();
      else exportVideo();
      event.preventDefault();
    } else if (!inside && base !== "F5" && !event.metaKey && !event.ctrlKey) event.preventDefault();
    return;
  }
  if (handleModifierKey(event, guarded, inline)) {
    event.preventDefault();
    return;
  }
  if (inline) return;
  if (event.key === "Escape" && isTextEntry(target)) {
    target.blur();
    event.preventDefault();
    return;
  }
  if (isTextEntry(target)) return;
  if (plainKey(event, target)) event.preventDefault();
}

function onKeyUp(event) {
  if (baseKey(event) !== "Space" || !app.spaceArmed) return;
  const armed = app.spaceArmed;
  app.spaceArmed = false;
  app.spaceHeld = false;
  $("viewport").classList.remove("space");
  if (armed && !app.spaceDragged) togglePlay();
  app.spaceDragged = false;
}

function plainKey(event, target) {
  const base = baseKey(event);
  const shift = event.shiftKey;
  const alt = event.altKey;
  const jump = Math.max(1, Math.round(fps()));
  const buttonish = target && (target.tagName === "BUTTON" || (target.tagName === "INPUT" && (target.type === "checkbox" || target.type === "radio")));
  switch (base) {
    case "V": setTool("select"); return true;
    case "T": setTool("text"); return true;
    case "R": setTool("shape"); return true;
    case "H": setTool("hand"); return true;
    case "C": setTool("razor"); return true;
    case "Y": setPicking(!app.picking); return true;
    case "S": splitSelected(); return true;
    case "J": shuttle(-1); return true;
    case "K": shuttle(0); return true;
    case "L": shuttle(1); return true;
    case "B": app.checker = !app.checker; updateZoomButtons(); return true;
    case "G":
      if (shift) toggleGrid();
      else {
        app.guides = !app.guides;
        storeFlag("studio.safe", app.guides);
        updateZoomButtons();
      }
      return true;
    case "N": toggleSnap(); return true;
    case "U": toggleMute(); return true;
    case "M":
      if (alt) stepMarker(-1);
      else if (shift) stepMarker(1);
      else toggleMarkerAtPlayhead();
      return true;
    case "I":
      if (shift) seekToMark("in");
      else markIn();
      return true;
    case "O":
      if (shift) seekToMark("out");
      else markOut();
      return true;
    case "\\":
      if (alt) toggleLoop();
      else clearMarks();
      return true;
    case "F": toggleFullscreen(); return true;
    case "Delete":
    case "Backspace": deleteSelection(); return true;
    case "Enter":
      if (!hasStudioSelection() || (target && target.closest("button, a, [role=button], [role=option]"))) return false;
      if (!openInlineEditor()) setStatus("Select a text or badge layer to edit its text", "");
      return true;
    case "Escape": return escapeTopMost();
    case "Space":
      if (buttonish) return false;
      app.spaceHeld = true;
      app.spaceArmed = true;
      app.spaceDragged = false;
      $("viewport").classList.add("space");
      return true;
    case "ArrowLeft":
    case "ArrowRight":
    case "ArrowUp":
    case "ArrowDown": {
      const by = shift ? 10 : 1;
      if (hasStudioSelection()) {
        nudgeSelection(base === "ArrowLeft" ? -by : base === "ArrowRight" ? by : 0, base === "ArrowUp" ? -by : base === "ArrowDown" ? by : 0);
        return true;
      }
      const scroll = $("tl-scroll");
      const scrollFocus = target === scroll && scroll.matches(":focus-visible");
      if (scrollFocus && (base === "ArrowLeft" || base === "ArrowRight") && scroll.scrollWidth > scroll.clientWidth + 1) {
        scroll.scrollLeft += (base === "ArrowLeft" ? -1 : 1) * 60;
        return true;
      }
      if (scrollFocus && scroll.scrollHeight > scroll.clientHeight + 1) return false;
      step(base === "ArrowLeft" || base === "ArrowUp" ? -by : by);
      return true;
    }
    case ",": step(shift ? -jump : -1); return true;
    case ".": step(shift ? jump : 1); return true;
    case "Home": pause(); seek(0); return true;
    case "End": toEnd(); return true;
    case "]": arrangeSelection(shift ? "front" : "forward"); return true;
    case "[": arrangeSelection(shift ? "back" : "backward"); return true;
    case "+": zoomTimeline(ZOOM_STEP); return true;
    case "-": zoomTimeline(1 / ZOOM_STEP); return true;
    case "0":
      if (shift) setZoom("fit");
      else fitTimeline();
      return true;
    case "1":
      if (!shift) return false;
      setZoom(1);
      return true;
    case "2":
      if (!shift) return false;
      setZoom(2);
      return true;
    case "?": toggleHelp(); return true;
  }
  return false;
}

function handleModifierKey(event, guarded, inline) {
  const mod = event.metaKey || event.ctrlKey;
  const base = baseKey(event);
  const shift = event.shiftKey;
  const alt = event.altKey;
  const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  if (inline && (!mod || INLINE_DOCUMENT_KEYS.indexOf(base) < 0 || (shift && base === "Y"))) return false;
  if (!mod) {
    if (alt && arrows[base]) {
      if (shift && (base === "ArrowLeft" || base === "ArrowRight")) stepKeyframe(base === "ArrowLeft" ? -1 : 1);
      else {
        const by = shift ? 10 : 1;
        nudgeSelection(arrows[base][0] * by, arrows[base][1] * by);
      }
      return true;
    }
    return false;
  }
  if (/^[0-9]$/.test(base) || (!shift && (base === "T" || base === "W" || base === "N"))) return false;
  if (event.ctrlKey && !event.metaKey && shift && (base === "I" || base === "J" || base === "C")) return false;
  if (guarded) {
    if (base === "S") { saveEdits(); return true; }
    if (base === "E") { exportVideo(); return true; }
    if (base === "D") return true;
    return false;
  }
  if (inline && base === "D") return true;
  if (!inline && arrows[base] && shift) {
    alignSelection(base === "ArrowLeft" ? "left" : base === "ArrowRight" ? "right" : base === "ArrowUp" ? "top" : "bottom");
    return true;
  }
  switch (base) {
    case "Z":
      if (shift) redoEdits();
      else undoEdits();
      return true;
    case "Y":
      if (shift) alignSelection("center-v");
      else redoEdits();
      return true;
    case "S": saveEdits(); return true;
    case "E": exportVideo(); return true;
    case "D": duplicateSelection(); return true;
    case "C": copySelection(); return true;
    case "X":
      if (shift) alignSelection("center-h");
      else cutSelection();
      return true;
    case "V":
      if (shift) distributeSelection("v");
      else pasteClipboard();
      return true;
    case "A":
      if (shift) selectStudio([], null);
      else selectAllStudio();
      return true;
    case "H":
      if (!shift) return false;
      distributeSelection("h");
      return true;
  }
  return false;
}
