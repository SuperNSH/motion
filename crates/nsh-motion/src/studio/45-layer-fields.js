function updateFontPicker() {
  const select = $("f-fontFamily");
  const key = app.fonts.join("\n");
  if (select.dataset.key === key) return;
  select.dataset.key = key;
  const previous = select.value;
  select.textContent = "";
  app.fonts.forEach((family) => {
    const option = element("option", "", family);
    option.value = family;
    select.appendChild(option);
  });
  if (app.fonts.includes(previous)) select.value = previous;
}

function invalidateAssets() { app.assets = undefined; }

function loadAssets() {
  if (app.assetsLoading) return;
  app.assetsLoading = true;
  fetch("/api/assets", { cache: "no-store" }).then((response) => (response.ok ? response.json() : null)).then((reply) => {
    app.assetsLoading = false;
    app.assets = reply && Array.isArray(reply.images) ? reply.images : null;
    renderAssetList();
  }, () => {
    app.assetsLoading = false;
    app.assets = null;
    renderAssetList();
  });
}

function prettyBytes(bytes) {
  if (!(bytes >= 0)) return "";
  if (bytes < 1024) return bytes + " B";
  if (bytes < 1024 * 1024) return Math.round(bytes / 1024) + " KB";
  return (bytes / (1024 * 1024)).toFixed(1) + " MB";
}

function missingImageSrc() {
  const layer = missingImageLayer();
  return layer ? layer.src : null;
}

function renderAssetList(current) {
  const box = $("f-src-list");
  const layer = primaryLayer();
  if (!layer || layer.kind !== "image") return;
  if (current === undefined) current = layer.src;
  const filter = ($("f-src-search").value || "").toLowerCase();
  const missing = !!current && missingImageSrc() === current;
  box.textContent = "";
  const line = $("f-src-current");
  line.textContent = current ? "Current: " + current + (missing ? " · no longer exists" : "") : "No file chosen";
  line.classList.toggle("bad", missing);
  if (!contractReady()) {
    box.appendChild(element("div", "asset-empty", "The image list needs a newer server."));
    return;
  }
  if (app.assets === undefined) {
    box.appendChild(element("div", "asset-empty", "Loading images…"));
    loadAssets();
    return;
  }
  if (app.assets === null) {
    box.appendChild(element("div", "asset-empty", "No images found. Add png, jpg, webp or gif files to the project, then Refresh."));
    return;
  }
  const list = app.assets.filter((image) => !filter || image.path.toLowerCase().includes(filter));
  if (missing && !list.some((image) => image.path === current) && (!filter || current.toLowerCase().includes(filter))) {
    const row = element("div", "asset-row missing");
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", "true");
    row.appendChild(element("span", "path", current));
    row.appendChild(element("span", "bytes", "no longer exists"));
    row.title = current + " is gone; pick another file";
    box.appendChild(row);
  }
  if (!list.length && !box.childElementCount) {
    box.appendChild(element("div", "asset-empty", filter ? "No image matches " + JSON.stringify(filter) : "No images found."));
    return;
  }
  list.forEach((image) => {
    const row = element("div", "asset-row");
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(image.path === current));
    row.appendChild(element("span", "path", image.path));
    row.appendChild(element("span", "bytes", prettyBytes(image.bytes)));
    row.title = "Use " + image.path;
    row.addEventListener("click", () => {
      studio.mutate("Image", (doc) => {
        const target = doc.layers.find((item) => item.id === layer.id);
        if (target) target.src = image.path;
      }, studio.beginGesture("prop-f-src"));
      renderAssetList(image.path);
    });
    box.appendChild(row);
  });
}

function parseHex(color) {
  const text = hex6(color).slice(1);
  return [parseInt(text.slice(0, 2), 16), parseInt(text.slice(2, 4), 16), parseInt(text.slice(4, 6), 16)];
}

function sampleGradient(gradient, at) {
  const stops = gradient.stops.slice().sort((a, b) => a.at - b.at);
  let a = stops[0];
  let b = stops[stops.length - 1];
  for (let i = 0; i < stops.length - 1; i++) {
    if (at >= stops[i].at && at <= stops[i + 1].at) {
      a = stops[i];
      b = stops[i + 1];
      break;
    }
  }
  const t = b.at === a.at ? 0 : (at - a.at) / (b.at - a.at);
  const ca = parseHex(a.color);
  const cb = parseHex(b.color);
  const rgb = ca.map((value, index) => Math.round(value + (cb[index] - value) * t));
  return "#" + rgb.map((value) => value.toString(16).padStart(2, "0")).join("");
}

function gradientCss(gradient) {
  const stops = gradient.stops.slice().sort((a, b) => a.at - b.at).map((stop) => stop.color + " " + Math.round(stop.at * 100) + "%").join(", ");
  return "linear-gradient(" + Math.round(gradient.angle) + "deg, " + stops + ")";
}

function clampStopAt(stops, index, value) {
  const previous = stops[index - 1];
  const next = stops[index + 1];
  if (!previous) return 0;
  if (!next) return 1;
  return clamp(value, previous.at + 0.01, next.at - 0.01);
}

function sortedStops(gradient) { return gradient.stops.slice().sort((a, b) => a.at - b.at); }

function gradientFill(id) {
  const layer = layerById(id);
  return layer && layer.fill && typeof layer.fill === "object" ? layer.fill : null;
}

const HEX_COLOR = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;

function syncGradientEditor() {
  const box = $("gradient-editor");
  const layer = primaryLayer();
  const gradient = layer ? gradientFill(layer.id) : null;
  if (!gradient) return;
  const stops = sortedStops(gradient);
  const active = document.activeElement;
  box.querySelector(".gradient-bar").style.background = gradientCss(gradient);
  const angle = $("f-gradientAngle");
  if (active !== angle) angle.value = String(Math.round(gradient.angle));
  box.querySelectorAll(".gradient-stop").forEach((row, index) => {
    const stop = stops[index];
    const swatch = row.querySelector('input[type="color"]');
    const [at, alpha] = row.querySelectorAll('input[type="range"]');
    const hex = row.querySelector("input.hex");
    if (active !== swatch) swatch.value = hex6(stop.color);
    if (active !== at) at.value = String(stop.at);
    if (active !== alpha) alpha.value = String(alphaOf(stop.color));
    if (active !== hex && hex.value !== stop.color) hex.value = stop.color;
    row.querySelector(".at").textContent = Math.round(stop.at * 100) + "%";
    row.querySelector("button").disabled = stops.length <= 2 || index === 0 || index === stops.length - 1;
  });
  box.querySelector(".gradient-add").disabled = stops.length >= 8;
}

function renderGradientEditor(layer, open) {
  const box = $("gradient-editor");
  const gradient = gradientFill(layer.id);
  if (!gradient) {
    box.hidden = true;
    box.textContent = "";
    box.dataset.structure = "";
    return;
  }
  if (open !== undefined) box.hidden = !open;
  if (box.hidden) return;
  const stops = sortedStops(gradient);
  const structure = layer.id + ":" + stops.length;
  if (box.dataset.structure === structure) {
    syncGradientEditor();
    return;
  }
  const keepAddFocus = box.querySelector(".gradient-add") === document.activeElement;
  box.dataset.structure = structure;
  box.textContent = "";
  const id = layer.id;
  const commit = (next, input) => {
    studio.mutate("Color", (doc) => {
      const target = doc.layers.find((item) => item.id === id);
      if (target) target.fill = next;
    }, input ? fieldKey(input, "gradient") : studio.beginGesture("gradient"));
  };
  const edit = (change, input) => {
    const fill = gradientFill(id);
    if (!fill) return;
    const changed = change(fill);
    if (changed) commit(Object.assign({}, fill, changed), input);
  };
  const bar = element("div", "gradient-bar");
  bar.title = "Click to add a colour stop here";
  bar.addEventListener("click", (event) => {
    const rect = bar.getBoundingClientRect();
    const at = clamp(Math.round(((event.clientX - rect.left) / rect.width) * 100) / 100, 0.01, 0.99);
    edit((fill) => {
      const stops = sortedStops(fill);
      if (stops.some((stop) => Math.abs(stop.at - at) < 0.01)) return null;
      return { stops: stops.concat([{ at, color: sampleGradient(fill, at) }]).sort((a, b) => a.at - b.at) };
    }, bar);
  });
  const angleRow = element("label", "f", "Angle");
  const angle = element("input");
  angle.id = "f-gradientAngle";
  angle.type = "number";
  angle.min = "0";
  angle.max = "360";
  angle.step = "1";
  bindNumberInput(angle, NUMBER_FIELDS.gradientAngle, (target, value) => { target.fill = Object.assign({}, target.fill, { angle: value }); }, "gradient-angle");
  angleRow.appendChild(angle);
  box.append(bar, angleRow);
  stops.forEach((stop, index) => {
    const row = element("div", "gradient-stop");
    const stopColor = (color, input) => edit((fill) => {
      const stops = sortedStops(fill);
      const next = stops.slice();
      next[index] = Object.assign({}, stops[index], { color });
      return { stops: next };
    }, input);
    const swatch = element("input");
    swatch.type = "color";
    swatch.title = "Stop colour";
    swatch.setAttribute("aria-label", "Stop colour");
    swatch.addEventListener("input", () => stopColor(swatch.value, swatch));
    swatch.addEventListener("change", () => { delete swatch.dataset.key; });
    const at = element("input");
    at.type = "range";
    at.min = "0";
    at.max = "1";
    at.step = "0.01";
    at.title = "Stop position";
    at.setAttribute("aria-label", "Stop position");
    at.addEventListener("input", () => edit((fill) => {
      const stops = sortedStops(fill);
      const value = Math.round(clampStopAt(stops, index, Number(at.value)) * 100) / 100;
      if (value === stops[index].at) return null;
      const next = stops.slice();
      next[index] = Object.assign({}, stops[index], { at: value });
      return { stops: next };
    }, at));
    at.addEventListener("change", () => {
      delete at.dataset.key;
      const fill = gradientFill(id);
      const stop = fill && sortedStops(fill)[index];
      if (stop) at.value = String(stop.at);
    });
    const label = element("span", "at");
    const alpha = element("input");
    alpha.type = "range";
    alpha.min = "0";
    alpha.max = "1";
    alpha.step = "0.01";
    alpha.title = "Stop alpha";
    alpha.setAttribute("aria-label", "Stop alpha");
    alpha.addEventListener("input", () => {
      const fill = gradientFill(id);
      const stop = fill && sortedStops(fill)[index];
      if (stop) stopColor(withAlpha(stop.color, Number(alpha.value)), alpha);
    });
    alpha.addEventListener("change", () => { delete alpha.dataset.key; });
    const hex = element("input");
    hex.type = "text";
    hex.className = "hex";
    hex.spellcheck = false;
    hex.setAttribute("aria-label", "Stop colour as #RRGGBBAA");
    hex.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        hex.blur();
      }
    });
    hex.addEventListener("change", () => {
      const value = hex.value.trim().toLowerCase();
      if (!HEX_COLOR.test(value)) {
        hex.classList.add("invalid");
        setStatus(JSON.stringify(hex.value.trim()) + " is not a #RRGGBB or #RRGGBBAA colour; the stop was not changed", "bad");
        return;
      }
      hex.classList.remove("invalid");
      stopColor(value, hex);
      hex.value = value;
      delete hex.dataset.key;
    });
    const remove = iconButton("btn icon", "close", "Remove this stop");
    remove.addEventListener("click", () => edit((fill) => ({ stops: sortedStops(fill).filter((_, i) => i !== index) }), remove));
    row.append(swatch, at, label, alpha, hex, remove);
    box.appendChild(row);
  });
  const add = button("btn mini gradient-add", "Add stop", "Add a colour stop in the middle of the gradient");
  add.addEventListener("click", () => edit((fill) => {
    const stops = sortedStops(fill);
    let at = 0.5;
    for (let attempt = 0; attempt < 10 && stops.some((stop) => Math.abs(stop.at - at) < 0.02); attempt++) at = Math.round((at + 0.07) * 100) / 100;
    return { stops: stops.concat([{ at, color: sampleGradient(fill, at) }]).sort((a, b) => a.at - b.at) };
  }, add));
  box.appendChild(add);
  syncGradientEditor();
  if (keepAddFocus) add.focus();
}

function keyframeFrameNote(layer, typed, settled, previous, next) {
  if (typed === settled) return "";
  const last = layer.from + layer.duration - 1;
  const previousFrame = previous ? layer.from + previous.frame : null;
  const nextFrame = next ? layer.from + next.frame : null;
  if (typed > last && !(nextFrame && nextFrame <= last)) return "Frame " + typed + " is beyond " + layer.name + " (ends at " + last + "); set to " + last;
  if (typed < layer.from && !(previousFrame && previousFrame >= layer.from)) return "Frame " + typed + " is before " + layer.name + " (starts at " + layer.from + "); set to " + layer.from;
  const blocker = typed > settled ? nextFrame : previousFrame;
  return "Frame " + typed + " would pass the keyframe at " + blocker + "; set to " + settled;
}

function renderKfTables(layer) {
  const box = $("kf-tables");
  const animated = ANIMATED_PROPS.filter((prop) => layer.keyframes && layer.keyframes[prop] && layer.keyframes[prop].length);
  $("f-keyframes-section").hidden = !animated.length;
  if (!animated.length) {
    box.textContent = "";
    box.dataset.key = "";
    box.dataset.structure = "";
    return;
  }
  const structure = layer.id + ":" + animated.map((prop) => prop + layer.keyframes[prop].length).join(",");
  const key = structure + "|" + JSON.stringify(layer.keyframes) + "|" + layer.from + "|" + (activeDiamond ? activeDiamond.prop + ":" + activeDiamond.frame : "") + "|" + app.frame;
  if (box.dataset.key === key) return;
  const focus = document.activeElement;
  if (box.dataset.structure === structure && isTextEntry(focus) && box.contains(focus)) {
    syncKfRows(layer, focus);
    return;
  }
  box.dataset.key = key;
  box.dataset.structure = structure;
  box.textContent = "";
  const tools = element("div", "row");
  const prev = button("btn mini", "‹ Previous keyframe", "Previous keyframe of this layer (Alt+Shift+Left)");
  const next = button("btn mini", "Next keyframe ›", "Next keyframe of this layer (Alt+Shift+Right)");
  prev.addEventListener("click", () => stepKeyframe(-1));
  next.addEventListener("click", () => stepKeyframe(1));
  tools.append(prev, next);
  box.appendChild(tools);
  animated.forEach((prop) => {
    const kfs = layer.keyframes[prop];
    const table = element("div", "kf-table");
    table.dataset.prop = prop;
    const head = element("span", "kf-prop");
    head.style.setProperty("--c", KEYFRAME_COLORS[prop]);
    head.appendChild(element("i"));
    head.appendChild(document.createTextNode(prop));
    table.appendChild(head);
    ["frame", "value", "easing", ""].forEach((label) => table.appendChild(element("span", "kf-head", label)));
    kfs.forEach((kf, index) => {
      const active = isActiveDiamond(layer.id, prop, index);
      const frame = element("input");
      frame.type = "number";
      frame.min = "0";
      frame.max = String(Math.max(0, duration() - 1));
      frame.value = String(layer.from + kf.frame);
      frame.title = "Frame (absolute)";
      frame.dataset.row = String(index);
      frame.dataset.field = "frame";
      if (active) frame.classList.add("selected");
      const activate = () => {
        if (!isActiveDiamond(layer.id, prop, index)) setActiveDiamond({ id: layer.id, prop, frame: kf.frame });
      };
      frame.addEventListener("focus", activate);
      frame.addEventListener("change", () => {
        const typed = Number(frame.value);
        if (!frame.value.trim() || !Number.isFinite(typed)) {
          frame.value = String(layer.from + kf.frame);
          return;
        }
        const rel = clamp(Math.round(typed) - layer.from, kfs[index - 1] ? kfs[index - 1].frame + 1 : 0, kfs[index + 1] ? kfs[index + 1].frame - 1 : layer.duration - 1);
        frame.value = String(layer.from + rel);
        const note = keyframeFrameNote(layer, Math.round(typed), layer.from + rel, kfs[index - 1], kfs[index + 1]);
        if (note) setStatus(note, "");
        studio.mutate("Keyframe", (doc) => {
          const target = doc.layers.find((item) => item.id === layer.id);
          if (target) target.keyframes[prop][index].frame = rel;
        }, studio.beginGesture("kf-frame"));
        if (isActiveDiamond(layer.id, prop, index)) setActiveDiamond({ id: layer.id, prop, frame: rel });
        pause();
        seek(layer.from + rel);
      });
      const value = element("input");
      value.type = "number";
      value.step = "any";
      value.value = String(Math.round(kf.value * 100) / 100);
      value.dataset.row = String(index);
      value.dataset.field = "value";
      if (active) value.classList.add("selected");
      value.addEventListener("focus", activate);
      value.addEventListener("change", () => {
        const next = Number(value.value);
        if (!value.value.trim() || !Number.isFinite(next)) {
          value.value = String(Math.round(kf.value * 100) / 100);
          return;
        }
        studio.mutate("Keyframe", (doc) => {
          const target = doc.layers.find((item) => item.id === layer.id);
          if (target) target.keyframes[prop][index].value = next;
        }, studio.beginGesture("kf-value"));
      });
      const easing = element("select");
      EASINGS.forEach((name) => {
        const option = element("option", "", name);
        option.value = name;
        easing.appendChild(option);
      });
      easing.value = kf.easing || "linear";
      easing.title = "Easing into the next keyframe";
      easing.dataset.row = String(index);
      easing.dataset.field = "easing";
      if (active) easing.classList.add("selected");
      easing.addEventListener("focus", activate);
      easing.addEventListener("change", () => {
        studio.mutate("Keyframe", (doc) => {
          const target = doc.layers.find((item) => item.id === layer.id);
          if (target) target.keyframes[prop][index].easing = easing.value;
        }, studio.beginGesture("kf-easing"));
      });
      const remove = iconButton("btn icon", "close", "Remove this keyframe");
      remove.addEventListener("click", () => deleteKeyframe({ id: layer.id, prop, frame: kf.frame }));
      table.append(frame, value, easing, remove);
    });
    const add = button("btn mini kf-add", "+ Keyframe at the playhead", "Add a " + prop + " keyframe at the playhead");
    add.addEventListener("click", () => {
      const rel = app.frame - layer.from;
      if (kfs.some((kf) => kf.frame === rel)) {
        setStatus("There is already a " + prop + " keyframe at the playhead", "");
        return;
      }
      toggleKeyframe(layer.id, prop, false);
    });
    table.appendChild(add);
    box.appendChild(table);
  });
}

function syncKfRows(layer, focus) {
  $("kf-tables").querySelectorAll(".kf-table").forEach((table) => {
    const prop = table.dataset.prop;
    table.querySelectorAll("[data-row]").forEach((node) => {
      const index = Number(node.dataset.row);
      const kf = layer.keyframes[prop][index];
      node.classList.toggle("selected", isActiveDiamond(layer.id, prop, index));
      if (node === focus || !kf) return;
      if (node.dataset.field === "frame") node.value = String(layer.from + kf.frame);
      else if (node.dataset.field === "value") node.value = String(Math.round(kf.value * 100) / 100);
      else node.value = kf.easing || "linear";
    });
  });
}

function setupLayerFields() {
  $("f-src-search").addEventListener("input", () => renderAssetList());
  $("f-src-refresh").addEventListener("click", () => {
    app.assets = undefined;
    app.assetsLoading = false;
    renderAssetList();
  });
  $("f-src-choose").addEventListener("click", () => setSrcPickerOpen($("f-src-picker").hidden));
}

function setSrcPickerOpen(open) {
  $("f-src-picker").hidden = !open;
  $("f-src-choose").textContent = open ? "Hide" : "Choose…";
  $("f-src-choose").setAttribute("aria-expanded", String(open));
  if (open) $("f-src-picker").scrollIntoView({ block: "nearest" });
}

function openMenu(anchor, items) {
  const menu = $("menu");
  menu.textContent = "";
  items.forEach((item) => {
    if (item.separator) {
      menu.appendChild(element("hr"));
      return;
    }
    if (item.title) {
      menu.appendChild(element("div", "menu-title", item.title));
      return;
    }
    const node = button("", item.label, item.title || "");
    node.setAttribute("role", "menuitem");
    if (item.checked !== undefined) {
      const check = element("span", "check");
      if (item.checked) check.appendChild(svgIcon("check", 12));
      node.prepend(check);
    }
    if (item.hint) node.appendChild(element("span", "hint", item.hint));
    if (item.danger) node.classList.add("danger");
    node.disabled = !!item.disabled;
    node.addEventListener("click", () => {
      closeMenu();
      if (item.action) item.action();
    });
    menu.appendChild(node);
  });
  menu.hidden = false;
  const rect = anchor && anchor.getBoundingClientRect ? anchor.getBoundingClientRect() : anchor || { x: 8, y: 8 };
  const x = rect.left !== undefined ? rect.left : rect.x;
  const y = rect.top !== undefined ? rect.top : rect.y;
  let left = clamp(x, 8, window.innerWidth - menu.offsetWidth - 8);
  let top = rect.bottom !== undefined ? rect.bottom + 4 : y;
  if (top + menu.offsetHeight > window.innerHeight - 8) top = Math.max(8, (rect.top !== undefined ? rect.top : y) - menu.offsetHeight - 4);
  if (anchor && anchor.getBoundingClientRect && anchor.classList && anchor.classList.contains("caret")) left = clamp(rect.right - menu.offsetWidth, 8, window.innerWidth - menu.offsetWidth - 8);
  menu.style.left = left + "px";
  menu.style.top = top + "px";
  const first = menu.querySelector("button:not(:disabled)");
  if (first) first.focus();
}

function closeMenu() {
  const menu = $("menu");
  if (menu.contains(document.activeElement)) document.activeElement.blur();
  menu.hidden = true;
}

function menuKey(base) {
  const nodes = Array.from($("menu").querySelectorAll("button:not(:disabled)"));
  const index = nodes.indexOf(document.activeElement);
  if (base === "ArrowDown" || base === "ArrowUp") {
    if (nodes.length) nodes[clamp(index + (base === "ArrowDown" ? 1 : -1), 0, nodes.length - 1)].focus();
    return;
  }
  if ((base === "Enter" || base === "Space") && index >= 0) nodes[index].click();
}

let confirmResolve = null;

function confirmDialog(title, message, okLabel) {
  $("confirm-title").textContent = title;
  $("confirm-message").textContent = message;
  $("confirm-ok").textContent = okLabel || "OK";
  $("confirm-dialog").hidden = false;
  $("confirm-ok").focus();
  return new Promise((resolve) => { confirmResolve = resolve; });
}

function settleConfirm(ok) {
  const dialog = $("confirm-dialog");
  if (dialog.hidden) return;
  dialog.hidden = true;
  if (dialog.contains(document.activeElement)) {
    if ($("render-dialog").hidden) document.activeElement.blur();
    else $("render-output").focus();
  }
  const resolve = confirmResolve;
  confirmResolve = null;
  if (resolve) resolve(ok);
}

function setupMenus() {
  closeOnOutsidePointerdown(() => $("menu"), (target) => target.closest("#menu"), closeMenu);
  $("confirm-ok").addEventListener("click", () => settleConfirm(true));
  $("confirm-cancel").addEventListener("click", () => settleConfirm(false));
  $("confirm-dialog").addEventListener("click", (event) => {
    if (event.target === $("confirm-dialog")) settleConfirm(false);
  });
}
