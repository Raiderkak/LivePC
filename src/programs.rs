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

// ------------------------------------------------------------ forced removal

/// Components that other software or Windows depend on must never be force-removed.
pub fn can_force(p: &Program) -> Result<(), String> {
    let publisher = p.publisher.to_lowercase();
    let name = p.name.to_lowercase();
    for bad in ["microsoft", "nvidia", "advanced micro devices", "intel", "realtek"] {
        if publisher.contains(bad) {
            return Err(format!(
                "принудительное удаление запрещено для компонентов издателя «{bad}»: они нужны системе и другим программам"
            ));
        }
    }
    for bad in ["visual c++", ".net", "windows", "driver", "драйвер"] {
        if name.contains(bad) {
            return Err(format!("принудительное удаление запрещено для «{}»: это системный компонент или драйвер", p.name));
        }
    }
    if norm(&base_name(&p.name)).len() < 4 {
        return Err("название слишком короткое, нельзя надёжно определить, что относится к программе".into());
    }
    Ok(())
}

/// Folders that belong to the program (install folder, uninstaller folder, name-matched app-data folders).
fn force_dirs(p: &Program) -> Vec<String> {
    let mut cands: Vec<String> = Vec::new();
    let loc = p.location.trim().trim_matches('"');
    if !loc.is_empty() {
        cands.push(loc.to_string());
    }
    for cmd in [&p.uninstall, &p.quiet] {
        if let Some(exe) = registry::target_exe(cmd) {
            if let Some(parent) = Path::new(&exe).parent() {
                cands.push(parent.display().to_string());
            }
        }
    }
    for l in scan_leftovers(p).into_iter().filter(|l| !l.is_reg) {
        cands.push(l.path);
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for c in cands {
        let cl = c.to_lowercase();
        if cl.contains("\\common files") || cl.contains("\\windowsapps") {
            continue; // shared by other programs
        }
        if Path::new(&c).is_dir() && is_safe_folder(&c) && seen.insert(cl) {
            out.push(c);
        }
    }
    out.sort_by_key(|d| d.len());
    out
}

fn shortcut_items(target: &str) -> Vec<(String, bool)> {
    // (path, is_dir)
    let mut v = Vec::new();
    let mut roots: Vec<(String, bool)> = Vec::new(); // (dir, folders allowed)
    if let Ok(p) = std::env::var("ProgramData") {
        roots.push((format!(r"{p}\Microsoft\Windows\Start Menu\Programs"), true));
    }
    if let Ok(p) = std::env::var("APPDATA") {
        roots.push((format!(r"{p}\Microsoft\Windows\Start Menu\Programs"), true));
    }
    if let Ok(p) = std::env::var("PUBLIC") {
        roots.push((format!(r"{p}\Desktop"), false));
    }
    if let Ok(p) = std::env::var("USERPROFILE") {
        roots.push((format!(r"{p}\Desktop"), false));
    }
    for (root, dirs_ok) in roots {
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            let is_dir = path.is_dir();
            let stem = if is_dir {
                e.file_name().to_string_lossy().to_string()
            } else {
                let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if ext != "lnk" && ext != "url" {
                    continue;
                }
                path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
            };
            let n = norm(&stem);
            let hit = n == target || (target.len() >= 5 && n.starts_with(target));
            if hit && (!is_dir || dirs_ok) {
                v.push((path.display().to_string(), is_dir));
            }
        }
    }
    v
}

const FORCE_PS: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$dirs = @(@@DIRS@@)
$name = '@@NAME@@'
function InDir($s) {
  if (-not $s) { return $false }
  foreach ($d in $dirs) { if (([string]$s).IndexOf($d, [StringComparison]::OrdinalIgnoreCase) -ge 0) { return $true } }
  return $false
}
# 1) processes started from the program folders
Get-Process | Where-Object { InDir $_.Path } | ForEach-Object { 'PROC ' + $_.ProcessName; Stop-Process -Id $_.Id -Force }
# 2) services whose executable is inside the program folders
Get-CimInstance Win32_Service | Where-Object { InDir $_.PathName } | ForEach-Object {
  'SVC ' + $_.Name; Stop-Service -Name $_.Name -Force; sc.exe delete $_.Name | Out-Null
}
# 3) scheduled tasks that run the program (or are named after it)
Get-ScheduledTask | Where-Object {
  $t = $_
  ($t.TaskPath -notlike '\Microsoft\*') -and (
    (@($t.Actions | Where-Object { InDir $_.Execute }).Count -gt 0) -or
    ($name.Length -ge 5 -and (($t.TaskName -replace '[^\p{L}\p{N}]', '').ToLower()).Contains($name))
  )
} | ForEach-Object { 'TASK ' + $_.TaskName; Unregister-ScheduledTask -TaskName $_.TaskName -TaskPath $_.TaskPath -Confirm:$false }
'END'
"#;

fn target_id(t: &Target) -> String {
    match t {
        Target::Value { hive, path, name } => format!("v|{}|{}|{}", sys::hive_name(*hive), path.to_lowercase(), name.to_lowercase()),
        Target::Key { hive, path } => format!("k|{}|{}", sys::hive_name(*hive), path.to_lowercase()),
        Target::ClearValues { hive, path } => format!("c|{}|{}", sys::hive_name(*hive), path.to_lowercase()),
    }
}

/// Destroys the program and everything connected to it. Returns log lines.
pub fn force_remove(p: &Program) -> Vec<String> {
    let mut log = Vec::new();
    let target = norm(&base_name(&p.name));
    let dirs = force_dirs(p);
    log.push(format!("  папок программы найдено: {}", dirs.len()));

    // 1-3) processes, services, scheduled tasks
    let dir_list = dirs.iter().map(|d| format!("'{}'", d.replace('\'', "''"))).collect::<Vec<_>>().join(",");
    let name_arg = if target.len() >= 5 { target.replace('\'', "") } else { String::new() };
    let script = FORCE_PS.replace("@@DIRS@@", &dir_list).replace("@@NAME@@", &name_arg);
    match sys::ps(&script) {
        Ok(out) => {
            for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if let Some(r) = l.strip_prefix("PROC ") {
                    log.push(format!("  завершён процесс: {r}"));
                } else if let Some(r) = l.strip_prefix("SVC ") {
                    log.push(format!("  удалена служба: {r}"));
                } else if let Some(r) = l.strip_prefix("TASK ") {
                    log.push(format!("  удалена задача планировщика: {r}"));
                }
            }
        }
        Err(e) => log.push(format!("  не удалось завершить процессы и службы: {e}")),
    }

    // 4) folders (second attempt takes ownership first)
    for d in &dirs {
        if !Path::new(d).exists() {
            continue;
        }
        let mut ok = fs::remove_dir_all(d).is_ok();
        if !ok {
            let _ = sys::run("takeown.exe", &["/f", d, "/r", "/d", "Y"]);
            let _ = sys::run("icacls.exe", &[d, "/grant", "*S-1-5-32-544:F", "/t", "/c", "/q"]);
            ok = fs::remove_dir_all(d).is_ok();
        }
        if ok {
            log.push(format!("  папка удалена: {d}"));
        } else {
            log.push(format!("  папку не удалось удалить (используется системой): {d}. Перезагрузите ПК и повторите."));
        }
    }

    // 5) shortcuts
    for (path, is_dir) in shortcut_items(&target) {
        let ok = if is_dir { fs::remove_dir_all(&path).is_ok() } else { fs::remove_file(&path).is_ok() };
        log.push(if ok { format!("  ярлык удалён: {path}") } else { format!("  ярлык не удалён: {path}") });
    }

    // 6) registry: the uninstall entry, name-matched keys and every entry that pointed into the removed folders
    let mut issues: Vec<Issue> = vec![Issue {
        category: "Остатки программ",
        title: p.name.clone(),
        detail: String::new(),
        target: Target::Key { hive: p.hive, path: p.key_path.clone() },
    }];
    for l in scan_leftovers(p).into_iter().filter(|l| l.is_reg) {
        issues.push(Issue {
            category: "Остатки программ",
            title: l.path.clone(),
            detail: String::new(),
            target: Target::Key { hive: l.hive, path: l.path },
        });
    }
    let dl: Vec<String> = dirs.iter().map(|d| d.to_lowercase()).collect();
    if !dl.is_empty() {
        for it in registry::scan() {
            if it.category == registry::CAT_HISTORY {
                continue;
            }
            let hay = format!("{} {}", it.title, it.detail).to_lowercase();
            if dl.iter().any(|d| hay.contains(d)) {
                issues.push(it);
            }
        }
    }
    let mut seen = HashSet::new();
    issues.retain(|i| seen.insert(target_id(&i.target)));
    match registry::clean(&issues) {
        Ok(rep) => {
            log.push(format!("  записей реестра удалено: {} (резервная копия: {})", rep.deleted, rep.backup_dir));
            for f in rep.failed {
                log.push(format!("  не удалось: {f}"));
            }
        }
        Err(e) => log.push(format!("  реестр: {e}")),
    }
    log
}
