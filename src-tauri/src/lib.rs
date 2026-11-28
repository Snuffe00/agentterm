mod progress;
mod pty;
mod status;
mod title;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(pty::PtyState::default())
        .setup(|app| {
            let server = status::start(app.handle().clone())?;
            app.manage(server);
            title::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            pty::pty_spawn,
            pty::pty_write,
            pty::pty_resize,
            pty::pty_kill,
            progress::progress_read,
            progress::progress_create,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
