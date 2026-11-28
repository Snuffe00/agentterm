//! Progress pane. Finds a progress markdown file (PROGRESS.md, TODO.md, …) in the
//! project a panel is in, so the frontend can show what's done and what's next.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::title::git_info;

/// Looked for in this order at the project root.
const CANDIDATES: &[&str] = &["PROGRESS.md", "TODO.md", "PLAN.md", "ROADMAP.md"];

const TEMPLATE: &str = "# Progress

<!-- Tick items with [x] when done and mark the one being worked on with [~].
     Tip: ask Claude to keep this file up to date as it works. -->

## In progress
- [~] What is being worked on right now

## Next
- [ ] What comes after that

## Done
- [x] Set up PROGRESS.md
";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressFile {
    /// Project root the file was looked for in.
    root: String,
    /// Full path of the file, or None when there is none yet.
    path: Option<String>,
    content: String,
}

/// The git work tree containing `cwd`, or `cwd` itself outside git.
fn project_root(cwd: &Path) -> PathBuf {
    git_info(cwd).map(|(root, _)| root).unwrap_or_else(|| cwd.to_path_buf())
}

#[tauri::command]
pub fn progress_read(cwd: String) -> ProgressFile {
    let root = project_root(Path::new(&cwd));
    for name in CANDIDATES {
        let path = root.join(name);
        if let Ok(content) = std::fs::read_to_string(&path) {
            return ProgressFile {
                root: root.display().to_string(),
                path: Some(path.display().to_string()),
                content,
            };
        }
    }
    ProgressFile { root: root.display().to_string(), path: None, content: String::new() }
}

/// Creates PROGRESS.md from a template at the project root (never overwrites).
#[tauri::command]
pub fn progress_create(cwd: String) -> Result<ProgressFile, String> {
    let root = project_root(Path::new(&cwd));
    let path = root.join(CANDIDATES[0]);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut f| std::io::Write::write_all(&mut f, TEMPLATE.as_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(progress_read(cwd))
}
