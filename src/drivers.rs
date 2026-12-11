//! Drivers: updates from Windows Update (official Microsoft channel), inventory,
//! and removal of old duplicate packages from the Driver Store.
//!
//! No third-party "driver packs" are used: drivers come only from the Windows Update Agent API
//! (the same source as Settings -> Windows Update -> Optional updates) and are cleaned with pnputil.

use std::fs;

use crate::sys;

#[derive(Clone)]
pub struct Update {
    pub id: String,
    pub title: String,
    pub vendor: String,
    pub class: String,
    pub date: String,
    pub size_mb: String,
    pub firmware: bool,
}

#[derive(Clone)]
pub struct DriverInfo {
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub date: String,
    pub class: String,
}

#[derive(Clone)]
pub struct OldPkg {
    /// Published name in the driver store, e.g. oem12.inf
    pub published: String,
    pub original: String,
    pub provider: String,
    pub class: String,
    pub version: String,
    pub date: String,
    pub newest: String,
}

fn fields(out: &str) -> Vec<Vec<String>> {
    out.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.split('|').map(|s| s.trim().to_string()).collect())
        .collect()
}

// ------------------------------------------------------------ Windows Update

const SCAN_UPDATES: &str = r#"
$ErrorActionPreference = 'Stop'
try {
  $s = New-Object -ComObject Microsoft.Update.Session
  $r = $s.CreateUpdateSearcher().Search('IsInstalled=0 and Type=''Driver'' and IsHidden=0')
  foreach ($u in $r.Updates) {
    $d = ''; if ($u.DriverVerDate) { $d = $u.DriverVerDate.ToString('yyyy-MM-dd') }
    $fw = (([string]$u.DriverClass) -eq 'Firmware') -or (([string]$u.Title) -match 'Firmware')
    ([string]$u.Identity.UpdateID) + '|' + (([string]$u.Title) -replace '\|','/') + '|' + ([string]$u.DriverManufacturer) + '|' + ([string]$u.DriverClass) + '|' + $d + '|' + [string]([math]::Round($u.MaxDownloadSize / 1MB, 1)) + '|' + [string]$fw
  }
  'DONE'
} catch { 'ERR ' + $_.Exception.Message }
"#;

pub fn scan_updates() -> Result<Vec<Update>, String> {
    let out = sys::ps(SCAN_UPDATES)?;
    let mut res = Vec::new();
    for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(e) = l.strip_prefix("ERR ") {
            return Err(e.to_string());
        }
        if l == "DONE" {
            continue;
        }
        let p: Vec<&str> = l.split('|').collect();
        if p.len() >= 7 {
            res.push(Update {
                id: p[0].into(),
                title: p[1].into(),
                vendor: p[2].into(),
                class: p[3].into(),
                date: p[4].into(),
                size_mb: p[5].into(),
                firmware: p[6].eq_ignore_ascii_case("true"),
            });
        }
    }
    Ok(res)
}

const INSTALL_UPDATES: &str = r#"
$ErrorActionPreference = 'Stop'
try {
  $ids = @(@@IDS@@)
  $s = New-Object -ComObject Microsoft.Update.Session
  $r = $s.CreateUpdateSearcher().Search('IsInstalled=0 and Type=''Driver'' and IsHidden=0')
  $coll = New-Object -ComObject Microsoft.Update.UpdateColl
  foreach ($u in $r.Updates) {
    if ($ids -contains ([string]$u.Identity.UpdateID)) {
      if (-not $u.EulaAccepted) { $u.AcceptEula() }
      [void]$coll.Add($u)
    }
  }
  if ($coll.Count -eq 0) {
    'ERR Обновления не найдены (возможно, уже установлены)'
  } else {
    'INFO Скачиваю: ' + $coll.Count
    $d = $s.CreateUpdateDownloader(); $d.Updates = $coll; [void]$d.Download()
    'INFO Устанавливаю...'
    $i = $s.CreateUpdateInstaller(); $i.Updates = $coll; $ir = $i.Install()
    for ($n = 0; $n -lt $coll.Count; $n++) {
      $res = $ir.GetUpdateResult($n)
      'RES ' + ([string]$coll.Item($n).Title) + '|' + [string]$res.ResultCode
    }
    'REBOOT ' + [string]$ir.RebootRequired
  }
} catch { 'ERR ' + $_.Exception.Message }
"#;

/// Downloads and installs the selected driver updates. Returns human-readable log lines.
pub fn install(ids: &[String]) -> Vec<String> {
    let list = ids.iter().map(|i| format!("'{}'", i.replace('\'', ""))).collect::<Vec<_>>().join(",");
    let script = INSTALL_UPDATES.replace("@@IDS@@", &list);
    let out = match sys::ps(&script) {
        Ok(o) => o,
        Err(e) => return vec![format!("  ошибка запуска PowerShell: {e}")],
    };
    let mut lines = Vec::new();
    for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(r) = l.strip_prefix("ERR ") {
            lines.push(format!("  ошибка: {r}"));
        } else if let Some(r) = l.strip_prefix("INFO ") {
            lines.push(format!("  {r}"));
        } else if let Some(r) = l.strip_prefix("RES ") {
            let (title, code) = r.rsplit_once('|').unwrap_or((r, "?"));
            let verdict = match code {
                "2" => "установлено",
                "3" => "установлено с предупреждениями",
                "4" => "не удалось установить",
                "5" => "прервано",
                _ => "статус неизвестен",
            };
            lines.push(format!("  {title}: {verdict}"));
        } else if let Some(r) = l.strip_prefix("REBOOT ") {
            if r.eq_ignore_ascii_case("true") {
                lines.push("  Требуется перезагрузка, чтобы завершить установку.".into());
            }
        }
    }
    lines
}

// ------------------------------------------------------------ inventory

const INSTALLED: &str = r#"
Get-CimInstance Win32_PnPSignedDriver | Where-Object { $_.DeviceName } | ForEach-Object {
  $d = ''; if ($_.DriverDate) { $d = $_.DriverDate.ToString('yyyy-MM-dd') }
  (([string]$_.DeviceName) -replace '\|','/') + '|' + [string]$_.Manufacturer + '|' + [string]$_.DriverVersion + '|' + $d + '|' + [string]$_.DeviceClass
}
"#;

const PROBLEMS: &str = r#"
Get-CimInstance Win32_PnPEntity | Where-Object { $_.ConfigManagerErrorCode -ne 0 } | ForEach-Object {
  (([string]$_.Name) -replace '\|','/') + '|' + [string]$_.ConfigManagerErrorCode
}
"#;

/// Installed drivers and devices that Windows reports as problematic ("name (error code N)").
pub fn installed() -> (Vec<DriverInfo>, Vec<String>) {
    let mut drivers: Vec<DriverInfo> = sys::ps(INSTALLED)
        .map(|o| {
            fields(&o)
                .into_iter()
                .filter(|p| p.len() >= 5)
                .map(|p| DriverInfo {
                    name: p[0].clone(),
                    vendor: p[1].clone(),
                    version: p[2].clone(),
                    date: p[3].clone(),
                    class: p[4].clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    drivers.sort_by(|a, b| a.date.cmp(&b.date)); // oldest first

    let problems = sys::ps(PROBLEMS)
        .map(|o| {
            fields(&o)
                .into_iter()
                .filter(|p| p.len() >= 2)
                .map(|p| format!("{} (код ошибки {})", p[0], p[1]))
                .collect()
        })
        .unwrap_or_default();
    (drivers, problems)
}

// ------------------------------------------------------------ driver store

const FIND_OLD: &str = r#"
$ErrorActionPreference = 'Stop'
try {
  $all = @(Get-WindowsDriver -Online)
  $groups = $all | Group-Object { (Split-Path ([string]$_.OriginalFileName) -Leaf).ToLower() + '|' + [string]$_.ProviderName + '|' + [string]$_.ClassName }
  foreach ($g in $groups) {
    if ($g.Count -gt 1) {
      $sorted = @($g.Group | Sort-Object -Descending -Property @{Expression={ try { [version]$_.Version } catch { [version]'0.0.0.0' } }}, @{Expression={ $_.Date }})
      $keep = $sorted[0]
      foreach ($o in ($sorted | Select-Object -Skip 1)) {
        if ($o.BootCritical) { continue }
        $dt = ''; if ($o.Date) { $dt = $o.Date.ToString('yyyy-MM-dd') }
        [string]$o.Driver + '|' + (Split-Path ([string]$o.OriginalFileName) -Leaf) + '|' + [string]$o.ProviderName + '|' + [string]$o.ClassName + '|' + [string]$o.Version + '|' + $dt + '|' + [string]$keep.Version
      }
    }
  }
  'DONE'
} catch { 'ERR ' + $_.Exception.Message }
"#;

/// Older duplicates: same INF name + provider + class, where a newer version is also installed.
pub fn find_old() -> Result<Vec<OldPkg>, String> {
    let out = sys::ps(FIND_OLD)?;
    let mut res = Vec::new();
    for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(e) = l.strip_prefix("ERR ") {
            return Err(e.to_string());
        }
        if l == "DONE" {
            continue;
        }
        let p: Vec<&str> = l.split('|').collect();
        if p.len() >= 7 {
            res.push(OldPkg {
                published: p[0].into(),
                original: p[1].into(),
                provider: p[2].into(),
                class: p[3].into(),
                version: p[4].into(),
                date: p[5].into(),
                newest: p[6].into(),
            });
        }
    }
    Ok(res)
}

/// Exports each package (backup) and then deletes it with `pnputil /delete-driver` WITHOUT /force,
/// so Windows refuses to remove a driver that is still bound to a device.
pub fn delete_old(pkgs: &[OldPkg]) -> Vec<String> {
    let backup_root = format!(r"{}\LIVEPC\DriverBackup\drv-{}", sys::program_data(), sys::unix_secs());
    let mut lines = vec![format!("  бэкап удаляемых пакетов: {backup_root}")];
    let mut removed = 0usize;
    for p in pkgs {
        let name = p.published.replace(['\\', '/', '"'], "");
        let dest = format!(r"{backup_root}\{}", name.replace('.', "_"));
        if fs::create_dir_all(&dest).is_err() {
            lines.push(format!("  {name}: не удалось создать папку бэкапа, пропущено"));
            continue;
        }
        if sys::run("pnputil.exe", &["/export-driver", &name, &dest]).is_err() {
            lines.push(format!("  {name}: не удалось сделать бэкап, пропущено"));
            continue;
        }
        match sys::run("pnputil.exe", &["/delete-driver", &name]) {
            Ok(_) => {
                removed += 1;
                lines.push(format!("  удалён: {name} ({} {})", p.provider, p.version));
            }
            Err(_) => lines.push(format!("  {name}: Windows отказалась удалять (драйвер используется) - оставлен")),
        }
    }
    if removed > 0 {
        crate::history::log("drivers", &format!("Удалены старые драйверы: {removed}"), &backup_root);
    }
    lines
}

/// Exports all third-party drivers to a folder; returns the folder path.
pub fn backup_all() -> Result<String, String> {
    let dest = format!(r"{}\LIVEPC\DriverBackup\all-{}", sys::program_data(), sys::unix_secs());
    fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    let out = sys::ps(&format!(
        "try {{ Export-WindowsDriver -Online -Destination '{dest}' | Out-Null; 'OK' }} catch {{ 'ERR ' + $_.Exception.Message }}"
    ))?;
    match out.lines().last().map(str::trim) {
        Some("OK") => Ok(dest),
        Some(l) if l.starts_with("ERR ") => Err(l[4..].to_string()),
        _ => Err("неизвестный ответ PowerShell".into()),
    }
}
