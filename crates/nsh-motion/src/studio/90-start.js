function setupTools() {
  [["select", "select"], ["text", "text"], ["shape", "shape"], ["hand", "hand"], ["razor", "razor"]].forEach(([tool, iconName]) => {
    const node = $("tool-" + tool);
    node.prepend(svgIcon(iconName));
    node.addEventListener("click", () => setTool(tool));
  });
  $("add-text").addEventListener("click", () => {
    const layer = addLayer("text", null, null, true);
    if (layer) openInlineEditor(layer.id);
  });
  $("add-text-menu").addEventListener("click", (event) => {
    event.stopPropagation();
    openMenu($("add-text-menu"), presetMenuItems("text"));
  });
  $("add-shape").addEventListener("click", () => addLayer("shape", null));
  $("add-shape-menu").addEventListener("click", (event) => {
    event.stopPropagation();
    openMenu($("add-shape-menu"), presetMenuItems("shape"));
  });
  $("add-badge").addEventListener("click", () => {
    const layer = addLayer("badge", null, null, true);
    if (layer) openInlineEditor(layer.id);
  });
  $("add-image").addEventListener("click", addImageLayer);
  $("topbar-more").addEventListener("click", (event) => {
    event.stopPropagation();
    openMenu($("topbar-more"), [
      { label: "Save", hint: hintFor(MOD + "+S"), action: saveEdits },
      { label: "Copy TSX", action: copyTsx }
    ]);
  });
  $("add-text").prepend(svgIcon("text"));
  $("add-shape").prepend(svgIcon("shape"));
  $("add-badge").prepend(svgIcon("badge"));
  $("add-image").prepend(svgIcon("image"));
  $("copy-tsx").prepend(svgIcon("copy"));
  $("undo").prepend(svgIcon("undo"));
  $("redo").prepend(svgIcon("redo"));
  $("undo").addEventListener("click", undoEdits);
  $("redo").addEventListener("click", redoEdits);
  $("grid").prepend(svgIcon("grid"));
  $("grid").addEventListener("click", toggleSnap);
  $("snap-menu").addEventListener("click", (event) => {
    event.stopPropagation();
    const options = snapOptions();
    const item = (key, label) => ({ label, checked: options[key], action: () => { setSnapOption(key, !options[key]); setStatus("Snap: " + label + " " + (options[key] ? "off" : "on"), ""); } });
    openMenu($("snap-menu"), [item("grid", "Pixel grid"), item("edges", "Canvas edges"), item("centers", "Canvas centre"), item("siblings", "Other layers")]);
  });
  $("safe").prepend(svgIcon("safe"));
  $("safe").addEventListener("click", toggleGuides);
  $("save-edits").prepend(svgIcon("check"));
  $("save-edits").addEventListener("click", saveEdits);
  $("copy-tsx").addEventListener("click", copyTsx);
  $("export-mp4").addEventListener("click", exportVideo);
  $("qa-run").addEventListener("click", () => runCheck());
  $("qa-cancel").addEventListener("click", cancelCheck);
  $("render-open").addEventListener("click", () => openRender());
}

function toggleGuides() {
  app.guides = !app.guides;
  storeFlag("studio.safe", app.guides);
  updateZoomButtons();
}

function setupControls() {
  const zoomButtons = document.querySelectorAll("[data-zoom]");
  for (let z = 0; z < zoomButtons.length; z++) {
    zoomButtons[z].addEventListener("click", (event) => {
      const value = event.currentTarget.getAttribute("data-zoom");
      setZoom(value === "fit" ? "fit" : ZOOM_LEVELS[value]);
    });
  }
  $("zoom-readout").addEventListener("click", () => setZoom("fit"));
  $("checker").addEventListener("click", () => { app.checker = !app.checker; updateZoomButtons(); });
  $("safe-areas").addEventListener("click", toggleGuides);
  $("checker").prepend(svgIcon("safe"));
  $("safe-areas").prepend(svgIcon("safe"));
  $("show-grid").prepend(svgIcon("grid"));
  $("show-grid").addEventListener("click", toggleGrid);
  $("grid-menu").addEventListener("click", (event) => {
    event.stopPropagation();
    openMenu($("grid-menu"), GRID_SIZES.map((size) => ({ label: size + " px", checked: app.gridSize === size, action: () => { app.gridSize = size; storeValue("studio.grid-size", size); layoutCanvas(); } })));
  });
  $("pick").prepend(svgIcon("select"));
  $("fullscreen").prepend(svgIcon("fullscreen"));
  $("start").addEventListener("click", () => { pause(); seek(0); });
  $("prev").addEventListener("click", () => step(-1));
  $("play").addEventListener("click", togglePlay);
  $("next").addEventListener("click", () => step(1));
  $("end").addEventListener("click", toEnd);
  $("loop").addEventListener("click", toggleLoop);
  $("mark-in").addEventListener("click", markIn);
  $("mark-out").addEventListener("click", markOut);
  $("clear-marks").addEventListener("click", clearMarks);
  $("timecode").addEventListener("click", () => {
    app.timecodeMode = app.timecodeMode === "tc" ? "ms" : app.timecodeMode === "ms" ? "frames" : "tc";
    storeValue("studio.timecode", app.timecodeMode);
    updateReadout();
  });
  $("fs-prev").addEventListener("click", () => step(-1));
  $("fs-next").addEventListener("click", () => step(1));
  $("fs-play").addEventListener("click", togglePlay);
  $("fs-exit").addEventListener("click", toggleFullscreen);
  const rates = document.querySelectorAll("[data-rate]");
  for (let r = 0; r < rates.length; r++) {
    rates[r].addEventListener("click", (event) => {
      setRate(Number(event.currentTarget.getAttribute("data-rate")));
    });
  }
  $("mute").addEventListener("click", toggleMute);
  $("volume").addEventListener("input", (event) => setVolume(Number(event.currentTarget.value)));
  $("tl-in").addEventListener("click", () => zoomTimeline(ZOOM_STEP));
  $("tl-out").addEventListener("click", () => zoomTimeline(1 / ZOOM_STEP));
  $("tl-fit").addEventListener("click", fitTimeline);
  $("tl-film").addEventListener("click", toggleFilmstrip);
  $("composition").addEventListener("change", (event) => {
    pause();
    closeInlineEditor(true);
    closeTransitionPopover();
    detachEdits();
    app.epoch++;
    app.selected = event.currentTarget.value;
    app.pan = { x: 0, y: 0 };
    app.timelineKey = null;
    app.tracks = [];
    app.frame = clampFrame(app.frame, duration());
    app.hideLayer = null;
    resetLayers();
    setActiveDiamond(null);
    closeMenu();
    selectStudio([], null);
    app.defaults = schemaDefaults(app.compositions.find((item) => item.id === app.selected));
    app.formKey = null;
    app.dockPinned = false;
    syncValues();
    syncFormWithState();
    loadEdits();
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
  $("render").addEventListener("click", () => {
    const text = renderCommand();
    copyText(text, (ok) => setStatus(ok ? "Render command copied" : "Could not copy: " + text, ok ? "ok" : "bad"));
  });
  $("copy-json").addEventListener("click", () => {
    copyText(JSON.stringify(app.values, null, 2), (ok) => setStatus(ok ? "Props copied as JSON" : "Could not copy the props", ok ? "ok" : "bad"));
  });
  $("save-props").addEventListener("click", saveProps);
  $("props-search").addEventListener("input", applyPropsSearch);
  $("reset").addEventListener("click", () => {
    confirmDialog("Reset every prop?", "All props go back to their defaults. This cannot be undone.", "Reset").then((ok) => {
      if (!ok) return;
      app.values = copyObject(app.defaults);
      app.serverProps = {};
      syncFormWithState();
      app.pendingProps = copyObject(app.values);
      setPropsStatus("Applying", "");
      clearTimeout(app.propsTimer);
      app.propsTimer = setTimeout(postProps, PROPS_DEBOUNCE_MS);
    });
  });
  $("reset-theme").addEventListener("click", () => {
    const paths = JSON.parse($("reset-theme").dataset.paths || "[]");
    paths.forEach((path) => {
      let fallback = app.defaults;
      path.forEach((key) => { fallback = fallback && typeof fallback === "object" ? fallback[key] : undefined; });
      if (fallback !== undefined) setAt(path, copyObject(fallback));
    });
    syncFormWithState();
    setStatus("Theme reset to defaults", "ok");
  });
  $("render-close").addEventListener("click", closeRender);
  $("render-start").addEventListener("click", () => startRender(false));
  $("render-cancel").addEventListener("click", () => {
    fetch("/api/render/cancel", { method: "POST", headers: JSON_HEADERS, cache: "no-store" }).then(pollRender, pollRender);
  });
  $("render-codec").addEventListener("change", () => {
    $("render-output").value = withExtension($("render-output").value.trim() || "out/render", RENDER_EXTENSIONS[$("render-codec").value]);
    syncRenderCodec();
    resetRenderStatus();
  });
  $("render-size").addEventListener("change", () => {
    $("render-custom").hidden = $("render-size").value !== "custom";
    syncRenderSizeLabel();
  });
  ["width", "height"].forEach((side) => {
    const input = $("render-" + side);
    input.addEventListener("input", () => {
      deriveRenderSize(side);
      syncRenderSizeLabel();
    });
    input.addEventListener("change", () => {
      const value = Number(input.value);
      if (value > 0) input.value = String(Math.round(value));
      syncRenderSizeLabel();
    });
  });
  $("render-output").addEventListener("input", () => {
    const status = app.renderStatus;
    if (!status || status.output !== $("render-output").value.trim()) resetRenderStatus();
    updateRenderFolder();
  });
  $("render-form").addEventListener("submit", (event) => {
    event.preventDefault();
    startRender(false);
  });
  $("render-dialog").addEventListener("click", (event) => {
    if (event.target === $("render-dialog")) closeRender();
  });
  $("fullscreen").addEventListener("click", toggleFullscreen);
  document.addEventListener("fullscreenchange", () => {
    $("fullscreen").title = document.fullscreenElement ? "Exit full screen (F or Esc)" : "Full screen (F)";
    $("fullscreen").setAttribute("aria-label", document.fullscreenElement ? "Exit full screen" : "Full screen");
    if (!document.fullscreenElement) $("fs-transport").classList.remove("show");
    layoutCanvas();
  });
  let fsTimer = null;
  $("viewport").addEventListener("mousemove", () => {
    if (!document.fullscreenElement) return;
    $("fs-transport").classList.add("show");
    clearTimeout(fsTimer);
    fsTimer = setTimeout(() => $("fs-transport").classList.remove("show"), 2500);
  });
  $("help").addEventListener("click", toggleHelp);
  $("help-close").addEventListener("click", toggleHelp);
  $("help-dialog").addEventListener("click", (event) => {
    if (event.target === $("help-dialog")) toggleHelp();
  });
  $("props-form").addEventListener("submit", (event) => event.preventDefault());
  $("status").addEventListener("click", () => { if (app.stickyStatus) clearStickyStatus(); });
  document.addEventListener("click", (event) => {
    if (event.detail === 0) return;
    const button = event.target.closest("BUTTON");
    if (button) button.blur();
  });
  ["edit", "props", "layers", "qa"].forEach((tab) => {
    $("tab-" + tab).addEventListener("click", () => setTab(tab));
  });
  $("tab-console").addEventListener("click", () => setTab("console"));
  $("console-filter").addEventListener("input", (event) => {
    app.consoleFilter = event.currentTarget.value;
    app.consoleKey = null;
    renderConsole();
  });
  $("console-copy").addEventListener("click", () => copyText($("console").textContent, (ok) => setStatus(ok ? "Console copied" : "Could not copy the console", ok ? "ok" : "bad")));
  $("console-clear").addEventListener("click", () => {
    app.consoleCleared = app.console.length;
    app.clientConsole = [];
    app.consoleKey = null;
    renderConsole();
  });
  ["qa-every", "qa-safe", "qa-caption", "qa-live"].forEach((id) => {
    $(id).addEventListener("change", () => {
      if (id === "qa-live" && !$("qa-live").checked) return;
      if (check.pair === null) return;
      if (checkBusy()) {
        check.rerun = true;
        return;
      }
      runCheck();
    });
  });
  $("qa-severity").addEventListener("change", renderFindings);
  $("qa-category").addEventListener("change", renderFindings);
  $("qa-copy").addEventListener("click", copyFindings);
  $("qa-options-toggle").addEventListener("click", () => {
    qaOptions.expanded = !qaOptions.expanded;
    storeFlag("studio.qa-options", qaOptions.expanded);
    syncQaCompact();
  });
  ["studio", "history", "tree"].forEach((name) => {
    const head = $(name + "-head");
    const body = name === "history" ? $("history-list") : $(name + "-body");
    const apply = (collapsed) => {
      head.classList.toggle("collapsed", collapsed);
      body.hidden = collapsed;
    };
    apply(storedFlag("studio.collapsed." + name, false));
    const toggle = () => {
      const collapsed = !head.classList.contains("collapsed");
      apply(collapsed);
      storeFlag("studio.collapsed." + name, collapsed);
    };
    head.addEventListener("click", (event) => {
      if (event.target.closest(".btn")) return;
      toggle();
    });
    head.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        event.stopPropagation();
        toggle();
      }
    });
  });
  $("pick").addEventListener("click", () => setPicking(!app.picking));
  $("audio").addEventListener("error", () => {
    app.soundOk = false;
    updateTransport();
  });
  window.addEventListener("beforeunload", (event) => {
    if (!studio.state || !studio.state.dirty) return;
    event.preventDefault();
    event.returnValue = "";
  });
}

function setupDock() {
  const splitter = $("dock-splitter");
  const resize = (by) => {
    app.dockPinned = true;
    app.dockHeight = Math.round(clamp(timelineHeight() + by, 120, window.innerHeight - 240));
    document.documentElement.style.setProperty("--dock", app.dockHeight + "px");
    storeValue("studio.dock", app.dockHeight);
    applyDockHeight();
    layoutCanvas();
  };
  splitter.addEventListener("keydown", (event) => {
    if (!/^Arrow(Up|Down|Left|Right)$/.test(event.key) && event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") splitter.blur();
    else if (event.key === "ArrowUp") resize(event.shiftKey ? 40 : 10);
    else if (event.key === "ArrowDown") resize(event.shiftKey ? -40 : -10);
  });
  splitter.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    const startY = event.clientY;
    const startHeight = timelineHeight();
    splitter.setPointerCapture(event.pointerId);
    splitter.classList.add("dragging");
    const wasPinned = app.dockPinned;
    let moved = false;
    const move = (e) => {
      moved = true;
      app.dockPinned = true;
      app.dockHeight = Math.round(clamp(startHeight + (startY - e.clientY), 120, window.innerHeight - 240));
      document.documentElement.style.setProperty("--dock", app.dockHeight + "px");
    };
    const up = () => {
      if (!moved) app.dockPinned = wasPinned;
      splitter.classList.remove("dragging");
      storeValue("studio.dock", app.dockHeight);
      splitter.removeEventListener("pointermove", move);
      splitter.removeEventListener("pointerup", up);
      splitter.removeEventListener("pointercancel", up);
      applyDockHeight();
      layoutCanvas();
    };
    splitter.addEventListener("pointermove", move);
    splitter.addEventListener("pointerup", up);
    splitter.addEventListener("pointercancel", up);
  });
}

function timelineHeight() {
  return $("timeline").getBoundingClientRect().height;
}

function timelineContentHeight() {
  const tl = $("tl");
  const scroll = $("tl-scroll");
  let height = $("timeline").querySelector(".tl-tools").offsetHeight;
  tl.querySelectorAll(".tl-ruler, .tl-row").forEach((node) => { height += node.offsetHeight; });
  if (tl.offsetWidth > scroll.clientWidth) height += scroll.offsetHeight - scroll.clientHeight;
  return height;
}

function applyDockHeight() {
  const fallback = app.tracks.length ? "clamp(200px, 34vh, 340px)" : "clamp(150px, 26vh, 260px)";
  const wanted = app.dockHeight ? app.dockHeight + "px" : fallback;
  const pinned = app.dockPinned && app.dockHeight !== null;
  document.documentElement.style.setProperty("--dock", pinned ? wanted : "min(" + wanted + ", max(120px, " + timelineContentHeight() + "px))");
  const splitter = $("dock-splitter");
  splitter.setAttribute("aria-valuemax", String(Math.max(120, window.innerHeight - 240)));
  splitter.setAttribute("aria-valuenow", String(Math.round(timelineHeight())));
}

function start() {
  readUrl();
  app.snap = storedFlag("studio.snap", storedFlag("studio.grid", true));
  app.grid = storedFlag("studio.show-grid", false);
  app.gridSize = Number(storedValue("studio.grid-size", 24)) || 24;
  app.guides = storedFlag("studio.safe", false);
  app.tsxCollapsed = storedFlag("studio.tsx-collapsed", false);
  const dock = Number(storedValue("studio.dock", 0));
  app.dockHeight = dock >= 120 ? dock : null;
  app.dockPinned = false;
  app.timecodeMode = storedValue("studio.timecode", "tc");
  $("edit-shortcuts").textContent = "T adds text · R adds a shape · " + MOD + "+E exports";
  if (performance.setResourceTimingBufferSize) performance.setResourceTimingBufferSize(20000);
  applyDockHeight();
  setupTools();
  setupControls();
  setupDock();
  setupEditForm();
  setupLayerFields();
  setupMenus();
  setupStudioLayers();
  setupTransitionPopover();
  setupKfPopover();
  setupInlineEditor();
  setupTimeline();
  setupPreview();
  if (window.ResizeObserver) new ResizeObserver(syncQaCompact).observe(document.querySelector("#panel-qa .qa-check"));
  updateTransport();
  updateZoomButtons();
  setTool("select");
  setConsoleOpen(storedFlag("studio.console", false));
  document.addEventListener("keydown", onKey);
  document.addEventListener("keyup", onKeyUp);
  window.addEventListener("blur", () => {
    app.spaceHeld = false;
    app.spaceArmed = false;
    $("viewport").classList.remove("space");
  });
  setInterval(() => {
    if (document.hidden) return;
    refreshState();
    pollStudioError();
  }, STATE_POLL_MS);
  refreshState().then(connect, connect);
  loadEdits();
  pollCheck();
}

start();
