//! User-installed programs: list (incl. hidden ones), uninstall, leftover cleanup, Store apps.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use winreg::enums::*;

use crate::registry::{self, Issue, Target};
use crate::sys::{self, Hive};

#[derive(Clone)]
pub struct Program {
    pub name: String,
    pub publisher: String,
    pub version: String,
    /// dd.mm.yyyy or empty
    pub date: String,
    pub date_key: u32,
    pub size_kb: u64,
    pub uninstall: String,
    pub quiet: String,
    pub location: String,
    /// SystemComponent=1: Windows does not show it in "Installed apps"
    pub hidden: bool,
    pub hive: Hive,
    pub key_path: String,
}

#[derive(Clone)]
pub struct StoreApp {
    pub name: String,
    pub full_name: String,
    pub publisher: String,
}

#[derive(Clone)]
pub struct Leftover {
    pub path: String,
    pub is_reg: bool,
    pub hive: Hive,
    pub size: u64,
}

// ------------------------------------------------------------ listing

pub fn scan() -> Vec<Program> {
    let mut out: Vec<Program> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (hive, base) in [
        (Hive::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Hive::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Hive::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Ok(k) = sys::root(hive).open_subkey_with_flags(base, KEY_READ) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(sk) = k.open_subkey_with_flags(&sub, KEY_READ) else { continue };
            let s = |n: &str| sk.get_value::<String, _>(n).unwrap_or_default().trim().to_string();
            let name = s("DisplayName");
            if name.is_empty() {
                continue;
            }
            // Windows updates/patches are not programs
            if sk.get_value::<String, _>("ParentKeyName").is_ok() || !s("ReleaseType").is_empty() {
                continue;
            }
            let uninstall = s("UninstallString");
            let quiet = s("QuietUninstallString");
            if uninstall.is_empty() && quiet.is_empty() {
                continue;
            }
            let version = s("DisplayVersion");
            if !seen.insert(format!("{}|{}", name.to_lowercase(), version)) {
                continue;
            }
            let raw_date = s("InstallDate");
            let (date, date_key) = if raw_date.len() == 8 && raw_date.chars().all(|c| c.is_ascii_digit()) {
                (
                    format!("{}.{}.{}", &raw_date[6..8], &raw_date[4..6], &raw_date[0..4]),
                    raw_date.parse::<u32>().unwrap_or(0),
                )
            } else {
                (String::new(), 0)
            };
            out.push(Program {
                name,
                publisher: s("Publisher"),
                version,
                date,
                date_key,
                size_kb: sk.get_value::<u32, _>("EstimatedSize").unwrap_or(0) as u64,
                uninstall,
                quiet,
                location: s("InstallLocation"),
                hidden: sk.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1,
                hive,
                key_path: format!("{base}\\{sub}"),
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn still_installed(p: &Program) -> bool {
    sys::root(p.hive).open_subkey_with_flags(&p.key_path, KEY_READ).is_ok()
}

/// Runs the program's own uninstaller and waits until it exits.
pub fn uninstall(p: &Program, quiet: bool) -> Result<i32, String> {
    let cmd = if quiet && !p.quiet.is_empty() {
        p.quiet.clone()
    } else if !p.uninstall.is_empty() {
        p.uninstall.clone()
    } else {
        p.quiet.clone()
    };
    sys::run_cmdline(&cmd)
}

// ------------------------------------------------------------ leftovers

const GENERIC: [&str; 14] = [
    "microsoft", "windows", "common", "commonfiles", "programs", "packages", "intel", "nvidia", "amd", "google",
    "apple", "temp", "microsoftedge", "windowsapps",
];

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// "Mozilla Firefox (x64 ru) 120.0" -> "Mozilla Firefox"
fn base_name(name: &str) -> String {
    let cut = name.split('(').next().unwrap_or(name);
    let words: Vec<&str> = cut
        .split_whitespace()
        .take_while(|w| !w.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false))
        .collect();
    words.join(" ")
}

fn roots() -> Vec<String> {
    let mut v = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramData", "LOCALAPPDATA", "APPDATA"] {
        if let Ok(p) = std::env::var(var) {
            v.push(p);
        }
    }
    if let Ok(p) = std::env::var("LOCALAPPDATA") {
        v.push(format!(r"{p}\Programs"));
    }
    v
}

/// A folder may be deleted only if it sits INSIDE one of the known roots (never a root itself).
fn is_safe_folder(path: &str) -> bool {
    let pl = path.to_lowercase().replace('/', "\\");
    if pl.contains("..") {
        return false;
    }
    let last = pl.rsplit('\\').next().unwrap_or("");
    if GENERIC.contains(&norm(last).as_str()) {
        return false;
    }
    roots().iter().any(|r| {
        let rl = r.to_lowercase();
        pl.starts_with(&format!("{rl}\\")) && pl.len() > rl.len() + 1
    })
}

fn dir_size(p: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                total += md.len();
            }
        }
    }
    total
}

/// Folders and registry keys that clearly belong to the removed program (exact name match only).
pub fn scan_leftovers(p: &Program) -> Vec<Leftover> {
    let mut out: Vec<Leftover> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let target = norm(&base_name(&p.name));
    if target.len() < 4 || GENERIC.contains(&target.as_str()) {
        return out;
    }

    let loc = p.location.trim().trim_matches('"').to_string();
    if !loc.is_empty() && Path::new(&loc).is_dir() && is_safe_folder(&loc) && seen.insert(loc.to_lowercase()) {
        out.push(Leftover { path: loc.clone(), is_reg: false, hive: Hive::Hklm, size: dir_size(Path::new(&loc)) });
    }
    for root in roots() {
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            if !e.path().is_dir() {
                continue;
            }
            let child = e.path().display().to_string();
            let nm = e.file_name().to_string_lossy().to_string();
            if norm(&nm) == target && is_safe_folder(&child) && seen.insert(child.to_lowercase()) {
                let size = dir_size(&e.path());
                out.push(Leftover { path: child, is_reg: false, hive: Hive::Hklm, size });
            }
        }
    }
    for (hive, base) in [
        (Hive::Hkcu, r"Software"),
        (Hive::Hklm, r"SOFTWARE"),
        (Hive::Hklm, r"SOFTWARE\WOW6432Node"),
    ] {
        let Ok(k) = sys::root(hive).open_subkey_with_flags(base, KEY_READ) else { continue };
        for sub in k.enum_keys().flatten() {
            if norm(&sub) == target {
                out.push(Leftover { path: format!("{base}\\{sub}"), is_reg: true, hive, size: 0 });
            }
        }
    }
    out
}

/// Deletes folders (permanently) and registry keys (with a .reg backup first).
pub fn delete_leftovers(list: &[Leftover]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut issues: Vec<Issue> = Vec::new();
    for l in list {
        if l.is_reg {
            issues.push(Issue {
                category: "Остатки программ",
                title: l.path.clone(),
                detail: String::new(),
                target: Target::Key { hive: l.hive, path: l.path.clone() },
            });
        } else if !is_safe_folder(&l.path) {
            lines.push(format!("  пропущено (небезопасный путь): {}", l.path));
        } else {
            match fs::remove_dir_all(&l.path) {
                Ok(()) => lines.push(format!("  папка удалена: {}", l.path)),
                Err(e) => lines.push(format!("  не удалось удалить {}: {e}", l.path)),
            }
        }
    }
    if !issues.is_empty() {
        match registry::clean(&issues) {
            Ok(rep) => {
                lines.push(format!("  записей реестра удалено: {} (бэкап: {})", rep.deleted, rep.backup_dir));
                for f in rep.failed {
                    lines.push(format!("  не удалось: {f}"));
                }
            }
            Err(e) => lines.push(format!("  реестр: {e}")),
        }
    }
    lines
}

// ------------------------------------------------------------ Store apps

const STORE_SCAN: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
Get-AppxPackage -AllUsers | Where-Object {
  (-not $_.IsFramework) -and (-not $_.NonRemovable) -and ([string]$_.SignatureKind -eq 'Store') -and ($_.Publisher -notmatch 'CN=Microsoft')
} | Sort-Object Name -Unique | ForEach-Object {
  [string]$_.Name + '|' + [string]$_.PackageFullName + '|' + (([string]$_.Publisher) -replace '\|', '/')
}
"#;

pub fn scan_store() -> Vec<StoreApp> {
    sys::ps(STORE_SCAN)
        .map(|o| {
            o.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .filter_map(|l| {
                    let p: Vec<&str> = l.split('|').collect();
                    if p.len() >= 3 {
                        Some(StoreApp { name: p[0].into(), full_name: p[1].into(), publisher: p[2].into() })
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn remove_store(app: &StoreApp) -> String {
    let script = format!(
        "try {{ Remove-AppxPackage -Package '{}' -AllUsers -ErrorAction Stop; 'OK' }} catch {{ 'ERR ' + $_.Exception.Message }}",
        app.full_name.replace('\'', "")
    );
    match sys::ps(&script) {
        Ok(o) if o.trim().ends_with("OK") => format!("  готово: {}", app.name),
        Ok(o) => format!("  ошибка: {}", o.trim().trim_start_matches("ERR ")),
        Err(e) => format!("  ошибка запуска PowerShell: {e}"),
    }
}
