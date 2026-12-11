//! Conservative registry cleaner.
//!
//! Only entries whose *target file provably does not exist* are reported (on a drive that exists),
//! plus duplicate autorun entries and optional history lists. Before anything is deleted the affected
//! keys are exported to .reg files, so every change can be rolled back.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use winreg::enums::*;
use winreg::RegKey;

use crate::sys::{self, Hive};

pub const CAT_DLL: &str = "Отсутствующие общие DLL";
pub const CAT_APPPATH: &str = "Пути приложений (App Paths)";
pub const CAT_UNINSTALL: &str = "Остатки удалённых программ";
pub const CAT_STARTUP: &str = "Автозагрузка: битые и повторяющиеся записи";
pub const CAT_MUI: &str = "Кэш MUI (имена программ, которых нет)";
pub const CAT_HISTORY: &str = "История (по желанию)";

#[derive(Clone)]
pub enum Target {
    Value { hive: Hive, path: String, name: String },
    Key { hive: Hive, path: String },
    ClearValues { hive: Hive, path: String },
}

#[derive(Clone)]
pub struct Issue {
    pub category: &'static str,
    pub title: String,
    pub detail: String,
    pub target: Target,
}

pub struct Report {
    pub deleted: usize,
    pub failed: Vec<String>,
    pub backup_dir: String,
}

// ------------------------------------------------------------ helpers

fn open(h: Hive, path: &str) -> Option<RegKey> {
    sys::root(h).open_subkey_with_flags(path, KEY_READ).ok()
}

fn is_abs(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

/// True only when the path is absolute, its drive exists, and the file itself does not.
pub fn path_missing(raw: &str) -> bool {
    let p = sys::expand_env(raw.trim().trim_matches('"'));
    if p.contains('%') || !is_abs(&p) {
        return false;
    }
    let drive = format!("{}:\\", &p[..1]);
    Path::new(&drive).exists() && !Path::new(&p).exists()
}

/// Extract the executable path from a command line ("C:\a b\x.exe" /s  or  C:\x.exe /s).
pub fn target_exe(cmd: &str) -> Option<String> {
    let c = cmd.trim();
    if let Some(rest) = c.strip_prefix('"') {
        return rest.find('"').map(|i| rest[..i].to_string());
    }
    let lower = c.to_ascii_lowercase();
    lower.find(".exe").map(|i| c[..i + 4].to_string())
}

fn str_val(k: &RegKey, name: &str) -> Option<String> {
    k.get_value::<String, _>(name).ok().filter(|s| !s.trim().is_empty())
}

// ------------------------------------------------------------ scanning

pub fn scan() -> Vec<Issue> {
    let mut out = Vec::new();
    scan_shared_dlls(&mut out);
    scan_app_paths(&mut out);
    scan_uninstall(&mut out);
    scan_startup(&mut out);
    scan_mui(&mut out);
    scan_history(&mut out);
    out
}

fn scan_shared_dlls(out: &mut Vec<Issue>) {
    for base in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\SharedDLLs",
    ] {
        let Some(k) = open(Hive::Hklm, base) else { continue };
        for (name, _) in k.enum_values().flatten() {
            if path_missing(&name) {
                out.push(Issue {
                    category: CAT_DLL,
                    title: name.clone(),
                    detail: "Файл не найден на диске".into(),
                    target: Target::Value { hive: Hive::Hklm, path: base.into(), name },
                });
            }
        }
    }
}

fn scan_app_paths(out: &mut Vec<Issue>) {
    for (hive, base) in [
        (Hive::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
        (Hive::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths"),
        (Hive::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\App Paths"),
    ] {
        let Some(k) = open(hive, base) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(sk) = k.open_subkey_with_flags(&sub, KEY_READ) else { continue };
            let Some(def) = str_val(&sk, "") else { continue };
            let Some(exe) = target_exe(&def) else { continue };
            if path_missing(&exe) {
                out.push(Issue {
                    category: CAT_APPPATH,
                    title: sub.clone(),
                    detail: format!("Не найден: {exe}"),
                    target: Target::Key { hive, path: format!("{base}\\{sub}") },
                });
            }
        }
    }
}

fn scan_uninstall(out: &mut Vec<Issue>) {
    for (hive, base) in [
        (Hive::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Hive::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Hive::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Some(k) = open(hive, base) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(sk) = k.open_subkey_with_flags(&sub, KEY_READ) else { continue };
            let Some(unins) = str_val(&sk, "UninstallString") else { continue };
            let Some(exe) = target_exe(&unins) else { continue };
            if !path_missing(&exe) {
                continue;
            }
            // If the program folder still exists, leave the entry alone.
            if let Some(loc) = str_val(&sk, "InstallLocation") {
                if !path_missing(&loc) && Path::new(sys::expand_env(loc.trim().trim_matches('"')).as_str()).exists() {
                    continue;
                }
            }
            let name = str_val(&sk, "DisplayName").unwrap_or_else(|| sub.clone());
            out.push(Issue {
                category: CAT_UNINSTALL,
                title: name,
                detail: format!("Деинсталлятор не найден: {exe}"),
                target: Target::Key { hive, path: format!("{base}\\{sub}") },
            });
        }
    }
}

fn scan_startup(out: &mut Vec<Issue>) {
    let mut seen: HashMap<String, String> = HashMap::new();
    for (hive, base) in [
        (Hive::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
        (Hive::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
        (Hive::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Run"),
    ] {
        let Some(k) = open(hive, base) else { continue };
        for (name, _) in k.enum_values().flatten() {
            let Some(cmd) = str_val(&k, &name) else { continue };
            let target = Target::Value { hive, path: base.into(), name: name.clone() };
            if let Some(exe) = target_exe(&cmd) {
                if path_missing(&exe) {
                    out.push(Issue {
                        category: CAT_STARTUP,
                        title: name,
                        detail: format!("Файл автозапуска не найден: {exe}"),
                        target,
                    });
                    continue;
                }
            }
            let key = cmd.trim().to_ascii_lowercase();
            if let Some(first) = seen.get(&key) {
                out.push(Issue {
                    category: CAT_STARTUP,
                    title: name,
                    detail: format!("Дубликат записи «{first}» (та же команда)"),
                    target,
                });
            } else {
                seen.insert(key, name);
            }
        }
    }
}

fn scan_mui(out: &mut Vec<Issue>) {
    let base = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
    let Some(k) = open(Hive::Hkcu, base) else { return };
    for (name, _) in k.enum_values().flatten() {
        let file = name
            .strip_suffix(".FriendlyAppName")
            .or_else(|| name.strip_suffix(".ApplicationCompany"))
            .unwrap_or(&name);
        if path_missing(file) {
            out.push(Issue {
                category: CAT_MUI,
                title: file.to_string(),
                detail: "Программы уже нет на диске".into(),
                target: Target::Value { hive: Hive::Hkcu, path: base.into(), name: name.clone() },
            });
        }
    }
}

fn scan_history(out: &mut Vec<Issue>) {
    let base = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
    for (sub, title) in [
        ("RunMRU", "История окна «Выполнить» (Win+R)"),
        ("TypedPaths", "История путей, введённых в Проводнике"),
        ("WordWheelQuery", "История поиска в Проводнике"),
    ] {
        let path = format!("{base}\\{sub}");
        let Some(k) = open(Hive::Hkcu, &path) else { continue };
        let n = k.enum_values().flatten().count();
        if n > 0 {
            out.push(Issue {
                category: CAT_HISTORY,
                title: title.into(),
                detail: format!("Записей: {n}"),
                target: Target::ClearValues { hive: Hive::Hkcu, path },
            });
        }
    }
}

// ------------------------------------------------------------ cleaning

fn backup_key(t: &Target) -> String {
    let (hive, path) = match t {
        Target::Value { hive, path, .. } | Target::ClearValues { hive, path } => (*hive, path.as_str()),
        // deleting a subkey: Uninstall / App Paths entries are backed up via their (small) parent key,
        // everything else (e.g. HKLM\SOFTWARE\<program>) via the key itself - never the huge SOFTWARE hive
        Target::Key { hive, path } => {
            let parent = path.rsplit_once('\\').map(|(p, _)| p).unwrap_or(path);
            let pl = parent.to_lowercase();
            if pl.ends_with("\\uninstall") || pl.ends_with("\\app paths") {
                (*hive, parent)
            } else {
                (*hive, path.as_str())
            }
        }
    };
    format!("{}\\{}", sys::hive_name(hive), path)
}

fn delete(t: &Target) -> Result<usize, String> {
    let e = |e: std::io::Error| e.to_string();
    match t {
        Target::Value { hive, path, name } => {
            let k = sys::root(*hive).open_subkey_with_flags(path, KEY_SET_VALUE).map_err(e)?;
            k.delete_value(name).map_err(e)?;
            Ok(1)
        }
        Target::Key { hive, path } => {
            sys::root(*hive).delete_subkey_all(path).map_err(e)?;
            Ok(1)
        }
        Target::ClearValues { hive, path } => {
            let k = sys::root(*hive)
                .open_subkey_with_flags(path, KEY_READ | KEY_SET_VALUE)
                .map_err(e)?;
            let names: Vec<String> = k.enum_values().flatten().map(|(n, _)| n).collect();
            for n in &names {
                let _ = k.delete_value(n);
            }
            Ok(names.len())
        }
    }
}

/// Backs up the affected keys (.reg files), then deletes the selected entries.
pub fn clean(issues: &[Issue]) -> Result<Report, String> {
    let dir = format!(r"{}\LIVEPC\RegBackup\reg-{}", sys::program_data(), sys::unix_secs());
    fs::create_dir_all(&dir).map_err(|e| format!("не удалось создать папку бэкапа: {e}"))?;

    let keys: BTreeSet<String> = issues.iter().map(|i| backup_key(&i.target)).collect();
    for (n, k) in keys.iter().enumerate() {
        let file = format!(r"{dir}\{:03}.reg", n + 1);
        sys::run("reg.exe", &["export", k, &file, "/y"])
            .map_err(|e| format!("бэкап {k} не создан ({e}); удаление отменено"))?;
    }

    let mut rep = Report { deleted: 0, failed: Vec::new(), backup_dir: dir };
    for i in issues {
        match delete(&i.target) {
            Ok(n) => rep.deleted += n,
            Err(e) => rep.failed.push(format!("{}: {e}", i.title)),
        }
    }
    if rep.deleted > 0 {
        crate::history::log("registry", &format!("Чистка реестра: удалено записей {}", rep.deleted), &rep.backup_dir);
    }
    Ok(rep)
}

/// Re-imports every .reg file of the most recent backup.
pub fn restore_latest() -> Result<(usize, String), String> {
    let base = format!(r"{}\LIVEPC\RegBackup", sys::program_data());
    let mut dirs: Vec<_> = fs::read_dir(&base)
        .map_err(|_| "бэкапов пока нет".to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let latest = dirs.pop().ok_or("бэкапов пока нет")?;

    let mut n = 0;
    for f in fs::read_dir(&latest).map_err(|e| e.to_string())?.flatten() {
        let p = f.path();
        if p.extension().map(|x| x == "reg").unwrap_or(false) {
            let path = p.to_string_lossy().to_string();
            sys::run("reg.exe", &["import", &path])?;
            n += 1;
        }
    }
    Ok((n, latest.display().to_string()))
}

/// Re-imports every .reg file of one specific backup folder.
pub fn restore_dir(dir: &str) -> Result<usize, String> {
    let mut n = 0;
    for f in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let p = f.path();
        if p.extension().map(|x| x == "reg").unwrap_or(false) {
            let path = p.to_string_lossy().to_string();
            sys::run("reg.exe", &["import", &path])?;
            n += 1;
        }
    }
    Ok(n)
}
