/**
 * Progress pane: renders the focused project's PROGRESS.md (or TODO.md, …) and
 * keeps it live while the pane is open. Checkboxes drive the summary bar:
 * `- [x]` done, `- [~]` (or `[-]`, `[/]`) in progress, `- [ ]` to do.
 */
import { invoke } from "@tauri-apps/api/core";

interface ProgressFile {
  root: string;
  path: string | null;
  content: string;
}

type Item = "done" | "doing" | "todo";
const POLL_MS = 1500;

const pane = document.getElementById("progress")!;
const body = pane.querySelector<HTMLElement>(".progress-body")!;
const fileEl = pane.querySelector<HTMLElement>(".progress-file")!;
const summary = pane.querySelector<HTMLElement>(".progress-summary")!;

let getCwd: () => string | null = () => null;
let timer: number | undefined;
let lastKey = "";

export function initProgress(cwdOfFocusedPanel: () => string | null): void {
  getCwd = cwdOfFocusedPanel;
  pane.querySelector(".progress-close")!.addEventListener("click", toggleProgress);
}

export function toggleProgress(): void {
  pane.hidden = !pane.hidden;
  document.getElementById("toggle-progress")!.classList.toggle("active", !pane.hidden);
  clearInterval(timer);
  if (!pane.hidden) {
    refreshProgress();
    timer = window.setInterval(refreshProgress, POLL_MS);
  }
}

/** Re-reads the file; call when the focused panel or its directory changes. */
export async function refreshProgress(): Promise<void> {
  if (pane.hidden) return;
  const cwd = getCwd();
  if (!cwd) return show(null, "Focus a panel to see its project's progress.");
  let file: ProgressFile;
  try {
    file = await invoke<ProgressFile>("progress_read", { cwd });
  } catch (e) {
    return show(null, `Could not read progress: ${e}`);
  }
  const key = `${file.path}\n${file.content}`;
  if (key === lastKey) return;
  lastKey = key;

  if (!file.path) {
    show(null, "");
    body.innerHTML = `
      <p class="progress-empty">No PROGRESS.md in <code>${esc(tilde(file.root))}</code>.</p>
      <button class="progress-create">Create PROGRESS.md</button>`;
    body.querySelector("button")!.addEventListener("click", async () => {
      try {
        await invoke("progress_create", { cwd });
      } catch (e) {
        body.insertAdjacentHTML("beforeend", `<p class="progress-empty">${esc(String(e))}</p>`);
      }
      lastKey = "";
      refreshProgress();
    });
    return;
  }

  const { html, counts } = render(file.content);
  show(file.path, "");
  body.innerHTML = html;
  renderSummary(counts);
}

function show(path: string | null, message: string): void {
  fileEl.textContent = path ? tilde(path) : "";
  fileEl.title = path ?? "";
  summary.hidden = true;
  if (message) {
    lastKey = "";
    body.innerHTML = `<p class="progress-empty">${esc(message)}</p>`;
  }
}

function renderSummary(c: Record<Item, number>): void {
  const total = c.done + c.doing + c.todo;
  summary.hidden = total === 0;
  if (!total) return;
  const pct = (n: number) => `${(n / total) * 100}%`;
  summary.innerHTML = `
    <div class="progress-bar">
      <span class="seg done" style="width:${pct(c.done)}"></span>
      <span class="seg doing" style="width:${pct(c.doing)}"></span>
    </div>
    <div class="progress-counts">
      <span class="done">${c.done} done</span>
      <span class="doing">${c.doing} in progress</span>
      <span class="todo">${c.todo} to do</span>
      <span class="pct">${Math.round((c.done / total) * 100)}%</span>
    </div>`;
}

// ---------- minimal markdown ----------

/** Small, escape-everything markdown renderer covering what progress files use. */
function render(md: string): { html: string; counts: Record<Item, number> } {
  const counts: Record<Item, number> = { done: 0, doing: 0, todo: 0 };
  const out: string[] = [];
  let para: string[] = [];
  let code: string[] | null = null;

  const flush = () => {
    if (para.length) out.push(`<p>${inline(para.join(" "))}</p>`);
    para = [];
  };

  const text = md.replace(/<!--[\s\S]*?-->/g, "");
  for (const raw of text.split("\n")) {
    if (code) {
      if (/^\s*```/.test(raw)) {
        out.push(`<pre>${esc(code.join("\n"))}</pre>`);
        code = null;
      } else code.push(raw);
      continue;
    }
    const line = raw.trimEnd();
    let m: RegExpMatchArray | null;

    if (/^\s*```/.test(line)) {
      flush();
      code = [];
    } else if (!line.trim()) {
      flush();
    } else if ((m = line.match(/^(#{1,6})\s+(.*)$/))) {
      flush();
      const n = m[1].length;
      out.push(`<h${n}>${inline(m[2])}</h${n}>`);
    } else if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      flush();
      out.push("<hr>");
    } else if ((m = line.match(/^(\s*)[-*+]\s+\[([ xX~\/-])\]\s*(.*)$/))) {
      flush();
      const kind: Item = /[xX]/.test(m[2]) ? "done" : m[2] === " " ? "todo" : "doing";
      counts[kind]++;
      out.push(
        `<div class="md-task ${kind}" style="--indent:${indent(m[1])}"><span class="box"></span><span>${inline(m[3])}</span></div>`,
      );
    } else if ((m = line.match(/^(\s*)([-*+]|\d+[.)])\s+(.*)$/))) {
      flush();
      const bullet = /\d/.test(m[2]) ? esc(m[2]) : "•";
      out.push(
        `<div class="md-li" style="--indent:${indent(m[1])}"><span class="bullet">${bullet}</span><span>${inline(m[3])}</span></div>`,
      );
    } else if ((m = line.match(/^>\s?(.*)$/))) {
      flush();
      out.push(`<blockquote>${inline(m[1])}</blockquote>`);
    } else if (line.trimStart().startsWith("|")) {
      flush();
      if (!/^\s*\|[\s:|-]+\|\s*$/.test(line)) out.push(`<div class="md-row">${inline(line)}</div>`);
    } else {
      para.push(line.trim());
    }
  }
  if (code) out.push(`<pre>${esc(code.join("\n"))}</pre>`);
  flush();
  return { html: out.join(""), counts };
}

function indent(ws: string): number {
  return Math.floor(ws.replace(/\t/g, "  ").length / 2);
}

function inline(s: string): string {
  return esc(s)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/~~([^~]+)~~/g, "<del>$1</del>")
    .replace(/(^|[^*])\*([^*\s][^*]*)\*/g, "$1<em>$2</em>")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '<span class="md-link">$1</span>');
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

function tilde(path: string): string {
  return path.replace(/^\/Users\/[^/]+/, "~");
}
