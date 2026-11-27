import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";

type PtyEvent = { kind: "output"; data: string } | { kind: "exit" };

type AgentState = "idle" | "working" | "waiting" | "done" | "error" | "none";
interface AgentStatus {
  panelId: number;
  state: AgentState;
  detail: string;
}

interface Panel {
  id: number;
  el: HTMLElement;
  term: Terminal;
  status: HTMLElement;
  observer: ResizeObserver;
}

const grid = document.getElementById("grid")!;
const panels = new Map<number, Panel>();
let nextId = 1;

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
    theme: { background: "#111214" },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(el.querySelector<HTMLElement>(".panel-term")!);
  fit.fit();

  const status = el.querySelector<HTMLElement>(".panel-status")!;
  const observer = new ResizeObserver(() => {
    fit.fit();
    invoke("pty_resize", { id, cols: term.cols, rows: term.rows }).catch(() => {});
  });

  const panel: Panel = { id, el, term, status, observer };
  panels.set(id, panel);

  el.querySelector(".panel-close")!.addEventListener("click", () => closePanel(id));
  el.addEventListener("focusin", () => setFocused(id));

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
  panels.delete(id);
  panel.observer.disconnect();
  invoke("pty_kill", { id });
  panel.term.dispose();
  panel.el.remove();
  // Focus a remaining panel so typing keeps working.
  const last = [...panels.values()].at(-1);
  last?.term.focus();
}

function setFocused(id: number): void {
  for (const p of panels.values()) p.el.classList.toggle("focused", p.id === id);
}

function setStatus({ panelId, state, detail }: AgentStatus): void {
  const panel = panels.get(panelId);
  if (!panel) return;
  panel.el.dataset.state = state;
  panel.status.textContent = state === "none" ? "" : detail;
  panel.status.title = detail;
}

listen<AgentStatus>("agent-status", (e) => setStatus(e.payload));

document.getElementById("new-panel")!.addEventListener("click", () => createPanel());

window.addEventListener(
  "keydown",
  (e) => {
    if (e.metaKey && e.key === "t") {
      e.preventDefault();
      createPanel();
    }
  },
  { capture: true },
);

createPanel();
