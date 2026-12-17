//! File and app index: a background scan of chosen folders, kept in memory
//! and searched on every keystroke.

use serde::Serialize;
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 250_000;
const MAX_DEPTH: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Folder,
    File,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    lower: String,
    pub path: String,
    pub kind: Kind,
    depth: u16,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub kind: Kind,
}

const SKIP_DIRS: &[&str] = &[
    "node_modules", "AppData", "Library", "$RECYCLE.BIN", "System Volume Information", "__pycache__",
    "venv", ".venv", "site-packages", "target", "bower_components",
];

/// Folder types that macOS shows as a single file: list them, don't open them up.
const PACKAGE_EXTS: &[&str] = &["app", "bundle", "photoslibrary", "musiclibrary", "framework", "pkg", "xcodeproj", "rtfd", "key", "pages", "numbers"];

fn entry(name: String, path: &Path, kind: Kind, depth: usize) -> Entry {
    Entry { lower: name.to_lowercase(), name, path: path.to_string_lossy().into_owned(), kind, depth: depth as u16 }
}

pub fn build(roots: &[PathBuf], include_apps: bool) -> Vec<Entry> {
    let mut out = Vec::new();
    if include_apps {
        index_apps(&mut out);
    }
    for root in roots {
        walk(root, &mut out);
    }
    out
}

fn ext_of(name: &str) -> Option<String> {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase())
}

fn walk(root: &Path, out: &mut Vec<Entry>) {
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            if out.len() >= MAX_ENTRIES {
                return;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.starts_with('~') || name == "desktop.ini" || name == "Thumbs.db" {
                continue;
            }
            let Ok(ft) = item.file_type() else { continue };
            let path = item.path();
            if ft.is_dir() {
                if SKIP_DIRS.contains(&name.as_str()) {
                    continue;
                }
                let ext = ext_of(&name);
                if ext.as_deref().is_some_and(|e| PACKAGE_EXTS.contains(&e)) {
                    let kind = if ext.as_deref() == Some("app") { Kind::App } else { Kind::File };
                    out.push(entry(name, &path, kind, depth));
                    continue;
                }
                out.push(entry(name, &path, Kind::Folder, depth));
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else {
                out.push(entry(name, &path, Kind::File, depth));
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn index_apps(out: &mut Vec<Entry>) {
    let home = crate::settings::home_dir();
    let dirs = [
        PathBuf::from("/Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        home.join("Applications"),
    ];
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if let Some(stem) = name.strip_suffix(".app") {
                out.push(entry(stem.to_string(), &item.path(), Kind::App, 0));
            }
        }
    }
}

#[cfg(windows)]
fn index_apps(out: &mut Vec<Entry>) {
    // Start Menu shortcuts are what Windows itself searches for apps.
    let mut roots = Vec::new();
    if let Some(p) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut seen = std::collections::HashSet::new();
    for root in roots {
        let mut stack = vec![(root, 0)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(read) = std::fs::read_dir(&dir) else { continue };
            for item in read.flatten() {
                let path = item.path();
                let name = item.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    if depth < 3 {
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                let lower = name.to_lowercase();
                let Some(stem) = lower.strip_suffix(".lnk").or_else(|| lower.strip_suffix(".url")) else { continue };
                if stem.contains("uninstall") || !seen.insert(stem.to_string()) {
                    continue;
                }
                let display = name[..stem.len()].to_string();
                out.push(entry(display, &path, Kind::App, 0));
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn index_apps(_out: &mut Vec<Entry>) {}

/// Score how well `name` matches the query. None = no match.
fn score(e: &Entry, q: &str, words: &[&str]) -> Option<i32> {
    let n = &e.lower;
    let base = if n == q {
        1000
    } else if n.starts_with(q) {
        800
    } else if let Some(i) = n.find(q) {
        // Match at the start of a word ("report" in "q3 sales report") beats mid-word.
        let prev = n[..i].chars().last().unwrap_or(' ');
        if !prev.is_alphanumeric() { 650 } else { 450 }
    } else if words.len() > 1 && words.iter().all(|w| n.contains(w)) {
        350
    } else if is_subsequence(q, n) && q.chars().count() >= 2 {
        // "qsr" finds "Q3 Sales Report": every letter in order.
        150
    } else {
        return None;
    };
    let kind_bonus = match e.kind {
        Kind::App => 200,
        Kind::Folder => 30,
        Kind::File => 0,
    };
    let length_penalty = (n.chars().count() as i32 - q.chars().count() as i32).min(60);
    Some(base + kind_bonus - length_penalty - e.depth as i32 * 8)
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().filter(|c| !c.is_whitespace()).all(|c| it.any(|h| h == c))
}

pub fn search(index: &[Entry], query: &str, limit: usize) -> Vec<Hit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(i32, &Entry)> = index.iter().filter_map(|e| score(e, &q, &words).map(|s| (s, e))).collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.len().cmp(&b.1.name.len())));
    scored.truncate(limit);
    scored.into_iter().map(|(_, e)| Hit { name: e.name.clone(), path: e.path.clone(), kind: e.kind }).collect()
}

#[derive(Serialize)]
pub struct FileInfo {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: u64,
    pub ext: String,
    /// For folders: the first names inside, for the preview.
    pub children: Vec<String>,
    pub child_count: usize,
}

pub fn info(path: &str) -> Result<FileInfo, String> {
    let p = Path::new(path);
    let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    let ext = ext_of(&name).unwrap_or_default();
    let (mut children, mut child_count) = (vec![], 0);
    if meta.is_dir() && ext != "app" {
        if let Ok(read) = std::fs::read_dir(p) {
            let mut names: Vec<String> = read
                .flatten()
                .map(|i| i.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect();
            child_count = names.len();
            names.sort_by_key(|n| n.to_lowercase());
            names.truncate(40);
            children = names;
        }
    }
    Ok(FileInfo { name, path: path.into(), is_dir: meta.is_dir(), size: meta.len(), modified, ext, children, child_count })
}

/// First chunk of a text file for the preview. Errors on binary content.
pub fn read_text(path: &str, max: usize) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; max];
    let n = f.read(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(n);
    if buf.contains(&0) {
        return Err("binary".into());
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, kind: Kind, depth: usize) -> Entry {
        entry(name.into(), Path::new(&format!("/x/{name}")), kind, depth)
    }

    #[test]
    fn ranking() {
        let idx = vec![
            e("old sales report.xlsx", Kind::File, 3),
            e("Sales", Kind::Folder, 1),
            e("Q3 Sales Report.pdf", Kind::File, 1),
            e("Salesforce", Kind::App, 0),
            e("wholesales.txt", Kind::File, 0),
        ];
        let names: Vec<String> = search(&idx, "sales", 10).into_iter().map(|h| h.name).collect();
        assert_eq!(names[0], "Sales"); // exact name
        assert_eq!(names[1], "Salesforce"); // apps beat ordinary prefix/contains matches
        assert!(names.iter().position(|n| n == "wholesales.txt") > names.iter().position(|n| n == "Q3 Sales Report.pdf"));
        // Multi-word and initials
        assert_eq!(search(&idx, "q3 report", 10)[0].name, "Q3 Sales Report.pdf");
        assert!(search(&idx, "qsr", 10).iter().any(|h| h.name == "Q3 Sales Report.pdf"));
        assert!(search(&idx, "   ", 10).is_empty());
    }

    #[test]
    fn walks_and_skips() {
        let root = std::env::temp_dir().join(format!("resto-files-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Proofs/node_modules/pkg")).unwrap();
        std::fs::create_dir_all(root.join("Thing.app/Contents")).unwrap();
        std::fs::write(root.join("Proofs/jersey.pdf"), b"x").unwrap();
        std::fs::write(root.join(".hidden"), b"x").unwrap();
        let idx = build(&[root.clone()], false);
        let names: Vec<&str> = idx.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"jersey.pdf"));
        assert!(names.contains(&"Proofs"));
        assert!(names.contains(&"Thing.app"));
        assert!(!names.contains(&"Contents"));
        assert!(!names.contains(&"node_modules"));
        assert!(!names.contains(&".hidden"));
        let _ = std::fs::remove_dir_all(root);
    }
}
