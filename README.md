# Agentterm

A simple macOS terminal built for coding with AI agents such as Claude Code.
Run several shells side by side, and each panel shows what the agent inside it is doing right now.

- **Multiple panels**: add panels with **＋ New panel** or ⌘T and close them with ✕. Each panel runs its own login shell.
- **Live agent status** in each panel's header, from Claude Code hooks:
  - 🟩 green: ready or done
  - 🟨 yellow: thinking or working (for example "Editing src/app.ts" or "Running npm test"). The panel also gets a yellow border when Claude is waiting for you.
  - 🟥 red: a tool failed
- **Progress pane** (**Progress** button or ⌘P): shows `PROGRESS.md` from the focused panel's project, with a bar for done / in progress / to do. It falls back to `TODO.md`, `PLAN.md` or `ROADMAP.md`, and updates live while the file changes. Use `- [x]` for done, `- [~]` for in progress and `- [ ]` for to do. If the file doesn't exist, the pane offers to create one. Tip: ask Claude to keep it up to date as it works.

Built with [Tauri](https://tauri.app) (Rust backend), [xterm.js](https://xtermjs.org) and [portable-pty](https://crates.io/crates/portable-pty).

## How it works

```
Claude Code (in a panel) ──hook──▶ ~/.agentterm/hook.sh ──HTTP POST──▶ status server (Rust) ──event──▶ panel header
```

- Each panel's shell is started with `PANEL_ID`, `AGENTTERM_PORT` and `AGENTTERM_TOKEN` in its environment.
- When the app starts, it runs a status server on a random localhost port that only accepts requests carrying the token. It also writes `~/.agentterm/hook.sh`.
- Claude Code runs the hook on each event. The hook forwards the event JSON to the status server, which turns it into a status line for the right panel. Outside Agentterm the hook exits immediately and does nothing.

## Requirements

- macOS
- [Rust](https://rustup.rs) and Node.js

## Getting started

```sh
npm install
npm run tauri dev      # run in development mode (reloads as you edit)
npm run install-app    # build a release build and install it to /Applications/Agentterm.app
```

## Enabling agent status (Claude Code hooks)

Add this to the top level of `~/.claude/settings.json`, merging it with any hooks you already have:

```json
"hooks": {
  "SessionStart":       [{ "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "UserPromptSubmit":   [{ "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "PreToolUse":         [{ "matcher": "*", "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "PostToolUse":        [{ "matcher": "*", "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "PostToolUseFailure": [{ "matcher": "*", "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "Notification":       [{ "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "Stop":               [{ "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }],
  "SessionEnd":         [{ "hooks": [{ "type": "command", "command": "$HOME/.agentterm/hook.sh", "timeout": 5 }] }]
}
```

Start Agentterm once so it writes the hook script, then start `claude` in a panel.

## Project layout

| Path | What |
|---|---|
| `src/main.ts` | Panel grid, xterm.js terminals, status rendering |
| `src/styles.css` | Styling and status colours |
| `src-tauri/src/pty.rs` | One PTY/shell per panel |
| `src/progress.ts` | Progress pane and its small markdown renderer |
| `src-tauri/src/progress.rs` | Finds and creates the progress file |
| `src-tauri/src/status.rs` | Status server, hook script, event → status text |
| `PROJEKTPLAN.md` | Original project plan (Swedish) |

## Roadmap

- Notification or sound when an agent is waiting for you
- One git worktree per agent
- Overview of all sessions
- Save and restore the panel layout
