const NUMBER_FIELDS = {
  fontSize: { min: 1, max: 2000, step: 1, label: "Font" }, fontWeight: { min: 100, max: 900, step: 100, integer: true, label: "Font" },
  letterSpacing: { min: -20, max: 40, step: 0.5, label: "Font" }, lineHeight: { min: 0.5, max: 3, step: 0.05, label: "Font" },
  strokeWidth: { min: 0, max: 40, step: 0.5, label: "Color" }, radius: { min: 0, max: 400, step: 1, label: "Color" }, padding: { min: 0, max: 200, step: 1, label: "Color" },
  x: { min: -100000, max: 100000, step: 1, label: "Transform" }, y: { min: -100000, max: 100000, step: 1, label: "Transform" },
  width: { min: 1, max: 100000, step: 1, label: "Transform" }, height: { min: 1, max: 100000, step: 1, label: "Transform" },
  rotation: { min: -36000, max: 36000, step: 1, label: "Transform" }, opacity: { min: 0, max: 1, step: 0.05, label: "Transform" }, scale: { min: 0.01, max: 100, step: 0.05, label: "Transform" },
  from: { min: 0, max: 1000000, step: 1, integer: true, label: "Timing" }, duration: { min: 1, max: 1000000, step: 1, integer: true, label: "Timing" },
  shadowX: { min: -1000, max: 1000, step: 1, label: "Color" }, shadowY: { min: -1000, max: 1000, step: 1, label: "Color" }, shadowBlur: { min: 0, max: 100, step: 1, label: "Color" },
  transitionInDuration: { min: 1, max: 240, step: 1, integer: true, label: "Transition" }, transitionOutDuration: { min: 1, max: 240, step: 1, integer: true, label: "Transition" }
};
const KIND_FIELDS = {
  text: ["text", "fontFamily", "fontSize", "fontWeight", "letterSpacing", "lineHeight", "align", "color"],
  shape: ["shape", "paint"],
  badge: ["text", "paint", "badge"]
};
const CHECK_DEFAULT_SHADOW = { color: "#00000099", x: 0, y: 8, blur: 24 };

function renderEdit() {
  const layers = selectedLayers();
  const node = app.selectedNode;
  const form = $("edit-form");
  $("edit-empty").hidden = layers.length > 0 || !!node;
  $("edit-multi").hidden = layers.length < 2;
  $("edit-node").hidden = layers.length > 0 || !node;
  form.hidden = layers.length !== 1;
  if (layers.length > 1) {
    $("multi-count").textContent = layers.length + " Studio layers selected";
    const allVisible = layers.every((layer) => layer.visible !== false);
    const anyLocked = layers.some((layer) => layer.locked);
    $("multi-visible").setAttribute("aria-pressed", String(allVisible));
    $("multi-visible").textContent = allVisible ? "Visible" : "Hidden";
    $("multi-lock").setAttribute("aria-pressed", String(anyLocked));
    $("multi-lock").textContent = anyLocked ? "Locked" : "Lock";
    return;
  }
  if (layers.length !== 1) {
    if (node) renderNodeCard(node);
    return;
  }
  const layer = layers[0];
  form.dataset.layerId = layer.id;
  const chip = $("f-kind");
  chip.textContent = layer.kind === "badge" ? "BDG" : layer.kind.slice(0, 3).toUpperCase();
  chip.style.background = kindColor(layer.kind);
  document.querySelectorAll("#edit-form .edit-section[data-section]").forEach((section) => {
    section.hidden = !KIND_FIELDS[layer.kind].includes(section.dataset.section);
  });
  setField("f-name", layer.name);
  setField("f-text", layer.text);
  if (KIND_FIELDS[layer.kind].includes("text")) $("f-fontFamily").value = layer.fontFamily;
  setNumber("f-fontSize", layer.fontSize);
  setNumber("f-fontWeight", layer.fontWeight);
  setNumber("f-letterSpacing", layer.letterSpacing);
  setNumber("f-lineHeight", layer.lineHeight);
  setRadio("f-align", layer.align);
  setColor("f-color", layer.color);
  if (layer.kind === "shape") setRadio("f-shape", layer.shape);
  setOptionalColor("f-fill", layer.fill);
  setOptionalColor("f-stroke", layer.stroke);
  setNumber("f-strokeWidth", layer.strokeWidth);
  setNumber("f-radius", layer.radius);
  setNumber("f-padding", layer.padding);
  const shadow = layer.shadow;
  $("f-shadow").checked = !!shadow;
  $("f-shadow-fields").classList.toggle("disabled", !shadow);
  setColor("f-shadowColor", shadow ? shadow.color : CHECK_DEFAULT_SHADOW.color);
  setNumber("f-shadowX", shadow ? shadow.x : 0);
  setNumber("f-shadowY", shadow ? shadow.y : 8);
  setNumber("f-shadowBlur", shadow ? shadow.blur : 24);
  setNumber("f-x", animatedValue(layer, "x", app.frame));
  setNumber("f-y", animatedValue(layer, "y", app.frame));
  setNumber("f-width", layer.width);
  setNumber("f-height", layer.height);
  setNumber("f-rotation", animatedValue(layer, "rotation", app.frame));
  setNumber("f-opacity", animatedValue(layer, "opacity", app.frame));
  setNumber("f-scale", animatedValue(layer, "scale", app.frame));
  setNumber("f-from", layer.from);
  setNumber("f-duration", layer.duration);
  setTransition("In", layer.transitionIn);
  setTransition("Out", layer.transitionOut);
  ANIMATED_PROPS.forEach((prop) => {
    const kfs = layer.keyframes ? layer.keyframes[prop] : null;
    const at = !!kfs && kfs.some((kf) => kf.frame === app.frame - layer.from);
    $("kf-" + prop).setAttribute("aria-pressed", String(at));
    $("kf-" + prop).title = (at ? "Remove the " : "Add a ") + prop + " keyframe at the playhead" + (kfs && kfs.length ? " (" + kfs.length + " keyframes)" : "");
  });
  $("f-visible").setAttribute("aria-pressed", String(layer.visible !== false));
  $("f-visible").replaceChildren(svgIcon(layer.visible === false ? "eye-off" : "eye"));
  $("f-visible").title = layer.visible === false ? "Show the layer" : "Hide the layer";
  $("f-lock").setAttribute("aria-pressed", String(!!layer.locked));
  $("f-lock").replaceChildren(svgIcon(layer.locked ? "lock" : "unlock"));
  $("f-lock").title = layer.locked ? "Unlock the layer" : "Lock the layer";
}

function renderNodeCard(node) {
  const chip = $("node-kind");
  chip.textContent = node.kind.slice(0, 4).toUpperCase();
  chip.style.background = "#f0b86a";
  $("node-label").textContent = nodeLabel(node);
  const b = node.bounds;
  $("node-bounds").textContent = b ? "x " + fmtPoints(b.x) + "  y " + fmtPoints(b.y) + "  " + fmtPoints(b.w) + " × " + fmtPoints(b.h) : "No bounds";
  const parts = ["opacity " + node.opacity];
  if (node.color) parts.push("color " + node.color);
  $("node-style").textContent = parts.join("  ");
  $("make-editable").disabled = !b;
}

function setField(id, value) {
  const input = $(id);
  if (document.activeElement === input) return;
  if (input.value !== String(value === undefined || value === null ? "" : value)) input.value = value === undefined || value === null ? "" : String(value);
}

function setNumber(id, value) {
  const input = $(id);
  if (document.activeElement === input || typeof value !== "number" || !Number.isFinite(value)) return;
  const text = String(Math.round(value * 100) / 100);
  if (input.value !== text) input.value = text;
}

function setRadio(name, value) {
  const inputs = document.querySelectorAll('input[name="' + name + '"]');
  inputs.forEach((input) => { input.checked = input.value === value; });
}

function hex6(color) { return /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(color || "") ? color.slice(0, 7).toLowerCase() : "#000000"; }

function setColor(id, value) {
  $(id).value = hex6(value);
  setField(id + "-hex", value || "");
}

function setOptionalColor(id, value) {
  const on = !!value;
  $(id).disabled = !on;
  $(id).value = hex6(value);
  setField(id + "-hex", value || "");
  const noneButton = $(id + "-none");
  noneButton.setAttribute("aria-pressed", String(!on));
  noneButton.parentElement.classList.toggle("disabled", !on);
}

function setTransition(side, transition) {
  $("f-transition" + side).value = transition ? transition.kind : "";
  const prefix = "f-transition" + side;
  setNumber(prefix + "Duration", transition ? transition.duration : 12);
  $(prefix + "Easing").value = transition ? transition.easing : "easeOut";
  $(prefix + "Duration").disabled = !transition;
  $(prefix + "Easing").disabled = !transition;
}

function fieldKey(input, prefix) {
  if (!input.dataset.key) input.dataset.key = studio.beginGesture(prefix);
  return input.dataset.key;
}

function parseNumber(input, spec) {
  const raw = input.value.trim();
  const value = Number(raw);
  if (raw === "" || !Number.isFinite(value)) return { error: "Enter a number" };
  if (value < spec.min || value > spec.max) return { error: "Between " + spec.min + " and " + spec.max };
  return { value: spec.integer ? Math.round(value) : Math.round(value * 100) / 100 };
}

function showFieldError(input, message) {
  input.classList.toggle("invalid", !!message);
  let note = input.parentElement.querySelector(".field-error");
  if (message) {
    if (!note) {
      note = element("span", "field-error");
      input.parentElement.appendChild(note);
    }
    note.textContent = message;
  } else if (note) {
    note.remove();
  }
}

function bindNumber(id, apply) {
  const input = $(id);
  const spec = NUMBER_FIELDS[id.slice(2)];
  input.addEventListener("focus", () => { delete input.dataset.key; });
  input.addEventListener("change", () => {
    const layer = primaryLayer();
    if (!layer) return;
    const parsed = parseNumber(input, spec);
    if (parsed.error) {
      showFieldError(input, parsed.error);
      return;
    }
    showFieldError(input, null);
    input.value = String(parsed.value);
    studio.mutate(spec.label, (doc) => apply(doc.layers.find((item) => item.id === layer.id), parsed.value, doc), fieldKey(input, "prop-" + id));
  });
  input.addEventListener("blur", () => { delete input.dataset.key; });
}

function bindColor(id, apply, options) {
  const swatch = $(id);
  const hex = $(id + "-hex");
  const commit = (value, input) => {
    const layer = primaryLayer();
    if (!layer) return;
    studio.mutate("Color", (doc) => apply(doc.layers.find((item) => item.id === layer.id), value), fieldKey(input, "color-" + id));
    showFieldError(hex, null);
    hex.value = value;
  };
  swatch.addEventListener("input", () => commit(swatch.value, swatch));
  hex.addEventListener("change", () => {
    const value = hex.value.trim();
    if (!/^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(value)) {
      showFieldError(hex, "Use #RRGGBB or #RRGGBBAA");
      return;
    }
    showFieldError(hex, null);
    commit(value.toLowerCase(), hex);
    swatch.value = value.slice(0, 7).toLowerCase();
  });
  if (options && options.none) {
    const noneButton = $(id + "-none");
    noneButton.addEventListener("click", () => {
      const layer = primaryLayer();
      if (!layer) return;
      studio.mutate("Color", (doc) => apply(doc.layers.find((item) => item.id === layer.id), layer[options.field] ? null : "#ffffffff"), studio.beginGesture("prop-" + id));
    });
  }
}

function bindRadio(name, apply) {
  document.querySelectorAll('input[name="' + name + '"]').forEach((input) => {
    input.addEventListener("change", () => {
      const layer = primaryLayer();
      if (!layer || !input.checked) return;
      studio.mutate(name === "f-shape" ? "Shape" : "Font", (doc) => apply(doc.layers.find((item) => item.id === layer.id), input.value), studio.beginGesture("prop-" + name));
    });
  });
}

function bindSelect(id, label, apply) {
  $(id).addEventListener("change", (event) => {
    const layer = primaryLayer();
    if (!layer) return;
    studio.mutate(label, (doc) => apply(doc.layers.find((item) => item.id === layer.id), event.currentTarget.value), studio.beginGesture("prop-" + id));
  });
}

function bindTransitionFields(side) {
  const prefix = "f-transition" + side;
  bindSelect(prefix, "Transition", (layer, kind) => {
    if (!kind) layer["transition" + side] = null;
    else layer["transition" + side] = Object.assign({ duration: 12, easing: "easeOut" }, layer["transition" + side] || {}, { kind });
  });
  bindNumber(prefix + "Duration", (layer, value) => { setTransitionPart(layer, side, "duration", value); });
  bindSelect(prefix + "Easing", "Transition", (layer, value) => { setTransitionPart(layer, side, "easing", value); });
}

function setTransitionPart(layer, side, field, value) {
  const key = "transition" + side;
  if (!layer[key]) layer[key] = { kind: "fade", duration: 12, easing: "easeOut" };
  layer[key][field] = value;
}

function toggleKeyframe(id, prop) {
  const layer = layerById(id);
  if (!layer) return;
  const kfs = (layer.keyframes && layer.keyframes[prop]) || [];
  const rel = app.frame - layer.from;
  const value = animatedValue(layer, prop, app.frame);
  const atPlayhead = kfs.findIndex((kf) => kf.frame === rel);
  studio.mutate("Keyframe", (doc) => {
    const target = doc.layers.find((item) => item.id === id);
    if (!target) return;
    target.keyframes = target.keyframes || {};
    const list = target.keyframes[prop] || [];
    if (atPlayhead >= 0) {
      if (list.length === 1) {
        delete target.keyframes[prop];
        target[prop] = value;
      } else list.splice(atPlayhead, 1);
    } else {
      const frame = clamp(rel, 0, target.duration - 1);
      const existing = list.findIndex((kf) => kf.frame === frame);
      if (existing >= 0) list[existing].value = value;
      else {
        list.push({ frame, value, easing: "easeOut" });
        list.sort((a, b) => a.frame - b.frame);
      }
      target.keyframes[prop] = list;
    }
  }, studio.beginGesture("kf-" + prop));
}

function setupEditForm() {
  bindNumber("f-fontSize", (layer, value) => { layer.fontSize = value; });
  bindNumber("f-fontWeight", (layer, value) => { layer.fontWeight = value; });
  bindNumber("f-letterSpacing", (layer, value) => { layer.letterSpacing = value; });
  bindNumber("f-lineHeight", (layer, value) => { layer.lineHeight = value; });
  bindColor("f-color", (layer, value) => { layer.color = value; });
  bindNumber("f-strokeWidth", (layer, value) => { layer.strokeWidth = value; });
  bindNumber("f-radius", (layer, value) => { layer.radius = value; });
  bindNumber("f-padding", (layer, value) => { layer.padding = value; });
  bindColor("f-fill", (layer, value) => { layer.fill = value; }, { none: true, field: "fill" });
  bindColor("f-stroke", (layer, value) => { layer.stroke = value; }, { none: true, field: "stroke" });
  bindColor("f-shadowColor", (layer, value) => { if (layer.shadow) layer.shadow.color = value; });
  bindNumber("f-shadowX", (layer, value) => { if (layer.shadow) layer.shadow.x = value; });
  bindNumber("f-shadowY", (layer, value) => { if (layer.shadow) layer.shadow.y = value; });
  bindNumber("f-shadowBlur", (layer, value) => { if (layer.shadow) layer.shadow.blur = value; });
  $("f-shadow").addEventListener("change", (event) => {
    const layer = primaryLayer();
    if (!layer) return;
    const on = event.currentTarget.checked;
    studio.mutate("Color", (doc) => {
      const target = doc.layers.find((item) => item.id === layer.id);
      if (target) target.shadow = on ? Object.assign({}, CHECK_DEFAULT_SHADOW) : null;
    }, studio.beginGesture("prop-f-shadow"));
  });
  bindNumber("f-x", (layer, value, doc) => setLayerProperty(doc, layer.id, "x", value, app.frame));
  bindNumber("f-y", (layer, value, doc) => setLayerProperty(doc, layer.id, "y", value, app.frame));
  bindNumber("f-width", (layer, value) => { layer.width = value; });
  bindNumber("f-height", (layer, value) => { layer.height = value; });
  bindNumber("f-rotation", (layer, value, doc) => setLayerProperty(doc, layer.id, "rotation", value, app.frame));
  bindNumber("f-opacity", (layer, value, doc) => setLayerProperty(doc, layer.id, "opacity", value, app.frame));
  bindNumber("f-scale", (layer, value, doc) => setLayerProperty(doc, layer.id, "scale", value, app.frame));
  bindNumber("f-from", (layer, value) => { layer.from = value; });
  bindNumber("f-duration", (layer, value) => { layer.duration = value; });
  bindTransitionFields("In");
  bindTransitionFields("Out");
  bindSelect("f-fontFamily", "Font", (layer, value) => { layer.fontFamily = value; });
  bindRadio("f-align", (layer, value) => { layer.align = value; });
  bindRadio("f-shape", (layer, value) => { layer.shape = value; });
  const text = $("f-text");
  text.addEventListener("focus", () => { delete text.dataset.key; });
  text.addEventListener("input", () => {
    const layer = primaryLayer();
    if (!layer) return;
    const value = text.value;
    if (!value.length) return;
    studio.mutate("Edit Text", (doc) => {
      const target = doc.layers.find((item) => item.id === layer.id);
      if (target) target.text = value;
    }, fieldKey(text, "edit-text"));
  });
  text.addEventListener("blur", () => { delete text.dataset.key; });
  const name = $("f-name");
  name.addEventListener("change", () => {
    const layer = primaryLayer();
    if (layer) renameLayer(layer.id, name.value.trim() || layer.name);
  });
  $("f-visible").addEventListener("click", () => {
    const layer = primaryLayer();
    if (layer) toggleLayerField(layer.id, "visible", layer.visible === false);
  });
  $("f-lock").addEventListener("click", () => {
    const layer = primaryLayer();
    if (layer) toggleLayerField(layer.id, "locked", !layer.locked);
  });
  $("f-duplicate").appendChild(svgIcon("duplicate"));
  $("f-duplicate").addEventListener("click", duplicateSelection);
  $("f-delete").appendChild(svgIcon("delete"));
  $("f-delete").addEventListener("click", deleteSelection);
  ANIMATED_PROPS.forEach((prop) => {
    $("kf-" + prop).addEventListener("click", () => {
      const layer = primaryLayer();
      if (layer) toggleKeyframe(layer.id, prop);
    });
  });
  $("edit-form").addEventListener("submit", (event) => event.preventDefault());
  $("make-editable").addEventListener("click", () => {
    const node = app.selectedNode;
    if (!node || !node.bounds) return;
    const b = node.bounds;
    const fontSize = Math.max(8, Math.round(Math.min(b.h * 0.7, b.w / 4)));
    addLayer("text", { x: b.x, y: b.y, width: Math.max(1, b.w), height: Math.max(1, b.h) }, { text: node.text || node.kind, fontSize, fontWeight: node.kind === "text" ? 400 : 700 });
  });
  $("multi-visible").addEventListener("click", () => {
    const show = selectedLayers().some((layer) => layer.visible === false);
    const ids = selectedLayers().map((layer) => layer.id);
    studio.mutate("Layer", (doc) => { doc.layers.forEach((layer) => { if (ids.includes(layer.id)) layer.visible = show; }); }, studio.beginGesture("multi-visible"));
  });
  $("multi-lock").addEventListener("click", () => {
    const lock = !selectedLayers().every((layer) => layer.locked);
    const ids = selectedLayers().map((layer) => layer.id);
    studio.mutate("Layer", (doc) => { doc.layers.forEach((layer) => { if (ids.includes(layer.id)) layer.locked = lock; }); }, studio.beginGesture("multi-lock"));
  });
  $("multi-duplicate").addEventListener("click", duplicateSelection);
  $("multi-delete").addEventListener("click", deleteSelection);
}

function toggleLayerField(id, field, value) {
  studio.mutate("Layer", (doc) => {
    const layer = doc.layers.find((item) => item.id === id);
    if (layer) layer[field] = value;
  }, studio.beginGesture("layer-" + field + "-" + id));
}

function renameLayer(id, name) {
  const layer = layerById(id);
  if (!layer || !name || name === layer.name) return;
  studio.mutate("Rename", (doc) => {
    const target = doc.layers.find((item) => item.id === id);
    if (target) target.name = name.slice(0, 80);
  }, studio.beginGesture("rename"));
}

function renameInline(container, current, done) {
  const input = element("input");
  input.type = "text";
  input.value = current;
  input.maxLength = 80;
  input.setAttribute("aria-label", "Layer name");
  container.replaceChildren(input);
  input.focus();
  input.select();
  const finish = (commit) => {
    if (commit && input.value.trim()) done(input.value.trim());
    else container.textContent = current;
  };
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") { event.preventDefault(); input.blur(); }
    else if (event.key === "Escape") { event.preventDefault(); input.value = current; input.blur(); }
    event.stopPropagation();
  });
  input.addEventListener("blur", () => finish(true));
  input.addEventListener("click", (event) => event.stopPropagation());
}

let rowDrag = null;

function renderStudioLayers() {
  const list = $("studio-layers");
  list.textContent = "";
  const layers = studio.doc.layers.slice().reverse();
  $("studio-empty").hidden = layers.length > 0;
  $("studio-count").textContent = layers.length ? String(layers.length) : "";
  layers.forEach((layer, displayIndex) => {
    const row = element("div", "studio-layer-row" + (layer.visible === false ? " is-hidden" : ""));
    row.dataset.layerId = layer.id;
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(sel.ids.includes(layer.id)));
    const grip = element("span", "row-grip");
    grip.title = "Drag to reorder. Higher paints in front.";
    grip.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      rowDrag = { id: layer.id, row, startY: event.clientY, pointerId: event.pointerId, target: displayIndex };
      list.setPointerCapture(event.pointerId);
      row.classList.add("dragging");
    });
    row.appendChild(grip);
    const kind = element("span", "row-kind", layer.kind === "badge" ? "B" : layer.kind === "text" ? "T" : "S");
    kind.style.background = kindColor(layer.kind);
    kind.style.color = "#0a1020";
    row.appendChild(kind);
    const name = element("span", "row-name", layer.name);
    row.appendChild(name);
    row.appendChild(element("span", "row-time", layer.from + "+" + layer.duration + "f"));
    const eye = iconButton("icon-btn", layer.visible === false ? "eye-off" : "eye", layer.visible === false ? "Show the layer" : "Hide the layer");
    eye.setAttribute("aria-label", (layer.visible === false ? "Show " : "Hide ") + layer.name);
    eye.classList.toggle("off", layer.visible === false);
    eye.addEventListener("click", (event) => {
      event.stopPropagation();
      toggleLayerField(layer.id, "visible", layer.visible === false);
    });
    const lock = iconButton("icon-btn", layer.locked ? "lock" : "unlock", layer.locked ? "Unlock the layer" : "Lock the layer");
    lock.setAttribute("aria-label", (layer.locked ? "Unlock " : "Lock ") + layer.name);
    lock.setAttribute("aria-pressed", String(!!layer.locked));
    lock.addEventListener("click", (event) => {
      event.stopPropagation();
      toggleLayerField(layer.id, "locked", !layer.locked);
    });
    const duplicate = iconButton("icon-btn", "duplicate", "Duplicate the layer (⌘D)");
    duplicate.setAttribute("aria-label", "Duplicate " + layer.name);
    duplicate.addEventListener("click", (event) => {
      event.stopPropagation();
      const ids = studio.duplicate([layer.id]);
      if (ids.length) selectStudio(ids, ids[0]);
    });
    const remove = iconButton("icon-btn", "delete", "Delete the layer (⌫)");
    remove.setAttribute("aria-label", "Delete " + layer.name);
    remove.addEventListener("click", (event) => {
      event.stopPropagation();
      studio.remove([layer.id]);
      selectStudio(sel.ids.filter((id) => id !== layer.id), sel.primary === layer.id ? null : sel.primary);
    });
    row.append(eye, lock, duplicate, remove);
    row.addEventListener("click", (event) => {
      if (event.target.closest(".icon-btn") || event.target.closest("input")) return;
      if (event.shiftKey) toggleStudioInSelection(layer.id);
      else selectStudio([layer.id], layer.id);
    });
    row.addEventListener("dblclick", (event) => {
      if (event.target.closest(".icon-btn")) return;
      renameInline(name, layer.name, (value) => renameLayer(layer.id, value));
    });
    list.appendChild(row);
  });
  const selected = list.querySelector('[aria-selected="true"]');
  if (selected && !rowDrag) selected.scrollIntoView({ block: "nearest" });
}

function setupStudioLayers() {
  const list = $("studio-layers");
  list.addEventListener("pointermove", (event) => {
    if (!rowDrag) return;
    const dy = event.clientY - rowDrag.startY;
    rowDrag.row.style.transform = "translateY(" + dy + "px)";
    const rows = Array.from(list.children);
    let target = rows.length;
    rows.every((row, index) => {
      const rect = row.getBoundingClientRect();
      if (row === rowDrag.row) return true;
      if (event.clientY < rect.top + rect.height / 2) {
        target = index;
        return false;
      }
      return true;
    });
    rowDrag.target = target;
    const from = rows.indexOf(rowDrag.row);
    const insertDisplay = target > from ? target - 1 : target;
    rows.forEach((row, index) => {
      row.classList.toggle("drop-before", insertDisplay !== from && index === target && row !== rowDrag.row);
      row.classList.toggle("drop-after", insertDisplay !== from && target === rows.length && index === rows.length - 1 && row !== rowDrag.row);
    });
  });
  const end = () => {
    if (!rowDrag) return;
    const { id, row, target, pointerId } = rowDrag;
    rowDrag = null;
    row.style.transform = "";
    row.classList.remove("dragging");
    list.querySelectorAll(".drop-before, .drop-after").forEach((node) => node.classList.remove("drop-before", "drop-after"));
    if (list.hasPointerCapture && list.hasPointerCapture(pointerId)) list.releasePointerCapture(pointerId);
    const n = studio.doc.layers.length;
    const displayIndex = n - 1 - studio.doc.layers.findIndex((layer) => layer.id === id);
    const insertDisplay = target > displayIndex ? target - 1 : target;
    if (insertDisplay !== displayIndex) studio.reorder(id, n - 1 - insertDisplay);
  };
  list.addEventListener("pointerup", end);
  list.addEventListener("pointercancel", end);
}

const popover = { id: null, side: "in", field: "transitionIn", key: null };

function openTransitionPopover(layerId, side, anchor) {
  const layer = layerById(layerId);
  if (!layer) return;
  const node = $("transition-popover");
  popover.id = layerId;
  popover.side = side;
  popover.field = side === "in" ? "transitionIn" : "transitionOut";
  popover.key = studio.beginGesture("transition-" + side);
  const transition = layer["transition" + side] || { kind: "fade", duration: 12, easing: "easeOut" };
  $("tp-title").textContent = "Transition " + side;
  $("tp-kind").value = transition.kind;
  $("tp-duration").value = String(transition.duration);
  $("tp-easing").value = transition.easing;
  node.hidden = false;
  const rect = anchor.getBoundingClientRect();
  const below = rect.bottom + 8;
  const top = below + node.offsetHeight > window.innerHeight - 8 ? rect.top - node.offsetHeight - 8 : below;
  node.style.top = Math.max(8, top) + "px";
  node.style.left = clamp(rect.left + rect.width / 2 - 115, 8, window.innerWidth - node.offsetWidth - 8) + "px";
}

function closeTransitionPopover() {
  const node = $("transition-popover");
  if (node.hidden) return;
  node.hidden = true;
  studio.endGesture(popover.key, "Transition");
  popover.key = null;
  popover.id = null;
}

function setupTransitionPopover() {
  const update = () => {
    const layer = layerById(popover.id);
    if (!layer) return;
    const duration = clamp(Math.round(Number($("tp-duration").value) || 12), 1, 240);
    studio.mutate("Transition", (doc) => {
      const target = doc.layers.find((item) => item.id === popover.id);
      if (target) target[popover.field] = { kind: $("tp-kind").value, duration, easing: $("tp-easing").value };
    }, popover.key);
  };
  $("tp-kind").addEventListener("change", update);
  $("tp-duration").addEventListener("change", update);
  $("tp-easing").addEventListener("change", update);
  $("tp-remove").addEventListener("click", () => {
    studio.mutate("Transition", (doc) => {
      const target = doc.layers.find((item) => item.id === popover.id);
      if (target) target[popover.field] = null;
    }, studio.beginGesture("transition-remove"));
    closeTransitionPopover();
  });
  $("tp-close").addEventListener("click", closeTransitionPopover);
  document.addEventListener("pointerdown", (event) => {
    if ($("transition-popover").hidden) return;
    if (event.target.closest("#transition-popover") || event.target.closest(".transition-badge")) return;
    closeTransitionPopover();
  });
}

const check = { state: "idle", findings: [], timer: null, composition: null, selected: -1 };

function runCheck(waited) {
  setTab("qa");
  const c = current();
  if (!c) {
    if (waited) {
      const message = app.stateError ? app.stateError.message : "No composition is loaded yet";
      setStatus(message, "bad");
      $("qa-state").textContent = message;
      $("qa-state").className = "status bad";
      return;
    }
    $("qa-state").textContent = "Waiting for the composition";
    $("qa-state").className = "status";
    refreshState().then(() => runCheck(true));
    return;
  }
  clearTimeout(check.timer);
  const total = duration();
  const body = { composition: c.id, every: total <= 300 ? "1" : "1s", safeArea: $("qa-safe").checked, captionZone: 20 };
  $("qa-state").textContent = "Starting";
  $("qa-state").className = "status";
  fetch("/api/check", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, status: response.status, body: reply }));
  }).then((reply) => {
    if (!reply.ok && reply.status !== 409) {
      const message = reply.body.error ? reply.body.error.message : "The check did not start";
      setStatus(message, "bad");
      $("qa-state").textContent = message;
      $("qa-state").className = "status bad";
      return;
    }
    if (reply.status === 409) setStatus("A check is already running", "");
    showCheck(reply.body);
    scheduleCheckPoll();
  }, (error) => {
    const message = String(error);
    setStatus(message, "bad");
    $("qa-state").textContent = message;
    $("qa-state").className = "status bad";
  });
}

function scheduleCheckPoll() {
  clearTimeout(check.timer);
  check.timer = setTimeout(pollCheck, CHECK_POLL_MS);
}

function pollCheck() {
  fetch("/api/check/status", { cache: "no-store" }).then((response) => response.json()).then((status) => {
    showCheck(status);
    if (status.state === "running") scheduleCheckPoll();
  }, () => {});
}

function showCheck(status) {
  check.state = status.state;
  check.findings = status.findings || [];
  check.composition = status.composition;
  const badge = $("qa-count");
  const count = check.findings.length;
  badge.hidden = check.state !== "done" || count === 0;
  badge.textContent = String(count);
  badge.classList.toggle("has-errors", check.findings.some((finding) => finding.severity === "error"));
  const label = $("qa-state");
  label.className = "status" + (check.state === "failed" ? " bad" : check.state === "done" && count === 0 ? " ok" : "");
  if (check.state === "running") label.textContent = "Running: frame " + (status.checked ? status.checked.end : 0) + " of " + (status.frames || "?") + " (" + (check.composition || "") + ")";
  else if (check.state === "done") label.textContent = count + (count === 1 ? " finding" : " findings") + (status.checked ? " in frames " + status.checked.start + " to " + status.checked.end : "");
  else if (check.state === "failed") label.textContent = status.error || "The check failed";
  else label.textContent = "Idle";
  renderFindings();
}

function renderFindings() {
  const list = $("qa-findings");
  list.textContent = "";
  if (check.state === "running") {
    const progress = element("div", "qa-progress");
    const bar = element("i");
    bar.style.width = "40%";
    progress.appendChild(bar);
    list.appendChild(progress);
    list.appendChild(element("p", "note", "Checking " + (check.composition || "") + "…"));
    return;
  }
  if (check.state === "done" && !check.findings.length) {
    list.appendChild(element("p", "note", "No findings."));
    return;
  }
  check.findings.forEach((finding, index) => {
    const row = button("finding", "", "Click to seek to frame " + (finding.frame === null ? "?" : finding.frame));
    row.classList.toggle("selected", index === check.selected);
    const sev = element("span", "sev " + (finding.severity || "info"));
    const body = element("span", "msg", finding.message);
    const range = finding.frames && finding.frame !== null && finding.frames.end !== finding.frame ? " · frames " + finding.frames.start + "–" + finding.frames.end : "";
    const where = element("span", "where", finding.frame === null ? "" : "frame " + finding.frame);
    row.append(sev, body, where);
    row.appendChild(element("span", "node", (finding.node || "") + range));
    if (finding.fix) row.appendChild(element("span", "fix", "Fix: " + finding.fix));
    row.addEventListener("click", () => {
      check.selected = index;
      app.qaRegion = finding.region && finding.frame !== null ? { x: finding.region.x, y: finding.region.y, w: finding.region.width, h: finding.region.height, frame: finding.frame } : null;
      if (finding.frame !== null) {
        pause();
        seek(finding.frame);
      }
      renderFindings();
    });
    list.appendChild(row);
  });
}

function syncEditorToFrame() {
  layoutGizmo();
  layoutInlineEditor();
  if (app.tab === "edit") renderEdit();
  document.querySelectorAll(".tl-row.studio").forEach((row) => {
    const layer = layerById(row.dataset.layerId);
    if (layer) row.querySelector(".clip").classList.toggle("inactive", !layerActive(layer, app.frame));
  });
  document.querySelectorAll(".keyframe-diamond").forEach((node) => {
    const layer = layerById(node.closest(".tl-row").dataset.layerId);
    node.classList.toggle("on-playhead", !!layer && Number(node.getAttribute("frame")) + layer.from === app.frame);
  });
}

function escapeTopMost() {
  if (inlineEditing()) {
    closeInlineEditor(false);
    return true;
  }
  if (!$("transition-popover").hidden) {
    closeTransitionPopover();
    return true;
  }
  if (!$("help-dialog").hidden) {
    toggleHelp();
    return true;
  }
  if (!$("render-dialog").hidden) {
    closeRender();
    return true;
  }
  if (hasStudioSelection()) {
    selectStudio([], null);
    return true;
  }
  return false;
}

function undoEdits() { studio.undo(); }
function redoEdits() { studio.redo(); }
function saveEdits() { studio.save(); }
function copyTsx() { studio.exportTsx(); }

function exportVideo() {
  const comp = current();
  if (!comp) return;
  $("render-codec").value = "h264";
  $("render-scale").value = "1";
  $("render-output").value = "renders/" + comp.id + "-studio.mp4";
  app.renderFor = comp.id;
  openRender();
}

function withExtension(path, extension) {
  const slash = path.lastIndexOf("/");
  const dot = path.lastIndexOf(".");
  return (dot > slash ? path.slice(0, dot) : path) + "." + extension;
}

function openRender() {
  const comp = current();
  if (!comp) return;
  const codec = $("render-codec").value;
  if (app.renderFor !== comp.id || !$("render-output").value) {
    app.renderFor = comp.id;
    $("render-output").value = "out/" + comp.id + "." + RENDER_EXTENSIONS[codec];
  }
  const marked = app.inPoint !== null || app.outPoint !== null;
  const range = span();
  $("render-range-marks").disabled = !marked;
  if (!marked) document.querySelector('input[name="render-range"][value="all"]').checked = true;
  $("render-range-label").textContent = marked ? "In to out (" + range.first + " to " + range.last + ")" : "In to out (set with [ and ])";
  $("render-dialog").hidden = false;
  $("render-output").focus();
  pollRender();
}

function closeRender() { $("render-dialog").hidden = true; }

function startRender() {
  const comp = current();
  if (!comp) return;
  const marks = document.querySelector('input[name="render-range"]:checked').value === "marks";
  const range = span();
  const body = {
    composition: comp.id,
    output: $("render-output").value.trim(),
    codec: $("render-codec").value,
    scale: Number($("render-scale").value),
    draft: $("render-draft").checked,
    frames: marks ? { first: range.first, last: range.last } : null,
    props: app.values
  };
  $("render-status").textContent = "Starting";
  $("render-status").className = "status render-note";
  fetch("/api/render", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, body: reply }));
  }).then((reply) => {
    if (!reply.ok) {
      showRenderError(reply.body.error ? reply.body.error.message : "The render did not start");
      return;
    }
    showRender(reply.body);
    pollRender();
  }, (error) => { showRenderError(String(error)); });
}

function showRenderError(message) {
  $("render-status").textContent = message;
  $("render-status").className = "status render-note bad";
  $("qa-render-status").textContent = message;
  $("qa-render-status").className = "status wrap bad";
}

function pollRender() {
  clearTimeout(app.renderTimer);
  fetch("/api/render/status", { cache: "no-store" }).then((response) => response.json()).then((status) => {
    showRender(status);
    if (status.state === "running") app.renderTimer = setTimeout(pollRender, RENDER_POLL_MS);
  }, () => {});
}

function showRender(status) {
  const running = status.state === "running";
  const progress = $("render-progress");
  progress.hidden = status.state === "idle";
  progress.value = status.total > 0 ? status.frame / status.total : 0;
  $("render-start").disabled = running;
  $("render-cancel").hidden = !running;
  const download = $("render-download");
  download.hidden = status.state !== "done";
  const qaDownload = $("qa-download");
  qaDownload.hidden = status.state !== "done";
  if (status.state === "done") {
    const href = "/api/render/file?id=" + status.id;
    const name = status.output.split("/").pop();
    download.href = href;
    download.setAttribute("download", name);
    qaDownload.href = href;
    qaDownload.setAttribute("download", name);
  }
  let note = "";
  if (running) note = "Rendering " + status.output + ": frame " + status.frame + " of " + status.total;
  else if (status.state === "done") note = "Rendered " + status.output;
  else if (status.state === "failed") note = status.error || "The render failed";
  else if (status.state === "cancelled") note = "The render of " + status.output + " was stopped";
  $("render-status").textContent = note;
  $("render-status").className = "status render-note" + (status.state === "failed" ? " bad" : status.state === "done" ? " ok" : "");
  $("qa-render-status").textContent = note;
  $("qa-render-status").className = "status wrap" + (status.state === "failed" ? " bad" : status.state === "done" ? " ok" : "");
}

function syncFormWithState() {
  const comp = current();
  const schema = comp ? comp.schema : null;
  const key = JSON.stringify(schema || null) + "|" + (comp ? comp.id : "") + "|" + JSON.stringify(app.defaults);
  const fields = schema && schema.type === "object" && schema.fields ? schema.fields : null;
  $("props-empty").hidden = fields !== null;
  if (key !== app.formKey) {
    app.formKey = key;
    buildForm(fields);
    buildStylePresets(fields);
  }
  renderStylePresets();
}

function styleEnumPath(fields, path) {
  if (!fields) return null;
  const names = Object.keys(fields);
  for (const name of names) {
    const definition = fields[name];
    const next = path.concat([name]);
    if (definition.type === "enum" && Array.isArray(definition.values) && STYLE_PRESETS.every((preset) => definition.values.includes(preset.id))) return next;
    if (definition.type === "object" && definition.fields) {
      const found = styleEnumPath(definition.fields, next);
      if (found) return found;
    }
  }
  return null;
}

function buildStylePresets(fields) {
  const box = $("style-presets");
  box.textContent = "";
  const path = styleEnumPath(fields, []);
  if (!path) {
    box.hidden = true;
    return;
  }
  box.hidden = false;
  STYLE_PRESETS.forEach((preset) => {
    const tile = button("style-preset", "", preset.name);
    tile.setAttribute("aria-pressed", "false");
    const swatch = element("div", "style-swatch");
    swatch.style.background = preset.ground;
    swatch.style.setProperty("--accent-sw", preset.accent);
    tile.appendChild(swatch);
    tile.appendChild(element("span", "style-name", preset.name));
    tile.addEventListener("click", () => {
      setAt(path, preset.id);
      app.formKey = null;
      syncFormWithState();
      setStatus("Style: " + preset.name, "ok");
    });
    box.appendChild(tile);
  });
  box.dataset.path = JSON.stringify(path);
  renderStylePresets();
}

function renderStylePresets() {
  const box = $("style-presets");
  if (box.hidden || !box.dataset.path) return;
  const value = valueAt(JSON.parse(box.dataset.path));
  Array.from(box.children).forEach((tile, index) => {
    tile.setAttribute("aria-pressed", String(STYLE_PRESETS[index].id === value));
  });
}

function buildForm(fields) {
  const form = $("props-form");
  form.textContent = "";
  if (fields === null) return;
  renderFields(form, fields, []);
}

function renderFields(container, fields, path) {
  Object.keys(fields).forEach((name) => {
    const definition = fields[name];
    const fieldPath = path.concat([name]);
    if (definition.type === "object" && definition.fields) {
      const set = element("fieldset", "fieldset");
      set.appendChild(element("legend", "", humanize(name)));
      renderFields(set, definition.fields, fieldPath);
      container.appendChild(set);
      return;
    }
    container.appendChild(fieldRow(name, definition, fieldPath));
  });
}

function fieldRow(name, definition, path) {
  const row = element("div", "field");
  const head = element("div", "field-head");
  head.appendChild(element("span", "field-name", humanize(name)));
  head.appendChild(element("span", "field-kind", definition.type === "enum" ? "choice" : definition.multiline ? "text" : definition.type));
  row.appendChild(head);
  if (definition.description) row.appendChild(element("p", "field-note", definition.description));
  let value = valueAt(path);
  if (value === undefined) value = definition.default;
  row.appendChild(controlFor(definition, value, path));
  return row;
}

function controlFor(definition, value, path) {
  const wrap = element("div", "control");
  const commit = (next) => { setAt(path, next); };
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
  let low = typeof definition.min === "number" ? definition.min : value < 0 ? value * 2 : 0;
  let high = typeof definition.max === "number" ? definition.max : Math.max(100, value * 2);
  low = Math.min(low, value);
  high = Math.max(high, value);
  const step = definition.integer ? 1 : niceStep(high - low);
  const slider = element("input");
  slider.type = "range";
  slider.min = String(low);
  slider.max = String(high);
  slider.step = String(step);
  slider.value = String(value);
  slider.setAttribute("aria-label", label);
  const number = element("input");
  number.type = "number";
  number.step = String(step);
  if (typeof definition.min === "number") number.min = String(definition.min);
  if (typeof definition.max === "number") number.max = String(definition.max);
  number.value = String(value);
  slider.addEventListener("input", () => {
    number.value = slider.value;
    commit(Number(slider.value));
  });
  number.addEventListener("change", () => {
    const next = number.value.trim() === "" ? NaN : Number(number.value);
    if (!Number.isFinite(next)) {
      number.value = slider.value;
      return;
    }
    let bounded = clamp(next, typeof definition.min === "number" ? definition.min : -Infinity, typeof definition.max === "number" ? definition.max : Infinity);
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
  const box = element("input");
  box.type = "checkbox";
  box.checked = value;
  const state = element("span", "value", value ? "on" : "off");
  box.addEventListener("change", () => {
    state.textContent = box.checked ? "on" : "off";
    commit(box.checked);
  });
  wrap.appendChild(box);
  wrap.appendChild(state);
  return wrap;
}

function enumControl(wrap, definition, value, commit) {
  const select = element("select");
  const options = Array.isArray(definition.values) ? definition.values : [];
  options.forEach((option) => {
    const node = element("option", "", String(option));
    node.value = String(option);
    select.appendChild(node);
  });
  select.value = options.indexOf(value) >= 0 ? String(value) : String(options[0]);
  select.addEventListener("change", () => { commit(select.value); });
  wrap.appendChild(select);
  return wrap;
}

function colorControl(wrap, value, commit) {
  const text = typeof value === "string" ? value : "";
  const swatch = element("input");
  swatch.type = "color";
  const hex = /^#[0-9a-fA-F]{6}$/.test(text);
  swatch.disabled = !hex;
  if (hex) swatch.value = text.toLowerCase();
  const field = element("input");
  field.type = "text";
  field.value = text;
  field.spellcheck = false;
  swatch.addEventListener("input", () => {
    field.value = swatch.value;
    commit(swatch.value);
  });
  field.addEventListener("change", () => {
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
  const field = element(definition.multiline ? "textarea" : "input");
  if (definition.multiline) {
    field.className = "prose";
    field.rows = typeof definition.rows === "number" ? definition.rows : 4;
  } else {
    field.type = "text";
  }
  field.value = String(value);
  if (typeof definition.maxLength === "number") field.maxLength = definition.maxLength;
  field.spellcheck = false;
  field.addEventListener("change", () => { commit(field.value); });
  wrap.appendChild(field);
  return wrap;
}

function arrayControl(definition, items, commit) {
  const list = element("div", "list");
  const itemDefinition = definition.items || { type: "string" };
  const maxItems = typeof definition.maxItems === "number" ? definition.maxItems : Infinity;
  const current = items.slice();
  function save() {
    commit(current.slice());
    draw();
  }
  function draw() {
    list.textContent = "";
    current.forEach((item, index) => {
      const line = element("div", "list-item");
      line.appendChild(itemEditor(itemDefinition, item, (next) => {
        current[index] = next;
        commit(current.slice());
      }));
      const remove = element("button", "btn icon", "x");
      remove.type = "button";
      remove.setAttribute("aria-label", "Remove item " + (index + 1));
      remove.addEventListener("click", () => {
        current.splice(index, 1);
        save();
      });
      line.appendChild(remove);
      list.appendChild(line);
    });
    const add = element("button", "btn", "Add item");
    add.type = "button";
    add.disabled = current.length >= maxItems;
    add.addEventListener("click", () => {
      current.push(defaultItem(itemDefinition));
      save();
    });
    list.appendChild(add);
  }
  draw();
  const wrap = element("div", "control");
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
  const area = element("textarea", "prose");
  area.rows = typeof definition.rows === "number" ? definition.rows : 3;
  area.value = String(item);
  area.addEventListener("change", () => { commit(area.value); });
  return area;
}

function itemEditor(definition, item, commit) {
  if (definition.type === "string" && definition.multiline && isPrimitive(item)) return multilineItem(definition, item, commit);
  if (isPrimitive(item) && (definition.type === "string" || definition.type === "number" || definition.type === "enum" || definition.type === "color")) {
    const field = element("input");
    field.type = definition.type === "number" ? "number" : "text";
    field.value = String(item);
    field.addEventListener("change", () => {
      commit(definition.type === "number" ? Number(field.value) : field.value);
    });
    return field;
  }
  const area = element("textarea");
  area.value = JSON.stringify(item, null, 2);
  area.spellcheck = false;
  area.addEventListener("change", () => {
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
  const area = element("textarea");
  area.value = JSON.stringify(value, null, 2);
  area.spellcheck = false;
  area.addEventListener("change", () => {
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
