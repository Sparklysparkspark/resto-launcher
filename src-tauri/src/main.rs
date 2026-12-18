// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod expander;
mod files;
mod keyhook;
#[cfg(target_os = "macos")]
mod quicklook;
mod roster;
mod settings;
mod updater;

use clipboard::ClipStore;
use expander::Expander;
use keyhook::{KeyEvent, INJECTING};
use serde_json::Value;
use settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as _};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

const LAUNCHER: &str = "launcher";
const SETTINGS: &str = "settings";
const ROSTER: &str = "roster";
#[cfg(not(target_os = "macos"))]
const PREVIEW: &str = "preview";
const LAUNCHER_WIDTH: f64 = 700.0;

struct AppState {
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    expander: Mutex<Expander>,
    index: RwLock<Vec<files::Entry>>,
    clips: Arc<Mutex<ClipStore>>,
    /// Something for the settings window to open with (e.g. a new snippet prefilled).
    pending: Mutex<Option<Value>>,
    dragging: AtomicBool,
    launcher_visible: AtomicBool,
    launcher_mode: Mutex<String>,
    hotkey_ids: Mutex<(Option<u32>, Option<u32>)>,
    hook_started: AtomicBool,
    hotkey_errors: Mutex<Vec<String>>,
    /// The file the big preview is showing (Windows preview window pulls it on load).
    preview_target: Mutex<Option<PreviewTarget>>,
    update_status: Mutex<updater::UpdateStatus>,
    tray_update_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    /// File to load when the roster formatter opens.
    roster_pending: Mutex<Option<String>>,
}

/// Record the latest update check and reflect it in the tray menu and Settings.
fn set_update_status(app: &AppHandle, status: updater::UpdateStatus) {
    let st = state(app);
    if let Some(item) = st.tray_update_item.lock().unwrap().as_ref() {
        let text = match &status.available {
            Some(v) => format!("Install Update (v{v}) and Restart"),
            None => "Check for Updates…".to_string(),
        };
        let _ = item.set_text(text);
    }
    *st.update_status.lock().unwrap() = status.clone();
    let _ = app.emit("update-status", status);
}

/// macOS: opened straight from the installer window (or a quarantined copy
/// macOS runs from a temporary spot). Permissions granted there don't carry
/// over to the copy in Applications, so ask the rep to move it first.
#[cfg(target_os = "macos")]
fn warn_if_not_installed(app: &AppHandle) -> bool {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if !(exe.starts_with("/Volumes/") || exe.contains("/AppTranslocation/")) {
        return false;
    }
    use tauri_plugin_dialog::DialogExt;
    let app2 = app.clone();
    app.dialog()
        .message("Drag Resto Launcher into your Applications folder, then open it from there.\n\nIf you open it from the installer window, the Mac permissions you turn on won't stick.")
        .title("Move Resto Launcher to Applications")
        .show(move |_| app2.exit(0));
    true
}

/// Tray menu: install if an update is known, otherwise check and say what happened.
fn tray_update_clicked(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let known = state(&app).update_status.lock().unwrap().available.clone();
        let status = if known.is_some() { None } else { Some(updater::check(&app).await) };
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
        match status {
            Some(s) if s.available.is_none() => {
                let msg = s.error.unwrap_or_else(|| format!("You're on the latest version ({}).", s.current));
                app.dialog().message(msg).title("Resto Launcher").show(|_| {});
            }
            _ => {
                let v = state(&app).update_status.lock().unwrap().available.clone().unwrap_or_default();
                let app2 = app.clone();
                app.dialog()
                    .message(format!("Version {v} is available. Install it now? Resto Launcher will restart."))
                    .title("Update Resto Launcher")
                    .buttons(MessageDialogButtons::OkCancelCustom("Update & Restart".into(), "Later".into()))
                    .show(move |yes| {
                        if yes {
                            tauri::async_runtime::spawn(async move {
                                if let Err(e) = updater::install(&app2).await {
                                    app2.dialog().message(e).title("Update failed").show(|_| {});
                                }
                            });
                        }
                    });
            }
        }
    });
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct PreviewTarget {
    path: String,
    name: String,
    kind: String,
}

type State<'a> = tauri::State<'a, Arc<AppState>>;

fn state(app: &AppHandle) -> Arc<AppState> {
    app.state::<Arc<AppState>>().inner().clone()
}

// ------------------------------------------------------------ launcher ----

fn launcher(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LAUNCHER)
}

/// Center the launcher horizontally on the monitor under the mouse, a fifth of the way down.
fn position_on_active_monitor(app: &AppHandle, w: &WebviewWindow) {
    let Ok(cursor) = app.cursor_position() else { return };
    let Ok(monitors) = w.available_monitors() else { return };
    for m in monitors {
        let (pos, size) = (m.position(), m.size());
        let inside = cursor.x >= pos.x as f64
            && cursor.x < (pos.x + size.width as i32) as f64
            && cursor.y >= pos.y as f64
            && cursor.y < (pos.y + size.height as i32) as f64;
        if inside {
            let width = w.outer_size().map(|s| s.width as i32).unwrap_or((LAUNCHER_WIDTH * m.scale_factor()) as i32);
            let x = pos.x + (size.width as i32 - width) / 2;
            let y = pos.y + size.height as i32 / 5;
            let _ = w.set_position(PhysicalPosition::new(x, y));
            return;
        }
    }
}

fn show_launcher(app: &AppHandle, mode: &str) {
    let Some(w) = launcher(app) else { return };
    let st = state(app);
    *st.launcher_mode.lock().unwrap() = mode.to_string();
    let _ = w.set_size(LogicalSize::new(LAUNCHER_WIDTH, 72.0));
    position_on_active_monitor(app, &w);
    st.launcher_visible.store(true, Ordering::SeqCst);
    let _ = w.emit_to(LAUNCHER, "launcher-show", mode);
    #[cfg(target_os = "macos")]
    quicklook::float_over_fullscreen(w.ns_window().unwrap_or(std::ptr::null_mut()));
    let _ = w.show();
    let _ = w.set_focus();
}

fn hide_launcher_inner(app: &AppHandle) {
    preview_close_inner(app);
    let st = state(app);
    if let Some(w) = launcher(app) {
        let _ = w.hide();
    }
    st.launcher_visible.store(false, Ordering::SeqCst);
    // macOS: give focus back to the app the user was in.
    #[cfg(target_os = "macos")]
    {
        let settings_open = app.get_webview_window(SETTINGS).and_then(|w| w.is_visible().ok()).unwrap_or(false);
        if !settings_open {
            let _ = app.hide();
        }
    }
}

/// The launcher lost focus: hide it, like a menu, unless focus only moved
/// to our own Quick Look panel or came straight back.
fn hide_if_focus_left(app: &AppHandle) {
    let st = state(app);
    if !st.launcher_visible.load(Ordering::SeqCst) || st.dragging.load(Ordering::SeqCst) {
        return;
    }
    let Some(w) = launcher(app) else { return };
    if w.is_focused().unwrap_or(false) {
        return;
    }
    #[cfg(target_os = "macos")]
    if quicklook::has_focus() {
        return;
    }
    hide_without_refocus(app);
}

/// Hide because the rep went elsewhere (they're already focusing another app).
fn hide_without_refocus(app: &AppHandle) {
    preview_close_inner(app);
    if let Some(w) = launcher(app) {
        let _ = w.hide();
    }
    state(app).launcher_visible.store(false, Ordering::SeqCst);
}

/// Is this screen point inside the window? Click points are in points on
/// macOS and in pixels on Windows, so compare in the same units.
fn window_contains(w: &WebviewWindow, x: f64, y: f64) -> bool {
    if !w.is_visible().unwrap_or(false) {
        return false;
    }
    let (Ok(p), Ok(s)) = (w.outer_position(), w.outer_size()) else { return false };
    let k = if cfg!(target_os = "macos") { w.scale_factor().unwrap_or(1.0) } else { 1.0 };
    let (left, top, width, height) = (p.x as f64 / k, p.y as f64 / k, s.width as f64 / k, s.height as f64 / k);
    x >= left && x < left + width && y >= top && y < top + height
}

fn hide_if_clicked_outside(app: &AppHandle, x: f64, y: f64) {
    let st = state(app);
    if !st.launcher_visible.load(Ordering::SeqCst) || st.dragging.load(Ordering::SeqCst) {
        return;
    }
    let Some(w) = launcher(app) else { return };
    if window_contains(&w, x, y) {
        return;
    }
    #[cfg(target_os = "macos")]
    if quicklook::contains_point(x, y) {
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if app.get_webview_window(PREVIEW).is_some_and(|p| window_contains(&p, x, y)) {
        return;
    }
    hide_without_refocus(app);
}

/// Escape: close Quick Look if it's open, otherwise the launcher. Both the
/// page and the keyboard listener report it, so ignore the second report.
fn launcher_escape_inner(app: &AppHandle) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    if !state(app).launcher_visible.load(Ordering::SeqCst) {
        return;
    }
    if preview_visible(app) {
        preview_close_inner(app);
        let _ = app.emit_to(LAUNCHER, "preview-closed", ());
    } else {
        hide_launcher_inner(app);
    }
}

#[tauri::command]
fn launcher_escape(app: AppHandle) {
    launcher_escape_inner(&app);
}

fn toggle_launcher(app: &AppHandle, mode: &str) {
    let st = state(app);
    let visible = st.launcher_visible.load(Ordering::SeqCst);
    let same_mode = *st.launcher_mode.lock().unwrap() == mode;
    if visible && same_mode {
        hide_launcher_inner(app);
    } else {
        show_launcher(app, mode);
    }
}

/// Hide the launcher, then press Cmd/Ctrl+V in whatever app is now in front.
/// Where an attachment lives: absolute paths are files the rep attached;
/// relative ones (e.g. "fabrics/…jpg") ship inside the app.
fn resolve_attachment(app: &AppHandle, p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    app.path().resource_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
}

fn resolve_all(app: &AppHandle, paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| resolve_attachment(app, p).to_string_lossy().into_owned()).collect()
}

/// Paste a snippet's attached files after its text. Call with INJECTING set.
fn paste_attachments(paths: &[String]) {
    let files: Vec<String> = paths.iter().filter(|p| Path::new(p).exists()).cloned().collect();
    if files.is_empty() {
        return;
    }
    // Let the app finish taking the text paste before the clipboard changes.
    std::thread::sleep(Duration::from_millis(250));
    if clipboard::set_files(&files).is_ok() {
        std::thread::sleep(Duration::from_millis(60));
        keyhook::send_paste();
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn paste_into_front_app(app: &AppHandle) -> &'static str {
    paste_into_front_app_with(app, vec![])
}

fn paste_into_front_app_with(app: &AppHandle, attachments: Vec<String>) -> &'static str {
    hide_launcher_inner(app);
    // Even with Settings open, the paste must go to the app the user came from.
    #[cfg(target_os = "macos")]
    let _ = app.hide();
    if !keyhook::accessibility_trusted(true) {
        return "copied";
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        INJECTING.store(true, Ordering::SeqCst);
        keyhook::send_paste();
        std::thread::sleep(Duration::from_millis(60));
        if !attachments.is_empty() {
            clipboard::suppress_for(2500);
            paste_attachments(&attachments);
        }
        INJECTING.store(false, Ordering::SeqCst);
    });
    "pasted"
}

// --------------------------------------------------------- hotkeys etc ----

fn apply_hotkeys(app: &AppHandle, s: &Settings) {
    let st = state(app);
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut errors = vec![];
    let mut register = |label: &str, text: &str| -> Option<u32> {
        if text.trim().is_empty() {
            return None;
        }
        match text.parse::<Shortcut>() {
            Ok(sc) => match gs.register(sc) {
                Ok(()) => Some(sc.id()),
                Err(e) => {
                    errors.push(format!("{label} hotkey \"{text}\" could not be registered ({e}). Another app may be using it."));
                    None
                }
            },
            Err(_) => {
                errors.push(format!("{label} hotkey \"{text}\" isn't a valid shortcut."));
                None
            }
        }
    };
    let main = register("Launcher", &s.hotkey);
    let clip = register("Clipboard", &s.clipboard_hotkey);
    *st.hotkey_ids.lock().unwrap() = (main, clip);
    *st.hotkey_errors.lock().unwrap() = errors;
}

fn sync_autostart(app: &AppHandle, enabled: bool) {
    let al = app.autolaunch();
    let on = al.is_enabled().unwrap_or(false);
    if enabled && !on {
        let _ = al.enable();
    } else if !enabled && on {
        let _ = al.disable();
    }
}

fn reindex(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let st = state(&app);
        let (roots, apps) = {
            let s = st.settings.lock().unwrap();
            (s.roots(), s.include_apps)
        };
        // The bundled fabric sheets are searchable too ("snag", "mariposa"…),
        // so reps can preview, drag or attach them.
        let mut roots = roots;
        if let Ok(dir) = app.path().resource_dir() {
            let fabrics = dir.join("fabrics");
            if fabrics.is_dir() && !roots.contains(&fabrics) {
                roots.push(fabrics);
            }
        }
        let idx = files::build(&roots, apps);
        *st.index.write().unwrap() = idx;
    });
}

// ------------------------------------------------- snippet expansion ----

fn start_keyhook(app: &AppHandle) {
    let st = state(app);
    if st.hook_started.swap(true, Ordering::SeqCst) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel::<KeyEvent>();
    let worker_app = app.clone();
    std::thread::Builder::new()
        .name("expander".into())
        .spawn(move || {
            let st = state(&worker_app);
            for ev in rx {
                // While the launcher is open: Escape closes it, a click outside it hides it.
                if st.launcher_visible.load(Ordering::SeqCst) {
                    let h = worker_app.clone();
                    match ev {
                        KeyEvent::Escape => {
                            let _ = worker_app.run_on_main_thread(move || launcher_escape_inner(&h));
                        }
                        KeyEvent::Click(x, y) => {
                            let _ = worker_app.run_on_main_thread(move || hide_if_clicked_outside(&h, x, y));
                        }
                        _ => {}
                    }
                }
                let enabled = st.settings.lock().unwrap().snippet_expansion;
                let mut ex = st.expander.lock().unwrap();
                if !enabled || st.launcher_visible.load(Ordering::SeqCst) {
                    ex.reset();
                    continue;
                }
                let hit = match ev {
                    KeyEvent::Char(c) => ex.push(c),
                    KeyEvent::Backspace => {
                        ex.backspace();
                        None
                    }
                    KeyEvent::Reset | KeyEvent::Escape | KeyEvent::Click(..) => {
                        ex.reset();
                        None
                    }
                };
                drop(ex);
                if let Some(snippet) = hit {
                    let set = st.settings.lock().unwrap().clone();
                    let attachments = resolve_all(&worker_app, &snippet.attachments);
                    expand_in_place(&snippet, &set, attachments);
                }
            }
        })
        .expect("expander thread");

    #[cfg(target_os = "macos")]
    {
        let app2 = app.clone();
        let try_start = move |tx: std::sync::mpsc::Sender<KeyEvent>| {
            let _ = app2.run_on_main_thread(move || {
                if let Err(e) = keyhook::start(tx) {
                    eprintln!("snippet listener: {e}");
                }
            });
        };
        if keyhook::has_listen_access() {
            try_start(tx);
        } else {
            // Ask once, then wait for the user to tick the box in System Settings.
            keyhook::request_listen_access();
            std::thread::spawn(move || {
                while !keyhook::has_listen_access() {
                    std::thread::sleep(Duration::from_secs(3));
                }
                try_start(tx);
            });
        }
    }
    #[cfg(not(target_os = "macos"))]
    if let Err(e) = keyhook::start(tx) {
        eprintln!("snippet listener: {e}");
    }
}

/// Erase the typed keyword, paste the snippet, put the caret at {cursor},
/// then restore whatever was on the clipboard before.
fn expand_in_place(snippet: &settings::Snippet, set: &Settings, attachments: Vec<String>) {
    if !keyhook::accessibility_trusted(false) {
        return;
    }
    let saved = clipboard::save_current();
    let clip_text = match &saved {
        clipboard::Saved::Text(t) => t.clone(),
        _ => String::new(),
    };
    let me = expander::Me { name: &set.your_name, email: &set.your_email };
    let r = expander::render(&snippet.text, &clip_text, chrono::Local::now(), &set.snippets, &me);
    clipboard::suppress_for(if snippet.attachments.is_empty() { 2000 } else { 3500 });
    INJECTING.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(30));
    for _ in 0..snippet.keyword.chars().count() {
        keyhook::tap_backspace();
        std::thread::sleep(Duration::from_millis(3));
    }
    if clipboard::set_text(&r.text).is_ok() {
        std::thread::sleep(Duration::from_millis(40));
        keyhook::send_paste();
        std::thread::sleep(Duration::from_millis(100));
        for _ in 0..r.cursor_back {
            keyhook::tap_left();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    paste_attachments(&attachments);
    std::thread::sleep(Duration::from_millis(40));
    INJECTING.store(false, Ordering::SeqCst);
    // Give the target app time to read the clipboard before putting the old contents back.
    std::thread::sleep(Duration::from_millis(350));
    clipboard::restore(saved);
    clipboard::suppress_for(900);
}

// ------------------------------------------------------- big preview ----
// Shift in the launcher. macOS: the system Quick Look panel. Windows: a large
// window that never takes focus, so the launcher keeps the keyboard.

fn preview_visible(app: &AppHandle) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        quicklook::is_visible()
    }
    #[cfg(not(target_os = "macos"))]
    app.get_webview_window(PREVIEW).and_then(|w| w.is_visible().ok()).unwrap_or(false)
}

fn preview_close_inner(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        quicklook::close();
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(w) = app.get_webview_window(PREVIEW) {
        let _ = w.emit_to(PREVIEW, "preview-hide", ()); // stop any video/audio
        let _ = w.hide();
    }
}

fn preview_show(app: &AppHandle, target: PreviewTarget) -> bool {
    *state(app).preview_target.lock().unwrap() = Some(target.clone());
    let Some(l) = launcher(app) else { return false };
    #[cfg(target_os = "macos")]
    {
        let ns = l.ns_window().unwrap_or(std::ptr::null_mut());
        quicklook::show(ns, &target.path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let w = match app.get_webview_window(PREVIEW) {
            Some(w) => w,
            None => {
                // Size to most of the launcher's monitor.
                let (mut w_px, mut h_px, mut x, mut y, mut scale) = (1100.0, 760.0, 100.0, 100.0, 1.0);
                if let Ok(Some(m)) = l.current_monitor() {
                    scale = m.scale_factor();
                    let (sz, pos) = (m.size(), m.position());
                    w_px = sz.width as f64 * 0.72;
                    h_px = sz.height as f64 * 0.78;
                    x = pos.x as f64 + (sz.width as f64 - w_px) / 2.0;
                    y = pos.y as f64 + (sz.height as f64 - h_px) / 2.0;
                }
                let built = WebviewWindowBuilder::new(app, PREVIEW, WebviewUrl::App("preview.html".into()))
                    .title("Preview")
                    .decorations(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .focused(false)
                    .focusable(false)
                    .visible(false)
                    .inner_size(w_px / scale, h_px / scale)
                    .position(x / scale, y / scale)
                    .build();
                match built {
                    Ok(w) => w,
                    Err(_) => return false,
                }
            }
        };
        let _ = w.emit_to(PREVIEW, "preview-show", target);
        let _ = w.show();
        let _ = l.set_focus();
        true
    }
}

#[tauri::command]
fn preview_toggle(app: AppHandle, target: PreviewTarget) -> bool {
    if preview_visible(&app) {
        preview_close_inner(&app);
        false
    } else {
        preview_show(&app, target)
    }
}

/// Follow the launcher's selection while the preview is open.
#[tauri::command]
fn preview_update(app: AppHandle, target: PreviewTarget) -> bool {
    if !preview_visible(&app) {
        return false;
    }
    *state(&app).preview_target.lock().unwrap() = Some(target.clone());
    #[cfg(target_os = "macos")]
    return quicklook::update(&target.path);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app.emit_to(PREVIEW, "preview-show", target);
        true
    }
}

#[tauri::command]
fn preview_close(app: AppHandle) {
    preview_close_inner(&app);
}

#[tauri::command]
fn preview_current(st: State) -> Option<PreviewTarget> {
    st.preview_target.lock().unwrap().clone()
}

// ---------------------------------------------------- roster formatter ----

fn open_roster_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(ROSTER) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        let _ = w.emit_to(ROSTER, "roster-pending", ());
        return;
    }
    if let Ok(w) = WebviewWindowBuilder::new(app, ROSTER, WebviewUrl::App("roster.html".into()))
        .title("Roster Formatter")
        .inner_size(1180.0, 780.0)
        .min_inner_size(900.0, 560.0)
        .center()
        .build()
    {
        let _ = w.set_focus();
    }
}

/// Open the roster formatter, optionally with a file already loaded.
#[tauri::command]
fn open_roster(app: AppHandle, st: State, path: Option<String>) {
    *st.roster_pending.lock().unwrap() = path;
    hide_launcher_inner(&app);
    open_roster_window(&app);
}

#[tauri::command]
fn roster_pending(st: State) -> Option<String> {
    st.roster_pending.lock().unwrap().take()
}

#[tauri::command]
async fn roster_read(path: String) -> Result<roster::RosterSource, String> {
    roster::read(&path)
}

/// Save the formatted roster to Downloads and return where it went.
#[tauri::command]
async fn roster_save(app: AppHandle, format: String, name: String, rows: Vec<Vec<String>>) -> Result<String, String> {
    let dir = app.path().download_dir().unwrap_or_else(|_| settings::home_dir());
    roster::save(&dir, &format, &name, &rows).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
fn reveal_file(app: AppHandle, path: String) -> Result<(), String> {
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

// ------------------------------------------------------------ commands ----

#[tauri::command]
async fn check_for_updates(app: AppHandle) -> updater::UpdateStatus {
    updater::check(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    updater::install(&app).await
}

#[tauri::command]
fn update_status(app: AppHandle, st: State) -> updater::UpdateStatus {
    let mut s = st.update_status.lock().unwrap().clone();
    s.current = updater::current_version(&app);
    s
}

#[tauri::command]
fn get_settings(st: State) -> Settings {
    st.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(app: AppHandle, st: State, settings: Settings) -> Result<Vec<String>, String> {
    let old = st.settings.lock().unwrap().clone();
    settings.save(&st.settings_path)?;
    *st.settings.lock().unwrap() = settings.clone();
    st.expander.lock().unwrap().set_snippets(&settings.snippets);
    if old.snippets != settings.snippets {
        prune_attachments(&app, &settings);
    }
    if old.hotkey != settings.hotkey || old.clipboard_hotkey != settings.clipboard_hotkey {
        apply_hotkeys(&app, &settings);
    }
    if old.launch_at_login != settings.launch_at_login {
        sync_autostart(&app, settings.launch_at_login);
    }
    if old.file_roots != settings.file_roots || old.include_apps != settings.include_apps {
        reindex(&app);
    }
    let _ = app.emit("settings-changed", ());
    Ok(st.hotkey_errors.lock().unwrap().clone())
}

#[tauri::command]
fn hotkey_errors(st: State) -> Vec<String> {
    st.hotkey_errors.lock().unwrap().clone()
}

#[tauri::command]
fn hide_launcher(app: AppHandle) {
    hide_launcher_inner(&app);
}

/// Resize the launcher, keeping it centered horizontally where it is.
#[tauri::command]
fn resize_launcher(app: AppHandle, width: f64, height: f64) {
    let Some(w) = launcher(&app) else { return };
    let scale = w.scale_factor().unwrap_or(1.0);
    if let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) {
        let new_w = (width * scale) as i32;
        if new_w != size.width as i32 {
            let x = pos.x + (size.width as i32 - new_w) / 2;
            let _ = w.set_position(PhysicalPosition::new(x, pos.y));
        }
    }
    let _ = w.set_size(LogicalSize::new(width, height));
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
        return Err("Only web links can be opened".into());
    }
    hide_launcher_inner(&app);
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_path(app: AppHandle, path: String) -> Result<(), String> {
    hide_launcher_inner(&app);
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    hide_launcher_inner(&app);
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

#[tauri::command]
fn search_files(st: State, query: String, limit: Option<usize>) -> Vec<files::Hit> {
    files::search(&st.index.read().unwrap(), &query, limit.unwrap_or(30))
}

#[tauri::command]
fn index_size(st: State) -> usize {
    st.index.read().unwrap().len()
}

#[tauri::command]
fn reindex_files(app: AppHandle) {
    reindex(&app);
}

#[tauri::command]
async fn file_info(path: String) -> Result<files::FileInfo, String> {
    files::info(&path)
}

#[tauri::command]
async fn read_text(path: String) -> Result<String, String> {
    files::read_text(&path, 64 * 1024)
}

/// Drag a file out of the launcher into another app. Sync command = runs on
/// the main thread, which the OS drag APIs require.
#[tauri::command]
fn start_drag(app: AppHandle, window: WebviewWindow, path: String) -> Result<(), String> {
    let st = state(&app);
    st.dragging.store(true, Ordering::SeqCst);
    let icon = drag::Image::Raw(include_bytes!("../icons/32x32.png").to_vec());
    let app2 = app.clone();
    let result = drag::start_drag(
        &window,
        drag::DragItem::Files(vec![PathBuf::from(&path)]),
        icon,
        move |res, _pos| {
            state(&app2).dragging.store(false, Ordering::SeqCst);
            if matches!(res, drag::DragResult::Dropped) {
                hide_launcher_inner(&app2);
            }
        },
        drag::Options::default(),
    );
    if result.is_err() {
        st.dragging.store(false, Ordering::SeqCst);
    }
    result.map_err(|e| e.to_string())
}

#[tauri::command]
fn clip_list(st: State, filter: String) -> Vec<clipboard::ClipEntry> {
    st.clips.lock().unwrap().list(&filter, 200)
}

#[tauri::command]
fn clip_delete(st: State, id: u64) {
    st.clips.lock().unwrap().delete(id);
}

#[tauri::command]
fn clip_clear(st: State) {
    st.clips.lock().unwrap().clear();
}

/// Put a history item back on the clipboard and (optionally) paste it.
#[tauri::command]
fn clip_paste(app: AppHandle, st: State, id: u64, paste: bool) -> Result<&'static str, String> {
    let entry = st.clips.lock().unwrap().get(id).ok_or("Item no longer in history")?;
    match (&entry.text, &entry.image) {
        (Some(t), _) => clipboard::set_text(t)?,
        (None, Some(p)) => clipboard::set_image_file(p)?,
        _ => return Err("Empty item".into()),
    }
    if paste {
        Ok(paste_into_front_app(&app))
    } else {
        hide_launcher_inner(&app);
        Ok("copied")
    }
}

#[tauri::command]
fn snippet_paste(app: AppHandle, st: State, id: String) -> Result<&'static str, String> {
    let set = st.settings.lock().unwrap().clone();
    let all = &set.snippets;
    let snip = all.iter().find(|s| s.id == id).cloned().ok_or("Snippet not found")?;
    let clip_text = match clipboard::save_current() {
        clipboard::Saved::Text(t) => t,
        _ => String::new(),
    };
    let me = expander::Me { name: &set.your_name, email: &set.your_email };
    let r = expander::render(&snip.text, &clip_text, chrono::Local::now(), all, &me);
    clipboard::set_text(&r.text)?;
    Ok(paste_into_front_app_with(&app, resolve_all(&app, &snip.attachments)))
}

fn attachments_dir(app: &AppHandle) -> PathBuf {
    app.path().app_data_dir().unwrap_or_else(|_| settings::home_dir()).join("snippet-files")
}

/// Copy picked files into the app's data folder (one subfolder each, so the
/// attachment keeps its original file name) and return the stored paths.
#[tauri::command]
async fn snippet_attach(app: AppHandle, paths: Vec<String>) -> Result<Vec<String>, String> {
    let root = attachments_dir(&app);
    let mut out = vec![];
    for (i, p) in paths.iter().enumerate() {
        let src = Path::new(p);
        if !src.is_file() {
            return Err(format!("“{}” isn't a file (folders can't be attached).", src.display()));
        }
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let dir = root.join(format!("{stamp}-{i}"));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let dest = dir.join(src.file_name().ok_or("Bad file name")?);
        std::fs::copy(src, &dest).map_err(|e| format!("Couldn't copy {}: {e}", src.display()))?;
        out.push(dest.to_string_lossy().into_owned());
    }
    Ok(out)
}

/// Full path of each attachment, or null if the file is missing.
#[tauri::command]
fn resolve_attachments(app: AppHandle, paths: Vec<String>) -> Vec<Option<String>> {
    paths.iter().map(|p| {
        let r = resolve_attachment(&app, p);
        r.exists().then(|| r.to_string_lossy().into_owned())
    }).collect()
}

/// Delete stored attachment copies no snippet uses any more.
fn prune_attachments(app: &AppHandle, s: &Settings) {
    let root = attachments_dir(app);
    let Ok(entries) = std::fs::read_dir(&root) else { return };
    let used: std::collections::HashSet<PathBuf> =
        s.snippets.iter().flat_map(|x| x.attachments.iter()).filter_map(|p| Path::new(p).parent().map(Path::to_path_buf)).collect();
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && !used.contains(&p) {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}

#[tauri::command]
fn copy_text(app: AppHandle, text: String, hide: Option<bool>) -> Result<(), String> {
    clipboard::set_text(&text)?;
    if hide.unwrap_or(true) {
        hide_launcher_inner(&app);
    }
    Ok(())
}

fn open_settings_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(SETTINGS) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        let _ = w.emit_to(SETTINGS, "settings-pending", ());
        return;
    }
    let built = WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App("settings.html".into()))
        .title("Resto Launcher Settings")
        .inner_size(920.0, 660.0)
        .min_inner_size(760.0, 520.0)
        .center()
        .build();
    if let Ok(w) = built {
        let _ = w.set_focus();
    }
}

#[tauri::command]
fn open_settings(app: AppHandle, st: State, pending: Option<Value>) {
    *st.pending.lock().unwrap() = pending;
    hide_launcher_inner(&app);
    open_settings_window(&app);
}

#[tauri::command]
fn take_pending(st: State) -> Option<Value> {
    st.pending.lock().unwrap().take()
}

#[derive(serde::Serialize)]
struct Status {
    platform: &'static str,
    accessibility: bool,
    input_monitoring: bool,
    index_size: usize,
    version: String,
}

#[tauri::command]
fn status(app: AppHandle, st: State) -> Status {
    Status {
        platform: if cfg!(target_os = "macos") { "macos" } else if cfg!(windows) { "windows" } else { "linux" },
        accessibility: keyhook::accessibility_trusted(false),
        input_monitoring: keyhook::has_listen_access(),
        index_size: st.index.read().unwrap().len(),
        version: app.package_info().version.to_string(),
    }
}

#[tauri::command]
fn open_permission_settings(app: AppHandle, kind: String) {
    #[cfg(target_os = "macos")]
    {
        if kind == "accessibility" {
            keyhook::accessibility_trusted(true);
        } else {
            keyhook::request_listen_access();
        }
        let pane = if kind == "accessibility" { "Privacy_Accessibility" } else { "Privacy_ListenEvent" };
        let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
        let _ = app.opener().open_url(url, None::<&str>);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, kind);
}

/// Write snippets or searches to a JSON file in Downloads, to share with the team.
#[tauri::command]
fn export_data(app: AppHandle, st: State, kind: String) -> Result<String, String> {
    let s = st.settings.lock().unwrap().clone();
    let value = match kind.as_str() {
        // Attachments are files on this computer; exports carry the text only.
        "snippets" => serde_json::json!({ "snippets": s.snippets.iter().map(|x| settings::Snippet { attachments: vec![], ..x.clone() }).collect::<Vec<_>>() }),
        "searches" => serde_json::json!({ "searches": s.searches }),
        _ => serde_json::json!({ "snippets": s.snippets.iter().map(|x| settings::Snippet { attachments: vec![], ..x.clone() }).collect::<Vec<_>>(), "searches": s.searches }),
    };
    let dir = app.path().download_dir().unwrap_or_else(|_| settings::home_dir());
    let path = dir.join(format!("resto-launcher-{kind}.json"));
    std::fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).map_err(|e| e.to_string())?;
    let _ = app.opener().reveal_item_in_dir(&path);
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

// ---------------------------------------------------------------- main ----

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_launcher(app, "main")))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let (main, clip) = *state(app).hotkey_ids.lock().unwrap();
                    if Some(shortcut.id()) == main {
                        toggle_launcher(app, "main");
                    } else if Some(shortcut.id()) == clip {
                        toggle_launcher(app, "clipboard");
                    }
                })
                .build(),
        )
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let config_dir = app.path().app_config_dir()?;
            let data_dir = app.path().app_data_dir()?;
            let settings_path = config_dir.join("settings.json");
            let (settings, first_run) = Settings::load(&settings_path);
            if first_run {
                let _ = settings.save(&settings_path);
            }
            let mut expander = Expander::default();
            expander.set_snippets(&settings.snippets);
            let st = Arc::new(AppState {
                settings: Mutex::new(settings.clone()),
                settings_path,
                expander: Mutex::new(expander),
                index: RwLock::new(vec![]),
                clips: Arc::new(Mutex::new(ClipStore::load(&data_dir))),
                pending: Mutex::new(None),
                dragging: AtomicBool::new(false),
                launcher_visible: AtomicBool::new(false),
                launcher_mode: Mutex::new("main".into()),
                hotkey_ids: Mutex::new((None, None)),
                hook_started: AtomicBool::new(false),
                hotkey_errors: Mutex::new(vec![]),
                preview_target: Mutex::new(None),
                update_status: Mutex::new(updater::UpdateStatus::default()),
                tray_update_item: Mutex::new(None),
                roster_pending: Mutex::new(None),
            });
            app.manage(st.clone());
            let handle = app.handle().clone();

            apply_hotkeys(&handle, &settings);
            // Dev builds never register themselves to start at login.
            if first_run && !cfg!(debug_assertions) {
                sync_autostart(&handle, settings.launch_at_login);
            }

            // File index now and every 15 minutes.
            reindex(&handle);
            let h = handle.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(15 * 60));
                reindex(&h);
            });

            // Clipboard history.
            let (st2, h2) = (st.clone(), handle.clone());
            clipboard::watch(
                st.clips.clone(),
                move || {
                    let s = st2.settings.lock().unwrap();
                    (s.clipboard_enabled, s.clipboard_max)
                },
                move || {
                    let _ = h2.emit_to(LAUNCHER, "clips-changed", ());
                },
            );

            // Don't ask for permissions from a copy that isn't installed.
            #[cfg(target_os = "macos")]
            let not_installed = warn_if_not_installed(&handle);
            #[cfg(not(target_os = "macos"))]
            let not_installed = false;
            if !not_installed {
                start_keyhook(&handle);
            }
            updater::start_background_checks(&handle);

            // Tray / menu bar icon.
            let update_item = MenuItemBuilder::with_id("updates", "Check for Updates…").build(app)?;
            *st.tray_update_item.lock().unwrap() = Some(update_item.clone());
            let menu = MenuBuilder::new(app)
                .item(&MenuItemBuilder::with_id("show", "Open Launcher").build(app)?)
                .item(&MenuItemBuilder::with_id("clips", "Clipboard History").build(app)?)
                .item(&MenuItemBuilder::with_id("settings", "Settings…").build(app)?)
                .item(&update_item)
                .separator()
                .item(&MenuItemBuilder::with_id("quit", "Quit Resto Launcher").build(app)?)
                .build()?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip("Resto Launcher")
                .menu(&menu)
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_launcher(app, "main"),
                    "clips" => show_launcher(app, "clipboard"),
                    "settings" => open_settings_window(app),
                    "updates" => tray_update_clicked(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        if !cfg!(target_os = "macos") {
                            show_launcher(tray.app_handle(), "main");
                        }
                    }
                })
                .build(app)?;

            // Hide the launcher when it loses focus, like a menu.
            if let Some(w) = launcher(&handle) {
                let h = handle.clone();
                w.on_window_event(move |e| {
                    if let WindowEvent::Focused(false) = e {
                        // Opening Quick Look can briefly take focus from the launcher.
                        // Wait a moment and only hide if focus really went elsewhere.
                        let h2 = h.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(150));
                            let h3 = h2.clone();
                            let _ = h2.run_on_main_thread(move || hide_if_focus_left(&h3));
                        });
                    }
                });
            }

            if first_run && !not_installed {
                open_settings_window(&handle);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            hotkey_errors,
            hide_launcher,
            launcher_escape,
            resize_launcher,
            open_url,
            open_path,
            reveal_path,
            search_files,
            index_size,
            reindex_files,
            file_info,
            read_text,
            start_drag,
            clip_list,
            clip_delete,
            clip_clear,
            clip_paste,
            snippet_paste,
            copy_text,
            open_settings,
            take_pending,
            status,
            open_permission_settings,
            export_data,
            quit_app,
            preview_toggle,
            preview_update,
            preview_close,
            preview_current,
            check_for_updates,
            install_update,
            update_status,
            snippet_attach,
            resolve_attachments,
            open_roster,
            roster_pending,
            roster_read,
            roster_save,
            reveal_file,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Resto Launcher")
        .run(|_app, event| {
            // Keep running in the tray when the settings window is closed.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        });
}
