import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { initProgress, refreshProgress, toggleProgress } from "./progress";

type PtyEvent = { kind: "output"; data: string } | { kind: "exit" };

type AgentState = "idle" | "working" | "waiting" | "done" | "error" | "none";
interface AgentStatus {
  panelId: number;
  state: AgentState;
  detail: string;
}
interface PanelTitle {
  panelId: number;
  title: string;
  cwd: string;
}

interface Panel {
  id: number;
  el: HTMLElement;
  term: Terminal;
  titleEl: HTMLElement;
  status: HTMLElement;
  observer: ResizeObserver;
  title: string;
  cwd: string | null;
  state: AgentState;
}

/** States that mean "come look at this panel". */
const ALERT_STATES = new Set<AgentState>(["done", "waiting", "error"]);
const ALERT_HEADLINE: Partial<Record<AgentState, string>> = {
  done: "Done",
  waiting: "Needs you",
  error: "Something failed",
};

const grid = document.getElementById("grid")!;
const attentionBtn = document.getElementById("attention")!;
const appWindow = getCurrentWindow();
const panels = new Map<number, Panel>();
/** Panels needing attention, oldest first. */
const attention: number[] = [];
let focusedId: number | null = null;
let nextId = 1;

// ---------- panels ----------

async function createPanel(): Promise<void> {
  const id = nextId++;

  const el = document.createElement("section");
  el.className = "panel";
  el.innerHTML = `
    <div class="panel-header">
      <span class="panel-title">Panel ${id}</span>
      <span class="panel-status"></span>
      <button class="panel-close" title="Close panel">✕</button>
    </div>
    <div class="panel-term"></div>`;
  grid.appendChild(el);

  const term = new Terminal({
    fontFamily: "Menlo, Monaco, monospace",
    fontSize: 13,
    cursorBlink: true,
    allowProposedApi: true,
    macOptionIsMeta: true,
    theme: {
      background: "#111821",
      foreground: "#d8e1ea",
      cursor: "#4ade80",
      cursorAccent: "#111821",
      selectionBackground: "#4ade8040",
    },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(el.querySelector<HTMLElement>(".panel-term")!);
  fit.fit();

  const observer = new ResizeObserver(() => {
    fit.fit();
    invoke("pty_resize", { id, cols: term.cols, rows: term.rows }).catch(() => {});
  });

  const panel: Panel = {
    id,
    el,
    term,
    titleEl: el.querySelector<HTMLElement>(".panel-title")!,
    status: el.querySelector<HTMLElement>(".panel-status")!,
    observer,
    title: `Panel ${id}`,
    cwd: null,
    state: "none",
  };
  panels.set(id, panel);

  el.querySelector(".panel-close")!.addEventListener("click", () => closePanel(id));
  el.addEventListener("focusin", () => onPanelFocus(id));

  const onEvent = new Channel<PtyEvent>();
  onEvent.onmessage = (ev) => {
    if (ev.kind === "output") term.write(ev.data);
    else closePanel(id); // shell exited (e.g. `exit`)
  };

  term.onData((data) => invoke("pty_write", { id, data }));

  try {
    await invoke("pty_spawn", { id, cols: term.cols, rows: term.rows, onEvent });
  } catch (e) {
    term.write(`\r\nCould not start shell: ${e}\r\n`);
    return;
  }
  observer.observe(el);
  term.focus();
}

function closePanel(id: number): void {
  const panel = panels.get(id);
  if (!panel) return;
  clearAttention(id);
  panels.delete(id);
  if (focusedId === id) focusedId = null;
  panel.observer.disconnect();
  invoke("pty_kill", { id });
  panel.term.dispose();
  panel.el.remove();
  // Focus a remaining panel so typing keeps working.
  [...panels.values()].at(-1)?.term.focus();
}

function onPanelFocus(id: number): void {
  focusedId = id;
  for (const p of panels.values()) p.el.classList.toggle("focused", p.id === id);
  if (document.hasFocus()) clearAttention(id);
  refreshProgress();
}

// ---------- status & titles ----------

function setStatus({ panelId, state, detail }: AgentStatus): void {
  const panel = panels.get(panelId);
  if (!panel) return;
  const prev = panel.state;
  panel.state = state;
  panel.el.dataset.state = state;
  panel.status.textContent = state === "none" ? "" : detail;
  panel.status.title = detail;

  if (ALERT_STATES.has(state)) {
    if (state !== prev) alert(panel, detail);
  } else {
    // Agent is busy again or gone: nothing to come back for.
    clearAttention(panelId);
  }
}

function setTitle({ panelId, title, cwd }: PanelTitle): void {
  const panel = panels.get(panelId);
  if (!panel) return;
  panel.title = title;
  panel.titleEl.textContent = title;
  panel.titleEl.title = cwd;
  const moved = panel.cwd !== cwd;
  panel.cwd = cwd;
  if (moved && panelId === focusedId) refreshProgress();
}

// ---------- alerts ----------

function alert(panel: Panel, detail: string): void {
  const windowFocused = document.hasFocus();
  if (windowFocused && focusedId === panel.id) return; // you're already looking at it

  if (!attention.includes(panel.id)) attention.push(panel.id);
  panel.el.classList.add("attention");
  renderAttention();
  chime(panel.state);

  if (!windowFocused) {
    notify(`${panel.title}: ${ALERT_HEADLINE[panel.state] ?? ""}`, detail);
  }
}

function clearAttention(id: number): void {
  const i = attention.indexOf(id);
  if (i === -1) return;
  attention.splice(i, 1);
  panels.get(id)?.el.classList.remove("attention");
  renderAttention();
}

function renderAttention(): void {
  const n = attention.length;
  attentionBtn.hidden = n === 0;
  attentionBtn.textContent = `${n} need${n === 1 ? "s" : ""} you · ⌘J`;
  appWindow.setBadgeCount(n || undefined).catch(() => {});
}

function jumpToAttention(): void {
  const id = attention[0];
  if (id !== undefined) panels.get(id)?.term.focus();
}

let audio: AudioContext | null = null;
/** Short two-note chime; rising for done/waiting, falling for errors. */
function chime(state: AgentState): void {
  audio ??= new AudioContext();
  void audio.resume();
  const notes = state === "error" ? [440, 294] : state === "waiting" ? [660, 880] : [784, 1175];
  notes.forEach((freq, i) => {
    const osc = audio!.createOscillator();
    const gain = audio!.createGain();
    const t = audio!.currentTime + i * 0.12;
    osc.type = "sine";
    osc.frequency.value = freq;
    gain.gain.setValueAtTime(0.0001, t);
    gain.gain.exponentialRampToValueAtTime(0.12, t + 0.01);
    gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.3);
    osc.connect(gain).connect(audio!.destination);
    osc.start(t);
    osc.stop(t + 0.32);
  });
}

async function notify(title: string, body: string): Promise<void> {
  if (await isPermissionGranted()) sendNotification({ title, body });
}

// ---------- wiring ----------

listen<AgentStatus>("agent-status", (e) => setStatus(e.payload));
listen<PanelTitle>("panel-title", (e) => setTitle(e.payload));

// Coming back to the window counts as looking at the focused panel.
window.addEventListener("focus", () => {
  if (focusedId !== null) clearAttention(focusedId);
});

document.getElementById("new-panel")!.addEventListener("click", () => createPanel());
attentionBtn.addEventListener("click", jumpToAttention);
document.getElementById("toggle-progress")!.addEventListener("click", toggleProgress);
initProgress(() => (focusedId === null ? null : (panels.get(focusedId)?.cwd ?? null)));

window.addEventListener(
  "keydown",
  (e) => {
    if (!e.metaKey) return;
    if (e.key === "t") {
      e.preventDefault();
      createPanel();
    } else if (e.key === "j") {
      e.preventDefault();
      jumpToAttention();
    } else if (e.key === "p") {
      e.preventDefault();
      toggleProgress();
    }
  },
  { capture: true },
);

// Ask once up front so the macOS prompt doesn't interrupt you mid-task.
isPermissionGranted()
  .then(async (ok) => {
    if (!ok) await requestPermission();
  })
  .catch(() => {});

renderAttention();
createPanel();
