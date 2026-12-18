//! Snippet expansion logic, independent of the OS keyboard hook.
//!
//! The hook feeds typed characters into `Expander::push`. When the recent
//! characters end with a snippet keyword, `push` returns that snippet so the
//! caller can erase the keyword and paste the expanded text.

use crate::settings::Snippet;
use chrono::{DateTime, Local};

const MAX_BUFFER: usize = 64;

#[derive(Default)]
pub struct Expander {
    buffer: String,
    /// Sorted longest keyword first so ";sig2" wins over ";sig".
    snippets: Vec<Snippet>,
}

impl Expander {
    pub fn set_snippets(&mut self, snippets: &[Snippet]) {
        let mut list: Vec<Snippet> = snippets.iter().filter(|s| !s.keyword.trim().is_empty()).cloned().collect();
        list.sort_by(|a, b| b.keyword.chars().count().cmp(&a.keyword.chars().count()));
        self.snippets = list;
        self.buffer.clear();
    }

    /// Feed one typed character. Returns a snippet when its keyword was just completed.
    pub fn push(&mut self, c: char) -> Option<Snippet> {
        self.buffer.push(c);
        if self.buffer.chars().count() > MAX_BUFFER {
            let cut = self.buffer.char_indices().nth(self.buffer.chars().count() - MAX_BUFFER).map(|(i, _)| i).unwrap_or(0);
            self.buffer.drain(..cut);
        }
        let hit = self.snippets.iter().find(|s| self.buffer.ends_with(&s.keyword)).cloned();
        if hit.is_some() {
            self.buffer.clear();
        }
        hit
    }

    pub fn backspace(&mut self) {
        self.buffer.pop();
    }

    /// Called for anything that moves the caret or changes focus (arrows,
    /// Enter, mouse clicks, shortcuts): the typed run is no longer contiguous.
    pub fn reset(&mut self) {
        self.buffer.clear();
    }
}

/// Snippet text with placeholders filled in, plus how many characters the
/// caret must move left afterwards to land on `{cursor}`.
pub struct Rendered {
    pub text: String,
    pub cursor_back: usize,
}

/// Replace `{snippet:KEYWORD}` with that snippet's text (Alfred-compatible),
/// so shared blocks like an email header are written once. Nested up to 5 deep;
/// unknown keywords are left as typed.
pub fn resolve_nested(text: &str, snippets: &[Snippet], depth: usize) -> String {
    const OPEN: &str = "{snippet:";
    if depth > 5 || !text.contains(OPEN) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        let after = &rest[start + OPEN.len()..];
        match after.find('}') {
            Some(end) => {
                let kw = &after[..end];
                match snippets.iter().find(|s| s.keyword == kw) {
                    Some(sn) => out.push_str(&resolve_nested(&sn.text, snippets, depth + 1)),
                    None => out.push_str(&rest[start..start + OPEN.len() + end + 1]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The rep's own details from Settings, for {firstname}, {fullname} and {email}.
#[derive(Default)]
pub struct Me<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

pub fn render(template: &str, clipboard: &str, now: DateTime<Local>, snippets: &[Snippet], me: &Me) -> Rendered {
    let full = me.name.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = full.split(' ').next().unwrap_or("");
    let text = resolve_nested(template, snippets, 0)
        .replace("{fullname}", &full)
        .replace("{firstname}", first)
        .replace("{email}", me.email.trim())
        .replace("{longdate}", &now.format("%B %-d, %Y").to_string())
        .replace("{datetime}", &now.format("%-m/%-d/%Y %-I:%M %p").to_string())
        .replace("{date}", &now.format("%-m/%-d/%Y").to_string())
        .replace("{time}", &now.format("%-I:%M %p").to_string())
        .replace("{clipboard}", clipboard);
    match text.find("{cursor}") {
        Some(at) => {
            let before = &text[..at];
            let after = &text[at + "{cursor}".len()..];
            let after = after.replace("{cursor}", "");
            Rendered { cursor_back: after.chars().count(), text: format!("{before}{after}") }
        }
        None => Rendered { text, cursor_back: 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn snip(keyword: &str, text: &str) -> Snippet {
        Snippet { id: keyword.into(), name: keyword.into(), keyword: keyword.into(), text: text.into(), attachments: vec![] }
    }

    #[test]
    fn rep_details() {
        let now = Local.with_ymd_and_hms(2026, 12, 17, 9, 5, 0).unwrap();
        let me = Me { name: "  Pat  Example ", email: "pat@example.com" };
        let all = [snip("qsig", "- {firstname}")];
        let r = render("This is {firstname}. Ask for {fullname} at {email}\n{snippet:qsig}", "", now, &all, &me);
        assert_eq!(r.text, "This is Pat. Ask for Pat Example at pat@example.com\n- Pat");
    }

    fn typed(e: &mut Expander, s: &str) -> Option<Snippet> {
        let mut last = None;
        for c in s.chars() {
            last = e.push(c);
        }
        last
    }

    #[test]
    fn matches_keyword_at_end_of_typing() {
        let mut e = Expander::default();
        e.set_snippets(&[snip(";thx", "Thanks!")]);
        assert!(typed(&mut e, "hello ;th").is_none());
        assert_eq!(e.push('x').unwrap().text, "Thanks!");
        // Buffer cleared after a match: typing "x" again must not re-fire.
        assert!(e.push('x').is_none());
    }

    #[test]
    fn longest_keyword_wins() {
        let mut e = Expander::default();
        e.set_snippets(&[snip("sig", "short"), snip(";sig", "long")]);
        assert_eq!(typed(&mut e, ";sig").unwrap().text, "long");
    }

    #[test]
    fn backspace_and_reset() {
        let mut e = Expander::default();
        e.set_snippets(&[snip(";a", "A")]);
        typed(&mut e, ";b");
        e.backspace();
        assert!(e.push('a').is_some());
        typed(&mut e, ";");
        e.reset();
        assert!(e.push('a').is_none());
    }

    #[test]
    fn empty_keywords_ignored() {
        let mut e = Expander::default();
        e.set_snippets(&[snip("", "never")]);
        assert!(typed(&mut e, "anything").is_none());
    }

    #[test]
    fn long_typing_keeps_working() {
        let mut e = Expander::default();
        e.set_snippets(&[snip(";é", "accent")]);
        typed(&mut e, &"ü".repeat(500));
        assert!(typed(&mut e, ";é").is_some());
    }

    #[test]
    fn placeholders_and_cursor() {
        let now = Local.with_ymd_and_hms(2026, 12, 7, 15, 4, 0).unwrap();
        let r = render("Hi {cursor}, on {date} ({longdate}) at {time}: {clipboard}", "ABC", now, &[], &Me::default());
        assert_eq!(r.text, "Hi , on 12/7/2026 (December 7, 2026) at 3:04 PM: ABC");
        assert_eq!(r.cursor_back, r.text.chars().count() - 3);
        let plain = render("no cursor", "", now, &[], &Me::default());
        assert_eq!(plain.cursor_back, 0);
    }

    #[test]
    fn nested_snippets() {
        let all = [snip("qtop", "Hi there!"), snip("qmid", "{snippet:qtop} Middle"), snip("qloop", "{snippet:qloop}")];
        let now = Local.with_ymd_and_hms(2026, 12, 7, 15, 4, 0).unwrap();
        let r = render("{snippet:qmid}\n{snippet:missing}\n{snippet:qtop", "", now, &all, &Me::default());
        assert_eq!(r.text, "Hi there! Middle\n{snippet:missing}\n{snippet:qtop");
        // Self-reference stops instead of looping forever.
        assert!(render("{snippet:qloop}", "", now, &all, &Me::default()).text.len() < 100);
    }
}
