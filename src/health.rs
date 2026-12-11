//! Hardware health: drive SMART-like counters, laptop battery wear, system file checks (sfc / DISM).

use std::fs;

use crate::sys;

#[derive(Clone)]
pub struct DiskHealth {
    pub name: String,
    pub media: String,
    pub health: String,
    pub status: String,
    pub size_gb: String,
    pub wear: Option<f32>,
    pub temp: Option<f32>,
    pub hours: Option<f32>,
    pub read_err: Option<f32>,
    pub write_err: Option<f32>,
}

#[derive(Clone)]
pub struct Battery {
    pub design_mwh: f32,
    pub full_mwh: f32,
    pub percent: Option<f32>,
}

impl Battery {
    /// Capacity lost compared to a new battery, in percent.
    pub fn wear_percent(&self) -> f32 {
        if self.design_mwh <= 0.0 {
            0.0
        } else {
            ((1.0 - self.full_mwh / self.design_mwh) * 100.0).clamp(0.0, 100.0)
        }
    }
}

fn num(s: &str) -> Option<f32> {
    let t = s.trim().replace(',', ".");
    if t.is_empty() {
        None
    } else {
        t.parse::<f32>().ok()
    }
}

const SCAN: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
Get-PhysicalDisk | ForEach-Object {
  $d = $_
  $r = $d | Get-StorageReliabilityCounter
  'DISK|' + (([string]$d.FriendlyName) -replace '\|', '/') + '|' + [string]$d.MediaType + '|' + [string]$d.HealthStatus + '|' + [string]$d.OperationalStatus + '|' + [string][math]::Round($d.Size / 1GB, 0) + '|' + [string]$r.Wear + '|' + [string]$r.Temperature + '|' + [string]$r.PowerOnHours + '|' + [string]$r.ReadErrorsTotal + '|' + [string]$r.WriteErrorsTotal
}
$s = Get-CimInstance -Namespace root/wmi -ClassName BatteryStaticData | Select-Object -First 1
$f = Get-CimInstance -Namespace root/wmi -ClassName BatteryFullChargedCapacity | Select-Object -First 1
$b = Get-CimInstance Win32_Battery | Select-Object -First 1
if ($s -and $f) { 'BAT|' + [string]$s.DesignedCapacity + '|' + [string]$f.FullChargedCapacity + '|' + [string]$b.EstimatedChargeRemaining }
'END'
"#;

pub fn scan() -> (Vec<DiskHealth>, Option<Battery>) {
    let mut disks = Vec::new();
    let mut battery = None;
    if let Ok(out) = sys::ps(SCAN) {
        for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let p: Vec<&str> = l.split('|').collect();
            match p[0] {
                "DISK" if p.len() >= 11 => disks.push(DiskHealth {
                    name: p[1].into(),
                    media: p[2].into(),
                    health: p[3].into(),
                    status: p[4].into(),
                    size_gb: p[5].into(),
                    wear: num(p[6]),
                    temp: num(p[7]),
                    hours: num(p[8]),
                    read_err: num(p[9]),
                    write_err: num(p[10]),
                }),
                "BAT" if p.len() >= 4 => {
                    if let (Some(d), Some(f)) = (num(p[1]), num(p[2])) {
                        battery = Some(Battery { design_mwh: d, full_mwh: f, percent: num(p[3]) });
                    }
                }
                _ => {}
            }
        }
    }
    (disks, battery)
}

/// `sfc /scannow` prints UTF-16 text; the last meaningful lines are returned.
pub fn run_sfc() -> Vec<String> {
    let out_file = format!(r"{}\livepc_sfc.txt", std::env::var("TEMP").unwrap_or_else(|_| r"C:\Windows\Temp".into()));
    let code = sys::run_cmdline(&format!("sfc /scannow > \"{out_file}\"")).unwrap_or(-1);
    let mut lines = vec![format!("  sfc завершился с кодом {code}")];
    if let Ok(bytes) = fs::read(&out_file) {
        let text = if bytes.len() >= 2 && bytes[1] == 0 {
            let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(&bytes).to_string()
        };
        let useful: Vec<String> = text
            .split(['\r', '\n'])
            .map(|l| l.trim().trim_start_matches('\u{feff}').to_string())
            .filter(|l| !l.is_empty() && !l.contains('%'))
            .collect();
        let start = useful.len().saturating_sub(4);
        for l in &useful[start..] {
            lines.push(format!("  {l}"));
        }
    }
    let _ = fs::remove_file(&out_file);
    lines
}

pub fn run_dism() -> Vec<String> {
    match sys::run_cmdline("dism /online /cleanup-image /restorehealth") {
        Ok(0) => vec!["  DISM: восстановление хранилища компонентов завершено успешно".into()],
        Ok(c) => vec![format!("  DISM завершился с кодом {c}: нужен доступ в интернет или Центр обновления; подробности в C:\\Windows\\Logs\\DISM\\dism.log")],
        Err(e) => vec![format!("  не удалось запустить DISM: {e}")],
    }
}
