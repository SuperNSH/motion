const MAX_EDITS_BYTES = 2 * 1024 * 1024 - 4096;
const NUDGE_RESET_MS = 500;
const WIRE_DEFAULTS = { blend: "normal", blur: 0, backdropBlur: 0, fontStyle: "normal", textTransform: "none", textDecoration: "none", starPoints: 5, starInner: 0.45, headLength: 24, headAngle: 30, fit: "fill" };
const MISSING_IMAGE_ERROR = /^layers\[(\d+)\]\.src\b/;
const refusedFields = new Set();

const studio = {
  state: null,
  doc: { layers: [], markers: [] },
  serial: 0,
  inflight: null,
  pending: null,
  scheduled: false,
  nudges: new Map(),
  measured: {},
  orphaned: [],
  clipboard: null,
  provisional: null,
  copiedFromTsx: null,
  lastPost: null,
  docComposition: null,
  refusedStatus: null,
  load: null
};

function editsVersion() { return studio.state ? studio.state.version : 0; }
function contractReady() { return !!(studio.state && studio.state.history && Array.isArray(studio.state.history.entries)); }
function editsLoaded() { return studio.state !== null; }
function editsBusy() { return !!studio.inflight || !!studio.pending || studio.scheduled; }

function newLayerId() {
  let id = "";
  do {
    const bytes = new Uint8Array(4);
    if (window.crypto && window.crypto.getRandomValues) window.crypto.getRandomValues(bytes);
    else for (let i = 0; i < 4; i++) bytes[i] = Math.floor(Math.random() * 256);
    id = "l_" + Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  } while (studio.doc.layers.some((layer) => layer.id === id));
  return id;
}

function defaultLayer(kind, box) {
  const frames = Math.max(1, Math.round(fps()));
  const base = {
    id: newLayerId(), kind, name: kind.charAt(0).toUpperCase() + kind.slice(1), visible: true, locked: false,
    from: Math.min(app.frame, Math.max(0, duration() - frames)), duration: frames, x: box.x, y: box.y, width: box.width, height: box.height,
    rotation: 0, opacity: 1, scale: 1, shadow: null, keyframes: {}, transitionIn: null, transitionOut: null
  };
  if (kind === "shape") {
    return Object.assign(base, { shape: "rect", fill: "#86aaff", stroke: null, strokeWidth: 0, radius: 12 });
  }
  if (kind === "image") {
    return Object.assign(base, { src: "", fit: "contain", stroke: null, strokeWidth: 0, radius: 0 });
  }
  const text = { text: "Text", fontFamily: "Inter", fontSize: 48, fontWeight: 700, letterSpacing: 0, lineHeight: 1.2, align: "left", color: "#ffffff" };
  if (kind === "text") return Object.assign(base, text);
  return Object.assign(base, text, { text: "Badge", fontSize: 20, fontWeight: 600, align: "center", color: "#0b0d11", fill: "#ffffff", stroke: null, strokeWidth: 0, radius: 8, padding: 16 });
}

function addLayer(kind, box, extra, edit) {
  const c = current();
  if (!c) return null;
  const rect = box || { x: (c.width - defaultSize(kind).width) / 2, y: (c.height - defaultSize(kind).height) / 2, width: defaultSize(kind).width, height: defaultSize(kind).height };
  const layer = Object.assign(defaultLayer(kind, rect), extra || {});
  layer.name = uniqueName(studio.doc, layer.name);
  if (!editsLoaded()) {
    setStatus("The Studio layers are not available on this server", "bad");
    return null;
  }
  if (app.imageOk === false && kind === "image") {
    setStatus("This server does not accept image layers", "bad", true);
    return null;
  }
  if (edit) {
    studio.doc.layers.push(layer);
    studio.provisional = { id: layer.id, label: "Add " + layer.name, key: studio.beginGesture("add") };
    afterEdit();
  } else {
    studio.mutate("Add " + layer.name, (doc) => { doc.layers.push(layer); }, studio.beginGesture("add"));
  }
  selectStudio([layer.id], layer.id);
  setTab("edit");
  return layer;
}

function discardProvisionalLayer(id) {
  studio.doc.layers = studio.doc.layers.filter((layer) => layer.id !== id);
  selectStudio(sel.ids.filter((other) => other !== id), sel.primary === id ? null : sel.primary);
  afterEdit();
}

const ADD_PRESETS = {
  text: [
    { label: "Title", kind: "text", box: (c) => ({ x: 96, y: Math.round(c.height / 2) - 80, width: c.width - 192, height: 150 }), fields: () => ({ name: "Title", text: "Title", fontSize: 112, fontWeight: 700, lineHeight: 1.1, letterSpacing: -2 }), edit: true },
    { label: "Subtitle", kind: "text", box: (c) => ({ x: 96, y: Math.round(c.height / 2) + 76, width: c.width - 192, height: 64 }), fields: () => ({ name: "Subtitle", text: "Subtitle", fontSize: 44, fontWeight: 500, color: "#ffffffd9" }), edit: true },
    { label: "Caption", kind: "text", box: (c) => ({ x: Math.round(c.width * 0.1), y: c.height - 170, width: Math.round(c.width * 0.8), height: 60 }), fields: () => ({ name: "Caption", text: "Caption", fontSize: 34, fontWeight: 500, align: "center" }), edit: true },
    { label: "Lower third", kind: "badge", box: (c) => ({ x: 96, y: c.height - 268, width: 520, height: 64 }), fields: () => ({ name: "Lower third", text: "Name Surname", fontSize: 28, fontWeight: 600, align: "left", fill: "#0b0d11d9", color: "#ffffff", radius: 6, padding: 18 }), edit: true },
    { label: "Pill", kind: "badge", box: (c) => ({ x: Math.round(c.width / 2) - 140, y: 96, width: 280, height: 48 }), fields: () => ({ name: "Pill", text: "Pill", fontSize: 22, fontWeight: 600, fill: "#86aaff", color: "#0a1020", radius: 400, padding: 20 }), edit: true }
  ],
  shape: [
    { label: "Card", kind: "shape", box: (c) => ({ x: Math.round(c.width / 2) - 320, y: Math.round(c.height / 2) - 180, width: 640, height: 360 }), fields: () => ({ name: "Card", shape: "rect", fill: "#ffffffff", radius: 24 }) },
    { label: "Glass card", kind: "shape", box: (c) => ({ x: Math.round(c.width / 2) - 320, y: Math.round(c.height / 2) - 180, width: 640, height: 360 }), fields: () => ({ name: "Glass card", shape: "rect", fill: "#ffffff33", stroke: "#ffffff80", strokeWidth: 1, radius: 24, backdropBlur: 24 }) },
    { label: "Ellipse", kind: "shape", box: (c) => ({ x: Math.round(c.width / 2) - 160, y: Math.round(c.height / 2) - 160, width: 320, height: 320 }), fields: () => ({ name: "Ellipse", shape: "ellipse", radius: 0 }) },
    { label: "Arrow", kind: "shape", box: (c) => ({ x: Math.round(c.width / 2) - 160, y: Math.round(c.height / 2) - 24, width: 320, height: 48 }), fields: () => ({ name: "Arrow", shape: "arrow", fill: null, stroke: "#86aaff", strokeWidth: 6, radius: 0 }) },
    { label: "Line", kind: "shape", box: (c) => ({ x: Math.round(c.width / 2) - 240, y: Math.round(c.height / 2) - 2, width: 480, height: 4 }), fields: () => ({ name: "Line", shape: "line", fill: null, stroke: "#e6e9ef", strokeWidth: 4, radius: 0 }) },
    { label: "Logo", kind: "image", box: (c) => ({ x: 96, y: 96, width: 240, height: 120 }), fields: () => ({ name: "Logo", fit: "contain" }), image: true }
  ]
};

function withImages(done) {
  if (app.assets === undefined) {
    if (app.assetsLoading) {
      setTimeout(() => withImages(done), 120);
      return;
    }
    loadAssets();
    setTimeout(() => withImages(done), 120);
    return;
  }
  done(app.assets || []);
}

function addPreset(group, preset) {
  const c = current();
  if (!c) return;
  if (preset.image) {
    if (!contractReady()) {
      setStatus("Image layers need a newer server", "bad", true);
      return;
    }
    withImages((images) => {
      if (!images.length) {
        setStatus("No images found in the project. Add png, jpg, webp or gif files, then Refresh the image list.", "bad", true);
        return;
      }
      const layer = addLayer("image", preset.box(c), Object.assign(preset.fields(c), { src: images[0].path }));
      if (layer) {
        clearStickyStatus();
        setStatus("Logo uses " + images[0].path + ". Pick another file in the inspector.", "ok");
      }
    });
    return;
  }
  const layer = addLayer(preset.kind, preset.box(c), preset.fields(c), preset.edit);
  if (layer && preset.edit) openInlineEditor(layer.id);
}

function presetMenuItems(group) {
  return ADD_PRESETS[group].map((preset) => ({ label: preset.label, disabled: preset.image && app.imageOk === false, action: () => addPreset(group, preset) }));
}

function addImageLayer() {
  if (!contractReady()) {
    setStatus("Image layers need a newer server", "bad", true);
    return;
  }
  if (app.imageOk === false) {
    setStatus("This server does not accept image layers", "bad", true);
    return;
  }
  const c = current();
  if (!c) return;
  const box = { x: Math.round(c.width / 2) - 240, y: Math.round(c.height / 2) - 135, width: 480, height: 270 };
  withImages((images) => {
    const src = images[0] ? images[0].path : "";
    const layer = addLayer("image", box, { src, fit: "contain" }, !src);
    if (!layer) return;
    clearStickyStatus();
    setStatus(src ? layer.name + " uses " + src + ". Pick another file in the inspector." : "No images in the project yet. Add png, jpg, webp or gif files next to the entry, then Refresh the list.", src ? "ok" : "");
  });
}

function cloneLayer(layer, id, doc) {
  const copy = copyObject(layer);
  copy.id = id;
  copy.name = uniqueName(doc, layer.name.replace(/ \d+$/, ""));
  copy.x += 16;
  copy.y += 16;
  if (copy.keyframes) {
    ["x", "y"].forEach((prop) => {
      if (copy.keyframes[prop]) copy.keyframes[prop].forEach((kf) => { kf.value += 16; });
    });
  }
  return copy;
}

function duplicateLayers(ids) {
  const created = [];
  studio.mutate("Duplicate", (doc) => {
    ids.forEach((id) => {
      const index = doc.layers.findIndex((layer) => layer.id === id);
      if (index < 0) return;
      const copy = cloneLayer(doc.layers[index], newLayerId(), doc);
      doc.layers.splice(index + 1, 0, copy);
      created.push(copy.id);
    });
  }, studio.beginGesture("duplicate"));
  return created;
}

function deletedLabel(layers) { return layers.length === 1 ? "Deleted " + layers[0].name : "Deleted " + layers.length + " layers"; }

function removeLayers(ids, label) {
  if (!ids.length) return;
  const layers = ids.map(layerById).filter(Boolean);
  studio.mutate(label, (doc) => { doc.layers = doc.layers.filter((layer) => !ids.includes(layer.id)); }, studio.beginGesture(label === "Cut" ? "cut" : "delete"));
  if (label === "Delete") setStatus(deletedLabel(layers), "ok");
}

function splitLayerDocument(id, frame) {
  const source = layerById(id);
  if (!source) return null;
  const cut = frame - source.from;
  const right = copyObject(source);
  right.id = newLayerId();
  right.name = uniqueName(studio.doc, source.name.replace(/ \d+$/, ""));
  right.from = frame;
  right.duration = source.from + source.duration - frame;
  right.transitionIn = null;
  const left = copyObject(source);
  left.duration = cut;
  left.transitionOut = null;
  right.keyframes = right.keyframes || {};
  left.keyframes = left.keyframes || {};
  Object.keys(left.keyframes).forEach((prop) => {
    left.keyframes[prop] = (left.keyframes[prop] || []).filter((kf) => kf.frame < cut);
    if (!left.keyframes[prop].length) delete left.keyframes[prop];
    const moved = (right.keyframes[prop] || []).filter((kf) => kf.frame >= cut).map((kf) => Object.assign({}, kf, { frame: kf.frame - cut }));
    right.keyframes[prop] = moved;
    if (!moved.length) delete right.keyframes[prop];
  });
  studio.mutate("Split", (doc) => {
    const index = doc.layers.findIndex((layer) => layer.id === id);
    if (index < 0) return;
    doc.layers.splice(index, 1, left, right);
  }, studio.beginGesture("split"));
  return right;
}

function reorderLayer(id, toIndex) {
  studio.mutate("Reorder", (doc) => {
    const from = doc.layers.findIndex((layer) => layer.id === id);
    if (from < 0) return;
    const [layer] = doc.layers.splice(from, 1);
    doc.layers.splice(clamp(toIndex, 0, doc.layers.length), 0, layer);
  }, studio.beginGesture("reorder"));
}

function deleteCompositionLayers(id) {
  fetch("/api/edits", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify({ composition: id, document: { layers: [] }, label: "Delete unused layers" }), cache: "no-store" }).then((response) => response.json()).then(() => {
    setStatus("Deleted the unused layers of " + id, "ok");
    loadEdits();
  }, (error) => setStatus(String(error), "bad"));
}

function wireLayer(layer) {
  const out = Object.assign({}, layer);
  Object.keys(WIRE_DEFAULTS).forEach((key) => {
    if (out[key] === WIRE_DEFAULTS[key]) delete out[key];
  });
  return out;
}

function wireDocument(doc) {
  const out = { layers: doc.layers.filter((layer) => !isImagePlaceholder(layer)).map(wireLayer) };
  if (doc.markers && doc.markers.length) out.markers = doc.markers;
  return out;
}

function isImagePlaceholder(layer) {
  return !!layer && layer.kind === "image" && !layer.src;
}

studio.beginGesture = (prefix) => prefix + ":" + (++studio.serial);
studio.gestureKey = (prefix) => {
  const now = Date.now();
  const existing = studio.nudges.get(prefix);
  if (existing && now - existing.at < NUDGE_RESET_MS) {
    existing.at = now;
    return existing.key;
  }
  const key = studio.beginGesture(prefix);
  studio.nudges.set(prefix, { key, at: now });
  return key;
};
studio.mutate = (label, mutate, coalesce) => {
  if (studio.provisional) {
    const pending = studio.provisional;
    studio.provisional = null;
    if (layerById(pending.id)) {
      studio.pending = { label: pending.label, coalesce: pending.key, composition: studio.docComposition };
      postEdits();
    }
  }
  mutate(studio.doc);
  studio.pending = { label, coalesce: coalesce || null, composition: studio.docComposition };
  scheduleEdits();
  afterEdit();
};
studio.endGesture = (key) => {
  if (key) flushEdits();
};
studio.duplicate = (ids) => duplicateLayers(ids);
studio.remove = (ids, label) => removeLayers(ids, label || "Delete");
studio.split = (id, frame) => splitLayerDocument(id, frame);
studio.reorder = (id, index) => reorderLayer(id, index);
studio.undo = () => historyStep("undo");
studio.redo = () => historyStep("redo");
studio.deleteCompositionLayers = (id) => deleteCompositionLayers(id);
studio.save = () => {
  closeInlineEditor(true);
  setActiveDiamond(null);
  closeTransitionPopover();
  flushEdits();
  whenEditsIdle(() => {
    fetch("/api/edits/save", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(contractReady() ? { composition: current().id } : "{}"), cache: "no-store" }).then((response) => {
      return response.json().then((reply) => ({ ok: response.ok, body: reply }));
    }).then((reply) => {
      if (!reply.ok) {
        setStatus(reply.body.error ? reply.body.error.message : "The Studio layers were not saved", "bad", true);
        return;
      }
      if (studio.state) {
        studio.state.saved = { version: reply.body.version, path: reply.body.path, relative: reply.body.relative };
        studio.state.dirty = reply.body.version !== studio.state.version;
        updateSaveDot();
      }
      setStatus("Saved " + reply.body.relative, "ok");
    }, (error) => setStatus(String(error), "bad"));
  });
};
studio.exportTsx = () => {
  closeInlineEditor(true);
  flushEdits();
  const composition = current() ? current().id : null;
  const send = (body) => fetch("/api/edits/export-tsx", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, body: reply }));
  }).then((reply) => {
    if (!reply.ok && body.composition && /composition/.test(reply.body && reply.body.error ? reply.body.error.message : "")) {
      send({});
      return;
    }
    if (!reply.ok) {
      setStatus(reply.body.error ? reply.body.error.message : "The TSX was not generated", "bad", true);
      return;
    }
    copyText(reply.body.tsx, (ok) => setStatus(ok ? "TSX copied (" + reply.body.tsx.length + " chars)" : "Could not copy the TSX", ok ? "ok" : "bad"));
  }, (error) => setStatus(String(error), "bad"));
  whenEditsIdle(() => send(contractReady() && composition ? { composition } : {}));
};

function whenEditsIdle(fn) {
  if (!editsBusy()) {
    fn();
    return;
  }
  setTimeout(() => whenEditsIdle(fn), 30);
}

function flushEdits() {
  if (studio.scheduled) {
    studio.scheduled = false;
    postEdits();
  }
}

function scheduleEdits() {
  if (studio.scheduled) return;
  studio.scheduled = true;
  requestAnimationFrame(() => {
    studio.scheduled = false;
    postEdits();
  });
}

function editPayload(pending, composition, doc) {
  return JSON.stringify({ composition, document: wireDocument(doc), label: pending.label, coalesce: pending.coalesce });
}

function detachEdits() {
  flushEdits();
  if (studio.pending && studio.docComposition) studio.pending.payload = editPayload(studio.pending, studio.docComposition, studio.doc);
  studio.doc = { layers: [], markers: [] };
  studio.docComposition = null;
}

function postEdits() {
  if (studio.inflight) return;
  const pending = studio.pending;
  if (!pending) return;
  const composition = pending.composition || studio.docComposition;
  if (!composition) {
    loadEdits();
    return;
  }
  studio.pending = null;
  const payload = pending.payload || editPayload(pending, composition, studio.doc);
  if (payload.length > MAX_EDITS_BYTES) {
    rollbackEdits("The document is too large to send (" + Math.round(payload.length / 1024) + " KB)", JSON.parse(payload).document);
    return;
  }
  const controller = new AbortController();
  studio.inflight = { controller, coalesce: pending.coalesce, payload };
  studio.lastPost = { label: pending.label, coalesce: pending.coalesce };
  fetch("/api/edits", { method: "POST", headers: JSON_HEADERS, body: payload, cache: "no-store", signal: controller.signal }).then((response) => {
    return response.json().then((body) => ({ ok: response.ok, status: response.status, body }));
  }).then((reply) => {
    if (studio.inflight && studio.inflight.controller === controller) studio.inflight = null;
    if (!reply.ok) {
      rollbackEdits(reply.body && reply.body.error ? reply.body.error.message : "The edit was refused (" + reply.status + ")", JSON.parse(payload).document);
      return;
    }
    applyEdits(reply.body, !studio.pending && !studio.scheduled, true);
    if (studio.pending && !studio.scheduled) postEdits();
  }, (error) => {
    if (studio.inflight && studio.inflight.controller === controller) studio.inflight = null;
    if (controller.signal.aborted) return;
    rollbackEdits(String(error), JSON.parse(payload).document);
  });
}

function rollbackEdits(message, refused) {
  // why: an edit made while the refused post was in flight is not in its payload, so it gets its own post afterwards
  const newer = studio.pending;
  studio.pending = null;
  studio.scheduled = false;
  studio.lastPost = null;
  if (studio.state) {
    const confirmed = studio.state.document ? studio.state.document.layers : [];
    const byId = new Map(confirmed.map((layer) => [layer.id, layer]));
    const refusedIds = new Set((refused.layers || []).map((layer) => layer.id));
    studio.doc.layers = studio.doc.layers.map((layer) => {
      if (!refusedIds.has(layer.id)) return layer;
      const known = byId.get(layer.id);
      return known ? copyObject(known) : null;
    }).filter(Boolean);
    const confirmedMarkers = (studio.state.document && studio.state.document.markers) || [];
    if (refused.markers && !sameJson(refused.markers, confirmedMarkers)) studio.doc.markers = copyObject(confirmedMarkers);
  }
  if (studio.provisional && !layerById(studio.provisional.id)) studio.provisional = null;
  const ids = new Set(studio.doc.layers.map((layer) => layer.id));
  if (sel.ids.some((id) => !ids.has(id))) selectStudio(sel.ids.filter((id) => ids.has(id)), ids.has(sel.primary) ? sel.primary : null);
  if (activeDiamond && !layerById(activeDiamond.id)) setActiveDiamond(null);
  detectRefusedFeature(message);
  setStatus(message, "bad", true);
  if (MISSING_IMAGE_ERROR.test(message)) studio.refusedStatus = message;
  logClientError(message);
  afterEdit();
  markRefusedField(message, refused);
  if (newer) {
    studio.pending = newer;
    scheduleEdits();
  }
}

function detectRefusedFeature(message) {
  if (/backdropBlur/.test(message)) app.backdropOk = false;
  if (/layers\[\d+\]\.kind/.test(message)) app.imageOk = false;
}

function detectFeatures(document) {
  if (app.backdropOk !== false && document && (document.layers || []).some((layer) => layer.backdropBlur > 0)) app.backdropOk = true;
}

function markRefusedField(message, refused) {
  const match = /layers\[(\d+)\]\.keyframes\.([A-Za-z]+)(?:\[(\d+)\])?(?:\.([A-Za-z]+))?|layers\[(\d+)\]\.([A-Za-z]+)/.exec(message);
  if (!match || !refused) return;
  const layer = refused.layers[Number(match[1] || match[5])];
  if (!layer) return;
  let input;
  if (match[2]) {
    const table = document.querySelector('.kf-table[data-prop="' + match[2] + '"]');
    if (!table) return;
    const field = match[4] || "value";
    input = table.querySelector('[data-field="' + field + '"][data-row="' + (match[3] || "0") + '"]') || table.querySelector('[data-field="' + field + '"]');
  } else {
    const field = $(FIELD_INPUTS[match[6]] || "f-" + match[6]);
    // why: the poll's missing-image error keys the File field's note by the container, so a refused src error lands on the same element
    input = field && (field.tagName === "INPUT" || match[6] === "src" ? field : field.querySelector("input") || field);
  }
  if (!input || sel.primary !== layer.id) return;
  showFieldError(input, message);
  refusedFields.add(input);
  setTab("edit");
  if (input.scrollIntoView) input.scrollIntoView({ block: "center" });
}

function missingImageLayer() {
  const match = studio.state && studio.state.studioError ? MISSING_IMAGE_ERROR.exec(studio.state.studioError) : null;
  const posted = studio.doc.layers.filter((layer) => !isImagePlaceholder(layer));
  const layer = match ? posted[Number(match[1])] : null;
  return layer && layer.kind === "image" ? layer : null;
}

function markStudioError() {
  const layer = missingImageLayer();
  if (layer && sel.primary === layer.id) showFieldError($("f-src-field"), studio.state.studioError);
  else showFieldError($("f-src-field"), null);
}

// why: the server suffixes a refused edit's message with " (composition id)", which its polled studioError lacks
function stickyIsStudioError() {
  if (!app.stickyStatus) return false;
  const text = $("status").textContent;
  return text === studio.refusedStatus || text.replace(/ \(composition .*\)$/, "") === studio.state.studioError;
}

function syncStudioError(error) {
  const next = error || null;
  if (!studio.state) return;
  const previous = studio.state.studioError;
  const gone = next === null && stickyIsStudioError();
  if (previous === next && !gone) return;
  studio.state.studioError = next;
  if (gone) {
    clearStickyStatus();
    const input = $(FIELD_INPUTS.src);
    showFieldError(input, null);
    refusedFields.delete(input);
    studio.refusedStatus = null;
  }
  if (next) setStatus(next, "bad", true);
  clearFrameCache();
  ensureFrame();
  if (app.tab === "edit") renderEdit();
}

function pollStudioError() {
  const c = current();
  if (!c || !editsLoaded() || editsBusy() || !studio.doc.layers.some((layer) => layer.kind === "image")) return;
  fetch("/api/edits?composition=" + encodeURIComponent(c.id), { cache: "no-store" }).then((response) => response.json()).then((state) => {
    if (!state || state.composition !== app.selected || state.version !== editsVersion() || editsBusy()) return;
    syncStudioError(state.studioError);
  }, () => {});
}

function clearRefusedFields() {
  refusedFields.forEach((input) => showFieldError(input, null));
  refusedFields.clear();
}

function clearFieldErrors() {
  refusedFields.clear();
  $("edit-form").querySelectorAll(".invalid").forEach((input) => showFieldError(input, null));
}

function applyMeasured() {
  if (!studio.measured || !studio.lastPost) return;
  const changes = [];
  studio.doc.layers.forEach((layer) => {
    if (locallySized(layer)) return;
    const measured = studio.measured[layer.id];
    if (!measured || !(measured.width > 0) || !(measured.height > 0)) return;
    if (layer.kind === "badge" && (Math.round(measured.width) !== layer.width || Math.round(measured.height) !== layer.height)) changes.push({ layer, width: Math.round(measured.width), height: Math.round(measured.height) });
    else if (layer.kind === "text" && Math.round(measured.height) !== layer.height) changes.push({ layer, width: layer.width, height: Math.round(measured.height) });
  });
  if (!changes.length) return;
  studio.mutate("Auto size", (doc) => {
    changes.forEach(({ layer, width, height }) => {
      const target = doc.layers.find((item) => item.id === layer.id);
      if (target) {
        target.width = width;
        target.height = height;
      }
    });
  }, studio.lastPost.coalesce || studio.gestureKey("auto-size"));
}

function applyEdits(state, replace, posted) {
  if (posted && state.composition !== app.selected) {
    loadEdits();
    if (studio.pending && !studio.inflight && !studio.scheduled) postEdits();
    return;
  }
  const previousVersion = editsVersion();
  const sameComposition = studio.docComposition === state.composition;
  // why: an image layer without a src never reaches the server, so a full reply must keep the client's placeholders
  const placeholders = sameComposition ? studio.doc.layers.map((layer, index) => [index, layer]).filter(([, layer]) => isImagePlaceholder(layer)) : [];
  studio.state = state;
  studio.docComposition = state.composition;
  studio.measured = state.measured && typeof state.measured === "object" ? state.measured : {};
  studio.orphaned = Array.isArray(state.orphaned) ? state.orphaned : [];
  if (!posted) studio.lastPost = null;
  if (replace || !studio.doc.layers.length) {
    studio.doc = copyObject(state.document || { layers: [] });
    placeholders.forEach(([index, layer]) => {
      if (!studio.doc.layers.some((other) => other.id === layer.id)) studio.doc.layers.splice(index, 0, layer);
    });
  } else {
    (state.document && state.document.layers ? state.document.layers : []).forEach((confirmed) => {
      const local = studio.doc.layers.find((layer) => layer.id === confirmed.id);
      if (local) Object.keys(confirmed).forEach((key) => { if (!(key in local)) local[key] = copyObject(confirmed[key]); });
    });
  }
  if (!Array.isArray(studio.doc.markers)) studio.doc.markers = (state.document && state.document.markers) || [];
  detectFeatures(state.document);
  const ids = new Set(studio.doc.layers.map((layer) => layer.id));
  const kept = sel.ids.filter((id) => ids.has(id));
  if (kept.length !== sel.ids.length) selectStudio(kept, ids.has(sel.primary) ? sel.primary : null);
  if (editsVersion() !== previousVersion) clearFrameCache();
  updateHistory();
  updateSaveDot();
  clearStickyStatus();
  if (posted) clearRefusedFields();
  if (state.studioError) setStatus(state.studioError, "bad", true);
  ensureFrame();
  applyMeasured();
  afterEdit();
  if (studio.pending && !studio.inflight && !studio.scheduled) postEdits();
  renderHistoryList();
  renderOrphans();
  liveCheck();
  if (app.filmstrip && !canvasGesture && !clipGesture && !diamondGesture) {
    app.thumbsKey = null;
    relayoutTimeline();
  }
}

function updateHistory() {
  const history = studio.state ? studio.state.history : null;
  const undo = $("undo");
  const redo = $("redo");
  undo.disabled = !history || !history.undo;
  redo.disabled = !history || !history.redo;
  undo.title = history && history.undo ? "Undo " + (history.label || "") : "Nothing to undo";
  redo.title = history && history.redo ? "Redo " + (history.redoLabel || "") : "Nothing to redo";
}

function updateSaveDot() {
  $("save-edits").querySelector(".dot").hidden = !studio.state || !studio.state.dirty;
}

function historyStep(direction, done, composition) {
  closeInlineEditor(true);
  setActiveDiamond(null);
  closeTransitionPopover();
  whenEditsIdle(() => {
    const c = current();
    if (!c) return;
    const pinned = composition || c.id;
    fetch("/api/edits/" + direction, { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(contractReady() ? { composition: pinned } : {}), cache: "no-store" }).then((response) => {
      return response.json().then((body) => ({ ok: response.ok, body }));
    }).then((reply) => {
      if (!reply.ok) {
        setStatus(reply.body.error ? reply.body.error.message : "Nothing to " + direction, "bad");
        if (done) done(false);
        return;
      }
      if (reply.body.composition !== app.selected) {
        setStatus("The server walked another composition's history", "bad", true);
        loadEdits();
        if (done) done(false);
        return;
      }
      applyEdits(reply.body, true);
      if (done) done(true);
    }, (error) => {
      setStatus(String(error), "bad");
      if (done) done(false);
    });
  });
}

function loadEdits() {
  const c = current();
  if (!c) return Promise.resolve();
  if (studio.load) {
    if (studio.load.composition === c.id) return studio.load.promise;
    studio.load.controller.abort();
  }
  const controller = new AbortController();
  const promise = fetch("/api/edits?composition=" + encodeURIComponent(c.id), { cache: "no-store", signal: controller.signal }).then((response) => response.json()).then((state) => {
    if (studio.load && studio.load.controller === controller) studio.load = null;
    if (state && typeof state.version === "number" && state.composition === c.id) applyEdits(state, true);
  }, () => {
    if (studio.load && studio.load.controller === controller) studio.load = null;
  });
  studio.load = { composition: c.id, controller, promise };
  return promise;
}

function afterEdit() {
  layoutGizmo();
  if (app.tab === "edit") renderEdit();
  if (app.tab === "layers") renderStudioLayers();
  syncClips();
}
