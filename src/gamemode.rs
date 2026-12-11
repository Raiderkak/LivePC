//! Game mode: high-performance power plan, Game DVR off, chosen background services paused.
//! Everything is recorded in settings.txt so it can be fully restored (even after restarting LIVEPC).

use crate::settings;
use crate::sys::{self, Hive};

/// (service name, description). The user picks which of them to pause.
pub const SERVICES: [(&str, &str); 6] = [
    ("WSearch", "Индексация поиска Windows"),
    ("SysMain", "SysMain (Superfetch)"),
    ("DiagTrack", "Телеметрия Windows"),
    ("wuauserv", "Центр обновления Windows (на время игры)"),
    ("BITS", "Фоновая передача данных (BITS)"),
    ("Spooler", "Диспетчер печати"),
];

const HIGH_PERF: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

/// (hive, path, value name, value while gaming)
const REGS: [(Hive, &str, &str, u32); 3] = [
    (Hive::Hkcu, r"System\GameConfigStore", "GameDVR_Enabled", 0),
    (Hive::Hkcu, r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", 0),
    (Hive::Hkcu, r"Software\Microsoft\GameBar", "AutoGameModeEnabled", 1),
];

#[derive(Clone, Default)]
pub struct GameState {
    pub on: bool,
    pub plan: String,
    pub stopped: Vec<String>,
}

pub fn load() -> GameState {
    GameState {
        on: settings::get("game_on").as_deref() == Some("1"),
        plan: settings::get("game_plan").unwrap_or_default(),
        stopped: settings::get("game_stopped")
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
    }
}

fn save(st: &GameState) {
    settings::set("game_on", if st.on { "1" } else { "0" });
    settings::set("game_plan", &st.plan);
    settings::set("game_stopped", &st.stopped.join(","));
}

fn is_guid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && [8usize, 4, 4, 4, 12].iter().zip(&parts).all(|(n, p)| p.len() == *n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn find_guid(s: &str) -> Option<String> {
    let chars: Vec<char> = s.chars().collect();
    for i in 0..chars.len().saturating_sub(35) {
        let cand: String = chars[i..i + 36].iter().collect();
        if is_guid(&cand) {
            return Some(cand);
        }
    }
    None
}

fn running_services(names: &[String]) -> Vec<String> {
    if names.is_empty() {
        return Vec::new();
    }
    let list = names.iter().map(|n| format!("'{}'", n.replace('\'', ""))).collect::<Vec<_>>().join(",");
    sys::ps(&format!(
        "Get-Service -Name {list} -ErrorAction SilentlyContinue | Where-Object {{ $_.Status -eq 'Running' }} | ForEach-Object {{ $_.Name }}"
    ))
    .map(|o| o.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
    .unwrap_or_default()
}

pub fn enable(selected: &[String]) -> (Vec<String>, GameState) {
    let mut log = Vec::new();
    let mut st = load();

    if !st.on {
        // remember what to restore
        st.plan = sys::run("powercfg.exe", &["/getactivescheme"]).ok().and_then(|o| find_guid(&o)).unwrap_or_default();
        for (i, (hive, path, name, _)) in REGS.iter().enumerate() {
            let prev = sys::reg_get(*hive, path, name).map(|v| v.to_string()).unwrap_or_else(|| "none".into());
            settings::set(&format!("game_reg{i}"), &prev);
        }
        st.stopped.clear();
    }

    // power plan
    let mut ok = sys::run("powercfg.exe", &["/setactive", HIGH_PERF]).is_ok();
    if !ok {
        // the plan may be hidden on some laptops: create it from the template and activate that copy
        if let Ok(out) = sys::run("powercfg.exe", &["/duplicatescheme", HIGH_PERF]) {
            if let Some(g) = find_guid(&out) {
                ok = sys::run("powercfg.exe", &["/setactive", &g]).is_ok();
            }
        }
    }
    log.push(if ok { "  схема питания: «Высокая производительность»".into() } else { "  схему питания переключить не удалось".to_string() });

    // Game DVR off, Windows Game Mode on
    for (hive, path, name, value) in REGS.iter() {
        let _ = sys::reg_set(*hive, path, name, *value);
    }
    log.push("  фоновая запись игр (Game DVR) выключена".into());

    // pause chosen services
    let running = running_services(selected);
    for s in running {
        if sys::run("net.exe", &["stop", &s, "/y"]).is_ok() {
            log.push(format!("  служба приостановлена: {s}"));
            if !st.stopped.contains(&s) {
                st.stopped.push(s);
            }
        }
    }
    st.on = true;
    save(&st);
    (log, st)
}

pub fn disable() -> (Vec<String>, GameState) {
    let mut log = Vec::new();
    let mut st = load();

    if !st.plan.is_empty() {
        let ok = sys::run("powercfg.exe", &["/setactive", &st.plan]).is_ok();
        log.push(if ok { "  схема питания возвращена".into() } else { "  схему питания вернуть не удалось".to_string() });
    }
    for (i, (hive, path, name, _)) in REGS.iter().enumerate() {
        match settings::get(&format!("game_reg{i}")).as_deref() {
            Some("none") | None => {
                let _ = sys::reg_del(*hive, path, name);
            }
            Some(v) => {
                if let Ok(n) = v.parse::<u32>() {
                    let _ = sys::reg_set(*hive, path, name, n);
                }
            }
        }
    }
    log.push("  настройки Game DVR возвращены".into());
    for s in st.stopped.drain(..) {
        let ok = sys::run("net.exe", &["start", &s]).is_ok();
        log.push(if ok { format!("  служба запущена: {s}") } else { format!("  службу не удалось запустить: {s}") });
    }
    st.on = false;
    save(&st);
    (log, st)
}
