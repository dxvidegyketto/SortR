mod watcher;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, State, WindowEvent,
};
use watcher::{save_settings_to_disk, start_watcher, AppState, Settings, SortedItem};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[tauri::command]
fn get_history(state: State<AppState>) -> Vec<SortedItem> {
    state
        .history
        .lock()
        .map(|list| list.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn save_settings(new_settings: Settings, state: State<AppState>) -> Result<Settings, String> {
    let mut s = state.settings.lock().map_err(|_| "Lock error".to_string())?;
    let trimmed_dir = new_settings.watch_dir.trim().to_string();
    if trimmed_dir.is_empty() {
        return Err("A mappa útvonala nem lehet üres.".to_string());
    }
    let _ = fs::create_dir_all(&trimmed_dir);
    let mut updated = new_settings;
    updated.watch_dir = trimmed_dir;
    save_settings_to_disk(&updated)?;
    let _ = apply_autostart(updated.launch_on_startup);
    *s = updated.clone();
    Ok(updated)
}

#[tauri::command]
fn undo_item(id: String, state: State<AppState>) -> Result<String, String> {
    let mut list = state.history.lock().map_err(|_| "Lock error".to_string())?;
    if let Some(pos) = list.iter().position(|x| x.id == id) {
        let item = list[pos].clone();
        let src = PathBuf::from(&item.new_path);
        let dst = PathBuf::from(&item.original_path);
        if src.exists() {
            fs::rename(&src, &dst).map_err(|e| e.to_string())?;
        }
        list.remove(pos);
        Ok("Visszavonva".to_string())
    } else {
        Err("Nem található".to_string())
    }
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    Command::new("explorer")
        .arg(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn pick_folder() -> Result<Option<String>, String> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.Description = 'Válaszd ki a figyelni kívánt mappát'
$dialog.ShowNewFolderButton = $true
if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    Write-Output $dialog.SelectedPath
}

#[tauri::command]
fn bulk_sort(state: State<AppState>) -> Result<usize, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Lock error".to_string())?
        .clone();
    watcher::bulk_sort_existing(&state.history, &settings)
}
"#;
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script]);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);

    let output = cmd.output().map_err(|e| e.to_string())?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

fn apply_autostart(enabled: bool) -> Result<(), String> {
    let exe_path = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = exe_path.to_string_lossy().to_string();
    let mut cmd = Command::new("reg");

    if enabled {
        cmd.args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Sortr",
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{exe_str}\""),
            "/f",
        ]);
    } else {
        cmd.args([
            "delete",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            "Sortr",
            "/f",
        ]);
    }

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);

    let _ = cmd.output().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn bulk_sort(state: State<AppState>) -> Result<usize, String> {
    let settings = state
        .settings
        .lock()
        .map_err(|_| "Lock error".to_string())?
        .clone();
    watcher::bulk_sort_existing(&state.history, &settings)
}

fn to_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[tauri::command]
fn get_thumbnail(path: String) -> Result<String, String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("A fájl nem található".to_string());
    }
    let data = fs::read(&p).map_err(|e| e.to_string())?;
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .unwrap_or_else(|| "png".to_string());
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "image/png",
    };
    Ok(format!("data:{};base64,{}", mime, to_base64(&data)))
}

#[tauri::command]
fn open_file(path: String) -> Result<(), String> {
    Command::new("explorer")
        .arg(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn copy_image_to_clipboard(path: String) -> Result<(), String> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$img = [System.Drawing.Image]::FromFile($env:SORTR_IMG_PATH)
[System.Windows.Forms.Clipboard]::SetImage($img)
$img.Dispose()
"#;
    let mut cmd = Command::new("powershell");
    cmd.env("SORTR_IMG_PATH", &path);
    cmd.args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", script]);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x0800_0000);

    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
}

#[tauri::command]
fn clear_history(state: State<AppState>) -> Result<(), String> {
    let mut list = state
        .history
        .lock()
        .map_err(|_| "Lock error".to_string())?;
    list.clear();
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let state = AppState::new();
    start_watcher(state.history.clone(), state.settings.clone());

    tauri::Builder::default()
        .manage(state)
        .setup(|app| {
            let show_item = MenuItem::with_id(app, "show", "Sortr megnyitása", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Kilépés", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            let _tray = tray_builder.build(app)?;

            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(s) = state.settings.lock() {
                    if s.start_minimized {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
         get_history,
         get_settings,
         save_settings,
         undo_item,
         open_folder,
         pick_folder,
         bulk_sort,
         get_thumbnail,
         open_file,
         copy_image_to_clipboard,
         clear_history
     ])
.run(tauri::generate_context!())
        .expect("error while running Sortr");
}