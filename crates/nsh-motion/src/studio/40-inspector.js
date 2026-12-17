const NUMBER_FIELDS = {
  fontSize: { min: 1, max: 2000, step: 1, integer: true, label: "Font" }, fontWeight: { min: 100, max: 900, step: 100, integer: true, label: "Font" },
  letterSpacing: { min: -20, max: 40, step: 0.5, label: "Font" }, lineHeight: { min: 0.5, max: 3, step: 0.05, label: "Font" },
  maxWidth: { min: 1, max: 100000, step: 1, integer: true, label: "Text", optional: true },
  strokeWidth: { min: 0, max: 200, step: 0.5, label: "Stroke" }, radius: { min: 0, max: 400, step: 1, integer: true, label: "Radius" }, padding: { min: 0, max: 400, step: 1, integer: true, label: "Padding" },
  starPoints: { min: 3, max: 24, step: 1, integer: true, label: "Points" }, starInner: { min: 0.05, max: 0.95, step: 0.01, label: "Inner radius" },
  headLength: { min: 4, max: 120, step: 1, integer: true, label: "Head length" }, headAngle: { min: 5, max: 80, step: 1, integer: true, label: "Head angle" },
  blur: { min: 0, max: 100, step: 1, label: "Appearance" }, backdropBlur: { min: 0, max: 100, step: 1, label: "Appearance" }, gradientAngle: { min: 0, max: 360, step: 1, integer: true, label: "Gradient angle" },
  x: { min: -100000, max: 100000, step: 1, decimals: 0, label: "Transform" }, y: { min: -100000, max: 100000, step: 1, decimals: 0, label: "Transform" },
  width: { min: 1, max: 100000, step: 1, integer: true, label: "Transform" }, height: { min: 1, max: 100000, step: 1, integer: true, label: "Transform" },
  rotation: { min: -36000, max: 36000, step: 1, decimals: 1, label: "Transform" }, opacity: { min: 0, max: 1, step: 0.05, label: "Transform" }, scale: { min: 0.01, max: 100, step: 0.05, label: "Transform" },
  from: { min: 0, max: 10000000, step: 1, integer: true, label: "Timing" }, duration: { min: 1, max: 10000000, step: 1, integer: true, label: "Timing" },
  shadowX: { min: -1000, max: 1000, step: 1, integer: true, label: "Shadow" }, shadowY: { min: -1000, max: 1000, step: 1, integer: true, label: "Shadow" }, shadowBlur: { min: 0, max: 200, step: 1, integer: true, label: "Shadow" },
  transitionInDuration: { min: 1, max: 240, step: 1, integer: true, label: "Transition" }, transitionOutDuration: { min: 1, max: 240, step: 1, integer: true, label: "Transition" }
};
const KIND_SECTIONS = {
  text: ["text", "appearance"],
  badge: ["text", "paint", "badge", "appearance"],
  shape: ["shape", "paint", "appearance"],
  image: ["image", "paint", "appearance"]
};
const KIND_SECTION_NAMES = ["text", "image", "shape", "paint", "badge", "appearance"];
const CHECK_DEFAULT_SHADOW = { color: "#00000099", x: 0, y: 8, blur: 24 };
const FIELD_INPUTS = {
  text: "f-text", name: "f-name", fontFamily: "f-fontFamily", fontSize: "f-fontSize", fontWeight: "f-fontWeight", letterSpacing: "f-letterSpacing", lineHeight: "f-lineHeight",
  align: "f-align", color: "f-color-hex", fill: "f-fill-hex", stroke: "f-stroke-hex", strokeWidth: "f-strokeWidth", radius: "f-radius", padding: "f-padding",
  shadow: "f-shadowBlur", x: "f-x", y: "f-y", width: "f-width", height: "f-height", rotation: "f-rotation", opacity: "f-opacity", scale: "f-scale", from: "f-from", duration: "f-duration",
  transitionIn: "f-transitionIn", transitionOut: "f-transitionOut", shape: "f-shape", blend: "f-blend", blur: "f-blur", fontStyle: "f-fontStyle", textTransform: "f-textTransform",
  textDecoration: "f-textDecoration", maxWidth: "f-maxWidth", starPoints: "f-starPoints", starInner: "f-starInner", headLength: "f-headLength", headAngle: "f-headAngle", src: "f-src-search",
  fit: "f-fit", backdropBlur: "f-backdropBlur", keyframes: "kf-x"
};

function renderEdit() {
  const layers = selectedLayers();
  const node = app.selectedNode;
  const form = $("edit-form");
  $("edit-empty").hidden = layers.length > 0 || !!node;
  $("edit-multi").hidden = layers.length < 2;
  $("edit-node").hidden = layers.length > 0 || !node;
  $("copy-notice").hidden = !(studio.copiedFromTsx && studio.copiedFromTsx.size);
  form.hidden = layers.length !== 1;
  if (layers.length > 1) {
    clearFieldErrors();
    form.dataset.layerId = "";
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
    clearFieldErrors();
    form.dataset.layerId = "";
    if (node) renderNodeCard(node);
    return;
  }
  const layer = layers[0];
  const switched = form.dataset.layerId !== layer.id;
  if (switched) {
    clearFieldErrors();
    setField("f-src-search", "");
  }
  form.dataset.layerId = layer.id;
  form.dataset.kind = layer.kind;
  const chip = $("f-kind");
  chip.textContent = layer.kind === "badge" ? "BDG" : layer.kind === "image" ? "IMG" : layer.kind.slice(0, 3).toUpperCase();
  chip.style.background = kindColor(layer.kind);
  KIND_SECTION_NAMES.forEach((name) => {
    $("edit-form").querySelector('.edit-section[data-section="' + name + '"]').hidden = !KIND_SECTIONS[layer.kind].includes(name);
  });
  const shape = layer.shape;
  const strokeShape = layer.kind === "shape" && isStrokeShape(shape);
  $("f-fill-row").hidden = strokeShape || layer.kind === "image";
  $("f-fill-label").textContent = "Fill";
  $("f-stroke-label").textContent = strokeShape ? "Line colour" : "Stroke";
  $("f-stroke-label").parentElement.querySelector("#f-stroke-none").hidden = strokeShape;
  $("f-strokeWidth-label").firstChild.textContent = strokeShape ? "Line width" : "Stroke width";
  $("f-radius-label").hidden = !(layer.kind === "badge" || layer.kind === "image" || (layer.kind === "shape" && shape === "rect"));
  $("f-fill-gradient").hidden = !(layer.kind === "badge" || (layer.kind === "shape" && shape === "rect"));
  $("f-star-fields").hidden = !(layer.kind === "shape" && shape === "star");
  $("f-arrow-fields").hidden = !(layer.kind === "shape" && shape === "arrow");
  $("f-background").hidden = layer.kind !== "text" && layer.kind !== "badge";
  $("f-background").setAttribute("aria-pressed", String(layer.kind === "badge"));
  $("f-background").textContent = layer.kind === "badge" ? "Background: on" : "Background: none";
  $("f-backdrop-label").hidden = !backdropSupported(layer);
  setField("f-name", layer.name);
  setField("f-text", layer.text);
  if (KIND_SECTIONS[layer.kind].includes("text")) {
    $("f-fontFamily").value = layer.fontFamily;
    setNumber("f-fontSize", layer.fontSize);
    setNumber("f-fontWeight", layer.fontWeight);
    setNumber("f-letterSpacing", layer.letterSpacing);
    setNumber("f-lineHeight", layer.lineHeight);
    $("f-fontStyle").value = layer.fontStyle || "normal";
    $("f-textTransform").value = layer.textTransform || "none";
    $("f-textDecoration").value = layer.textDecoration || "none";
    setNumber("f-maxWidth", layer.maxWidth);
    setRadio("f-align", layer.align);
    setColor("f-color", layer.color);
  }
  if (layer.kind === "shape") {
    setRadio("f-shape", shape);
    setNumber("f-starPoints", layer.starPoints === undefined ? 5 : layer.starPoints);
    setNumber("f-starInner", layer.starInner === undefined ? 0.45 : layer.starInner);
    setNumber("f-headLength", layer.headLength === undefined ? 24 : layer.headLength);
    setNumber("f-headAngle", layer.headAngle === undefined ? 30 : layer.headAngle);
  }
  if (layer.kind === "image") {
    if (!app.playing) renderAssetList(layer.src);
    if (switched) setSrcPickerOpen(!layer.src);
    markStudioError();
    $("f-fit").value = layer.fit || "fill";
  }
  setOptionalColor("f-fill", layer.fill);
  const gradient = layer.fill && typeof layer.fill === "object";
  $("f-fill-gradient").setAttribute("aria-pressed", String(gradient));
  $("f-fill-note").hidden = !(!gradient && !strokeShape && layer.kind === "shape" && !layer.fill);
  renderGradientEditor(layer);
  if (strokeShape) {
    setOptionalColor("f-stroke", layer.stroke || layer.fill || "#ffffffff");
    setNumber("f-strokeWidth", layer.stroke ? layer.strokeWidth : lineWidth(layer));
  } else {
    setOptionalColor("f-stroke", layer.stroke);
    setNumber("f-strokeWidth", layer.strokeWidth);
  }
  setNumber("f-radius", layer.radius);
  setNumber("f-padding", layer.padding);
  $("f-blend").value = layer.blend || "normal";
  setNumber("f-blur", layer.blur);
  if (backdropSupported(layer)) setNumber("f-backdropBlur", layer.backdropBlur);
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
  const total = duration();
  $("f-from").max = String(Math.max(layer.from, Math.max(0, total - layer.duration)));
  $("f-duration").max = String(Math.max(1, total - layer.from));
  setNumber("f-from", layer.from);
  setNumber("f-duration", layer.duration);
  setTransition("In", layer.transitionIn, layer.duration);
  setTransition("Out", layer.transitionOut, layer.duration);
  const measured = measuredSize(layer);
  const sizeNote = $("f-size-note");
  if (layer.kind === "badge" && measured) {
    sizeNote.textContent = "auto (" + Math.round(measured.width) + "×" + Math.round(measured.height) + ")" + (layer.maxWidth ? ": wraps at Max width" : "") + ". W and H are minimum sizes.";
    $("f-width").min = "1";
  } else if (layer.kind === "badge") {
    sizeNote.textContent = "auto size. W and H are minimum sizes.";
  } else if (layer.kind === "text" && measured) {
    sizeNote.textContent = "The height follows the text (" + Math.round(measured.height) + " px).";
  } else sizeNote.textContent = "";
  ANIMATED_PROPS.forEach((prop) => {
    const kfs = layer.keyframes ? layer.keyframes[prop] : null;
    const at = !!kfs && kfs.some((kf) => kf.frame === app.frame - layer.from);
    $("kf-" + prop).setAttribute("aria-pressed", String(at));
    $("kf-" + prop).title = (at ? "Remove the " : "Add a ") + prop + " keyframe at the playhead" + (kfs && kfs.length ? " (" + kfs.length + " keyframes)" : "");
  });
  if (!app.playing) renderKfTables(layer);
  $("f-visible").setAttribute("aria-pressed", String(layer.visible !== false));
  $("f-visible").replaceChildren(svgIcon(layer.visible === false ? "eye-off" : "eye"));
  $("f-visible").title = layer.visible === false ? "Show the layer" : "Hide the layer";
  $("f-lock").setAttribute("aria-pressed", String(!!layer.locked));
  $("f-lock").replaceChildren(svgIcon(layer.locked ? "lock" : "unlock"));
  $("f-lock").title = layer.locked ? "Unlock the layer" : "Lock the layer";
}

function backdropSupported(layer) {
  if (layer.backdropBlur > 0) return true;
  if (app.backdropOk === false) return false;
  return layer.kind === "badge" || (layer.kind === "shape" && layer.shape === "rect");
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
  const text = value === undefined || value === null ? "" : String(value);
  if (input.value !== text) input.value = text;
}

let syncFocusedNumbers = false;

function withFocusedSync(edit) {
  syncFocusedNumbers = true;
  try {
    edit();
  } finally {
    syncFocusedNumbers = false;
  }
}

function setNumber(id, value) {
  const input = $(id);
  if (typeof value !== "number" || !Number.isFinite(value)) {
    if (document.activeElement !== input && input.value !== "") input.value = "";
    return;
  }
  const focused = document.activeElement === input;
  if (focused && (!syncFocusedNumbers || input.classList.contains("invalid"))) return;
  const spec = NUMBER_FIELDS[id.slice(2)] || {};
  const text = String(roundTo(value, spec.decimals === undefined ? 2 : spec.decimals));
  if (input.value === text) return;
  const start = input.selectionStart;
  const end = input.selectionEnd;
  input.value = text;
  if (focused && start !== null) input.setSelectionRange(Math.min(start, text.length), Math.min(end, text.length));
}

function roundTo(value, decimals) {
  const factor = Math.pow(10, decimals);
  return Math.round(value * factor) / factor;
}

function setRadio(name, value) {
  const inputs = document.querySelectorAll('input[name="' + name + '"]');
  inputs.forEach((input) => { input.checked = input.value === value; });
}

function hex6(color) { return HEX_COLOR.test(color || "") ? color.slice(0, 7).toLowerCase() : "#000000"; }
function alphaOf(color) { return /^#[0-9a-fA-F]{8}$/.test(color || "") ? parseInt(color.slice(7), 16) / 255 : 1; }
function withAlpha(color, alpha) { const base = hex6(color); return alpha >= 0.999 ? base : base + Math.round(clamp(alpha, 0, 1) * 255).toString(16).padStart(2, "0"); }

function setColor(id, value) {
  $(id).value = hex6(value);
  setField(id + "-hex", value || "");
  const alpha = $(id + "-alpha");
  if (alpha) alpha.value = String(alphaOf(value));
}

function setOptionalColor(id, value) {
  const on = !!value && typeof value !== "object";
  const gradient = !!value && typeof value === "object";
  $(id).disabled = !on;
  $(id).value = hex6(on ? value : gradient ? value.stops[0].color : null);
  setField(id + "-hex", on ? value : "");
  const alpha = $(id + "-alpha");
  if (alpha) {
    alpha.disabled = !on;
    alpha.value = String(on ? alphaOf(value) : gradient ? alphaOf(value.stops[0].color) : 1);
  }
  const noneButton = $(id + "-none");
  noneButton.setAttribute("aria-pressed", String(!on && !gradient));
  noneButton.parentElement.classList.toggle("disabled", !on && !gradient);
  const note = $(id + "-note");
  if (note && (on || gradient)) note.hidden = true;
}

function setTransition(side, transition, clipDuration) {
  $("f-transition" + side).value = transition ? transition.kind : "";
  const prefix = "f-transition" + side;
  setNumber(prefix + "Duration", transition ? transition.duration : 12);
  $(prefix + "Easing").value = transition ? transition.easing || "easeOut" : "easeOut";
  $(prefix + "Duration").disabled = !transition;
  $(prefix + "Easing").disabled = !transition;
  $(prefix + "Duration").max = String(Math.max(1, Math.min(240, transition ? clipDuration : 240)));
}

function fieldKey(input, prefix) {
  if (!input.dataset.key) input.dataset.key = studio.beginGesture(prefix);
  return input.dataset.key;
}

function parseNumber(input, spec) {
  const raw = input.value.trim();
  const value = Number(raw);
  if (raw === "") return { error: "", empty: true };
  if (!Number.isFinite(value)) return { error: "Enter a number" };
  if (value < spec.min || value > spec.max) return { error: "Between " + spec.min + " and " + spec.max };
  return { value: spec.integer ? Math.round(value) : roundTo(value, spec.decimals === undefined ? 2 : spec.decimals) };
}

function showFieldError(input, message) {
  input.classList.toggle("invalid", !!message);
  const field = input.closest(".f") || input.closest(".field") || input.parentElement;
  let note = field.querySelector('.field-error[data-for="' + input.id + '"]');
  if (message) {
    if (!note) {
      note = element("span", "field-error");
      note.dataset.for = input.id;
      field.appendChild(note);
    }
    note.textContent = message;
  } else if (note) {
    note.remove();
  }
}

function bindNumber(id, apply) {
  bindNumberInput($(id), NUMBER_FIELDS[id.slice(2)], apply, "prop-" + id);
}

function bindNumberInput(input, spec, apply, prefix) {
  input.addEventListener("focus", () => { delete input.dataset.key; });
  const commit = () => {
    const layer = primaryLayer();
    if (!layer) return;
    const parsed = parseNumber(input, spec);
    if (parsed.empty && !spec.optional) return;
    if (parsed.error) {
      showFieldError(input, parsed.error);
      return;
    }
    showFieldError(input, null);
    const value = parsed.empty ? undefined : parsed.value;
    if (!parsed.empty && Number(input.value) !== value) input.value = String(value);
    studio.mutate(spec.label, (doc) => apply(doc.layers.find((item) => item.id === layer.id), value, doc, input), fieldKey(input, prefix));
  };
  input.addEventListener("input", commit);
  input.addEventListener("keydown", (event) => {
    input.dataset.alt = event.altKey ? "1" : "0";
    if (event.key === "Enter") {
      event.preventDefault();
      input.blur();
    }
  });
  input.addEventListener("keyup", () => { delete input.dataset.alt; });
  input.addEventListener("mousedown", (event) => { input.dataset.alt = event.altKey ? "1" : "0"; });
  input.addEventListener("mouseup", () => { delete input.dataset.alt; });
  input.addEventListener("blur", () => {
    delete input.dataset.key;
    delete input.dataset.alt;
    if (!input.classList.contains("invalid")) renderEdit();
  });
}

function altHeld(input) { return input.dataset.alt === "1"; }

function bindColor(id, apply, options) {
  const swatch = $(id);
  const hex = $(id + "-hex");
  const alpha = $(id + "-alpha");
  const commit = (value, input) => {
    const layer = primaryLayer();
    if (!layer) return;
    studio.mutate("Color", (doc) => apply(doc.layers.find((item) => item.id === layer.id), value), fieldKey(input, "color-" + id));
    showFieldError(hex, null);
    if (hex.value.toLowerCase() !== value) hex.value = value;
  };
  swatch.addEventListener("input", () => commit(withAlpha(swatch.value, alpha ? Number(alpha.value) : 1), swatch));
  swatch.addEventListener("change", () => { delete swatch.dataset.key; });
  if (alpha) {
    alpha.addEventListener("input", () => commit(withAlpha(hex.value, Number(alpha.value)), alpha));
    alpha.addEventListener("change", () => { delete alpha.dataset.key; });
  }
  hex.addEventListener("change", () => {
    const value = hex.value.trim().toLowerCase();
    if (!HEX_COLOR.test(value)) {
      showFieldError(hex, "Use #RRGGBB or #RRGGBBAA");
      return;
    }
    showFieldError(hex, null);
    commit(value, hex);
    swatch.value = value.slice(0, 7);
    if (alpha) alpha.value = String(alphaOf(value));
    delete hex.dataset.key;
  });
  hex.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      hex.blur();
    }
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

function bindRadio(name, apply, label) {
  document.querySelectorAll('input[name="' + name + '"]').forEach((input) => {
    input.addEventListener("change", () => {
      const layer = primaryLayer();
      if (!layer || !input.checked) return;
      studio.mutate(label || "Font", (doc) => apply(doc.layers.find((item) => item.id === layer.id), input.value), studio.beginGesture("prop-" + name));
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
  bindNumber(prefix + "Duration", (layer, value, doc, input) => {
    const duration = Math.min(value, layer.duration);
    setTransitionPart(layer, side, "duration", duration);
    input.value = String(duration);
  });
  bindSelect(prefix + "Easing", "Transition", (layer, value) => { setTransitionPart(layer, side, "easing", value); });
}

function setTransitionPart(layer, side, field, value) {
  const key = "transition" + side;
  if (!layer[key]) layer[key] = { kind: "fade", duration: 12, easing: "easeOut" };
  layer[key][field] = value;
}

function toggleKeyframe(id, prop, alt) {
  const layer = layerById(id);
  if (!layer) return;
  const kfs = (layer.keyframes && layer.keyframes[prop]) || [];
  const rel = app.frame - layer.from;
  const value = animatedValue(layer, prop, app.frame);
  const atPlayhead = kfs.findIndex((kf) => kf.frame === rel);
  if (atPlayhead < 0 && (rel < 0 || rel >= layer.duration) && !alt) {
    setStatus("Move the playhead inside " + layer.name + " to add a keyframe (Alt+click adds it at the edge)", "bad", true);
    return;
  }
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
        const previous = list.filter((kf) => kf.frame < frame).pop();
        list.push({ frame, value, easing: previous ? previous.easing || "linear" : "easeOut" });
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
  bindNumber("f-maxWidth", (layer, value) => {
    if (value === undefined) delete layer.maxWidth;
    else layer.maxWidth = value;
  });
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
    studio.mutate(on ? "Shadow on" : "Shadow off", (doc) => {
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
  bindNumber("f-from", (layer, value, doc, input) => {
    layer.from = Math.min(value, altHeld(input) ? Infinity : Math.max(0, duration() - layer.duration));
    input.value = String(layer.from);
  });
  bindNumber("f-duration", (layer, value, doc, input) => {
    layer.duration = Math.max(1, altHeld(input) ? value : Math.min(value, duration() - layer.from));
    input.value = String(layer.duration);
  });
  bindTransitionFields("In");
  bindTransitionFields("Out");
  bindSelect("f-fontFamily", "Font", (layer, value) => { layer.fontFamily = value; });
  bindSelect("f-fontStyle", "Font", (layer, value) => { layer.fontStyle = value; });
  bindSelect("f-textTransform", "Font", (layer, value) => { layer.textTransform = value; });
  bindSelect("f-textDecoration", "Font", (layer, value) => { layer.textDecoration = value; });
  bindSelect("f-fit", "Image", (layer, value) => { layer.fit = value; });
  bindSelect("f-blend", "Appearance", (layer, value) => { layer.blend = value; });
  bindNumber("f-blur", (layer, value) => { layer.blur = value; });
  bindNumber("f-backdropBlur", (layer, value) => { layer.backdropBlur = value; });
  bindNumber("f-starPoints", (layer, value) => { layer.starPoints = value; });
  bindNumber("f-starInner", (layer, value) => { layer.starInner = value; });
  bindNumber("f-headLength", (layer, value) => { layer.headLength = value; });
  bindNumber("f-headAngle", (layer, value) => { layer.headAngle = value; });
  bindRadio("f-align", (layer, value) => { layer.align = value; });
  bindRadio("f-shape", (layer, value) => {
    layer.shape = value;
    const stops = value !== "rect" && layer.fill && typeof layer.fill === "object" ? sortedStops(layer.fill) : [];
    if (!stops.length) return;
    layer.fill = stops[0].color;
    setStatus("Gradients are for Rect and Badge; the fill is now " + hex6(stops[0].color), "ok");
  }, "Shape");
  const text = $("f-text");
  text.addEventListener("focus", () => { delete text.dataset.key; });
  text.addEventListener("input", () => {
    const layer = primaryLayer();
    if (!layer) return;
    const value = text.value;
    layer.text = value;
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
  $("f-duplicate").replaceChildren(svgIcon("duplicate"));
  $("f-duplicate").addEventListener("click", duplicateSelection);
  $("f-delete").replaceChildren(svgIcon("delete"));
  $("f-delete").addEventListener("click", deleteSelection);
  $("f-background").addEventListener("click", () => {
    const layer = primaryLayer();
    if (!layer) return;
    studio.mutate(layer.kind === "badge" ? "Remove background" : "Add background", (doc) => {
      const target = doc.layers.find((item) => item.id === layer.id);
      if (!target) return;
      if (target.kind === "badge") {
        ["fill", "stroke", "strokeWidth", "radius", "padding"].forEach((key) => { delete target[key]; });
        target.kind = "text";
      } else {
        Object.assign(target, { kind: "badge", fill: "#ffffff", stroke: null, strokeWidth: 0, radius: 8, padding: 16 });
      }
    }, studio.beginGesture("background"));
  });
  $("f-fill-gradient").addEventListener("click", () => {
    const layer = primaryLayer();
    if (!layer) return;
    const editing = !$("gradient-editor").hidden;
    $("f-fill-note").hidden = true;
    if (editing) {
      renderGradientEditor(layer, false);
      return;
    }
    if (!layer.fill || typeof layer.fill !== "object") {
      const base = typeof layer.fill === "string" ? layer.fill : "#86aaff";
      studio.mutate("Color", (doc) => {
        const target = doc.layers.find((item) => item.id === layer.id);
        if (target) target.fill = { angle: 90, stops: [{ at: 0, color: base }, { at: 1, color: withAlpha(base, 0.2) }] };
      }, studio.beginGesture("gradient"));
    }
    renderGradientEditor(layer, true);
  });
  ANIMATED_PROPS.forEach((prop) => {
    $("kf-" + prop).addEventListener("click", (event) => {
      const layer = primaryLayer();
      if (layer) toggleKeyframe(layer.id, prop, event.altKey);
    });
  });
  $("edit-form").addEventListener("submit", (event) => event.preventDefault());
  $("make-editable").addEventListener("click", () => {
    const node = app.selectedNode;
    if (!node || !node.bounds) return;
    const b = node.bounds;
    const fontSize = Math.max(8, Math.round(Math.min(b.h * 0.7, b.w / 4)));
    const layer = addLayer("text", { x: Math.round(b.x), y: Math.round(b.y), width: Math.max(1, Math.round(b.w)), height: Math.max(1, Math.round(b.h)) }, { text: node.text || node.kind, fontSize, fontWeight: node.kind === "text" ? 400 : 700 });
    if (layer) {
      if (!studio.copiedFromTsx) studio.copiedFromTsx = new Set();
      studio.copiedFromTsx.add(layer.id);
      $("copy-notice").hidden = false;
      if (app.tab === "layers") renderStudioLayers();
      syncClips();
      setStatus("Copied as an editable layer. The original node still paints underneath.", "", true);
    }
  });
  setupMultiCard();
}

function setupMultiCard() {
  const align = $("multi-align");
  [["align-left", "Align left", "left", "Ctrl/Cmd+Shift+Left"], ["align-center-h", "Centre horizontally", "center-h", "Ctrl/Cmd+Shift+X"], ["align-right", "Align right", "right", "Ctrl/Cmd+Shift+Right"],
    ["align-top", "Align top", "top", "Ctrl/Cmd+Shift+Up"], ["align-center-v", "Centre vertically", "center-v", "Ctrl/Cmd+Shift+Y"], ["align-bottom", "Align bottom", "bottom", "Ctrl/Cmd+Shift+Down"],
    ["distribute-h", "Distribute horizontally (3 or more)", "h", "Ctrl/Cmd+Shift+H"], ["distribute-v", "Distribute vertically (3 or more)", "v", "Ctrl/Cmd+Shift+V"]].forEach(([icon, label, kind, keys]) => {
    const node = iconButton("btn icon", icon, label + " (" + hintFor(keys) + ")");
    node.addEventListener("click", () => (kind === "h" || kind === "v" ? distributeSelection(kind) : alignSelection(kind)));
    align.appendChild(node);
  });
  const arrange = $("multi-arrange");
  [["back", "Send to back (Shift+[)", "back"], ["backward", "Send backward ([)", "backward"], ["forward", "Bring forward (])", "forward"], ["front", "Bring to front (Shift+])", "front"]].forEach(([icon, title, mode]) => {
    const node = iconButton("btn icon", icon, title);
    node.addEventListener("click", () => arrangeSelection(mode));
    arrange.appendChild(node);
  });
  $("multi-copy").addEventListener("click", copySelection);
  $("multi-cut").addEventListener("click", cutSelection);
  $("multi-paste").addEventListener("click", pasteClipboard);
  $("multi-visible").addEventListener("click", () => {
    const layers = selectedLayers();
    showLayers(layers, layers.some((layer) => layer.visible === false));
  });
  $("multi-lock").addEventListener("click", () => {
    const layers = selectedLayers();
    lockLayers(layers, !layers.every((layer) => layer.locked));
  });
  $("multi-duplicate").addEventListener("click", duplicateSelection);
  $("multi-delete").addEventListener("click", deleteSelection);
}

function toggleLayerField(id, field, value) {
  studio.mutate(field === "locked" ? (value ? "Lock" : "Unlock") : (value ? "Show" : "Hide"), (doc) => {
    const layer = doc.layers.find((item) => item.id === id);
    if (layer) layer[field] = value;
  }, studio.beginGesture("layer-" + field + "-" + id));
}

function renameLayer(id, name) {
  const layer = layerById(id);
  if (!layer || !name || name === layer.name) return;
  studio.mutate("Rename", (doc) => {
    const target = doc.layers.find((item) => item.id === id);
    if (target) target.name = uniqueName(doc, name, target.id);
  }, studio.beginGesture("rename"));
}

function renameInline(container, current, done, options) {
  const input = element("input");
  input.type = "text";
  input.value = current;
  input.maxLength = 120;
  input.setAttribute("aria-label", "Label");
  container.replaceChildren(input);
  input.focus();
  input.select();
  const finish = (commit) => {
    const value = input.value.trim();
    if (commit && (value || (options && options.allowEmpty)) && value !== current) done(value);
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
  const active = document.activeElement;
  const focusedRow = list.contains(active) ? active.closest(".studio-layer-row") : null;
  const action = focusedRow ? Array.from(focusedRow.querySelectorAll(".icon-btn")).indexOf(active) : -1;
  const focus = action >= 0 ? { id: focusedRow.dataset.layerId, action } : null;
  list.textContent = "";
  const layers = studio.doc.layers.slice().reverse();
  $("studio-empty").hidden = layers.length > 0;
  $("studio-count").textContent = layers.length ? String(layers.length) : "";
  layers.forEach((layer, displayIndex) => {
    const row = element("div", "studio-layer-row" + (layer.visible === false ? " is-hidden" : "") + (layer.locked ? " is-locked" : ""));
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
    const kind = element("span", "row-kind", layer.kind === "badge" ? "B" : layer.kind === "text" ? "T" : layer.kind === "image" ? "I" : "S");
    kind.style.background = kindColor(layer.kind);
    kind.style.color = "#0a1020";
    row.appendChild(kind);
    const name = element("span", "row-name", layer.name);
    if (studio.copiedFromTsx && studio.copiedFromTsx.has(layer.id)) name.appendChild(element("span", "copy-badge", "copy"));
    if (layer.locked) name.appendChild(element("span", "lock-badge", "locked"));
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
    const duplicate = iconButton("icon-btn", "duplicate", "Duplicate the layer (" + hintFor(MOD + "+D") + ")");
    duplicate.setAttribute("aria-label", "Duplicate " + layer.name);
    duplicate.addEventListener("click", (event) => {
      event.stopPropagation();
      duplicateUnlocked([layer], true);
    });
    const remove = iconButton("icon-btn", "delete", "Delete the layer (" + hintFor("⌫") + ")");
    remove.setAttribute("aria-label", "Delete " + layer.name);
    remove.addEventListener("click", (event) => {
      event.stopPropagation();
      if (layer.locked) {
        setStatus(skippedLocks(1), "bad");
        return;
      }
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
    row.addEventListener("contextmenu", (event) => showLayerMenu(event, layer.id));
    list.appendChild(row);
  });
  const selected = list.querySelector('[aria-selected="true"]');
  if (selected && !rowDrag) selected.scrollIntoView({ block: "nearest" });
  if (focus) {
    const row = list.querySelector('.studio-layer-row[data-layer-id="' + focus.id + '"]');
    const button = row && row.querySelectorAll(".icon-btn")[focus.action];
    if (button) button.focus();
  }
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
  ["sel-all", "sel-none", "sel-invert", "sel-kind"].forEach((id) => {
    $(id).addEventListener("click", () => {
      if (id === "sel-all") selectAllStudio();
      else if (id === "sel-none") selectStudio([], null);
      else if (id === "sel-invert") invertSelection();
      else selectSameKind();
    });
  });
}

function renderHistoryList() {
  const list = $("history-list");
  const history = studio.state ? studio.state.history : null;
  const entries = history && Array.isArray(history.entries) ? history.entries : [];
  const undo = history ? history.undo : 0;
  const redo = history ? history.redo : 0;
  const rows = historyRows(history, entries, undo, redo);
  list.textContent = "";
  $("history-count").textContent = rows.length ? undo + " / " + rows.length : "";
  if (!rows.length) {
    list.appendChild(element("p", "note", studio.state ? "No history yet." : "History needs a newer server."));
    return;
  }
  rows.forEach((row, index) => {
    const node = button("hist-row" + (row.redo ? " redo" : ""), "", row.redo ? "Redo " + (index - undo + 1) + (index - undo ? " steps" : " step") + " to after this edit" : index === undo - 1 ? "The current state" : "Undo " + (undo - 1 - index) + " steps to after this edit");
    node.appendChild(element("span", "hist-index", String(index + 1)));
    if (row.redo) node.appendChild(element("span", "hist-mark", "↻"));
    node.appendChild(element("span", "hist-label", (row.label || "Edit") + (row.composition && row.composition !== app.selected ? " · " + row.composition : "")));
    if (index === undo - 1) node.setAttribute("aria-current", "true");
    node.addEventListener("click", () => jumpHistory(index));
    list.appendChild(node);
  });
}

function historyRows(history, entries, undo, redo) {
  const labeled = history && Array.isArray(history.redoEntries) ? history.redoEntries.slice(-redo) : [];
  const unlabeled = redo - labeled.length;
  const redoRows = labeled.slice().reverse().map((entry) => ({ redo: true, label: entry.label || "Redo", composition: entry.composition }));
  for (let i = 0; i < unlabeled; i++) redoRows.push({ redo: true, label: i === unlabeled - 1 && !labeled.length ? (history.redoLabel || "Redo") : "Redo" });
  return entries.map((entry) => ({ label: entry.label, composition: entry.composition })).concat(redoRows);
}

function jumpHistory(index) {
  const history = studio.state ? studio.state.history : null;
  if (!history) return;
  const undo = history.undo;
  const steps = index < undo ? undo - 1 - index : index - undo + 1;
  const direction = index < undo ? "undo" : "redo";
  const composition = current().id;
  const walk = (left) => {
    if (left <= 0 || current().id !== composition) return;
    historyStep(direction, (ok) => { if (ok) walk(left - 1); }, composition);
  };
  walk(steps);
}

function renderOrphans() {
  const box = $("orphans");
  const ids = studio.orphaned || [];
  box.textContent = "";
  $("orphans-head").hidden = !ids.length;
  ids.forEach((id) => {
    const row = element("div", "orphan-row");
    row.appendChild(element("span", "orphan-id", id));
    const remove = button("btn mini danger", "Delete unused layers", "The sidecar keeps layers for " + id + ", which no longer exists");
    remove.addEventListener("click", () => studio.deleteCompositionLayers(id));
    row.appendChild(remove);
    box.appendChild(row);
  });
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
  const transition = layer[popover.field] || { kind: "fade", duration: 12, easing: "easeOut" };
  $("tp-title").textContent = "Transition " + side;
  $("tp-kind").value = transition.kind;
  $("tp-duration").value = String(transition.duration);
  $("tp-duration").max = String(Math.min(240, layer.duration));
  $("tp-easing").value = transition.easing || "easeOut";
  node.hidden = false;
  const rect = typeof anchor.getBoundingClientRect === "function" ? anchor.getBoundingClientRect() : anchor;
  const below = rect.bottom + 8;
  const top = below + node.offsetHeight > window.innerHeight - 8 ? rect.top - node.offsetHeight - 8 : below;
  node.style.top = Math.max(8, top) + "px";
  node.style.left = clamp(rect.left + rect.width / 2 - node.offsetWidth / 2, 8, window.innerWidth - node.offsetWidth - 8) + "px";
}

function closeTransitionPopover() {
  const node = $("transition-popover");
  if (node.hidden) return;
  node.hidden = true;
  studio.endGesture(popover.key);
  popover.key = null;
  popover.id = null;
}

function setupTransitionPopover() {
  const patch = (field, value) => {
    studio.mutate("Transition", (doc) => {
      const target = doc.layers.find((item) => item.id === popover.id);
      if (!target) return;
      if (!target[popover.field]) target[popover.field] = { kind: $("tp-kind").value, duration: 12, easing: $("tp-easing").value };
      target[popover.field][field] = value;
    }, popover.key);
  };
  $("tp-kind").addEventListener("change", () => patch("kind", $("tp-kind").value));
  $("tp-duration").addEventListener("change", () => {
    const layer = layerById(popover.id);
    const duration = clamp(Math.round(Number($("tp-duration").value) || 12), 1, Math.min(240, layer ? layer.duration : 240));
    $("tp-duration").value = String(duration);
    patch("duration", duration);
  });
  $("tp-easing").addEventListener("change", () => patch("easing", $("tp-easing").value));
  $("tp-remove").addEventListener("click", () => {
    studio.mutate("Transition", (doc) => {
      const target = doc.layers.find((item) => item.id === popover.id);
      if (target) target[popover.field] = null;
    }, studio.beginGesture("transition-remove"));
    closeTransitionPopover();
  });
  $("tp-close").addEventListener("click", closeTransitionPopover);
  closeOnOutsidePointerdown(() => $("transition-popover"), (target) => target.closest("#transition-popover") || target.closest(".transition-badge"), closeTransitionPopover);
}

const check = { state: "idle", findings: [], timer: null, composition: null, selected: -1, expanded: {}, pair: null, liveKey: null, serial: 0, rerun: false, pollFailures: 0 };
const ADOPTED_CHECK = "adopted";

function checkBusy() { return check.state === "running" || check.state === "starting"; }

function checkBody() {
  const c = current();
  return { composition: c.id, every: $("qa-every").value, safeArea: $("qa-safe").value !== "off", captionZone: Number($("qa-caption").value) };
}

function applyLiveDefault(composition) {
  if (check.liveKey === composition) return;
  check.liveKey = composition;
  check.pair = null;
  $("qa-live").checked = duration() <= 900;
}

function versionPair() { return app.version + "|" + editsVersion(); }

function runCheck(waited) {
  setTab("qa");
  startCheck(waited);
}

function startCheck(waited) {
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
    refreshState().then(() => startCheck(true));
    return;
  }
  if (checkBusy()) return;
  clearTimeout(check.timer);
  const startedWith = versionPair();
  const serial = ++check.serial;
  showCheck({ state: "starting", composition: c.id });
  fetch("/api/check", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(checkBody()), cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, status: response.status, body: reply }));
  }).then((reply) => {
    if (serial !== check.serial) return;
    if (!reply.ok && reply.status !== 409) {
      checkStartFailed(reply.body.error ? reply.body.error.message : "The check did not start");
      return;
    }
    if (reply.status === 409) {
      check.pair = ADOPTED_CHECK;
      pollCheck();
      return;
    }
    check.pair = startedWith;
    showCheck(reply.body);
    scheduleCheckPoll();
  }, (error) => {
    if (serial === check.serial) checkStartFailed(String(error));
  });
}

function checkStartFailed(message) {
  setStatus(message, "bad");
  check.state = "idle";
  check.pair = versionPair();
  $("qa-state").textContent = message;
  $("qa-state").className = "status bad";
  $("qa-cancel").hidden = true;
  $("qa-run").disabled = false;
}

function cancelCheck() {
  if (!contractReady()) {
    setStatus("This server cannot cancel a running check", "bad");
    return;
  }
  fetch("/api/check/cancel", { method: "POST", headers: JSON_HEADERS, body: "{}", cache: "no-store" }).then((response) => {
    check.rerun = false;
    if (!response.ok) setStatus("This server cannot cancel a running check", "bad");
    scheduleCheckPoll();
  }, (error) => setStatus(String(error), "bad"));
}

function liveCheck() {
  if (!$("qa-live").checked || checkBusy() || !editsLoaded()) return;
  const pair = versionPair();
  if (check.pair === null) {
    check.pair = pair;
    return;
  }
  if (check.pair !== pair) startCheck();
}

function scheduleCheckPoll() {
  clearTimeout(check.timer);
  check.timer = setTimeout(pollCheck, CHECK_POLL_MS);
}

function pollCheck() {
  const serial = check.serial;
  fetch("/api/check/status", { cache: "no-store" }).then((response) => {
    if (!response.ok) throw new Error("HTTP " + response.status);
    return response.json();
  }).then((status) => {
    check.pollFailures = 0;
    if (serial !== check.serial) return;
    showCheck(status);
    if (check.state === "running") scheduleCheckPoll();
  }, () => {
    check.pollFailures++;
    check.timer = setTimeout(pollCheck, Math.min(500 * Math.pow(2, check.pollFailures), 8000));
  });
}

function pollRender() {
  clearTimeout(app.renderTimer);
  fetch("/api/render/status", { cache: "no-store" }).then((response) => {
    if (!response.ok) throw new Error("HTTP " + response.status);
    return response.json();
  }).then((status) => {
    app.renderPollFailures = 0;
    showRender(status);
    if (status.state === "running") app.renderTimer = setTimeout(pollRender, RENDER_POLL_MS);
  }, () => {
    app.renderPollFailures = (app.renderPollFailures || 0) + 1;
    if (app.renderStatus && app.renderStatus.state === "running") app.renderTimer = setTimeout(pollRender, Math.min(400 * Math.pow(2, app.renderPollFailures), 8000));
  });
}

function showCheck(status) {
  const wasBusy = checkBusy();
  check.state = status.state;
  check.composition = status.composition || null;
  if (status.state !== "running" && status.state !== "starting") check.findings = status.findings || [];
  const busy = checkBusy();
  const badge = $("qa-count");
  const count = check.findings.length;
  badge.hidden = !(check.state === "done" && count > 0);
  badge.textContent = count > 999 ? "999+" : String(count);
  badge.classList.toggle("has-errors", check.findings.some((finding) => finding.severity === "error"));
  $("qa-cancel").hidden = !busy;
  $("qa-run").disabled = busy;
  const label = $("qa-state");
  label.className = "status" + (check.state === "failed" ? " bad" : check.state === "done" && count === 0 ? " ok" : "");
  if (check.state === "running") label.textContent = "Running: frame " + (status.checked ? status.checked.end : 0) + " of " + (status.frames || "?") + " (" + (check.composition || "") + ")";
  else if (check.state === "starting") label.textContent = "Starting";
  else if (check.state === "done") label.textContent = count + (count === 1 ? " finding" : " findings") + (status.checked ? " in frames " + status.checked.start + " to " + status.checked.end : "") + (check.composition ? " · " + check.composition : "");
  else if (check.state === "failed") label.textContent = status.error || "The check failed";
  else if (check.state === "cancelled") label.textContent = "Cancelled";
  else label.textContent = "Idle";
  renderFindings();
  if (wasBusy && !busy) {
    if (check.rerun) {
      check.rerun = false;
      startCheck();
    } else liveCheck();
  }
}

function findingCategory(finding) {
  const text = ((finding.code || "") + " " + (finding.message || "")).toLowerCase();
  if (/safe/.test(text)) return "safe";
  if (/caption/.test(text)) return "caption";
  if (/contrast/.test(text)) return "contrast";
  return "other";
}

function digitFree(text) { return String(text || "").replace(/\d+/g, "#"); }

function samePlace(a, b) {
  if (!a || !b) return true;
  const width = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
  const height = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
  if (width <= 0 || height <= 0) return false;
  return width * height >= 0.5 * Math.min(a.width * a.height, b.width * b.height);
}

function varyingDigitsLabel(items) {
  const first = items[0].node || "";
  const tokens = items.map((item) => String(item.node || "").split(/(\d+)/));
  const shape = tokens[0];
  const sameShape = tokens.every((parts) => parts.length === shape.length && parts.every((part, index) => index % 2 === 1 || part === shape[index]));
  if (!sameShape) return first;
  return shape.map((part, index) => (index % 2 === 0 || tokens.every((parts) => parts[index] === part)) ? part : "N").join("");
}

function findingFrames(finding) {
  if (finding.frame === null || finding.frame === undefined) return { first: Infinity, last: -Infinity };
  const range = finding.frames && typeof finding.frames.start === "number" ? finding.frames : null;
  return { first: range ? range.start : finding.frame, last: range ? range.end : finding.frame };
}

function groupFindings(findings) {
  const groups = [];
  findings.forEach((finding) => {
    const base = (finding.code || "") + "\n" + (finding.message || "") + "\n" + digitFree(finding.node);
    const label = finding.node || "";
    let group = groups.find((candidate) => candidate.base === base && (candidate.anchor === label || samePlace(candidate.lastRegion, finding.region)));
    if (!group) {
      let key = base;
      for (let copy = 2; groups.some((candidate) => candidate.key === key); copy++) key = base + "\n" + copy;
      group = { base, key, anchor: label, node: label, region: finding.region, lastRegion: finding.region, message: finding.message || "", severity: finding.severity || "info", items: [] };
      groups.push(group);
    }
    group.items.push(finding);
    group.lastRegion = finding.region || group.lastRegion;
  });
  groups.forEach((group) => {
    group.node = varyingDigitsLabel(group.items);
    const spans = group.items.map(findingFrames);
    group.first = Math.min.apply(null, spans.map((span) => span.first));
    group.last = Math.max.apply(null, spans.map((span) => span.last));
    group.count = spans.reduce((total, span) => total + Math.max(0, span.last - span.first + 1), 0);
  });
  groups.sort((a, b) => a.first - b.first);
  return groups;
}


function filteredFindings() {
  const severity = $("qa-severity").value;
  const category = $("qa-category").value;
  return check.findings.filter((finding) => (!severity || finding.severity === severity) && (!category || findingCategory(finding) === category));
}

const QA_COMPACT_HEIGHT = 170;
const qaOptions = { expanded: storedFlag("studio.qa-options", false) };

function syncQaCompact() {
  const card = document.querySelector("#panel-qa .qa-check");
  const toggle = $("qa-options-toggle");
  const compact = card.clientHeight > 0 && card.clientHeight < QA_COMPACT_HEIGHT;
  card.classList.toggle("compact", compact);
  card.classList.toggle("expanded", compact && qaOptions.expanded);
  toggle.hidden = !compact;
  toggle.setAttribute("aria-expanded", String(compact && qaOptions.expanded));
}

function renderFindings() {
  syncQaCompact();
  const list = $("qa-findings");
  const busy = checkBusy();
  list.textContent = "";
  if (busy) {
    const progress = element("div", "qa-progress");
    const bar = element("i");
    bar.style.width = "40%";
    progress.appendChild(bar);
    list.appendChild(progress);
    list.appendChild(element("p", "note", "Checking " + (check.composition || "") + "… " + (check.findings.length ? "Showing the previous result until the new one lands." : "")));
  }
  if (check.state === "done" && !check.findings.length) {
    list.appendChild(element("p", "note", "No findings."));
    return;
  }
  if (!busy && check.state !== "done" && !check.findings.length) {
    list.appendChild(element("p", "note", "Run the check to list problems. Findings are grouped by node and problem; click one to seek to its frame and highlight the node."));
    return;
  }
  const groups = groupFindings(filteredFindings());
  if (!groups.length) {
    list.appendChild(element("p", "note", "No findings match the filters."));
    return;
  }
  groups.forEach((group) => {
    const wrap = element("div", "finding-group");
    const expanded = !!check.expanded[group.key];
    wrap.classList.toggle("expanded", expanded);
    const head = button("finding", "", "Click to seek to frame " + (group.first === Infinity ? "?" : group.first) + " and toggle the frames");
    head.appendChild(element("span", "sev " + group.severity));
    const msg = element("span", "msg");
    msg.appendChild(element("span", "sev-label " + group.severity, group.severity));
    msg.appendChild(document.createTextNode(group.message));
    head.appendChild(msg);
    head.appendChild(element("span", "where", group.first === Infinity ? "" : "frames " + group.first + "–" + group.last));
    head.appendChild(element("span", "node", group.node || "frame"));
    head.appendChild(element("span", "count", group.count + (expanded ? " ▾" : " ▸")));
    head.addEventListener("click", () => {
      jumpToFinding(group.items[0]);
      check.expanded[group.key] = !check.expanded[group.key];
      renderFindings();
    });
    wrap.appendChild(head);
    if (expanded) {
      const items = element("div", "finding-item-list");
      group.items.forEach((finding) => {
        const span = findingFrames(finding);
        const row = button("finding-item", "", "Seek to frame " + span.first);
        row.appendChild(element("span", "", span.first === span.last ? "frame " + span.first : "frames " + span.first + "–" + span.last));
        if (finding.fix) row.appendChild(element("span", "", "Fix: " + finding.fix));
        row.addEventListener("click", () => jumpToFinding(finding));
        items.appendChild(row);
      });
      wrap.appendChild(items);
    }
    list.appendChild(wrap);
  });
}

function jumpToFinding(finding, frame) {
  if (!finding) return;
  const target = frame === undefined ? finding.frame : frame;
  const hasFrame = target !== null && target !== undefined;
  const region = finding.region && hasFrame ? { x: finding.region.x, y: finding.region.y, w: finding.region.width, h: finding.region.height, frame: target } : null;
  if (hasFrame) {
    pause();
    seek(target);
  }
  const layer = finding.node ? studio.doc.layers.find((item) => item.name === finding.node) : null;
  if (layer) selectStudio([layer.id], layer.id);
  else if (finding.node) app.pendingNodeName = finding.node;
  if (!region && finding.node) {
    setTab("layers");
    if (!layer) loadLayers();
  }
  app.qaRegion = region;
  showHighlight();
}

function copyFindings() {
  copyText(JSON.stringify(filteredFindings(), null, 2), (ok) => setStatus(ok ? "Findings copied as JSON" : "Could not copy the findings", ok ? "ok" : "bad"));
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
  if (activeDiamond) {
    setActiveDiamond(null);
    return true;
  }
  if (!$("transition-popover").hidden) {
    closeTransitionPopover();
    return true;
  }
  if (hasStudioSelection()) {
    selectStudio([], null);
    return true;
  }
  if (app.picking) {
    setPicking(false);
    return true;
  }
  return false;
}

const MODAL_DIALOGS = ["help-dialog", "confirm-dialog", "render-dialog"];

function openModalDialog() {
  return MODAL_DIALOGS.find((id) => !$(id).hidden) || null;
}

function closeTopMostModal() {
  const id = openModalDialog();
  if (id === "help-dialog") toggleHelp();
  else if (id === "confirm-dialog") settleConfirm(false);
  else if (id === "render-dialog") closeRender();
}

function undoEdits() { studio.undo(); }
function redoEdits() { studio.redo(); }
function saveEdits() { studio.save(); }
function copyTsx() { studio.exportTsx(); }

function exportVideo() {
  const comp = current();
  if (!comp) return;
  if (app.renderFor !== comp.id) {
    $("render-codec").value = "h264";
    $("render-size").value = "1";
    $("render-custom").hidden = true;
    $("render-output").value = "out/" + comp.id + "-studio.mp4";
    $("render-width").value = String(comp.width);
    $("render-height").value = String(comp.height);
    app.renderCustom = true;
    app.renderFor = comp.id;
  }
  syncRenderCodec();
  openRender();
}

const CRF_CODECS = ["h264", "hevc"];

function qualityChoice() { return document.querySelector('input[name="render-quality"]:checked'); }

function syncRenderCodec() {
  const crf = CRF_CODECS.indexOf($("render-codec").value) >= 0;
  const preset = $("render-preset");
  preset.disabled = !crf;
  if (!crf) preset.value = "";
  const choice = qualityChoice();
  document.querySelectorAll('input[name="render-quality"]').forEach((input) => {
    const isCrf = input.value !== "draft" && input.value !== "default";
    input.disabled = isCrf && !crf;
    input.parentElement.hidden = input.value === "default" && crf;
    if (isCrf && input.checked) app.renderCrf = input.value;
  });
  if (!crf && choice && choice.value !== "default" && choice.value !== "draft") document.querySelector('input[name="render-quality"][value="default"]').checked = true;
  if (crf && choice && choice.value === "default") document.querySelector('input[name="render-quality"][value="' + (app.renderCrf || "23") + '"]').checked = true;
}

function withExtension(path, extension) {
  const slash = path.lastIndexOf("/");
  const dot = path.lastIndexOf(".");
  return (dot > slash ? path.slice(0, dot) : path) + "." + extension;
}

function openRender() {
  const comp = current();
  if (!comp) return;
  if (app.renderFor !== comp.id || !$("render-output").value) {
    app.renderFor = comp.id;
    $("render-output").value = "out/" + comp.id + "-studio." + RENDER_EXTENSIONS[$("render-codec").value];
  }
  const marked = app.inPoint !== null || app.outPoint !== null;
  const range = span();
  $("render-range-marks").disabled = !marked;
  if (!marked) document.querySelector('input[name="render-range"][value="all"]').checked = true;
  $("render-range-label").textContent = marked ? "Work area: " + range.first + " to " + range.last : "Work area (set with I and O)";
  if (!app.renderCustom) {
    $("render-width").value = String(comp.width);
    $("render-height").value = String(comp.height);
    app.renderCustom = true;
  }
  syncRenderSizeLabel();
  if ($("render-dialog").hidden) app.renderFocus = document.activeElement;
  $("render-dialog").hidden = false;
  const status = app.renderStatus;
  if (status && status.state !== "idle" && status.output === $("render-output").value && (!status.composition || status.composition === comp.id)) showRender(status);
  else resetRenderStatus();
  updateRenderFolder();
  $("render-output").focus();
  pollRender();
}

function resetRenderStatus() {
  $("render-progress").hidden = true;
  $("render-status").textContent = "";
  $("render-status").className = "status render-note";
  $("render-download").hidden = true;
  $("render-start").disabled = false;
  $("render-cancel").hidden = true;
}

function updateRenderFolder() {
  const output = $("render-output").value.trim();
  const root = app.projectRoot;
  $("render-folder").textContent = root ? root.replace(/\/$/, "") + "/" + output : "Relative to the project folder";
}

function closeRender() {
  const dialog = $("render-dialog");
  dialog.hidden = true;
  restoreFocus(dialog, app.renderFocus);
  app.renderFocus = null;
}

function restoreFocus(dialog, previous) {
  if (!dialog.contains(document.activeElement)) return;
  if (previous && previous.isConnected && isTextEntry(previous)) previous.focus();
  else document.activeElement.blur();
}

function renderSize(comp) {
  const choice = $("render-size").value;
  if (choice !== "custom") {
    const scale = Number(choice);
    return { scale, width: Math.round(comp.width * scale), height: Math.round(comp.height * scale) };
  }
  const width = Number($("render-width").value);
  const height = Number($("render-height").value);
  const size = { width, height };
  if (!(width >= 2 && height >= 2) || width % 2 || height % 2) size.error = "Width and height must be even numbers of at least 2 pixels";
  else if (Math.abs(Math.round((width * comp.height) / comp.width) - height) > 1) size.error = "Keep the aspect ratio " + comp.width + ":" + comp.height + ", e.g. " + width + " × " + Math.round((width * comp.height) / comp.width);
  return size;
}

function syncRenderSizeLabel() {
  const comp = current();
  const size = comp ? renderSize(comp) : { width: NaN, height: NaN };
  const known = Number.isFinite(size.width) && Number.isFinite(size.height);
  $("render-size-label").textContent = known ? Math.round(size.width) + " x " + Math.round(size.height) : "";
}

function deriveRenderSize(changed) {
  const comp = current();
  if (!comp || $("render-size").value !== "custom") return;
  const width = $("render-width");
  const height = $("render-height");
  const typed = Number((changed === "width" ? width : height).value);
  if (!(typed > 0)) return;
  const other = changed === "width" ? height : width;
  const ratio = changed === "width" ? comp.height / comp.width : comp.width / comp.height;
  other.value = String(Math.max(1, Math.round(typed * ratio)));
}

function startRender(overwrite) {
  const comp = current();
  if (!comp) return;
  const marks = document.querySelector('input[name="render-range"]:checked').value === "marks";
  const range = span();
  const size = renderSize(comp);
  if (size.error) {
    showRenderError(size.error);
    return;
  }
  const quality = qualityChoice().value;
  const body = {
    composition: comp.id,
    output: $("render-output").value.trim(),
    codec: $("render-codec").value,
    draft: quality === "draft",
    frames: marks ? { first: range.first, last: range.last } : null,
    props: app.values
  };
  if (size.scale === undefined) {
    body.width = size.width;
    body.height = size.height;
  } else body.scale = size.scale;
  if ($("render-preset").value) body.preset = $("render-preset").value;
  if (quality !== "draft" && quality !== "default") body.crf = Number(quality);
  if ($("render-mute").checked) body.muted = true;
  if (overwrite) body.overwrite = true;
  const status = app.renderStatus;
  if (!overwrite && status && status.state === "done" && status.output === body.output) {
    confirmOverwrite("The output " + body.output + " exists from the last render");
    return;
  }
  $("render-status").textContent = "Starting";
  $("render-status").className = "status render-note";
  fetch("/api/render", { method: "POST", headers: JSON_HEADERS, body: JSON.stringify(body), cache: "no-store" }).then((response) => {
    return response.json().then((reply) => ({ ok: response.ok, status: response.status, body: reply }));
  }).then((reply) => {
    if (!reply.ok) {
      const code = reply.body && reply.body.error ? reply.body.error.code : "";
      const message = reply.body && reply.body.error ? reply.body.error.message : "The render did not start";
      if (reply.status === 409 && (code === "ERR_EXACT_BUSY" || code === "ERR_BUSY") && !overwrite && /exists|overwrite/i.test(message)) {
        confirmOverwrite("The output " + body.output + " exists");
        return;
      }
      showRenderError(message);
      return;
    }
    showRender(reply.body);
    pollRender();
  }, (error) => { showRenderError(String(error)); });
}

function markCodecMissing(codec, message) {
  const option = document.querySelector('#render-codec option[value="' + codec + '"]');
  if (!option || !/has no \S+ encoder/.test(message)) return;
  option.disabled = true;
  option.textContent = option.textContent.replace(/ \(.*$/, "") + " (no encoder on this server)";
  option.title = message;
}

function confirmOverwrite(message) {
  confirmDialog("Overwrite the output?", message + ". Overwrite it?", "Overwrite").then((ok) => {
    if (ok) startRender(true);
    else showRenderError("The output exists. Choose another name or overwrite it.");
  });
}

function showRenderError(message) {
  $("render-status").textContent = message;
  $("render-status").className = "status render-note bad";
  $("qa-render-status").textContent = message;
  $("qa-render-status").className = "status wrap bad";
}

function showRender(status) {
  app.renderStatus = status;
  if (status.state === "failed") markCodecMissing(status.codec, String(status.error || ""));
  if (status.state !== "idle" && status.path && status.output && status.path.endsWith(status.output)) {
    app.projectRoot = status.path.slice(0, status.path.length - status.output.length).replace(/\/$/, "");
    updateRenderFolder();
  }
  if (status.composition && app.renderFor && status.composition !== app.renderFor) return;
  const running = status.state === "running";
  const progress = $("render-progress");
  progress.hidden = status.state === "idle";
  progress.value = status.total > 0 ? status.frame / status.total : 0;
  $("render-start").disabled = running;
  $("render-cancel").hidden = !running;
  const download = $("render-download");
  const qaDownload = $("qa-download");
  const done = status.state === "done";
  download.hidden = !done;
  qaDownload.hidden = !done;
  if (done) {
    const href = "/api/render/file?id=" + status.id;
    const name = status.output.split("/").pop();
    download.href = href;
    download.setAttribute("download", name);
    qaDownload.href = href;
    qaDownload.setAttribute("download", name);
  }
  let note = "";
  if (running) note = "Rendering " + status.output + ": frame " + status.frame + " of " + status.total;
  else if (done) note = "Rendered " + (status.path || status.output);
  else if (status.state === "failed") note = status.error || "The render failed";
  else if (status.state === "cancelled") note = "The render of " + status.output + " was stopped";
  $("render-status").textContent = note;
  $("render-status").className = "status render-note" + (status.state === "failed" ? " bad" : done ? " ok" : "");
  $("qa-render-status").textContent = note;
  $("qa-render-status").className = "status wrap" + (status.state === "failed" ? " bad" : done ? " ok" : "");
}

function syncFormWithState() {
  const comp = current();
  const schema = comp ? comp.schema : null;
  const key = JSON.stringify(schema || null) + "|" + (comp ? comp.id : "") + "|" + JSON.stringify(app.defaults);
  const fields = schema && schema.type === "object" && schema.fields ? schema.fields : null;
  $("props-empty").hidden = fields !== null;
  if (key !== app.formKey) {
    app.formKey = key;
    app.propsError = null;
    buildForm(fields);
    syncThemeReset(fields);
  }
  refreshFormControls();
  markModifiedFields();
  applyPropsSearch();
}

function refreshFormControls() {
  document.querySelectorAll("#props-form .field").forEach((row) => {
    if (row.sync) row.sync(valueAt(JSON.parse(row.dataset.path)));
  });
}

function styleEnumPath(fields, path) {
  if (!fields) return null;
  const names = Object.keys(fields);
  for (const name of names) {
    const definition = fields[name];
    const next = path.concat([name]);
    if (definition.type === "enum" && Array.isArray(definition.values) && definition.values.length >= 2 && /style|theme/i.test(name)) return next;
    if (definition.type === "object" && definition.fields) {
      const found = styleEnumPath(definition.fields, next);
      if (found) return found;
    }
  }
  return null;
}

function syncThemeReset(fields) {
  const path = styleEnumPath(fields, []);
  const theme = path ? themePaths(fields, path) : [];
  $("reset-theme").hidden = !theme.length;
  $("reset-theme").dataset.paths = JSON.stringify(theme);
}

function leafPaths(fields, path, out) {
  if (!fields) return out;
  Object.keys(fields).forEach((name) => {
    const definition = fields[name];
    const next = path.concat([name]);
    if (definition.type === "object" && definition.fields) leafPaths(definition.fields, next, out);
    else out.push(next);
  });
  return out;
}

function themePaths(fields, stylePath) {
  return leafPaths(fields, [], []).filter((path) => path.some((segment) => /theme/i.test(segment)) || sameJson(path, stylePath));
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
  row.dataset.path = JSON.stringify(path);
  row.dataset.name = humanize(name).toLowerCase();
  const head = element("div", "field-head");
  head.appendChild(element("span", "field-name", humanize(name)));
  head.appendChild(element("span", "field-kind", definition.type === "enum" ? "choice" : definition.multiline ? "text" : definition.type));
  row.appendChild(head);
  if (definition.description) row.appendChild(element("p", "field-note", definition.description));
  let value = valueAt(path);
  if (value === undefined) value = definition.default;
  const control = controlFor(definition, value, path, humanize(name));
  row.sync = control.sync;
  row.appendChild(control.node);
  return row;
}

function markModifiedFields() {
  document.querySelectorAll("#props-form .field").forEach((row) => {
    const path = JSON.parse(row.dataset.path);
    const value = valueAt(path);
    const fallback = app.defaults;
    let base = fallback;
    for (let i = 0; i < path.length; i++) base = base && typeof base === "object" ? base[path[i]] : undefined;
    row.classList.toggle("modified", value !== undefined && !sameJson(value, base));
  });
}

function applyPropsSearch() {
  const filter = ($("props-search").value || "").toLowerCase();
  document.querySelectorAll("#props-form .field").forEach((row) => {
    row.hidden = !!filter && row.dataset.name.indexOf(filter) < 0;
  });
  document.querySelectorAll("#props-form .fieldset").forEach((set) => {
    set.hidden = !!filter && !Array.from(set.querySelectorAll(".field")).some((row) => !row.hidden);
  });
}

function controlFor(definition, value, path, label) {
  const wrap = element("div", "control");
  const commit = (next) => { setAt(path, next); };
  switch (definition.type) {
    case "number": return numberControl(wrap, definition, value === undefined ? 0 : value, commit, label);
    case "boolean": return booleanControl(wrap, value === true, commit, label);
    case "enum": return enumControl(wrap, definition, value, commit, label);
    case "color": return colorControl(wrap, value, commit, label);
    case "string": return stringControl(wrap, definition, value === undefined ? "" : value, commit, label);
    case "array": return arrayControl(definition, Array.isArray(value) ? value : [], commit, label);
    default: return jsonControl(wrap, value === undefined ? null : value, commit, label);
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
  number.setAttribute("aria-label", label);
  slider.addEventListener("input", () => {
    number.value = slider.value;
    commit(Number(slider.value));
  });
  number.addEventListener("input", () => {
    const next = number.value.trim() === "" ? NaN : Number(number.value);
    if (!Number.isFinite(next)) return;
    commit(definition.integer ? Math.round(next) : next);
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
  number.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      number.blur();
    }
  });
  const sync = (next) => {
    if (typeof next !== "number" || !Number.isFinite(next)) return;
    low = Math.min(low, next);
    high = Math.max(high, next);
    slider.min = String(low);
    slider.max = String(high);
    if (document.activeElement !== slider) slider.value = String(next);
    if (document.activeElement !== number && number.value !== String(next)) number.value = String(next);
  };
  wrap.appendChild(slider);
  wrap.appendChild(number);
  return { node: wrap, sync };
}

function booleanControl(wrap, value, commit, label) {
  const box = element("input");
  box.type = "checkbox";
  box.checked = value;
  box.setAttribute("aria-label", label);
  const state = element("span", "value", value ? "on" : "off");
  box.addEventListener("change", () => {
    state.textContent = box.checked ? "on" : "off";
    commit(box.checked);
  });
  const sync = (next) => {
    box.checked = next === true;
    state.textContent = box.checked ? "on" : "off";
  };
  wrap.appendChild(box);
  wrap.appendChild(state);
  return { node: wrap, sync };
}

function enumControl(wrap, definition, value, commit, label) {
  const select = element("select");
  select.setAttribute("aria-label", label);
  const options = Array.isArray(definition.values) ? definition.values : [];
  options.forEach((option) => {
    const node = element("option", "", humanize(String(option)));
    node.value = String(option);
    select.appendChild(node);
  });
  select.value = options.indexOf(value) >= 0 ? String(value) : String(options[0]);
  select.addEventListener("change", () => { commit(select.value); });
  const sync = (next) => {
    const text = next === undefined ? "" : String(next);
    if (Array.from(select.options).some((option) => option.value === text)) select.value = text;
  };
  wrap.appendChild(select);
  return { node: wrap, sync };
}

const CSS_NAMED_COLORS = new Set("transparent aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen".split(" "));
const CSS_COLOR_FUNCTIONS = new Set(["rgb", "rgba", "hsl", "hsla", "oklab", "oklch", "color-mix"]);
const CSS_MIX_SPACES = new Set(["srgb", "srgb-linear", "xyz", "xyz-d65", "xyz-d50", "oklab", "oklch", "hsl"]);
const CSS_HUE_SPACES = new Set(["oklch", "hsl"]);
const CSS_HUE_METHODS = new Set(["shorter", "longer", "increasing", "decreasing"]);
const CSS_NUMBER = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i;
const CSS_HUE_UNIT = /(?:deg|grad|rad|turn)$/;

function cssNumber(text) { return CSS_NUMBER.test(text) && Number.isFinite(Math.fround(Number(text))); }
function cssNumberOrPercent(text) { return cssNumber(text.endsWith("%") ? text.slice(0, -1) : text); }
function cssHue(text) { return cssNumber(text.replace(CSS_HUE_UNIT, "")); }
function cssPercent(text) { return text.endsWith("%") && cssNumber(text.slice(0, -1)) && Number(text.slice(0, -1)) >= 0 && Number(text.slice(0, -1)) <= 100; }

function cssTopLevelParts(text) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let index = 0; index < text.length; index++) {
    const character = text[index];
    if (character === "(") depth++;
    else if (character === ")" && --depth < 0) return null;
    else if (character === "," && depth === 0) {
      parts.push(text.slice(start, index).trim());
      start = index + 1;
    }
  }
  if (depth !== 0) return null;
  parts.push(text.slice(start).trim());
  return parts;
}

function cssWords(text) {
  const words = [];
  let depth = 0;
  let start = -1;
  for (let index = 0; index < text.length; index++) {
    const character = text[index];
    if (character === "(") {
      depth++;
      if (start === -1) start = index;
    } else if (character === ")") depth--;
    else if (depth === 0 && /\s/.test(character)) {
      if (start !== -1) words.push(text.slice(start, index));
      start = -1;
    } else if (start === -1) start = index;
  }
  if (start !== -1) words.push(text.slice(start));
  return words;
}

function cssChannels(args) {
  const slash = args.indexOf("/");
  const main = slash === -1 ? args : args.slice(0, slash);
  const alpha = slash === -1 ? undefined : args.slice(slash + 1).trim();
  const parts = main.includes(",") ? main.split(",").map((part) => part.trim()) : main.split(/\s+/).filter((part) => part !== "");
  if (parts.length === 3 && (alpha === undefined || cssNumberOrPercent(alpha))) return parts;
  if (parts.length === 4 && alpha === undefined && cssNumberOrPercent(parts[3])) return parts.slice(0, 3);
  return null;
}

function cssMixPart(text) {
  const words = cssWords(text);
  let percent;
  let color = words[0];
  if (words.length === 2) {
    const percentWord = words[0].endsWith("%") ? words[0] : words[1];
    color = percentWord === words[0] ? words[1] : words[0];
    if (!cssPercent(percentWord)) return null;
    percent = Number(percentWord.slice(0, -1));
  } else if (words.length !== 1) return null;
  return isCssColor(color) ? { percent } : null;
}

function isColorMix(args) {
  const parts = cssTopLevelParts(args);
  if (!parts || parts.length !== 3) return false;
  const method = parts[0].trim().toLowerCase().split(/\s+/).filter((word) => word !== "");
  if (method.length < 2 || method[0] !== "in" || !CSS_MIX_SPACES.has(method[1])) return false;
  const rest = method.slice(2);
  if (rest.length !== 0 && !(rest.length === 2 && CSS_HUE_SPACES.has(method[1]) && CSS_HUE_METHODS.has(rest[0]) && rest[1] === "hue")) return false;
  const first = cssMixPart(parts[1]);
  const second = cssMixPart(parts[2]);
  if (!first || !second) return false;
  return first.percent === undefined || second.percent === undefined || first.percent + second.percent > 0;
}

function isCssColor(value) {
  const text = value.trim();
  if (/^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(text) || CSS_NAMED_COLORS.has(text.toLowerCase())) return true;
  const open = text.indexOf("(");
  if (open === -1 || !text.endsWith(")")) return false;
  const name = text.slice(0, open).trim().toLowerCase();
  if (!CSS_COLOR_FUNCTIONS.has(name)) return false;
  const args = text.slice(open + 1, -1);
  if (name === "color-mix") return isColorMix(args);
  const channels = cssChannels(args);
  if (!channels) return false;
  if (name === "hsl" || name === "hsla") return cssHue(channels[0]) && cssNumberOrPercent(channels[1]) && cssNumberOrPercent(channels[2]);
  if (name === "oklch") return cssNumberOrPercent(channels[0]) && cssNumberOrPercent(channels[1]) && cssHue(channels[2]);
  return channels.every(cssNumberOrPercent);
}

function markPropsError(error) {
  const message = error && error.message ? String(error.message) : "";
  if (message === (app.propsError ? app.propsError.message : "")) return;
  if (app.propsError) showFieldError(app.propsError.input, null);
  app.propsError = null;
  const match = /\bprops(\.[A-Za-z_$][\w$]*)+(?=\s)/.exec(message);
  if (!match) return;
  const path = JSON.stringify(match[1].split(".").slice(1));
  const row = Array.from(document.querySelectorAll("#props-form .field")).find((node) => node.dataset.path === path);
  const input = row && row.querySelector('.control input[type="text"], .control input[type="number"], .control select, .control textarea');
  if (!input) return;
  app.propsError = { message, input };
  showFieldError(input, message.replace(/^ERR_[A-Z_]+: /, "").replace(/^Composition "[^"]*": /, ""));
}

function colorControl(wrap, value, commit, label) {
  const text = typeof value === "string" ? value : "";
  const swatch = element("input");
  swatch.type = "color";
  swatch.setAttribute("aria-label", label);
  const hex = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(text);
  swatch.disabled = !hex;
  if (hex) swatch.value = text.slice(0, 7).toLowerCase();
  const alpha = element("input");
  alpha.type = "range";
  alpha.min = "0";
  alpha.max = "1";
  alpha.step = "0.01";
  alpha.className = "alpha";
  alpha.value = String(alphaOf(text));
  alpha.title = "Alpha";
  alpha.setAttribute("aria-label", label + " alpha");
  alpha.disabled = !hex;
  const field = element("input");
  field.type = "text";
  field.value = text;
  field.spellcheck = false;
  field.setAttribute("aria-label", label);
  const show = (next) => {
    const value8 = /^#[0-9a-fA-F]{8}$/.test(next);
    const hex = /^#[0-9a-fA-F]{6}$/.test(next) || value8;
    swatch.disabled = !hex;
    alpha.disabled = !hex;
    if (hex) swatch.value = next.slice(0, 7).toLowerCase();
    if (document.activeElement !== alpha) alpha.value = String(value8 ? alphaOf(next) : 1);
    if (document.activeElement !== field && field.value !== next) field.value = next;
  };
  swatch.addEventListener("input", () => {
    field.value = withAlpha(swatch.value, Number(alpha.value));
    commit(field.value);
  });
  alpha.addEventListener("input", () => {
    field.value = withAlpha(swatch.value, Number(alpha.value));
    commit(field.value);
  });
  field.addEventListener("change", () => {
    const value = field.value.trim();
    if (!isCssColor(value)) {
      showFieldError(field, "Use a CSS colour such as #38bdf8, rgb(56 189 248) or tomato");
      setPropsStatus(label + " is not a CSS colour; it was not applied", "bad");
      return;
    }
    showFieldError(field, null);
    show(value);
    commit(value);
  });
  wrap.appendChild(swatch);
  wrap.appendChild(alpha);
  wrap.appendChild(field);
  return { node: wrap, sync: show };
}

function stringControl(wrap, definition, value, commit, label) {
  const field = element(definition.multiline ? "textarea" : "input");
  field.setAttribute("aria-label", label);
  if (definition.multiline) {
    field.className = "prose";
    field.rows = typeof definition.rows === "number" ? definition.rows : 4;
  } else {
    field.type = "text";
  }
  field.value = String(value);
  if (typeof definition.maxLength === "number") field.maxLength = definition.maxLength;
  field.spellcheck = false;
  field.addEventListener("input", () => { commit(field.value); });
  const sync = (next) => {
    const text = next === undefined ? "" : String(next);
    if (document.activeElement !== field && field.value !== text) field.value = text;
  };
  wrap.appendChild(field);
  return { node: wrap, sync };
}

function arrayControl(definition, items, commit, label) {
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
      const editor = itemEditor(itemDefinition, item, (next) => {
        current[index] = next;
        commit(current.slice());
      });
      editor.setAttribute("aria-label", label + " item " + (index + 1));
      line.appendChild(editor);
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
  const sync = (next) => {
    if (!Array.isArray(next) || list.contains(document.activeElement)) return;
    current.splice(0, current.length, ...next);
    draw();
  };
  return { node: wrap, sync };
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

function jsonControl(wrap, value, commit, label) {
  const area = element("textarea");
  area.setAttribute("aria-label", label);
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
  const sync = (next) => {
    if (document.activeElement !== area) area.value = JSON.stringify(next === undefined ? null : next, null, 2);
  };
  wrap.appendChild(area);
  return { node: wrap, sync };
}
