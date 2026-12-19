let clipGesture = null;
let diamondGesture = null;
let markerGesture = null;
let tlMarquee = null;
let activeDiamond = null;
let zoomFrame = 0;
let zoomPending = null;
const kfPopover = { key: null };

function filmstripFrames(total) {
  const count = Math.min(FILMSTRIP_FRAMES, total);
  const frames = [];
  for (let i = 0; i < count; i++) frames.push(Math.floor((i * total) / count));
  return frames;
}

function filmstripRow(ppf, total) {
  const c = current();
  const key = app.version + "|" + c.id + "|e" + editsVersion();
  if (app.thumbsKey !== key) {
    Object.keys(app.thumbs).forEach((frame) => { URL.revokeObjectURL(app.thumbs[frame]); });
    app.thumbs = {};
    app.thumbQueue = [];
    app.thumbsKey = key;
  }
  const row = element("div", "tl-row film");
  const label = element("div", "tl-label");
  label.appendChild(element("span", "name", "Filmstrip"));
  row.appendChild(label);
  const lane = element("div", "tl-track");
  const frames = filmstripFrames(total);
  app.thumbNodes = {};
  frames.forEach((frame, index) => {
    const next = index + 1 < frames.length ? frames[index + 1] : total;
    const image = element("img", "tl-thumb");
    image.alt = "frame " + frame;
    image.draggable = false;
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
  const c = current();
  if (!c || app.version === null) return;
  const key = app.thumbsKey;
  const frame = app.thumbQueue[0];
  if (app.flights.length) {
    setTimeout(loadThumbs, FILMSTRIP_RETRY_MS);
    return;
  }
  app.thumbLoading = true;
  let settled = false;
  const finish = () => {
    if (settled) return;
    settled = true;
    app.thumbLoading = false;
    setTimeout(loadThumbs, FILMSTRIP_RETRY_MS);
  };
  const sink = (blob) => {
    app.thumbQueue.shift();
    if (app.thumbsKey !== key) return;
    app.thumbs[frame] = URL.createObjectURL(blob);
    if (app.thumbNodes[frame]) app.thumbNodes[frame].src = app.thumbs[frame];
  };
  sink.done = () => {
    finish();
    if (app.thumbQueue.length) setTimeout(loadThumbs, 0);
  };
  requestFrame(frame, FILMSTRIP_SCALE, "thumb|" + key + "|" + frame, false, sink);
}

function toggleFilmstrip() {
  app.filmstrip = !app.filmstrip;
  $("tl-film").setAttribute("aria-pressed", String(app.filmstrip));
  renderTimeline();
}

function tickStep(ppf) {
  for (let i = 0; i < TICK_STEPS.length; i++) {
    if (TICK_STEPS[i] * ppf >= MIN_TICK_PX) return TICK_STEPS[i];
  }
  return TICK_STEPS[TICK_STEPS.length - 1];
}

function fitPixels() {
  const scroll = $("tl-scroll");
  const width = scroll.clientWidth || 800;
  return Math.max(MIN_PX_PER_FRAME, (width - LABEL_WIDTH - TRACK_PADDING) / Math.max(1, duration()));
}

function pxPerFrame() {
  if (app.pxPerFrame === null) return fitPixels();
  return clamp(app.pxPerFrame, MIN_PX_PER_FRAME, MAX_PX_PER_FRAME);
}

function zoomSliderValue() {
  const ppf = pxPerFrame();
  return Math.log(ppf / MIN_PX_PER_FRAME) / Math.log(MAX_PX_PER_FRAME / MIN_PX_PER_FRAME);
}

function trackName(track, index) {
  if (track.name) return track.name;
  return (KIND_LABELS[track.kind] || track.kind) + " " + (index + 1);
}

function layoutTicks(ppf, total, frameRate) {
  const ticks = $("tl").querySelector(".tl-ticks");
  if (!ticks) return;
  ticks.textContent = "";
  ticks.style.width = Math.ceil(total * ppf) + TRACK_PADDING + "px";
  const step = tickStep(ppf);
  for (let frame = 0; frame <= total; frame += step) {
    const seconds = frame / frameRate;
    const label = element("div", "tl-tick", String(frame));
    label.style.left = frame * ppf + "px";
    if (Math.abs(seconds - Math.round(seconds)) < 1e-9) label.appendChild(element("small", "", Math.round(seconds) + " s"));
    ticks.appendChild(label);
  }
}

function renderTimeline() {
  const tl = $("tl");
  const c = current();
  const total = duration();
  tl.textContent = "";
  app.playhead = null;
  app.shade = null;
  app.waves = [];
  app.tlBuilt = false;
  if (!c || total < 1) {
    tl.style.width = "100%";
    tl.appendChild(element("div", "tl-empty", "The timeline appears once the composition is built."));
    updateZoomSlider();
    return;
  }
  const ppf = pxPerFrame();
  const frameRate = c.fps;
  tl.style.width = LABEL_WIDTH + Math.ceil(total * ppf) + TRACK_PADDING + "px";
  const ruler = element("div", "tl-ruler");
  ruler.appendChild(element("div", "tl-ruler-label", "Frames and seconds"));
  ruler.appendChild(element("div", "tl-ticks"));
  tl.appendChild(ruler);
  tl.appendChild(markersRow());
  if (app.filmstrip) tl.appendChild(filmstripRow(ppf, total));
  tl.appendChild(studioHeadRow());
  studio.doc.layers.slice().reverse().forEach((layer) => tl.appendChild(studioRow(layer)));
  const composition = app.tracks.filter((track) => track.sound !== true);
  const audio = app.tracks.filter((track) => track.sound === true);
  if (composition.length + audio.length) tl.appendChild(tsxHeadRow(composition.length + audio.length));
  composition.forEach((track, index) => tl.appendChild(trackRow(track, index, composition)));
  audio.forEach((track, index) => tl.appendChild(trackRow(track, index, audio)));
  tl.classList.toggle("tsx-collapsed", app.tsxCollapsed);
  const shade = element("div", "tl-shade");
  tl.appendChild(shade);
  app.shade = shade;
  const guide = element("div", "tl-snap-guide");
  guide.hidden = true;
  tl.appendChild(guide);
  const marquee = element("div", "tl-marquee");
  marquee.hidden = true;
  tl.appendChild(marquee);
  const playhead = element("div", "tl-playhead");
  tl.appendChild(playhead);
  app.playhead = playhead;
  app.tlBuilt = true;
  relayoutTimeline();
}

function relayoutTimeline() {
  const tl = $("tl");
  const c = current();
  const total = duration();
  if (!app.tlBuilt || !c || total < 1) return;
  const ppf = pxPerFrame();
  app.suppressPlayheadScroll = true;
  tl.style.width = LABEL_WIDTH + Math.ceil(total * ppf) + TRACK_PADDING + "px";
  layoutTicks(ppf, total, c.fps);
  const film = tl.querySelector(".tl-row.film");
  if (app.filmstrip) {
    const fresh = filmstripRow(ppf, total);
    if (film) film.replaceWith(fresh);
    else tl.querySelector(".tl-row.markers").after(fresh);
  } else if (film) film.remove();
  tl.querySelectorAll(".tl-row.studio").forEach((row) => {
    const layer = layerById(row.dataset.layerId);
    if (!layer) return;
    const clip = row.querySelector(".clip");
    clip.style.left = layer.from * ppf + "px";
    clip.style.width = Math.max(4, layer.duration * ppf) + "px";
    fitClipName(clip);
    row.querySelectorAll(".keyframe-diamond").forEach((node) => {
      node.style.left = diamondLeft(layer, Number(node.getAttribute("frame")), ppf);
    });
  });
  tl.querySelectorAll(".tl-bar.from-tsx, .tl-bar.snd").forEach((bar) => {
    const [start, end] = (bar.dataset.range || "0,0").split(",").map(Number);
    bar.style.left = start * ppf + "px";
    bar.style.width = Math.max(3, (end - start) * ppf) + "px";
  });
  updateMarks();
  syncMarkers(true);
  updatePlayhead();
  updateZoomSlider();
  drawWaves();
  app.suppressPlayheadScroll = false;
  applyDockHeight();
}

function updateZoomSlider() {
  $("tl-zoom").value = String(clamp(zoomSliderValue(), 0, 1));
}

function trackRow(track, index, siblings) {
  const row = element("div", "tl-row tsx");
  const label = element("div", "tl-label");
  label.appendChild(element("span", "tl-kind", KIND_LABELS[track.kind] || track.kind.toUpperCase()));
  label.lastChild.style.background = colorOf(track.kind);
  label.appendChild(element("span", "name", trackName(track, index)));
  const start = Math.max(0, track.from);
  const end = track.end === null ? duration() : Math.min(duration(), track.end);
  label.appendChild(element("span", "time", (start / fps()).toFixed(2) + "s to " + (end / fps()).toFixed(2) + "s"));
  const fromTsx = track.sound !== true;
  label.title = fromTsx ? "From the composition's TSX. Click to seek and select its layer." : "Seek to " + start;
  if (fromTsx) label.appendChild(svgIcon("lock", 12)).style.color = "var(--faint)";
  label.style.paddingLeft = 12 + (track.depth || 0) * 12 + "px";
  label.addEventListener("click", () => {
    pause();
    seek(start);
    if (fromTsx) selectTrackNode(trackName(track, siblings.indexOf(track)));
  });
  row.appendChild(label);
  const lane = element("div", "tl-track");
  const bar = element("div", track.kind === "sequence" || track.kind === "video" ? "tl-bar from-tsx" : "tl-bar snd");
  bar.dataset.range = start + "," + end;
  bar.style.background = colorOf(track.kind);
  bar.title = (fromTsx ? "From the composition's TSX: " : "") + trackName(track, index) + ": frames " + start + " to " + end;
  bar.dataset.trackName = trackName(track, siblings.indexOf(track));
  if (track.sound === true) {
    const wave = element("canvas", "tl-wave");
    bar.appendChild(wave);
    app.waves.push({ canvas: wave, start, end, fps: fps() });
  }
  lane.appendChild(bar);
  row.appendChild(lane);
  return row;
}

function tsxHeadRow(count) {
  const row = element("div", "tl-row group-head toggle tsx-head");
  const label = element("div", "tl-label");
  const chev = element("span", "chev");
  chev.style.color = "var(--muted)";
  label.appendChild(chev);
  label.appendChild(element("span", "name", "From TSX · " + count + (count === 1 ? " track" : " tracks")));
  label.title = "Read-only tracks from the composition's TSX. Click to fold or unfold.";
  label.addEventListener("click", () => {
    app.tsxCollapsed = !app.tsxCollapsed;
    storeFlag("studio.tsx-collapsed", app.tsxCollapsed);
    $("tl").classList.toggle("tsx-collapsed", app.tsxCollapsed);
    label.classList.toggle("collapsed", app.tsxCollapsed);
    applyDockHeight();
    drawWaves();
  });
  label.classList.toggle("collapsed", app.tsxCollapsed);
  row.appendChild(label);
  row.appendChild(element("div", "tl-track"));
  return row;
}

function studioHeadRow() {
  const row = element("div", "tl-row group-head studio-head");
  const label = element("div", "tl-label");
  label.appendChild(element("span", "name", "Studio layers"));
  label.title = "Editable layers, front first. Drag a clip to move it, drag it up or down to reorder, drag its edges to trim, drag a transition badge's edge to change its length.";
  row.appendChild(label);
  const lane = element("div", "tl-track");
  const legend = element("div", "keyframe-legend");
  ANIMATED_PROPS.forEach((prop) => {
    const item = element("span", "", prop);
    item.style.setProperty("--c", KEYFRAME_COLORS[prop]);
    item.prepend(element("i"));
    legend.appendChild(item);
  });
  lane.appendChild(legend);
  row.appendChild(lane);
  return row;
}

function kindLabel(layer) { return layer.kind === "badge" ? "Bdg" : layer.kind === "image" ? "Img" : layer.kind.slice(0, 3); }

function studioRow(layer) {
  const row = element("div", "tl-row studio");
  row.dataset.layerId = layer.id;
  const label = element("div", "tl-label");
  const kind = element("span", "tl-kind", kindLabel(layer));
  kind.style.background = kindColor(layer.kind);
  label.appendChild(kind);
  const name = element("span", "name", layer.name);
  name.title = layer.name + ": double-click to rename";
  label.appendChild(name);
  label.appendChild(element("span", "time", ""));
  const eye = iconButton("icon-btn", "eye", "");
  eye.addEventListener("click", (event) => {
    event.stopPropagation();
    const live = layerById(layer.id);
    if (live) toggleLayerField(live.id, "visible", live.visible === false);
  });
  const lock = iconButton("icon-btn", "unlock", "");
  lock.addEventListener("click", (event) => {
    event.stopPropagation();
    const live = layerById(layer.id);
    if (live) toggleLayerField(live.id, "locked", !live.locked);
  });
  label.append(eye, lock);
  label.addEventListener("click", (event) => {
    if (event.target.closest(".icon-btn")) return;
    pause();
    if (event.shiftKey) toggleStudioInSelection(layer.id);
    else selectStudio([layer.id], layer.id, { reveal: false });
  });
  label.addEventListener("dblclick", (event) => {
    if (event.target.closest(".icon-btn")) return;
    event.stopPropagation();
    const live = layerById(layer.id);
    if (live) renameInline(name, live.name, (value) => renameLayer(live.id, value));
  });
  label.addEventListener("contextmenu", (event) => showLayerMenu(event, layer.id));
  row.appendChild(label);
  const lane = element("div", "tl-track");
  const clip = element("div", "clip");
  clip.dataset.layerId = layer.id;
  clip.appendChild(svgIcon("lock", 10)).classList.add("clip-lock");
  clip.appendChild(element("span", "clip-name", layer.name));
  clip.appendChild(handle("in", layer));
  clip.appendChild(handle("out", layer));
  clip.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.target.closest(".clip-handle") || event.target.closest(".transition-badge")) return;
    event.stopPropagation();
    if (app.tool === "razor") {
      splitLayer(layer.id, frameAtPointer(event));
      return;
    }
    pause();
    if (event.shiftKey) {
      toggleStudioInSelection(layer.id);
      if (!sel.ids.includes(layer.id)) return;
    } else if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id, { reveal: false });
    const ids = movableClipIds(sel.ids.includes(layer.id) ? sel.ids.slice() : [layer.id]);
    if (!ids.length) return;
    clipGesture = { kind: "clip", mode: null, ids, origins: originsOf(ids), x: event.clientX, y: event.clientY, pointerId: event.pointerId, key: studio.beginGesture("clip-move") };
    $("tl").setPointerCapture(event.pointerId);
    markDragging(ids, true);
  });
  clip.addEventListener("contextmenu", (event) => showLayerMenu(event, layer.id));
  lane.appendChild(clip);
  lane.appendChild(element("div", "keyframes"));
  row.appendChild(lane);
  updateStudioRow(row, layer);
  return row;
}

function originsOf(ids) {
  return ids.map((id) => {
    const layer = layerById(id);
    return layer ? { id, from: layer.from, duration: layer.duration, layer: copyObject(layer) } : null;
  }).filter(Boolean);
}

function movableClipIds(ids) {
  const movable = ids.filter((id) => { const layer = layerById(id); return layer && !layer.locked; });
  const skipped = ids.length - movable.length;
  if (skipped) setStatus(skippedLocks(skipped), movable.length ? "" : "bad");
  return movable;
}

function markDragging(ids, on) {
  document.querySelectorAll(".tl-row.studio").forEach((row) => {
    row.classList.toggle("dragging", on && ids.includes(row.dataset.layerId));
    row.querySelector(".clip").classList.toggle("dragging", on && ids.includes(row.dataset.layerId));
  });
}

function updateStudioRow(row, layer) {
  const selected = sel.ids.includes(layer.id);
  const ppf = pxPerFrame();
  row.classList.toggle("selected", selected);
  row.classList.toggle("is-hidden", layer.visible === false);
  row.classList.toggle("is-locked", !!layer.locked);
  const kind = row.querySelector(".tl-kind");
  if (kind.textContent !== kindLabel(layer)) {
    kind.textContent = kindLabel(layer);
    kind.style.background = kindColor(layer.kind);
  }
  const nameNode = row.querySelector(".tl-label .name");
  if (nameNode && !nameNode.querySelector("input")) {
    const label = layer.name + (studio.copiedFromTsx && studio.copiedFromTsx.has(layer.id) ? "  (copy)" : "");
    if (nameNode.textContent !== label) nameNode.textContent = label;
    const title = layer.name + ": double-click to rename";
    if (nameNode.title !== title) nameNode.title = title;
  }
  const time = row.querySelector(".tl-label .time");
  if (time) time.textContent = (layer.from / fps()).toFixed(2) + "s · " + layer.duration + "f";
  const [eye, lock] = row.querySelectorAll(".icon-btn");
  const eyeName = layer.visible === false ? "eye-off" : "eye";
  if (eye.dataset.icon !== eyeName) {
    eye.dataset.icon = eyeName;
    eye.replaceChildren(svgIcon(eyeName));
  }
  eye.setAttribute("aria-pressed", String(layer.visible !== false));
  eye.title = layer.visible === false ? "Show the layer" : "Hide the layer";
  const lockName = layer.locked ? "lock" : "unlock";
  if (lock.dataset.icon !== lockName) {
    lock.dataset.icon = lockName;
    lock.replaceChildren(svgIcon(lockName));
  }
  lock.setAttribute("aria-pressed", String(!!layer.locked));
  lock.title = layer.locked ? "Unlock the layer" : "Lock the layer";
  const clip = row.querySelector(".clip");
  clip.classList.toggle("selected", selected);
  clip.classList.toggle("inactive", !layerActive(layer, app.frame));
  clip.style.setProperty("--kind", kindColor(layer.kind));
  clip.style.left = layer.from * ppf + "px";
  clip.style.width = Math.max(4, layer.duration * ppf) + "px";
  clip.title = layer.name + ": frames " + layer.from + " to " + (layer.from + layer.duration - 1) + (layer.locked ? " (locked)" : "");
  const clipName = clip.querySelector(".clip-name");
  if (clipName.textContent !== layer.name) clipName.textContent = layer.name;
  syncBadges(clip, layer);
  fitClipName(clip);
  syncKeyframeLanes(row, layer);
}

const BADGE_FALLBACK_WIDTH = 126;
const CLIP_PADDING = 10;
const BADGE_GAP = 20;
const MIN_NAME_ROOM = 48;

function fitClipName(clip) {
  const layer = layerById(clip.dataset.layerId);
  const badges = Array.from(clip.querySelectorAll(".transition-badge"));
  const laidOut = clip.clientWidth > 0;
  const width = (badge) => (laidOut ? badge.offsetWidth : BADGE_FALLBACK_WIDTH);
  const side = (name) => badges.find((badge) => badge.classList.contains(name));
  const inBadge = side("in");
  const outBadge = side("out");
  const left = inBadge ? width(inBadge) + BADGE_GAP : CLIP_PADDING;
  const right = outBadge ? width(outBadge) + BADGE_GAP : CLIP_PADDING;
  clip.style.paddingLeft = inBadge ? left + "px" : "";
  clip.style.paddingRight = outBadge ? right + "px" : "";
  const total = laidOut ? clip.clientWidth : layer ? Math.max(4, layer.duration * pxPerFrame()) : 0;
  clip.classList.toggle("compact", total - left - right < MIN_NAME_ROOM);
}

function handle(side, layer) {
  const node = element("div", "clip-handle " + side);
  node.title = side === "in" ? "Drag to trim the start (keyframes move with it)" : "Drag to trim the end";
  node.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    pause();
    if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id, { reveal: false });
    const ids = movableClipIds(sel.ids.includes(layer.id) ? sel.ids.slice() : [layer.id]);
    if (!ids.length) return;
    clipGesture = { kind: "trim", side, ids, origins: originsOf(ids), x: event.clientX, pointerId: event.pointerId, key: studio.beginGesture("trim-" + side) };
    $("tl").setPointerCapture(event.pointerId);
    node.classList.add("dragging");
    markDragging(ids, true);
  });
  return node;
}

function syncBadges(clip, layer) {
  ["in", "out"].forEach((side) => {
    const transition = side === "in" ? layer.transitionIn : layer.transitionOut;
    const existing = clip.querySelector(".transition-badge." + side);
    if (!transition) {
      if (existing) existing.remove();
      clip.classList.remove("has-" + side);
      return;
    }
    clip.classList.add("has-" + side);
    if (!existing) {
      clip.appendChild(makeBadge(layer.id, side));
    }
    const badge = clip.querySelector(".transition-badge." + side);
    const text = (TRANSITION_LABELS[transition.kind] || transition.kind) + " " + transition.duration + "f";
    const span = badge.querySelector(".badge-text");
    if (span.textContent !== text) span.textContent = text;
    badge.title = (side === "in" ? "In: " : "Out: ") + text + " " + (transition.easing || "easeOut") + ". Click to edit; drag the inner edge to change its length.";
  });
}

function makeBadge(layerId, side) {
  const badge = button("transition-badge " + side, "");
  badge.dataset.side = side;
  badge.appendChild(svgIcon("transition", 10));
  badge.appendChild(element("span", "badge-text", ""));
  badge.appendChild(element("span", "badge-handle"));
  badge.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    event.preventDefault();
    if (event.target.closest(".badge-handle")) startTransitionDrag(event, layerId, side);
  });
  badge.addEventListener("click", (event) => {
    event.stopPropagation();
    const rect = badge.getBoundingClientRect();
    if (!sel.ids.includes(layerId)) selectStudio([layerId], layerId, { reveal: false });
    openTransitionPopover(layerId, side, rect);
  });
  return badge;
}

function startTransitionDrag(event, layerId, side) {
  const layer = layerById(layerId);
  if (!layer) return;
  closeTransitionPopover();
  if (layer.locked) {
    setStatus(skippedLocks(1), "bad");
    return;
  }
  const transition = side === "in" ? layer.transitionIn : layer.transitionOut;
  clipGesture = { kind: "transition", id: layerId, side, x: event.clientX, base: transition.duration, pointerId: event.pointerId, key: studio.gestureKey("transition-" + side) };
  $("tl").setPointerCapture(event.pointerId);
}

function transitionMove(event) {
  const g = clipGesture;
  const layer = layerById(g.id);
  if (!layer) return;
  const ppf = pxPerFrame();
  const raw = ((event.clientX - g.x) / ppf) * (g.side === "in" ? 1 : -1);
  const limit = Math.min(240, layer.duration);
  let duration = clamp(g.base + raw, 1, limit);
  let guideFrame = null;
  if (app.snap && !event.altKey) {
    const edge = g.side === "in" ? layer.from + duration : layer.from + layer.duration - duration;
    const hit = nearestTarget(snapCandidates(layer.id), edge, SNAP_PX / ppf);
    if (hit) {
      const snapped = clamp(g.side === "in" ? hit.value - layer.from : layer.from + layer.duration - hit.value, 1, limit);
      if (snapped === hit.value - (g.side === "in" ? layer.from : layer.from + layer.duration)) guideFrame = hit.value;
      duration = snapped;
    }
  }
  duration = Math.round(duration);
  showTimelineGuide(guideFrame);
  studio.mutate("Transition", (doc) => {
    const target = doc.layers.find((item) => item.id === g.id);
    const key = g.side === "in" ? "transitionIn" : "transitionOut";
    if (target && target[key]) target[key].duration = duration;
  }, g.key);
}

function snapCandidates(excludeId) {
  const options = snapOptions();
  const candidates = [];
  if (options.playhead) candidates.push(app.frame);
  if (options.siblings) {
    studio.doc.layers.forEach((other) => {
      if (other.id !== excludeId) candidates.push(other.from, other.from + other.duration);
    });
  }
  markers().forEach((marker) => candidates.push(marker.frame));
  return candidates;
}

function diamondLeft(layer, frame, ppf) {
  return Math.max(5.5 * Math.SQRT2, (layer.from + frame) * ppf) + "px";
}

function syncKeyframeLanes(row, layer) {
  const container = row.querySelector(".keyframes");
  const selected = sel.ids.includes(layer.id);
  const animated = ANIMATED_PROPS.filter((prop) => layer.keyframes && layer.keyframes[prop] && layer.keyframes[prop].length);
  container.hidden = !selected || !animated.length;
  const lanes = new Map();
  Array.from(container.children).forEach((lane) => lanes.set(lane.dataset.prop, lane));
  ANIMATED_PROPS.forEach((prop) => {
    const kfs = selected && animated.includes(prop) ? layer.keyframes[prop] : null;
    let lane = lanes.get(prop);
    if (!kfs) {
      if (lane) lane.remove();
      return;
    }
    if (!lane) {
      lane = element("div", "kf-lane");
      lane.dataset.prop = prop;
      lane.appendChild(element("span", "kf-name", prop));
      container.appendChild(lane);
    } else if (container.lastChild !== lane) {
      container.appendChild(lane);
    }
    lane.style.setProperty("--kf", KEYFRAME_COLORS[prop]);
    lane.title = prop + " keyframes. Click a diamond to activate it; drag to move; Delete removes the active one.";
    const diamonds = Array.from(lane.querySelectorAll(".keyframe-diamond"));
    kfs.forEach((kf, index) => {
      let diamond = diamonds[index];
      if (!diamond) {
        diamond = button("keyframe-diamond", "");
        diamond.dataset.prop = prop;
        diamond.addEventListener("pointerdown", (event) => {
          if (event.button !== 0) return;
          event.stopPropagation();
          pause();
          const target = layerById(layer.id);
          if (!target) return;
          if (target.locked) {
            setStatus(skippedLocks(1), "bad");
            return;
          }
          const index = Number(diamond.dataset.index);
          closeKfPopover();
          setActiveDiamond({ id: layer.id, prop, frame: target.keyframes[prop][index].frame });
          diamondGesture = { id: layer.id, prop, index, key: studio.beginGesture("kf-" + prop), x: event.clientX, pointerId: event.pointerId, moved: false };
          $("tl").setPointerCapture(event.pointerId);
        });
        lane.appendChild(diamond);
      }
      diamond.dataset.index = String(index);
      diamond.setAttribute("frame", String(kf.frame));
      diamond.style.left = diamondLeft(layer, kf.frame, pxPerFrame());
      diamond.style.setProperty("--kf", KEYFRAME_COLORS[prop]);
      diamond.classList.toggle("on-playhead", kf.frame + layer.from === app.frame);
      diamond.classList.toggle("active", isActiveDiamond(layer.id, prop, index));
      diamond.setAttribute("aria-label", prop + " keyframe at frame " + (layer.from + kf.frame));
      diamond.title = prop + " = " + Math.round(kf.value * 100) / 100 + " at frame " + (layer.from + kf.frame) + " (" + (kf.easing || "linear") + ")";
    });
    for (let i = kfs.length; i < diamonds.length; i++) diamonds[i].remove();
  });
  row.style.height = selected && animated.length ? 30 + 14 * animated.length + "px" : "";
}

function isActiveDiamond(layerId, prop, index) {
  if (!activeDiamond || activeDiamond.id !== layerId || activeDiamond.prop !== prop) return false;
  const layer = layerById(layerId);
  const kf = layer && layer.keyframes[prop] ? layer.keyframes[prop][index] : null;
  return !!kf && kf.frame === activeDiamond.frame;
}

function setActiveDiamond(next) {
  activeDiamond = next;
  if (!next) closeKfPopover();
  syncClips();
  if (app.tab === "edit") renderEdit();
}

function frameAtPointer(event) {
  const tl = $("tl");
  const rect = tl.getBoundingClientRect();
  const x = event.clientX - rect.left - LABEL_WIDTH;
  return clampFrame(x / pxPerFrame(), duration());
}

function setupTimeline() {
  const tl = $("tl");
  tl.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.target.closest(".tl-label") || event.target.closest(".clip") || event.target.closest(".keyframe-diamond") || event.target.closest(".marker")) return;
    if (duration() < 1) return;
    if (event.shiftKey && event.target.closest(".tl-track") && !event.target.closest(".tl-ruler")) {
      const rect = tl.getBoundingClientRect();
      tlMarquee = { x: event.clientX - rect.left, y: event.clientY - rect.top, pointerId: event.pointerId };
      tl.setPointerCapture(event.pointerId);
      return;
    }
    const wasPlaying = app.playing;
    pause();
    app.scrubbing = { resume: wasPlaying, pointer: event.pointerId, x: event.clientX, bar: event.target.closest(".tl-bar.from-tsx") };
    tl.setPointerCapture(event.pointerId);
    seek(frameAtPointer(event));
  });
  tl.addEventListener("pointermove", (event) => {
    if (clipGesture) {
      clipMove(event);
      return;
    }
    if (diamondGesture) {
      diamondMove(event);
      return;
    }
    if (markerGesture) {
      markerMove(event);
      return;
    }
    if (tlMarquee) {
      const rect = tl.getBoundingClientRect();
      const x = event.clientX - rect.left;
      const y = event.clientY - rect.top;
      const box = tl.querySelector(".tl-marquee");
      box.hidden = false;
      box.style.left = Math.min(x, tlMarquee.x) + "px";
      box.style.top = Math.min(y, tlMarquee.y) + "px";
      box.style.width = Math.abs(x - tlMarquee.x) + "px";
      box.style.height = Math.abs(y - tlMarquee.y) + "px";
      return;
    }
    if (!app.scrubbing) return;
    if (Math.abs(event.clientX - app.scrubbing.x) >= DRAG_SLOP) app.scrubbing.bar = null;
    seek(frameAtPointer(event));
  });
  const release = (event) => {
    if (clipGesture) {
      clipEnd(event);
      return;
    }
    if (diamondGesture) {
      diamondEnd(event);
      return;
    }
    if (markerGesture) {
      markerEnd(event);
      return;
    }
    if (tlMarquee) {
      finishTimelineMarquee();
      return;
    }
    if (!app.scrubbing) return;
    const state = app.scrubbing;
    app.scrubbing = null;
    if (tl.hasPointerCapture && tl.hasPointerCapture(event.pointerId)) tl.releasePointerCapture(event.pointerId);
    if (state.bar) selectTrackNode(state.bar.dataset.trackName || "");
    if (state.resume && !atEnd()) play();
  };
  tl.addEventListener("pointerup", release);
  tl.addEventListener("pointercancel", release);
  $("tl-scroll").addEventListener("wheel", (event) => {
    if (event.altKey) {
      event.preventDefault();
      $("tl-scroll").scrollLeft += event.deltaY + event.deltaX;
      return;
    }
    if (!event.ctrlKey && !event.metaKey) return;
    event.preventDefault();
    const scroll = $("tl-scroll");
    const scrollRect = scroll.getBoundingClientRect();
    zoomPending = { factor: event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP, frame: (scroll.scrollLeft + event.clientX - scrollRect.left - LABEL_WIDTH) / pxPerFrame(), x: event.clientX - scrollRect.left };
    if (!zoomFrame) {
      zoomFrame = requestAnimationFrame(() => {
        zoomFrame = 0;
        const pending = zoomPending;
        zoomTimeline(pending.factor, pending);
      });
    }
  }, { passive: false });
  $("tl-zoom").addEventListener("input", (event) => {
    const t = Number(event.currentTarget.value);
    zoomTimelineTo(MIN_PX_PER_FRAME * Math.pow(MAX_PX_PER_FRAME / MIN_PX_PER_FRAME, t));
  });
}

function finishTimelineMarquee() {
  const box = $("tl").querySelector(".tl-marquee");
  const band = box.getBoundingClientRect();
  box.hidden = true;
  if (tl.hasPointerCapture && tl.hasPointerCapture(tlMarquee.pointerId)) tl.releasePointerCapture(tlMarquee.pointerId);
  tlMarquee = null;
  const hits = [];
  let locked = 0;
  document.querySelectorAll(".clip").forEach((clip) => {
    const rect = clip.getBoundingClientRect();
    if (!(rect.left < band.right && rect.right > band.left && rect.top < band.bottom && rect.bottom > band.top)) return;
    const layer = layerById(clip.dataset.layerId);
    if (!layer) return;
    if (layer.locked) locked++;
    else hits.push(layer.id);
  });
  if (locked) setStatus(skippedLocks(locked), hits.length ? "" : "bad");
  selectStudio(hits, hits[hits.length - 1] || null, { reveal: false });
}

function clipMove(event) {
  const g = clipGesture;
  const ppf = pxPerFrame();
  const dx = event.clientX - g.x;
  const dy = event.clientY - g.y;
  if (g.kind === "transition") {
    transitionMove(event);
    return;
  }
  if (g.kind === "trim") {
    trimMove(event);
    return;
  }
  if (!g.mode) {
    if (Math.abs(dy) > 8 && Math.abs(dy) > Math.abs(dx)) g.mode = g.ids.length === 1 ? "reorder" : "blocked";
    else if (Math.abs(dx) >= 3) g.mode = "move";
    else return;
  }
  if (g.mode === "blocked") return;
  if (g.mode === "reorder") {
    reorderFollow(event);
    return;
  }
  const total = duration();
  const low = Math.min(0, -Math.min.apply(null, g.origins.map((origin) => origin.from)));
  const high = Math.max(0, event.altKey ? Infinity : Math.min.apply(null, g.origins.map((origin) => total - (origin.from + origin.duration))));
  let delta = clamp(dx / ppf, low, high);
  let guideFrame = null;
  const primary = g.origins[g.origins.length - 1];
  if (app.snap && !event.altKey) {
    const candidates = snapCandidates(primary.id);
    let best = null;
    [primary.from + delta, primary.from + primary.duration + delta].forEach((edge) => {
      const hit = nearestTarget(candidates, edge, SNAP_PX / ppf);
      if (hit && (!best || hit.distance < best.distance)) best = { delta: hit.value - edge, distance: hit.distance, frame: hit.value };
    });
    if (best) {
      const snapped = clamp(delta + best.delta, low, high);
      if (snapped === delta + best.delta) guideFrame = best.frame;
      delta = snapped;
    }
  }
  delta = Math.round(delta);
  showTimelineGuide(guideFrame);
  const shift = delta;
  studio.mutate("Move", (doc) => {
    g.origins.forEach((origin) => {
      const target = doc.layers.find((item) => item.id === origin.id);
      if (target) target.from = origin.from + shift;
    });
  }, g.key);
}

function trimMove(event) {
  const g = clipGesture;
  const ppf = pxPerFrame();
  const total = duration();
  const alt = event.altKey;
  const shortest = Math.min.apply(null, g.origins.map((origin) => origin.duration - 1));
  const low = g.side === "in" ? Math.min(0, -Math.min.apply(null, g.origins.map((origin) => origin.from))) : -shortest;
  const high = g.side === "in" ? shortest : Math.max(0, alt ? Infinity : Math.min.apply(null, g.origins.map((origin) => total - (origin.from + origin.duration))));
  let d = clamp((event.clientX - g.x) / ppf, low, high);
  let guideFrame = null;
  const primary = g.origins[g.origins.length - 1];
  const base = g.side === "in" ? primary.from : primary.from + primary.duration;
  if (app.snap && !alt) {
    const hit = nearestTarget(snapCandidates(primary.id), base + d, SNAP_PX / ppf);
    if (hit) {
      const snapped = clamp(hit.value - base, low, high);
      if (snapped === hit.value - base) guideFrame = hit.value;
      d = snapped;
    }
  }
  d = Math.round(d);
  showTimelineGuide(guideFrame);
  const shift = d;
  studio.mutate(g.side === "in" ? "Trim start" : "Trim end", (doc) => {
    g.origins.forEach((origin) => {
      const target = doc.layers.find((item) => item.id === origin.id);
      if (!target) return;
      if (g.side === "in") {
        trimInFrom(target, origin.layer, shift);
      } else {
        target.duration = origin.duration + shift;
        target.keyframes = origin.layer.keyframes ? dropKeyframesFrom(origin.layer.keyframes, target.duration) : origin.layer.keyframes;
      }
    });
  }, g.key);
}

function trimInFrom(target, origin, shift) {
  target.from = origin.from + shift;
  target.duration = origin.duration - shift;
  if (!origin.keyframes) return;
  target.keyframes = {};
  Object.keys(origin.keyframes).forEach((prop) => {
    target[prop] = animatedValue(origin, prop, origin.from + shift);
    const moved = origin.keyframes[prop].map((kf) => Object.assign({}, kf, { frame: kf.frame - shift })).filter((kf) => kf.frame >= 0).sort((a, b) => a.frame - b.frame);
    if (moved.length) target.keyframes[prop] = moved;
  });
}

function dropKeyframesFrom(keyframes, duration) {
  const out = {};
  Object.keys(keyframes).forEach((prop) => {
    const kept = keyframes[prop].filter((kf) => kf.frame < duration);
    if (kept.length) out[prop] = kept;
  });
  return out;
}

function reorderFollow(event) {
  const g = clipGesture;
  const n = studio.doc.layers.length;
  const displayIndex = n - 1 - studio.doc.layers.findIndex((layer) => layer.id === g.ids[0]);
  const rows = Array.from($("tl").querySelectorAll(".tl-row.studio"));
  const target = rows.findIndex((row) => event.clientY < row.getBoundingClientRect().top + row.getBoundingClientRect().height / 2);
  const at = target < 0 ? rows.length : target;
  const insertDisplay = at > displayIndex ? at - 1 : at;
  rows.forEach((row, index) => {
    row.classList.toggle("drop-before", insertDisplay !== displayIndex && index === at && at < rows.length);
    row.classList.toggle("drop-after", insertDisplay !== displayIndex && at === rows.length && index === rows.length - 1);
  });
  g.insertDisplay = insertDisplay;
  g.reordered = insertDisplay !== displayIndex;
}

function showTimelineGuide(frame) {
  const guide = $("tl").querySelector(".tl-snap-guide");
  if (!guide) return;
  if (frame === null) {
    guide.hidden = true;
    return;
  }
  guide.hidden = false;
  guide.style.left = LABEL_WIDTH + frame * pxPerFrame() + "px";
}

function clipEnd(event) {
  const g = clipGesture;
  clipGesture = null;
  const tl = $("tl");
  if (tl.hasPointerCapture && tl.hasPointerCapture(event.pointerId)) tl.releasePointerCapture(event.pointerId);
  tl.querySelectorAll(".clip-handle.dragging").forEach((node) => node.classList.remove("dragging"));
  markDragging(g.ids || [g.id], false);
  tl.querySelectorAll(".drop-before, .drop-after").forEach((node) => node.classList.remove("drop-before", "drop-after"));
  showTimelineGuide(null);
  if (g.kind === "transition") {
    studio.endGesture(g.key);
  } else if (g.kind === "trim") {
    studio.endGesture(g.key);
  } else if (g.kind === "clip") {
    if (g.mode === "reorder") {
      if (g.reordered) studio.reorder(g.ids[0], studio.doc.layers.length - 1 - g.insertDisplay);
    } else {
      studio.endGesture(g.key);
    }
  }
  syncClips();
}

function diamondMove(event) {
  const g = diamondGesture;
  const layer = layerById(g.id);
  if (!layer) return;
  if (!g.moved && Math.abs(event.clientX - g.x) < 2) return;
  g.moved = true;
  const tl = $("tl");
  const rect = tl.getBoundingClientRect();
  const ppf = pxPerFrame();
  const kfs = layer.keyframes[g.prop];
  const previous = kfs[g.index - 1];
  const next = kfs[g.index + 1];
  const absolute = Math.round((event.clientX - rect.left - LABEL_WIDTH) / ppf);
  const frame = clamp(absolute - layer.from, previous ? previous.frame + 1 : 0, next ? next.frame - 1 : layer.duration - 1);
  if (kfs[g.index].frame === frame) return;
  const value = kfs[g.index].value;
  const active = isActiveDiamond(g.id, g.prop, g.index);
  studio.mutate("Keyframe", (doc) => {
    const target = doc.layers.find((item) => item.id === g.id);
    if (target) target.keyframes[g.prop][g.index].frame = frame;
  }, g.key);
  if (active) activeDiamond = { id: g.id, prop: g.prop, frame };
  const lane = tl.querySelector('.kf-lane[data-prop="' + g.prop + '"]');
  const nodes = lane ? Array.from(lane.querySelectorAll(".keyframe-diamond")) : [];
  const sorted = kfs.slice().sort((a, b) => a.frame - b.frame);
  nodes.forEach((node, index) => {
    const kf = sorted[index];
    if (!kf) return;
    node.setAttribute("frame", String(kf.frame));
    node.style.left = diamondLeft(layer, kf.frame, ppf);
    node.classList.toggle("on-playhead", kf.frame + layer.from === app.frame);
  });
  showKfTooltip(event, g.prop, value, layer.from + frame);
}

let kfTooltip = null;

function showKfTooltip(event, prop, value, frame) {
  if (!kfTooltip) {
    kfTooltip = element("div", "kf-tooltip");
    document.body.appendChild(kfTooltip);
  }
  kfTooltip.hidden = false;
  kfTooltip.textContent = prop + " " + Math.round(value * 100) / 100 + " · frame " + frame;
  kfTooltip.style.left = event.clientX + 12 + "px";
  kfTooltip.style.top = event.clientY - 28 + "px";
}

function hideKfTooltip() {
  if (kfTooltip) kfTooltip.hidden = true;
}

function diamondEnd(event) {
  const g = diamondGesture;
  diamondGesture = null;
  const tl = $("tl");
  if (tl.hasPointerCapture && tl.hasPointerCapture(event.pointerId)) tl.releasePointerCapture(event.pointerId);
  hideKfTooltip();
  const layer = layerById(g.id);
  if (!layer) return;
  if (!g.moved) {
    const kf = layer.keyframes[g.prop][g.index];
    setActiveDiamond({ id: g.id, prop: g.prop, frame: kf.frame });
    selectStudio([g.id], g.id, { reveal: false });
    pause();
    seek(layer.from + kf.frame);
    setTab("edit");
    const lane = tl.querySelector('.kf-lane[data-prop="' + g.prop + '"]');
    const node = lane && Array.from(lane.querySelectorAll(".keyframe-diamond")).find((diamond) => diamond.classList.contains("active"));
    if (node) openKfPopover(node);
  } else {
    studio.endGesture(g.key);
    syncClips();
  }
}

function fillKfPopover() {
  const layer = activeDiamond ? layerById(activeDiamond.id) : null;
  const kf = layer && activeDiamond ? findKeyframe(layer, activeDiamond) : null;
  if (!kf) return false;
  $("kp-title").textContent = activeDiamond.prop + " keyframe";
  $("kp-frame").value = String(layer.from + kf.frame);
  $("kp-frame").min = "0";
  $("kp-frame").max = String(duration() - 1);
  $("kp-value").value = String(Math.round(kf.value * 100) / 100);
  $("kp-easing").value = kf.easing || "linear";
  return true;
}

function openKfPopover(anchorNode) {
  const node = $("kp-popover");
  if (!fillKfPopover()) return;
  kfPopover.key = studio.beginGesture("kf-edit");
  node.hidden = false;
  const rect = anchorNode.getBoundingClientRect();
  const above = rect.top - node.offsetHeight - 10;
  const top = above >= 8 ? above : rect.bottom + 8;
  node.style.top = top + "px";
  node.style.left = clamp(rect.left + rect.width / 2 - node.offsetWidth / 2, 8, window.innerWidth - node.offsetWidth - 8) + "px";
}

function findKeyframe(layer, diamond) {
  const kfs = layer.keyframes ? layer.keyframes[diamond.prop] : null;
  return kfs ? kfs.find((kf) => kf.frame === diamond.frame) || null : null;
}

function closeKfPopover() {
  const node = $("kp-popover");
  if (node.hidden) return;
  node.hidden = true;
  studio.endGesture(kfPopover.key);
  kfPopover.key = null;
}

function updateActiveKeyframe(patch) {
  const layer = activeDiamond ? layerById(activeDiamond.id) : null;
  if (!layer) return;
  studio.mutate("Keyframe", (doc) => {
    const target = doc.layers.find((item) => item.id === activeDiamond.id);
    const kf = target && findKeyframe(target, activeDiamond);
    if (kf) Object.assign(kf, patch);
  }, kfPopover.key || studio.beginGesture("kf-edit"));
  if (patch.frame !== undefined) {
    activeDiamond = { id: activeDiamond.id, prop: activeDiamond.prop, frame: patch.frame };
    seek(layer.from + patch.frame);
  }
  syncClips();
}

function deleteKeyframe(diamond) {
  const layer = layerById(diamond.id);
  if (!layer) return;
  const value = animatedValue(layer, diamond.prop, layer.from + diamond.frame);
  studio.mutate("Keyframe", (doc) => {
    const target = doc.layers.find((item) => item.id === diamond.id);
    if (!target || !target.keyframes) return;
    const list = target.keyframes[diamond.prop] || [];
    const kept = list.filter((kf) => kf.frame !== diamond.frame);
    if (kept.length) target.keyframes[diamond.prop] = kept;
    else {
      delete target.keyframes[diamond.prop];
      target[diamond.prop] = value;
    }
  }, studio.beginGesture("kf-delete"));
  setActiveDiamond(null);
  setStatus("Keyframe removed", "ok");
}

function keyframeFrames(layer) {
  const frames = new Set();
  if (!layer.keyframes) return [];
  Object.keys(layer.keyframes).forEach((prop) => layer.keyframes[prop].forEach((kf) => frames.add(layer.from + kf.frame)));
  return Array.from(frames).sort((a, b) => a - b);
}

function stepKeyframe(direction) {
  const layer = primaryLayer();
  if (!layer) {
    setStatus("Select a layer to step its keyframes", "");
    return;
  }
  const frames = keyframeFrames(layer);
  const next = direction > 0 ? frames.find((frame) => frame > app.frame) : frames.slice().reverse().find((frame) => frame < app.frame);
  if (next === undefined) {
    setStatus(direction > 0 ? "No later keyframe" : "No earlier keyframe", "");
    return;
  }
  const rel = next - layer.from;
  const prop = Object.keys(layer.keyframes).find((name) => layer.keyframes[name].some((kf) => kf.frame === rel));
  setActiveDiamond({ id: layer.id, prop, frame: rel });
  pause();
  seek(next);
  if (!$("kp-popover").hidden) {
    if (fillKfPopover()) kfPopover.key = studio.beginGesture("kf-edit");
    else closeKfPopover();
  }
}

function setupKfPopover() {
  $("kp-frame").addEventListener("change", (event) => {
    const layer = layerById(activeDiamond.id);
    const kfs = layer.keyframes[activeDiamond.prop];
    const index = kfs.findIndex((kf) => kf.frame === activeDiamond.frame);
    const typed = Math.round(Number(event.currentTarget.value) || 0);
    const frame = clamp(typed - layer.from, index > 0 ? kfs[index - 1].frame + 1 : 0, index < kfs.length - 1 ? kfs[index + 1].frame - 1 : layer.duration - 1);
    event.currentTarget.value = String(layer.from + frame);
    const note = keyframeFrameNote(layer, typed, layer.from + frame, kfs[index - 1], kfs[index + 1]);
    if (note) setStatus(note, "");
    if (frame !== activeDiamond.frame) updateActiveKeyframe({ frame });
  });
  $("kp-value").addEventListener("change", (event) => {
    const value = Number(event.currentTarget.value);
    if (!Number.isFinite(value)) return;
    event.currentTarget.value = String(Math.round(value * 100) / 100);
    updateActiveKeyframe({ value });
  });
  $("kp-easing").addEventListener("change", (event) => updateActiveKeyframe({ easing: event.currentTarget.value }));
  $("kp-prev").addEventListener("click", () => stepKeyframe(-1));
  $("kp-next").addEventListener("click", () => stepKeyframe(1));
  $("kp-delete").addEventListener("click", () => { if (activeDiamond) deleteKeyframe(activeDiamond); });
  $("kp-close").addEventListener("click", () => setActiveDiamond(null));
  closeOnOutsidePointerdown(() => $("kp-popover"), (target) => target.closest("#kp-popover") || target.closest(".keyframe-diamond"), () => setActiveDiamond(null));
}

function markers() { return Array.isArray(studio.doc.markers) ? studio.doc.markers : []; }

function markerAt(frame, tolerancePx) {
  const ppf = pxPerFrame();
  return markers().find((marker) => Math.abs(marker.frame - frame) * ppf <= (tolerancePx === undefined ? 4 : tolerancePx)) || null;
}

function markersRow() {
  const row = element("div", "tl-row markers");
  const label = element("div", "tl-label");
  label.appendChild(element("span", "name", "Markers"));
  label.title = "M adds a marker at the playhead; click the lane to add one at that frame. Drag a marker to move it, double-click to label it, right-click or Alt+click to delete it.";
  row.appendChild(label);
  const lane = element("div", "tl-track");
  lane.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.target.closest(".marker")) return;
    event.stopPropagation();
    pause();
    addMarker(frameAtPointer(event));
  });
  row.appendChild(lane);
  return row;
}

function syncMarkers(force) {
  const lane = $("tl").querySelector(".tl-row.markers .tl-track");
  if (!lane) return;
  const ppf = pxPerFrame();
  const key = JSON.stringify(markers()) + "|" + ppf.toFixed(4);
  if (!force && lane.dataset.key === key) return;
  lane.dataset.key = key;
  lane.textContent = "";
  markers().forEach((marker) => {
    const node = element("div", "marker" + (marker.frame === app.frame ? " active" : ""));
    node.dataset.frame = String(marker.frame);
    node.style.left = Math.max(6, marker.frame * ppf) + "px";
    node.title = (marker.label ? marker.label + " · " : "") + "frame " + marker.frame;
    const label = element("span", "marker-label", marker.label || "");
    node.appendChild(label);
    node.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.stopPropagation();
      pause();
      if (event.altKey) {
        removeMarker(marker.frame);
        return;
      }
      markerGesture = { frame: marker.frame, pointerId: event.pointerId, key: studio.gestureKey("marker-move"), moved: false, startX: event.clientX };
      $("tl").setPointerCapture(event.pointerId);
    });
    node.addEventListener("mousedown", (event) => {
      event.preventDefault();
      if (event.detail < 2) return;
      const g = markerGesture;
      markerGesture = null;
      if (g && $("tl").hasPointerCapture(g.pointerId)) $("tl").releasePointerCapture(g.pointerId);
      renameInline(label, marker.label || "", (value) => labelMarker(marker.frame, value), { allowEmpty: true });
    });
    node.addEventListener("contextmenu", (event) => {
      event.preventDefault();
      removeMarker(marker.frame);
    });
    lane.appendChild(node);
  });
}

function markerMove(event) {
  const g = markerGesture;
  if (!g.moved && Math.abs(event.clientX - g.startX) < 2) return;
  g.moved = true;
  const frame = frameAtPointer(event);
  if (frame === g.frame) return;
  if (markers().some((marker) => marker.frame === frame)) return;
  moveMarker(g.frame, frame, g.key);
  g.frame = frame;
}

function markerEnd(event) {
  const g = markerGesture;
  markerGesture = null;
  const tl = $("tl");
  if (tl.hasPointerCapture && tl.hasPointerCapture(event.pointerId)) tl.releasePointerCapture(event.pointerId);
  if (g.moved) studio.endGesture(g.key);
}

function toggleMarkerAtPlayhead() {
  if (!contractReady()) {
    setStatus("Markers need a newer server", "bad", true);
    return;
  }
  const existing = markerAt(app.frame);
  if (existing) {
    removeMarker(existing.frame);
    setStatus("Marker at frame " + existing.frame + " removed", "ok");
  } else addMarker(app.frame);
}

function addMarker(frame) {
  if (markerAt(frame, 0.5)) {
    setStatus("There is already a marker at frame " + frame, "");
    return;
  }
  studio.mutate("Add marker", (doc) => {
    doc.markers = markersOf(doc).concat([{ frame, label: "" }]).sort((a, b) => a.frame - b.frame);
  }, studio.beginGesture("marker-add"));
  setStatus("Marker at frame " + frame + (frame === app.frame ? " (M again removes it)" : ". Right-click or Alt+click it to remove it"), "ok");
}

function removeMarker(frame) {
  studio.mutate("Delete marker", (doc) => {
    doc.markers = markersOf(doc).filter((marker) => marker.frame !== frame);
  }, studio.beginGesture("marker-delete"));
}

function moveMarker(from, to, key) {
  studio.mutate("Move marker", (doc) => {
    const marker = markersOf(doc).find((item) => item.frame === from);
    if (!marker) return;
    marker.frame = to;
    doc.markers = markersOf(doc).sort((a, b) => a.frame - b.frame);
  }, key);
}

function labelMarker(frame, label) {
  studio.mutate("Label marker", (doc) => {
    const marker = markersOf(doc).find((item) => item.frame === frame);
    if (marker) marker.label = label.slice(0, 120);
  }, studio.beginGesture("marker-label"));
}

function markersOf(doc) { return Array.isArray(doc.markers) ? doc.markers : []; }

function stepMarker(direction) {
  const frames = markers().map((marker) => marker.frame);
  if (!frames.length) {
    setStatus("No markers. Press M to add one.", "");
    return;
  }
  const next = direction > 0 ? frames.find((frame) => frame > app.frame) : frames.slice().reverse().find((frame) => frame < app.frame);
  if (next === undefined) {
    setStatus(direction > 0 ? "No later marker" : "No earlier marker", "");
    return;
  }
  pause();
  seek(next);
}

function colorOf(kind) {
  if (kind === "audio") return "#4fcfb0";
  if (kind === "video") return "#b393ff";
  return "#7b9fff";
}

function kindColor(kind) {
  if (kind === "text") return "#7b9fff";
  if (kind === "badge") return "#f0b86a";
  if (kind === "image") return "#4fcfb0";
  return "#b393ff";
}

function syncClips() {
  const tl = $("tl");
  if (!app.tlBuilt) return;
  const layers = studio.doc.layers.slice().reverse();
  const rows = new Map();
  tl.querySelectorAll(".tl-row.studio").forEach((row) => rows.set(row.dataset.layerId, row));
  if (layers.length !== rows.size) {
    renderTimeline();
    return;
  }
  const head = tl.querySelector(".tl-row.group-head.studio-head");
  let previous = head;
  layers.forEach((layer) => {
    const row = rows.get(layer.id);
    if (row.previousElementSibling !== previous) tl.insertBefore(row, previous ? previous.nextSibling : tl.firstChild);
    previous = row;
    updateStudioRow(row, layer);
  });
  syncMarkers();
  applyDockHeight();
}

function loadTimeline() {
  const c = current();
  if (!c || app.version === null) return;
  const key = app.version + "|" + c.id;
  if (app.timelineKey === key) return;
  app.timelineKey = key;
  app.timelineLoaded = false;
  fetch("/api/timeline/" + app.version + "/" + encodeURIComponent(c.id), { cache: "no-store" }).then((response) => {
    if (response.status === 410) return "stale";
    return response.ok ? response.json() : null;
  }).then((timeline) => {
    if (app.timelineKey !== key) return;
    if (timeline === "stale") {
      app.timelineStale = (app.timelineStale || 0) + 1;
      if (app.timelineStale > 8) {
        app.timelineLoaded = true;
        ensureFrame();
        return;
      }
      refreshState();
      setTimeout(() => {
        if (app.timelineKey !== key) return;
        app.timelineKey = null;
        loadTimeline();
      }, 700);
      return;
    }
    app.timelineStale = 0;
    app.timelineLoaded = true;
    if (timeline === null) {
      app.defaults = schemaDefaults(c);
      app.tracks = [];
      app.tracksHasSound = false;
      syncValues();
      syncFormWithState();
      updateTransport();
      renderTimeline();
      ensureFrame();
      return;
    }
    app.tracks = timeline.tracks || [];
    app.tracksHasSound = app.tracks.some((track) => track.sound === true);
    loadWaveform();
    app.defaults = merged(schemaDefaults(c), timeline.defaults || {});
    syncValues();
    syncFormWithState();
    applyLiveDefault(c.id);
    updateTransport();
    renderTimeline();
    ensureFrame();
  }, () => {
    if (app.timelineKey === key) {
      app.timelineKey = null;
      app.defaults = schemaDefaults(c);
      syncValues();
      syncFormWithState();
    }
    app.timelineLoaded = true;
    ensureFrame();
  });
}

function retryWaveform(key) {
  app.waveformKey = null;
  loadWaveform();
}

function loadWaveform() {
  const c = current();
  if (!c || app.version === null || !app.tracks.some((track) => track.sound === true)) return;
  const key = app.version + "|" + c.id;
  if (app.waveformKey === key) return;
  app.waveformKey = key;
  app.waveform = null;
  fetch("/api/waveform/" + app.version + "/" + encodeURIComponent(c.id) + "?buckets=" + WAVEFORM_BUCKETS, { cache: "no-store" }).then((response) => {
    if (response.status === 410) {
      refreshState().then(() => { if (app.waveformKey === key) retryWaveform(key); });
      return null;
    }
    return response.ok ? response.json() : null;
  }).then((waveform) => {
    if (app.waveformKey !== key) return;
    app.waveform = waveform;
    drawWaves();
  }, () => {
    if (app.waveformKey === key) app.waveformKey = null;
  });
}

function zoomTimeline(factor, anchor) {
  zoomTimelineTo(pxPerFrame() * factor, anchor);
}

function zoomTimelineTo(target, anchor) {
  const before = pxPerFrame();
  const fit = fitPixels();
  const next = clamp(target, MIN_PX_PER_FRAME, MAX_PX_PER_FRAME);
  app.pxPerFrame = Math.abs(next - fit) <= fit * 0.02 ? null : next;
  const scroll = $("tl-scroll");
  const anchorFrame = anchor ? anchor.frame : app.frame;
  const screenX = anchor && anchor.x !== undefined ? anchor.x : LABEL_WIDTH + anchorFrame * before - scroll.scrollLeft;
  relayoutTimeline();
  scroll.scrollLeft = LABEL_WIDTH + anchorFrame * pxPerFrame() - screenX;
}

function fitTimeline() {
  app.pxPerFrame = null;
  relayoutTimeline();
}

function drawWaves() {
  const waveform = app.waveform;
  app.waves.forEach((wave) => {
    const canvas = wave.canvas;
    const width = canvas.clientWidth;
    const height = canvas.clientHeight;
    if (!waveform || !(width > 0) || !(height > 0)) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const context = canvas.getContext("2d");
    context.setTransform(dpr, 0, 0, dpr, 0, 0);
    context.clearRect(0, 0, width, height);
    const peaks = waveform.buckets || [];
    const rms = waveform.rms || [];
    const seconds = waveform.durationSeconds;
    if (!peaks.length || !(seconds > 0)) return;
    const loudest = peaks.reduce((most, peak) => Math.max(most, peak), 0);
    const gain = 1 / Math.max(loudest, 0.05);
    const startS = wave.start / wave.fps;
    const spanS = Math.max(0, (wave.end - wave.start) / wave.fps);
    const middle = height / 2;
    for (let x = 0; x < width; x++) {
      const from = Math.floor(((startS + (x / width) * spanS) / seconds) * peaks.length);
      const to = Math.max(from + 1, Math.floor(((startS + ((x + 1) / width) * spanS) / seconds) * peaks.length));
      if (from >= peaks.length) break;
      let peak = 0;
      let level = 0;
      for (let i = Math.max(0, from); i < Math.min(to, peaks.length); i++) {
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
