use chrono::Local;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub watch_dir: String,
    pub include_date: bool,
    pub include_time: bool,
    pub include_app: bool,
    pub include_original: bool,
    pub sort_into_subfolders: bool,
    #[serde(default)]
    pub launch_on_startup: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default = "default_separator")]
    pub separator: String,
}

fn default_separator() -> String {
    "_".to_string()
}
impl Default for Settings {
    fn default() -> Self {
        let default_dir = std::env::var("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Pictures").join("Screenshots"))
            .unwrap_or_else(|_| PathBuf::from("."));
        let _ = fs::create_dir_all(&default_dir);
        Self {
            watch_dir: default_dir.to_string_lossy().to_string(),
            include_date: true,
            include_time: true,
            include_app: true,
            include_original: false,
            sort_into_subfolders: true,
            launch_on_startup: false,
            start_minimized: false,
            separator: "_".to_string(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    let base = std::env::var("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join(".sortr_settings.json")
}

pub fn load_settings() -> Settings {
    let path = settings_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(s) = serde_json::from_str::<Settings>(&content) {
            return s;
        }
    }
    Settings::default()
}

pub fn save_settings_to_disk(settings: &Settings) -> Result<(), String> {
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(settings_path(), json).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SortedItem {
    pub id: String,
    pub original_path: String,
    pub new_path: String,
    pub app_name: String,
    pub file_name: String,
    pub timestamp: String,
}

pub struct AppState {
    pub history: Arc<Mutex<Vec<SortedItem>>>,
    pub settings: Arc<Mutex<Settings>>,
}

impl AppState {
    pub fn new() -> Self {
        let settings = load_settings();
        let _ = fs::create_dir_all(&settings.watch_dir);
        Self {
            history: Arc::new(Mutex::new(Vec::new())),
            settings: Arc::new(Mutex::new(settings)),
        }
    }
}

pub fn get_active_app_name() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return "Other".to_string();
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return "Other".to_string();
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return "Other".to_string();
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return "Other".to_string();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        let stem = Path::new(&full)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Other");
        sanitize_name(stem)
    }
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == ' ')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Other".to_string()
    } else {
        trimmed.replace(' ', "_")
    }
}

fn is_image_file(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()).map(|s| s.to_lowercase()) {
        Some(ext) => matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp"),
        None => false,
    }
}

fn build_file_name(settings: &Settings, app_name: &str, original_stem: &str, ext: &str) -> String {
    let now = Local::now();
    let mut parts: Vec<String> = Vec::new();

    if settings.include_date {
        parts.push(now.format("%Y-%m-%d").to_string());
    }
    if settings.include_time {
        parts.push(now.format("%H-%M-%S").to_string());
    }
    if settings.include_app {
        parts.push(app_name.to_string());
    }
    if settings.include_original {
        let clean = sanitize_name(original_stem);
        if !clean.is_empty() {
            parts.push(clean);
        }
    }

    if parts.is_empty() {
        parts.push(now.format("%Y-%m-%d_%H-%M-%S").to_string());
    }

    format!("{}.{}", parts.join(&settings.separator), ext)
}

pub fn start_watcher(history: Arc<Mutex<Vec<SortedItem>>>, settings: Arc<Mutex<Settings>>) {
    std::thread::spawn(move || {
        let mut active_dir = settings
            .lock()
            .map(|s| PathBuf::from(&s.watch_dir))
            .unwrap_or_else(|_| PathBuf::from("."));

        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher: RecommendedWatcher = match notify::recommended_watcher(tx) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("Sortr watcher error: {e}");
                return;
            }
        };

        let _ = fs::create_dir_all(&active_dir);
        if let Err(e) = watcher.watch(&active_dir, RecursiveMode::NonRecursive) {
            eprintln!("Sortr watch path error ({:?}): {e}", active_dir);
        }

        loop {
            // Ha a Settings-ben megváltozott a mappa, újraindítjuk rajta a figyelést
            if let Ok(s) = settings.lock() {
                let desired = PathBuf::from(&s.watch_dir);
                if desired != active_dir && !s.watch_dir.trim().is_empty() {
                    let _ = watcher.unwatch(&active_dir);
                    let _ = fs::create_dir_all(&desired);
                    if watcher.watch(&desired, RecursiveMode::NonRecursive).is_ok() {
                        active_dir = desired;
                    }
                }
            }

            if let Ok(Ok(Event {
                kind: EventKind::Create(_),
                paths,
                ..
            })) = rx.recv_timeout(Duration::from_millis(500))
            {
                let current_settings = match settings.lock() {
                    Ok(s) => s.clone(),
                    Err(_) => continue,
                };

                for path in paths {
                    if path.parent() != Some(active_dir.as_path()) || !is_image_file(&path) {
                        continue;
                    }

                    std::thread::sleep(Duration::from_millis(600));
                    if !path.exists() {
                        continue;
                    }

                    let app_name = get_active_app_name();
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("png")
                        .to_lowercase();
                    let original_stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Screenshot")
                        .to_string();

                    let target_dir = if current_settings.sort_into_subfolders {
                        active_dir.join(&app_name)
                    } else {
                        active_dir.clone()
                    };

                    if fs::create_dir_all(&target_dir).is_err() {
                        continue;
                    }

                    let file_name =
                        build_file_name(&current_settings, &app_name, &original_stem, &ext);
                    let mut target_path = target_dir.join(&file_name);

                    let mut counter = 1;
                    while target_path.exists() {
                        let stem_only = file_name.trim_end_matches(&format!(".{ext}"));
                        target_path = target_dir.join(format!("{stem_only}_{counter}.{ext}"));
                        counter += 1;
                    }

                    if fs::rename(&path, &target_path).is_ok() {
                        let now = Local::now();
                        let item = SortedItem {
                            id: format!("{}", now.timestamp_millis()),
                            original_path: path.to_string_lossy().to_string(),
                            new_path: target_path.to_string_lossy().to_string(),
                            app_name,
                            file_name: target_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&file_name)
                                .to_string(),
                            timestamp: now.format("%H:%M:%S").to_string(),
                        };
                        if let Ok(mut list) = history.lock() {
                            list.insert(0, item);
                            if list.len() > 50 {
                                list.truncate(50);
                            }
                        }
                    }
                }
            }
        }
    });
}

pub fn bulk_sort_existing(
    history: &std::sync::Arc<std::sync::Mutex<Vec<SortedItem>>>,
    settings: &Settings,
) -> Result<usize, String> {
    let watch_path = std::path::PathBuf::from(&settings.watch_dir);
    if !watch_path.exists() {
        return Err("A figyelt mappa nem létezik.".to_string());
    }

    let entries = std::fs::read_dir(&watch_path).map_err(|e| e.to_string())?;
    let mut count = 0usize;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp") {
            continue;
        }

        let orig_stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("screenshot")
            .to_string();

        // Fájl módosítási dátumának kinyerése
        let dt: chrono::DateTime<chrono::Local> = path
            .metadata()
            .and_then(|m| m.modified())
            .map(Into::into)
            .unwrap_or_else(|_| chrono::Local::now());

        let date_str = dt.format("%Y-%m-%d").to_string();
        let time_str = dt.format("%H-%M-%S").to_string();
        let app_label = "Korábbi".to_string();

        let mut parts: Vec<String> = Vec::new();
        if settings.include_date {
            parts.push(date_str.clone());
        }
        if settings.include_time {
            parts.push(time_str.clone());
        }
        if settings.include_app {
            parts.push(app_label.clone());
        }
        if settings.include_original {
            parts.push(orig_stem.clone());
        }
        if parts.is_empty() {
            parts.push(format!("{}_{}", date_str, time_str));
        }

        let new_file_name = format!("{}.{}", parts.join(&settings.separator), ext);

        let target_dir = if settings.sort_into_subfolders {
            let sub = watch_path.join(&app_label);
            let _ = std::fs::create_dir_all(&sub);
            sub
        } else {
            watch_path.clone()
        };

        let mut target_path = target_dir.join(&new_file_name);
        if target_path == path {
            continue;
        }

        // Ütközés elkerülése
        let mut idx = 1;
        while target_path.exists() {
            let stem_only = target_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("img")
                .to_string();
            let candidate = format!("{}_{}.{}", stem_only, idx, ext);
            target_path = target_dir.join(candidate);
            idx += 1;
        }

        if std::fs::rename(&path, &target_path).is_ok() {
            let final_name = target_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&new_file_name)
                .to_string();

            if let Ok(mut list) = history.lock() {
                list.insert(
                    0,
                    SortedItem {
                        id: format!("bulk_{}_{}", dt.timestamp_millis(), count),
                        original_path: path.to_string_lossy().to_string(),
                        new_path: target_path.to_string_lossy().to_string(),
                        file_name: final_name,
                        app_name: app_label,
                        timestamp: dt.format("%Y-%m-%d %H:%M:%S").to_string(),
                    },
                );
            }
            count += 1;
        }
    }

    Ok(count)
}