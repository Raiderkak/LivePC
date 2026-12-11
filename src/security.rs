//! "Is my PC protected?" - read-only checks of the main Windows protections.

use crate::sys;

#[derive(Clone)]
pub struct Check {
    pub id: String,
    /// ok | warn | bad | na
    pub state: String,
    pub detail: String,
}

pub fn title(id: &str) -> &'static str {
    match id {
        "defender" => "Антивирус Microsoft Defender",
        "firewall" => "Брандмауэр Windows",
        "uac" => "Контроль учётных записей (UAC)",
        "bitlocker" => "Шифрование диска (BitLocker)",
        "rdp" => "Удалённый рабочий стол (RDP)",
        "smb1" => "Старый протокол SMBv1",
        "secureboot" => "Безопасная загрузка (Secure Boot)",
        "tpm" => "Модуль TPM",
        "guest" => "Гостевая учётная запись",
        _ => "Проверка",
    }
}

/// Plain-language advice shown when the check is not "ok".
pub fn advice(id: &str) -> &'static str {
    match id {
        "defender" => "Включите защиту в реальном времени в «Безопасности Windows» или установите другой антивирус.",
        "firewall" => "Включите брандмауэр: Безопасность Windows → Брандмауэр и защита сети.",
        "uac" => "Включите UAC в «Изменение параметров контроля учётных записей» - он защищает от скрытых установок.",
        "bitlocker" => "Шифрование защищает данные при краже ноутбука. Доступно не на всех редакциях Windows.",
        "rdp" => "Если удалённый доступ вам не нужен, выключите его: Параметры → Система → Удалённый рабочий стол.",
        "smb1" => "SMBv1 устарел и уязвим. Отключите: «Включение или отключение компонентов Windows» → Поддержка общего доступа к файлам SMB 1.0.",
        "secureboot" => "Включается в настройках UEFI (BIOS). Нужна для защиты от загрузочных вирусов и для Windows 11.",
        "tpm" => "TPM включается в UEFI (BIOS). Нужен для Windows 11 и шифрования диска.",
        "guest" => "Гостевая запись не нужна: отключите её в «Управление компьютером» → Локальные пользователи.",
        _ => "",
    }
}

const SCAN: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
function C($id, $state, $detail) { 'CHK|' + $id + '|' + $state + '|' + $detail }

try {
  $m = Get-MpComputerStatus -ErrorAction Stop
  if ($m.RealTimeProtectionEnabled) { C 'defender' 'ok' ('Защита в реальном времени включена; базы вирусов от ' + $m.AntivirusSignatureLastUpdated.ToString('dd.MM.yyyy')) }
  else { C 'defender' 'bad' 'Защита в реальном времени выключена' }
} catch { C 'defender' 'na' 'Статус получить не удалось (возможно, установлен другой антивирус)' }

try {
  $off = @(Get-NetFirewallProfile -ErrorAction Stop | Where-Object { -not $_.Enabled })
  if ($off.Count -eq 0) { C 'firewall' 'ok' 'Включён для всех профилей сети' }
  else { C 'firewall' 'bad' ('Выключен для профилей: ' + (($off | ForEach-Object { $_.Name }) -join ', ')) }
} catch { C 'firewall' 'na' 'Не удалось проверить' }

$lua = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System').EnableLUA
if ($lua -eq 1) { C 'uac' 'ok' 'Включён' } elseif ($null -eq $lua) { C 'uac' 'na' 'Не удалось проверить' } else { C 'uac' 'bad' 'Выключен' }

try {
  $dl = $env:SystemDrive
  $v = Get-CimInstance -Namespace 'root\CIMV2\Security\MicrosoftVolumeEncryption' -ClassName Win32_EncryptableVolume -Filter ('DriveLetter=''' + $dl + '''') -ErrorAction Stop
  if ($v.ProtectionStatus -eq 1) { C 'bitlocker' 'ok' 'Системный диск зашифрован' } else { C 'bitlocker' 'warn' 'Системный диск не зашифрован' }
} catch { C 'bitlocker' 'na' 'Недоступно на этой редакции Windows' }

$rdp = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server').fDenyTSConnections
if ($rdp -eq 1) { C 'rdp' 'ok' 'Удалённый доступ выключен' } elseif ($null -eq $rdp) { C 'rdp' 'na' 'Не удалось проверить' } else { C 'rdp' 'warn' 'Удалённый доступ включён' }

try {
  $s1 = (Get-SmbServerConfiguration -ErrorAction Stop).EnableSMB1Protocol
  if ($s1) { C 'smb1' 'bad' 'SMBv1 включён' } else { C 'smb1' 'ok' 'Отключён' }
} catch { C 'smb1' 'na' 'Не удалось проверить' }

try {
  if (Confirm-SecureBootUEFI -ErrorAction Stop) { C 'secureboot' 'ok' 'Включена' } else { C 'secureboot' 'warn' 'Выключена' }
} catch { C 'secureboot' 'na' 'Недоступна (старый BIOS или не UEFI)' }

try {
  $t = Get-Tpm -ErrorAction Stop
  if ($t.TpmPresent -and $t.TpmReady) { C 'tpm' 'ok' 'Есть и готов к работе' } elseif ($t.TpmPresent) { C 'tpm' 'warn' 'Есть, но не готов' } else { C 'tpm' 'warn' 'Не обнаружен' }
} catch { C 'tpm' 'na' 'Не удалось проверить' }

try {
  $g = Get-LocalUser -Name 'Guest' -ErrorAction Stop
  if ($g.Enabled) { C 'guest' 'warn' 'Включена' } else { C 'guest' 'ok' 'Отключена' }
} catch { C 'guest' 'na' 'Не удалось проверить' }
'END'
"#;

pub fn scan() -> Vec<Check> {
    sys::ps(SCAN)
        .map(|o| {
            o.lines()
                .map(str::trim)
                .filter_map(|l| {
                    let p: Vec<&str> = l.splitn(4, '|').collect();
                    if p.len() == 4 && p[0] == "CHK" {
                        Some(Check { id: p[1].into(), state: p[2].into(), detail: p[3].into() })
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 0..100: ok = 1 point, warn = half, bad = 0; unavailable checks are ignored.
pub fn score(checks: &[Check]) -> Option<f32> {
    let counted: Vec<&Check> = checks.iter().filter(|c| c.state != "na").collect();
    if counted.is_empty() {
        return None;
    }
    let points: f32 = counted
        .iter()
        .map(|c| match c.state.as_str() {
            "ok" => 1.0,
            "warn" => 0.5,
            _ => 0.0,
        })
        .sum();
    Some(points / counted.len() as f32 * 100.0)
}
