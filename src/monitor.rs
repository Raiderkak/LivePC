//! Live system monitor for the dashboard.
//!
//! Sources (no kernel drivers of our own are loaded):
//!   * CPU load, RAM, uptime ........ WinAPI (GetSystemTimes, GlobalMemoryStatusEx, GetTickCount64)
//!   * NVIDIA load/temp/VRAM ........ `nvidia-smi` (ships with the NVIDIA driver)
//!   * GPU load (AMD/Intel/other) ... WMI "GPU Engine" counters (3D engine)
//!   * Temperatures ................. LibreHardwareMonitor / OpenHardwareMonitor WMI sensors if running,
//!                                    otherwise ACPI thermal zones (firmware-defined, may be inaccurate),
//!                                    plus disk temperatures from Windows storage counters.
//! Sampling runs only while the dashboard is visible.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetSystemTimes;
use winreg::enums::*;

use crate::app::Msg;
use crate::sensors::Frame;
use crate::sys::{self, Hive};

pub const HIST: usize = 90;

#[derive(Clone)]
pub struct Temp {
    /// CPU | GPU | RAM | Disk | Board | Other
    pub kind: String,
    pub name: String,
    pub value: f32,
    pub source: String,
}

#[derive(Clone)]
pub struct GpuInfo {
    pub name: String,
    pub load: Option<f32>,
    pub temp: Option<f32>,
    pub mem_used_mb: Option<f32>,
    pub mem_total_mb: Option<f32>,
}

pub enum Update {
    Fast { cpu: f32, ram_used: u64, ram_total: u64, uptime_secs: u64 },
    Nvidia(Vec<GpuInfo>),
    Slow { gpu3d: Option<f32>, temps: Vec<Temp>, disks: Option<Vec<Temp>> },
    /// Frame from the LibreHardwareMonitor-based helper
    Helper(Frame),
    HelperMissing,
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "CPU" => "ПРОЦЕССОР",
        "GPU" => "ВИДЕОКАРТА",
        "RAM" => "ПАМЯТЬ",
        "Disk" => "ДИСК",
        "Board" => "ПЛАТА / ЗОНА",
        _ => "ДАТЧИК",
    }
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "CPU" => 0,
        "GPU" => 1,
        "Board" => 2,
        "RAM" => 3,
        "Disk" => 4,
        _ => 5,
    }
}

// ------------------------------------------------------------ dashboard state

pub struct Dash {
    pub cpu_name: String,
    pub gpu_names: Vec<String>,
    pub cpu: f32,
    pub ram_used: u64,
    pub ram_total: u64,
    pub uptime: u64,
    pub cpu_hist: VecDeque<f32>,
    pub ram_hist: VecDeque<f32>,
    pub gpu_hist: VecDeque<f32>,
    pub nvidia: Vec<GpuInfo>,
    pub gpu3d: Option<f32>,
    pub sensor_temps: Vec<Temp>,
    pub disk_temps: Vec<Temp>,
    pub fast_seen: bool,
    pub slow_seen: bool,
    pub helper: Option<Frame>,
    pub helper_missing: bool,
    pub pawnio: bool,
}

fn push(h: &mut VecDeque<f32>, v: f32) {
    if h.len() >= HIST {
        h.pop_front();
    }
    h.push_back(v);
}

impl Dash {
    pub fn new() -> Self {
        Dash {
            cpu_name: cpu_name(),
            gpu_names: gpu_names(),
            cpu: 0.0,
            ram_used: 0,
            ram_total: 0,
            uptime: 0,
            cpu_hist: VecDeque::new(),
            ram_hist: VecDeque::new(),
            gpu_hist: VecDeque::new(),
            nvidia: Vec::new(),
            gpu3d: None,
            sensor_temps: Vec::new(),
            disk_temps: Vec::new(),
            fast_seen: false,
            slow_seen: false,
            helper: None,
            helper_missing: false,
            pawnio: sys::service_exists("PawnIO"),
        }
    }

    pub fn apply(&mut self, u: Update) {
        match u {
            Update::Fast { cpu, ram_used, ram_total, uptime_secs } => {
                self.cpu = cpu;
                self.ram_used = ram_used;
                self.ram_total = ram_total;
                self.uptime = uptime_secs;
                push(&mut self.cpu_hist, cpu);
                let pct = if ram_total > 0 { ram_used as f32 / ram_total as f32 * 100.0 } else { 0.0 };
                push(&mut self.ram_hist, pct);
                let g = self.gpu_load().unwrap_or(0.0);
                push(&mut self.gpu_hist, g);
                self.fast_seen = true;
            }
            Update::Helper(f) => {
                self.helper = Some(f);
                self.helper_missing = false;
            }
            Update::HelperMissing => self.helper_missing = true,
            Update::Nvidia(v) => self.nvidia = v,
            Update::Slow { gpu3d, temps, disks } => {
                if gpu3d.is_some() {
                    self.gpu3d = gpu3d;
                }
                self.sensor_temps = temps;
                if let Some(d) = disks {
                    self.disk_temps = d;
                }
                self.slow_seen = true;
            }
        }
    }

    pub fn gpu_load(&self) -> Option<f32> {
        self.helper
            .as_ref()
            .and_then(|h| h.gpu_load())
            .or_else(|| self.nvidia.first().and_then(|g| g.load))
            .or(self.gpu3d)
    }

    pub fn gpu_display_name(&self) -> String {
        self.helper
            .as_ref()
            .and_then(|h| h.gpu_name())
            .or_else(|| self.nvidia.first().map(|g| g.name.clone()))
            .or_else(|| self.gpu_names.first().cloned())
            .unwrap_or_else(|| "Видеокарта".into())
    }

    pub fn vram_text(&self) -> String {
        if let Some(t) = self.helper.as_ref().and_then(|h| h.vram_text()) {
            return t;
        }
        match self.nvidia.first() {
            Some(GpuInfo { mem_used_mb: Some(u), mem_total_mb: Some(t), .. }) => {
                format!("{:.1} / {:.1} ГБ видеопамяти", u / 1024.0, t / 1024.0)
            }
            _ => String::new(),
        }
    }

    /// Final list of temperature tiles, best source first, sorted by component.
    pub fn temps(&self) -> Vec<Temp> {
        let helper_temps = self.helper.as_ref().map(|h| h.temps()).unwrap_or_default();
        let mut v = if helper_temps.is_empty() { self.sensor_temps.clone() } else { helper_temps };
        if !v.iter().any(|t| t.kind == "GPU") {
            for g in &self.nvidia {
                if let Some(t) = g.temp {
                    v.push(Temp { kind: "GPU".into(), name: g.name.clone(), value: t, source: "nvidia-smi".into() });
                }
            }
        }
        if !v.iter().any(|t| t.kind == "Disk") {
            v.extend(self.disk_temps.iter().cloned());
        }
        v.sort_by_key(|t| kind_rank(&t.kind));
        v
    }

    pub fn sources(&self) -> Vec<String> {
        let mut s: Vec<String> = Vec::new();
        for t in self.temps() {
            if !s.contains(&t.source) {
                s.push(t.source);
            }
        }
        s
    }
}

// ------------------------------------------------------------ static info

fn cpu_name() -> String {
    sys::root(Hive::Hklm)
        .open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", KEY_READ)
        .ok()
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString").ok())
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "Процессор".into())
}

fn gpu_names() -> Vec<String> {
    let base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut names: Vec<String> = Vec::new();
    let Ok(k) = sys::root(Hive::Hklm).open_subkey_with_flags(base, KEY_READ) else { return names };
    for sub in k.enum_keys().flatten() {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(sk) = k.open_subkey_with_flags(&sub, KEY_READ) else { continue };
        if let Ok(d) = sk.get_value::<String, _>("DriverDesc") {
            if !d.contains("Basic") && !d.contains("Remote") && !names.contains(&d) {
                names.push(d);
            }
        }
    }
    names
}

// ------------------------------------------------------------ native sampling

fn ft(f: &FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// (idle, kernel, user) in 100 ns units; kernel includes idle.
fn cpu_times() -> Option<(u64, u64, u64)> {
    unsafe {
        let mut i: FILETIME = std::mem::zeroed();
        let mut k: FILETIME = std::mem::zeroed();
        let mut u: FILETIME = std::mem::zeroed();
        if GetSystemTimes(&mut i, &mut k, &mut u) != 0 {
            Some((ft(&i), ft(&k), ft(&u)))
        } else {
            None
        }
    }
}

fn ram() -> (u64, u64) {
    unsafe {
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 {
            (ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys), ms.ullTotalPhys)
        } else {
            (0, 0)
        }
    }
}

fn uptime_secs() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

// ------------------------------------------------------------ nvidia-smi

fn find_nvidia_smi() -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(w) = std::env::var("SystemRoot") {
        candidates.push(format!(r"{w}\System32\nvidia-smi.exe"));
    }
    if let Ok(p) = std::env::var("ProgramFiles") {
        candidates.push(format!(r"{p}\NVIDIA Corporation\NVSMI\nvidia-smi.exe"));
    }
    candidates.into_iter().find(|p| std::path::Path::new(p).exists())
}

fn num(s: &str) -> Option<f32> {
    s.trim().replace(',', ".").parse::<f32>().ok()
}

fn query_nvidia(path: &str) -> Vec<GpuInfo> {
    let out = sys::run(
        path,
        &[
            "--query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ],
    )
    .unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split(',').collect();
            if p.len() < 5 {
                return None;
            }
            Some(GpuInfo {
                name: p[0].trim().to_string(),
                temp: num(p[1]),
                load: num(p[2]),
                mem_used_mb: num(p[3]),
                mem_total_mb: num(p[4]),
            })
        })
        .collect()
}

// ------------------------------------------------------------ slow PowerShell sampling

const SLOW: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
$needGpu = @@GPU@@; $needDisk = @@DISK@@
if ($needGpu) {
  $e = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine
  if ($e) {
    $sums = $e | Where-Object { $_.Name -match 'engtype_3D' } |
      Group-Object { if ($_.Name -match 'luid_(0x[0-9A-Fa-f]+_0x[0-9A-Fa-f]+)_phys') { $Matches[1] } else { 'x' } } |
      ForEach-Object { ($_.Group | Measure-Object -Property UtilizationPercentage -Sum).Sum }
    $mx = ($sums | Measure-Object -Maximum).Maximum
    if ($null -ne $mx) { 'GPU|' + [string]([math]::Min(100, [math]::Round($mx, 1))) }
  }
}
$found = $false
foreach ($ns in 'root\LibreHardwareMonitor', 'root\OpenHardwareMonitor') {
  $s = @(Get-CimInstance -Namespace $ns -ClassName Sensor | Where-Object { $_.SensorType -eq 'Temperature' })
  if ($s.Count -gt 0) {
    $found = $true
    $h = @(Get-CimInstance -Namespace $ns -ClassName Hardware)
    foreach ($x in $s) {
      $hn = [string](($h | Where-Object { $_.Identifier -eq $x.Parent } | Select-Object -First 1).Name)
      $id = ([string]$x.Identifier).ToLower()
      $k = 'Other'
      if ($id -match 'cpu') { $k = 'CPU' }
      elseif ($id -match 'gpu') { $k = 'GPU' }
      elseif ($id -match 'nvme|hdd|ssd|storage') { $k = 'Disk' }
      elseif ($id -match 'ram|memory|dimm') { $k = 'RAM' }
      elseif ($id -match 'lpc|mainboard|motherboard|/ec') { $k = 'Board' }
      'TEMP|' + $k + '|' + $hn + ' - ' + [string]$x.Name + '|' + [string][math]::Round([double]$x.Value, 1) + '|LibreHardwareMonitor'
    }
    break
  }
}
if (-not $found) {
  $z = @(Get-CimInstance Win32_PerfFormattedData_Counters_ThermalZoneInformation)
  if ($z.Count -gt 0) {
    foreach ($x in $z) {
      $c = [math]::Round([double]$x.Temperature - 273.15, 1)
      if ($c -gt 0 -and $c -lt 120) {
        $n = [string]$x.Name
        $k = 'Board'
        if ($n -match 'CPU') { $k = 'CPU' } elseif ($n -match 'GFX|GPU') { $k = 'GPU' }
        'TEMP|' + $k + '|ACPI-зона ' + ($n -replace '^.*\.', '') + '|' + [string]$c + '|ACPI'
      }
    }
  } else {
    Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature | ForEach-Object {
      $c = [math]::Round(($_.CurrentTemperature / 10) - 273.15, 1)
      if ($c -gt 0 -and $c -lt 120) { 'TEMP|Board|ACPI-зона ' + (([string]$_.InstanceName) -replace '^.*\\', '') + '|' + [string]$c + '|ACPI' }
    }
  }
}
if ($needDisk) {
  'DISKRUN'
  Get-PhysicalDisk | ForEach-Object {
    $r = $_ | Get-StorageReliabilityCounter
    if ($r -and $r.Temperature) { 'DISK|' + [string]$_.FriendlyName + '|' + [string]$r.Temperature }
  }
}
'END'
"#;

/// Keeps the tiles readable: LibreHardwareMonitor reports a dozen sensors per CPU/board.
fn tidy_lhm(temps: Vec<Temp>) -> Vec<Temp> {
    let mut out: Vec<Temp> = temps.into_iter().filter(|t| !t.name.contains("Distance to TjMax")).collect();

    // CPU: one tile - package / max / die temperature
    let cpu_pref = ["Package", "Core Max", "Tctl", "Tdie", "Average", "Total"];
    let cpu: Vec<Temp> = out.iter().filter(|t| t.kind == "CPU").cloned().collect();
    if !cpu.is_empty() {
        let pick = cpu_pref
            .iter()
            .find_map(|p| cpu.iter().find(|t| t.name.contains(p)))
            .unwrap_or(&cpu[0])
            .clone();
        out.retain(|t| t.kind != "CPU");
        out.push(pick);
    }
    // Board / other: at most 4 each
    for kind in ["Board", "Other"] {
        let mut seen = 0;
        out.retain(|t| {
            if t.kind != kind {
                return true;
            }
            seen += 1;
            seen <= 4
        });
    }
    out
}

fn parse_slow(out: &str) -> (Option<f32>, Vec<Temp>, Option<Vec<Temp>>) {
    let mut gpu = None;
    let mut temps = Vec::new();
    let mut lhm = Vec::new();
    let mut disks: Option<Vec<Temp>> = None;
    for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p: Vec<&str> = l.split('|').collect();
        match p[0] {
            "GPU" if p.len() >= 2 => gpu = num(p[1]),
            "TEMP" if p.len() >= 5 => {
                if let Some(v) = num(p[3]) {
                    let t = Temp { kind: p[1].into(), name: p[2].trim().into(), value: v, source: p[4].into() };
                    if t.source == "ACPI" { temps.push(t) } else { lhm.push(t) }
                }
            }
            "DISKRUN" => disks = Some(Vec::new()),
            "DISK" if p.len() >= 3 => {
                if let (Some(d), Some(v)) = (disks.as_mut(), num(p[2])) {
                    d.push(Temp { kind: "Disk".into(), name: p[1].trim().into(), value: v, source: "Windows".into() });
                }
            }
            _ => {}
        }
    }
    if !lhm.is_empty() {
        temps = tidy_lhm(lhm);
    }
    (gpu, temps, disks)
}

// ------------------------------------------------------------ sampler threads

pub fn start(tx: Sender<Msg>, ctx: egui::Context, active: Arc<AtomicBool>) {
    // sensor helper (LibreHardwareMonitorLib): temperatures, fans, per-core load, per-process usage
    crate::sensors::start(tx.clone(), ctx.clone(), active.clone());
    let has_helper = crate::sensors::helper_path().is_some();

    // fast loop: CPU / RAM / uptime every second, NVIDIA every 2 s
    {
        let tx = tx.clone();
        let ctx = ctx.clone();
        let active = active.clone();
        std::thread::spawn(move || {
            let nv = if has_helper { None } else { find_nvidia_smi() };
            let mut prev = cpu_times();
            let mut tick = 0u64;
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                if !active.load(Ordering::Relaxed) {
                    prev = cpu_times();
                    continue;
                }
                let now = cpu_times();
                let cpu = match (prev, now) {
                    (Some(p), Some(n)) => {
                        let idle = n.0.saturating_sub(p.0);
                        let total = n.1.saturating_sub(p.1) + n.2.saturating_sub(p.2);
                        if total == 0 {
                            0.0
                        } else {
                            (100.0 * (1.0 - idle as f64 / total as f64)).clamp(0.0, 100.0) as f32
                        }
                    }
                    _ => 0.0,
                };
                prev = now;
                let (used, total) = ram();
                let _ = tx.send(Msg::Monitor(Update::Fast { cpu, ram_used: used, ram_total: total, uptime_secs: uptime_secs() }));
                if let Some(path) = &nv {
                    if tick % 2 == 0 {
                        let _ = tx.send(Msg::Monitor(Update::Nvidia(query_nvidia(path))));
                    }
                }
                tick += 1;
                ctx.request_repaint();
            }
        });
    }
    // slow loop (fallback only, when the helper is not present): one PowerShell query every 5 s
    if has_helper {
        return;
    }
    std::thread::spawn(move || {
        let has_nvidia = find_nvidia_smi().is_some();
        let mut run = 0u64;
        loop {
            if active.load(Ordering::Relaxed) {
                let script = SLOW
                    .replace("@@GPU@@", if has_nvidia { "$false" } else { "$true" })
                    .replace("@@DISK@@", if run % 6 == 0 { "$true" } else { "$false" });
                if let Ok(out) = sys::ps(&script) {
                    let (gpu3d, temps, disks) = parse_slow(&out);
                    let _ = tx.send(Msg::Monitor(Update::Slow { gpu3d, temps, disks }));
                    ctx.request_repaint();
                }
                run += 1;
                std::thread::sleep(Duration::from_secs(5));
            } else {
                run = 0;
                std::thread::sleep(Duration::from_millis(1000));
            }
        }
    });
}
