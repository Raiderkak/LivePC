//! Program updates through the official `winget` tool.

use crate::sys;

#[derive(Clone)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

fn slice(row: &str, a: usize, b: Option<usize>) -> String {
    let take = b.map(|b| b.saturating_sub(a)).unwrap_or(usize::MAX);
    row.chars().skip(a).take(take).collect::<String>().trim().to_string()
}

/// Lists programs that have an update. The table is parsed by the column positions of its header,
/// so it works with any interface language of winget.
pub fn list() -> Result<Vec<Upgrade>, String> {
    let out = sys::ps(
        "if (-not (Get-Command winget -ErrorAction SilentlyContinue)) { 'NOWINGET' } else { \
         winget upgrade --accept-source-agreements --disable-interactivity | Out-String -Width 400 }",
    )?;
    if out.contains("NOWINGET") {
        return Err("winget не найден: установите «Установщик приложений» (App Installer) из Microsoft Store".into());
    }
    let lines: Vec<&str> = out.lines().collect();
    let Some(sep) = lines.iter().position(|l| {
        let t = l.trim();
        t.len() >= 10 && t.chars().all(|c| c == '-')
    }) else {
        return Ok(Vec::new()); // no table: nothing to update
    };
    if sep == 0 {
        return Ok(Vec::new());
    }
    let header: Vec<char> = lines[sep - 1].chars().collect();
    let mut starts: Vec<usize> = Vec::new();
    for i in 0..header.len() {
        if header[i] != ' ' && (i == 0 || header[i - 1] == ' ') {
            starts.push(i);
        }
    }
    if starts.len() < 4 {
        return Ok(Vec::new());
    }
    let mut v = Vec::new();
    for row in &lines[sep + 1..] {
        if row.trim().is_empty() {
            break;
        }
        let id = slice(row, starts[1], Some(starts[2]));
        if id.is_empty() || id.contains(' ') {
            continue; // summary lines such as "5 upgrades available."
        }
        v.push(Upgrade {
            name: slice(row, starts[0], Some(starts[1])),
            id,
            version: slice(row, starts[2], Some(starts[3])),
            available: slice(row, starts[3], starts.get(4).copied()),
        });
    }
    Ok(v)
}

pub fn upgrade(id: &str) -> Result<(), String> {
    sys::run(
        "winget.exe",
        &[
            "upgrade",
            "--id",
            id,
            "-e",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    )
    .map(|_| ())
}
