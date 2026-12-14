function setupTools() {
  [["select", "select"], ["text", "text"], ["shape", "shape"], ["hand", "hand"], ["razor", "razor"]].forEach(([tool, iconName]) => {
    const node = $("tool-" + tool);
    node.prepend(svgIcon(iconName));
    node.addEventListener("click", () => setTool(tool));
  });
  $("add-text").addEventListener("click", () => {
    const layer = addLayer("text", null);
    if (layer) openInlineEditor(layer.id);
  });
  $("add-shape").addEventListener("click", () => addLayer("shape", null));
  $("add-badge").addEventListener("click", () => {
    const layer = addLayer("badge", null);
    if (layer) openInlineEditor(layer.id);
  });
  $("undo").prepend(svgIcon("undo"));
  $("redo").prepend(svgIcon("redo"));
  $("undo").addEventListener("click", undoEdits);
  $("redo").addEventListener("click", redoEdits);
  $("grid").prepend(svgIcon("grid"));
  $("grid").addEventListener("click", () => {
    app.snap = !app.snap;
    storeFlag("studio.grid", app.snap);
    updateZoomButtons();
  });
  $("safe").prepend(svgIcon("safe"));
  $("safe").addEventListener("click", () => {
    app.guides = !app.guides;
    storeFlag("studio.safe", app.guides);
    updateZoomButtons();
  });
  $("save-edits").prepend(svgIcon("check"));
  $("save-edits").addEventListener("click", saveEdits);
  $("copy-tsx").addEventListener("click", copyTsx);
  $("export-mp4").addEventListener("click", exportVideo);
  $("qa-run").addEventListener("click", () => runCheck());
  $("render-open").addEventListener("click", () => openRender());
}

function setupControls() {
  const zoomButtons = document.querySelectorAll("[data-zoom]");
  for (let z = 0; z < zoomButtons.length; z++) {
    zoomButtons[z].addEventListener("click", (event) => {
      const value = event.currentTarget.getAttribute("data-zoom");
      setZoom(value === "fit" ? "fit" : ZOOM_LEVELS[value]);
    });
  }
  $("checker").addEventListener("click", () => { app.checker = !app.checker; updateZoomButtons(); });
  $("start").addEventListener("click", () => { pause(); seek(0); });
  $("prev").addEventListener("click", () => step(-1));
  $("play").addEventListener("click", togglePlay);
  $("next").addEventListener("click", () => step(1));
  $("end").addEventListener("click", toEnd);
  $("loop").addEventListener("click", toggleLoop);
  $("mark-in").addEventListener("click", markIn);
  $("mark-out").addEventListener("click", markOut);
  $("clear-marks").addEventListener("click", clearMarks);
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
    app.epoch++;
    app.selected = event.currentTarget.value;
    app.pan = { x: 0, y: 0 };
    app.timelineKey = null;
    app.tracks = [];
    app.frame = clampFrame(app.frame, duration());
    resetLayers();
    selectStudio([], null);
    closeInlineEditor(true);
    app.defaults = schemaDefaults(app.compositions.find((item) => item.id === app.selected));
    app.formKey = null;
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
  $("render-close").addEventListener("click", closeRender);
  $("render-start").addEventListener("click", startRender);
  $("render-cancel").addEventListener("click", () => {
    fetch("/api/render/cancel", { method: "POST", headers: JSON_HEADERS, cache: "no-store" }).then(pollRender, pollRender);
  });
  $("render-codec").addEventListener("change", () => {
    $("render-output").value = withExtension($("render-output").value.trim() || "out/render", RENDER_EXTENSIONS[$("render-codec").value]);
  });
  $("render-form").addEventListener("submit", (event) => {
    event.preventDefault();
    startRender();
  });
  $("render-dialog").addEventListener("click", (event) => {
    if (event.target === $("render-dialog")) closeRender();
  });
  $("reset").addEventListener("click", () => {
    app.values = copyObject(app.defaults);
    app.formKey = null;
    app.serverProps = {};
    syncFormWithState();
    app.pendingProps = copyObject(app.values);
    setPropsStatus("Applying", "");
    clearTimeout(app.propsTimer);
    app.propsTimer = setTimeout(postProps, PROPS_DEBOUNCE_MS);
  });
  $("fullscreen").addEventListener("click", toggleFullscreen);
  document.addEventListener("fullscreenchange", () => {
    $("fullscreen").textContent = document.fullscreenElement ? "Exit full screen" : "Full screen";
    layoutCanvas();
  });
  $("help").addEventListener("click", toggleHelp);
  $("help-close").addEventListener("click", toggleHelp);
  $("help-dialog").addEventListener("click", (event) => {
    if (event.target === $("help-dialog")) toggleHelp();
  });
  $("props-form").addEventListener("submit", (event) => event.preventDefault());
  document.addEventListener("click", (event) => {
    if (event.detail > 0 && event.target.tagName === "BUTTON") event.target.blur();
  });
  ["edit", "props", "layers", "qa"].forEach((tab) => {
    $("tab-" + tab).addEventListener("click", () => setTab(tab));
  });
  $("tab-console").addEventListener("click", () => setTab("console"));
  $("pick").addEventListener("click", () => setPicking(!app.picking));
  $("audio").addEventListener("error", () => {
    app.soundOk = false;
    updateTransport();
  });
}

function start() {
  readUrl();
  app.snap = storedFlag("studio.grid", true);
  app.guides = storedFlag("studio.safe", false);
  setupTools();
  setupControls();
  setupEditForm();
  setupStudioLayers();
  setupTransitionPopover();
  setupInlineEditor();
  setupTimeline();
  setupPreview();
  updateTransport();
  updateZoomButtons();
  setTool("select");
  setConsoleOpen(storedFlag("studio.console", false));
  document.addEventListener("keydown", onKey);
  setInterval(() => { if (!document.hidden) refreshState(); }, STATE_POLL_MS);
  refreshState().then(connect, connect);
  loadEdits();
}

start();
