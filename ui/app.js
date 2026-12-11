const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const AUTO_DELAY_PRESETS = [800, 1200, 1800];
const FONT_SIZE_PRESETS = [14, 16, 19, 22, 26];

let state = {
  lang: "es",
  auto_append: true,
  auto_delay_ms: 1200,
  live_mode: true,
  auto_show_stylus: true,
  auto_hide_outside: true,
  ghost_idle: true,
  hide_from_capture: true,
  bg_opacity: 20,
  dock_mode: "cursor",
  keep_open: true,
  sentence_case: true,
  expanded_mode: false,
  font_size: 16,
  bar_size: [680, 275],
  expanded_size: [760, 410],
  last_pos: null,
  history: [],
  snippets: [],
};

// Runtime state
let strokes = [];
let currentStroke = null;
let activePointerId = null;
let strokeOriginMs = 0;
let candidates = [];
let requestSeq = 0;
let recognizeTimer = null;
let autoRaf = null;
let autoStartMs = 0;
let ghostTimer = null;
let lastAutoRange = null;
let lastLiveInjected = "";
let canReplaceLastLive = false;
let isMinimized = false;

// DOM elements
const appShell = document.getElementById("app");
const statusSub = document.getElementById("status-subtitle");
const bufferSection = document.getElementById("buffer-section");
const phraseInput = document.getElementById("phrase-input");
const candList = document.getElementById("cand-list");
const canvas = document.getElementById("ink-canvas");
const ctx = canvas.getContext("2d");
const placeholderEl = document.getElementById("canvas-placeholder");
const autoBarFill = document.getElementById("auto-bar-fill");

const btnLive = document.getElementById("btn-live");
const btnGlass = document.getElementById("btn-glass");
const btnExpand = document.getElementById("btn-expand");
const btnMinimize = document.getElementById("btn-minimize");
const miniPill = document.getElementById("mini-pill");
const popHistory = document.getElementById("popover-history");
const popSnippets = document.getElementById("popover-snippets");
const popKeys = document.getElementById("popover-keys");
const popSettings = document.getElementById("popover-settings");

// Settings buttons inside ⋯ popover
const optLang = document.getElementById("opt-lang");
const optCase = document.getElementById("opt-case");
const optAuto = document.getElementById("opt-auto");
const optDelay = document.getElementById("opt-delay");
const optStylus = document.getElementById("opt-stylus");
const optAutohide = document.getElementById("opt-autohide");
const optGhost = document.getElementById("opt-ghost");
const optHideCapture = document.getElementById("opt-hide-capture");
const optOpacity = document.getElementById("opt-opacity");
const optOpacityVal = document.getElementById("opt-opacity-val");
const optDock = document.getElementById("opt-dock");
const optKeep = document.getElementById("opt-keep");
const optFont = document.getElementById("opt-font");

function setStatus(msg) {
  statusSub.textContent = msg;
}

function delayLabel() {
  return `${(state.auto_delay_ms / 1000).toFixed(1)}s`;
}

async function persistState() {
  try {
    await invoke("save_app_state", { appState: state });
  } catch (err) {
    console.error("save_app_state:", err);
  }
}

function rememberCurrentSize() {
  if (isMinimized) return;
  const w = Math.round(window.innerWidth);
  const h = Math.round(window.innerHeight);
  const isExpanded = state.expanded_mode || !state.live_mode;
  if (isExpanded && w >= 540 && h >= 340) {
    state.expanded_size = [w, h];
  } else if (!isExpanded && w >= 500 && h >= 235) {
    state.bar_size = [w, h];
  }
}

function applyUiFromState() {
  btnLive.classList.toggle("active", state.live_mode);
  btnLive.textContent = state.live_mode ? "⚡ En vivo" : "✎ Borrador";
  btnExpand.classList.toggle("active", state.expanded_mode);
  bufferSection.classList.toggle("hidden", !state.expanded_mode && state.live_mode);

  optLang.textContent = state.lang.toUpperCase();
  optCase.classList.toggle("active", state.sentence_case);
  optCase.textContent = state.sentence_case ? "Activo" : "Off";
  optAuto.classList.toggle("active", state.auto_append);
  optDelay.textContent = delayLabel();
  optStylus.classList.toggle("active", state.auto_show_stylus);
  optStylus.textContent = state.auto_show_stylus ? "Activo" : "Manual";
  optAutohide.classList.toggle("active", state.auto_hide_outside);
  optAutohide.textContent = state.auto_hide_outside ? "Activo" : "Off";
  optGhost.classList.toggle("active", state.ghost_idle);
  optGhost.textContent = state.ghost_idle ? "Activo" : "Off";
  optHideCapture.classList.toggle("active", state.hide_from_capture !== false);
  optHideCapture.textContent = state.hide_from_capture !== false ? "Activo" : "Off";
  const op = Math.max(0, Math.min(100, Number(state.bg_opacity ?? 20)));
  optOpacity.value = String(op);
  optOpacityVal.textContent = `${op}%`;
  btnGlass.classList.toggle("active", op === 0);
  document.documentElement.style.setProperty("--idle-opacity", (op / 100).toFixed(2));
  optDock.textContent = state.dock_mode === "cursor" ? "Junto al lápiz" : "Borde inferior";
  optKeep.classList.toggle("active", state.keep_open);
  optKeep.textContent = state.keep_open ? "Sí" : "Ocultar";
  optFont.textContent = `A${state.font_size}`;
  phraseInput.style.fontSize = `${state.font_size}px`;

  if (!state.ghost_idle) {
    appShell.classList.remove("ghosted");
  }
  resizeCanvas();
}

async function applyWindowSizeForMode() {
  const [w, h] = state.expanded_mode || !state.live_mode ? state.expanded_size : state.bar_size;
  const dpr = window.devicePixelRatio || 1;
  try {
    await invoke("set_window_size", {
      w: Math.round(w * dpr),
      h: Math.round(h * dpr),
    });
  } catch (_) {}
}

// ============================================================
// Auto-Ghost Idle Translucency (only translucent when NOT in use)
// ============================================================
let pointerInside = false;

function scheduleIdleGhost(delayMs = 1600) {
  if (ghostTimer !== null) {
    clearTimeout(ghostTimer);
    ghostTimer = null;
  }
  if (!state.ghost_idle) {
    appShell.classList.remove("ghosted");
    return;
  }
  ghostTimer = setTimeout(() => {
    const anyPopoverOpen =
      !popHistory.classList.contains("hidden") ||
      !popSnippets.classList.contains("hidden") ||
      !popKeys.classList.contains("hidden") ||
      !popSettings.classList.contains("hidden");
    if (!pointerInside && strokes.length === 0 && !anyPopoverOpen) {
      appShell.classList.add("ghosted");
    }
  }, delayMs);
}

function wakeFromGhost() {
  appShell.classList.remove("ghosted");
  if (ghostTimer !== null) {
    clearTimeout(ghostTimer);
    ghostTimer = null;
  }
  if (!pointerInside) {
    scheduleIdleGhost(2200);
  }
}

appShell.addEventListener("pointerenter", () => {
  pointerInside = true;
  wakeFromGhost();
});

appShell.addEventListener("pointerleave", () => {
  pointerInside = false;
  scheduleIdleGhost(700);
});

appShell.addEventListener("pointerdown", () => {
  pointerInside = true;
  wakeFromGhost();
});

// ============================================================
// Custom Win32 Dragging (works smoothly with WS_EX_NOACTIVATE + stylus)
// ============================================================
const dragBar = document.getElementById("drag-bar");
let dragState = null;

dragBar.addEventListener("pointerdown", async (ev) => {
  if (ev.target.closest("button")) return;
  if (ev.button !== 0 && ev.pointerType === "mouse") return;
  dragBar.setPointerCapture(ev.pointerId);
  dragBar.classList.add("dragging");
  const pos = await invoke("get_window_pos").catch(() => null);
  if (!pos) {
    dragBar.classList.remove("dragging");
    return;
  }
  dragState = {
    pointerId: ev.pointerId,
    startScreenX: ev.screenX,
    startScreenY: ev.screenY,
    winX: pos[0],
    winY: pos[1],
    dpr: window.devicePixelRatio || 1,
  };
});

dragBar.addEventListener("pointermove", (ev) => {
  if (!dragState || ev.pointerId !== dragState.pointerId) return;
  const dx = Math.round((ev.screenX - dragState.startScreenX) * dragState.dpr);
  const dy = Math.round((ev.screenY - dragState.startScreenY) * dragState.dpr);
  invoke("set_window_pos", { x: dragState.winX + dx, y: dragState.winY + dy }).catch(() => {});
});

async function rememberCurrentPos() {
  const pos = await invoke("get_window_pos").catch(() => null);
  if (pos && Array.isArray(pos) && pos.length === 2) {
    state.last_pos = [pos[0], pos[1]];
  }
}

function endDrag(ev) {
  if (!dragState || ev.pointerId !== dragState.pointerId) return;
  dragState = null;
  dragBar.classList.remove("dragging");
  rememberCurrentPos().then(persistState);
}

dragBar.addEventListener("pointerup", endDrag);
dragBar.addEventListener("pointercancel", endDrag);

// ============================================================
// Smooth Stylus & Mouse Resizing (rAF-throttled Win32 SetWindowPos)
// ============================================================
let resizeState = null;
let resizeRafPending = false;
let pendingResizeDims = null;

function bindResizeHandle(el, mode) {
  el.addEventListener("pointerdown", async (ev) => {
    if (ev.button !== 0 && ev.pointerType === "mouse") return;
    ev.stopPropagation();
    el.setPointerCapture(ev.pointerId);
    const sz = await invoke("get_window_size").catch(() => null);
    if (!sz) return;
    const dpr = window.devicePixelRatio || 1;
    const isExpanded = state.expanded_mode || !state.live_mode;
    const minW = Math.round((isExpanded ? 560 : 500) * dpr);
    const minH = Math.round((isExpanded ? 370 : 235) * dpr);
    resizeState = {
      pointerId: ev.pointerId,
      mode,
      startScreenX: ev.screenX,
      startScreenY: ev.screenY,
      startW: sz[0],
      startH: sz[1],
      minW,
      minH,
      dpr,
    };
  });

  el.addEventListener("pointermove", (ev) => {
    if (!resizeState || ev.pointerId !== resizeState.pointerId) return;
    const dx = Math.round((ev.screenX - resizeState.startScreenX) * resizeState.dpr);
    const dy = Math.round((ev.screenY - resizeState.startScreenY) * resizeState.dpr);
    const newW =
      resizeState.mode === "bottom"
        ? resizeState.startW
        : Math.max(resizeState.minW, resizeState.startW + dx);
    const newH =
      resizeState.mode === "right"
        ? resizeState.startH
        : Math.max(resizeState.minH, resizeState.startH + dy);
    pendingResizeDims = [newW, newH];
    if (!resizeRafPending) {
      resizeRafPending = true;
      requestAnimationFrame(() => {
        resizeRafPending = false;
        if (pendingResizeDims) {
          const [w, h] = pendingResizeDims;
          invoke("set_window_size", { w, h }).catch(() => {});
        }
      });
    }
  });

  const endResize = (ev) => {
    if (!resizeState || ev.pointerId !== resizeState.pointerId) return;
    resizeState = null;
    pendingResizeDims = null;
    rememberCurrentSize();
    persistState();
  };
  el.addEventListener("pointerup", endResize);
  el.addEventListener("pointercancel", endResize);
}

bindResizeHandle(document.getElementById("resize-right"), "right");
bindResizeHandle(document.getElementById("resize-bottom"), "bottom");
bindResizeHandle(document.getElementById("resize-corner"), "corner");

// Fluid 60fps canvas redraw on resize
let canvasResizeRaf = null;
const canvasObserver = new ResizeObserver(() => {
  if (canvasResizeRaf !== null) return;
  canvasResizeRaf = requestAnimationFrame(() => {
    canvasResizeRaf = null;
    resizeCanvas();
  });
});
canvasObserver.observe(canvas.parentElement);

// ============================================================
// Canvas Rendering (Notebook Guidelines + Pressure Ink Curves)
// ============================================================
function resizeCanvas() {
  const rect = canvas.parentElement.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const w = Math.max(100, Math.floor(rect.width));
  const h = Math.max(70, Math.floor(rect.height));
  if (canvas.width !== Math.floor(w * dpr) || canvas.height !== Math.floor(h * dpr)) {
    canvas.width = Math.floor(w * dpr);
    canvas.height = Math.floor(h * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }
  redrawCanvas();
}

function redrawCanvas() {
  const dpr = window.devicePixelRatio || 1;
  const width = canvas.width / dpr;
  const height = canvas.height / dpr;
  if (width <= 0 || height <= 0) return;

  ctx.clearRect(0, 0, width, height);

  ctx.save();
  ctx.strokeStyle = "rgba(45, 212, 191, 0.14)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(22, 10);
  ctx.lineTo(22, height - 10);
  ctx.stroke();

  const compact = height < 145;
  const baseRatios = compact ? [0.74] : [0.44, 0.82];
  const midRatios = compact ? [0.36] : [0.24, 0.62];

  ctx.strokeStyle = "rgba(255, 255, 255, 0.11)";
  for (const r of baseRatios) {
    const y = height * r;
    ctx.beginPath();
    ctx.moveTo(12, y);
    ctx.lineTo(width - 12, y);
    ctx.stroke();
  }

  ctx.strokeStyle = "rgba(255, 255, 255, 0.055)";
  ctx.setLineDash([4, 6]);
  for (const r of midRatios) {
    const y = height * r;
    ctx.beginPath();
    ctx.moveTo(12, y);
    ctx.lineTo(width - 12, y);
    ctx.stroke();
  }
  ctx.restore();

  placeholderEl.classList.toggle("hidden", strokes.length > 0);
  if (strokes.length === 0) return;

  ctx.save();
  ctx.strokeStyle = "#f2f5ff";
  ctx.fillStyle = "#f2f5ff";
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  for (const stroke of strokes) {
    const n = stroke.length;
    if (n === 0) continue;
    if (n === 1) {
      const pt = stroke[0];
      const rad = 1.1 + pt.p * 1.9;
      ctx.beginPath();
      ctx.arc(pt.x, pt.y, rad, 0, Math.PI * 2);
      ctx.fill();
      continue;
    }
    if (n === 2) {
      const [a, b] = stroke;
      ctx.lineWidth = 1.5 + ((a.p + b.p) * 0.5) * 3.5;
      ctx.beginPath();
      ctx.moveTo(a.x, a.y);
      ctx.lineTo(b.x, b.y);
      ctx.stroke();
      continue;
    }

    let prevMx = stroke[0].x;
    let prevMy = stroke[0].y;
    for (let i = 1; i < n - 1; i++) {
      const a = stroke[i];
      const b = stroke[i + 1];
      const mx = (a.x + b.x) * 0.5;
      const my = (a.y + b.y) * 0.5;
      ctx.lineWidth = 1.5 + ((a.p + b.p) * 0.5) * 3.5;
      ctx.beginPath();
      ctx.moveTo(prevMx, prevMy);
      ctx.quadraticCurveTo(a.x, a.y, mx, my);
      ctx.stroke();
      prevMx = mx;
      prevMy = my;
    }
    const last = stroke[n - 1];
    ctx.lineWidth = 1.5 + last.p * 3.5;
    ctx.beginPath();
    ctx.moveTo(prevMx, prevMy);
    ctx.lineTo(last.x, last.y);
    ctx.stroke();
  }
  ctx.restore();
}

function getEventPoint(ev) {
  const rect = canvas.getBoundingClientRect();
  const x = ev.clientX - rect.left;
  const y = ev.clientY - rect.top;
  let p = ev.pointerType === "pen" ? ev.pressure : 0.5;
  if (!Number.isFinite(p) || p <= 0) p = 0.5;
  const t = performance.now() - strokeOriginMs;
  return { x, y, t, p };
}

canvas.addEventListener("pointerdown", (ev) => {
  if (ev.button !== 0 && ev.pointerType === "mouse") return;
  closeAllPopovers();
  wakeFromGhost();
  canvas.setPointerCapture(ev.pointerId);
  activePointerId = ev.pointerId;
  if (strokes.length === 0) {
    strokeOriginMs = performance.now();
  }
  cancelTimers();
  lastAutoRange = null;
  canReplaceLastLive = false;

  const pt = getEventPoint(ev);
  currentStroke = [pt];
  strokes.push(currentStroke);
  redrawCanvas();
});

canvas.addEventListener("pointermove", (ev) => {
  if (activePointerId !== ev.pointerId || !currentStroke) return;
  const events = typeof ev.getCoalescedEvents === "function" ? ev.getCoalescedEvents() : [ev];
  const batch = events.length > 0 ? events : [ev];
  for (const e of batch) {
    const pt = getEventPoint(e);
    const prev = currentStroke[currentStroke.length - 1];
    if (Math.hypot(pt.x - prev.x, pt.y - prev.y) >= 1.5) {
      currentStroke.push(pt);
    }
  }
  redrawCanvas();
});

async function finishStroke(ev) {
  if (activePointerId !== ev.pointerId || !currentStroke) return;
  const finished = currentStroke;
  currentStroke = null;
  activePointerId = null;

  // Quick swipe-left (←): deletes last word in buffer OR sends Backspace in live mode
  if (strokes.length === 1) {
    try {
      const isSwipe = await invoke("check_swipe_delete", { stroke: finished });
      if (isSwipe) {
        clearCanvasOnly();
        if (phraseInput.value.trim().length > 0) {
          deleteLastWord();
          setStatus("⌫ Palabra borrada (gesto ←)");
        } else if (state.live_mode && lastLiveInjected.length > 0) {
          const count = [...lastLiveInjected].length;
          lastLiveInjected = "";
          canReplaceLastLive = false;
          await invoke("replace_live_text", { deleteChars: count, replacement: "" }).catch(() => {});
          setStatus("⌫ Última palabra borrada en vivo");
        } else {
          await invoke("inject_remote_key", { key: "backspace", hideAfter: false });
          setStatus("⌫ Backspace enviado");
        }
        return;
      }
    } catch (_) {}
  }

  scheduleRecognize(380);
}

canvas.addEventListener("pointerup", finishStroke);
canvas.addEventListener("pointercancel", finishStroke);

// ============================================================
// Recognition & Auto + (Live Injection or Buffer Append)
// ============================================================
function cancelTimers() {
  if (recognizeTimer !== null) {
    clearTimeout(recognizeTimer);
    recognizeTimer = null;
  }
  if (autoRaf !== null) {
    cancelAnimationFrame(autoRaf);
    autoRaf = null;
  }
  autoBarFill.style.width = "0%";
}

function scheduleRecognize(delayMs = 380) {
  cancelTimers();
  if (strokes.length === 0) {
    renderCandidates([]);
    setStatus(state.auto_show_stylus ? "Listo · Auto-lápiz" : "Listo");
    return;
  }
  setStatus("Reconociendo…");
  recognizeTimer = setTimeout(runRecognize, delayMs);
}

async function runRecognize() {
  recognizeTimer = null;
  if (strokes.length === 0) {
    renderCandidates([]);
    setStatus("Listo");
    return;
  }

  requestSeq += 1;
  const seq = requestSeq;
  const strokesCopy = strokes.map((s) => s.slice());
  const rect = canvas.getBoundingClientRect();
  const width = Math.max(100, Math.round(rect.width || 640));
  const height = Math.max(70, Math.round(rect.height || 130));

  try {
    const res = await invoke("recognize_handwriting", {
      strokes: strokesCopy,
      width,
      height,
      lang: state.lang,
    });
    if (seq !== requestSeq) return;

    if (res.error) {
      setStatus(res.error);
      return;
    }

    const existing = state.live_mode ? lastLiveInjected : phraseInput.value;
    const formatted = [];
    const seen = new Set();

    for (const raw of (res.candidates || []).slice(0, 6)) {
      const item = state.sentence_case
        ? await invoke("normalize_case", { chunk: raw, existingBefore: existing })
        : raw;
      if (!seen.has(item)) {
        formatted.push(item);
        seen.add(item);
      }
    }
    if (res.candidates && res.candidates.length > 0 && !seen.has(res.candidates[0])) {
      formatted.push(res.candidates[0]);
    }

    candidates = formatted.slice(0, 6);
    renderCandidates(candidates);

    if (candidates.length === 0) {
      setStatus("Sin coincidencias");
      return;
    }

    if (state.auto_append && currentStroke === null && strokes.length > 0) {
      startAutoCountdown(res.source_note);
    } else {
      setStatus(res.source_note || "Toca una sugerencia o Enviar");
    }
  } catch (err) {
    if (seq === requestSeq) {
      setStatus(`Error: ${err}`);
    }
  }
}

async function commitWord(word) {
  const clean = word.trim();
  if (!clean) return;
  if (state.live_mode) {
    const out = /[\s]$/.test(clean) ? clean : clean + " ";
    lastLiveInjected = out;
    canReplaceLastLive = true;
    recordHistory(clean);
    clearCanvasOnly();
    try {
      await invoke("inject_text", { text: out, sendEnter: false, hideAfter: false });
      setStatus(`⚡ Enviado: «${clean}»`);
    } catch (err) {
      setStatus(`Copiado (inyección: ${err})`);
    }
  } else {
    appendWordToBuffer(clean, true);
    clearCanvasOnly();
    setStatus("Añadido — sigue escribiendo");
  }
}

function startAutoCountdown(sourceNote) {
  if (autoRaf !== null) cancelAnimationFrame(autoRaf);
  autoStartMs = performance.now();
  const prefix = sourceNote ? `${sourceNote} · ` : "";
  const verb = state.live_mode ? "Enviando en vivo" : "Añadiendo";
  setStatus(`${prefix}${verb} (${delayLabel()})…`);

  const tick = () => {
    if (currentStroke !== null || strokes.length === 0 || candidates.length === 0) {
      autoRaf = null;
      autoBarFill.style.width = "0%";
      return;
    }
    const elapsed = performance.now() - autoStartMs;
    const frac = Math.min(1, elapsed / state.auto_delay_ms);
    autoBarFill.style.width = `${(frac * 100).toFixed(1)}%`;

    if (elapsed >= state.auto_delay_ms) {
      autoRaf = null;
      autoBarFill.style.width = "0%";
      commitWord(candidates[0]);
      return;
    }
    autoRaf = requestAnimationFrame(tick);
  };
  autoRaf = requestAnimationFrame(tick);
}

// ============================================================
// Buffer & Candidates
// ============================================================
function appendWordToBuffer(word, trackRange = false) {
  const clean = word.trim();
  if (!clean) return;
  const existing = phraseInput.value;
  const needSpace =
    existing.length > 0 &&
    !/\s$/.test(existing) &&
    !/^[,.;:?!)\]}]/.test(clean);
  const prefix = needSpace ? " " : "";
  const startOff = existing.length + prefix.length;
  phraseInput.value = existing + prefix + clean;
  const endOff = phraseInput.value.length;
  lastAutoRange = trackRange ? [startOff, endOff] : null;
  phraseInput.scrollTop = phraseInput.scrollHeight;
}

function replaceLastAutoRange(word) {
  if (!lastAutoRange) return false;
  const [s, e] = lastAutoRange;
  const val = phraseInput.value;
  if (s < 0 || e > val.length || s > e) {
    lastAutoRange = null;
    return false;
  }
  const clean = word.trim();
  phraseInput.value = val.slice(0, s) + clean + val.slice(e);
  lastAutoRange = [s, s + clean.length];
  return true;
}

function renderCandidates(list) {
  candList.innerHTML = "";
  if (!list || list.length === 0) {
    const span = document.createElement("span");
    span.className = "dim-hint";
    span.textContent = "Escribe con el lápiz…";
    candList.appendChild(span);
    return;
  }
  list.forEach((text, idx) => {
    const btn = document.createElement("button");
    btn.className = idx === 0 ? "cand-pill primary" : "cand-pill";
    btn.textContent = text;
    btn.addEventListener("click", async () => {
      cancelTimers();
      if (strokes.length > 0) {
        await commitWord(text);
      } else if (state.live_mode && canReplaceLastLive && lastLiveInjected.length > 0) {
        const clean = text.trim();
        if (!clean) return;
        const newOut = /[\s]$/.test(clean) ? clean : clean + " ";
        const deleteChars = [...lastLiveInjected].length;
        lastLiveInjected = newOut;
        recordHistory(clean);
        try {
          await invoke("replace_live_text", { deleteChars, replacement: newOut });
          setStatus(`✓ Corregido en vivo a «${clean}»`);
        } catch (err) {
          setStatus(`Error corrigiendo: ${err}`);
        }
      } else if (lastAutoRange) {
        replaceLastAutoRange(text);
        setStatus(`Corregido a «${text}»`);
      } else {
        await commitWord(text);
      }
    });
    candList.appendChild(btn);
  });
}

function clearCanvasOnly() {
  strokes = [];
  currentStroke = null;
  redrawCanvas();
  wakeFromGhost();
}

function deleteLastWord() {
  const trimmed = phraseInput.value.replace(/\s+$/, "");
  if (!trimmed) return;
  const idx = Math.max(trimmed.lastIndexOf(" "), trimmed.lastIndexOf("\n"));
  phraseInput.value = idx >= 0 ? trimmed.slice(0, idx + 1) : "";
  lastAutoRange = null;
}

function collectAllText() {
  cancelTimers();
  if (strokes.length > 0 && candidates.length > 0) {
    appendWordToBuffer(candidates[0], false);
    clearCanvasOnly();
  }
  return phraseInput.value;
}

function recordHistory(text) {
  const clean = text.trim();
  if (!clean) return;
  state.history = [clean, ...state.history.filter((h) => h !== clean)].slice(0, 10);
  persistState();
}

// ============================================================
// Popovers
// ============================================================
function closeAllPopovers() {
  popHistory.classList.add("hidden");
  popSnippets.classList.add("hidden");
  popKeys.classList.add("hidden");
  popSettings.classList.add("hidden");
}

function populateHistory() {
  popHistory.innerHTML = "";
  if (state.history.length === 0) {
    const hint = document.createElement("div");
    hint.className = "popover-hint";
    hint.textContent = "Aún no hay envíos recientes";
    popHistory.appendChild(hint);
    return;
  }
  const heading = document.createElement("div");
  heading.className = "popover-heading";
  heading.textContent = "Últimos textos (toca para enviar/cargar)";
  popHistory.appendChild(heading);

  for (const item of state.history) {
    const btn = document.createElement("button");
    btn.className = "popover-item-btn";
    btn.textContent = item.replace(/\n/g, " ↵ ");
    btn.addEventListener("click", async () => {
      closeAllPopovers();
      if (state.live_mode && !state.expanded_mode) {
        await invoke("inject_text", { text: item + " ", sendEnter: false, hideAfter: false }).catch(() => {});
        setStatus("Enviado desde historial");
      } else {
        phraseInput.value = item;
        lastAutoRange = null;
        await invoke("copy_text", { text: item }).catch(() => {});
        setStatus("Cargado del historial (y copiado)");
      }
    });
    popHistory.appendChild(btn);
  }
}

function populateSnippets() {
  popSnippets.innerHTML = "";
  const heading = document.createElement("div");
  heading.className = "popover-heading";
  heading.textContent = "Frases rápidas (plantillas)";
  popSnippets.appendChild(heading);

  const saveBtn = document.createElement("button");
  saveBtn.className = "popover-save-btn";
  saveBtn.textContent = "+ Guardar texto actual como plantilla";
  saveBtn.addEventListener("click", () => {
    const text = (collectAllText().trim() || lastLiveInjected.trim());
    if (!text) {
      setStatus("Escribe primero una frase para guardarla");
      return;
    }
    if (!state.snippets.includes(text)) {
      state.snippets = [text, ...state.snippets].slice(0, 20);
      persistState();
    }
    populateSnippets();
    setStatus("Plantilla guardada ★");
  });
  popSnippets.appendChild(saveBtn);

  if (state.snippets.length === 0) {
    const hint = document.createElement("div");
    hint.className = "popover-hint";
    hint.textContent = "Guarda correos, saludos o firmas para insertarlos con 1 toque.";
    popSnippets.appendChild(hint);
    return;
  }

  state.snippets.forEach((snip, idx) => {
    const row = document.createElement("div");
    row.className = "popover-item-row";

    const useBtn = document.createElement("button");
    useBtn.className = "popover-item-btn";
    useBtn.textContent = snip.replace(/\n/g, " ↵ ");
    useBtn.addEventListener("click", async () => {
      closeAllPopovers();
      if (state.live_mode && !state.expanded_mode) {
        await invoke("inject_text", { text: snip + " ", sendEnter: false, hideAfter: false }).catch(() => {});
        setStatus("Plantilla enviada en vivo");
      } else {
        appendWordToBuffer(snip, false);
        await invoke("copy_text", { text: phraseInput.value }).catch(() => {});
        setStatus("Plantilla añadida");
      }
    });

    const delBtn = document.createElement("button");
    delBtn.className = "popover-del-btn";
    delBtn.textContent = "✕";
    delBtn.addEventListener("click", () => {
      state.snippets.splice(idx, 1);
      persistState();
      populateSnippets();
    });

    row.appendChild(useBtn);
    row.appendChild(delBtn);
    popSnippets.appendChild(row);
  });
}

// ============================================================
// Send / Copy
// ============================================================
async function dispatchSend(sendEnter) {
  if (strokes.length > 0 && candidates.length === 0) {
    cancelTimers();
    await runRecognize();
  }
  const text = collectAllText();
  if (!text.trim()) {
    if (sendEnter) {
      await invoke("inject_remote_key", { key: "enter", hideAfter: !state.keep_open }).catch(() => {});
      setStatus("↵ Enter enviado");
    } else {
      setStatus("No hay texto para enviar");
    }
    return;
  }
  rememberCurrentSize();
  recordHistory(text);

  const sendText = sendEnter
    ? text.replace(/\s+$/, "")
    : /[\s]$/.test(text)
    ? text
    : text + " ";

  phraseInput.value = "";
  clearCanvasOnly();
  candidates = [];
  lastAutoRange = null;
  renderCandidates([]);
  setStatus(sendEnter ? "Enviado + ↵" : "Enviado en vivo");

  try {
    await invoke("inject_text", {
      text: sendText,
      sendEnter,
      hideAfter: !state.keep_open,
    });
  } catch (err) {
    setStatus(`Copiado (inyección: ${err})`);
  }
}

// ============================================================
// Event Wiring
// ============================================================
btnLive.addEventListener("click", async () => {
  rememberCurrentSize();
  state.live_mode = !state.live_mode;
  applyUiFromState();
  await applyWindowSizeForMode();
  persistState();
  setStatus(state.live_mode ? "⚡ Modo En vivo (sin parpadeo)" : "✎ Modo Borrador");
});

btnExpand.addEventListener("click", async () => {
  rememberCurrentSize();
  state.expanded_mode = !state.expanded_mode;
  applyUiFromState();
  await applyWindowSizeForMode();
  persistState();
});

async function setMinimized(minimized) {
  if (isMinimized === minimized) return;
  if (minimized) {
    rememberCurrentSize();
    closeAllPopovers();
    isMinimized = true;
    invoke("set_minimized_flag", { minimized: true }).catch(() => {});
    appShell.classList.add("minimized");
    miniPill.classList.remove("hidden");
    const dpr = window.devicePixelRatio || 1;
    await invoke("set_window_size", {
      w: Math.round(104 * dpr),
      h: Math.round(38 * dpr),
    }).catch(() => {});
  } else {
    isMinimized = false;
    invoke("set_minimized_flag", { minimized: false }).catch(() => {});
    appShell.classList.remove("minimized");
    miniPill.classList.add("hidden");
    await applyWindowSizeForMode();
    resizeCanvas();
    wakeFromGhost();
  }
}

btnMinimize.addEventListener("click", () => setMinimized(true));

// Mini-pill: drag to reposition, or tap (<6px move) to restore
let pillDrag = null;
miniPill.addEventListener("pointerdown", async (ev) => {
  if (ev.button !== 0 && ev.pointerType === "mouse") return;
  miniPill.setPointerCapture(ev.pointerId);
  const pos = await invoke("get_window_pos").catch(() => null);
  pillDrag = {
    pointerId: ev.pointerId,
    startX: ev.screenX,
    startY: ev.screenY,
    winX: pos ? pos[0] : 0,
    winY: pos ? pos[1] : 0,
    hasPos: !!pos,
    moved: false,
    dpr: window.devicePixelRatio || 1,
  };
});

miniPill.addEventListener("pointermove", (ev) => {
  if (!pillDrag || ev.pointerId !== pillDrag.pointerId) return;
  const dx = ev.screenX - pillDrag.startX;
  const dy = ev.screenY - pillDrag.startY;
  if (!pillDrag.moved && Math.hypot(dx, dy) > 6) {
    pillDrag.moved = true;
  }
  if (pillDrag.moved && pillDrag.hasPos) {
    invoke("set_window_pos", {
      x: pillDrag.winX + Math.round(dx * pillDrag.dpr),
      y: pillDrag.winY + Math.round(dy * pillDrag.dpr),
    }).catch(() => {});
  }
});

miniPill.addEventListener("pointerup", (ev) => {
  if (!pillDrag || ev.pointerId !== pillDrag.pointerId) return;
  const wasTap = !pillDrag.moved;
  pillDrag = null;
  if (wasTap) {
    setMinimized(false);
  } else {
    rememberCurrentPos().then(persistState);
  }
});

miniPill.addEventListener("pointercancel", () => {
  pillDrag = null;
});

const btnClose = document.getElementById("btn-close");
btnClose.addEventListener("pointerdown", (ev) => ev.stopPropagation());
btnClose.addEventListener("click", async (ev) => {
  ev.stopPropagation();
  rememberCurrentSize();
  await persistState();
  await invoke("quit_app").catch(() => {});
});

optLang.addEventListener("click", () => {
  state.lang = state.lang === "es" ? "en" : "es";
  applyUiFromState();
  persistState();
  if (strokes.length > 0) scheduleRecognize(100);
});

optCase.addEventListener("click", () => {
  state.sentence_case = !state.sentence_case;
  applyUiFromState();
  persistState();
});

optAuto.addEventListener("click", () => {
  state.auto_append = !state.auto_append;
  applyUiFromState();
  persistState();
  if (!state.auto_append) cancelTimers();
});

optDelay.addEventListener("click", () => {
  const idx = AUTO_DELAY_PRESETS.indexOf(state.auto_delay_ms);
  state.auto_delay_ms = AUTO_DELAY_PRESETS[(idx + 1) % AUTO_DELAY_PRESETS.length];
  applyUiFromState();
  persistState();
});

optStylus.addEventListener("click", () => {
  state.auto_show_stylus = !state.auto_show_stylus;
  applyUiFromState();
  persistState();
  setStatus(state.auto_show_stylus ? "Auto-lápiz activado" : "Solo atajo Ctrl+Alt+W");
});

optAutohide.addEventListener("click", () => {
  state.auto_hide_outside = !state.auto_hide_outside;
  applyUiFromState();
  persistState();
});

let lastNonZeroOpacity = 25;

btnGlass.addEventListener("click", () => {
  if ((state.bg_opacity ?? 20) > 0) {
    lastNonZeroOpacity = state.bg_opacity;
    state.bg_opacity = 0;
  } else {
    state.bg_opacity = lastNonZeroOpacity || 25;
  }
  state.ghost_idle = true;
  applyUiFromState();
  persistState();
  setStatus(
    state.bg_opacity === 0
      ? "◐ Reposo: 0% (invisible al retirar el lápiz)"
      : `◐ Reposo: ${state.bg_opacity}% de opacidad`
  );
});

optOpacity.addEventListener("input", () => {
  state.bg_opacity = parseInt(optOpacity.value, 10);
  if (state.bg_opacity > 0) lastNonZeroOpacity = state.bg_opacity;
  applyUiFromState();
});

optOpacity.addEventListener("change", () => {
  persistState();
});

optGhost.addEventListener("click", () => {
  state.ghost_idle = !state.ghost_idle;
  applyUiFromState();
  persistState();
});

optHideCapture.addEventListener("click", () => {
  state.hide_from_capture = !(state.hide_from_capture !== false);
  applyUiFromState();
  persistState();
  setStatus(
    state.hide_from_capture
      ? "Invisible en capturas de pantalla"
      : "Visible en capturas de pantalla"
  );
});

optDock.addEventListener("click", () => {
  state.dock_mode = state.dock_mode === "cursor" ? "bottom" : "cursor";
  applyUiFromState();
  persistState();
});

optKeep.addEventListener("click", () => {
  state.keep_open = !state.keep_open;
  applyUiFromState();
  persistState();
});

optFont.addEventListener("click", () => {
  const idx = FONT_SIZE_PRESETS.indexOf(state.font_size);
  state.font_size = FONT_SIZE_PRESETS[(idx + 1) % FONT_SIZE_PRESETS.length];
  applyUiFromState();
  persistState();
});

document.getElementById("btn-settings").addEventListener("click", (e) => {
  e.stopPropagation();
  const willOpen = popSettings.classList.contains("hidden");
  closeAllPopovers();
  if (willOpen) popSettings.classList.remove("hidden");
});

document.getElementById("btn-history").addEventListener("click", (e) => {
  e.stopPropagation();
  const willOpen = popHistory.classList.contains("hidden");
  closeAllPopovers();
  if (willOpen) {
    populateHistory();
    popHistory.classList.remove("hidden");
  }
});

document.getElementById("btn-snippets").addEventListener("click", (e) => {
  e.stopPropagation();
  const willOpen = popSnippets.classList.contains("hidden");
  closeAllPopovers();
  if (willOpen) {
    populateSnippets();
    popSnippets.classList.remove("hidden");
  }
});

document.getElementById("btn-keys").addEventListener("click", (e) => {
  e.stopPropagation();
  const willOpen = popKeys.classList.contains("hidden");
  closeAllPopovers();
  if (willOpen) popKeys.classList.remove("hidden");
});

document.querySelectorAll(".key-btn").forEach((btn) => {
  btn.addEventListener("click", async () => {
    closeAllPopovers();
    const key = btn.dataset.key;
    const label = btn.dataset.label;
    setStatus(`Tecla ${label} enviada`);
    await invoke("inject_remote_key", { key, hideAfter: false }).catch(() => {});
  });
});

document.querySelectorAll(".punct-btn").forEach((btn) => {
  btn.addEventListener("click", async () => {
    const punct = btn.dataset.punct;
    cancelTimers();
    if (strokes.length > 0 && candidates.length > 0) {
      await commitWord(candidates[0]);
    }
    if (state.live_mode) {
      if (/^[,.;:?!]/.test(punct) && /\s$/.test(lastLiveInjected)) {
        await invoke("inject_remote_key", { key: "backspace", hideAfter: false }).catch(() => {});
      }
      lastLiveInjected = punct;
      await invoke("inject_text", { text: punct, sendEnter: false, hideAfter: false }).catch(() => {});
    } else {
      if (phraseInput.value.endsWith(" ") && /^[,.;:?!]/.test(punct)) {
        phraseInput.value = phraseInput.value.slice(0, -1);
      }
      phraseInput.value += punct;
      lastAutoRange = null;
    }
  });
});

document.getElementById("btn-quick-bs").addEventListener("click", async () => {
  await invoke("inject_remote_key", { key: "backspace", hideAfter: false }).catch(() => {});
  setStatus("⌫ enviado a la app");
});

document.getElementById("btn-del-word").addEventListener("click", deleteLastWord);

document.getElementById("btn-fmt-case").addEventListener("click", async () => {
  const text = phraseInput.value;
  if (!text.trim()) return;
  phraseInput.value = await invoke("normalize_case", { chunk: text, existingBefore: "" });
  lastAutoRange = null;
  setStatus("Mayúsculas normalizadas");
});

document.getElementById("btn-clear-text").addEventListener("click", () => {
  phraseInput.value = "";
  lastAutoRange = null;
  setStatus("Borrador vaciado");
});

document.getElementById("btn-undo").addEventListener("click", () => {
  cancelTimers();
  if (strokes.length > 0) {
    strokes.pop();
    redrawCanvas();
    scheduleRecognize(280);
  }
});

document.getElementById("btn-clear-canvas").addEventListener("click", () => {
  cancelTimers();
  clearCanvasOnly();
  candidates = [];
  lastAutoRange = null;
  renderCandidates([]);
  setStatus("Lienzo limpio");
});

document.getElementById("btn-copy").addEventListener("click", async () => {
  const text = (collectAllText().trim() || lastLiveInjected.trim());
  if (!text) return;
  recordHistory(text);
  await invoke("copy_text", { text }).catch(() => {});
  setStatus("¡Copiado al portapapeles!");
});

document.getElementById("btn-send").addEventListener("click", () => dispatchSend(false));
document.getElementById("btn-send-enter").addEventListener("click", () => dispatchSend(true));

document.addEventListener("click", (e) => {
  if (!e.target.closest(".popover-anchor")) closeAllPopovers();
});

document.addEventListener("keydown", async (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    rememberCurrentSize();
    await persistState();
    await invoke("hide_window");
  } else if (e.key === "Enter" && e.ctrlKey) {
    e.preventDefault();
    dispatchSend(e.shiftKey);
  }
});

window.addEventListener("resize", () => {
  resizeCanvas();
  rememberCurrentSize();
});

// ============================================================
// Init
// ============================================================
(async function init() {
  let appVer = "2.1.0";
  try {
    const v = await invoke("get_app_version");
    if (v) appVer = v;
  } catch (_) {}
  const badge = document.getElementById("app-version-badge");
  if (badge) badge.textContent = `v${appVer}`;

  try {
    const loaded = await invoke("load_app_state");
    if (loaded) state = { ...state, ...loaded };
  } catch (err) {
    console.error("load_app_state:", err);
  }
  try {
    await listen("restore-from-pill", () => {
      if (isMinimized) setMinimized(false);
    });
  } catch (_) {}

  applyUiFromState();
  await applyWindowSizeForMode();
  if (Array.isArray(state.last_pos) && state.last_pos.length === 2) {
    await invoke("restore_window_pos", {
      x: state.last_pos[0],
      y: state.last_pos[1],
    }).catch(() => {});
  }
  setStatus(`v${appVer} · ${state.auto_show_stylus ? "Auto-lápiz" : "Listo"}`);
  wakeFromGhost();
})();
