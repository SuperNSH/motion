let clipGesture = null;
let diamondGesture = null;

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
  app.thumbLoading = true;
  fetch(frameUrl(frame, FILMSTRIP_SCALE, "jpg"), { cache: "no-store" }).then((response) => {
    if (response.status === 503) return null;
    app.thumbQueue.shift();
    return response.ok ? response.blob() : null;
  }).then((blob) => {
    app.thumbLoading = false;
    if (app.thumbsKey !== key) return;
    if (blob) {
      app.thumbs[frame] = URL.createObjectURL(blob);
      if (app.thumbNodes[frame]) app.thumbNodes[frame].src = app.thumbs[frame];
    }
    setTimeout(loadThumbs, blob ? 0 : FILMSTRIP_RETRY_MS);
  }, () => {
    app.thumbLoading = false;
  });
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
  return Math.max(0.5, (width - LABEL_WIDTH - TRACK_PADDING) / Math.max(1, duration()));
}

function pxPerFrame() {
  const fit = fitPixels();
  if (app.pxPerFrame === null) return fit;
  return clamp(app.pxPerFrame, fit, MAX_PX_PER_FRAME);
}

function zoomSliderValue() {
  const fit = fitPixels();
  const ppf = pxPerFrame();
  if (app.pxPerFrame === null || ppf <= fit) return 0;
  return Math.log(ppf / fit) / Math.log(MAX_PX_PER_FRAME / fit);
}

function trackName(track, index) {
  if (track.name) return track.name;
  return (KIND_LABELS[track.kind] || track.kind) + " " + (index + 1);
}

function renderTimeline() {
  const tl = $("tl");
  const c = current();
  const total = duration();
  tl.textContent = "";
  app.playhead = null;
  app.shade = null;
  app.waves = [];
  if (!c || total < 1) {
    tl.style.width = "100%";
    tl.appendChild(element("div", "tl-empty", "The timeline appears once the composition is built."));
    return;
  }
  const ppf = pxPerFrame();
  const frameRate = c.fps;
  tl.style.width = LABEL_WIDTH + Math.ceil(total * ppf) + TRACK_PADDING + "px";
  const ruler = element("div", "tl-ruler");
  ruler.appendChild(element("div", "tl-ruler-label", "Frames and seconds"));
  const ticks = element("div", "tl-ticks");
  ticks.style.width = Math.ceil(total * ppf) + TRACK_PADDING + "px";
  const step = tickStep(ppf);
  for (let frame = 0; frame <= total; frame += step) {
    const seconds = frame / frameRate;
    const label = element("div", "tl-tick", String(frame));
    label.style.left = frame * ppf + "px";
    if (Math.abs(seconds - Math.round(seconds)) < 1e-9) label.appendChild(element("small", "", Math.round(seconds) + " s"));
    ticks.appendChild(label);
  }
  ruler.appendChild(ticks);
  tl.appendChild(ruler);
  if (app.filmstrip) tl.appendChild(filmstripRow(ppf, total));
  const composition = app.tracks.filter((track) => track.sound !== true);
  const audio = app.tracks.filter((track) => track.sound === true);
  composition.forEach((track, index) => tl.appendChild(trackRow(track, index, ppf, total, frameRate, composition)));
  audio.forEach((track, index) => tl.appendChild(trackRow(track, index, ppf, total, frameRate, audio)));
  tl.appendChild(studioHeaderRow());
  const layers = studio.doc.layers.slice().reverse();
  layers.forEach((layer) => tl.appendChild(studioRow(layer, ppf, total, frameRate)));
  tl.querySelectorAll(".clip").forEach(fitClipName);
  const shade = element("div", "tl-shade");
  tl.appendChild(shade);
  app.shade = shade;
  const guide = element("div", "tl-snap-guide");
  guide.hidden = true;
  tl.appendChild(guide);
  const playhead = element("div", "tl-playhead");
  tl.appendChild(playhead);
  app.playhead = playhead;
  updateMarks();
  updatePlayhead();
  updateZoomSlider();
  drawWaves();
}

function updateZoomSlider() {
  $("tl-zoom").value = String(clamp(zoomSliderValue(), 0, 1));
}

function trackRow(track, index, ppf, total, frameRate, siblings) {
  const row = element("div", "tl-row");
  const label = element("div", "tl-label");
  label.appendChild(element("span", "tl-kind", KIND_LABELS[track.kind] || track.kind.toUpperCase()));
  label.lastChild.style.background = colorOf(track.kind);
  label.appendChild(element("span", "name", trackName(track, index)));
  const start = Math.max(0, track.from);
  const end = track.end === null ? total : Math.min(total, track.end);
  label.appendChild(element("span", "time", (start / frameRate).toFixed(2) + "s to " + (end / frameRate).toFixed(2) + "s"));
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
  bar.style.left = Math.max(0, start * ppf) + "px";
  bar.style.width = Math.max(3, (end - start) * ppf) + "px";
  bar.style.background = colorOf(track.kind);
  bar.title = (fromTsx ? "From the composition's TSX: " : "") + trackName(track, index) + ": frames " + start + " to " + end;
  bar.dataset.trackName = trackName(track, siblings.indexOf(track));
  if (track.sound === true) {
    const wave = element("canvas", "tl-wave");
    bar.appendChild(wave);
    app.waves.push({ canvas: wave, start, end, fps: frameRate });
  }
  lane.appendChild(bar);
  row.appendChild(lane);
  return row;
}

function studioHeaderRow() {
  const row = element("div", "tl-row group-head");
  const label = element("div", "tl-label");
  label.appendChild(element("span", "name", "Studio layers"));
  label.title = "Editable layers, front first. Drag a clip to move it, drag its edges to trim, click a transition badge to edit it.";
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

function studioRow(layer, ppf, total, frameRate) {
  const selected = sel.ids.includes(layer.id);
  const row = element("div", "tl-row studio" + (selected ? " selected" : "") + (layer.visible === false ? " is-hidden" : ""));
  row.dataset.layerId = layer.id;
  const label = element("div", "tl-label");
  const kind = element("span", "tl-kind", layer.kind === "badge" ? "Bdg" : layer.kind.slice(0, 3));
  kind.style.background = kindColor(layer.kind);
  label.appendChild(kind);
  const name = element("span", "name", layer.name);
  name.title = layer.name + ": double-click to rename";
  label.appendChild(name);
  label.appendChild(element("span", "time", (layer.from / frameRate).toFixed(2) + "s · " + layer.duration + "f"));
  const eye = iconButton("icon-btn", layer.visible === false ? "eye-off" : "eye", layer.visible === false ? "Show the layer" : "Hide the layer");
  eye.setAttribute("aria-pressed", String(layer.visible !== false));
  eye.addEventListener("click", (event) => {
    event.stopPropagation();
    toggleLayerField(layer.id, "visible", layer.visible === false);
  });
  const lock = iconButton("icon-btn", layer.locked ? "lock" : "unlock", layer.locked ? "Unlock the layer" : "Lock the layer");
  lock.setAttribute("aria-pressed", String(!!layer.locked));
  lock.addEventListener("click", (event) => {
    event.stopPropagation();
    toggleLayerField(layer.id, "locked", !layer.locked);
  });
  label.appendChild(eye);
  label.appendChild(lock);
  label.addEventListener("click", (event) => {
    if (event.target.closest(".icon-btn")) return;
    pause();
    if (event.shiftKey) toggleStudioInSelection(layer.id);
    else selectStudio([layer.id], layer.id);
  });
  label.addEventListener("dblclick", (event) => {
    if (event.target.closest(".icon-btn")) return;
    event.stopPropagation();
    renameInline(name, layer.name, (value) => renameLayer(layer.id, value));
  });
  row.appendChild(label);
  const lane = element("div", "tl-track");
  const clip = element("div", "clip" + (selected ? " selected" : "") + (layerActive(layer, app.frame) ? "" : " inactive"));
  clip.dataset.layerId = layer.id;
  clip.style.left = layer.from * ppf + "px";
  clip.style.width = Math.max(4, layer.duration * ppf) + "px";
  clip.title = layer.name + ": frames " + layer.from + " to " + (layer.from + layer.duration - 1);
  clip.appendChild(element("span", "clip-name", layer.name));
  clip.appendChild(handle("in", layer));
  clip.appendChild(handle("out", layer));
  appendTransitionBadges(clip, layer);
  clip.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.target.closest(".clip-handle") || event.target.closest(".transition-badge")) return;
    event.stopPropagation();
    if (app.tool === "razor") {
      splitLayer(layer.id, frameAtPointer(event));
      return;
    }
    pause();
    if (event.shiftKey) {
      if (!sel.ids.includes(layer.id)) toggleStudioInSelection(layer.id);
    } else if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id);
    const key = studio.beginGesture("clip-move");
    clipGesture = { kind: "move", id: layer.id, key, x: event.clientX, from: layer.from, duration: layer.duration, pointerId: event.pointerId };
    $("tl").setPointerCapture(event.pointerId);
    clip.classList.add("dragging");
  });
  lane.appendChild(clip);
  if (selected) lane.appendChild(keyframeLane(layer, ppf));
  row.appendChild(lane);
  return row;
}

function fitClipName(clip) {
  const badges = clip.querySelectorAll(".transition-badge").length;
  clip.classList.toggle("compact", clip.clientWidth < 80 + badges * 56);
}

function handle(side, layer) {
  const node = element("div", "clip-handle " + side);
  node.title = side === "in" ? "Drag to trim the start" : "Drag to trim the end";
  node.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    pause();
    if (!sel.ids.includes(layer.id)) selectStudio([layer.id], layer.id);
    const key = studio.beginGesture("trim-" + side);
    clipGesture = { kind: side === "in" ? "trim-in" : "trim-out", id: layer.id, key, x: event.clientX, from: layer.from, duration: layer.duration, pointerId: event.pointerId };
    $("tl").setPointerCapture(event.pointerId);
    node.classList.add("dragging");
  });
  return node;
}

function appendTransitionBadges(clip, layer) {
  ["in", "out"].forEach((side) => {
    const transition = side === "in" ? layer.transitionIn : layer.transitionOut;
    if (!transition) return;
    clip.classList.add("has-" + side);
    const badge = button("transition-badge " + side, "");
    badge.title = (side === "in" ? "In: " : "Out: ") + transition.kind + " " + transition.duration + "f " + transition.easing;
    badge.appendChild(svgIcon("transition", 10));
    badge.appendChild(element("span", "", TRANSITION_LABELS[transition.kind] || transition.kind));
    badge.addEventListener("pointerdown", (event) => event.stopPropagation());
    badge.addEventListener("click", (event) => {
      event.stopPropagation();
      selectStudio([layer.id], layer.id);
      openTransitionPopover(layer.id, side, badge);
    });
    clip.appendChild(badge);
  });
}

function keyframeLane(layer, ppf) {
  const lane = element("div", "keyframes");
  ANIMATED_PROPS.forEach((prop) => {
    const kfs = (layer.keyframes && layer.keyframes[prop]) || [];
    kfs.forEach((kf, index) => {
      const diamond = button("keyframe-diamond", "");
      diamond.setAttribute("prop", prop);
      diamond.setAttribute("frame", String(kf.frame));
      diamond.setAttribute("aria-label", prop + " keyframe at frame " + kf.frame);
      diamond.style.setProperty("--kf", KEYFRAME_COLORS[prop]);
      diamond.style.left = (layer.from + kf.frame) * ppf + "px";
      if (kf.frame + layer.from === app.frame) diamond.classList.add("on-playhead");
      if (activeDiamond && activeDiamond.id === layer.id && activeDiamond.prop === prop && activeDiamond.frame === kf.frame) diamond.classList.add("active");
      diamond.title = prop + " = " + kf.value + " at frame " + kf.frame + (kf.easing ? " (" + kf.easing + ")" : "");
      diamond.addEventListener("pointerdown", (event) => {
        if (event.button !== 0) return;
        event.stopPropagation();
        pause();
        const key = studio.beginGesture("kf-" + prop);
        diamondGesture = { id: layer.id, prop, index, key, x: event.clientX, pointerId: event.pointerId, moved: false };
        $("tl").setPointerCapture(event.pointerId);
      });
      lane.appendChild(diamond);
    });
  });
  lane.dataset.key = keyframeKey(layer);
  return lane;
}

let activeDiamond = null;

function kindColor(kind) {
  if (kind === "text") return "#7b9fff";
  if (kind === "badge") return "#f0b86a";
  return "#b393ff";
}

function syncClips() {
  const tl = $("tl");
  const ppf = pxPerFrame();
  if (!tl.querySelector(".tl-row.studio") && !studio.doc.layers.length) return;
  const rows = new Map();
  tl.querySelectorAll(".tl-row.studio").forEach((row) => rows.set(row.dataset.layerId, row));
  let structureChanged = studio.doc.layers.length !== rows.size;
  studio.doc.layers.forEach((layer) => {
    const row = rows.get(layer.id);
    if (!row) {
      structureChanged = true;
      return;
    }
    const selected = sel.ids.includes(layer.id);
    row.classList.toggle("selected", selected);
    if (row.classList.contains("is-hidden") !== (layer.visible === false)) structureChanged = true;
    const clip = row.querySelector(".clip");
    if (clip.classList.contains("has-in") !== !!layer.transitionIn || clip.classList.contains("has-out") !== !!layer.transitionOut) structureChanged = true;
    clip.classList.toggle("selected", selected);
    clip.classList.toggle("inactive", !layerActive(layer, app.frame));
    clip.style.left = layer.from * ppf + "px";
    clip.style.width = Math.max(4, layer.duration * ppf) + "px";
    clip.title = layer.name + ": frames " + layer.from + " to " + (layer.from + layer.duration - 1);
    fitClipName(clip);
    const nameNode = row.querySelector(".tl-label .name");
    if (nameNode && !nameNode.querySelector("input")) nameNode.textContent = layer.name;
    const time = row.querySelector(".tl-label .time");
    if (time) time.textContent = (layer.from / fps()).toFixed(2) + "s · " + layer.duration + "f";
    const lane = row.querySelector(".keyframes");
    if (selected) {
      if (!diamondGesture && (!lane || lane.dataset.key !== keyframeKey(layer))) structureChanged = true;
    } else if (lane) structureChanged = true;
  });
  if (structureChanged) renderTimeline();
}

function keyframeKey(layer) {
  return JSON.stringify(layer.keyframes || {}) + "|" + layer.from + "|" + app.frame + "|" + (activeDiamond ? activeDiamond.prop + activeDiamond.frame : "");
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
    if (event.button !== 0 || event.target.closest(".tl-label") || event.target.closest(".clip") || event.target.closest(".keyframe-diamond")) return;
    if (duration() < 1) return;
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
    const rect = tl.getBoundingClientRect();
    const anchor = (scroll.scrollLeft + event.clientX - rect.left - LABEL_WIDTH) / pxPerFrame();
    zoomTimeline(event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP);
    scroll.scrollLeft = anchor * pxPerFrame() + LABEL_WIDTH - (event.clientX - rect.left);
  }, { passive: false });
  $("tl-zoom").addEventListener("input", (event) => {
    const t = Number(event.currentTarget.value);
    const fit = fitPixels();
    app.pxPerFrame = t <= 0.001 ? null : clamp(fit * Math.pow(MAX_PX_PER_FRAME / fit, t), fit, MAX_PX_PER_FRAME);
    renderTimeline();
  });
}

function clipMove(event) {
  const g = clipGesture;
  const layer = layerById(g.id);
  if (!layer) return;
  const ppf = pxPerFrame();
  const raw = Math.round((event.clientX - g.x) / ppf);
  let next = { from: g.from, duration: g.duration };
  let guideFrame = null;
  if (g.kind === "move") {
    next.from = Math.max(0, g.from + raw);
    if (app.snap && !event.altKey) {
      const candidates = [app.frame];
      studio.doc.layers.forEach((other) => {
        if (other.id === g.id) return;
        candidates.push(other.from, other.from + other.duration);
      });
      const threshold = SNAP_PX / ppf;
      let best = null;
      [next.from, next.from + next.duration].forEach((edge) => {
        candidates.forEach((candidate) => {
          const distance = Math.abs(edge - candidate);
          if (distance <= threshold && (!best || distance < best.distance)) best = { delta: candidate - edge, distance };
        });
      });
      if (best) {
        next.from += best.delta;
        guideFrame = next.from;
      }
    }
  } else if (g.kind === "trim-in") {
    const d = clamp(raw, -g.from, g.duration - 1);
    next.from = g.from + d;
    next.duration = g.duration - d;
    if (app.snap && !event.altKey) {
      const threshold = SNAP_PX / ppf;
      const candidates = [app.frame];
      studio.doc.layers.forEach((other) => {
        if (other.id !== g.id) candidates.push(other.from, other.from + other.duration);
      });
      const hit = nearestTarget(candidates, next.from, threshold);
      if (hit) {
        next.duration = Math.max(1, next.duration - (hit.value - next.from));
        next.from = hit.value;
        guideFrame = hit.value;
      }
    }
  } else {
    next.duration = Math.max(1, g.duration + raw);
    if (app.snap && !event.altKey) {
      const threshold = SNAP_PX / ppf;
      const candidates = [app.frame];
      studio.doc.layers.forEach((other) => {
        if (other.id !== g.id) candidates.push(other.from, other.from + other.duration);
      });
      const hit = nearestTarget(candidates, next.from + next.duration, threshold);
      if (hit) {
        next.duration = Math.max(1, hit.value - next.from);
        guideFrame = hit.value;
      }
    }
  }
  showTimelineGuide(guideFrame);
  studio.mutate("Timing", (doc) => {
    const target = doc.layers.find((item) => item.id === g.id);
    if (!target) return;
    target.from = next.from;
    target.duration = next.duration;
  }, g.key);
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
  tl.querySelectorAll(".clip.dragging, .clip-handle.dragging").forEach((node) => node.classList.remove("dragging"));
  showTimelineGuide(null);
  studio.endGesture(g.key, "Timing");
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
  studio.mutate("Keyframe", (doc) => {
    const target = doc.layers.find((item) => item.id === g.id);
    if (target) target.keyframes[g.prop][g.index].frame = frame;
  }, g.key);
  tl.querySelectorAll('.keyframe-diamond[prop="' + g.prop + '"]').forEach((node, index) => {
    const kf = layer.keyframes[g.prop][index];
    if (!kf) return;
    node.setAttribute("frame", String(kf.frame));
    node.style.left = (layer.from + kf.frame) * ppf + "px";
  });
  const lane = tl.querySelector(".tl-row.studio.selected .keyframes");
  if (lane) lane.dataset.key = keyframeKey(layer);
}

function diamondEnd(event) {
  const g = diamondGesture;
  diamondGesture = null;
  const tl = $("tl");
  if (tl.hasPointerCapture && tl.hasPointerCapture(event.pointerId)) tl.releasePointerCapture(event.pointerId);
  const layer = layerById(g.id);
  if (!g.moved && layer) {
    const kf = layer.keyframes[g.prop][g.index];
    activeDiamond = { id: g.id, prop: g.prop, frame: kf.frame };
    selectStudio([g.id], g.id);
    pause();
    seek(layer.from + kf.frame);
    setTab("edit");
    renderTimeline();
  } else {
    studio.endGesture(g.key, "Keyframe");
  }
}

function colorOf(kind) {
  if (kind === "audio") return "#4fcfb0";
  if (kind === "video") return "#b393ff";
  return "#7b9fff";
}

function loadTimeline() {
  const c = current();
  if (!c || app.version === null) return;
  const key = app.version + "|" + c.id;
  if (app.timelineKey === key) return;
  app.timelineKey = key;
  fetch("/api/timeline/" + app.version + "/" + encodeURIComponent(c.id), { cache: "no-store" }).then((response) => {
    if (!response.ok) return null;
    return response.json();
  }).then((timeline) => {
    if (app.timelineKey !== key) return;
    if (timeline === null) {
      app.tracks = [];
      app.tracksHasSound = false;
      updateTransport();
      renderTimeline();
      return;
    }
    app.tracks = timeline.tracks || [];
    app.tracksHasSound = app.tracks.some((track) => track.sound === true);
    loadWaveform();
    app.defaults = merged(schemaDefaults(c), timeline.defaults || {});
    syncValues();
    syncFormWithState();
    updateTransport();
    renderTimeline();
  }, () => {
    if (app.timelineKey === key) app.timelineKey = null;
  });
}

function loadWaveform() {
  const c = current();
  if (!c || app.version === null || !app.tracks.some((track) => track.sound === true)) return;
  const key = app.version + "|" + c.id;
  if (app.waveformKey === key) return;
  app.waveformKey = key;
  app.waveform = null;
  fetch("/api/waveform/" + app.version + "/" + encodeURIComponent(c.id) + "?buckets=" + WAVEFORM_BUCKETS, { cache: "no-store" }).then((response) => {
    return response.ok ? response.json() : null;
  }).then((waveform) => {
    if (app.waveformKey !== key) return;
    app.waveform = waveform;
    drawWaves();
  }, () => {
    if (app.waveformKey === key) app.waveformKey = null;
  });
}

function zoomTimeline(factor) {
  const before = pxPerFrame();
  const next = clamp(before * factor, fitPixels(), MAX_PX_PER_FRAME);
  app.pxPerFrame = next <= fitPixels() + 1e-9 ? null : next;
  renderTimeline();
}

function fitTimeline() {
  app.pxPerFrame = null;
  renderTimeline();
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
