//! Windows boot time (from the "Diagnostics-Performance" event log, event 100) and a
//! before/after comparison around the moment the user changed startup items.

use std::fs;
use std::io::Write;

use crate::sys;

#[derive(Clone)]
pub struct Boot {
    pub unix: u64,
    pub local: String,
    pub boot_s: f32,
    pub main_s: f32,
}

#[derive(Clone)]
pub struct Change {
    pub unix: u64,
    pub local: String,
    pub on: bool,
    pub name: String,
}

pub struct Compare {
    pub before_avg: f32,
    pub after_avg: f32,
    pub n_before: usize,
    pub n_after: usize,
}

const READ_BOOTS: &str = r#"
$ErrorActionPreference = 'Stop'
try {
  Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 100 } -MaxEvents 40 | ForEach-Object {
    $x = [xml]$_.ToXml(); $d = @{}
    foreach ($n in $x.Event.EventData.Data) { $d[$n.Name] = $n.'#text' }
    'BOOT|' + [string]([DateTimeOffset]$_.TimeCreated).ToUnixTimeSeconds() + '|' + $_.TimeCreated.ToString('dd.MM.yyyy HH:mm') + '|' + [string]$d['BootTime'] + '|' + [string]$d['MainPathBootTime']
  }
  'DONE'
} catch {
  if ($_.FullyQualifiedErrorId -like '*NoMatchingEventsFound*') { 'DONE' } else { 'ERR ' + $_.Exception.Message }
}
"#;

/// Newest boot first.
pub fn read() -> Result<Vec<Boot>, String> {
    let out = sys::ps(READ_BOOTS)?;
    let mut v = Vec::new();
    for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(e) = l.strip_prefix("ERR ") {
            return Err(e.to_string());
        }
        let p: Vec<&str> = l.split('|').collect();
        if p.len() >= 5 && p[0] == "BOOT" {
            let ms = p[3].replace(',', ".").parse::<f32>().unwrap_or(0.0);
            let main = p[4].replace(',', ".").parse::<f32>().unwrap_or(0.0);
            if ms > 0.0 {
                v.push(Boot {
                    unix: p[1].parse().unwrap_or(0),
                    local: p[2].to_string(),
                    boot_s: ms / 1000.0,
                    main_s: main / 1000.0,
                });
            }
        }
    }
    Ok(v)
}

/// The event log is on by default; this re-enables it if it was turned off.
pub fn enable_logging() -> Result<(), String> {
    sys::run("wevtutil.exe", &["sl", "Microsoft-Windows-Diagnostics-Performance/Operational", "/e:true"]).map(|_| ())
}

// ------------------------------------------------------------ change log

fn log_path() -> String {
    format!(r"{}\LIVEPC\startup_changes.txt", sys::program_data())
}

pub fn log_change(on: bool, name: &str) {
    let path = log_path();
    if let Some(dir) = std::path::Path::new(&path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let clean = name.replace(['|', '\r', '\n'], " ");
        let _ = writeln!(f, "{}|{}|{}|{}", sys::unix_secs(), sys::local_time_string(), if on { 1 } else { 0 }, clean);
    }
}

pub fn changes() -> Vec<Change> {
    let Ok(text) = fs::read_to_string(log_path()) else { return Vec::new() };
    text.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.splitn(4, '|').collect();
            if p.len() < 4 {
                return None;
            }
            Some(Change { unix: p[0].parse().ok()?, local: p[1].into(), on: p[2] == "1", name: p[3].into() })
        })
        .collect()
}

pub fn reset_baseline() {
    let _ = fs::remove_file(log_path());
}

/// Average boot time of up to 5 boots before `since` vs up to 5 boots after it.
pub fn compare(boots: &[Boot], since: u64) -> Option<Compare> {
    let before: Vec<f32> = boots.iter().filter(|b| b.unix < since).take(5).map(|b| b.boot_s).collect();
    let after: Vec<f32> = boots.iter().filter(|b| b.unix >= since).take(5).map(|b| b.boot_s).collect();
    if before.is_empty() || after.is_empty() {
        return None;
    }
    let avg = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    Some(Compare { before_avg: avg(&before), after_avg: avg(&after), n_before: before.len(), n_after: after.len() })
}
