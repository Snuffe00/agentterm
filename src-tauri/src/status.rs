//! Local status server. Claude Code hooks running inside a panel POST their event
//! JSON to `http://127.0.0.1:<port>/hook/<panel_id>`; we turn it into a short
//! status line and emit it to the frontend as an `agent-status` event.

use std::hash::{BuildHasher, RandomState};
use std::io::Read;
use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};
use tiny_http::{Request, Response, Server};

/// Passed to every panel's shell as `AGENTTERM_PORT` / `AGENTTERM_TOKEN`.
pub struct StatusServer {
    pub port: u16,
    pub token: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentStatus {
    panel_id: u32,
    /// "idle" | "working" | "waiting" | "done" | "error" | "none"
    state: &'static str,
    detail: String,
}

const HOOK_SCRIPT: &str = r#"#!/bin/sh
# Agentterm hook: forwards Claude Code hook events to the Agentterm status server.
# Written by Agentterm on startup. Does nothing outside an Agentterm panel.
if [ -z "$PANEL_ID" ] || [ -z "$AGENTTERM_PORT" ]; then
  cat >/dev/null
  exit 0
fi
curl -s -m 1 -o /dev/null -X POST \
  -H "X-Agentterm-Token: $AGENTTERM_TOKEN" \
  -H "Content-Type: application/json" \
  --data-binary @- \
  "http://127.0.0.1:$AGENTTERM_PORT/hook/$PANEL_ID" 2>/dev/null
exit 0
"#;

pub fn start(app: AppHandle) -> std::io::Result<StatusServer> {
    install_hook_script()?;

    let server = Server::http("127.0.0.1:0").map_err(std::io::Error::other)?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or_else(|| std::io::Error::other("status server has no IP address"))?;
    let token = random_token();

    let expected = token.clone();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let code = match handle(&app, &expected, &mut req) {
                Ok(()) => 204,
                Err(code) => code,
            };
            let _ = req.respond(Response::empty(code));
        }
    });

    Ok(StatusServer { port, token })
}

fn handle(app: &AppHandle, token: &str, req: &mut Request) -> Result<(), u16> {
    let authorized = req
        .headers()
        .iter()
        .any(|h| h.field.equiv("X-Agentterm-Token") && h.value.as_str() == token);
    if !authorized {
        return Err(403);
    }
    let panel_id: u32 = req
        .url()
        .strip_prefix("/hook/")
        .and_then(|id| id.parse().ok())
        .ok_or(404u16)?;

    let mut body = String::new();
    req.as_reader()
        .take(1 << 20)
        .read_to_string(&mut body)
        .map_err(|_| 400u16)?;
    let event: Value = serde_json::from_str(&body).map_err(|_| 400u16)?;

    if let Some((state, detail)) = describe(&event) {
        let _ = app.emit("agent-status", AgentStatus { panel_id, state, detail });
    }
    Ok(())
}

/// Maps a Claude Code hook event to (state, human-readable detail).
fn describe(event: &Value) -> Option<(&'static str, String)> {
    let name = event.get("hook_event_name")?.as_str()?;
    Some(match name {
        "SessionStart" => ("idle", "Ready".into()),
        "UserPromptSubmit" | "PostToolUse" => ("working", "Thinking…".into()),
        "PreToolUse" => ("working", describe_tool(event)),
        "PostToolUseFailure" => ("error", format!("Failed: {}", describe_tool(event))),
        "Notification" => (
            "waiting",
            str_field(event, "message").unwrap_or_else(|| "Waiting for you".into()),
        ),
        "Stop" => ("done", "Done".into()),
        "SessionEnd" => ("none", String::new()),
        _ => return None,
    })
}

fn describe_tool(event: &Value) -> String {
    let tool = event.get("tool_name").and_then(Value::as_str).unwrap_or("tool");
    let input = event.get("tool_input").cloned().unwrap_or(Value::Null);
    let field = |k: &str| str_field(&input, k);
    let file = || field("file_path").or_else(|| field("notebook_path")).map(|p| short_path(&p));

    let (verb, what) = match tool {
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => ("Editing", file()),
        "Read" => ("Reading", file()),
        "Bash" => ("Running", field("command").map(|c| c.lines().next().unwrap_or("").to_string())),
        "Grep" | "Glob" => ("Searching", field("pattern")),
        "WebFetch" => ("Fetching", field("url")),
        "WebSearch" => ("Searching the web", field("query")),
        "Task" | "Agent" => ("Subagent", field("description")),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" => ("Updating todo list", None),
        other => return format!("Using {other}"),
    };
    match what {
        Some(w) if !w.is_empty() => format!("{verb} {w}"),
        _ => verb.to_string(),
    }
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

/// Last two path components, e.g. `src/app.ts`.
fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.rsplit('/').take(2).collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

fn random_token() -> String {
    let a = RandomState::new().hash_one(std::time::SystemTime::now());
    let b = RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

fn install_hook_script() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::var_os("HOME").ok_or_else(|| std::io::Error::other("HOME not set"))?;
    let dir = PathBuf::from(home).join(".agentterm");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("hook.sh");
    std::fs::write(&path, HOOK_SCRIPT)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
}
