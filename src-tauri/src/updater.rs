//! Self-update from GitHub Releases. The release workflow publishes installers
//! plus a signed `latest.json`; the app checks it at startup and every 6 hours,
//! and installs only updates signed with our key (public key in tauri.conf.json).

use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

#[derive(Clone, Serialize, Default)]
pub struct UpdateStatus {
    pub current: String,
    /// Newer version on offer, if any.
    pub available: Option<String>,
    pub notes: Option<String>,
    pub error: Option<String>,
    pub checking: bool,
}

pub fn current_version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Ask the release server whether there's a newer version. Updates the shared
/// status, the tray menu item and any open Settings window.
pub async fn check(app: &AppHandle) -> UpdateStatus {
    let mut status = UpdateStatus { current: current_version(app), ..Default::default() };
    match app.updater() {
        Ok(updater) => match updater.check().await {
            Ok(Some(update)) => {
                status.available = Some(update.version.clone());
                status.notes = update.body.clone();
            }
            Ok(None) => {}
            Err(e) => status.error = Some(friendly(&e.to_string())),
        },
        Err(e) => status.error = Some(friendly(&e.to_string())),
    }
    crate::set_update_status(app, status.clone());
    status
}

fn friendly(e: &str) -> String {
    if e.contains("404") || e.contains("Could not fetch") {
        "Couldn't reach the update server. Check your internet connection and try again.".into()
    } else {
        e.to_string()
    }
}

/// Download, verify and install the newer version, then restart into it.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let update = updater.check().await.map_err(|e| friendly(&e.to_string()))?.ok_or("You're already on the latest version.")?;
    let _ = app.emit("update-progress", "downloading");
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}

/// Check a minute after launch, then every 6 hours. Release builds only.
pub fn start_background_checks(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio_sleep(Duration::from_secs(60)).await;
        loop {
            check(&app).await;
            tokio_sleep(Duration::from_secs(6 * 60 * 60)).await;
        }
    });
}

async fn tokio_sleep(d: Duration) {
    // tauri's async runtime is tokio; avoid a direct tokio dependency.
    let (tx, rx) = tauri::async_runtime::channel::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(d);
        let _ = tx.blocking_send(());
    });
    let mut rx = rx;
    let _ = rx.recv().await;
}
