const sel = { ids: [], primary: null };
let canvasGesture = null;

function layerById(id) { return studio.doc.layers.find((layer) => layer.id === id) || null; }
function selectedLayers() { return sel.ids.map(layerById).filter(Boolean); }
function primaryLayer() { return sel.primary ? layerById(sel.primary) : null; }
function hasStudioSelection() { return selectedLayers().length > 0; }

function layerActive(layer, frame) { return layer.visible !== false && frame >= layer.from && frame < layer.from + layer.duration; }

function easing(kind, p) {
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

function layerBox(layer, frame) {
  return {
    x: animatedValue(layer, "x", frame), y: animatedValue(layer, "y", frame),
    width: layer.width, height: layer.height,
    rotation: animatedValue(layer, "rotation", frame), scale: animatedValue(layer, "scale", frame),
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
  return Math.abs(lx) <= b.width / 2 && Math.abs(ly) <= b.height / 2;
}

function boxesIntersect(a, b) {
  return a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y;
}

function canvasPoint(event) {
  const rect = $("canvas").getBoundingClientRect();
  const f = displayFactor();
  return { x: (event.clientX - rect.left) / f, y: (event.clientY - rect.top) / f };
}

function pointInCanvas(point) {
  const c = current();
  return !!c && point.x >= 0 && point.y >= 0 && point.x <= c.width && point.y <= c.height;
}

function selectStudio(ids, primary) {
  sel.ids = ids.filter((id) => layerById(id));
  sel.primary = primary && sel.ids.includes(primary) ? primary : sel.ids[sel.ids.length - 1] || null;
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
  const row = $("tl").querySelector(".tl-row.studio.selected");
  if (row && row.scrollIntoView) row.scrollIntoView({ block: "nearest", inline: "nearest" });
}

function syncLayerRowSelection() {
  document.querySelectorAll(".studio-layer-row").forEach((row) => {
    row.setAttribute("aria-selected", String(sel.ids.includes(row.dataset.layerId)));
  });
}

function toggleStudioInSelection(id) {
  if (sel.ids.includes(id)) selectStudio(sel.ids.filter((other) => other !== id), sel.primary === id ? null : sel.primary);
  else selectStudio(sel.ids.concat([id]), sel.primary || id);
}

function setTool(name) {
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

function snapTargets(excludeIds) {
  const c = current();
  const inset = (96 * Math.min(c.width, c.height)) / 1080;
  const xs = [0, c.width / 2, c.width, inset, c.width - inset];
  const ys = [0, c.height / 2, c.height, inset, c.height - inset];
  if (c.width > c.height) {
    const reels = (c.width * 9) / 16;
    ys.push((c.height - reels) / 2, (c.height + reels) / 2);
  }
  if (app.snap && displayFactor() >= 1) {
    for (let x = 24; x < c.width; x += 24) xs.push(x);
    for (let y = 24; y < c.height; y += 24) ys.push(y);
  }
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
  let box, rotation = 0, multi = layers.length > 1;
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
  gizmo.style.left = box.x * f + "px";
  gizmo.style.top = box.y * f + "px";
  gizmo.style.width = box.width * f + "px";
  gizmo.style.height = box.height * f + "px";
  gizmo.style.transform = "rotate(" + rotation + "deg)";
  gizmo.style.setProperty("--r", rotation + "deg");
  if (!$("gizmo-badge").hidden) showGizmoBadge();
}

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
      kfs.push({ frame: rel, value, easing: "easeOut" });
      kfs.sort((a, b) => a.frame - b.frame);
    }
  } else {
    layer[prop] = value;
  }
}

function beginCanvasGesture(kind, extra) {
  const key = studio.beginGesture(kind);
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
  if (gesture.key) studio.endGesture(gesture.key, gesture.label);
  $("gizmo-badge").hidden = true;
  layoutGizmo();
}

function startPan(event) {
  beginCanvasGesture("pan", { pointerId: event.pointerId, x: event.clientX, y: event.clientY, key: null });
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
  beginCanvasGesture("marquee", { pointerId: event.pointerId, start: point, key: null, additive: event.shiftKey });
}

function startCreate(event, kind) {
  beginCanvasGesture("create", { pointerId: event.pointerId, start: canvasPoint(event), layerKind: kind, key: null });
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
  studio.mutate(g.label, (doc) => {
    g.origins.forEach((origin) => {
      setLayerProperty(doc, origin.id, "x", roundPoints(origin.x + next.dx, next.guideX !== null), app.frame);
      setLayerProperty(doc, origin.id, "y", roundPoints(origin.y + next.dy, next.guideY !== null), app.frame);
    });
  }, g.key);
  const layers = selectedLayers();
  const box = layers.length === 1 ? layerBox(layers[0], app.frame) : unionBox(layers, app.frame);
  showGizmoBadge(badgeTextFor(layers.length === 1 ? { x: box.x, y: box.y, width: box.width, height: box.height } : box, layers.length === 1 ? box.rotation : 0));
}

function roundPoints(value, snapped) { const scale = snapped ? 1000 : 10; return Math.round(value * scale) / scale; }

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
  const next = { x: roundPoints(x, guideX !== null), y: roundPoints(y, guideY !== null), width: Math.round(width * 10) / 10, height: Math.round(height * 10) / 10 };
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
  const box = { x: (band.left - rect.left) / f, y: (band.top - rect.top) / f, width: band.width / f, height: band.height / f };
  const hits = studio.doc.layers.filter((layer) => layer.visible !== false && boxesIntersect(box, layerAxisBox(layer))).map((layer) => layer.id);
  if (g.additive) selectStudio(Array.from(new Set(sel.ids.concat(hits))), sel.primary);
  else selectStudio(hits, hits[hits.length - 1] || null);
}

function layerAxisBox(layer) {
  const b = layerBox(layer, app.frame);
  const w = b.width * b.scale;
  const h = b.height * b.scale;
  return { x: b.x + (b.width - w) / 2, y: b.y + (b.height - h) / 2, width: w, height: h };
}

function createGesture(event) {
  const g = canvasGesture;
  const point = canvasPoint(event);
  const f = displayFactor();
  if (!g.moved && Math.hypot((point.x - g.start.x) * f, (point.y - g.start.y) * f) < DRAG_SLOP) return;
  g.moved = true;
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
  box = { x: Math.round(box.x * 10) / 10, y: Math.round(box.y * 10) / 10, width: Math.round(box.width * 10) / 10, height: Math.round(box.height * 10) / 10 };
  const layer = addLayer(g.layerKind, box);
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

function nudgeSelection(dx, dy) {
  const layers = selectedLayers().filter((layer) => !layer.locked);
  if (!layers.length) return;
  const key = studio.gestureKey("nudge");
  studio.mutate("Move", (doc) => {
    layers.forEach((layer) => {
      setLayerProperty(doc, layer.id, "x", Math.round((animatedValue(layer, "x", app.frame) + dx) * 10) / 10, app.frame);
      setLayerProperty(doc, layer.id, "y", Math.round((animatedValue(layer, "y", app.frame) + dy) * 10) / 10, app.frame);
    });
  }, key);
}

function duplicateSelection() {
  const layers = selectedLayers();
  if (!layers.length) return;
  const ids = studio.duplicate(layers.map((layer) => layer.id));
  if (ids.length) {
    selectStudio(ids, ids[ids.length - 1]);
    setTab("edit");
  }
}

function deleteSelection() {
  if (!hasStudioSelection()) return;
  studio.remove(sel.ids);
  selectStudio([], null);
}

function splitSelected() {
  const layers = primaryLayer() ? [primaryLayer()] : [];
  if (!layers.length) return;
  splitLayer(layers[0].id, app.frame);
}

function splitLayer(id, frame) {
  const layer = layerById(id);
  if (!layer) return;
  if (frame <= layer.from || frame >= layer.from + layer.duration) {
    setStatus("The playhead is outside " + layer.name, "bad");
    return;
  }
  const created = studio.split(id, frame);
  if (created) setStatus("Split " + layer.name + " at frame " + frame, "ok");
}

function inlineEditing() { return !$("inline-editor").hidden; }

function openInlineEditor(id) {
  const layer = id ? layerById(id) : primaryLayer();
  if (!layer || (layer.kind !== "text" && layer.kind !== "badge")) return;
  if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id);
  if (app.playing) pause();
  const area = $("inline-editor");
  area.dataset.layerId = layer.id;
  area.value = layer.text;
  area.hidden = false;
  area.dataset.key = studio.beginGesture("edit-text");
  layoutInlineEditor();
  area.focus();
  area.select();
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
  area.style.left = b.x * f + "px";
  area.style.top = b.y * f + "px";
  area.style.width = b.width * f + "px";
  area.style.height = b.height * f + "px";
  area.style.transform = "rotate(" + b.rotation + "deg) scale(" + b.scale + ")";
  area.style.fontFamily = JSON.stringify(layer.fontFamily) + ", system-ui, sans-serif";
  area.style.fontSize = layer.fontSize * f + "px";
  area.style.lineHeight = String(layer.lineHeight);
  area.style.letterSpacing = layer.letterSpacing * f + "px";
  area.style.textAlign = layer.align;
  area.style.color = layer.color ? layer.color.slice(0, 7) : "#ffffff";
  area.style.background = layer.kind === "badge" && layer.fill ? layer.fill : "transparent";
  area.style.borderRadius = (layer.radius || 0) * f + "px";
  area.style.textAlignLast = layer.align === "center" ? "center" : "auto";
  const lines = Math.max(1, layer.text.split("\n").length);
  const textHeight = lines * layer.fontSize * layer.lineHeight * f;
  area.style.paddingTop = Math.max(0, (b.height * f - textHeight) / 2) + "px";
}

function closeInlineEditor(commit) {
  const area = $("inline-editor");
  if (area.hidden) return;
  const id = area.dataset.layerId;
  const key = area.dataset.key;
  const original = area.dataset.original;
  const empty = area.value.length === 0;
  area.hidden = true;
  area.value = "";
  delete area.dataset.layerId;
  delete area.dataset.key;
  delete area.dataset.original;
  if ((!commit || empty) && id && original !== undefined) {
    studio.mutate("Edit Text", (doc) => {
      const layer = doc.layers.find((item) => item.id === id);
      if (layer) layer.text = original;
    }, key);
  }
  if (commit || original !== undefined) studio.endGesture(key, "Edit Text");
  layoutGizmo();
}

function setupInlineEditor() {
  const area = $("inline-editor");
  area.maxLength = 4000;
  area.addEventListener("input", () => {
    if (area.hidden) return;
    const id = area.dataset.layerId;
    if (area.dataset.original === undefined) area.dataset.original = layerById(id) ? layerById(id).text : "";
    const text = area.value;
    // why: an empty text is refused by the server; a space keeps the document valid until the edit is committed
    studio.mutate("Edit Text", (doc) => {
      const layer = doc.layers.find((item) => item.id === id);
      if (layer) layer.text = text.length ? text : " ";
    }, area.dataset.key);
  });
  area.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closeInlineEditor(false);
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      closeInlineEditor(true);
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
  if (!point && app.layersKey === key) return;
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
  const byText = nodes.find((node) => node.text === name);
  if (byText) return byText.id;
  const groups = nodes.filter((node) => node.kind === "group" && node.depth === 1);
  return groups.length ? groups[0].id : null;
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

function setupPreview() {
  const viewport = $("viewport");
  viewport.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 && event.button !== 1) return;
    if (event.target.closest("#inline-editor") || event.target.closest("#error")) return;
    if (app.picking) {
      pickAt(event);
      return;
    }
    const point = canvasPoint(event);
    if (event.button === 1 || app.tool === "hand") {
      startPan(event);
      return;
    }
    const handle = event.target.closest("[data-handle]");
    if (app.tool === "select" && handle && hasStudioSelection()) {
      const name = handle.dataset.handle;
      if (name === "rotate") startRotate(event);
      else if (name === "move") startMove(event, primaryLayer());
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
      if (event.shiftKey) toggleStudioInSelection(hit.id);
      else if (!sel.ids.includes(hit.id)) selectStudio([hit.id], hit.id);
      startMove(event, hit);
      return;
    }
    startMarquee(event);
  });
  viewport.addEventListener("pointermove", (event) => {
    const g = canvasGesture;
    if (!g) return;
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
    if (!canvasGesture) return;
    if (canvasGesture.kind === "marquee") finishMarquee();
    else if (canvasGesture.kind === "create") finishCreate();
    endCanvasGesture();
  };
  viewport.addEventListener("pointerup", end);
  viewport.addEventListener("pointercancel", end);
  viewport.addEventListener("dblclick", (event) => {
    if (event.target.closest("#inline-editor") || app.picking || app.tool !== "select") return;
    const point = canvasPoint(event);
    const hit = pointInCanvas(point) ? hitLayer(point) : null;
    if (hit && (hit.kind === "text" || hit.kind === "badge")) openInlineEditor(hit.id);
    else if (!hit) setZoom("fit");
  });
  viewport.addEventListener("wheel", (event) => {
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
    const observer = new ResizeObserver(() => {
      layoutCanvas();
      renderTimeline();
    });
    observer.observe(viewport);
  }
}
