//! Tiny persistent settings file: %ProgramData%\LIVEPC\settings.txt (key=value per line).

use std::fs;

use crate::sys;

fn path() -> String {
    format!(r"{}\LIVEPC\settings.txt", sys::program_data())
}

pub fn get(key: &str) -> Option<String> {
    let text = fs::read_to_string(path()).ok()?;
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        if k.trim() == key {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

pub fn set(key: &str, value: &str) {
    let p = path();
    if let Some(dir) = std::path::Path::new(&p).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut lines: Vec<String> = fs::read_to_string(&p)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.split_once('=').map(|(k, _)| k.trim() != key).unwrap_or(true))
        .map(|l| l.to_string())
        .collect();
    lines.push(format!("{key}={value}"));
    let _ = fs::write(&p, lines.join("\n") + "\n");
}
