//! One pseudo-terminal per panel. Each panel's shell gets `PANEL_ID=<id>` in its
//! environment so Claude Code hook scripts can report which panel they belong to.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Mutex;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::State;

use crate::status::StatusServer;

struct Pty {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    shell_pid: Option<u32>,
}

#[derive(Default)]
pub struct PtyState {
    ptys: Mutex<HashMap<u32, Pty>>,
}

impl PtyState {
    /// (panel id, shell pid) for every live panel.
    pub fn shell_pids(&self) -> Vec<(u32, u32)> {
        self.ptys
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(id, p)| p.shell_pid.map(|pid| (*id, pid)))
            .collect()
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PtyEvent {
    Output { data: String },
    Exit,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
}

#[tauri::command]
pub fn pty_spawn(
    state: State<'_, PtyState>,
    status: State<'_, StatusServer>,
    id: u32,
    cols: u16,
    rows: u16,
    on_event: Channel<PtyEvent>,
) -> Result<(), String> {
    let pair = native_pty_system()
        .openpty(size(cols, rows))
        .map_err(|e| e.to_string())?;

    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut cmd = CommandBuilder::new(shell);
    cmd.arg("-l");
    cmd.env("PANEL_ID", id.to_string());
    cmd.env("AGENTTERM_PORT", status.port.to_string());
    cmd.env("AGENTTERM_TOKEN", &status.token);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "agentterm");
    // Apps launched from Finder/Spotlight get no LANG; without it the shell and
    // TUIs like Claude Code fall back to ASCII.
    if std::env::var_os("LANG").is_none() {
        cmd.env("LANG", "en_US.UTF-8");
    }
    if let Some(home) = std::env::var_os("HOME") {
        cmd.cwd(home);
    }

    let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    let shell_pid = child.process_id();
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

    std::thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        // Bytes of a UTF-8 sequence that was split across two reads.
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let valid_up_to = match std::str::from_utf8(&pending) {
                        Ok(_) => pending.len(),
                        Err(e) if e.error_len().is_none() => e.valid_up_to(),
                        Err(_) => pending.len(), // truly invalid bytes: let lossy handle them
                    };
                    let rest = pending.split_off(valid_up_to);
                    let data = String::from_utf8_lossy(&pending).into_owned();
                    pending = rest;
                    if !data.is_empty() && on_event.send(PtyEvent::Output { data }).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = on_event.send(PtyEvent::Exit);
    });

    state
        .ptys
        .lock()
        .unwrap()
        .insert(id, Pty { master: pair.master, writer, child, shell_pid });
    Ok(())
}

#[tauri::command]
pub fn pty_write(state: State<'_, PtyState>, id: u32, data: String) -> Result<(), String> {
    let mut ptys = state.ptys.lock().unwrap();
    let pty = ptys.get_mut(&id).ok_or("no such panel")?;
    pty.writer.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    pty.writer.flush().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_resize(state: State<'_, PtyState>, id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let ptys = state.ptys.lock().unwrap();
    let pty = ptys.get(&id).ok_or("no such panel")?;
    pty.master.resize(size(cols, rows)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_kill(state: State<'_, PtyState>, id: u32) {
    if let Some(mut pty) = state.ptys.lock().unwrap().remove(&id) {
        let _ = pty.child.kill();
        let _ = pty.child.wait();
    }
}
