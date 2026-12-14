(function () {
"use strict";

var SCALE_STEPS = [0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4];
var MAX_SCALE = 4;
var ZOOM_LEVELS = { "0.5": 0.5, "1": 1, "2": 2 };
var LABEL_WIDTH = 246;
var TRACK_PADDING = 40;
var TICK_STEPS = [1, 2, 5, 10, 15, 30, 60, 90, 150, 300, 600, 900, 1800, 3600];
var MIN_TICK_PX = 72;
var MAX_PX_PER_FRAME = 60;
var ZOOM_STEP = 1.5;
var GAP_MS = 1000;
var SUPERSEDED_MS = 50;
var UNAVAILABLE_MS = 100;
var UNAVAILABLE_BANNER_MS = 3000;
var FAILED_MS = 500;
var PROPS_DEBOUNCE_MS = 220;
var STATE_POLL_MS = 2000;
var SPINNER_MS = 150;
var KIND_LABELS = { sequence: "SEQ", audio: "SND", video: "VID" };
var MAX_URL_PROPS = 4096;
var WAVEFORM_BUCKETS = 1200;
var FILMSTRIP_FRAMES = 12;
var FILMSTRIP_SCALE = 0.15;
var FILMSTRIP_RETRY_MS = 250;
var RENDER_POLL_MS = 400;
var JSON_HEADERS = { "Content-Type": "application/json" };
var RENDER_EXTENSIONS = { h264: "mp4", hevc: "mp4", prores4444: "mov", gif: "gif", webp: "webp" };

function $(id) { return document.getElementById(id); }
function element(tag, className, text) {
  var node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}
function clamp(value, low, high) { return Math.min(high, Math.max(low, value)); }
function pad(value) { return value < 10 ? "0" + value : "" + value; }
function sameJson(a, b) { return JSON.stringify(a) === JSON.stringify(b); }
function copyObject(value) { return JSON.parse(JSON.stringify(value)); }
function schemaDefaults(composition) {
  var out = {};
  var fields = composition && composition.schema && composition.schema.fields ? composition.schema.fields : {};
  Object.keys(fields).forEach(function (key) {
    if (Object.prototype.hasOwnProperty.call(fields[key], "default")) out[key] = copyObject(fields[key].default);
  });
  return out;
}
function merged(base, overrides) {
  var out = copyObject(base || {});
  var keys = Object.keys(overrides || {});
  for (var i = 0; i < keys.length; i++) out[keys[i]] = overrides[keys[i]];
  return out;
}
function shellQuote(text) { return "'" + String(text).split("'").join("'\\''") + "'"; }
function isPrimitive(value) { return value === null || typeof value !== "object"; }

function frameAt(startFrame, elapsedMs, fps, rate) { return startFrame + Math.floor((elapsedMs * fps * rate) / 1000); }
function mod(value, length) { return ((value % length) + length) % length; }
function playbackFrame(startFrame, elapsedMs, fps, rate, range, loop) {
  var length = range.last - range.first + 1;
  if (!(length >= 1)) return { frame: range.first, playing: false };
  var raw = frameAt(startFrame, elapsedMs, fps, rate);
  if (loop) return { frame: range.first + mod(raw - range.first, length), playing: true };
  if (raw > range.last) return { frame: range.last, playing: false };
  return { frame: Math.max(range.first, raw), playing: true };
}
function clampFrame(frame, duration) {
  var last = Math.floor(duration) - 1;
  if (!(last >= 0) || Number.isNaN(frame)) return 0;
  return Math.min(last, Math.max(0, Math.round(frame)));
}
function playRange(inPoint, outPoint, duration) {
  var first = inPoint === null ? 0 : clampFrame(inPoint, duration);
  var last = outPoint === null ? clampFrame(Infinity, duration) : clampFrame(outPoint, duration);
  return { first: first, last: Math.max(first, last) };
}
function timecode(frame, fps) {
  var rate = Math.max(1, Math.round(fps));
  var count = Math.max(0, Math.floor(frame));
  var seconds = Math.floor(count / rate);
  return pad(Math.floor(seconds / 60)) + ":" + pad(seconds % 60) + "." + pad(count % rate);
}
function quantizeScale(value) {
  for (var i = 0; i < SCALE_STEPS.length; i++) {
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
  var spaced = name.replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[_-]+/g, " ");
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}

var app = {
  version: null, entry: "", compositions: [], selected: null, stateError: null,
  serverProps: {}, defaults: {}, values: {}, pendingProps: null, propsTimer: null, propsRequest: null,
  formKey: null, tracks: [], timelineKey: null, tracksHasSound: false, waveform: null, waveformKey: null, waves: [],
  picking: false, layersKey: null, layersTree: null, layersRequest: null, selectedNode: null,
  renderTimer: null, renderFor: null,
  filmstrip: false, thumbs: {}, thumbsKey: null, thumbQueue: [], thumbLoading: false, thumbNodes: {},
  frame: 0, playing: false, loop: false, rate: 1, inPoint: null, outPoint: null,
  zoom: "fit", pan: { x: 0, y: 0 }, checker: false, guides: false, muted: false, volume: 1,
  pxPerFrame: null, playhead: null, shade: null,
  frameError: null, shownKey: null, inFlight: null, epoch: 0, retryAt: 0, retryTimer: null, unavailableSince: 0,
  audioKey: null, soundOk: true, anchorFrame: 0, anchorTime: 0, lastTick: 0, schedule: 0,
  console: [], consoleTotal: 0, consoleSeen: -1, tab: "props", consoleCount: -1, pickerKey: null,
  urlProps: null, urlFrame: null, urlComposition: null, scrubbing: null, statusTimer: null
};

function current() {
  for (var i = 0; i < app.compositions.length; i++) {
    if (app.compositions[i].id === app.selected) return app.compositions[i];
  }
  return app.compositions[0] || null;
}
function duration() { var c = current(); return c ? c.durationInFrames : 0; }
function fps() { var c = current(); return c ? c.fps : 30; }
function span() { return playRange(app.inPoint, app.outPoint, duration()); }
function viewportSize() {
  var viewport = $("viewport");
  return { width: viewport.clientWidth, height: viewport.clientHeight };
}
function displayFactor() {
  var c = current();
  if (!c) return 1;
  if (app.zoom !== "fit") return app.zoom;
  var size = viewportSize();
  if (!(size.width > 0 && size.height > 0)) return 1;
  return Math.min(size.width / c.width, size.height / c.height);
}
function frameScale() {
  var dpr = window.devicePixelRatio || 1;
  return quantizeScale(Math.min(MAX_SCALE, displayFactor() * dpr));
}
function frameUrl(frame, scale, format) {
  var c = current();
  return "/frame/" + app.version + "/" + encodeURIComponent(c.id) + "/" + frame + "." + format + "?scale=" + scale;
}
function displayFormat() {
  var c = current();
  return c && c.alpha ? "png" : "jpg";
}
function keyFor(frame, scale) {
  var c = current();
  return app.version + "|" + (c ? c.id : "") + "|" + scale + "|" + frame;
}

function ensureFrame() {
  var c = current();
  if (!c || app.version === null) return;
  var scale = frameScale();
  var key = keyFor(app.frame, scale);
  if (app.shownKey === key) return;
  if (Date.now() < app.retryAt) {
    scheduleRetry();
    return;
  }
  var flight = app.inFlight;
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
  app.retryTimer = setTimeout(function () {
    app.retryTimer = null;
    ensureFrame();
  }, Math.max(0, app.retryAt - Date.now()));
}

function requestFrame(frame, scale, key) {
  var controller = new AbortController();
  var flight = {
    frame: frame, key: key, scale: scale, version: app.version, selected: app.selected, epoch: app.epoch,
    controller: controller, aborted: false
  };
  app.inFlight = flight;
  var spinner = setTimeout(function () { $("spinner").hidden = false; }, SPINNER_MS);
  fetch(frameUrl(frame, scale, displayFormat()), { cache: "no-store", signal: controller.signal }).then(function (response) {
    if (response.status === 410) {
      refreshState();
      return null;
    }
    if (!response.ok) {
      return response.json().catch(function () { return null; }).then(function (body) {
        frameFailed(flight, body && body.error ? body.error : { code: "HTTP " + response.status, message: response.statusText });
        return null;
      });
    }
    return response.blob().then(function (blob) {
      if (!flight.aborted && flight.version === app.version && flight.selected === app.selected) showFrame(blob, key);
      return null;
    });
  }).catch(function (error) {
    if (flight.aborted) return;
    frameFailed(flight, { code: "NETWORK", message: String(error) });
  }).then(function () {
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
    var now = Date.now();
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
  var image = $("frame");
  var previous = image.getAttribute("data-url");
  var url = URL.createObjectURL(blob);
  image.src = url;
  image.hidden = false;
  image.setAttribute("data-url", url);
  if (previous) URL.revokeObjectURL(previous);
  app.shownKey = key;
  app.frameError = null;
  app.unavailableSince = 0;
  renderError();
  updateStill();
}

function renderError() {
  var error = app.stateError || app.frameError;
  $("error").hidden = !error;
  $("error-code").textContent = error ? error.code : "";
  $("error-message").textContent = error ? error.message : "";
  renderCodeFrame(error && error.frame ? error.frame : null);
  $("empty").hidden = app.shownKey !== null || !!error;
}

function renderCodeFrame(frame) {
  var box = $("error-frame");
  box.replaceChildren();
  box.hidden = !frame;
  if (!frame) return;
  frame.lines.forEach(function (row) {
    var line = element("div", row.current ? "code-row current" : "code-row");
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
  ensureFrame();
}

function anchor() {
  app.anchorFrame = app.frame;
  app.anchorTime = performance.now();
}

function tick(id) {
  if (id !== app.schedule || !app.playing) return;
  var now = performance.now();
  if (now - app.lastTick > GAP_MS) anchor();
  app.lastTick = now;
  var next = playbackFrame(app.anchorFrame, now - app.anchorTime, fps(), app.rate, span(), app.loop);
  setFrame(next.frame);
  if (!next.playing) {
    setPlaying(false);
    return;
  }
  requestAnimationFrame(function () { tick(id); });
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
  var range = span();
  if (app.frame < range.first || app.frame > range.last || (!app.loop && app.frame >= range.last)) {
    setFrame(range.first);
  }
  anchor();
  app.lastTick = performance.now();
  setPlaying(true);
  var id = ++app.schedule;
  ensureAudio();
  requestAnimationFrame(function () { tick(id); });
}

function pause() {
  if (!app.playing) return;
  setPlaying(false);
  replaceFrameUrl();
}

function togglePlay() { if (app.playing) pause(); else play(); }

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

function atEnd() { return !app.loop && app.frame >= span().last; }

function ensureAudio() {
  var c = current();
  if (!c || !app.tracksHasSound || !app.soundOk) return;
  var key = app.version + "|" + c.id;
  if (app.audioKey === key) return;
  app.audioKey = key;
  var audio = $("audio");
  audio.preload = "auto";
  audio.src = "/audio/" + app.version + "/" + encodeURIComponent(c.id) + ".wav";
  audio.load();
}

function syncAudio() {
  var audio = $("audio");
  audio.muted = app.muted;
  audio.volume = app.volume;
  audio.playbackRate = app.rate;
  if (!app.tracksHasSound || !app.soundOk || app.audioKey === null) return;
  var expected = app.frame / fps();
  var past = Number.isFinite(audio.duration) && expected >= audio.duration;
  if (app.playing && !past) {
    if (audio.paused || Math.abs(audio.currentTime - expected) > 0.15) audio.currentTime = expected;
    if (audio.paused) {
      var started = audio.play();
      if (started && started.catch) started.catch(function () {});
    }
  } else {
    if (!audio.paused) audio.pause();
    if (!past && Math.abs(audio.currentTime - expected) > 0.01) audio.currentTime = expected;
  }
}

function updateReadout() {
  var total = duration();
  var c = current();
  $("timecode").textContent = c ? timecode(app.frame, fps()) : "00:00.00";
  $("frame-count").textContent = c ? "frame " + app.frame + " of " + total : "";
  $("frame").alt = c ? c.id + ", frame " + app.frame : "";
}

function updatePlayhead() {
  if (!app.playhead) return;
  var x = LABEL_WIDTH + app.frame * pxPerFrame();
  app.playhead.style.left = x + "px";
  if (app.playing) {
    var scroll = $("tl-scroll");
    var visibleLeft = scroll.scrollLeft + LABEL_WIDTH;
    var visibleRight = scroll.scrollLeft + scroll.clientWidth - 40;
    if (x > visibleRight || x < visibleLeft) scroll.scrollLeft = x - scroll.clientWidth * 0.3;
  }
}

function updateMarks() {
  updateTransport();
  if (!app.shade) return;
  var ppf = pxPerFrame();
  var range = span();
  var hasIn = app.inPoint !== null;
  var hasOut = app.outPoint !== null;
  if (!hasIn && !hasOut) {
    app.shade.hidden = true;
  } else {
    app.shade.hidden = false;
    app.shade.style.left = LABEL_WIDTH + range.first * ppf + "px";
    app.shade.style.width = Math.max(2, (range.last - range.first + 1) * ppf) + "px";
  }
  var info = $("tl-info");
  var c = current();
  if (!c) {
    info.textContent = "";
    return;
  }
  var parts = [c.width + " x " + c.height, c.fps + " fps", c.durationInFrames + " frames"];
  if (hasIn || hasOut) parts.push("range " + range.first + " to " + range.last);
  info.textContent = parts.join("  |  ");
}

function updateTransport() {
  var play = $("play");
  play.textContent = app.playing ? "Pause" : "Play";
  play.setAttribute("aria-label", app.playing ? "Pause" : "Play");
  $("loop").setAttribute("aria-pressed", String(app.loop));
  $("mute").setAttribute("aria-pressed", String(app.muted));
  $("mute").textContent = app.muted ? "Muted" : "Sound";
  $("volume").value = String(app.volume);
  $("volume").disabled = !app.tracksHasSound;
  $("mute").disabled = !app.tracksHasSound;
  $("mark-in").setAttribute("aria-pressed", String(app.inPoint !== null));
  $("mark-out").setAttribute("aria-pressed", String(app.outPoint !== null));
  var buttons = document.querySelectorAll("[data-rate]");
  for (var i = 0; i < buttons.length; i++) {
    buttons[i].setAttribute("aria-pressed", String(Number(buttons[i].getAttribute("data-rate")) === app.rate));
  }
  var soundStatus = !app.tracksHasSound ? "No sound" : !app.soundOk ? "Sound unavailable" : "";
  $("sound-status").textContent = soundStatus;
  updateReadout();
}

function updateZoomButtons() {
  var buttons = document.querySelectorAll("[data-zoom]");
  for (var i = 0; i < buttons.length; i++) {
    var value = buttons[i].getAttribute("data-zoom");
    buttons[i].setAttribute("aria-pressed", String(String(app.zoom) === value));
  }
  $("checker").setAttribute("aria-pressed", String(app.checker));
  $("guides").setAttribute("aria-pressed", String(app.guides));
  var canvas = $("canvas");
  canvas.classList.toggle("checker", app.checker);
  canvas.classList.toggle("guides", app.guides);
}

function layoutCanvas() {
  var c = current();
  var canvas = $("canvas");
  var size = viewportSize();
  if (!c || !(size.width > 0)) return;
  var factor = displayFactor();
  var width = c.width * factor;
  var height = c.height * factor;
  var limitX = Math.max(0, (width - size.width) / 2);
  var limitY = Math.max(0, (height - size.height) / 2);
  app.pan.x = clamp(app.pan.x, -limitX, limitX);
  app.pan.y = clamp(app.pan.y, -limitY, limitY);
  canvas.style.width = width + "px";
  canvas.style.height = height + "px";
  canvas.style.left = (size.width - width) / 2 + app.pan.x + "px";
  canvas.style.top = (size.height - height) / 2 + app.pan.y + "px";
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
  var select = $("composition");
  var key = app.compositions.map(function (c) { return c.id; }).join("\n");
  if (key === app.pickerKey) return;
  app.pickerKey = key;
  select.textContent = "";
  app.compositions.forEach(function (c) {
    var option = element("option", "", c.id);
    option.value = c.id;
    select.appendChild(option);
  });
  select.hidden = app.compositions.length < 2;
}

function updateEntry() {
  var entry = $("entry");
  entry.textContent = app.entry;
  entry.title = app.entry;
}

function updateStill() {
  var c = current();
  var link = $("still");
  if (!c || app.version === null) {
    link.removeAttribute("href");
    return;
  }
  link.href = frameUrl(app.frame, 1, "png");
  link.setAttribute("download", c.id + "-" + app.frame + ".png");
}

function renderConsole() {
  if (app.consoleSeen < 0) app.consoleSeen = app.consoleTotal;
  if (app.tab === "console") app.consoleSeen = app.consoleTotal;
  var unread = app.consoleTotal - app.consoleSeen;
  $("console-count").textContent = unread > 0 && app.tab !== "console" ? String(unread) : "";
  if (app.tab !== "console") return;
  var pane = $("console");
  var scroller = pane.parentNode;
  var atBottom = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 24;
  if (app.consoleCount !== app.consoleTotal) {
    pane.textContent = app.console.join("\n");
    app.consoleCount = app.consoleTotal;
  }
  if (atBottom) scroller.scrollTop = scroller.scrollHeight;
}

function setTab(name) {
  app.tab = name;
  ["props", "layers", "console"].forEach(function (tab) {
    $("tab-" + tab).setAttribute("aria-selected", String(name === tab));
    $("panel-" + tab).hidden = name !== tab;
  });
  if (name === "layers") loadLayers();
  if (name === "console") {
    app.consoleCount = -1;
    renderConsole();
  }
}

function inspectUrl(point) {
  var c = current();
  var url = "/api/inspect/" + app.version + "/" + encodeURIComponent(c.id) + "/" + app.frame;
  if (point) url += "?x=" + point.x.toFixed(2) + "&y=" + point.y.toFixed(2);
  return url;
}

function resetLayers() {
  if (app.layersRequest) app.layersRequest.abort();
  app.layersRequest = null;
  app.layersKey = null;
  app.layersTree = null;
  app.selectedNode = null;
  $("highlight").hidden = true;
  $("layer-detail").hidden = true;
  $("layer-detail").textContent = "";
  $("layers").textContent = "";
  $("layers-status").textContent = "Pause on a frame to see its layers.";
}

function layersWanted() { return (app.tab === "layers" || app.picking) && !app.playing && !app.scrubbing; }

function loadLayers(point) {
  var c = current();
  if (!c || app.version === null || (!point && !layersWanted())) return;
  var key = app.version + "|" + c.id + "|" + app.frame;
  if (!point && app.layersKey === key) return;
  if (app.layersRequest) app.layersRequest.abort();
  var controller = new AbortController();
  app.layersRequest = controller;
  app.layersKey = key;
  $("layers-status").textContent = "Reading the layers of frame " + app.frame;
  fetch(inspectUrl(point), { cache: "no-store", signal: controller.signal }).then(function (response) {
    return response.json().then(function (body) { return { ok: response.ok, body: body }; });
  }).then(function (reply) {
    if (app.layersRequest !== controller) return;
    app.layersRequest = null;
    if (!reply.ok) {
      app.layersKey = null;
      $("layers-status").textContent = reply.body.error ? reply.body.error.message : "The layers could not be read";
      return;
    }
    var keep = app.selectedNode && app.layersTree && app.layersTree.frame === reply.body.frame ? app.selectedNode.id : null;
    app.layersTree = reply.body;
    if (point) selectNode(reply.body.hit, true);
    else selectNode(keep, false);
    renderLayers();
  }).catch(function (error) {
    if (controller.signal.aborted) return;
    app.layersKey = null;
    $("layers-status").textContent = String(error);
  });
}

function nodeLabel(node) {
  if (node.text) return node.text;
  if (node.color) return node.color;
  return node.kind;
}

function renderLayers() {
  var list = $("layers");
  list.textContent = "";
  var tree = app.layersTree;
  if (!tree) return;
  $("layers-status").textContent = tree.nodes.length + " layers in frame " + tree.frame + (app.picking ? ". Click the frame to select one." : "");
  tree.nodes.forEach(function (node) {
    var row = element("button", "layer-row");
    row.type = "button";
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(!!app.selectedNode && app.selectedNode.id === node.id));
    row.style.paddingLeft = 6 + node.depth * 12 + "px";
    row.appendChild(element("span", "layer-kind", node.kind));
    if (node.color) {
      var swatch = element("span", "layer-swatch");
      swatch.style.background = node.color;
      row.appendChild(swatch);
    }
    row.appendChild(element("span", "layer-name", nodeLabel(node)));
    if (node.bounds) row.appendChild(element("span", "layer-size", Math.round(node.bounds.w) + " x " + Math.round(node.bounds.h)));
    row.addEventListener("click", function () { selectNode(node.id, true); });
    list.appendChild(row);
  });
  var selected = list.querySelector('[aria-selected="true"]');
  if (selected && selected.scrollIntoView) selected.scrollIntoView({ block: "nearest" });
}

function selectNode(id, post) {
  var tree = app.layersTree;
  var node = tree && id !== null && id !== undefined ? tree.nodes[id] || null : null;
  app.selectedNode = node;
  showHighlight();
  var detail = $("layer-detail");
  detail.hidden = !node;
  detail.textContent = node ? JSON.stringify(node, null, 2) : "";
  var rows = $("layers").children;
  for (var i = 0; i < rows.length; i++) rows[i].setAttribute("aria-selected", String(!!node && i === node.id));
  if (post) postSelection(node);
}

function showHighlight() {
  var c = current();
  var box = $("highlight");
  var node = app.selectedNode;
  var visible = !!(c && node && node.bounds && app.layersTree && app.layersTree.frame === app.frame);
  box.hidden = !visible;
  if (!visible) return;
  box.style.left = (node.bounds.x / c.width) * 100 + "%";
  box.style.top = (node.bounds.y / c.height) * 100 + "%";
  box.style.width = (node.bounds.w / c.width) * 100 + "%";
  box.style.height = (node.bounds.h / c.height) * 100 + "%";
}

function postSelection(node) {
  var c = current();
  var body = node && c ? { composition: c.id, version: app.version, frame: app.layersTree.frame, node: node } : null;
  fetch("/api/selection", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).catch(function () {});
}

function setPicking(on) {
  app.picking = on;
  $("pick").setAttribute("aria-pressed", String(on));
  $("viewport").classList.toggle("picking", on);
  if (on) {
    pause();
    setTab("layers");
  }
  renderLayers();
}

function pickAt(event) {
  var c = current();
  var rect = $("canvas").getBoundingClientRect();
  if (!c || !(rect.width > 0) || !(rect.height > 0)) return;
  var x = ((event.clientX - rect.left) / rect.width) * c.width;
  var y = ((event.clientY - rect.top) / rect.height) * c.height;
  if (x < 0 || y < 0 || x > c.width || y > c.height) return;
  pause();
  loadLayers({ x: x, y: y });
}

function setStatus(text, kind) {
  var status = $("status");
  status.textContent = text;
  status.className = "status" + (kind ? " " + kind : "");
  clearTimeout(app.statusTimer);
  if (text) app.statusTimer = setTimeout(function () { status.textContent = ""; }, 3200);
}

function setPropsStatus(text, kind) {
  var node = $("props-status");
  node.textContent = text;
  node.className = "status" + (kind ? " " + kind : "");
}

function copyText(text, done) {
  function fallback() {
    var area = element("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    var ok = false;
    try { ok = document.execCommand("copy"); } catch (error) { ok = false; }
    area.remove();
    done(ok);
  }
  if (navigator.clipboard && window.isSecureContext) {
    navigator.clipboard.writeText(text).then(function () { done(true); }, fallback);
  } else {
    fallback();
  }
}

function changedProps() {
  var source = app.pendingProps !== null ? app.pendingProps : app.serverProps;
  var out = {};
  Object.keys(source).forEach(function (key) {
    if (!sameJson(source[key], app.defaults[key])) out[key] = source[key];
  });
  return out;
}

function renderCommand() {
  var c = current();
  if (!c) return "";
  var parts = ["nsh-motion", "render", "--out", shellQuote(c.id + ".mp4"), "--composition", shellQuote(c.id)];
  if (app.inPoint !== null || app.outPoint !== null) {
    var range = span();
    parts.push("--frames", shellQuote(range.first + "-" + range.last));
  }
  var props = changedProps();
  if (Object.keys(props).length) parts.push("--props", shellQuote(JSON.stringify(props)));
  parts.push(shellQuote(app.entry));
  return parts.join(" ");
}

function replaceFrameUrl() {
  var c = current();
  if (!c) return;
  var params = ["composition=" + encodeURIComponent(c.id), "frame=" + app.frame];
  if (Object.keys(app.serverProps).length) {
    var encoded = encodeURIComponent(JSON.stringify(app.serverProps));
    if (encoded.length <= MAX_URL_PROPS) params.push("props=" + encoded);
  }
  var search = "?" + params.join("&");
  if (search !== window.location.search) history.replaceState(null, "", search);
}

function valueAt(path) {
  var holder = app.values;
  for (var i = 0; i < path.length; i++) {
    if (holder === null || typeof holder !== "object") return undefined;
    holder = holder[path[i]];
  }
  return holder;
}

function setAt(path, value) {
  var holder = app.values;
  for (var i = 0; i < path.length - 1; i++) {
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
  var body = JSON.stringify(app.pendingProps);
  if (app.propsRequest) app.propsRequest.abort();
  var controller = new AbortController();
  app.propsRequest = controller;
  fetch("/api/props", { method: "POST", headers: JSON_HEADERS, body: body, cache: "no-store", signal: controller.signal }).then(function (response) {
    return response.json().then(function (reply) {
      if (!response.ok) {
        app.pendingProps = null;
        setPropsStatus(reply.error ? reply.error.message : "Props were refused", "bad");
        return;
      }
      setPropsStatus("Building", "");
    });
  }).catch(function (error) {
    if (controller.signal.aborted) return;
    app.pendingProps = null;
    setPropsStatus(String(error), "bad");
  });
}

function saveProps() {
  var c = current();
  if (!c) return;
  setPropsStatus("Saving", "");
  var body = JSON.stringify({ composition: c.id, props: app.values });
  fetch("/api/props/save", { method: "POST", headers: JSON_HEADERS, body: body, cache: "no-store" }).then(function (response) {
    return response.json().then(function (reply) { return { ok: response.ok, body: reply }; });
  }).then(function (reply) {
    if (!reply.ok) {
      setPropsStatus(reply.body.error ? reply.body.error.message : "The props were not saved", "bad");
      return;
    }
    setPropsStatus("Saved to " + reply.body.path, "ok");
    $("props-status").title = reply.body.path;
  }, function (error) {
    setPropsStatus(String(error), "bad");
  });
}

function withExtension(path, extension) {
  var slash = path.lastIndexOf("/");
  var dot = path.lastIndexOf(".");
  return (dot > slash ? path.slice(0, dot) : path) + "." + extension;
}

function openRender() {
  var c = current();
  if (!c) return;
  var codec = $("render-codec").value;
  if (app.renderFor !== c.id || !$("render-output").value) {
    app.renderFor = c.id;
    $("render-output").value = "out/" + c.id + "." + RENDER_EXTENSIONS[codec];
  }
  var marked = app.inPoint !== null || app.outPoint !== null;
  var range = span();
  $("render-range-marks").disabled = !marked;
  if (!marked) document.querySelector('input[name="render-range"][value="all"]').checked = true;
  $("render-range-label").textContent = marked ? "In to out (" + range.first + " to " + range.last + ")" : "In to out (set with [ and ])";
  $("render-dialog").hidden = false;
  $("render-output").focus();
  pollRender();
}

function closeRender() { $("render-dialog").hidden = true; }

function startRender() {
  var c = current();
  if (!c) return;
  var marks = document.querySelector('input[name="render-range"]:checked').value === "marks";
  var range = span();
  var body = {
    composition: c.id,
    output: $("render-output").value.trim(),
    codec: $("render-codec").value,
    scale: Number($("render-scale").value),
    draft: $("render-draft").checked,
    frames: marks ? { first: range.first, last: range.last } : null,
    props: app.values
  };
  $("render-status").textContent = "Starting";
  $("render-status").className = "status render-note";
  fetch("/api/render", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).then(function (response) {
    return response.json().then(function (reply) { return { ok: response.ok, body: reply }; });
  }).then(function (reply) {
    if (!reply.ok) {
      showRenderError(reply.body.error ? reply.body.error.message : "The render did not start");
      return;
    }
    showRender(reply.body);
    pollRender();
  }, function (error) { showRenderError(String(error)); });
}

function showRenderError(message) {
  $("render-status").textContent = message;
  $("render-status").className = "status render-note bad";
}

function pollRender() {
  clearTimeout(app.renderTimer);
  fetch("/api/render/status", { cache: "no-store" }).then(function (response) { return response.json(); }).then(function (status) {
    showRender(status);
    if (status.state === "running") app.renderTimer = setTimeout(pollRender, RENDER_POLL_MS);
  }, function () {});
}

function showRender(status) {
  var running = status.state === "running";
  var progress = $("render-progress");
  progress.hidden = status.state === "idle";
  progress.value = status.total > 0 ? status.frame / status.total : 0;
  $("render-start").disabled = running;
  $("render-cancel").hidden = !running;
  var download = $("render-download");
  download.hidden = status.state !== "done";
  if (status.state === "done") {
    download.href = "/api/render/file?id=" + status.id;
    download.setAttribute("download", status.output.split("/").pop());
  }
  var note = $("render-status");
  note.className = "status render-note" + (status.state === "failed" ? " bad" : status.state === "done" ? " ok" : "");
  if (running) note.textContent = "Rendering " + status.output + ": frame " + status.frame + " of " + status.total;
  else if (status.state === "done") note.textContent = "Rendered " + status.output;
  else if (status.state === "failed") note.textContent = status.error || "The render failed";
  else if (status.state === "cancelled") note.textContent = "The render of " + status.output + " was stopped";
  else note.textContent = "";
}

function syncFormWithState() {
  var c = current();
  var schema = c ? c.schema : null;
  var key = JSON.stringify(schema || null) + "|" + (c ? c.id : "") + "|" + JSON.stringify(app.defaults);
  var fields = schema && schema.type === "object" && schema.fields ? schema.fields : null;
  $("props-empty").hidden = fields !== null;
  if (key !== app.formKey) {
    app.formKey = key;
    buildForm(fields);
  }
}

function buildForm(fields) {
  var form = $("props-form");
  form.textContent = "";
  if (fields === null) return;
  renderFields(form, fields, []);
}

function renderFields(container, fields, path) {
  Object.keys(fields).forEach(function (name) {
    var definition = fields[name];
    var fieldPath = path.concat([name]);
    if (definition.type === "object" && definition.fields) {
      var set = element("fieldset", "fieldset");
      set.appendChild(element("legend", "", humanize(name)));
      renderFields(set, definition.fields, fieldPath);
      container.appendChild(set);
      return;
    }
    container.appendChild(fieldRow(name, definition, fieldPath));
  });
}

function fieldRow(name, definition, path) {
  var row = element("div", "field");
  var head = element("div", "field-head");
  head.appendChild(element("span", "field-name", humanize(name)));
  head.appendChild(element("span", "field-kind", definition.type === "enum" ? "choice" : definition.multiline ? "text" : definition.type));
  row.appendChild(head);
  if (definition.description) row.appendChild(element("p", "field-note", definition.description));
  var value = valueAt(path);
  if (value === undefined) value = definition.default;
  row.appendChild(controlFor(definition, value, path));
  return row;
}

function controlFor(definition, value, path) {
  var wrap = element("div", "control");
  var commit = function (next) { setAt(path, next); };
  switch (definition.type) {
    case "number": return numberControl(wrap, definition, value === undefined ? 0 : value, commit, humanize(path[path.length - 1]));
    case "boolean": return booleanControl(wrap, value === true, commit);
    case "enum": return enumControl(wrap, definition, value, commit);
    case "color": return colorControl(wrap, value, commit);
    case "string": return stringControl(wrap, definition, value === undefined ? "" : value, commit);
    case "array": return arrayControl(definition, Array.isArray(value) ? value : [], commit);
    default: return jsonControl(wrap, value === undefined ? null : value, commit);
  }
}

function numberControl(wrap, definition, value, commit, label) {
  var low = typeof definition.min === "number" ? definition.min : value < 0 ? value * 2 : 0;
  var high = typeof definition.max === "number" ? definition.max : Math.max(100, value * 2);
  low = Math.min(low, value);
  high = Math.max(high, value);
  var step = definition.integer ? 1 : niceStep(high - low);
  var slider = element("input");
  slider.type = "range";
  slider.min = String(low);
  slider.max = String(high);
  slider.step = String(step);
  slider.value = String(value);
  slider.setAttribute("aria-label", label);
  var number = element("input");
  number.type = "number";
  number.step = String(step);
  if (typeof definition.min === "number") number.min = String(definition.min);
  if (typeof definition.max === "number") number.max = String(definition.max);
  number.value = String(value);
  slider.addEventListener("input", function () {
    number.value = slider.value;
    commit(Number(slider.value));
  });
  number.addEventListener("change", function () {
    var next = number.value.trim() === "" ? NaN : Number(number.value);
    if (!Number.isFinite(next)) {
      number.value = slider.value;
      return;
    }
    var bounded = clamp(next, typeof definition.min === "number" ? definition.min : -Infinity, typeof definition.max === "number" ? definition.max : Infinity);
    if (definition.integer) bounded = Math.round(bounded);
    number.value = String(bounded);
    slider.value = String(clamp(bounded, low, high));
    commit(bounded);
  });
  wrap.appendChild(slider);
  wrap.appendChild(number);
  return wrap;
}

function booleanControl(wrap, value, commit) {
  var box = element("input");
  box.type = "checkbox";
  box.checked = value;
  var state = element("span", "value", value ? "on" : "off");
  box.addEventListener("change", function () {
    state.textContent = box.checked ? "on" : "off";
    commit(box.checked);
  });
  wrap.appendChild(box);
  wrap.appendChild(state);
  return wrap;
}

function enumControl(wrap, definition, value, commit) {
  var select = element("select");
  var options = Array.isArray(definition.values) ? definition.values : [];
  options.forEach(function (option) {
    var node = element("option", "", String(option));
    node.value = String(option);
    select.appendChild(node);
  });
  select.value = options.indexOf(value) >= 0 ? String(value) : String(options[0]);
  select.addEventListener("change", function () { commit(select.value); });
  wrap.appendChild(select);
  return wrap;
}

function colorControl(wrap, value, commit) {
  var text = typeof value === "string" ? value : "";
  var swatch = element("input");
  swatch.type = "color";
  var hex = /^#[0-9a-fA-F]{6}$/.test(text);
  swatch.disabled = !hex;
  if (hex) swatch.value = text.toLowerCase();
  var field = element("input");
  field.type = "text";
  field.value = text;
  field.spellcheck = false;
  swatch.addEventListener("input", function () {
    field.value = swatch.value;
    commit(swatch.value);
  });
  field.addEventListener("change", function () {
    field.classList.remove("invalid");
    if (/^#[0-9a-fA-F]{6}$/.test(field.value)) swatch.value = field.value.toLowerCase();
    swatch.disabled = !/^#[0-9a-fA-F]{6}$/.test(field.value);
    commit(field.value);
  });
  wrap.appendChild(swatch);
  wrap.appendChild(field);
  return wrap;
}

function stringControl(wrap, definition, value, commit) {
  var field = element(definition.multiline ? "textarea" : "input");
  if (definition.multiline) {
    field.className = "prose";
    field.rows = typeof definition.rows === "number" ? definition.rows : 4;
  } else {
    field.type = "text";
  }
  field.value = String(value);
  if (typeof definition.maxLength === "number") field.maxLength = definition.maxLength;
  field.spellcheck = false;
  field.addEventListener("change", function () { commit(field.value); });
  wrap.appendChild(field);
  return wrap;
}

function arrayControl(definition, items, commit) {
  var list = element("div", "list");
  var itemDefinition = definition.items || { type: "string" };
  var maxItems = typeof definition.maxItems === "number" ? definition.maxItems : Infinity;
  var current = items.slice();
  function save() {
    commit(current.slice());
    draw();
  }
  function draw() {
    list.textContent = "";
    current.forEach(function (item, index) {
      var line = element("div", "list-item");
      line.appendChild(itemEditor(itemDefinition, item, function (next) {
        current[index] = next;
        commit(current.slice());
      }));
      var remove = element("button", "btn icon", "x");
      remove.type = "button";
      remove.setAttribute("aria-label", "Remove item " + (index + 1));
      remove.addEventListener("click", function () {
        current.splice(index, 1);
        save();
      });
      line.appendChild(remove);
      list.appendChild(line);
    });
    var add = element("button", "btn", "Add item");
    add.type = "button";
    add.disabled = current.length >= maxItems;
    add.addEventListener("click", function () {
      current.push(defaultItem(itemDefinition));
      save();
    });
    list.appendChild(add);
  }
  draw();
  var wrap = element("div", "control");
  wrap.appendChild(list);
  return wrap;
}

function defaultItem(definition) {
  if (definition.default !== undefined) return copyObject(definition.default);
  if (definition.type === "number") return 0;
  if (definition.type === "boolean") return false;
  if (definition.type === "enum" && Array.isArray(definition.values) && definition.values.length) return definition.values[0];
  if (definition.type === "color") return "#ffffff";
  if (definition.type === "object") return {};
  return "";
}

function multilineItem(definition, item, commit) {
  var area = element("textarea", "prose");
  area.rows = typeof definition.rows === "number" ? definition.rows : 3;
  area.value = String(item);
  area.addEventListener("change", function () { commit(area.value); });
  return area;
}

function itemEditor(definition, item, commit) {
  if (definition.type === "string" && definition.multiline && isPrimitive(item)) return multilineItem(definition, item, commit);
  if (isPrimitive(item) && (definition.type === "string" || definition.type === "number" || definition.type === "enum" || definition.type === "color")) {
    var field = element("input");
    field.type = definition.type === "number" ? "number" : "text";
    field.value = String(item);
    field.addEventListener("change", function () {
      commit(definition.type === "number" ? Number(field.value) : field.value);
    });
    return field;
  }
  var area = element("textarea");
  area.value = JSON.stringify(item, null, 2);
  area.spellcheck = false;
  area.addEventListener("change", function () {
    try {
      commit(JSON.parse(area.value));
      area.classList.remove("invalid");
    } catch (error) {
      area.classList.add("invalid");
    }
  });
  return area;
}

function jsonControl(wrap, value, commit) {
  var area = element("textarea");
  area.value = JSON.stringify(value, null, 2);
  area.spellcheck = false;
  area.addEventListener("change", function () {
    try {
      commit(JSON.parse(area.value));
      area.classList.remove("invalid");
    } catch (error) {
      area.classList.add("invalid");
    }
  });
  wrap.appendChild(area);
  return wrap;
}

function syncValues() {
  var next = merged(app.defaults, app.serverProps);
  if (app.pendingProps === null) {
    if (!sameJson(next, app.values)) app.values = next;
  }
}

function applyState(next) {
  var changed = next.version !== app.version;
  app.version = next.version;
  app.entry = next.entry || "";
  app.compositions = next.compositions || [];
  app.stateError = next.error || null;
  app.console = next.console || [];
  app.consoleTotal = next.consoleTotal || 0;
  var newProps = next.props || {};
  var wanted = app.pendingProps;
  if (wanted !== null && sameJson(wanted, newProps)) {
    app.pendingProps = null;
    setPropsStatus("Applied", "ok");
  } else if (wanted !== null && next.error) {
    setPropsStatus("The build with these props failed", "bad");
  }
  app.serverProps = newProps;
  var stillThere = app.compositions.some(function (c) { return c.id === app.selected; });
  if (!stillThere) {
    app.epoch++;
    app.selected = app.urlComposition && app.compositions.some(function (c) { return c.id === app.urlComposition; })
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
    var pending = app.urlProps;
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
}

function refreshState() {
  return fetch("/api/state", { cache: "no-store" }).then(function (response) {
    return response.json();
  }).then(applyState, function (error) {
    app.stateError = { code: "NETWORK", message: String(error) };
    renderError();
  });
}

function loadTimeline() {
  var c = current();
  if (!c || app.version === null) return;
  var key = app.version + "|" + c.id;
  if (app.timelineKey === key) return;
  app.timelineKey = key;
  fetch("/api/timeline/" + app.version + "/" + encodeURIComponent(c.id), { cache: "no-store" }).then(function (response) {
    if (!response.ok) return null;
    return response.json();
  }).then(function (timeline) {
    if (app.timelineKey !== key) return;
    if (timeline === null) {
      app.tracks = [];
      app.tracksHasSound = false;
      updateTransport();
      renderTimeline();
      return;
    }
    app.tracks = timeline.tracks || [];
    app.tracksHasSound = app.tracks.some(function (track) { return track.sound === true; });
    loadWaveform();
    app.defaults = merged(schemaDefaults(c), timeline.defaults || {});
    syncValues();
    syncFormWithState();
    updateTransport();
    renderTimeline();
  }, function () {
    if (app.timelineKey === key) app.timelineKey = null;
  });
}

function loadWaveform() {
  var c = current();
  if (!c || app.version === null || !app.tracks.some(function (track) { return track.sound === true; })) return;
  var key = app.version + "|" + c.id;
  if (app.waveformKey === key) return;
  app.waveformKey = key;
  app.waveform = null;
  fetch("/api/waveform/" + app.version + "/" + encodeURIComponent(c.id) + "?buckets=" + WAVEFORM_BUCKETS, { cache: "no-store" }).then(function (response) {
    return response.ok ? response.json() : null;
  }).then(function (waveform) {
    if (app.waveformKey !== key) return;
    app.waveform = waveform;
    drawWaves();
  }, function () {
    if (app.waveformKey === key) app.waveformKey = null;
  });
}

function drawWaves() {
  var waveform = app.waveform;
  app.waves.forEach(function (wave) {
    var canvas = wave.canvas;
    var width = canvas.clientWidth;
    var height = canvas.clientHeight;
    if (!waveform || !(width > 0) || !(height > 0)) return;
    var dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    var context = canvas.getContext("2d");
    context.setTransform(dpr, 0, 0, dpr, 0, 0);
    context.clearRect(0, 0, width, height);
    var peaks = waveform.buckets || [];
    var rms = waveform.rms || [];
    var seconds = waveform.durationSeconds;
    if (!peaks.length || !(seconds > 0)) return;
    var loudest = peaks.reduce(function (most, peak) { return Math.max(most, peak); }, 0);
    var gain = 1 / Math.max(loudest, 0.05);
    var startS = wave.start / wave.fps;
    var spanS = Math.max(0, (wave.end - wave.start) / wave.fps);
    var middle = height / 2;
    for (var x = 0; x < width; x++) {
      var from = Math.floor(((startS + (x / width) * spanS) / seconds) * peaks.length);
      var to = Math.max(from + 1, Math.floor(((startS + ((x + 1) / width) * spanS) / seconds) * peaks.length));
      if (from >= peaks.length) break;
      var peak = 0;
      var level = 0;
      for (var i = Math.max(0, from); i < Math.min(to, peaks.length); i++) {
        peak = Math.max(peak, peaks[i]);
        level = Math.max(level, rms[i] || 0);
      }
      peak = Math.min(1, peak * gain);
      level = Math.min(1, level * gain);
      context.fillStyle = "rgba(6, 30, 26, 0.45)";
      context.fillRect(x, middle - peak * middle, 1, Math.max(1, peak * height));
      context.fillStyle = "rgba(6, 30, 26, 0.85)";
      context.fillRect(x, middle - level * middle, 1, Math.max(1, level * height));
    }
  });
}

function filmstripFrames(total) {
  var count = Math.min(FILMSTRIP_FRAMES, total);
  var frames = [];
  for (var i = 0; i < count; i++) frames.push(Math.floor((i * total) / count));
  return frames;
}

function filmstripRow(ppf, total) {
  var c = current();
  var key = app.version + "|" + c.id;
  if (app.thumbsKey !== key) {
    Object.keys(app.thumbs).forEach(function (frame) { URL.revokeObjectURL(app.thumbs[frame]); });
    app.thumbs = {};
    app.thumbQueue = [];
    app.thumbsKey = key;
  }
  var row = element("div", "tl-row film");
  var label = element("div", "tl-label");
  label.appendChild(element("span", "name", "Filmstrip"));
  row.appendChild(label);
  var lane = element("div", "tl-track");
  var frames = filmstripFrames(total);
  app.thumbNodes = {};
  frames.forEach(function (frame, index) {
    var next = index + 1 < frames.length ? frames[index + 1] : total;
    var image = element("img", "tl-thumb");
    image.alt = "frame " + frame;
    image.style.left = frame * ppf + "px";
    image.style.width = Math.max(4, (next - frame) * ppf - 2) + "px";
    if (app.thumbs[frame]) image.src = app.thumbs[frame];
    else if (app.thumbQueue.indexOf(frame) < 0) app.thumbQueue.push(frame);
    app.thumbNodes[frame] = image;
    lane.appendChild(image);
  });
  row.appendChild(lane);
  loadThumbs();
  return row;
}

function loadThumbs() {
  if (app.thumbLoading || !app.filmstrip || !app.thumbQueue.length) return;
  if (app.playing || app.scrubbing) {
    setTimeout(loadThumbs, FILMSTRIP_RETRY_MS);
    return;
  }
  var c = current();
  if (!c || app.version === null) return;
  var key = app.thumbsKey;
  var frame = app.thumbQueue[0];
  app.thumbLoading = true;
  fetch(frameUrl(frame, FILMSTRIP_SCALE, "jpg"), { cache: "no-store" }).then(function (response) {
    if (response.status === 503) return null;
    app.thumbQueue.shift();
    return response.ok ? response.blob() : null;
  }).then(function (blob) {
    app.thumbLoading = false;
    if (app.thumbsKey !== key) return;
    if (blob) {
      app.thumbs[frame] = URL.createObjectURL(blob);
      if (app.thumbNodes[frame]) app.thumbNodes[frame].src = app.thumbs[frame];
    }
    setTimeout(loadThumbs, blob ? 0 : FILMSTRIP_RETRY_MS);
  }, function () {
    app.thumbLoading = false;
  });
}

function toggleFilmstrip() {
  app.filmstrip = !app.filmstrip;
  $("tl-film").setAttribute("aria-pressed", String(app.filmstrip));
  renderTimeline();
}

function tickStep(ppf) {
  for (var i = 0; i < TICK_STEPS.length; i++) {
    if (TICK_STEPS[i] * ppf >= MIN_TICK_PX) return TICK_STEPS[i];
  }
  return TICK_STEPS[TICK_STEPS.length - 1];
}

function fitPixels() {
  var scroll = $("tl-scroll");
  var width = scroll.clientWidth || 800;
  return Math.max(0.5, (width - LABEL_WIDTH - TRACK_PADDING) / Math.max(1, duration()));
}

function pxPerFrame() {
  var fit = fitPixels();
  if (app.pxPerFrame === null) return fit;
  return clamp(app.pxPerFrame, fit, MAX_PX_PER_FRAME);
}

function trackName(track, index) {
  if (track.name) return track.name;
  return (KIND_LABELS[track.kind] || track.kind) + " " + (index + 1);
}

function renderTimeline() {
  var tl = $("tl");
  var c = current();
  var total = duration();
  tl.textContent = "";
  app.playhead = null;
  app.shade = null;
  app.waves = [];
  if (!c || total < 1) {
    tl.style.width = "100%";
    tl.appendChild(element("div", "tl-empty", "The timeline appears once the composition is built."));
    return;
  }
  var ppf = pxPerFrame();
  var frameRate = c.fps;
  tl.style.width = LABEL_WIDTH + Math.ceil(total * ppf) + TRACK_PADDING + "px";
  var ruler = element("div", "tl-ruler");
  ruler.appendChild(element("div", "tl-ruler-label", "Frames and seconds"));
  var ticks = element("div", "tl-ticks");
  ticks.style.width = Math.ceil(total * ppf) + TRACK_PADDING + "px";
  var step = tickStep(ppf);
  for (var frame = 0; frame <= total; frame += step) {
    var seconds = frame / frameRate;
    var label = element("div", "tl-tick", String(frame));
    label.style.left = frame * ppf + "px";
    if (Math.abs(seconds - Math.round(seconds)) < 1e-9) label.appendChild(element("small", "", Math.round(seconds) + " s"));
    ticks.appendChild(label);
  }
  ruler.appendChild(ticks);
  tl.appendChild(ruler);
  if (app.filmstrip) tl.appendChild(filmstripRow(ppf, total));
  app.tracks.forEach(function (track, index) {
    tl.appendChild(trackRow(track, index, ppf, total, frameRate));
  });
  var shade = element("div", "tl-shade");
  tl.appendChild(shade);
  app.shade = shade;
  var playhead = element("div", "tl-playhead");
  tl.appendChild(playhead);
  app.playhead = playhead;
  updateMarks();
  updatePlayhead();
  drawWaves();
}

function trackRow(track, index, ppf, total, frameRate) {
  var row = element("div", "tl-row");
  var label = element("div", "tl-label");
  label.appendChild(element("span", "tl-kind", KIND_LABELS[track.kind] || track.kind.toUpperCase()));
  label.lastChild.style.background = colorOf(track.kind);
  label.appendChild(element("span", "name", trackName(track, index)));
  var start = Math.max(0, track.from);
  var end = track.end === null ? total : Math.min(total, track.end);
  label.appendChild(element("span", "time", (start / frameRate).toFixed(2) + "s to " + (end / frameRate).toFixed(2) + "s"));
  label.title = "Seek to " + start;
  label.style.paddingLeft = 12 + (track.depth || 0) * 12 + "px";
  label.addEventListener("click", function () {
    pause();
    seek(start);
  });
  row.appendChild(label);
  var lane = element("div", "tl-track");
  var bar = element("div", track.kind === "sequence" ? "tl-bar" : "tl-bar snd");
  bar.style.left = Math.max(0, start * ppf) + "px";
  bar.style.width = Math.max(3, (end - start) * ppf) + "px";
  bar.style.background = colorOf(track.kind);
  bar.title = trackName(track, index) + ": frames " + start + " to " + end;
  if (track.sound === true) {
    var wave = element("canvas", "tl-wave");
    bar.appendChild(wave);
    app.waves.push({ canvas: wave, start: start, end: end, fps: frameRate });
  }
  lane.appendChild(bar);
  row.appendChild(lane);
  return row;
}

function colorOf(kind) {
  if (kind === "audio") return "#4fcfb0";
  if (kind === "video") return "#b393ff";
  return "#7b9fff";
}

function frameAtPointer(event) {
  var tl = $("tl");
  var rect = tl.getBoundingClientRect();
  var x = event.clientX - rect.left - LABEL_WIDTH;
  return clampFrame(x / pxPerFrame(), duration());
}

function setupTimeline() {
  var tl = $("tl");
  tl.addEventListener("pointerdown", function (event) {
    if (event.button !== 0 || event.target.closest(".tl-label")) return;
    if (duration() < 1) return;
    var wasPlaying = app.playing;
    pause();
    app.scrubbing = { resume: wasPlaying, pointer: event.pointerId };
    tl.setPointerCapture(event.pointerId);
    seek(frameAtPointer(event));
  });
  tl.addEventListener("pointermove", function (event) {
    if (!app.scrubbing) return;
    seek(frameAtPointer(event));
  });
  var release = function (event) {
    if (!app.scrubbing) return;
    var resume = app.scrubbing.resume;
    app.scrubbing = null;
    if (tl.hasPointerCapture && tl.hasPointerCapture(event.pointerId)) tl.releasePointerCapture(event.pointerId);
    if (resume && !atEnd()) play();
  };
  tl.addEventListener("pointerup", release);
  tl.addEventListener("pointercancel", release);
  $("tl-scroll").addEventListener("wheel", function (event) {
    if (!event.ctrlKey) return;
    event.preventDefault();
    zoomTimeline(event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP);
  }, { passive: false });
}

function zoomTimeline(factor) {
  var before = pxPerFrame();
  var next = clamp(before * factor, fitPixels(), MAX_PX_PER_FRAME);
  app.pxPerFrame = next <= fitPixels() + 1e-9 ? null : next;
  renderTimeline();
}

function fitTimeline() {
  app.pxPerFrame = null;
  renderTimeline();
}

function setupPreview() {
  var viewport = $("viewport");
  var drag = null;
  viewport.addEventListener("pointerdown", function (event) {
    if (event.button !== 0) return;
    if (app.picking) {
      pickAt(event);
      return;
    }
    drag = { x: event.clientX, y: event.clientY, id: event.pointerId };
    viewport.setPointerCapture(event.pointerId);
    viewport.classList.add("dragging");
  });
  viewport.addEventListener("pointermove", function (event) {
    if (!drag) return;
    app.pan.x += event.clientX - drag.x;
    app.pan.y += event.clientY - drag.y;
    drag.x = event.clientX;
    drag.y = event.clientY;
    layoutCanvas();
  });
  var end = function (event) {
    if (!drag) return;
    drag = null;
    viewport.classList.remove("dragging");
    if (viewport.hasPointerCapture && viewport.hasPointerCapture(event.pointerId)) viewport.releasePointerCapture(event.pointerId);
  };
  viewport.addEventListener("pointerup", end);
  viewport.addEventListener("pointercancel", end);
  viewport.addEventListener("dblclick", function () { setZoom("fit"); });
  viewport.addEventListener("wheel", function (event) {
    event.preventDefault();
    if (event.ctrlKey) return;
    if (event.shiftKey) app.pan.x -= event.deltaY + event.deltaX;
    else {
      app.pan.x -= event.deltaX;
      app.pan.y -= event.deltaY;
    }
    layoutCanvas();
  }, { passive: false });
  if (window.ResizeObserver) {
    var observer = new ResizeObserver(function () {
      layoutCanvas();
      renderTimeline();
    });
    observer.observe(viewport);
  }
}

function toggleFullscreen() {
  if (document.fullscreenElement) {
    document.exitFullscreen();
  } else {
    $("viewport").requestFullscreen().catch(function () {});
  }
}

function setupControls() {
  var zoomButtons = document.querySelectorAll("[data-zoom]");
  for (var z = 0; z < zoomButtons.length; z++) {
    zoomButtons[z].addEventListener("click", function (event) {
      var value = event.currentTarget.getAttribute("data-zoom");
      setZoom(value === "fit" ? "fit" : ZOOM_LEVELS[value]);
    });
  }
  $("checker").addEventListener("click", function () { app.checker = !app.checker; updateZoomButtons(); });
  $("guides").addEventListener("click", function () { app.guides = !app.guides; updateZoomButtons(); });
  $("start").addEventListener("click", function () { pause(); seek(0); });
  $("prev").addEventListener("click", function () { step(-1); });
  $("play").addEventListener("click", togglePlay);
  $("next").addEventListener("click", function () { step(1); });
  $("end").addEventListener("click", toEnd);
  $("loop").addEventListener("click", toggleLoop);
  $("mark-in").addEventListener("click", markIn);
  $("mark-out").addEventListener("click", markOut);
  $("clear-marks").addEventListener("click", clearMarks);
  var rates = document.querySelectorAll("[data-rate]");
  for (var r = 0; r < rates.length; r++) {
    rates[r].addEventListener("click", function (event) {
      setRate(Number(event.currentTarget.getAttribute("data-rate")));
    });
  }
  $("mute").addEventListener("click", toggleMute);
  $("volume").addEventListener("input", function (event) { setVolume(Number(event.currentTarget.value)); });
  $("tl-in").addEventListener("click", function () { zoomTimeline(ZOOM_STEP); });
  $("tl-out").addEventListener("click", function () { zoomTimeline(1 / ZOOM_STEP); });
  $("tl-fit").addEventListener("click", fitTimeline);
  $("tl-film").addEventListener("click", toggleFilmstrip);
  $("composition").addEventListener("change", function (event) {
    pause();
    app.epoch++;
    app.selected = event.currentTarget.value;
    app.pan = { x: 0, y: 0 };
    app.timelineKey = null;
    app.tracks = [];
    app.frame = clampFrame(app.frame, duration());
    resetLayers();
    app.defaults = schemaDefaults(app.compositions.find(function (item) { return item.id === app.selected; }));
    app.formKey = null;
    syncValues();
    syncFormWithState();
    loadTimeline();
    updateEntry();
    updateZoomButtons();
    layoutCanvas();
    updateMarks();
    renderError();
    replaceFrameUrl();
    ensureFrame();
    loadLayers();
  });
  $("render").addEventListener("click", function () {
    var text = renderCommand();
    copyText(text, function (ok) { setStatus(ok ? "Render command copied" : "Could not copy: " + text, ok ? "ok" : "bad"); });
  });
  $("copy-json").addEventListener("click", function () {
    copyText(JSON.stringify(app.values, null, 2), function (ok) { setStatus(ok ? "Props copied as JSON" : "Could not copy the props", ok ? "ok" : "bad"); });
  });
  $("save-props").addEventListener("click", saveProps);
  $("render-open").addEventListener("click", openRender);
  $("render-close").addEventListener("click", closeRender);
  $("render-start").addEventListener("click", startRender);
  $("render-cancel").addEventListener("click", function () {
    fetch("/api/render/cancel", { method: "POST", headers: JSON_HEADERS, cache: "no-store" }).then(pollRender, pollRender);
  });
  $("render-codec").addEventListener("change", function () {
    $("render-output").value = withExtension($("render-output").value.trim() || "out/render", RENDER_EXTENSIONS[$("render-codec").value]);
  });
  $("render-form").addEventListener("submit", function (event) {
    event.preventDefault();
    startRender();
  });
  $("render-dialog").addEventListener("click", function (event) {
    if (event.target === $("render-dialog")) closeRender();
  });
  $("reset").addEventListener("click", function () {
    app.values = copyObject(app.defaults);
    app.formKey = null;
    app.serverProps = {};
    syncFormWithState();
    app.pendingProps = copyObject(app.values);
    setPropsStatus("Applying", "");
    clearTimeout(app.propsTimer);
    app.propsTimer = setTimeout(postProps, PROPS_DEBOUNCE_MS);
  });
  $("fullscreen").addEventListener("click", toggleFullscreen);
  document.addEventListener("fullscreenchange", function () {
    $("fullscreen").textContent = document.fullscreenElement ? "Exit full screen" : "Full screen";
    layoutCanvas();
  });
  $("help").addEventListener("click", toggleHelp);
  $("help-close").addEventListener("click", toggleHelp);
  $("help-dialog").addEventListener("click", function (event) {
    if (event.target === $("help-dialog")) toggleHelp();
  });
  $("props-form").addEventListener("submit", function (event) { event.preventDefault(); });
  document.addEventListener("click", function (event) {
    if (event.detail > 0 && event.target.tagName === "BUTTON") event.target.blur();
  });
  $("tab-props").addEventListener("click", function () { setTab("props"); });
  $("tab-console").addEventListener("click", function () { setTab("console"); });
  $("tab-layers").addEventListener("click", function () { setTab("layers"); });
  $("pick").addEventListener("click", function () { setPicking(!app.picking); });
  $("audio").addEventListener("error", function () {
    app.soundOk = false;
    updateTransport();
  });}

function toggleHelp() {
  var dialog = $("help-dialog");
  dialog.hidden = !dialog.hidden;
  if (!dialog.hidden) $("help-close").focus();
}

function isTextEntry(target) {
  if (!target) return false;
  if (target.isContentEditable) return true;
  if (target.tagName === "TEXTAREA" || target.tagName === "SELECT") return true;
  if (target.tagName === "INPUT") return ["checkbox", "button"].indexOf(target.type) < 0;
  return false;
}

function onKey(event) {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  var target = event.target;
  if (isTextEntry(target)) return;
  var jump = Math.max(1, Math.round(fps()));
  var key = event.key;
  var handled = true;
  if (key === " ") {
    if (target && (target.tagName === "BUTTON" || (target.tagName === "INPUT" && target.type === "checkbox"))) return;
    togglePlay();
  } else if (key === "ArrowLeft") {
    step(event.shiftKey ? -jump : -1);
  } else if (key === "ArrowRight") {
    step(event.shiftKey ? jump : 1);
  } else if (key === ",") {
    step(-1);
  } else if (key === ".") {
    step(1);
  } else if (key === "<") {
    step(-jump);
  } else if (key === ">") {
    step(jump);
  } else if (key === "Home") {
    pause();
    seek(0);
  } else if (key === "End") {
    toEnd();
  } else if (key === "[") {
    markIn();
  } else if (key === "]") {
    markOut();
  } else if (key === "\\") {
    clearMarks();
  } else if (key === "l" || key === "L") {
    toggleLoop();
  } else if (key === "m" || key === "M") {
    toggleMute();
  } else if (key === "f" || key === "F") {
    toggleFullscreen();
  } else if (key === "c" || key === "C") {
    app.checker = !app.checker;
    updateZoomButtons();
  } else if (key === "i" || key === "I") {
    setPicking(!app.picking);
  } else if (key === "g" || key === "G") {
    app.guides = !app.guides;
    updateZoomButtons();
  } else if (key === "+" || key === "=") {
    zoomTimeline(ZOOM_STEP);
  } else if (key === "-" || key === "_") {
    zoomTimeline(1 / ZOOM_STEP);
  } else if (key === "0") {
    fitTimeline();
  } else if (key === "?") {
    toggleHelp();
  } else if (key === "Escape") {
    if (!$("help-dialog").hidden) toggleHelp();
    else if (!$("render-dialog").hidden) closeRender();
    else handled = false;
  } else {
    handled = false;
  }
  if (handled) event.preventDefault();
}

function readUrl() {
  var params = new URLSearchParams(window.location.search);
  var composition = params.get("composition");
  var frame = params.get("frame");
  var props = params.get("props");
  app.urlComposition = composition;
  if (frame !== null && /^[0-9]+$/.test(frame)) app.urlFrame = Number(frame);
  if (props !== null) {
    try {
      var parsed = JSON.parse(props);
      if (parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)) app.urlProps = parsed;
    } catch (error) {
      app.urlProps = null;
    }
  }
}

function connect() {
  var events = new EventSource("/api/events");
  events.onmessage = function () { refreshState(); };
}

readUrl();
setupControls();
setupTimeline();
setupPreview();
updateTransport();
document.addEventListener("keydown", onKey);
setInterval(function () { if (!document.hidden) refreshState(); }, STATE_POLL_MS);
refreshState().then(connect, connect);
})();
