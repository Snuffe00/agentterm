# Agentterminal – projektplan

En enkel terminal för macOS, byggd för att koda med AI-agenter (främst Claude Code).
Flera paneler sida vid sida, och varje panel visar vad agenten i den håller på med just nu.

## Mål

- **Enkel** – ingen fullständig terminalemulator från grunden, bygg på färdiga komponenter.
- **Flera paneler sida vid sida** – lägg till och stäng paneler, varje panel kör ett eget skal.
- **Status per panel** – se direkt vad varje agent gör: kör ett verktyg, väntar på dig eller är klar.

## Teknikval

| Del | Val | Varför |
|---|---|---|
| App-ramverk | **Tauri** | Lätt, native macOS-app, Rust-backend |
| Terminalrendering | **xterm.js** | Beprövad, klarar TUI-appar som Claude Code |
| Skal/PTY | **portable-pty** (Rust-crate) | Startar ett riktigt skal per panel (node-pty fungerar bara i Electron/Node) |
| Status | **Claude Code hooks** | Stabilt, slipper tolka terminalutskrift |

Alternativ om allt ska vara Swift/native: SwiftTerm.

## Arkitektur

```
┌──────────────────────── Tauri-app ────────────────────────┐
│ Frontend (HTML/TS)                                        │
│  ┌─────────────┐ ┌─────────────┐ ┌─────────────┐          │
│  │ 🟢 Redigerar│ │ 🟡 Väntar   │ │ ✅ Klar     │ ← status │
│  │ xterm.js    │ │ xterm.js    │ │ xterm.js    │          │
│  └─────────────┘ └─────────────┘ └─────────────┘          │
│        ▲ data / tangenttryck ▼          ▲ statushändelser │
│ Backend (Rust)                          │                 │
│  - portable-pty: ett skal per panel     │                 │
│  - lokal statusserver (socket) ─────────┘                 │
└───────────────────────────────────────────────────────────┘
        ▲
        │ hook-skript skickar {panel_id, händelse, detalj}
   Claude Code (körs i varje panel)
```

- **Frontend:** CSS-grid med xterm.js-paneler, en statusrad ovanför varje panel, knapp för ny panel.
- **Backend:** startar en PTY per panel och skickar data fram och tillbaka mellan PTY och xterm.js.
- **Statuskanal:** liten lokal server (t.ex. Unix-socket eller localhost-port) som tar emot hook-händelser och skickar dem till rätt panel.
- **Panel-id:** varje panels skal startas med miljövariabeln `PANEL_ID=<n>` så att hook-skripten vet vilken panel de hör till.

## Status via Claude Code hooks

Claude Code kan köra skript vid olika händelser. De som behövs:

| Hook | När | Status i panelen |
|---|---|---|
| `PreToolUse` | Innan ett verktyg körs (Edit, Bash, Read …) | 🟢 t.ex. "Redigerar src/app.ts" |
| `Notification` | Claude väntar på dig / behöver tillstånd | 🟡 "Väntar på ditt svar" |
| `Stop` | Claude är klar med sitt svar | ✅ "Klar" |

Hook-skriptet får händelsedata som JSON på stdin (bl.a. `tool_name` och `tool_input`), läser `$PANEL_ID` och skickar en rad till statusservern.

Skiss på `.claude/settings.json` (kontrollera exakt format i Claude Codes dokumentation om hooks):

```json
{
  "hooks": {
    "PreToolUse": [
      { "matcher": "*", "hooks": [{ "type": "command", "command": "~/.agentterm/hook.sh tool" }] }
    ],
    "Notification": [
      { "hooks": [{ "type": "command", "command": "~/.agentterm/hook.sh waiting" }] }
    ],
    "Stop": [
      { "hooks": [{ "type": "command", "command": "~/.agentterm/hook.sh done" }] }
    ]
  }
}
```

## Byggordning

1. **En panel** – Tauri + xterm.js + portable-pty, ett fungerande skal där Claude Code kör.
2. **Flera paneler** – sida vid sida i ett grid, lägg till och stäng.
3. **Panel-id** – starta varje skal med `PANEL_ID=<n>`.
4. **Hooks + statusrad** – hook-skript → statusserver → statusrad i rätt panel.
5. **Finlir** – notis/ljud när en agent väntar på dig, färgad ram på den panelen.

Steg 1–2 är en kvälls jobb. Steg 3–4 är det som gör projektet unikt.

## Idéer för senare

- En git-worktree per agent så att de inte krockar med varandra.
- Översiktsvy med alla sessioner och deras status.
- Spara och återställa panel-layouten.

## Medvetet utanför scope

- Egen terminalemulering (VT100/xterm-parser, GPU-rendering) – tar månader–år och behövs inte.
