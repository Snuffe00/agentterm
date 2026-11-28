//! Panel titles. Polls each panel shell's working directory and turns it into a
//! title like `terminal · main` (git repo · branch) or `~/Downloads`, emitting a
//! `panel-title` event whenever it changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::pty::PtyState;

const POLL: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct PanelTitle {
    panel_id: u32,
    title: String,
    cwd: String,
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut last: HashMap<u32, PanelTitle> = HashMap::new();
        loop {
            let pids = app.state::<PtyState>().shell_pids();
            last.retain(|id, _| pids.iter().any(|(p, _)| p == id));
            for (panel_id, pid) in pids {
                let Some(cwd) = process_cwd(pid) else { continue };
                let t = PanelTitle {
                    panel_id,
                    title: title_for(&cwd),
                    cwd: cwd.display().to_string(),
                };
                if last.get(&panel_id) != Some(&t) {
                    let _ = app.emit("panel-title", t.clone());
                    last.insert(panel_id, t);
                }
            }
            std::thread::sleep(POLL);
        }
    });
}

fn title_for(cwd: &Path) -> String {
    match git_info(cwd) {
        Some((root, branch)) => {
            let mut name = root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/".into());
            if let Ok(sub) = cwd.strip_prefix(&root) {
                if !sub.as_os_str().is_empty() {
                    name = format!("{name}/{}", sub.display());
                }
            }
            format!("{name} · {branch}")
        }
        None => tilde(cwd),
    }
}

/// Finds the enclosing git work tree and its current branch (or short commit
/// when detached) by reading `.git/HEAD` directly; worktrees are supported.
pub(crate) fn git_info(cwd: &Path) -> Option<(PathBuf, String)> {
    for dir in cwd.ancestors() {
        let dotgit = dir.join(".git");
        let gitdir = if dotgit.is_dir() {
            dotgit
        } else if dotgit.is_file() {
            let s = std::fs::read_to_string(&dotgit).ok()?;
            let p = PathBuf::from(s.trim().strip_prefix("gitdir:")?.trim());
            if p.is_absolute() { p } else { dir.join(p) }
        } else {
            continue;
        };
        let head = std::fs::read_to_string(gitdir.join("HEAD")).ok()?;
        let head = head.trim();
        let branch = match head.strip_prefix("ref: refs/heads/") {
            Some(b) => b.to_string(),
            None => head.chars().take(7).collect(),
        };
        return Some((dir.to_path_buf(), branch));
    }
    None
}

fn tilde(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(&home) {
            return if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~/{}", rest.display())
            };
        }
    }
    path.display().to_string()
}

#[cfg(target_os = "macos")]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    use std::ffi::CStr;
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    let n = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            (&mut info as *mut libc::proc_vnodepathinfo).cast(),
            size,
        )
    };
    if n != size {
        return None;
    }
    let path = unsafe { CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast()) };
    Some(PathBuf::from(path.to_str().ok()?))
}

#[cfg(not(target_os = "macos"))]
fn process_cwd(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_this_repo_with_branch() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (found, branch) = git_info(&root.join("src-tauri/src")).expect("inside a git repo");
        assert_eq!(found, root);
        assert!(!branch.is_empty());
        let title = title_for(&root.join("src-tauri"));
        assert!(title.ends_with(&format!("src-tauri · {branch}")), "{title}");
    }

    #[test]
    fn home_paths_use_tilde() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        assert_eq!(tilde(&home), "~");
        assert_eq!(tilde(&home.join("Downloads")), "~/Downloads");
    }

    #[test]
    fn reads_own_process_cwd() {
        let cwd = process_cwd(std::process::id()).expect("cwd");
        assert_eq!(cwd.canonicalize().unwrap(), std::env::current_dir().unwrap().canonicalize().unwrap());
    }
}
