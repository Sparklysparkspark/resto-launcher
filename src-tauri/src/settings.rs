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
}

fn search(keyword: &str, name: &str, url: &str) -> WebSearch {
    WebSearch { id: keyword.into(), keyword: keyword.into(), name: name.into(), url: url.into(), enabled: true }
}

fn snippet(id: &str, name: &str, keyword: &str, text: &str) -> Snippet {
    Snippet { id: id.into(), name: name.into(), keyword: keyword.into(), text: text.into(), attachments: vec![] }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".into(),
            clipboard_hotkey: "CmdOrCtrl+Alt+C".into(),
            snippet_expansion: true,
            snippets: vec![
                snippet("date", "Today's date", ";date", "{longdate}"),
                snippet("thanks", "Thanks for your order", ";thx", "Hi {cursor},\n\nThanks for your order! I'll send a proof over shortly.\n\nBest,"),
            ],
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
        }
    }
}

impl Settings {
    pub fn load(path: &PathBuf) -> (Self, bool) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut s: Self = serde_json::from_str(&text).unwrap_or_default();
                if s.add_new_default_searches() {
                    let _ = s.save(path);
                }
                (s, false)
            }
            Err(_) => {
                let mut s = Self::default();
                s.add_new_default_searches();
                (s, true)
            }
        }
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
