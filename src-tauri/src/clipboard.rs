//! Clipboard history: a background watcher records text and images, stored
//! as JSON (images as PNG files) in the app data folder.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipEntry {
    pub id: u64,
    /// "text" or "image"
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    pub ts: u64,
}

pub struct ClipStore {
    pub entries: Vec<ClipEntry>,
    path: PathBuf,
    img_dir: PathBuf,
    next_id: u64,
}

/// Until this time (ms since epoch) the watcher records nothing: used while
/// we put snippet text on the clipboard and then restore the old contents.
static SUPPRESS_UNTIL: AtomicU64 = AtomicU64::new(0);

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn suppress_for(ms: u64) {
    SUPPRESS_UNTIL.fetch_max(now_ms() + ms, Ordering::SeqCst);
}

impl ClipStore {
    pub fn load(data_dir: &PathBuf) -> Self {
        let path = data_dir.join("clipboard.json");
        let img_dir = data_dir.join("clips");
        let entries: Vec<ClipEntry> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        Self { entries, path, img_dir, next_id }
    }

    fn save(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(&self.entries) {
            let tmp = self.path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    pub fn add_text(&mut self, text: String, max: usize) {
        if text.trim().is_empty() {
            return;
        }
        if self.entries.first().and_then(|e| e.text.as_ref()) == Some(&text) {
            return;
        }
        self.entries.retain(|e| e.text.as_ref() != Some(&text));
        let entry = ClipEntry { id: self.next_id, kind: "text".into(), text: Some(text), image: None, width: 0, height: 0, ts: now_ms() };
        self.next_id += 1;
        self.entries.insert(0, entry);
        self.trim(max);
        self.save();
    }

    pub fn add_image(&mut self, width: u32, height: u32, rgba: Vec<u8>, max: usize) {
        let _ = std::fs::create_dir_all(&self.img_dir);
        let id = self.next_id;
        let file = self.img_dir.join(format!("{id}.png"));
        let Some(img) = image::RgbaImage::from_raw(width, height, rgba) else { return };
        if img.save(&file).is_err() {
            return;
        }
        self.next_id += 1;
        let entry = ClipEntry {
            id,
            kind: "image".into(),
            text: None,
            image: Some(file.to_string_lossy().into_owned()),
            width,
            height,
            ts: now_ms(),
        };
        self.entries.insert(0, entry);
        self.trim(max);
        self.save();
    }

    fn trim(&mut self, max: usize) {
        while self.entries.len() > max.max(1) {
            if let Some(old) = self.entries.pop() {
                remove_image(&old);
            }
        }
    }

    pub fn delete(&mut self, id: u64) {
        if let Some(pos) = self.entries.iter().position(|e| e.id == id) {
            remove_image(&self.entries.remove(pos));
            self.save();
        }
    }

    pub fn clear(&mut self) {
        for e in self.entries.drain(..) {
            remove_image(&e);
        }
        self.save();
    }

    pub fn list(&self, filter: &str, limit: usize) -> Vec<ClipEntry> {
        let f = filter.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|e| f.is_empty() || e.text.as_ref().is_some_and(|t| t.to_lowercase().contains(&f)))
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn get(&self, id: u64) -> Option<ClipEntry> {
        self.entries.iter().find(|e| e.id == id).cloned()
    }
}

fn remove_image(e: &ClipEntry) {
    if let Some(p) = &e.image {
        let _ = std::fs::remove_file(p);
    }
}

// ------------------------------------------------- change detection ----

/// A number the OS bumps whenever the clipboard changes. Checking it is
/// nearly free, so the watcher only reads the clipboard when it moves.
#[cfg(target_os = "macos")]
fn change_count() -> Option<i64> {
    use objc2_app_kit::NSPasteboard;
    Some(NSPasteboard::generalPasteboard().changeCount() as i64)
}

#[cfg(windows)]
fn change_count() -> Option<i64> {
    Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() } as i64)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn change_count() -> Option<i64> {
    None
}

/// Password managers mark secrets so clipboard tools skip them.
#[cfg(target_os = "macos")]
fn is_concealed() -> bool {
    use objc2_app_kit::NSPasteboard;
    let Some(types) = NSPasteboard::generalPasteboard().types() else { return false };
    types.iter().any(|t| {
        let s = t.to_string();
        s == "org.nspasteboard.ConcealedType" || s == "org.nspasteboard.TransientType" || s == "org.nspasteboard.AutoGeneratedType"
    })
}

#[cfg(windows)]
fn is_concealed() -> bool {
    use windows_sys::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
    let name: Vec<u16> = "ExcludeClipboardContentFromMonitorProcessing\0".encode_utf16().collect();
    unsafe {
        let fmt = RegisterClipboardFormatW(name.as_ptr());
        fmt != 0 && IsClipboardFormatAvailable(fmt) != 0
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn is_concealed() -> bool {
    false
}

/// Runs forever on its own thread. `on_change` is called after each new entry.
pub fn watch(
    store: std::sync::Arc<std::sync::Mutex<ClipStore>>,
    settings: impl Fn() -> (bool, usize) + Send + 'static,
    on_change: impl Fn() + Send + 'static,
) {
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let mut cb = None;
            let mut last_count = change_count();
            let mut last_text: Option<String> = None;
            loop {
                std::thread::sleep(Duration::from_millis(400));
                let (enabled, max) = settings();
                if !enabled {
                    continue;
                }
                let count = change_count();
                if count.is_some() && count == last_count {
                    continue;
                }
                last_count = count;
                if cb.is_none() {
                    cb = arboard::Clipboard::new().ok();
                }
                let Some(clip) = cb.as_mut() else { continue };
                let text = clip.get_text().ok();
                // Fallback platforms without a change counter: compare text.
                if count.is_none() && text == last_text {
                    continue;
                }
                last_text = text.clone();
                if now_ms() < SUPPRESS_UNTIL.load(Ordering::SeqCst) || is_concealed() {
                    continue;
                }
                match text {
                    Some(t) if !t.trim().is_empty() => store.lock().unwrap().add_text(t, max),
                    _ => match clip.get_image() {
                        Ok(img) if img.width > 0 && img.height > 0 => {
                            let (w, h) = (img.width as u32, img.height as u32);
                            store.lock().unwrap().add_image(w, h, img.bytes.into_owned(), max)
                        }
                        _ => continue,
                    },
                }
                on_change();
            }
        })
        .expect("clipboard thread");
}

/// What was on the clipboard, so a snippet expansion can put it back.
pub enum Saved {
    Text(String),
    Image(arboard::ImageData<'static>),
    Nothing,
}

pub fn save_current() -> Saved {
    let Ok(mut c) = arboard::Clipboard::new() else { return Saved::Nothing };
    if let Ok(t) = c.get_text() {
        return Saved::Text(t);
    }
    match c.get_image() {
        Ok(img) => Saved::Image(img.to_owned_img()),
        Err(_) => Saved::Nothing,
    }
}

pub fn restore(saved: Saved) {
    let Ok(mut c) = arboard::Clipboard::new() else { return };
    let _ = match saved {
        Saved::Text(t) => c.set_text(t),
        Saved::Image(img) => c.set_image(img),
        Saved::Nothing => c.clear(),
    };
}

pub fn set_text(text: &str) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).map_err(|e| e.to_string())
}

/// Put files on the clipboard the way Explorer/Finder "Copy" does, so pasting
/// attaches them (email, Slack, Teams) instead of inserting image pixels.
pub fn set_files(paths: &[String]) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set().file_list(paths)).map_err(|e| e.to_string())
}

pub fn set_image_file(path: &str) -> Result<(), String> {
    let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    let data = arboard::ImageData { width: w as usize, height: h as usize, bytes: img.into_raw().into() };
    arboard::Clipboard::new().and_then(|mut c| c.set_image(data)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (ClipStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("resto-clip-test-{}-{}", std::process::id(), now_ms()));
        (ClipStore::load(&dir), dir)
    }

    #[test]
    fn dedupes_and_trims() {
        let (mut s, dir) = store();
        s.add_text("a".into(), 2);
        s.add_text("b".into(), 2);
        s.add_text("a".into(), 2); // moves to top, no duplicate
        assert_eq!(s.entries.iter().map(|e| e.text.clone().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
        s.add_text("c".into(), 2);
        assert_eq!(s.entries.len(), 2);
        assert_eq!(s.list("C", 10).len(), 1);
        let reloaded = ClipStore::load(&dir);
        assert_eq!(reloaded.entries.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ignores_blank_text() {
        let (mut s, dir) = store();
        s.add_text("   \n".into(), 10);
        assert!(s.entries.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
