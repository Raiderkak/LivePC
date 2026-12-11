//! Startup manager.
//!
//! Registry Run entries and Startup-folder shortcuts are switched the same way Task Manager and
//! Settings -> Apps -> Startup do it: the original entry is NOT deleted, only a flag in
//! ...\Explorer\StartupApproved\{Run,Run32,StartupFolder} is changed (first byte 2/6 = enabled,
//! 3/7 = disabled). Scheduled tasks are enabled/disabled; services are switched Auto <-> Manual.

use std::fs;

use winreg::enums::*;
use winreg::RegValue;

use crate::registry::{path_missing, target_exe};
use crate::sys::{self, Hive};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    RunHkcu,
    RunHklm,
    RunHklm32,
    FolderUser,
    FolderAll,
    Task,
    Service,
}

pub const ORDER: [Source; 7] = [
    Source::RunHkcu,
    Source::RunHklm,
    Source::RunHklm32,
    Source::FolderUser,
    Source::FolderAll,
    Source::Task,
    Source::Service,
];

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::RunHkcu => "run_hkcu",
            Source::RunHklm => "run_hklm",
            Source::RunHklm32 => "run_hklm32",
            Source::FolderUser => "folder_user",
            Source::FolderAll => "folder_all",
            Source::Task => "task",
            Source::Service => "service",
        }
    }

    pub fn from_id(s: &str) -> Option<Source> {
        ORDER.iter().copied().find(|x| x.id() == s)
    }

    pub fn title(self) -> &'static str {
        match self {
            Source::RunHkcu => "Реестр: текущий пользователь",
            Source::RunHklm => "Реестр: все пользователи",
            Source::RunHklm32 => "Реестр: все пользователи (32-бит)",
            Source::FolderUser => "Папка автозагрузки: текущий пользователь",
            Source::FolderAll => "Папка автозагрузки: все пользователи",
            Source::Task => "Задачи планировщика (при входе или загрузке)",
            Source::Service => "Службы сторонних программ",
        }
    }
}

#[derive(Clone)]
pub struct Entry {
    pub source: Source,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    /// Registry value name / file name / full task path / service name.
    pub key: String,
    pub missing: bool,
}

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn approved_path(s: Source) -> Option<(Hive, String)> {
    match s {
        Source::RunHkcu => Some((Hive::Hkcu, format!(r"{APPROVED}\Run"))),
        Source::RunHklm => Some((Hive::Hklm, format!(r"{APPROVED}\Run"))),
        Source::RunHklm32 => Some((Hive::Hklm, format!(r"{APPROVED}\Run32"))),
        Source::FolderUser => Some((Hive::Hkcu, format!(r"{APPROVED}\StartupFolder"))),
        Source::FolderAll => Some((Hive::Hklm, format!(r"{APPROVED}\StartupFolder"))),
        _ => None,
    }
}

fn read_enabled(s: Source, name: &str) -> bool {
    let Some((hive, path)) = approved_path(s) else { return true };
    let Ok(k) = sys::root(hive).open_subkey_with_flags(&path, KEY_READ) else { return true };
    match k.get_raw_value(name) {
        Ok(v) => v.bytes.first().map(|b| b & 1 == 0).unwrap_or(true),
        Err(_) => true,
    }
}

// ------------------------------------------------------------ scanning

pub fn scan() -> Vec<Entry> {
    let mut out = Vec::new();
    scan_run_keys(&mut out);
    scan_folders(&mut out);
    scan_ps(&mut out);
    out.sort_by(|a, b| {
        let ra = ORDER.iter().position(|s| *s == a.source).unwrap_or(99);
        let rb = ORDER.iter().position(|s| *s == b.source).unwrap_or(99);
        ra.cmp(&rb).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn is_missing(command: &str) -> bool {
    target_exe(command).map(|e| path_missing(&e)).unwrap_or(false)
}

fn scan_run_keys(out: &mut Vec<Entry>) {
    for (src, hive, base) in [
        (Source::RunHkcu, Hive::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Run"),
        (Source::RunHklm, Hive::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
        (Source::RunHklm32, Hive::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
    ] {
        let Ok(k) = sys::root(hive).open_subkey_with_flags(base, KEY_READ) else { continue };
        for (name, _) in k.enum_values().flatten() {
            let command = k.get_value::<String, _>(&name).unwrap_or_default();
            out.push(Entry {
                source: src,
                enabled: read_enabled(src, &name),
                missing: is_missing(&command),
                key: name.clone(),
                name,
                command,
            });
        }
    }
}

fn scan_folders(out: &mut Vec<Entry>) {
    for (src, dir) in [
        (Source::FolderUser, r"%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup"),
        (Source::FolderAll, r"%ProgramData%\Microsoft\Windows\Start Menu\Programs\StartUp"),
    ] {
        let dir = sys::expand_env(dir);
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if file.eq_ignore_ascii_case("desktop.ini") || !e.path().is_file() {
                continue;
            }
            let name = file.rsplit_once('.').map(|(n, _)| n.to_string()).unwrap_or_else(|| file.clone());
            out.push(Entry {
                source: src,
                enabled: read_enabled(src, &file),
                missing: false,
                key: file,
                name,
                command: e.path().display().to_string(),
            });
        }
    }
}

const PS_SCAN: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
Get-ScheduledTask | Where-Object {
  $_.TaskPath -notlike '\Microsoft\*' -and
  ($_.Triggers | Where-Object { $_.CimClass.CimClassName -in 'MSFT_TaskLogonTrigger', 'MSFT_TaskBootTrigger' })
} | ForEach-Object {
  $a = $_.Actions | Select-Object -First 1
  'TASK|' + $_.TaskPath + $_.TaskName + '|' + [string]$_.State + '|' + (([string]$a.Execute + ' ' + [string]$a.Arguments).Trim())
}
Get-CimInstance Win32_Service | Where-Object {
  ($_.StartMode -eq 'Auto' -or $_.StartMode -eq 'Manual') -and $_.PathName -and ($_.PathName -notmatch '(?i)\\windows\\')
} | ForEach-Object {
  'SVC|' + $_.Name + '|' + (([string]$_.DisplayName) -replace '\|', '/') + '|' + [string]$_.PathName + '|' + [string]$_.StartMode
}
'END'
"#;

fn scan_ps(out: &mut Vec<Entry>) {
    let Ok(text) = sys::ps(PS_SCAN) else { return };
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p: Vec<&str> = l.split('|').collect();
        match p[0] {
            "TASK" if p.len() >= 4 => {
                let path = p[1].to_string();
                let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
                let command = p[3].to_string();
                out.push(Entry {
                    source: Source::Task,
                    name,
                    enabled: !p[2].eq_ignore_ascii_case("Disabled"),
                    missing: is_missing(&command),
                    command: format!("{path}  {command}"),
                    key: path,
                });
            }
            "SVC" if p.len() >= 5 => {
                let command = p[3].to_string();
                let display = if p[2].trim().is_empty() { p[1] } else { p[2] };
                out.push(Entry {
                    source: Source::Service,
                    name: display.to_string(),
                    enabled: p[4].eq_ignore_ascii_case("Auto"),
                    missing: is_missing(&command),
                    command,
                    key: p[1].to_string(),
                });
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------ switching

pub fn set_enabled(e: &Entry, on: bool) -> Result<(), String> {
    match e.source {
        Source::Task => sys::task_set(&e.key, on),
        Source::Service => sys::svc_config(&e.key, if on { "auto" } else { "demand" }),
        src => {
            let (hive, path) = approved_path(src).ok_or("неизвестный источник")?;
            let (key, _) = sys::root(hive)
                .create_subkey(&path)
                .map_err(|err| format!("реестр {path}: {err}"))?;
            let mut bytes = vec![0u8; 12];
            if on {
                bytes[0] = 2;
            } else {
                bytes[0] = 3;
                let filetime = (sys::unix_secs() + 11_644_473_600) * 10_000_000;
                bytes[4..12].copy_from_slice(&filetime.to_le_bytes());
            }
            key.set_raw_value(&e.key, &RegValue { bytes, vtype: RegType::REG_BINARY })
                .map_err(|err| format!("реестр {path}\\{}: {err}", e.key))
        }
    }
}
