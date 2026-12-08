//! Client for the LIVEPC sensor helper (sensors\LivePcSensors.exe, built from /sensors with
//! LibreHardwareMonitorLib). The helper prints one text frame per second; we parse it here.

use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;

use crate::app::Msg;
use crate::monitor::{Temp, Update};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct Sensor {
    pub hw_type: String,
    pub hw_name: String,
    pub kind: String,
    pub name: String,
    pub value: f32,
}

#[derive(Clone)]
pub struct Proc {
    pub name: String,
    pub cpu: f32,
    pub ram_mb: f32,
    pub gpu: f32,
}

#[derive(Clone, Default)]
pub struct Frame {
    pub sensors: Vec<Sensor>,
    pub procs: Vec<Proc>,
    pub gpu_total: Option<f32>,
    pub error: Option<String>,
}

pub fn helper_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join("sensors").join("LivePcSensors.exe");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

fn num(s: &str) -> Option<f32> {
    s.trim().replace(',', ".").parse::<f32>().ok()
}

fn parse_line(f: &mut Frame, l: &str) {
    let p: Vec<&str> = l.split('|').collect();
    match p[0] {
        "S" if p.len() >= 6 => {
            if let Some(v) = num(p[5]) {
                f.sensors.push(Sensor {
                    hw_type: p[1].into(),
                    hw_name: p[2].into(),
                    kind: p[3].into(),
                    name: p[4].into(),
                    value: v,
                });
            }
        }
        "P" if p.len() >= 5 => f.procs.push(Proc {
            name: p[1].into(),
            cpu: num(p[2]).unwrap_or(0.0),
            ram_mb: num(p[3]).unwrap_or(0.0),
            gpu: num(p[4]).unwrap_or(0.0),
        }),
        "G" if p.len() >= 2 => f.gpu_total = num(p[1]),
        "ERR" if p.len() >= 2 => f.error = Some(p[1].into()),
        _ => {}
    }
}

fn hw_kind(hw_type: &str) -> &'static str {
    match hw_type {
        "Cpu" => "CPU",
        "GpuNvidia" | "GpuAmd" | "GpuIntel" => "GPU",
        "Memory" => "RAM",
        "Motherboard" | "SuperIO" | "EmbeddedController" => "Board",
        "Storage" => "Disk",
        _ => "Other",
    }
}

fn is_gpu(hw_type: &str) -> bool {
    hw_type.starts_with("Gpu")
}

impl Frame {
    /// Temperature tiles: one CPU tile, all GPU / disk / RAM sensors, a few board sensors.
    pub fn temps(&self) -> Vec<Temp> {
        let mut cpu: Vec<Temp> = Vec::new();
        let mut board: Vec<Temp> = Vec::new();
        let mut rest: Vec<Temp> = Vec::new();
        for s in self.sensors.iter().filter(|s| s.kind == "Temperature" && s.value > 0.0 && s.value < 130.0) {
            let n = s.name.as_str();
            if n.contains("Distance to TjMax") || n.contains("Warning") || n.contains("Critical") || n.contains("Limit") {
                continue;
            }
            let kind = hw_kind(&s.hw_type);
            if kind == "Other" {
                continue;
            }
            let t = Temp {
                kind: kind.into(),
                name: format!("{} · {}", s.name, s.hw_name),
                value: s.value,
                source: "LibreHardwareMonitor".into(),
            };
            match kind {
                "CPU" => cpu.push(t),
                "Board" => board.push(t),
                _ => rest.push(t),
            }
        }
        let mut out: Vec<Temp> = Vec::new();
        if !cpu.is_empty() {
            let pref = ["Package", "Core Max", "Tctl", "Tdie", "Average", "Total"];
            let pick = pref
                .iter()
                .find_map(|p| cpu.iter().find(|t| t.name.contains(p)))
                .unwrap_or(&cpu[0])
                .clone();
            out.push(pick);
        }
        out.extend(rest);
        out.extend(board.into_iter().take(6));
        out
    }

    pub fn cores(&self) -> Vec<(String, f32)> {
        let mut v: Vec<(u32, f32)> = self
            .sensors
            .iter()
            .filter(|s| s.hw_type == "Cpu" && s.kind == "Load" && s.name.starts_with("CPU Core #") && !s.name.contains("Thread"))
            .filter_map(|s| s.name.trim_start_matches("CPU Core #").trim().parse::<u32>().ok().map(|n| (n, s.value)))
            .collect();
        v.sort_by_key(|(n, _)| *n);
        v.into_iter().map(|(n, l)| (format!("Ядро {n}"), l)).collect()
    }

    pub fn fans(&self) -> Vec<(String, f32)> {
        self.sensors
            .iter()
            .filter(|s| s.kind == "Fan")
            .map(|s| (format!("{} · {}", s.name, s.hw_name), s.value))
            .collect()
    }

    fn find(&self, hw: impl Fn(&str) -> bool, kind: &str, name: &str) -> Option<f32> {
        self.sensors.iter().find(|s| hw(&s.hw_type) && s.kind == kind && s.name == name).map(|s| s.value)
    }

    pub fn cpu_power(&self) -> Option<f32> {
        self.find(|h| h == "Cpu", "Power", "CPU Package")
    }

    pub fn gpu_power(&self) -> Option<f32> {
        self.find(is_gpu, "Power", "GPU Package").or_else(|| self.find(is_gpu, "Power", "GPU Power"))
    }

    pub fn gpu_load(&self) -> Option<f32> {
        // prefer a discrete GPU over an integrated one
        let order = |t: &str| if t == "GpuIntel" { 1 } else { 0 };
        self.sensors
            .iter()
            .filter(|s| is_gpu(&s.hw_type) && s.kind == "Load" && s.name == "GPU Core")
            .min_by_key(|s| order(&s.hw_type))
            .map(|s| s.value)
            .or(self.gpu_total)
    }

    pub fn gpu_name(&self) -> Option<String> {
        let order = |t: &str| if t == "GpuIntel" { 1 } else { 0 };
        self.sensors.iter().filter(|s| is_gpu(&s.hw_type)).min_by_key(|s| order(&s.hw_type)).map(|s| s.hw_name.clone())
    }

    /// "x.x / y.y ГБ видеопамяти"
    pub fn vram_text(&self) -> Option<String> {
        let name = self.gpu_name()?;
        let get = |n: &str| {
            self.sensors
                .iter()
                .find(|s| is_gpu(&s.hw_type) && s.hw_name == name && s.kind == "SmallData" && s.name == n)
                .map(|s| s.value)
        };
        let used = get("GPU Memory Used")?;
        let total = get("GPU Memory Total")?;
        Some(format!("{:.1} / {:.1} ГБ видеопамяти", used / 1024.0, total / 1024.0))
    }

    pub fn top_cpu(&self, n: usize) -> Vec<&Proc> {
        let mut v: Vec<&Proc> = self.procs.iter().filter(|p| p.cpu > 0.05).collect();
        v.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(n);
        v
    }

    pub fn top_ram(&self, n: usize) -> Vec<&Proc> {
        let mut v: Vec<&Proc> = self.procs.iter().collect();
        v.sort_by(|a, b| b.ram_mb.partial_cmp(&a.ram_mb).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(n);
        v
    }

    pub fn top_gpu(&self, n: usize) -> Vec<&Proc> {
        let mut v: Vec<&Proc> = self.procs.iter().filter(|p| p.gpu > 0.05).collect();
        v.sort_by(|a, b| b.gpu.partial_cmp(&a.gpu).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(n);
        v
    }
}

// ------------------------------------------------------------ process control

fn spawn_reader(child: &mut Child, tx: Sender<Msg>, ctx: egui::Context) {
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut frame = Frame::default();
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let l = line.trim();
                if l == "END" {
                    let done = std::mem::take(&mut frame);
                    let _ = tx.send(Msg::Monitor(Update::Helper(done)));
                    ctx.request_repaint();
                } else if !l.is_empty() {
                    parse_line(&mut frame, l);
                }
            }
        });
    }
}

/// Starts the helper while the dashboard is visible and stops it otherwise.
pub fn start(tx: Sender<Msg>, ctx: egui::Context, active: Arc<AtomicBool>) {
    let Some(path) = helper_path() else {
        let _ = tx.send(Msg::Monitor(Update::HelperMissing));
        return;
    };
    std::thread::spawn(move || {
        let mut child: Option<Child> = None;
        loop {
            let on = active.load(Ordering::Relaxed);
            if on && child.is_none() {
                let parent = std::process::id().to_string();
                match Command::new(&path)
                    .arg("--parent")
                    .arg(&parent)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                {
                    Ok(mut c) => {
                        spawn_reader(&mut c, tx.clone(), ctx.clone());
                        child = Some(c);
                    }
                    Err(_) => {
                        let _ = tx.send(Msg::Monitor(Update::HelperMissing));
                        std::thread::sleep(Duration::from_secs(10));
                    }
                }
            } else if !on {
                if let Some(mut c) = child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            if let Some(c) = child.as_mut() {
                if let Ok(Some(_)) = c.try_wait() {
                    child = None; // exited on its own: restart after a pause
                    std::thread::sleep(Duration::from_secs(3));
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
