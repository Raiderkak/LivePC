//! Scheduling: weekly automatic cleaning, start with Windows (both through Task Scheduler,
//! so the program can run elevated without a UAC prompt) and the headless `--autoclean` mode.

use std::fs;
use std::io::Write;

use crate::cleaner::{self, Special};
use crate::theme::fmt_bytes;
use crate::{history, sys};

pub const DAYS: [(&str, &str); 7] = [
    ("MON", "понедельник"),
    ("TUE", "вторник"),
    ("WED", "среда"),
    ("THU", "четверг"),
    ("FRI", "пятница"),
    ("SAT", "суббота"),
    ("SUN", "воскресенье"),
];

const TASK_CLEAN: &str = r"LIVEPC\AutoClean";
const TASK_START: &str = r"LIVEPC\Autostart";

fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "livepc.exe".into())
}

pub fn autoclean_enabled() -> bool {
    sys::task_enabled(&format!(r"\{TASK_CLEAN}")).is_some()
}

pub fn autostart_enabled() -> bool {
    sys::task_enabled(&format!(r"\{TASK_START}")).is_some()
}

pub fn autoclean_set(day: &str, hour: u32) -> Result<(), String> {
    let tr = format!("\"{}\" --autoclean", exe());
    let time = format!("{hour:02}:00");
    sys::run(
        "schtasks.exe",
        &["/Create", "/TN", TASK_CLEAN, "/TR", &tr, "/SC", "WEEKLY", "/D", day, "/ST", &time, "/RL", "HIGHEST", "/F"],
    )
    .map(|_| ())
}

pub fn autoclean_remove() -> Result<(), String> {
    sys::run("schtasks.exe", &["/Delete", "/TN", TASK_CLEAN, "/F"]).map(|_| ())
}

pub fn autostart_set(on: bool) -> Result<(), String> {
    if on {
        let tr = format!("\"{}\"", exe());
        sys::run("schtasks.exe", &["/Create", "/TN", TASK_START, "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F"]).map(|_| ())
    } else {
        sys::run("schtasks.exe", &["/Delete", "/TN", TASK_START, "/F"]).map(|_| ())
    }
}

/// Headless mode: cleans only the safe categories (no recycle bin, no DISM, nothing marked "caution")
/// and appends the result to %ProgramData%\LIVEPC\autoclean.log.
pub fn run_autoclean() {
    let log_path = format!(r"{}\LIVEPC\autoclean.log", sys::program_data());
    if let Some(dir) = std::path::Path::new(&log_path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let mut log = fs::OpenOptions::new().create(true).append(true).open(&log_path).ok();
    let mut say = |s: String| {
        if let Some(f) = log.as_mut() {
            let _ = writeln!(f, "[{}] {s}", sys::local_time_string());
        }
    };
    say("автоочистка запущена".into());
    let mut total = 0u64;
    for it in cleaner::all().iter().filter(|i| !i.caution && i.special == Special::None) {
        let st = cleaner::clean(it);
        total += st.bytes;
        say(format!("{}: освобождено {} (файлов {}, пропущено {})", it.title, fmt_bytes(st.bytes), st.files, st.failed));
    }
    say(format!("итого освобождено: {}", fmt_bytes(total)));
    history::log("info", &format!("Автоочистка: освобождено {}", fmt_bytes(total)), "");
}
