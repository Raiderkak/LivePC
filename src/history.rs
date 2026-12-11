//! Change journal: what LIVEPC changed and when, with "undo" for the reversible kinds.
//! File: %ProgramData%\LIVEPC\history.txt, one entry per line: unix|local|kind|title|payload

use std::fs;
use std::io::Write;

use crate::sys;

/// Separator inside payloads (a control character that cannot appear in names).
pub const SEP: char = '\u{1f}';

#[derive(Clone)]
pub struct Entry {
    pub unix: u64,
    pub local: String,
    /// tweak | startup | registry | drivers | info
    pub kind: String,
    pub title: String,
    pub payload: String,
}

fn path() -> String {
    format!(r"{}\LIVEPC\history.txt", sys::program_data())
}

pub fn log(kind: &str, title: &str, payload: &str) {
    let p = path();
    if let Some(dir) = std::path::Path::new(&p).parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let clean = |s: &str| s.replace(['|', '\r', '\n'], " ");
        let _ = writeln!(
            f,
            "{}|{}|{}|{}|{}",
            sys::unix_secs(),
            sys::local_time_string(),
            clean(kind),
            clean(title),
            payload.replace(['\r', '\n'], " ")
        );
    }
}

/// Newest first, at most 300 entries.
pub fn load() -> Vec<Entry> {
    let Ok(text) = fs::read_to_string(path()) else { return Vec::new() };
    let mut v: Vec<Entry> = text
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.splitn(5, '|').collect();
            if p.len() < 5 {
                return None;
            }
            Some(Entry {
                unix: p[0].parse().ok()?,
                local: p[1].into(),
                kind: p[2].into(),
                title: p[3].into(),
                payload: p[4].into(),
            })
        })
        .collect();
    v.reverse();
    v.truncate(300);
    v
}

pub fn clear() {
    let _ = fs::remove_file(path());
}

pub fn undoable(kind: &str) -> bool {
    matches!(kind, "tweak" | "startup" | "registry" | "drivers")
}
