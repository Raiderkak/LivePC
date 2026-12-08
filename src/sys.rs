//! Low-level helpers: registry, services (sc.exe), scheduled tasks (schtasks.exe).

use std::io::ErrorKind;
use std::os::windows::process::CommandExt;
use std::process::Command;

use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Run a program without showing a console window.
/// Returns stdout (NUL bytes stripped, so UTF-16 output is still searchable as ASCII).
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;

    if out.status.success() {
        let mut bytes = out.stdout;
        bytes.retain(|b| *b != 0);
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        // Output of sc/schtasks is localized and in OEM codepage, so report only the exit code.
        Err(format!(
            "{program} завершился с кодом {}",
            out.status.code().unwrap_or(-1)
        ))
    }
}

// ---------------------------------------------------------------- registry

#[derive(Clone, Copy)]
pub enum Hive {
    Hklm,
    Hkcu,
}

pub fn root(h: Hive) -> RegKey {
    RegKey::predef(match h {
        Hive::Hklm => HKEY_LOCAL_MACHINE,
        Hive::Hkcu => HKEY_CURRENT_USER,
    })
}

pub fn reg_get(h: Hive, path: &str, name: &str) -> Option<u32> {
    root(h)
        .open_subkey_with_flags(path, KEY_READ)
        .ok()?
        .get_value::<u32, _>(name)
        .ok()
}

pub fn reg_set(h: Hive, path: &str, name: &str, value: u32) -> Result<(), String> {
    let (key, _) = root(h)
        .create_subkey(path)
        .map_err(|e| format!("реестр {path}: {e}"))?;
    key.set_value(name, &value)
        .map_err(|e| format!("реестр {path}\\{name}: {e}"))
}

/// Delete a value (= return to the Windows default). Missing value is not an error.
pub fn reg_del(h: Hive, path: &str, name: &str) -> Result<(), String> {
    match root(h).open_subkey_with_flags(path, KEY_SET_VALUE) {
        Ok(key) => match key.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("реестр {path}\\{name}: {e}")),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("реестр {path}: {e}")),
    }
}

// ---------------------------------------------------------------- services

const SVC_ROOT: &str = r"SYSTEM\CurrentControlSet\Services";

/// Start type from the registry: 2 = auto, 3 = manual, 4 = disabled.
/// `None` means the service does not exist on this system.
pub fn svc_start(name: &str) -> Option<u32> {
    reg_get(Hive::Hklm, &format!(r"{SVC_ROOT}\{name}"), "Start")
}

/// mode: "auto" | "delayed-auto" | "demand" | "disabled"
pub fn svc_config(name: &str, mode: &str) -> Result<(), String> {
    run("sc.exe", &["config", name, "start=", mode])
        .map(|_| ())
        .map_err(|e| format!("служба {name}: {e}"))?;
    if mode == "disabled" {
        let _ = run("sc.exe", &["stop", name]); // may already be stopped
    }
    Ok(())
}

// ---------------------------------------------------------------- tasks

/// `Some(true)` = task enabled, `Some(false)` = disabled, `None` = task not found.
pub fn task_enabled(path: &str) -> Option<bool> {
    let xml = run("schtasks.exe", &["/Query", "/TN", path, "/XML"]).ok()?;
    Some(!xml.contains("<Enabled>false</Enabled>"))
}

pub fn task_set(path: &str, enable: bool) -> Result<(), String> {
    let flag = if enable { "/ENABLE" } else { "/DISABLE" };
    run("schtasks.exe", &["/Change", "/TN", path, flag])
        .map(|_| ())
        .map_err(|e| format!("задача {path}: {e}"))
}

// ---------------------------------------------------------------- powershell

/// Run a PowerShell script (Windows PowerShell 5.1, where the Appx cmdlets live)
/// and return its stdout as UTF-8 text. Scripts should avoid double quotes.
pub fn ps(script: &str) -> Result<String, String> {
    let full = format!(
        "$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; {script}"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &full])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("powershell.exe: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ---------------------------------------------------------------- defender

/// Best-effort check of Defender Tamper Protection from the registry
/// (5 = on, 4 = off; other values - e.g. managed by Intune/MDE - are treated as "on").
/// If the key is missing (Defender replaced by another AV), returns false.
pub fn tamper_protection_on() -> bool {
    match reg_get(Hive::Hklm, r"SOFTWARE\Microsoft\Windows Defender\Features", "TamperProtection") {
        None | Some(0) | Some(4) => false,
        Some(_) => true,
    }
}

// ---------------------------------------------------------------- misc helpers

pub fn hive_name(h: Hive) -> &'static str {
    match h {
        Hive::Hklm => "HKLM",
        Hive::Hkcu => "HKCU",
    }
}

/// Expand %VAR% references; unknown variables are left untouched.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(j) = after.find('%') {
            let var = &after[..j];
            match std::env::var(var) {
                Ok(v) if !var.is_empty() => out.push_str(&v),
                _ => {
                    out.push('%');
                    out.push_str(var);
                    out.push('%');
                }
            }
            rest = &after[j + 1..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

pub fn program_data() -> String {
    std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())
}

pub fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Create a system restore point (Windows skips it if one was made in the last 24 h).
pub fn restore_point(desc: &str) -> Result<(), String> {
    let script = format!(
        "Enable-ComputerRestore -Drive ($env:SystemDrive + '\\'); \
         Checkpoint-Computer -Description '{desc}' -RestorePointType MODIFY_SETTINGS"
    );
    run("powershell.exe", &["-NoProfile", "-Command", &script]).map(|_| ())
}

// ---------------------------------------------------------------- more helpers

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// Local date/time as "dd.mm.yyyy hh:mm".
pub fn local_time_string() -> String {
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        format!("{:02}.{:02}.{} {:02}:{:02}", st.wDay, st.wMonth, st.wYear, st.wHour, st.wMinute)
    }
}

/// Runs a full command line exactly as written in the registry (quotes and arguments included)
/// through `cmd /S /C` and waits for it to finish. Returns the exit code.
pub fn run_cmdline(cmdline: &str) -> Result<i32, String> {
    let status = Command::new("cmd.exe")
        .raw_arg(format!("/S /C \"{cmdline}\""))
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("cmd.exe: {e}"))?;
    Ok(status.code().unwrap_or(-1))
}

pub fn service_exists(name: &str) -> bool {
    svc_start(name).is_some()
}
