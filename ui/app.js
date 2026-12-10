const { invoke } = window.__TAURI__.core;
const { getCurrentWindow, LogicalSize } = window.__TAURI__.window;

const AUTO_DELAY_PRESETS = [800, 1200, 1800];
const FONT_SIZE_PRESETS = [14, 16, 19, 22, 26];

let state = {
  lang: "es",
  auto_append: true,
  auto_delay_ms: 1200,
  keep_open: true,
  sentence_case: true,
  compact_mode: false,
  font_size: 16,
  normal_size: [860, 480],
  compact_size: [680, 325],
  history: [],
  snippets: [],
};

// Canvas & Recognition runtime state
let strokes = [];
let currentStroke = null;
let activePointerId = null;
let strokeOriginMs = 0;
let candidates = [];
let requestSeq = 0;
let recognizeTimer = null;
let autoRaf = null;
let autoStartMs = 0;
let lastAutoRange = null; // [start, end]

// DOM elements
const appShell = document.getElementById("app");
const statusSub = document.getElementById("status-subtitle");
const phraseInput = document.getElementById("phrase-input");
const candList = document.getElementById("cand-list");
const canvas = document.getElementById("ink-canvas");
const ctx = canvas.getContext("2d");
const placeholderEl = document.getElementById("canvas-placeholder");
const autoBarFill = document.getElementById("auto-bar-fill");

const btnLang = document.getElementById("btn-lang");
const btnCase = document.getElementById("btn-case");
const btnAuto = document.getElementById("btn-auto");
const btnDelay = document.getElementById("btn-delay");
const btnKeep = document.getElementById("btn-keep");
const btnFont = document.getElementById("btn-font");
const btnCompact = document.getElementById("btn-compact");

const popHistory = document.getElementById("popover-history");
const popSnippets = document.getElementById("popover-snippets");
const popKeys = document.getElementById("popover-keys");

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
  const w = Math.round(window.innerWidth);
  const h = Math.round(window.innerHeight);
  if (w >= 460 && h >= 240) {
    if (state.compact_mode) {
      state.compact_size = [w, h];
    } else {
      state.normal_size = [w, h];
    }
  }
}

function applyUiFromState() {
  btnLang.textContent = state.lang.toUpperCase();
  btnCase.classList.toggle("active", state.sentence_case);
  btnAuto.classList.toggle("active", state.auto_append);
  btnDelay.textContent = delayLabel();
  btnKeep.classList.toggle("active", state.keep_open);
  btnFont.textContent = `A${state.font_size}`;
  phraseInput.style.fontSize = `${state.font_size}px`;
  btnCompact.classList.toggle("active", state.compact_mode);
  appShell.classList.toggle("compact", state.compact_mode);
  resizeCanvas();
}

async function applyWindowSizeForMode() {
  const [w, h] = state.compact_mode ? state.compact_size : state.normal_size;
  try {
    await getCurrentWindow().setSize(new LogicalSize(w, h));
  } catch (_) {}
}

// ============================================================
// Canvas Rendering (Notebook Guidelines + Pressure Ink Curves)
// ============================================================
function resizeCanvas() {
  const rect = canvas.parentElement.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const w = Math.max(100, Math.floor(rect.width));
  const h = Math.max(80, Math.floor(rect.height));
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

  // Subtle left notebook margin
  ctx.save();
  ctx.strokeStyle = "rgba(45, 212, 191, 0.14)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(26, 12);
  ctx.lineTo(26, height - 12);
  ctx.stroke();

  // Horizontal baselines & dashed midlines
  const compact = state.compact_mode || height < 150;
  const baseRatios = compact ? [0.74] : [0.44, 0.82];
  const midRatios = compact ? [0.38] : [0.24, 0.62];

  ctx.strokeStyle = "rgba(255, 255, 255, 0.11)";
  for (const r of baseRatios) {
    const y = height * r;
    ctx.beginPath();
    ctx.moveTo(14, y);
    ctx.lineTo(width - 14, y);
    ctx.stroke();
  }

  ctx.strokeStyle = "rgba(255, 255, 255, 0.055)";
  ctx.setLineDash([4, 6]);
  for (const r of midRatios) {
    const y = height * r;
    ctx.beginPath();
    ctx.moveTo(14, y);
    ctx.lineTo(width - 14, y);
    ctx.stroke();
  }
  ctx.restore();

  placeholderEl.classList.toggle("hidden", strokes.length > 0);
  if (strokes.length === 0) return;

  // Pressure-sensitive quadratic curves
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
  // Real stylus pressure from Windows Ink / Huion via PointerEvent.pressure
  let p = ev.pointerType === "pen" ? ev.pressure : 0.5;
  if (!Number.isFinite(p) || p <= 0) p = 0.5;
  const t = performance.now() - strokeOriginMs;
  return { x, y, t, p };
}

canvas.addEventListener("pointerdown", (ev) => {
  if (ev.button !== 0 && ev.pointerType === "mouse") return;
  closeAllPopovers();
  canvas.setPointerCapture(ev.pointerId);
  activePointerId = ev.pointerId;
  if (strokes.length === 0) {
    strokeOriginMs = performance.now();
  }
  cancelTimers();
  lastAutoRange = null;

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
    const dist = Math.hypot(pt.x - prev.x, pt.y - prev.y);
    if (dist >= 1.5) {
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

  // Quick swipe-left (←) on empty canvas deletes last word
  if (strokes.length === 1 && phraseInput.value.trim().length > 0) {
    try {
      const isSwipe = await invoke("check_swipe_delete", { stroke: finished });
      if (isSwipe) {
        clearCanvasOnly();
        deleteLastWord();
        setStatus("⌫ Palabra borrada (gesto ←)");
        return;
      }
    } catch (_) {}
  }

  scheduleRecognize(420);
}

canvas.addEventListener("pointerup", finishStroke);
canvas.addEventListener("pointercancel", finishStroke);

// ============================================================
// Recognition & Auto + Countdown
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

function scheduleRecognize(delayMs = 420) {
  cancelTimers();
  if (strokes.length === 0) {
    renderCandidates([]);
    setStatus("Listo");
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
  const width = Math.max(100, Math.round(rect.width || 780));
  const height = Math.max(80, Math.round(rect.height || 210));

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

    const existing = phraseInput.value;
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
      setStatus(res.source_note || "Toca una sugerencia o + Añadir");
    }
  } catch (err) {
    if (seq === requestSeq) {
      setStatus(`Error: ${err}`);
    }
  }
}

function startAutoCountdown(sourceNote) {
  if (autoRaf !== null) cancelAnimationFrame(autoRaf);
  autoStartMs = performance.now();
  const prefix = sourceNote ? `${sourceNote} · ` : "";
  setStatus(`${prefix}Añadiendo (${delayLabel()})…`);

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
      appendWordToBuffer(candidates[0], true);
      clearCanvasOnly();
      setStatus("Añadido — sigue escribiendo");
      return;
    }
    autoRaf = requestAnimationFrame(tick);
  };
  autoRaf = requestAnimationFrame(tick);
}

// ============================================================
// Text Buffer & Candidates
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
    span.textContent = "Sugerencias…";
    candList.appendChild(span);
    return;
  }
  list.forEach((text, idx) => {
    const btn = document.createElement("button");
    btn.className = idx === 0 ? "cand-pill primary" : "cand-pill";
    btn.textContent = text;
    btn.addEventListener("click", () => {
      cancelTimers();
      if (strokes.length > 0) {
        appendWordToBuffer(text, true);
        clearCanvasOnly();
        setStatus("Añadido — sigue escribiendo");
      } else if (lastAutoRange) {
        replaceLastAutoRange(text);
        setStatus(`Corregido a «${text}»`);
      } else {
        appendWordToBuffer(text, true);
      }
    });
    candList.appendChild(btn);
  });
}

function clearCanvasOnly() {
  strokes = [];
  currentStroke = null;
  redrawCanvas();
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
// Popovers (History, Snippets, Remote Keys)
// ============================================================
function closeAllPopovers() {
  popHistory.classList.add("hidden");
  popSnippets.classList.add("hidden");
  popKeys.classList.add("hidden");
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
  heading.textContent = "Últimos textos (toca para cargar)";
  popHistory.appendChild(heading);

  for (const item of state.history) {
    const btn = document.createElement("button");
    btn.className = "popover-item-btn";
    btn.textContent = item.replace(/\n/g, " ↵ ");
    btn.addEventListener("click", async () => {
      closeAllPopovers();
      phraseInput.value = item;
      lastAutoRange = null;
      await invoke("copy_text", { text: item }).catch(() => {});
      setStatus("Cargado del historial (y copiado)");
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
    const text = collectAllText().trim();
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
    hint.textContent = "Escribe una frase frecuente (correo, saludo, firma) y guárdala arriba.";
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
      appendWordToBuffer(snip, false);
      await invoke("copy_text", { text: phraseInput.value }).catch(() => {});
      setStatus("Plantilla añadida");
    });

    const delBtn = document.createElement("button");
    delBtn.className = "popover-del-btn";
    delBtn.textContent = "✕";
    delBtn.title = "Eliminar plantilla";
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
// Send / Copy / Remote Keys
// ============================================================
async function dispatchSend(sendEnter) {
  const text = collectAllText();
  if (!text.trim()) {
    setStatus("No hay texto para enviar");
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
  setStatus(sendEnter ? "Enviado + ↵" : "Enviado (y copiado)");

  try {
    await invoke("inject_text", {
      text: sendText,
      sendEnter,
      reopenAfter: state.keep_open,
    });
  } catch (err) {
    setStatus(`Copiado (inyección: ${err})`);
  }
}

// ============================================================
// Event Wiring
// ============================================================
btnLang.addEventListener("click", () => {
  state.lang = state.lang === "es" ? "en" : "es";
  applyUiFromState();
  persistState();
  if (strokes.length > 0) scheduleRecognize(100);
});

btnCase.addEventListener("click", () => {
  state.sentence_case = !state.sentence_case;
  applyUiFromState();
  persistState();
  setStatus(state.sentence_case ? "Formato oración activado" : "Mayúsculas originales");
});

btnAuto.addEventListener("click", () => {
  state.auto_append = !state.auto_append;
  applyUiFromState();
  persistState();
  if (!state.auto_append) cancelTimers();
});

btnDelay.addEventListener("click", () => {
  const idx = AUTO_DELAY_PRESETS.indexOf(state.auto_delay_ms);
  state.auto_delay_ms = AUTO_DELAY_PRESETS[(idx + 1) % AUTO_DELAY_PRESETS.length];
  applyUiFromState();
  persistState();
  setStatus(`Pausa Auto +: ${delayLabel()}`);
});

btnKeep.addEventListener("click", () => {
  state.keep_open = !state.keep_open;
  applyUiFromState();
  persistState();
});

btnFont.addEventListener("click", () => {
  const idx = FONT_SIZE_PRESETS.indexOf(state.font_size);
  state.font_size = FONT_SIZE_PRESETS[(idx + 1) % FONT_SIZE_PRESETS.length];
  applyUiFromState();
  persistState();
  setStatus(`Tamaño de letra: ${state.font_size}px`);
});

btnCompact.addEventListener("click", async () => {
  rememberCurrentSize();
  state.compact_mode = !state.compact_mode;
  applyUiFromState();
  await applyWindowSizeForMode();
  persistState();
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
  if (willOpen) {
    popKeys.classList.remove("hidden");
  }
});

document.querySelectorAll(".key-btn").forEach((btn) => {
  btn.addEventListener("click", async () => {
    closeAllPopovers();
    const key = btn.dataset.key;
    const label = btn.dataset.label;
    rememberCurrentSize();
    setStatus(`Tecla ${label} enviada`);
    try {
      await invoke("inject_remote_key", { key, reopenAfter: state.keep_open });
    } catch (err) {
      setStatus(`Error tecla: ${err}`);
    }
  });
});

document.querySelectorAll(".punct-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const punct = btn.dataset.punct;
    cancelTimers();
    if (strokes.length > 0 && candidates.length > 0) {
      appendWordToBuffer(candidates[0], false);
      clearCanvasOnly();
    }
    if (phraseInput.value.endsWith(" ") && /^[,.;:?!]/.test(punct)) {
      phraseInput.value = phraseInput.value.slice(0, -1);
    }
    phraseInput.value += punct;
    lastAutoRange = null;
  });
});

document.getElementById("btn-del-word").addEventListener("click", () => {
  deleteLastWord();
});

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
  setStatus("Texto vaciado");
});

document.getElementById("btn-undo").addEventListener("click", () => {
  cancelTimers();
  if (strokes.length > 0) {
    strokes.pop();
    redrawCanvas();
    scheduleRecognize(300);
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

document.getElementById("btn-add").addEventListener("click", () => {
  cancelTimers();
  if (strokes.length > 0 && candidates.length > 0) {
    appendWordToBuffer(candidates[0], true);
    clearCanvasOnly();
    setStatus("Añadido — sigue escribiendo");
  }
});

document.getElementById("btn-copy").addEventListener("click", async () => {
  const text = collectAllText().replace(/\s+$/, "");
  if (!text) return;
  recordHistory(text);
  try {
    await invoke("copy_text", { text });
    setStatus("¡Copiado! Pega con Ctrl+V");
  } catch (err) {
    setStatus(`Error copiando: ${err}`);
  }
});

document.getElementById("btn-send").addEventListener("click", () => dispatchSend(false));
document.getElementById("btn-send-enter").addEventListener("click", () => dispatchSend(true));

document.addEventListener("click", (e) => {
  if (!e.target.closest(".popover-anchor")) {
    closeAllPopovers();
  }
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
  try {
    const loaded = await invoke("load_app_state");
    if (loaded) state = { ...state, ...loaded };
  } catch (err) {
    console.error("load_app_state:", err);
  }
  applyUiFromState();
  await applyWindowSizeForMode();
})();
