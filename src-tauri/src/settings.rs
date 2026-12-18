//! User settings: stored as JSON in the app config folder.
//! Every field has a default, so older or hand-edited files still load.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub text: String,
    /// Files pasted after the text, so they arrive as attachments. These are
    /// copies kept in the app's data folder (see `snippet_attach`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
}

impl Default for Snippet {
    fn default() -> Self {
        Self { id: String::new(), name: String::new(), keyword: String::new(), text: String::new(), attachments: vec![] }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WebSearch {
    pub id: String,
    pub keyword: String,
    pub name: String,
    /// URL with `{query}` where the typed text goes.
    pub url: String,
    pub enabled: bool,
}

impl Default for WebSearch {
    fn default() -> Self {
        Self { id: String::new(), keyword: String::new(), name: String::new(), url: String::new(), enabled: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub hotkey: String,
    pub clipboard_hotkey: String,
    pub snippet_expansion: bool,
    pub snippets: Vec<Snippet>,
    pub searches: Vec<WebSearch>,
    /// Keyword of the search offered when nothing else matches.
    pub fallback_search: String,
    pub clipboard_enabled: bool,
    pub clipboard_max: usize,
    /// Folders to index for file search. Empty = Desktop, Documents, Downloads.
    pub file_roots: Vec<String>,
    pub include_apps: bool,
    pub launch_at_login: bool,
    /// Ids of built-in searches this install has already been given, so new
    /// ones shipped in an update get added once and deleted ones stay deleted.
    #[serde(default)]
    pub seen_searches: Vec<String>,
    /// The rep's name and email, filled into {firstname}, {fullname}, {email}.
    pub your_name: String,
    pub your_email: String,
    /// Built-in snippet id -> fingerprint of the version this install was given.
    /// Lets an update change a built-in snippet's wording for reps who haven't
    /// edited it, without touching ones they have, or bringing back deleted ones.
    #[serde(default)]
    pub builtin_snippets: std::collections::BTreeMap<String, u64>,
}

/// The team's built-in snippets (src-tauri/defaults/snippets.json).
pub fn builtin_snippets() -> Vec<Snippet> {
    serde_json::from_str(include_str!("../defaults/snippets.json")).expect("defaults/snippets.json is valid")
}

/// A built-in snippet's new version, keeping files the rep attached themselves
/// (absolute paths); built-in attachments are relative to the app's resources.
fn merged(builtin: &Snippet, current: &Snippet) -> Snippet {
    let mut attachments = builtin.attachments.clone();
    for a in &current.attachments {
        if std::path::Path::new(a).is_absolute() && !attachments.contains(a) {
            attachments.push(a.clone());
        }
    }
    Snippet { attachments, ..builtin.clone() }
}

/// Stable fingerprint (FNV-1a) of a snippet's name, keyword and text.
fn fingerprint(s: &Snippet) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.name.bytes().chain([0]).chain(s.keyword.bytes()).chain([0]).chain(s.text.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    // Only mixed in when present, so snippets without attachments keep the
    // fingerprints older versions recorded.
    for a in &s.attachments {
        for b in [0u8].into_iter().chain(a.bytes()) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

fn search(keyword: &str, name: &str, url: &str) -> WebSearch {
    WebSearch { id: keyword.into(), keyword: keyword.into(), name: name.into(), url: url.into(), enabled: true }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".into(),
            clipboard_hotkey: "CmdOrCtrl+Alt+C".into(),
            snippet_expansion: true,
            snippets: vec![],
            searches: vec![
                search("price", "Price Sheet", "https://employees.resto.co/tool/price-sheet"),
                search("quote", "Quote Builder", "https://employees.resto.co/tool/quotebuilder"),
                search("stud", "Staff Studio", "https://employees.resto.co/tool/studio?search={query}&stage=&taskStatus=&paymentState=&assignee=&sort=newest&hasOpenTasks=false"),
                search("credit", "Credit Form", "https://docs.google.com/forms/d/e/1FAIpQLSdB6saJE7ET57i2fFgvpHbEaXrQ1CfRzhF6B7yBMev50te7wQ/viewform"),
                search("fill", "Add-on Form", "https://employees.resto.co/tool/forms/addon"),
                search("frf", "FRF Form", "https://employees.resto.co/tool/forms/frf"),
                search("quick", "QuickSales", "https://employees.resto.co/tool/quicksales"),
                search("g", "Google", "https://www.google.com/search?q={query}"),
                search("dhl", "DHL tracking", "https://www.dhl.com/us-en/home/tracking.html?tracking-id={query}&submit=1"),
                search("ups", "UPS tracking", "https://www.ups.com/track?tracknum={query}"),
                search("fedex", "FedEx tracking", "https://www.fedex.com/fedextrack/?trknbr={query}"),
                search("usps", "USPS tracking", "https://tools.usps.com/go/TrackConfirmAction?tLabels={query}"),
                search("maps", "Google Maps", "https://www.google.com/maps/search/{query}"),
                search("yt", "YouTube", "https://www.youtube.com/results?search_query={query}"),
            ],
            fallback_search: "g".into(),
            clipboard_enabled: true,
            clipboard_max: 200,
            file_roots: vec![],
            include_apps: true,
            launch_at_login: true,
            seen_searches: vec![],
            your_name: String::new(),
            your_email: String::new(),
            builtin_snippets: Default::default(),
        }
    }
}

impl Settings {
    pub fn load(path: &PathBuf) -> (Self, bool) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut s: Self = serde_json::from_str(&text).unwrap_or_default();
                let searches = s.add_new_default_searches();
                if s.sync_builtin_snippets() | searches {
                    let _ = s.save(path);
                }
                (s, false)
            }
            Err(_) => {
                let mut s = Self::default();
                s.add_new_default_searches();
                s.sync_builtin_snippets();
                (s, true)
            }
        }
    }

    /// Bring built-in snippets up to date. New ones are added; ones the rep
    /// hasn't edited get the new wording; edited or deleted ones are left alone.
    /// Returns true if anything changed.
    pub fn sync_builtin_snippets(&mut self) -> bool {
        let mut changed = false;
        for b in builtin_snippets() {
            let fp = fingerprint(&b);
            let given = self.builtin_snippets.get(&b.id).copied();
            if given == Some(fp) {
                continue;
            }
            let existing = self.snippets.iter_mut().find(|s| s.id == b.id);
            match (given, existing) {
                // Never given (new install, new built-in, or an old copy imported
                // with the same id): add it, or replace the old copy.
                (None, Some(s)) => *s = merged(&b, s),
                (None, None) => {
                    if !self.snippets.iter().any(|s| s.keyword == b.keyword) {
                        self.snippets.push(b.clone());
                    }
                }
                // Given before and untouched since: update the wording.
                (Some(old), Some(s)) if fingerprint(s) == old => *s = merged(&b, s),
                // Edited by the rep, or deleted: leave it.
                _ => {}
            }
            self.builtin_snippets.insert(b.id.clone(), fp);
            changed = true;
        }
        // Built-ins we've since dropped: remove the rep's copy unless they edited it.
        let current: std::collections::HashSet<String> = builtin_snippets().into_iter().map(|b| b.id).collect();
        let dropped: Vec<(String, u64)> =
            self.builtin_snippets.iter().filter(|(id, _)| !current.contains(*id)).map(|(id, fp)| (id.clone(), *fp)).collect();
        for (id, given) in dropped {
            self.snippets.retain(|s| s.id != id || fingerprint(s) != given);
            self.builtin_snippets.remove(&id);
            changed = true;
        }
        changed
    }

    /// Add built-in searches this install hasn't been given yet. Returns true if anything changed.
    pub fn add_new_default_searches(&mut self) -> bool {
        let mut changed = false;
        for d in Self::default().searches {
            if self.seen_searches.contains(&d.id) {
                continue;
            }
            if !self.searches.iter().any(|w| w.keyword.eq_ignore_ascii_case(&d.keyword)) {
                self.searches.push(d.clone());
            }
            self.seen_searches.push(d.id);
            changed = true;
        }
        changed
    }

    pub fn save(&self, path: &PathBuf) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Write to a temp file first so a crash mid-write can't corrupt settings.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Folders to index for file search.
    pub fn roots(&self) -> Vec<PathBuf> {
        if !self.file_roots.is_empty() {
            return self.file_roots.iter().map(PathBuf::from).filter(|p| p.is_dir()).collect();
        }
        let home = home_dir();
        ["Desktop", "Documents", "Downloads"].iter().map(|d| home.join(d)).filter(|p| p.is_dir()).collect()
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_fills_defaults() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Space"}"#).unwrap();
        assert_eq!(s.hotkey, "Ctrl+Space");
        assert_eq!(s.clipboard_max, 200);
        assert!(s.searches.iter().any(|w| w.keyword == "dhl"));
    }

    #[test]
    fn builtin_snippets_sync() {
        let builtins = builtin_snippets();
        assert!(builtins.len() > 40);
        assert!(builtins.iter().all(|b| !b.text.contains("Judah")));
        let mut s = Settings::default();
        assert!(s.sync_builtin_snippets());
        assert_eq!(s.snippets.len(), builtins.len());
        assert!(!s.sync_builtin_snippets()); // nothing new the second time

        // Simulate an update that rewords two built-ins: one the rep edited, one they didn't.
        let (a, b) = (builtins[1].id.clone(), builtins[2].id.clone());
        s.snippets.iter_mut().find(|x| x.id == a).unwrap().text = "my own words".into();
        for id in [&a, &b] {
            *s.builtin_snippets.get_mut(id).unwrap() ^= 1; // "given" an older version
        }
        // For b, the rep's copy equals the older version they were given (unedited).
        let sb = s.snippets.iter_mut().find(|x| x.id == b).unwrap();
        sb.text = "old shipped wording".into();
        let fp_old = fingerprint(sb);
        s.builtin_snippets.insert(b.clone(), fp_old);
        s.sync_builtin_snippets();
        assert_eq!(s.snippets.iter().find(|x| x.id == a).unwrap().text, "my own words"); // edited: kept
        assert_eq!(s.snippets.iter().find(|x| x.id == b).unwrap().text, builtins[2].text); // unedited: updated

        // Deleted stays deleted.
        s.snippets.retain(|x| x.id != b);
        s.sync_builtin_snippets();
        assert!(!s.snippets.iter().any(|x| x.id == b));

        // A built-in we stop shipping: removed if unedited, kept if edited.
        let mut s2 = Settings::default();
        s2.sync_builtin_snippets();
        let gone = Snippet { id: "retired-1".into(), name: "Old".into(), keyword: "qold".into(), text: "old".into(), ..builtins[0].clone() };
        let mine = Snippet { id: "retired-2".into(), name: "Old 2".into(), keyword: "qold2".into(), text: "old 2".into(), ..builtins[0].clone() };
        s2.builtin_snippets.insert(gone.id.clone(), fingerprint(&gone));
        s2.builtin_snippets.insert(mine.id.clone(), fingerprint(&mine));
        s2.snippets.push(gone);
        s2.snippets.push(Snippet { text: "edited".into(), ..mine });
        assert!(s2.sync_builtin_snippets());
        assert!(!s2.snippets.iter().any(|x| x.id == "retired-1"));
        assert!(s2.snippets.iter().any(|x| x.id == "retired-2"));
        assert!(!s2.builtin_snippets.contains_key("retired-1") && !s2.builtin_snippets.contains_key("retired-2"));

        // An old import with the same id (pre-sync install) is replaced, attachments kept.
        let mut old = Settings::default();
        old.snippets = vec![Snippet { id: builtins[3].id.clone(), text: "old".into(), attachments: vec![std::env::temp_dir().join("x.pdf").to_string_lossy().into_owned()], ..builtins[3].clone() }];
        old.sync_builtin_snippets();
        let got = old.snippets.iter().find(|x| x.id == builtins[3].id).unwrap();
        assert_eq!((got.text.as_str(), got.attachments.len()), (builtins[3].text.as_str(), 1 + builtins[3].attachments.len()));
    }

    #[test]
    fn new_default_searches_arrive_once() {
        // An older install: has dhl, deleted ups, never saw the Resto ones.
        let mut s = Settings { searches: vec![search("dhl", "DHL", "x"), search("mine", "Mine", "y")], ..Settings::default() };
        s.seen_searches = vec![];
        assert!(s.add_new_default_searches());
        assert!(s.searches.iter().any(|w| w.keyword == "price"));
        assert_eq!(s.searches.iter().filter(|w| w.keyword == "dhl").count(), 1);
        // Deleting one afterwards sticks.
        s.searches.retain(|w| w.keyword != "price");
        assert!(!s.add_new_default_searches());
        assert!(!s.searches.iter().any(|w| w.keyword == "price"));
    }
}

