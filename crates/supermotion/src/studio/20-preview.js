const sel = { ids: [], primary: null };
let canvasGesture = null;
let canvasZoomFrame = 0;
let canvasZoomPending = null;
const POINTERS = new Map();

function layerById(id) { return studio.doc.layers.find((layer) => layer.id === id) || null; }
function selectedLayers() { return sel.ids.map(layerById).filter(Boolean); }
function primaryLayer() { return sel.primary ? layerById(sel.primary) : null; }
function hasStudioSelection() { return selectedLayers().length > 0; }

function layerActive(layer, frame) { return layer.visible !== false && frame >= layer.from && frame < layer.from + layer.duration; }

function easing(kind, p) {
  if (kind === "easeIn") return p * p * p;
  if (kind === "easeOut") return 1 - Math.pow(1 - p, 3);
  if (kind === "easeInOut") return p < 0.5 ? 4 * p * p * p : 1 - Math.pow(-2 * p + 2, 3) / 2;
  if (kind === "spring") return 1 - Math.exp(-6 * p) * Math.cos(2.5 * Math.PI * p);
  return p;
}

function animatedValue(layer, prop, frame) {
  const kfs = layer.keyframes ? layer.keyframes[prop] : null;
  if (!kfs || !kfs.length) return layer[prop];
  const rel = frame - layer.from;
  if (rel <= kfs[0].frame) return kfs[0].value;
  for (let i = 0; i < kfs.length - 1; i++) {
    const a = kfs[i];
    const b = kfs[i + 1];
    if (rel <= b.frame) {
      if (b.frame === a.frame) return b.value;
      return a.value + (b.value - a.value) * easing(a.easing || "linear", (rel - a.frame) / (b.frame - a.frame));
    }
  }
  return kfs[kfs.length - 1].value;
}

function measuredSize(layer) {
  if (locallySized(layer)) return { width: layer.width, height: layer.height };
  const measured = studio.measured ? studio.measured[layer.id] : null;
  if (!measured || !(measured.width > 0) || !(measured.height > 0)) return null;
  if (layer.kind === "badge") return measured;
  if (layer.kind === "text") return { width: layer.width, height: measured.height };
  return null;
}

function locallySized(layer) {
  const area = $("inline-editor");
  return !area.hidden && area.dataset.layerId === layer.id;
}

const BACK_TENSION = 1.70158;

function transitionProgress(transition, local, clipDuration, out) {
  const window = Math.min(transition.duration, clipDuration);
  const start = out ? clipDuration - window : 0;
  if (local < start || local - start >= window) return null;
  const q = (local - start) / window;
  return out ? 1 - easing(transition.easing || "easeOut", q) : easing(transition.easing || "easeOut", q);
}

function layerBox(layer, frame) {
  const measured = layer.kind === "badge" ? measuredSize(layer) : null;
  const width = measured ? measured.width : layer.width;
  const height = measured ? measured.height : layer.height;
  const x = animatedValue(layer, "x", frame);
  const y = animatedValue(layer, "y", frame);
  let dx = 0;
  let dy = 0;
  let scale = animatedValue(layer, "scale", frame) || 1;
  const c = current();
  const local = frame - layer.from;
  [[layer.transitionIn, false], [layer.transitionOut, true]].forEach(([transition, out]) => {
    const p = transition && c ? transitionProgress(transition, local, layer.duration, out) : null;
    if (p === null) return;
    if (transition.kind === "slideUp") dy += (1 - p) * (c.height - y);
    else if (transition.kind === "slideDown") dy -= (1 - p) * (y + height);
    else if (transition.kind === "slideLeft") dx += (1 - p) * (c.width - x);
    else if (transition.kind === "slideRight") dx -= (1 - p) * (x + width);
    else if (transition.kind === "scalePop") {
      const u = p - 1;
      scale *= 1 + (BACK_TENSION + 1) * u * u * u + BACK_TENSION * u * u;
    }
  });
  return {
    x: x + dx, y: y + dy, width, height,
    rotation: animatedValue(layer, "rotation", frame) || 0, scale,
    opacity: animatedValue(layer, "opacity", frame)
  };
}

function unionBox(layers, frame) {
  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
  layers.forEach((layer) => {
    const b = layerBox(layer, frame);
    const w = b.width * b.scale;
    const h = b.height * b.scale;
    left = Math.min(left, b.x + (b.width - w) / 2);
    top = Math.min(top, b.y + (b.height - h) / 2);
    right = Math.max(right, b.x + (b.width + w) / 2);
    bottom = Math.max(bottom, b.y + (b.height + h) / 2);
  });
  return { x: left, y: top, width: right - left, height: bottom - top };
}

function hitLayer(point) {
  const layers = studio.doc.layers;
  for (let i = layers.length - 1; i >= 0; i--) {
    const layer = layers[i];
    if (layer.locked || !layerActive(layer, app.frame)) continue;
    if (pointInLayer(layer, point.x, point.y, app.frame)) return layer;
  }
  return null;
}

function pointInLayer(layer, px, py, frame) {
  const b = layerBox(layer, frame);
  const cx = b.x + b.width / 2;
  const cy = b.y + b.height / 2;
  const dx = px - cx;
  const dy = py - cy;
  const r = (-b.rotation * Math.PI) / 180;
  const cos = Math.cos(r);
  const sin = Math.sin(r);
  const scale = b.scale || 1;
  const lx = (dx * cos - dy * sin) / scale;
  const ly = (dx * sin + dy * cos) / scale;
  const w = b.width;
  const h = b.height;
  const inBox = Math.abs(lx) <= w / 2 && Math.abs(ly) <= h / 2;
  if (layer.kind !== "shape") return inBox;
  if (layer.shape === "rect") return inBox;
  if (layer.shape === "ellipse") return (lx * lx) / (w * w / 4) + (ly * ly) / (h * h / 4) <= 1;
  const u = lx + w / 2;
  const v = ly + h / 2;
  if (layer.shape === "triangle") return pointInPolygon(u, v, [[w / 2, 0], [w, h], [0, h]]);
  if (layer.shape === "star") return pointInPolygon(u, v, starVertices(layer, w, h));
  const tolerance = Math.max(4, lineWidth(layer)) / 2 + 4;
  if (layer.shape === "line") return distanceToSegment(u, v, 0, h / 2, w, h / 2) <= tolerance;
  if (layer.shape === "arrow") {
    const head = headLength(layer);
    const angle = ((layer.headAngle === undefined ? 30 : layer.headAngle) * Math.PI) / 180;
    const tipX = w;
    const tipY = h / 2;
    return distanceToSegment(u, v, 0, h / 2, tipX, tipY) <= tolerance
      || distanceToSegment(u, v, tipX, tipY, tipX - head * Math.cos(angle), tipY + head * Math.sin(angle)) <= tolerance
      || distanceToSegment(u, v, tipX, tipY, tipX - head * Math.cos(angle), tipY - head * Math.sin(angle)) <= tolerance;
  }
  return inBox;
}

function layersUnder(point) {
  return studio.doc.layers.some((layer) => layer.visible !== false && pointInLayer(layer, point.x, point.y, app.frame));
}

function lineWidth(layer) { return layer.stroke && layer.strokeWidth > 0 ? layer.strokeWidth : 4; }
function headLength(layer) { return layer.headLength === undefined ? 24 : layer.headLength; }

function starVertices(layer, w, h) {
  const points = layer.starPoints || 5;
  const inner = layer.starInner === undefined ? 0.45 : layer.starInner;
  const outer = Math.min(w, h) / 2;
  const out = [];
  for (let index = 0; index < points * 2; index++) {
    const radius = index % 2 === 0 ? outer : outer * inner;
    const theta = ((-90 + (360 / (points * 2)) * index) * Math.PI) / 180;
    out.push([w / 2 + radius * Math.cos(theta), h / 2 + radius * Math.sin(theta)]);
  }
  return out;
}

function pointInPolygon(x, y, vertices) {
  let inside = false;
  for (let i = 0, j = vertices.length - 1; i < vertices.length; j = i++) {
    const [xi, yi] = vertices[i];
    const [xj, yj] = vertices[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

function distanceToSegment(px, py, ax, ay, bx, by) {
  const dx = bx - ax;
  const dy = by - ay;
  const length = dx * dx + dy * dy;
  const t = length ? clamp(((px - ax) * dx + (py - ay) * dy) / length, 0, 1) : 0;
  return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
}

function layerCorners(layer, frame) {
  const b = layerBox(layer, frame);
  const w = b.width * (b.scale || 1);
  const h = b.height * (b.scale || 1);
  const cx = b.x + b.width / 2;
  const cy = b.y + b.height / 2;
  const r = (b.rotation * Math.PI) / 180;
  const cos = Math.cos(r);
  const sin = Math.sin(r);
  return [[-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2]].map(([x, y]) => ({ x: cx + x * cos - y * sin, y: cy + x * sin + y * cos }));
}

function polygonsIntersect(a, b) {
  const polys = [a, b];
  for (let p = 0; p < polys.length; p++) {
    const poly = polys[p];
    for (let i = 0; i < poly.length; i++) {
      const p1 = poly[i];
      const p2 = poly[(i + 1) % poly.length];
      const nx = p2.y - p1.y;
      const ny = p1.x - p2.x;
      let minA = Infinity, maxA = -Infinity, minB = Infinity, maxB = -Infinity;
      a.forEach((point) => { const d = point.x * nx + point.y * ny; minA = Math.min(minA, d); maxA = Math.max(maxA, d); });
      b.forEach((point) => { const d = point.x * nx + point.y * ny; minB = Math.min(minB, d); maxB = Math.max(maxB, d); });
      if (maxA < minB || maxB < minA) return false;
    }
  }
  return true;
}

function canvasPoint(event) {
  const rect = $("canvas").getBoundingClientRect();
  const f = displayFactor();
  return { x: (event.clientX - rect.left) / f, y: (event.clientY - rect.top) / f };
}

function viewportPoint(event) {
  const rect = $("viewport").getBoundingClientRect();
  return { x: event.clientX - rect.left, y: event.clientY - rect.top };
}

function pointInCanvas(point) {
  const c = current();
  return !!c && point.x >= 0 && point.y >= 0 && point.x <= c.width && point.y <= c.height;
}

function selectStudio(ids, primary, options) {
  const reveal = !options || options.reveal !== false;
  sel.ids = ids.filter((id) => layerById(id));
  sel.primary = primary && sel.ids.includes(primary) ? primary : sel.ids[sel.ids.length - 1] || null;
  const placeholder = studio.provisional ? layerById(studio.provisional.id) : null;
  if (isImagePlaceholder(placeholder) && !sel.ids.includes(placeholder.id)) {
    studio.provisional = null;
    discardProvisionalLayer(placeholder.id);
    return;
  }
  if (!sel.ids.length) setActiveDiamond(null);
  if (sel.ids.length) {
    app.selectedNode = null;
    app.qaRegion = null;
    $("highlight").hidden = true;
    $("layer-detail").hidden = true;
    const rows = $("layers").children;
    for (let i = 0; i < rows.length; i++) rows[i].setAttribute("aria-selected", "false");
    postSelection(null);
  }
  if (inlineEditing() && !sel.ids.includes($("inline-editor").dataset.layerId)) closeInlineEditor(true);
  syncEditorToFrame();
  syncClips();
  syncLayerRowSelection();
  if (reveal) {
    const row = $("tl").querySelector(".tl-row.studio.selected");
    if (row && row.scrollIntoView) row.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
}

function syncLayerRowSelection() {
  document.querySelectorAll(".studio-layer-row").forEach((row) => {
    row.setAttribute("aria-selected", String(sel.ids.includes(row.dataset.layerId)));
  });
}

function toggleStudioInSelection(id) {
  if (sel.ids.includes(id)) selectStudio(sel.ids.filter((other) => other !== id), sel.primary === id ? null : sel.primary, { reveal: false });
  else selectStudio(sel.ids.concat([id]), sel.primary || id, { reveal: false });
}

function selectAllStudio() {
  if (!studio.doc.layers.length) return;
  selectStudio(studio.doc.layers.map((layer) => layer.id), sel.primary);
}

function invertSelection() {
  selectStudio(studio.doc.layers.map((layer) => layer.id).filter((id) => !sel.ids.includes(id)), null);
}

function selectSameKind() {
  const primary = primaryLayer();
  if (!primary) return;
  selectStudio(studio.doc.layers.filter((layer) => layer.kind === primary.kind).map((layer) => layer.id), primary.id);
}

function setTool(name) {
  if (app.picking) setPicking(false);
  app.tool = name;
  ["select", "text", "shape", "hand", "razor"].forEach((tool) => {
    $("tool-" + tool).setAttribute("aria-pressed", String(tool === name));
  });
  const viewport = $("viewport");
  viewport.classList.toggle("hand", name === "hand");
  viewport.classList.toggle("drawing", name === "text" || name === "shape");
  viewport.classList.toggle("razor", name === "razor");
  $("tl").classList.toggle("razor", name === "razor");
  document.body.dataset.tool = name;
  if (name !== "select") closeInlineEditor(true);
  layoutGizmo();
}

function snapOptions() {
  const defaults = { grid: true, edges: true, centers: true, siblings: true, playhead: true };
  try {
    return Object.assign(defaults, JSON.parse(sessionStorage.getItem("studio.snap-to") || "{}"));
  } catch (error) {
    return defaults;
  }
}

function snapTargets(excludeIds) {
  const c = current();
  const options = snapOptions();
  const inset = (96 * Math.min(c.width, c.height)) / 1080;
  const xs = [];
  const ys = [];
  if (options.edges) xs.push(0, c.width), ys.push(0, c.height);
  if (options.centers) xs.push(c.width / 2), ys.push(c.height / 2);
  xs.push(inset, c.width - inset);
  ys.push(inset, c.height - inset);
  if (c.width > c.height) {
    const reels = (c.width * 9) / 16;
    ys.push((c.height - reels) / 2, (c.height + reels) / 2);
  }
  if (app.snap && options.grid && displayFactor() >= 1) {
    for (let x = app.gridSize; x < c.width; x += app.gridSize) xs.push(x);
    for (let y = app.gridSize; y < c.height; y += app.gridSize) ys.push(y);
  }
  if (options.siblings) {
    studio.doc.layers.forEach((layer) => {
      if (excludeIds.includes(layer.id) || layer.visible === false) return;
      const b = layerBox(layer, app.frame);
      const w = b.width * b.scale;
      const h = b.height * b.scale;
      const x = b.x + (b.width - w) / 2;
      const y = b.y + (b.height - h) / 2;
      xs.push(x, x + w / 2, x + w);
      ys.push(y, y + h / 2, y + h);
    });
  }
  return { xs, ys };
}

function nearestTarget(targets, value, threshold) {
  let best = null;
  for (let i = 0; i < targets.length; i++) {
    const distance = Math.abs(targets[i] - value);
    if (distance <= threshold && (!best || distance < best.distance)) best = { value: targets[i], distance };
  }
  return best;
}

function snapOffset(edges, offset, targets, threshold) {
  let best = null;
  edges.forEach((edge) => {
    const hit = nearestTarget(targets, edge + offset, threshold);
    if (hit && (!best || hit.distance < best.distance)) best = { value: hit.value, distance: hit.distance, delta: hit.value - (edge + offset) };
  });
  return best;
}

function snapMove(box, dx, dy, excludeIds) {
  if (!app.snap) return { dx, dy, guideX: null, guideY: null };
  const threshold = SNAP_PX / displayFactor();
  const targets = snapTargets(excludeIds);
  const sx = snapOffset([box.x, box.x + box.width / 2, box.x + box.width], dx, targets.xs, threshold);
  const sy = snapOffset([box.y, box.y + box.height / 2, box.y + box.height], dy, targets.ys, threshold);
  return { dx: sx ? dx + sx.delta : dx, dy: sy ? dy + sy.delta : dy, guideX: sx ? sx.value : null, guideY: sy ? sy.value : null };
}

function showSnapGuides(guideX, guideY) {
  const layer = $("snap-guides");
  layer.replaceChildren();
  const f = displayFactor();
  if (guideX !== null && guideX !== undefined) {
    const line = element("div", "snap-guide snap-guide-x");
    line.style.left = guideX * f + "px";
    layer.appendChild(line);
  }
  if (guideY !== null && guideY !== undefined) {
    const line = element("div", "snap-guide snap-guide-y");
    line.style.top = guideY * f + "px";
    layer.appendChild(line);
  }
  layer.hidden = layer.childElementCount === 0;
}

function hideSnapGuides() {
  const layer = $("snap-guides");
  layer.replaceChildren();
  layer.hidden = true;
}

function fmtPoints(value) { return Math.abs(value - Math.round(value)) < 0.05 ? String(Math.round(value)) : value.toFixed(1); }

function layoutGizmo() {
  const gizmo = $("gizmo");
  const layers = selectedLayers();
  if (!layers.length || app.picking) {
    gizmo.hidden = true;
    if (!canvasGesture) $("gizmo-badge").hidden = true;
    return;
  }
  const f = displayFactor();
  let box, rotation = 0;
  const multi = layers.length > 1;
  if (multi) {
    box = unionBox(layers, app.frame);
  } else {
    const b = layerBox(layers[0], app.frame);
    const w = b.width * b.scale;
    const h = b.height * b.scale;
    box = { x: b.x + (b.width - w) / 2, y: b.y + (b.height - h) / 2, width: w, height: h };
    rotation = b.rotation;
  }
  gizmo.hidden = false;
  gizmo.classList.toggle("multi", multi);
  gizmo.classList.toggle("inactive", !multi && !layerActive(layers[0], app.frame));
  gizmo.classList.toggle("locked", !multi && !!layers[0].locked);
  gizmo.classList.toggle("no-fill", !multi && layers[0].kind === "shape" && !isStrokeShape(layers[0].shape) && !layers[0].fill);
  gizmo.dataset.layerId = multi ? "" : layers[0].id;
  gizmo.style.left = box.x * f + "px";
  gizmo.style.top = box.y * f + "px";
  gizmo.style.width = box.width * f + "px";
  gizmo.style.height = box.height * f + "px";
  gizmo.style.transform = "rotate(" + rotation + "deg)";
  gizmo.style.setProperty("--r", rotation + "deg");
  if (!$("gizmo-badge").hidden) showGizmoBadge();
}

function isStrokeShape(shape) { return shape === "line" || shape === "arrow"; }

function showGizmoBadge(text) {
  const badge = $("gizmo-badge");
  if (text) badge.firstChild.textContent = text;
  badge.hidden = false;
}

function badgeTextFor(box, rotation) {
  return fmtPoints(box.x) + ", " + fmtPoints(box.y) + "  " + fmtPoints(box.width) + "×" + fmtPoints(box.height) + "  " + (Math.round(rotation * 10) / 10) + "°";
}

function setLayerProperty(doc, id, prop, value, frame) {
  const layer = doc.layers.find((item) => item.id === id);
  if (!layer) return;
  const kfs = layer.keyframes ? layer.keyframes[prop] : null;
  if (kfs && kfs.length) {
    const rel = clamp(Math.round(frame - layer.from), 0, layer.duration - 1);
    const existing = kfs.find((kf) => kf.frame === rel);
    if (existing) existing.value = value;
    else {
      const previous = kfs.filter((kf) => kf.frame < rel).pop();
      kfs.push({ frame: rel, value, easing: previous ? previous.easing || "linear" : "easeOut" });
      kfs.sort((a, b) => a.frame - b.frame);
    }
  } else {
    layer[prop] = value;
  }
}

function beginCanvasGesture(kind, extra) {
  const key = extra.key === undefined ? studio.beginGesture(kind) : extra.key;
  canvasGesture = Object.assign({ kind, key, moved: false, pointerId: extra.pointerId }, extra);
  $("viewport").setPointerCapture(extra.pointerId);
  $("viewport").classList.add("dragging");
  $("gizmo").classList.add("dragging");
  return canvasGesture;
}

function endCanvasGesture() {
  const gesture = canvasGesture;
  if (!gesture) return;
  canvasGesture = null;
  const viewport = $("viewport");
  viewport.classList.remove("dragging");
  $("gizmo").classList.remove("dragging");
  if (viewport.hasPointerCapture && viewport.hasPointerCapture(gesture.pointerId)) viewport.releasePointerCapture(gesture.pointerId);
  hideSnapGuides();
  $("rubber-band").hidden = true;
  if (gesture.key) studio.endGesture(gesture.key);
  $("gizmo-badge").hidden = true;
  layoutGizmo();
}

function startPan(event) {
  beginCanvasGesture("pan", { pointerId: event.pointerId, x: event.clientX, y: event.clientY, key: null });
  if (app.spaceHeld) app.spaceDragged = true;
}

function startMove(event, layer) {
  if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id);
  const origins = selectedLayers().filter((item) => !item.locked).map((item) => ({ id: item.id, x: animatedValue(item, "x", app.frame), y: animatedValue(item, "y", app.frame) }));
  if (!origins.length) return;
  const point = canvasPoint(event);
  beginCanvasGesture("move", { pointerId: event.pointerId, start: point, origins, box: unionBox(selectedLayers(), app.frame), label: "Move" });
}

function startResize(event, handle) {
  const layer = primaryLayer();
  if (!layer || layer.locked) return;
  const b = layerBox(layer, app.frame);
  beginCanvasGesture("resize", {
    pointerId: event.pointerId, start: canvasPoint(event), id: layer.id, handle,
    box: { x: b.x, y: b.y, width: b.width, height: b.height, rotation: b.rotation, scale: b.scale },
    shiftBase: event.shiftKey, label: "Resize"
  });
}

function startRotate(event) {
  const layer = primaryLayer();
  if (!layer || layer.locked) return;
  const b = layerBox(layer, app.frame);
  beginCanvasGesture("rotate", {
    pointerId: event.pointerId, id: layer.id, start: canvasPoint(event), shiftBase: event.shiftKey,
    center: { x: b.x + b.width / 2, y: b.y + b.height / 2 }, label: "Rotate"
  });
}

function startMarquee(event) {
  const point = canvasPoint(event);
  beginCanvasGesture("marquee", { pointerId: event.pointerId, start: point, key: null, additive: event.shiftKey, alt: event.altKey });
}

function startCreate(event, kind) {
  beginCanvasGesture("create", { pointerId: event.pointerId, start: canvasPoint(event), layerKind: kind, key: null, alt: event.altKey });
}

function startPinch(event) {
  const points = Array.from(POINTERS.values());
  const a = points[0];
  const b = points[1];
  if (canvasGesture) {
    endCanvasGesture();
    canvasGesture = null;
  }
  beginCanvasGesture("pinch", { pointerId: event.pointerId, key: null, startDist: Math.hypot(a.x - b.x, a.y - b.y), startZoom: displayFactor() });
}

function drawRubberBand(a, b) {
  const band = $("rubber-band");
  const f = displayFactor();
  band.hidden = false;
  band.style.left = Math.min(a.x, b.x) * f + "px";
  band.style.top = Math.min(a.y, b.y) * f + "px";
  band.style.width = Math.abs(b.x - a.x) * f + "px";
  band.style.height = Math.abs(b.y - a.y) * f + "px";
}

function moveGesture(event) {
  const g = canvasGesture;
  const point = canvasPoint(event);
  const dx = point.x - g.start.x;
  const dy = point.y - g.start.y;
  const f = displayFactor();
  if (!g.moved && Math.hypot(dx * f, dy * f) < DRAG_SLOP) return;
  g.moved = true;
  let next = { dx, dy };
  if (event.shiftKey) {
    if (Math.abs(dx) >= Math.abs(dy)) next = { dx, dy: 0 };
    else next = { dx: 0, dy };
  }
  if (event.altKey || !app.snap) next = Object.assign(next, { guideX: null, guideY: null });
  else {
    const ids = g.origins.map((origin) => origin.id);
    next = snapMove(g.box, next.dx, next.dy, ids);
  }
  showSnapGuides(next.guideX, next.guideY);
  const alt = event.altKey;
  studio.mutate(g.label, (doc) => {
    g.origins.forEach((origin) => {
      setLayerProperty(doc, origin.id, "x", roundPoints(origin.x + next.dx, next.guideX !== null, alt), app.frame);
      setLayerProperty(doc, origin.id, "y", roundPoints(origin.y + next.dy, next.guideY !== null, alt), app.frame);
    });
  }, g.key);
  const layers = selectedLayers();
  const box = layers.length === 1 ? layerBox(layers[0], app.frame) : unionBox(layers, app.frame);
  showGizmoBadge(badgeTextFor(layers.length === 1 ? { x: box.x, y: box.y, width: box.width, height: box.height } : box, layers.length === 1 ? box.rotation : 0));
}

function roundPoints(value, snapped, alt) {
  if (snapped) return Math.round(value * 1000) / 1000;
  return alt ? Math.round(value * 10) / 10 : Math.round(value);
}

function resizeGesture(event) {
  const g = canvasGesture;
  const point = canvasPoint(event);
  const f = displayFactor();
  const b = g.box;
  const cx = b.x + b.width / 2;
  const cy = b.y + b.height / 2;
  const dx = point.x - cx;
  const dy = point.y - cy;
  const r = (-b.rotation * Math.PI) / 180;
  const cos = Math.cos(r);
  const sin = Math.sin(r);
  const scale = b.scale || 1;
  const lx = (dx * cos - dy * sin) / scale;
  const ly = (dx * sin + dy * cos) / scale;
  const [hx, hy] = HANDLE_SIGNS[g.handle];
  let width = hx === 0 ? b.width : Math.max(1, Math.abs(lx + (hx * b.width) / 2));
  let height = hy === 0 ? b.height : Math.max(1, Math.abs(ly + (hy * b.height) / 2));
  let centerX = hx === 0 ? 0 : (lx - (hx * b.width) / 2) / 2;
  let centerY = hy === 0 ? 0 : (ly - (hy * b.height) / 2) / 2;
  if (event.shiftKey && hx !== 0 && hy !== 0) {
    const factor = Math.max(width / b.width, height / b.height);
    width = Math.max(1, b.width * factor);
    height = Math.max(1, b.height * factor);
    centerX = event.altKey ? 0 : (hx * (width - b.width)) / 2;
    centerY = event.altKey ? 0 : (hy * (height - b.height)) / 2;
  } else if (event.altKey) {
    if (hx !== 0) {
      width = Math.max(1, Math.abs(lx) * 2);
      centerX = 0;
    }
    if (hy !== 0) {
      height = Math.max(1, Math.abs(ly) * 2);
      centerY = 0;
    }
  }
  const rr = (b.rotation * Math.PI) / 180;
  const rcos = Math.cos(rr);
  const rsin = Math.sin(rr);
  let x = cx + (centerX * rcos - centerY * rsin) * scale - width / 2;
  let y = cy + (centerX * rsin + centerY * rcos) * scale - height / 2;
  let guideX = null;
  let guideY = null;
  const aspect = event.shiftKey && hx !== 0 && hy !== 0;
  const anchorX = hx > 0 ? x : x + width;
  const anchorY = hy > 0 ? y : y + height;
  if (!event.altKey && app.snap && Math.abs(b.rotation) < 0.5) {
    const threshold = SNAP_PX / f;
    const targets = snapTargets([g.id]);
    const xEdges = hx === 0 ? [] : hx > 0 ? [x + width] : [x];
    const yEdges = hy === 0 ? [] : hy > 0 ? [y + height] : [y];
    const sx = snapOffset(xEdges, 0, targets.xs, threshold);
    const sy = snapOffset(yEdges, 0, targets.ys, threshold);
    if (sx) {
      if (hx > 0) width = Math.max(1, sx.value - x);
      else {
        width = Math.max(1, x + width - sx.value);
        x = sx.value;
      }
      guideX = sx.value;
    }
    if (sy) {
      if (hy > 0) height = Math.max(1, sy.value - y);
      else {
        height = Math.max(1, y + height - sy.value);
        y = sy.value;
      }
      guideY = sy.value;
    }
    if (aspect && (sx || sy)) {
      const ratio = b.width / b.height;
      if (sx && !sy) height = Math.max(1, width / ratio);
      else if (sy && !sx) width = Math.max(1, height * ratio);
      else {
        width = Math.max(width, height * ratio);
        height = Math.max(1, width / ratio);
      }
      x = hx > 0 ? x : anchorX - width;
      y = hy > 0 ? y : anchorY - height;
    }
  }
  showSnapGuides(guideX, guideY);
  const alt = event.altKey;
  const next = { x: roundPoints(x, guideX !== null, alt), y: roundPoints(y, guideY !== null, alt), width: Math.max(1, roundPoints(width, false, alt)), height: Math.max(1, roundPoints(height, false, alt)) };
  studio.mutate(g.label, (doc) => {
    const layer = doc.layers.find((item) => item.id === g.id);
    if (!layer) return;
    layer.width = next.width;
    layer.height = next.height;
    setLayerProperty(doc, g.id, "x", next.x, app.frame);
    setLayerProperty(doc, g.id, "y", next.y, app.frame);
  }, g.key);
  showGizmoBadge(fmtPoints(next.width) + " × " + fmtPoints(next.height));
}

const HANDLE_SIGNS = { n: [0, -1], ne: [1, -1], e: [1, 0], se: [1, 1], s: [0, 1], sw: [-1, 1], w: [-1, 0], nw: [-1, -1] };

function rotateGesture(event) {
  const g = canvasGesture;
  const point = canvasPoint(event);
  let angle = (Math.atan2(point.y - g.center.y, point.x - g.center.x) * 180) / Math.PI + 90;
  if (event.shiftKey) angle = Math.round(angle / 15) * 15;
  else {
    const snapped = Math.round(angle / 90) * 90;
    if (Math.abs(angle - snapped) <= 2) angle = snapped;
  }
  angle = Math.round(angle * 10) / 10;
  studio.mutate(g.label, (doc) => setLayerProperty(doc, g.id, "rotation", angle, app.frame), g.key);
  showGizmoBadge(angle + "°");
}

function marqueeGesture(event) {
  const g = canvasGesture;
  const point = canvasPoint(event);
  const f = displayFactor();
  if (!g.moved && Math.hypot((point.x - g.start.x) * f, (point.y - g.start.y) * f) < DRAG_SLOP) return;
  g.moved = true;
  drawRubberBand(g.start, point);
}

function finishMarquee() {
  const g = canvasGesture;
  if (!g.moved) {
    if (!g.additive) selectStudio([], null);
    return;
  }
  const band = $("rubber-band").getBoundingClientRect();
  const rect = $("canvas").getBoundingClientRect();
  const f = displayFactor();
  const x = (band.left - rect.left) / f;
  const y = (band.top - rect.top) / f;
  const w = band.width / f;
  const h = band.height / f;
  const area = [{ x, y }, { x: x + w, y }, { x: x + w, y: y + h }, { x, y: y + h }];
  const hits = studio.doc.layers.filter((layer) => layer.visible !== false && (g.alt || (!layer.locked && layerActive(layer, app.frame))) && polygonsIntersect(area, layerCorners(layer, app.frame))).map((layer) => layer.id);
  if (g.additive) selectStudio(Array.from(new Set(sel.ids.concat(hits))), sel.primary);
  else selectStudio(hits, hits[hits.length - 1] || null);
}

function createGesture(event) {
  const g = canvasGesture;
  const point = canvasPoint(event);
  const f = displayFactor();
  if (!g.moved && Math.hypot((point.x - g.start.x) * f, (point.y - g.start.y) * f) < DRAG_SLOP) return;
  g.moved = true;
  g.alt = event.altKey;
  g.point = event.shiftKey ? squarePoint(g.start, point) : point;
  drawRubberBand(g.start, g.point);
}

function squarePoint(a, b) {
  const size = Math.max(Math.abs(b.x - a.x), Math.abs(b.y - a.y));
  return { x: a.x + Math.sign(b.x - a.x || 1) * size, y: a.y + Math.sign(b.y - a.y || 1) * size };
}

function finishCreate() {
  const g = canvasGesture;
  const c = current();
  let box;
  const size = defaultSize(g.layerKind);
  if (g.moved && g.point) {
    box = { x: Math.min(g.start.x, g.point.x), y: Math.min(g.start.y, g.point.y), width: Math.max(40, Math.abs(g.point.x - g.start.x)), height: Math.max(24, Math.abs(g.point.y - g.start.y)) };
  } else {
    box = { x: clamp(g.start.x - size.width / 2, 0, Math.max(0, c.width - size.width)), y: clamp(g.start.y - size.height / 2, 0, Math.max(0, c.height - size.height)), width: size.width, height: size.height };
  }
  const round = (value) => roundPoints(value, false, g.alt);
  box = { x: round(box.x), y: round(box.y), width: round(box.width), height: round(box.height) };
  const layer = addLayer(g.layerKind, box, null, g.layerKind === "text");
  setTool("select");
  if (layer && g.layerKind === "text") openInlineEditor(layer.id);
}

function defaultSize(kind) {
  if (kind === "text") return { width: 320, height: 80 };
  if (kind === "badge") return { width: 360, height: 56 };
  return { width: 240, height: 240 };
}

function razorAt(point) {
  const layer = hitLayer(point);
  if (!layer) {
    setStatus("Nothing to split here", "");
    return;
  }
  splitLayer(layer.id, app.frame);
}

function skippedLocks(count) { return count + " locked layer" + (count === 1 ? " was" : "s were") + " skipped"; }

function nudgeSelection(dx, dy) {
  const layers = selectedLayers();
  const movable = layers.filter((layer) => !layer.locked);
  if (!movable.length) {
    if (layers.length) setStatus(skippedLocks(layers.length), "");
    return;
  }
  if (layers.length > movable.length) setStatus(skippedLocks(layers.length - movable.length), "");
  const key = studio.gestureKey("nudge");
  withFocusedSync(() => {
    studio.mutate("Move", (doc) => {
      movable.forEach((layer) => {
        setLayerProperty(doc, layer.id, "x", Math.round(animatedValue(layer, "x", app.frame) + dx), app.frame);
        setLayerProperty(doc, layer.id, "y", Math.round(animatedValue(layer, "y", app.frame) + dy), app.frame);
      });
    }, key);
  });
}

function duplicateSelection() { duplicateUnlocked(selectedLayers()); }

function duplicateUnlocked(layers, keepTab) {
  if (!layers.length) return;
  const unlocked = layers.filter((layer) => !layer.locked);
  if (!unlocked.length) {
    setStatus(skippedLocks(layers.length), "bad");
    return;
  }
  if (layers.length > unlocked.length) setStatus(skippedLocks(layers.length - unlocked.length), "");
  const ids = studio.duplicate(unlocked.map((layer) => layer.id));
  if (ids.length) {
    selectStudio(ids, ids[ids.length - 1]);
    if (!keepTab) setTab("edit");
  }
}

function deleteSelection() {
  if (activeDiamond) {
    deleteKeyframe(activeDiamond);
    return;
  }
  const layers = selectedLayers();
  if (!layers.length) return;
  const removable = layers.filter((layer) => !layer.locked);
  if (!removable.length) {
    setStatus(skippedLocks(layers.length), "bad");
    return;
  }
  const skipped = layers.length - removable.length;
  const removed = new Set(removable.map((layer) => layer.id));
  studio.remove(Array.from(removed));
  if (skipped) setStatus(skippedLocks(skipped) + "; " + deletedLabel(removable), "");
  selectStudio(sel.ids.filter((id) => !removed.has(id)), removed.has(sel.primary) ? null : sel.primary);
}

function splitSelected() {
  const layers = primaryLayer() ? selectedLayers() : [];
  if (!layers.length) return;
  let split = 0;
  let locked = 0;
  let outside = null;
  layers.forEach((layer) => {
    if (layer.locked) locked++;
    else if (app.frame > layer.from && app.frame < layer.from + layer.duration) {
      if (studio.split(layer.id, app.frame)) split++;
    } else if (!outside || layer.id === sel.primary) outside = layer;
  });
  const skipped = locked ? "; " + skippedLocks(locked) : "";
  if (split) setStatus("Split " + split + " layer" + (split === 1 ? "" : "s") + " at frame " + app.frame + skipped, "ok");
  else if (locked && !outside) setStatus(skippedLocks(locked), "bad");
  else if (outside) setStatus("The playhead is outside " + outside.name + skipped, "bad");
}

function splitLayer(id, frame) {
  const layer = layerById(id);
  if (!layer) return;
  if (layer.locked) {
    setStatus(skippedLocks(1), "bad");
    return;
  }
  if (frame <= layer.from || frame >= layer.from + layer.duration) {
    setStatus("The playhead is outside " + layer.name, "bad");
    return;
  }
  const created = studio.split(id, frame);
  if (created) setStatus("Split " + layer.name + " at frame " + frame, "ok");
}

function copySelection() {
  const layers = selectedLayers();
  if (!layers.length) return;
  studio.clipboard = layers.map((layer) => copyObject(layer));
  setStatus("Copied " + layers.length + " layer" + (layers.length === 1 ? "" : "s"), "ok");
}

function cutSelection() {
  const layers = selectedLayers();
  if (!layers.length) return;
  const cuttable = layers.filter((layer) => !layer.locked);
  if (!cuttable.length) {
    setStatus(skippedLocks(layers.length), "bad");
    return;
  }
  studio.clipboard = cuttable.map((layer) => copyObject(layer));
  const ids = new Set(cuttable.map((layer) => layer.id));
  studio.remove(Array.from(ids), "Cut");
  selectStudio(sel.ids.filter((id) => !ids.has(id)), ids.has(sel.primary) ? null : sel.primary);
  setStatus("Cut " + cuttable.length + " layer" + (cuttable.length === 1 ? "" : "s"), "ok");
}

function pasteClipboard() {
  const items = studio.clipboard;
  if (!items || !items.length) {
    setStatus("Nothing to paste", "");
    return;
  }
  const total = duration();
  const created = [];
  studio.mutate("Paste", (doc) => {
    const indexes = sel.ids.map((id) => doc.layers.findIndex((layer) => layer.id === id)).filter((index) => index >= 0);
    const base = indexes.length ? Math.max.apply(null, indexes) + 1 : doc.layers.length;
    items.forEach((item, offset) => {
      const copy = copyObject(item);
      copy.id = newLayerId();
      copy.name = uniqueName(doc, item.name.replace(/ \d+$/, ""));
      copy.x = item.x + 16;
      copy.y = item.y + 16;
      copy.from = Math.min(item.from, Math.max(0, total - 1));
      copy.duration = Math.max(1, Math.min(item.duration, total - copy.from));
      if (copy.keyframes) {
        ["x", "y"].forEach((prop) => {
          (copy.keyframes[prop] || []).forEach((kf) => { kf.value += 16; });
        });
      }
      doc.layers.splice(base + offset, 0, copy);
      created.push(copy.id);
    });
  }, studio.beginGesture("paste"));
  if (created.length) {
    selectStudio(created, created[created.length - 1]);
    setTab("edit");
  }
}

function uniqueName(doc, base, exceptId) {
  const names = new Set(doc.layers.filter((layer) => layer.id !== exceptId).map((layer) => layer.name));
  const stem = Array.from(base).slice(0, 80).join("");
  const capped = (tail) => Array.from(stem).slice(0, 80 - tail.length).join("") + tail;
  if (!names.has(stem)) return stem;
  for (let n = 2; n < 1000; n++) {
    const name = capped(" " + n);
    if (!names.has(name)) return name;
  }
  return capped(" " + Date.now());
}

const ALIGN_LABELS = { left: "Align left", right: "Align right", top: "Align top", bottom: "Align bottom", "center-h": "Centre horizontally", "center-v": "Centre vertically" };

function alignSelection(kind) {
  const layers = selectedLayers();
  if (layers.length < 2) return;
  const movable = layers.filter((layer) => !layer.locked);
  if (!movable.length) {
    setStatus(skippedLocks(layers.length), "");
    return;
  }
  const union = unionBox(layers, app.frame);
  const horizontal = kind === "left" || kind === "right" || kind === "center-h";
  studio.mutate(ALIGN_LABELS[kind], (doc) => {
    movable.forEach((layer) => {
      const b = layerBox(layer, app.frame);
      const w = b.width * b.scale;
      const h = b.height * b.scale;
      let value;
      if (kind === "left") value = union.x - (b.width - w) / 2;
      else if (kind === "right") value = union.x + union.width - w - (b.width - w) / 2;
      else if (kind === "center-h") value = union.x + union.width / 2 - b.width / 2;
      else if (kind === "top") value = union.y - (b.height - h) / 2;
      else if (kind === "bottom") value = union.y + union.height - h - (b.height - h) / 2;
      else value = union.y + union.height / 2 - b.height / 2;
      setLayerProperty(doc, layer.id, horizontal ? "x" : "y", Math.round(value), app.frame);
    });
  }, studio.beginGesture("align"));
  setStatus(ALIGN_LABELS[kind], "ok");
}

function distributeSelection(axis) {
  const layers = selectedLayers();
  if (layers.length < 3) {
    setStatus("Distribute needs three or more layers", "");
    return;
  }
  const movable = layers.filter((layer) => !layer.locked);
  if (movable.length < 3) {
    setStatus(skippedLocks(layers.length - movable.length), "");
    return;
  }
  const horizontal = axis === "h";
  const boxes = movable.map((layer) => {
    const b = layerBox(layer, app.frame);
    const w = b.width * b.scale;
    const h = b.height * b.scale;
    const inset = horizontal ? (b.width - w) / 2 : (b.height - h) / 2;
    const base = horizontal ? b.x : b.y;
    return { layer, inset, lead: base + inset, size: horizontal ? w : h };
  }).sort((a, b) => a.lead - b.lead);
  const first = boxes[0];
  const last = boxes[boxes.length - 1];
  const middle = boxes.slice(1, -1);
  const gap = (last.lead - first.lead - first.size - middle.reduce((sum, item) => sum + item.size, 0)) / (boxes.length - 1);
  if (!(gap > 0)) {
    setStatus("Distribute needs room between the outer layers; nothing moved", "");
    return;
  }
  studio.mutate(horizontal ? "Distribute horizontally" : "Distribute vertically", (doc) => {
    let cursor = first.lead + first.size + gap;
    middle.forEach((item) => {
      setLayerProperty(doc, item.layer.id, horizontal ? "x" : "y", Math.round(cursor - item.inset), app.frame);
      cursor += item.size + gap;
    });
  }, studio.beginGesture("distribute"));
  setStatus("Distributed " + movable.length + " layers " + (horizontal ? "horizontally" : "vertically"), "ok");
}

const ARRANGE_LABELS = { forward: "Bring forward", backward: "Send backward", front: "Bring to front", back: "Send to back" };

function arrangeSelection(mode) {
  const ids = sel.ids;
  if (!ids.length) return;
  studio.mutate(ARRANGE_LABELS[mode], (doc) => {
    const indexes = ids.map((id) => doc.layers.findIndex((layer) => layer.id === id)).filter((index) => index >= 0);
    if (mode === "front" || mode === "back") {
      const moved = [];
      indexes.slice().sort((a, b) => b - a).forEach((index) => moved.unshift(doc.layers.splice(index, 1)[0]));
      if (mode === "front") doc.layers.push.apply(doc.layers, moved);
      else doc.layers.unshift.apply(doc.layers, moved);
      return;
    }
    const occupied = new Set(indexes);
    const step = mode === "forward" ? 1 : -1;
    indexes.slice().sort((a, b) => (mode === "forward" ? b - a : a - b)).forEach((index) => {
      const other = index + step;
      if (other < 0 || other >= doc.layers.length || occupied.has(other)) return;
      const layer = doc.layers[index];
      doc.layers[index] = doc.layers[other];
      doc.layers[other] = layer;
      occupied.delete(index);
      occupied.add(other);
    });
  }, studio.beginGesture("arrange"));
}

function inlineEditing() { return !$("inline-editor").hidden; }

function openInlineEditor(id) {
  const layer = id ? layerById(id) : primaryLayer();
  if (!layer || (layer.kind !== "text" && layer.kind !== "badge")) return false;
  if (layer.locked) {
    setStatus("Unlock " + layer.name + " to edit its text", "");
    return false;
  }
  if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id);
  if (app.playing) pause();
  const area = $("inline-editor");
  const fresh = !!studio.provisional && studio.provisional.id === layer.id;
  area.dataset.layerId = layer.id;
  area.dataset.original = layer.text;
  area.dataset.sizes = JSON.stringify([layer.width, layer.height]);
  area.dataset.key = fresh ? studio.provisional.key : studio.beginGesture("edit-text");
  area.value = layer.text;
  area.hidden = false;
  app.hideLayer = layer.id;
  app.shownKey = null;
  ensureFontFace(layer.fontFamily);
  layoutInlineEditor();
  area.focus();
  area.select();
  ensureFrame();
  return true;
}

function ensureFontFace(family) {
  if (!family || app.fontFaces[family] !== undefined || !window.FontFace || !contractReady()) return;
  app.fontFaces[family] = "pending";
  const face = new FontFace('"' + family + '"', "url(/api/fonts/" + encodeURIComponent(family) + ")");
  face.load().then((loaded) => {
    document.fonts.add(loaded);
    app.fontFaces[family] = "ok";
    if (inlineEditing()) layoutInlineEditor();
  }, () => {
    app.fontFaces[family] = "missing";
  });
}

function layoutInlineEditor() {
  const area = $("inline-editor");
  if (area.hidden) return;
  const layer = layerById(area.dataset.layerId);
  if (!layer) {
    closeInlineEditor(true);
    return;
  }
  const b = layerBox(layer, app.frame);
  const f = displayFactor();
  const family = layer.fontFamily || "Inter";
  area.style.left = b.x * f + "px";
  area.style.top = b.y * f + "px";
  area.style.width = b.width * f + "px";
  area.style.height = b.height * f + "px";
  area.style.transform = "rotate(" + b.rotation + "deg) scale(" + b.scale + ")";
  area.style.fontFamily = JSON.stringify(family) + ", system-ui, sans-serif";
  area.style.fontSize = layer.fontSize * f + "px";
  area.style.fontWeight = String(layer.fontWeight);
  area.style.fontStyle = layer.fontStyle || "normal";
  area.style.letterSpacing = layer.letterSpacing * f + "px";
  area.style.lineHeight = layer.fontSize * layer.lineHeight * f + "px";
  area.style.textAlign = layer.align;
  area.style.textTransform = layer.textTransform || "none";
  area.style.textDecoration = layer.textDecoration || "none";
  area.style.whiteSpace = layer.kind === "badge" && !layer.maxWidth ? "pre" : "pre-wrap";
  area.style.color = layer.color ? layer.color.slice(0, 7) : "#ffffff";
  area.style.background = layer.kind === "badge" && layer.fill ? layer.fill : "transparent";
  area.style.borderRadius = (layer.radius || 0) * f + "px";
  area.style.textAlignLast = layer.align === "center" ? "center" : "auto";
  const lines = Math.max(1, layer.text.split("\n").length);
  const textHeight = lines * layer.fontSize * layer.lineHeight * f;
  const padTop = Math.max(0, (b.height * f - textHeight) / 2);
  if (layer.kind === "badge") {
    const pad = (layer.padding || 0) * f;
    area.style.padding = pad + "px";
    area.style.boxSizing = "border-box";
  } else {
    area.style.padding = "0";
    area.style.paddingTop = padTop + "px";
  }
}

function closeInlineEditor(commit) {
  const area = $("inline-editor");
  if (area.hidden) return;
  const id = area.dataset.layerId;
  const key = area.dataset.key;
  const original = area.dataset.original;
  const sizes = JSON.parse(area.dataset.sizes);
  const text = area.value;
  const provisional = studio.provisional && studio.provisional.id === id ? studio.provisional : null;
  const layer = layerById(id);
  studio.provisional = null;
  area.hidden = true;
  area.value = "";
  delete area.dataset.layerId;
  delete area.dataset.key;
  delete area.dataset.original;
  delete area.dataset.sizes;
  app.hideLayer = null;
  if (layer && !commit && text !== original) {
    layer.text = original;
    layer.width = sizes[0];
    layer.height = sizes[1];
  }
  if (provisional && (!commit || !text.length)) {
    discardProvisionalLayer(provisional.id);
    setStatus("Layer removed", "");
  } else if (provisional && layer) {
    commitInlineText(layer, text, provisional.key, provisional.label, true);
  } else if (layer && commit && text !== original) {
    commitInlineText(layer, text, key, "Edit Text");
  }
  layoutGizmo();
  ensureFrame();
}

function commitInlineText(layer, text, key, label, fresh) {
  studio.mutate(label, (doc) => {
    const target = doc.layers.find((item) => item.id === layer.id);
    if (!target) return;
    target.text = text;
    const defaultName = target.kind.charAt(0).toUpperCase() + target.kind.slice(1);
    const firstLine = text.split("\n")[0].trim();
    if (firstLine && (fresh || target.name === defaultName)) target.name = uniqueName(doc, firstLine.slice(0, 24), target.id);
  }, key);
}

let measureContext = null;

function estimateTextSize(layer, text) {
  if (!measureContext) measureContext = document.createElement("canvas").getContext("2d");
  const family = layer.fontFamily || "Inter";
  measureContext.font = (layer.fontStyle || "normal") + " " + layer.fontWeight + " " + layer.fontSize + 'px "' + family + '", system-ui, sans-serif';
  measureContext.letterSpacing = (layer.letterSpacing || 0) + "px";
  const transform = layer.textTransform || "none";
  const show = (line) => transform === "uppercase" ? line.toUpperCase() : transform === "lowercase" ? line.toLowerCase() : transform === "capitalize" ? line.replace(/(^|\s)(\S)/g, (m, a, b) => a + b.toUpperCase()) : line;
  const padding = layer.kind === "badge" ? layer.padding || 0 : 0;
  const limit = layer.maxWidth ? layer.maxWidth - 2 * padding : layer.kind === "badge" ? Infinity : layer.width;
  let lines = 0;
  let widest = 0;
  text.split("\n").forEach((paragraph) => {
    const shown = show(paragraph);
    const width = measureContext.measureText(shown).width;
    if (shown.length && limit < width && /\s/.test(shown)) {
      const words = shown.split(/(\s+)/);
      let line = "";
      const flush = () => {
        lines++;
        widest = Math.max(widest, measureContext.measureText(line).width);
        line = "";
      };
      words.forEach((word) => {
        if (line && measureContext.measureText(line + word).width > limit) flush();
        line += word;
      });
      flush();
    } else {
      lines++;
      widest = Math.max(widest, width);
    }
  });
  lines = Math.max(1, lines);
  const height = Math.round(lines * layer.fontSize * layer.lineHeight + 2 * padding);
  if (layer.kind !== "badge") return { width: layer.width, height };
  return { width: Math.round(layer.maxWidth ? Math.min(layer.maxWidth, Math.max(layer.width, widest + 2 * padding)) : Math.max(layer.width, widest + 2 * padding)), height: Math.max(layer.height, height) };
}

function setupInlineEditor() {
  const area = $("inline-editor");
  area.maxLength = 4000;
  area.addEventListener("input", () => {
    if (area.hidden) return;
    const layer = layerById(area.dataset.layerId);
    if (!layer) return;
    layer.text = area.value;
    const sizes = JSON.parse(area.dataset.sizes);
    const base = Object.assign({}, layer, { width: sizes[0], height: sizes[1] });
    const size = estimateTextSize(base, layer.text);
    layer.width = size.width;
    layer.height = size.height;
    layoutInlineEditor();
    layoutGizmo();
    if (app.tab === "edit") renderEdit();
  });
  area.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeInlineEditor(false);
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      closeInlineEditor(true);
    } else if (event.key === "Tab") {
      event.preventDefault();
    }
  });
  area.addEventListener("blur", () => {
    if (!area.hidden) closeInlineEditor(true);
  });
}

function resetLayers() {
  if (app.layersRequest) app.layersRequest.abort();
  app.layersRequest = null;
  app.layersKey = null;
  app.layersTree = null;
  app.selectedNode = null;
  app.pendingNodeName = null;
  app.qaRegion = null;
  $("highlight").hidden = true;
  $("layer-detail").hidden = true;
  $("layer-detail").textContent = "";
  $("layers").textContent = "";
  $("layers-status").textContent = "Pause on a frame to see its layers.";
}

function layersWanted() { return (app.tab === "layers" || app.picking) && !app.playing && !app.scrubbing; }

function loadLayers(point) {
  const c = current();
  if (!c || app.version === null || (!point && !layersWanted())) return;
  const key = app.version + "|" + c.id + "|" + app.frame;
  if (!point && app.layersKey === key && app.pendingNodeName === null) return;
  if (app.layersRequest) app.layersRequest.abort();
  const controller = new AbortController();
  app.layersRequest = controller;
  app.layersKey = key;
  $("layers-status").textContent = "Reading the layers of frame " + app.frame;
  fetch(inspectUrl(point), { cache: "no-store", signal: controller.signal }).then((response) => {
    return response.json().then((body) => ({ ok: response.ok, body }));
  }).then((reply) => {
    if (app.layersRequest !== controller) return;
    app.layersRequest = null;
    if (!reply.ok) {
      app.layersKey = null;
      $("layers-status").textContent = reply.body.error ? reply.body.error.message : "The layers could not be read";
      return;
    }
    const keep = app.selectedNode && app.layersTree && app.layersTree.frame === reply.body.frame ? app.selectedNode.id : null;
    app.layersTree = reply.body;
    if (point) selectNode(reply.body.hit, true);
    else if (app.pendingNodeName !== null) {
      const name = app.pendingNodeName;
      app.pendingNodeName = null;
      selectNode(findNodeForTrack(name), true);
    } else selectNode(keep, false);
    renderLayers();
  }).catch((error) => {
    if (controller.signal.aborted) return;
    app.layersKey = null;
    $("layers-status").textContent = String(error);
  });
}

function findNodeForTrack(name) {
  const nodes = app.layersTree ? app.layersTree.nodes : [];
  const whole = nodes.find((node) => node.text === name);
  if (whole) return whole.id;
  const parts = String(name).split(" / ").map((part) => part.trim()).filter(Boolean);
  for (let i = 0; i < parts.length; i++) {
    const exact = nodes.find((node) => node.text === parts[i]);
    if (exact) return exact.id;
  }
  for (let i = 0; i < parts.length; i++) {
    const prefix = parts[i].replace(/…$/, "");
    const partial = nodes.find((node) => node.text && node.text.startsWith(prefix));
    if (partial) return partial.id;
  }
  return null;
}

function selectTrackNode(name) {
  app.pendingNodeName = name;
  setTab("layers");
  loadLayers();
}

function nodeLabel(node) {
  if (node.text) return node.text;
  if (node.color) return node.color;
  return node.kind;
}

function renderLayers() {
  const list = $("layers");
  list.textContent = "";
  const tree = app.layersTree;
  if (!tree) return;
  $("layers-status").textContent = tree.nodes.length + " layers in frame " + tree.frame + (app.picking ? ". Click the frame to select one." : "");
  tree.nodes.forEach((node) => {
    const row = element("button", "layer-row");
    row.type = "button";
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(!!app.selectedNode && app.selectedNode.id === node.id));
    row.style.paddingLeft = 6 + node.depth * 12 + "px";
    row.appendChild(element("span", "layer-kind", node.kind));
    if (node.color) {
      const swatch = element("span", "layer-swatch");
      swatch.style.background = node.color;
      row.appendChild(swatch);
    }
    row.appendChild(element("span", "layer-name", nodeLabel(node)));
    if (node.bounds) row.appendChild(element("span", "layer-size", Math.round(node.bounds.w) + " x " + Math.round(node.bounds.h)));
    row.addEventListener("click", () => { selectNode(node.id, true); });
    list.appendChild(row);
  });
  const selected = list.querySelector('[aria-selected="true"]');
  if (selected && selected.scrollIntoView) selected.scrollIntoView({ block: "nearest" });
}

function selectNode(id, post) {
  const tree = app.layersTree;
  const node = tree && id !== null && id !== undefined ? tree.nodes[id] || null : null;
  app.selectedNode = node;
  if (node) selectStudio([], null);
  showHighlight();
  const detail = $("layer-detail");
  detail.hidden = !node;
  detail.textContent = node ? JSON.stringify(node, null, 2) : "";
  const rows = $("layers").children;
  for (let i = 0; i < rows.length; i++) rows[i].setAttribute("aria-selected", String(!!node && i === node.id));
  if (post) postSelection(node);
  renderEdit();
}

function showHighlight() {
  const c = current();
  const box = $("highlight");
  const region = app.qaRegion && app.qaRegion.frame === app.frame ? app.qaRegion : null;
  const node = app.selectedNode;
  const bounds = region ? region : node && node.bounds ? node.bounds : null;
  const visible = !!(c && bounds && (region || (app.layersTree && app.layersTree.frame === app.frame)));
  box.hidden = !visible;
  box.classList.toggle("error", !!region);
  if (!visible) return;
  box.style.left = (bounds.x / c.width) * 100 + "%";
  box.style.top = (bounds.y / c.height) * 100 + "%";
  box.style.width = (bounds.w / c.width) * 100 + "%";
  box.style.height = (bounds.h / c.height) * 100 + "%";
}

function postSelection(node) {
  const c = current();
  const body = node && c ? { composition: c.id, version: app.version, frame: app.layersTree.frame, node } : null;
  fetch("/api/selection", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).catch(() => {});
}

function setPicking(on) {
  if (on && app.tool !== "select") setTool("select");
  app.picking = on;
  $("pick").setAttribute("aria-pressed", String(on));
  $("viewport").classList.toggle("picking", on);
  if (on) {
    pause();
    setTab("layers");
  }
  layoutGizmo();
  renderLayers();
}

function pickAt(event) {
  const c = current();
  const rect = $("canvas").getBoundingClientRect();
  if (!c || !(rect.width > 0) || !(rect.height > 0)) return;
  const x = ((event.clientX - rect.left) / rect.width) * c.width;
  const y = ((event.clientY - rect.top) / rect.height) * c.height;
  if (x < 0 || y < 0 || x > c.width || y > c.height) return;
  pause();
  loadLayers({ x, y });
}

function toggleGrid() {
  app.grid = !app.grid;
  storeFlag("studio.show-grid", app.grid);
  updateZoomButtons();
  setStatus(app.grid ? "Grid on" : "Grid off", "");
}

function toggleSnap() {
  app.snap = !app.snap;
  storeFlag("studio.snap", app.snap);
  updateZoomButtons();
  setStatus(app.snap ? "Snap on (N)" : "Snap off (N)", "");
}

function setSnapOption(key, value) {
  const options = snapOptions();
  options[key] = value;
  try { sessionStorage.setItem("studio.snap-to", JSON.stringify(options)); } catch (error) {}
}

function drawRulers() {
  const c = current();
  if (!c) return;
  const f = displayFactor();
  const size = viewportSize();
  const ruler = 20;
  const ox = $("canvas").offsetLeft;
  const oy = $("canvas").offsetTop;
  const dpr = window.devicePixelRatio || 1;
  const step = f >= 0.5 ? 100 : 1000;
  const minor = step / 10;
  const rx = $("ruler-x");
  const ry = $("ruler-y");
  sizeCanvas(rx, size.width - ruler, ruler, dpr);
  sizeCanvas(ry, ruler, size.height - ruler, dpr);
  const cx = rx.getContext("2d");
  const cy = ry.getContext("2d");
  cx.strokeStyle = "#3a4150";
  cy.strokeStyle = "#3a4150";
  cx.fillStyle = "#8b94a5";
  cy.fillStyle = "#8b94a5";
  cx.font = '10px ui-monospace, "SF Mono", Menlo, Consolas, monospace';
  cy.font = '10px ui-monospace, "SF Mono", Menlo, Consolas, monospace';
  const first = Math.floor(((ruler - ox) / f) / minor) * minor;
  const last = ((size.width - ox) / f);
  for (let x = first; x <= last; x += minor) {
    const px = ox + x * f - ruler;
    const major = Math.round(x) % step === 0;
    cx.beginPath();
    cx.moveTo(Math.round(px) + 0.5, major ? 7 : 14);
    cx.lineTo(Math.round(px) + 0.5, ruler);
    cx.stroke();
    if (major) cx.fillText(String(Math.round(x)), px + 3, 10);
  }
  const firstY = Math.floor(((ruler - oy) / f) / minor) * minor;
  const lastY = (size.height - oy) / f;
  for (let y = firstY; y <= lastY; y += minor) {
    const py = oy + y * f - ruler;
    const major = Math.round(y) % step === 0;
    cy.beginPath();
    cy.moveTo(major ? 7 : 14, Math.round(py) + 0.5);
    cy.lineTo(ruler, Math.round(py) + 0.5);
    cy.stroke();
    if (major) {
      cy.save();
      cy.translate(10, py - 3);
      cy.rotate(-Math.PI / 2);
      cy.fillText(String(Math.round(y)), 0, 0);
      cy.restore();
    }
  }
}

function sizeCanvas(canvas, width, height, dpr) {
  const w = Math.max(0, Math.floor(width));
  const h = Math.max(0, Math.floor(height));
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  canvas.style.width = w + "px";
  canvas.style.height = h + "px";
  const context = canvas.getContext("2d");
  context.setTransform(dpr, 0, 0, dpr, 0, 0);
  context.clearRect(0, 0, w, h);
}

function showLayerMenu(event, layerId) {
  event.preventDefault();
  const layer = layerById(layerId);
  if (layer && !sel.ids.includes(layerId)) selectStudio([layerId], layerId);
  const layers = selectedLayers();
  if (!layers.length) return;
  const single = layers.length === 1 ? layers[0] : null;
  openMenu({ x: event.clientX, y: event.clientY }, [
    { title: "Arrange" },
    { label: "Bring to front", hint: hintFor("Shift+]"), action: () => arrangeSelection("front") },
    { label: "Bring forward", hint: hintFor("]"), action: () => arrangeSelection("forward") },
    { label: "Send backward", hint: hintFor("["), action: () => arrangeSelection("backward") },
    { label: "Send to back", hint: hintFor("Shift+["), action: () => arrangeSelection("back") },
    { separator: true },
    { title: "Align" },
    ...[["left", "Align left"], ["right", "Align right"], ["top", "Align top"], ["bottom", "Align bottom"], ["center-h", "Centre horizontally"], ["center-v", "Centre vertically"]].map(([kind, label]) => ({ label, disabled: layers.length < 2, action: () => alignSelection(kind) })),
    { label: "Distribute horizontally", disabled: layers.length < 3, action: () => distributeSelection("h") },
    { label: "Distribute vertically", disabled: layers.length < 3, action: () => distributeSelection("v") },
    { separator: true },
    { label: "Copy", hint: hintFor(MOD + "+C"), action: copySelection },
    { label: "Duplicate", hint: hintFor(MOD + "+D"), action: duplicateSelection },
    { label: single ? (single.locked ? "Unlock" : "Lock") : "Lock", action: () => lockLayers(layers, single ? !single.locked : true) },
    { label: single ? (single.visible === false ? "Show" : "Hide") : (layers.every((l) => l.visible === false) ? "Show" : "Hide"), action: () => showLayers(layers, single ? single.visible === false : layers.some((l) => l.visible === false)) },
    { label: "Delete", hint: hintFor("⌫"), danger: true, action: deleteSelection },
  ]);
}

function lockLayers(layers, lock) {
  const ids = layers.map((layer) => layer.id);
  studio.mutate(lock ? "Lock" : "Unlock", (doc) => { doc.layers.forEach((layer) => { if (ids.includes(layer.id)) layer.locked = lock; }); }, studio.beginGesture("lock"));
}

function showLayers(layers, show) {
  const ids = layers.map((layer) => layer.id);
  studio.mutate(show ? "Show" : "Hide", (doc) => { doc.layers.forEach((layer) => { if (ids.includes(layer.id)) layer.visible = show; }); }, studio.beginGesture("visible"));
}

function hintFor(keys) { return keys.split(" ").map(keyChord).join(" "); }

function setupPreview() {
  const viewport = $("viewport");
  viewport.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 && event.button !== 1) return;
    if (event.target.closest("#inline-editor") || event.target.closest("#error") || event.target.closest(".fs-transport") || event.target.closest(".ruler")) return;
    POINTERS.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (POINTERS.size === 2) {
      startPinch(event);
      return;
    }
    if (app.picking) {
      pickAt(event);
      return;
    }
    const point = canvasPoint(event);
    if (event.button === 1 || app.tool === "hand" || app.spaceHeld) {
      startPan(event);
      return;
    }
    const handle = event.target.closest("[data-handle]");
    if (app.tool === "select" && handle && hasStudioSelection()) {
      const name = handle.dataset.handle;
      if (name === "move") {
        const hit = hitLayer(point);
        if (!hit && sel.ids.length > 1) {
          startMarquee(event);
          return;
        }
        if (event.shiftKey) {
          const target = hit || primaryLayer();
          if (target) toggleStudioInSelection(target.id);
          return;
        }
        if (hit && !sel.ids.includes(hit.id)) {
          selectStudio([hit.id], hit.id);
          return;
        }
        startMove(event, primaryLayer());
        return;
      }
      if (name === "rotate") startRotate(event);
      else startResize(event, name);
      return;
    }
    if (!pointInCanvas(point)) {
      if (app.tool === "select") startMarquee(event);
      return;
    }
    if (app.tool === "razor") {
      razorAt(point);
      return;
    }
    if (app.tool === "text" || app.tool === "shape") {
      startCreate(event, app.tool);
      return;
    }
    const hit = hitLayer(point);
    if (hit) {
      if (event.shiftKey) {
        toggleStudioInSelection(hit.id);
        if (!sel.ids.includes(hit.id)) return;
      } else if (!sel.ids.includes(hit.id)) selectStudio([hit.id], hit.id);
      startMove(event, hit);
      return;
    }
    startMarquee(event);
  });
  viewport.addEventListener("pointermove", (event) => {
    if (POINTERS.has(event.pointerId)) POINTERS.set(event.pointerId, { x: event.clientX, y: event.clientY });
    const g = canvasGesture;
    if (!g) {
      const point = canvasPoint(event);
      $("pointer-readout").textContent = pointInCanvas(point) ? "x " + Math.round(point.x) + "  y " + Math.round(point.y) : "";
      return;
    }
    if (g.kind === "pinch") {
      const points = Array.from(POINTERS.values());
      if (points.length < 2) return;
      const dist = Math.hypot(points[0].x - points[1].x, points[0].y - points[1].y);
      if (g.startDist < 1) {
        if (dist < 1) return;
        g.startDist = dist;
        g.startZoom = displayFactor();
      }
      const rect = viewport.getBoundingClientRect();
      const mid = { x: (points[0].x + points[1].x) / 2 - rect.left, y: (points[0].y + points[1].y) / 2 - rect.top };
      setZoom(clamp(g.startZoom * (dist / g.startDist), 0.05, 16), mid);
      return;
    }
    if (g.kind === "pan") {
      app.pan.x += event.clientX - g.x;
      app.pan.y += event.clientY - g.y;
      g.x = event.clientX;
      g.y = event.clientY;
      layoutCanvas();
      return;
    }
    if (g.kind === "move") moveGesture(event);
    else if (g.kind === "resize") resizeGesture(event);
    else if (g.kind === "rotate") rotateGesture(event);
    else if (g.kind === "marquee") marqueeGesture(event);
    else if (g.kind === "create") createGesture(event);
  });
  const end = (event) => {
    const wasPinch = canvasGesture && canvasGesture.kind === "pinch";
    POINTERS.delete(event.pointerId);
    if (!canvasGesture) return;
    if (wasPinch) {
      if (POINTERS.size < 2) endCanvasGesture();
      return;
    }
    if (canvasGesture.pointerId !== event.pointerId) return;
    if (canvasGesture.kind === "marquee") finishMarquee();
    else if (canvasGesture.kind === "create") finishCreate();
    endCanvasGesture();
  };
  viewport.addEventListener("pointerup", end);
  viewport.addEventListener("pointercancel", end);
  const forget = (event) => { POINTERS.delete(event.pointerId); };
  window.addEventListener("pointerup", forget);
  window.addEventListener("pointercancel", forget);
  viewport.addEventListener("pointerleave", () => { if (!canvasGesture) $("pointer-readout").textContent = ""; });
  viewport.addEventListener("dblclick", (event) => {
    if (event.target.closest("#inline-editor") || app.picking || app.tool !== "select") return;
    const point = canvasPoint(event);
    const hit = pointInCanvas(point) ? hitLayer(point) : null;
    if (hit && (hit.kind === "text" || hit.kind === "badge")) openInlineEditor(hit.id);
    else if (!pointInCanvas(point) || !layersUnder(point)) setZoom("fit");
  });
  viewport.addEventListener("contextmenu", (event) => {
    if (app.picking || event.target.closest("#inline-editor")) return;
    const gizmo = $("gizmo");
    const inGizmo = !gizmo.hidden && event.target.closest("#gizmo");
    const hit = inGizmo ? null : hitLayer(canvasPoint(event));
    if (inGizmo) showLayerMenu(event, gizmo.dataset.layerId);
    else if (hit) showLayerMenu(event, hit.id);
    else if (!event.target.closest("#error")) event.preventDefault();
  });
  viewport.addEventListener("wheel", (event) => {
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) {
      canvasZoomPending = { factor: (canvasZoomPending ? canvasZoomPending.factor : 1) * Math.exp(-event.deltaY * 0.002), point: viewportPoint(event) };
      if (!canvasZoomFrame) {
        canvasZoomFrame = requestAnimationFrame(() => {
          canvasZoomFrame = 0;
          const pending = canvasZoomPending;
          canvasZoomPending = null;
          zoomCanvasBy(pending.factor, pending.point);
        });
      }
      return;
    }
    if (event.shiftKey) app.pan.x -= event.deltaY + event.deltaX;
    else {
      app.pan.x -= event.deltaX;
      app.pan.y -= event.deltaY;
    }
    layoutCanvas();
  }, { passive: false });
  if (window.ResizeObserver) {
    const observer = new ResizeObserver(() => {
      layoutCanvas();
      relayoutTimeline();
    });
    observer.observe(viewport);
  }
}
