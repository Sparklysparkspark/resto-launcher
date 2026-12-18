//! Roster formatter file I/O. Reading turns any roster file into either a grid
//! of cells (spreadsheets) or plain text (CSV, pasted text, PDF); the column
//! matching happens in the frontend (src/lib/roster.js). Saving writes the
//! import file the rep picked into Downloads.

use calamine::{open_workbook_auto, Reader};
use serde::Serialize;
use std::path::{Path, PathBuf};

const MAX_ROWS: usize = 5000;
const MAX_COLS: usize = 40;
const MAX_TEXT: usize = 2_000_000;

#[derive(Serialize)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Serialize)]
pub struct RosterSource {
    /// File name without extension, used to name the output.
    pub name: String,
    pub sheets: Vec<Sheet>,
    /// For CSV / text / PDF input.
    pub text: Option<String>,
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Roster".into())
}

pub fn read(path: &str) -> Result<RosterSource, String> {
    let p = Path::new(path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = stem(p);
    match ext.as_str() {
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => {
            let mut wb = open_workbook_auto(p).map_err(|e| format!("Couldn't open the spreadsheet: {e}"))?;
            let mut sheets = vec![];
            for sheet_name in wb.sheet_names() {
                let Ok(range) = wb.worksheet_range(&sheet_name) else { continue };
                let rows: Vec<Vec<String>> = range
                    .rows()
                    .take(MAX_ROWS)
                    .map(|r| r.iter().take(MAX_COLS).map(|c| c.to_string().trim().to_string()).collect())
                    .collect();
                if rows.iter().any(|r| r.iter().any(|c| !c.is_empty())) {
                    sheets.push(Sheet { name: sheet_name, rows });
                }
            }
            if sheets.is_empty() {
                return Err("That spreadsheet looks empty.".into());
            }
            Ok(RosterSource { name, sheets, text: None })
        }
        "csv" | "tsv" | "txt" | "text" => {
            let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
            let mut text = String::from_utf8_lossy(&bytes).into_owned();
            text.truncate(MAX_TEXT);
            Ok(RosterSource { name, sheets: vec![], text: Some(text) })
        }
        "pdf" => {
            let mut text = pdf_extract::extract_text(p).map_err(|e| format!("Couldn't read text from that PDF: {e}"))?;
            if text.trim().is_empty() {
                return Err("That PDF has no text in it (it may be a scanned image). Try copying the roster out by hand.".into());
            }
            text.truncate(MAX_TEXT);
            Ok(RosterSource { name, sheets: vec![], text: Some(text) })
        }
        _ => Err("Use an Excel file (.xlsx, .xls), a .csv, or a PDF. You can also paste the roster as text.".into()),
    }
}

/// Pick a path in `dir` that doesn't overwrite anything: "Name.xlsx", "Name (2).xlsx", …
fn unique_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    let clean: String = base.chars().map(|c| if r#"/\:*?"<>|"#.contains(c) { '-' } else { c }).collect();
    let mut path = dir.join(format!("{clean}.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{clean} ({n}).{ext}"));
        n += 1;
    }
    path
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Write `rows` (first row = headers) as `format` ("xlsx" or "csv") into `dir`.
pub fn save(dir: &Path, format: &str, base_name: &str, rows: &[Vec<String>]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    match format {
        "csv" => {
            let path = unique_path(dir, base_name, "csv");
            let mut out = String::new();
            for r in rows {
                out.push_str(&r.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(","));
                out.push('\n');
            }
            std::fs::write(&path, out).map_err(|e| e.to_string())?;
            Ok(path)
        }
        "xlsx" => {
            use rust_xlsxwriter::{Format, Workbook};
            let path = unique_path(dir, base_name, "xlsx");
            let mut wb = Workbook::new();
            let ws = wb.add_worksheet();
            ws.set_name("Roster").map_err(|e| e.to_string())?;
            let bold = Format::new().set_bold();
            for (ri, r) in rows.iter().enumerate() {
                for (ci, c) in r.iter().enumerate() {
                    // Everything as text, so numbers like "00" survive.
                    let res = if ri == 0 {
                        ws.write_string_with_format(ri as u32, ci as u16, c, &bold)
                    } else {
                        ws.write_string(ri as u32, ci as u16, c)
                    };
                    res.map_err(|e| e.to_string())?;
                }
            }
            if let Some(header) = rows.first() {
                for (ci, h) in header.iter().enumerate() {
                    let _ = ws.set_column_width(ci as u16, (h.chars().count() as f64 + 4.0).max(12.0));
                }
            }
            wb.save(&path).map_err(|e| e.to_string())?;
            Ok(path)
        }
        _ => Err("Unknown format".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_xlsx_and_csv() {
        let dir = std::env::temp_dir().join(format!("resto-roster-test-{}", std::process::id()));
        let rows = vec![
            vec!["Player Name".to_string(), "Player Number".into(), "Age Group".into(), "X Size".into()],
            vec!["O'NEIL, JR".into(), "00".into(), "Youth".into(), "S".into()],
        ];
        let x = save(&dir, "xlsx", "Team: A/B", &rows).unwrap();
        assert!(x.file_name().unwrap().to_string_lossy().starts_with("Team- A-B"));
        let back = read(x.to_str().unwrap()).unwrap();
        assert_eq!(back.sheets[0].rows[1], rows[1]); // "00" kept as text
        let c = save(&dir, "csv", "Team", &rows).unwrap();
        let text = std::fs::read_to_string(&c).unwrap();
        assert!(text.contains("\"O'NEIL, JR\",00,Youth,S"));
        // Never overwrites.
        let c2 = save(&dir, "csv", "Team", &rows).unwrap();
        assert!(c2.to_string_lossy().ends_with("Team (2).csv"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

