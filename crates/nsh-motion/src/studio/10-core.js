"use strict";

const SCALE_STEPS = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];
const MAX_SCALE = 4;
const ZOOM_LEVELS = { "0.5": 0.5, "1": 1, "2": 2 };
const LABEL_WIDTH = 246;
const TRACK_PADDING = 40;
const TICK_STEPS = [1, 2, 5, 10, 15, 30, 60, 90, 150, 300, 600, 900, 1800, 3600];
const MIN_TICK_PX = 72;
const MAX_PX_PER_FRAME = 60;
const ZOOM_STEP = 1.5;
const GAP_MS = 1000;
const SUPERSEDED_MS = 50;
const UNAVAILABLE_MS = 100;
const UNAVAILABLE_BANNER_MS = 3000;
const FAILED_MS = 500;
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
const MAX_SHUTTLE = 8;
const TRANSITION_LABELS = { fade: "Fade", slideUp: "Slide Up", slideLeft: "Slide Left", scalePop: "Scale Pop", blur: "Blur", wipe: "Wipe", circleIris: "Circle Iris" };
const ANIMATED_PROPS = ["x", "y", "scale", "rotation", "opacity"];
const KEYFRAME_COLORS = { x: "var(--kf-x)", y: "var(--kf-y)", scale: "var(--kf-scale)", rotation: "var(--kf-rotation)", opacity: "var(--kf-opacity)" };
const STYLE_PRESETS = [
  { id: "editorial-folio", name: "Editorial Folio", ground: "#f3ede2", accent: "#9e2a1f" },
  { id: "risograph-cobalt", name: "Risograph Cobalt", ground: "#f1ece0", accent: "#ff4f7b" },
  { id: "atelier-bloom", name: "Atelier Bloom", ground: "#fbf1ea", accent: "#ba4d69" },
  { id: "neobrutal-zine", name: "Neobrutal Zine", ground: "#ffe14a", accent: "#ff3b21" },
  { id: "broadside-poster", name: "Broadside Poster", ground: "#ece3cf", accent: "#d1241a" },
  { id: "signal-magazine", name: "Signal Magazine", ground: "#121110", accent: "#ff5b1f" },
  { id: "swiss-precision", name: "Swiss Precision", ground: "#ffffff", accent: "#e2001a" },
  { id: "drafting-vellum", name: "Drafting Vellum", ground: "#e9eeea", accent: "#b45224" },
  { id: "kinetic-broadcast", name: "Kinetic Broadcast", ground: "#0d0d0f", accent: "#c8ff2e" },
  { id: "tactile-candy", name: "Tactile Candy", ground: "#f2e8ff", accent: "#ff5fa2" },
];
const ICONS = {
  select: { d: "M3 2l10 7-4.5.6L6 14z", fill: true },
  text: { d: "M3 3h10v2.5h-3.75V13h-2.5V5.5H3z", fill: true },
  shape: "M2.5 2.5h11v11h-11z",
  hand: "M5 8V3.5a1 1 0 0 1 2 0V7m0-3.5a1 1 0 0 1 2 0V7m0-2.5a1 1 0 0 1 2 0V8m0-1a1 1 0 0 1 2 0v3c0 3-2 4.5-4.5 4.5S4.5 13 3.5 11L2.3 8.6a1 1 0 0 1 1.7-1L5 9.5",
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
function timecode(frame, fps) {
  const rate = Math.max(1, Math.round(fps));
  const count = Math.max(0, Math.floor(frame));
  const seconds = Math.floor(count / rate);
  return pad(Math.floor(seconds / 60)) + ":" + pad(seconds % 60) + "." + pad(count % rate);
}
function quantizeScale(value) {
  for (let i = 0; i < SCALE_STEPS.length; i++) {
    if (SCALE_STEPS[i] >= value - 1e-9) return SCALE_STEPS[i];
  }
  return MAX_SCALE;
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
  version: null, entry: "", compositions: [], selected: null, stateError: null,
  serverProps: {}, defaults: {}, values: {}, pendingProps: null, propsTimer: null, propsRequest: null,
  formKey: null, tracks: [], timelineKey: null, tracksHasSound: false, waveform: null, waveformKey: null, waves: [],
  picking: false, layersKey: null, layersTree: null, layersRequest: null, selectedNode: null, pendingNodeName: null,
  renderTimer: null, renderFor: null,
  filmstrip: false, thumbs: {}, thumbsKey: null, thumbQueue: [], thumbLoading: false, thumbNodes: {},
  frame: 0, playing: false, loop: false, rate: 1, inPoint: null, outPoint: null,
  zoom: "fit", pan: { x: 0, y: 0 }, checker: false, guides: false, snap: true, muted: false, volume: 1,
  pxPerFrame: null, playhead: null, shade: null,
  frameError: null, shownKey: null, inFlight: null, epoch: 0, retryAt: 0, retryTimer: null, unavailableSince: 0,
  audioKey: null, soundOk: true, anchorFrame: 0, anchorTime: 0, lastTick: 0, schedule: 0,
  console: [], consoleTotal: 0, consoleSeen: -1, tab: "edit", consoleOpen: false, consoleCount: -1, pickerKey: null,
  urlProps: null, urlFrame: null, urlComposition: null, scrubbing: null, statusTimer: null, qaRegion: null,
  tool: "select"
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
  if (app.zoom !== "fit") return app.zoom;
  const size = viewportSize();
  if (!(size.width > 0 && size.height > 0)) return 1;
  return Math.min(size.width / c.width, size.height / c.height);
}
function frameScale() {
  const dpr = window.devicePixelRatio || 1;
  return quantizeScale(Math.min(MAX_SCALE, displayFactor() * dpr));
}
function frameUrl(frame, scale, format) {
  const c = current();
  // why: the server caches frames per edits version; the e param keeps the browser's immutable cache honest
  return "/frame/" + app.version + "/" + encodeURIComponent(c.id) + "/" + frame + "." + format + "?scale=" + scale + "&e=" + editsVersion();
}
function displayFormat() {
  const c = current();
  return c && c.alpha ? "png" : "jpg";
}
function keyFor(frame, scale) {
  const c = current();
  return app.version + "|" + (c ? c.id : "") + "|" + scale + "|" + frame + "|e" + editsVersion();
}

function ensureFrame() {
  const c = current();
  if (!c || app.version === null) return;
  const scale = frameScale();
  const key = keyFor(app.frame, scale);
  if (app.shownKey === key) return;
  if (Date.now() < app.retryAt) {
    scheduleRetry();
    return;
  }
  const flight = app.inFlight;
  if (flight) {
    if (flight.key === key) return;
    if (!flight.aborted && (flight.epoch !== app.epoch || flight.version !== app.version || flight.selected !== app.selected)) {
      flight.aborted = true;
      flight.controller.abort();
    }
    return;
  }
  requestFrame(app.frame, scale, key);
}

function scheduleRetry() {
  if (app.retryTimer !== null) return;
  app.retryTimer = setTimeout(() => {
    app.retryTimer = null;
    ensureFrame();
  }, Math.max(0, app.retryAt - Date.now()));
}

function requestFrame(frame, scale, key) {
  const controller = new AbortController();
  const flight = { frame, key, scale, version: app.version, selected: app.selected, epoch: app.epoch, controller, aborted: false };
  app.inFlight = flight;
  const spinner = setTimeout(() => { $("spinner").hidden = false; }, SPINNER_MS);
  fetch(frameUrl(frame, scale, displayFormat()), { cache: "no-store", signal: controller.signal }).then((response) => {
    if (response.status === 410) {
      refreshState();
      return null;
    }
    if (!response.ok) {
      return response.json().catch(() => null).then((body) => {
        frameFailed(flight, body && body.error ? body.error : { code: "HTTP " + response.status, message: response.statusText });
        return null;
      });
    }
    return response.blob().then((blob) => {
      if (!flight.aborted && flight.version === app.version && flight.selected === app.selected) showFrame(blob, key);
      return null;
    });
  }).catch((error) => {
    if (flight.aborted) return;
    frameFailed(flight, { code: "NETWORK", message: String(error) });
  }).then(() => {
    clearTimeout(spinner);
    $("spinner").hidden = true;
    if (app.inFlight === flight) app.inFlight = null;
    renderError();
    ensureFrame();
  });
}

function frameFailed(flight, error) {
  if (flight.aborted || flight.version !== app.version || flight.selected !== app.selected) return;
  if (error.code === "ERR_EXACT_SUPERSEDED") {
    app.retryAt = Date.now() + SUPERSEDED_MS;
    return;
  }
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

function showFrame(blob, key) {
  const image = $("frame");
  const previous = image.getAttribute("data-url");
  const url = URL.createObjectURL(blob);
  image.src = url;
  image.hidden = false;
  image.setAttribute("data-url", url);
  if (previous) URL.revokeObjectURL(previous);
  app.shownKey = key;
  app.frameError = null;
  app.unavailableSince = 0;
  renderError();
  updateStill();
  if (editsLoaded() && studio.state.composition !== app.selected && !editsBusy()) loadEdits();
}

function renderError() {
  const error = app.stateError || app.frameError;
  $("error").hidden = !error;
  $("error-code").textContent = error ? error.code : "";
  $("error-message").textContent = error ? error.message : "";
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
  }
  syncAudio();
  updateTransport();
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
  $("timecode").textContent = c ? timecode(app.frame, fps()) : "00:00.00";
  $("frame-count").textContent = c ? "frame " + app.frame + " of " + total : "";
  $("frame").alt = c ? c.id + ", frame " + app.frame : "";
}

function updatePlayhead() {
  if (!app.playhead) return;
  const x = LABEL_WIDTH + app.frame * pxPerFrame();
  app.playhead.style.left = x + "px";
  if (app.playing) {
    const scroll = $("tl-scroll");
    const visibleLeft = scroll.scrollLeft + LABEL_WIDTH;
    const visibleRight = scroll.scrollLeft + scroll.clientWidth - 40;
    if (x > visibleRight || x < visibleLeft) scroll.scrollLeft = x - scroll.clientWidth * 0.3;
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

function updateZoomButtons() {
  const buttons = document.querySelectorAll("[data-zoom]");
  for (let i = 0; i < buttons.length; i++) {
    const value = buttons[i].getAttribute("data-zoom");
    buttons[i].setAttribute("aria-pressed", String(String(app.zoom) === value));
  }
  $("checker").setAttribute("aria-pressed", String(app.checker));
  $("safe").setAttribute("aria-pressed", String(app.guides));
  $("grid").setAttribute("aria-pressed", String(app.snap));
  const canvas = $("canvas");
  canvas.classList.toggle("checker", app.checker);
  canvas.classList.toggle("guides", app.guides);
  canvas.classList.toggle("grid", app.snap);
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
  const limitX = Math.max(0, (width - size.width) / 2);
  const limitY = Math.max(0, (height - size.height) / 2);
  app.pan.x = clamp(app.pan.x, -limitX, limitX);
  app.pan.y = clamp(app.pan.y, -limitY, limitY);
  canvas.style.width = width + "px";
  canvas.style.height = height + "px";
  canvas.style.left = (size.width - width) / 2 + app.pan.x + "px";
  canvas.style.top = (size.height - height) / 2 + app.pan.y + "px";
  const grid = $("grid-overlay");
  if (c.width > 0 && c.height > 0) {
    grid.style.backgroundSize = `${(24 / c.width) * 100}% ${(24 / c.height) * 100}%`;
  }
  layoutGizmo();
  layoutInlineEditor();
  ensureFrame();
}

function setZoom(value) {
  app.zoom = value;
  if (value === "fit") app.pan = { x: 0, y: 0 };
  app.epoch++;
  updateZoomButtons();
  layoutCanvas();
}

function buildPickers() {
  const select = $("composition");
  const key = app.compositions.map((c) => c.id).join("\n");
  if (key === app.pickerKey) return;
  app.pickerKey = key;
  select.textContent = "";
  app.compositions.forEach((c) => {
    const option = element("option", "", c.id);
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
  link.href = frameUrl(app.frame, 1, "png");
  link.setAttribute("download", c.id + "-" + app.frame + ".png");
}

function renderConsole() {
  if (app.consoleSeen < 0) app.consoleSeen = app.consoleTotal;
  if (app.consoleOpen) app.consoleSeen = app.consoleTotal;
  const unread = app.consoleTotal - app.consoleSeen;
  $("console-count").textContent = unread > 0 && !app.consoleOpen ? String(unread) : "";
  if (!app.consoleOpen) return;
  const pane = $("console");
  const scroller = pane.parentNode;
  const atBottom = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 24;
  if (app.consoleCount !== app.consoleTotal) {
    pane.textContent = app.console.join("\n");
    app.consoleCount = app.consoleTotal;
  }
  if (atBottom) scroller.scrollTop = scroller.scrollHeight;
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
  }
  if (name === "edit") renderEdit();
}

function setConsoleOpen(open) {
  app.consoleOpen = open;
  $("tab-console").setAttribute("aria-selected", String(open));
  $("panel-console").hidden = !open;
  if (open) {
    app.consoleCount = -1;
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

function setStatus(text, kind) {
  const status = $("status");
  status.textContent = text;
  status.className = "status" + (kind ? " " + kind : "");
  clearTimeout(app.statusTimer);
  if (text) app.statusTimer = setTimeout(() => { status.textContent = ""; status.className = "status"; }, 3200);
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

function renderCommand() {
  const c = current();
  if (!c) return "";
  const parts = ["nsh-motion", "render", "--out", shellQuote(c.id + ".mp4"), "--composition", shellQuote(c.id)];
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
    setPropsStatus("Saved to " + reply.body.path, "ok");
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
  app.consoleTotal = next.consoleTotal || 0;
  const newProps = next.props || {};
  const wanted = app.pendingProps;
  if (wanted !== null && sameJson(wanted, newProps)) {
    app.pendingProps = null;
    setPropsStatus("Applied", "ok");
  } else if (wanted !== null && next.error) {
    setPropsStatus("The build with these props failed", "bad");
  }
  app.serverProps = newProps;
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
  }
  if (app.urlFrame !== null && current()) {
    app.frame = clampFrame(app.urlFrame, duration());
    app.urlFrame = null;
  }
  buildPickers();
  $("composition").value = app.selected || "";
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
  $("empty").hidden = app.shownKey !== null || !!app.stateError || !!app.frameError;
  loadTimeline();
  layoutCanvas();
  replaceFrameUrl();
  ensureFrame();
  loadLayers();
  // why: the server's current composition follows the frames it renders, so the edits are refetched once it caught up
  if (!editsLoaded() && current()) loadEdits();
  if (editsLoaded() && studio.state.composition !== app.selected && !editsBusy()) loadEdits();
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
  if (document.fullscreenElement) {
    document.exitFullscreen();
  } else {
    $("viewport").requestFullscreen().catch(() => {});
  }
}

function toggleHelp() {
  const dialog = $("help-dialog");
  dialog.hidden = !dialog.hidden;
  if (!dialog.hidden) $("help-close").focus();
}

function isTextEntry(target) {
  if (!target) return false;
  if (target.isContentEditable) return true;
  if (target.tagName === "TEXTAREA" || target.tagName === "SELECT") return true;
  if (target.tagName === "INPUT") return ["checkbox", "button", "radio"].indexOf(target.type) < 0;
  return false;
}

function onKey(event) {
  const target = event.target;
  if (target && target.id === "inline-editor") return;
  if (handleModifierKey(event)) {
    event.preventDefault();
    return;
  }
  const key = event.key;
  if (key === "Escape" && isTextEntry(target)) {
    if (target.closest("#render-dialog") || target.closest("#help-dialog")) escapeTopMost();
    else target.blur();
    event.preventDefault();
    return;
  }
  if (isTextEntry(target)) return;
  const handled = plainKey(key, event.shiftKey, target);
  if (handled) event.preventDefault();
}

function plainKey(key, shift, target) {
  const jump = Math.max(1, Math.round(fps()));
  const lower = key.length === 1 ? key.toLowerCase() : key;
  if (lower === "v") setTool("select");
  else if (lower === "t") setTool("text");
  else if (lower === "r") setTool("shape");
  else if (lower === "h") setTool("hand");
  else if (lower === "c") setTool("razor");
  else if (lower === "s") { if (hasStudioSelection()) splitSelected(); else shuttle(0); }
  else if (lower === "j") shuttle(-1);
  else if (lower === "k") { pause(); setRate(1); }
  else if (lower === "l") shuttle(1);
  else if (lower === "b") { app.checker = !app.checker; updateZoomButtons(); }
  else if (lower === "g") { app.guides = !app.guides; updateZoomButtons(); storeFlag("studio.safe", app.guides); }
  else if (lower === "i") setPicking(!app.picking);
  else if (lower === "m") toggleMute();
  else if (lower === "o") toggleLoop();
  else if (lower === "f") toggleFullscreen();
  else if (key === "Delete" || key === "Backspace") deleteSelection();
  else if (key === "Enter" && hasStudioSelection()) openInlineEditor();
  else if (key === "Escape") { if (!escapeTopMost()) return false; }
  else if (key === " ") {
    if (target && (target.tagName === "BUTTON" || (target.tagName === "INPUT" && (target.type === "checkbox" || target.type === "radio")))) return false;
    togglePlay();
  } else if (key === "ArrowLeft") step(shift ? -10 : -1);
  else if (key === "ArrowRight") step(shift ? 10 : 1);
  else if (key === ",") step(-1);
  else if (key === ".") step(1);
  else if (key === "<") step(-jump);
  else if (key === ">") step(jump);
  else if (key === "Home") { pause(); seek(0); }
  else if (key === "End") toEnd();
  else if (key === "[") markIn();
  else if (key === "]") markOut();
  else if (key === "\\") clearMarks();
  else if (key === "+" || key === "=") zoomTimeline(ZOOM_STEP);
  else if (key === "-" || key === "_") zoomTimeline(1 / ZOOM_STEP);
  else if (key === "0") fitTimeline();
  else if (key === "?") toggleHelp();
  else return false;
  return true;
}

function handleModifierKey(event) {
  const mod = event.metaKey || event.ctrlKey;
  const lower = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  if (mod) {
    if (lower === "z") { if (event.shiftKey) redoEdits(); else undoEdits(); return true; }
    if (lower === "y" && event.ctrlKey) { redoEdits(); return true; }
    if (lower === "s") { saveEdits(); return true; }
    if (lower === "e") { exportVideo(); return true; }
    if (lower === "d") { duplicateSelection(); return true; }
    return false;
  }
  if (event.altKey && /^Arrow/.test(event.key)) {
    const by = event.shiftKey ? 10 : 1;
    if (event.key === "ArrowLeft") nudgeSelection(-by, 0);
    else if (event.key === "ArrowRight") nudgeSelection(by, 0);
    else if (event.key === "ArrowUp") nudgeSelection(0, -by);
    else if (event.key === "ArrowDown") nudgeSelection(0, by);
    else return false;
    return true;
  }
  return false;
}
