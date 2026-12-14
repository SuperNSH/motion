const MAX_EDITS_BYTES = 250 * 1024;
const NUDGE_RESET_MS = 500;

const studio = {
  state: null,
  doc: { layers: [] },
  serial: 0,
  inflight: null,
  pending: null,
  scheduled: false,
  nudges: new Map(),
  loading: false
};

function editsVersion() { return studio.state ? studio.state.version : 0; }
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
  const base = {
    id: newLayerId(), kind, name: kind.charAt(0).toUpperCase() + kind.slice(1), visible: true, locked: false,
    from: app.frame, duration: Math.max(1, Math.round(fps())), x: box.x, y: box.y, width: box.width, height: box.height,
    rotation: 0, opacity: 1, scale: 1, shadow: null, keyframes: {}, transitionIn: null, transitionOut: null
  };
  if (kind === "shape") {
    return Object.assign(base, { shape: "rect", fill: "#86aaff", stroke: null, strokeWidth: 0, radius: 12 });
  }
  const text = { text: "Text", fontFamily: "Inter", fontSize: 48, fontWeight: 700, letterSpacing: 0, lineHeight: 1.2, align: "left", color: "#ffffff" };
  if (kind === "text") return Object.assign(base, text);
  return Object.assign(base, text, { text: "Badge", fontSize: 20, fontWeight: 600, align: "center", color: "#0b0d11", fill: "#ffffff", stroke: null, strokeWidth: 0, radius: 8, padding: 16 });
}

function addLayer(kind, box, extra) {
  const c = current();
  if (!c) return null;
  const size = box || null;
  const rect = size || { x: (c.width - defaultSize(kind).width) / 2, y: (c.height - defaultSize(kind).height) / 2, width: defaultSize(kind).width, height: defaultSize(kind).height };
  const layer = Object.assign(defaultLayer(kind, rect), extra || {});
  if (!editsLoaded()) {
    setStatus("The Studio layers are not available on this server", "bad");
    return null;
  }
  studio.mutate("Add " + layer.name, (doc) => { doc.layers.push(layer); }, studio.beginGesture("add"));
  selectStudio([layer.id], layer.id);
  setTab("edit");
  return layer;
}

function cloneLayer(layer, id, name) {
  const copy = copyObject(layer);
  copy.id = id;
  copy.name = name;
  copy.x += 16;
  copy.y += 16;
  if (copy.keyframes) {
    ANIMATED_PROPS.forEach((prop) => {
      if (copy.keyframes[prop] && copy.keyframes[prop].length) copy.keyframes[prop].forEach((kf) => { kf.value = prop === "x" || prop === "y" ? kf.value + 16 : kf.value; });
    });
  }
  return copy;
}

function duplicateLayers(ids) {
  const created = [];
  studio.mutate("Duplicate", (doc) => {
    const insertions = [];
    ids.forEach((id) => {
      const index = doc.layers.findIndex((layer) => layer.id === id);
      if (index < 0) return;
      const source = doc.layers[index];
      const copy = cloneLayer(source, newLayerId(), (source.name + " copy").slice(0, 80));
      insertions.push({ index, copy });
      created.push(copy.id);
    });
    insertions.sort((a, b) => b.index - a.index).forEach(({ index, copy }) => doc.layers.splice(index + 1, 0, copy));
  }, studio.beginGesture("duplicate"));
  return created;
}

function removeLayers(ids) {
  if (!ids.length) return;
  studio.mutate("Delete", (doc) => { doc.layers = doc.layers.filter((layer) => !ids.includes(layer.id)); }, studio.beginGesture("delete"));
}

function splitLayerDocument(id, frame) {
  const source = layerById(id);
  if (!source) return null;
  const cut = frame - source.from;
  const right = copyObject(source);
  right.id = newLayerId();
  right.name = (source.name + " 2").slice(0, 80);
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
  mutate(studio.doc);
  studio.pending = { label, coalesce: coalesce || null };
  if (!studio.scheduled) {
    studio.scheduled = true;
    requestAnimationFrame(() => {
      studio.scheduled = false;
      postEdits();
    });
  }
  afterEdit();
};
studio.endGesture = (key) => {
  if (key) flushEdits();
};
studio.duplicate = (ids) => duplicateLayers(ids);
studio.remove = (ids) => removeLayers(ids);
studio.split = (id, frame) => splitLayerDocument(id, frame);
studio.reorder = (id, index) => reorderLayer(id, index);
studio.undo = () => historyStep("undo");
studio.redo = () => historyStep("redo");
studio.save = () => {
  closeInlineEditor(true);
  fetch("/api/edits/save", { method: "POST", headers: JSON_HEADERS, body: "{}", cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, body: reply }));
  }).then((reply) => {
    if (!reply.ok) {
      setStatus(reply.body.error ? reply.body.error.message : "The Studio layers were not saved", "bad");
      return;
    }
    if (studio.state) {
      studio.state.saved = { version: reply.body.version, path: reply.body.path, relative: reply.body.relative };
      studio.state.dirty = reply.body.version !== studio.state.version;
      updateSaveDot();
    }
    setStatus("Saved " + reply.body.relative, "ok");
  }, (error) => setStatus(String(error), "bad"));
};
studio.exportTsx = () => {
  closeInlineEditor(true);
  flushEdits();
  const send = () => fetch("/api/edits/export-tsx", { method: "POST", headers: JSON_HEADERS, body: "{}", cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, body: reply }));
  }).then((reply) => {
    if (!reply.ok) {
      setStatus(reply.body.error ? reply.body.error.message : "The TSX was not generated", "bad");
      return;
    }
    copyText(reply.body.tsx, (ok) => setStatus(ok ? "TSX copied (" + reply.body.tsx.length + " chars)" : "Could not copy the TSX", ok ? "ok" : "bad"));
  }, (error) => setStatus(String(error), "bad"));
  whenEditsIdle(send);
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

function postEdits() {
  if (studio.inflight) return;
  const pending = studio.pending;
  if (!pending) return;
  const c = current();
  if (!c) return;
  studio.pending = null;
  const payload = JSON.stringify({ composition: c.id, document: studio.doc, label: pending.label, coalesce: pending.coalesce });
  if (payload.length > MAX_EDITS_BYTES) {
    setStatus("The document is too large to send", "bad");
    return;
  }
  const controller = new AbortController();
  studio.inflight = { controller, coalesce: pending.coalesce };
  fetch("/api/edits", { method: "POST", headers: JSON_HEADERS, body: payload, cache: "no-store", signal: controller.signal }).then((response) => {
    return response.json().then((body) => ({ ok: response.ok, status: response.status, body }));
  }).then((reply) => {
    studio.inflight = null;
    if (!reply.ok) {
      rollbackEdits(reply.body && reply.body.error ? reply.body.error.message : "The edit was refused (" + reply.status + ")");
      return;
    }
    applyEdits(reply.body, !studio.pending && !studio.scheduled);
    if (studio.pending && !studio.scheduled) postEdits();
  }, (error) => {
    if (studio.inflight && studio.inflight.controller === controller) studio.inflight = null;
    if (controller.signal.aborted) return;
    rollbackEdits(String(error));
  });
}

function rollbackEdits(message) {
  studio.pending = null;
  studio.scheduled = false;
  if (studio.state) studio.doc = copyObject(studio.state.document);
  setStatus(message, "bad");
  afterEdit();
}

function applyEdits(state, replace) {
  studio.state = state;
  if (replace || !studio.doc.layers.length) {
    studio.doc = copyObject(state.document || { layers: [] });
  } else {
    (state.document && state.document.layers ? state.document.layers : []).forEach((confirmed) => {
      const local = studio.doc.layers.find((layer) => layer.id === confirmed.id);
      if (local) Object.keys(confirmed).forEach((key) => { if (!(key in local)) local[key] = copyObject(confirmed[key]); });
    });
  }
  const ids = new Set(studio.doc.layers.map((layer) => layer.id));
  const kept = sel.ids.filter((id) => ids.has(id));
  if (kept.length !== sel.ids.length) selectStudio(kept, ids.has(sel.primary) ? sel.primary : null);
  if (state.studioError) setStatus(state.studioError, "bad");
  updateHistory();
  updateSaveDot();
  ensureFrame();
  afterEdit();
  if (app.filmstrip && !canvasGesture && !clipGesture && !diamondGesture) {
    app.thumbsKey = null;
    renderTimeline();
  }
}

function updateHistory() {
  const history = studio.state ? studio.state.history : null;
  const undo = $("undo");
  const redo = $("redo");
  undo.disabled = !history || !history.undo;
  redo.disabled = !history || !history.redo;
  undo.title = history && history.undo ? "Undo " + (history.label || "") : "Nothing to undo";
  redo.title = history && history.redo ? "Redo" : "Nothing to redo";
}

function updateSaveDot() {
  $("save-edits").querySelector(".dot").hidden = !studio.state || !studio.state.dirty;
}

function historyStep(direction) {
  closeInlineEditor(true);
  whenEditsIdle(() => {
    fetch("/api/edits/" + direction, { method: "POST", headers: JSON_HEADERS, body: "{}", cache: "no-store" }).then((response) => {
      return response.json().then((body) => ({ ok: response.ok, body }));
    }).then((reply) => {
      if (!reply.ok) {
        setStatus(reply.body.error ? reply.body.error.message : "Nothing to " + direction, "bad");
        return;
      }
      applyEdits(reply.body, true);
    }, (error) => setStatus(String(error), "bad"));
  });
}

function loadEdits() {
  const c = current();
  if (!c || studio.loading) return Promise.resolve();
  studio.loading = true;
  return fetch("/api/edits?composition=" + encodeURIComponent(c.id), { cache: "no-store" }).then((response) => response.json()).then((state) => {
    studio.loading = false;
    if (state && typeof state.version === "number" && state.composition === c.id) applyEdits(state, true);
  }, () => {
    studio.loading = false;
  });
}

function afterEdit() {
  layoutGizmo();
  if (app.tab === "edit") renderEdit();
  if (app.tab === "layers") renderStudioLayers();
  syncClips();
}
