//! Catalog of removable Windows apps + remove / restore logic.
//!
//! Appx removal has two layers:
//!   * installed copies   -> Remove-AppxPackage -AllUsers
//!   * provisioned image  -> Remove-AppxProvisionedPackage (what new user accounts get)
//! The second one is optional (checkbox in the UI) because it makes restoring harder.

use crate::sys;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    Safe,
    Caution,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Appx,
    Store,
    OneDrive,
}

pub struct AppEntry {
    pub group: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    /// Appx package names; `*` wildcards allowed at either end.
    pub patterns: &'static [&'static str],
    pub risk: Risk,
    pub kind: Kind,
}

const G_ADS: &str = "Реклама и партнёрский мусор";
const G_MS: &str = "Приложения Microsoft, нужные не всем";
const G_XBOX: &str = "Xbox и игры";
const G_CAUTION: &str = "Осторожно";

fn e(group: &'static str, title: &'static str, desc: &'static str, patterns: &'static [&'static str], risk: Risk) -> AppEntry {
    AppEntry { group, title, desc, patterns, risk, kind: Kind::Appx }
}

pub fn all() -> Vec<AppEntry> {
    use Risk::*;
    vec![
        // ------------------------------------------------ ads / junk
        e(G_ADS, "Партнёрские приложения",
          "Candy Crush, TikTok, Disney+, Spotify, Instagram, Facebook, Netflix и другие «рекомендованные» установки.",
          &["*CandyCrush*", "*Disney*", "*Spotify*", "*TikTok*", "*Instagram*", "*Facebook*", "*Twitter*",
            "*LinkedIn*", "*Netflix*", "*PrimeVideo*", "*Duolingo*", "*Hulu*"], Safe),
        e(G_ADS, "Microsoft Solitaire Collection", "Пасьянсы с рекламой.", &["Microsoft.MicrosoftSolitaireCollection"], Safe),
        e(G_ADS, "Microsoft 365 (Office Hub)", "Ярлык-заглушка для Office и подписки.", &["Microsoft.MicrosoftOfficeHub"], Safe),
        e(G_ADS, "Clipchamp", "Видеоредактор Microsoft.", &["Clipchamp.Clipchamp"], Safe),
        e(G_ADS, "Microsoft Teams (личный)", "Встроенный чат Teams для дома.", &["MicrosoftTeams", "MSTeams"], Safe),
        e(G_ADS, "Центр отзывов", "Отправка отзывов в Microsoft.", &["Microsoft.WindowsFeedbackHub"], Safe),
        e(G_ADS, "Советы (Tips)", "Подсказки «Начало работы».", &["Microsoft.Getstarted"], Safe),
        e(G_ADS, "Техническая поддержка (Get Help)", "Чат с поддержкой Microsoft.", &["Microsoft.GetHelp"], Safe),
        e(G_ADS, "Cortana", "Голосовой помощник (давно не развивается).", &["Microsoft.549981C3F5F10"], Safe),
        e(G_ADS, "Bing Search", "Веб-поиск Bing в «Пуске».", &["Microsoft.BingSearch"], Safe),
        // ------------------------------------------------ Microsoft apps
        e(G_MS, "Новости", "Microsoft Start / Bing News.", &["Microsoft.BingNews"], Safe),
        e(G_MS, "Погода", "Приложение «Погода».", &["Microsoft.BingWeather"], Safe),
        e(G_MS, "Карты", "Windows Maps.", &["Microsoft.WindowsMaps"], Safe),
        e(G_MS, "Люди", "Контакты Microsoft.", &["Microsoft.People"], Safe),
        e(G_MS, "Связь с телефоном (Phone Link)", "Синхронизация с Android/iPhone.", &["Microsoft.YourPhone"], Safe),
        e(G_MS, "Skype", "Устаревший встроенный Skype.", &["Microsoft.SkypeApp"], Safe),
        e(G_MS, "Microsoft To Do", "Список задач.", &["Microsoft.Todos"], Safe),
        e(G_MS, "Power Automate", "Автоматизация действий.", &["Microsoft.PowerAutomateDesktop"], Safe),
        e(G_MS, "Dev Home", "Панель для разработчиков.", &["Microsoft.Windows.DevHome"], Safe),
        e(G_MS, "Mixed Reality Portal", "Смешанная реальность.", &["Microsoft.MixedReality.Portal"], Safe),
        e(G_MS, "3D-приложения и Paint 3D", "3D Viewer, 3D Builder, Print 3D, Paint 3D (обычный Paint остаётся).",
          &["Microsoft.Microsoft3DViewer", "Microsoft.3DBuilder", "Microsoft.Print3D", "Microsoft.MSPaint"], Safe),
        e(G_MS, "Microsoft Family", "Семейная безопасность.", &["MicrosoftCorporationII.MicrosoftFamily"], Safe),
        e(G_MS, "Приложение Copilot", "Отдельное приложение Copilot.", &["Microsoft.Copilot"], Safe),
        e(G_MS, "Почта и Календарь", "Классическое приложение Mail & Calendar.", &["microsoft.windowscommunicationsapps"], Caution),
        e(G_MS, "Новый Outlook", "Outlook for Windows.", &["Microsoft.OutlookForWindows"], Caution),
        e(G_MS, "Media Player (Groove)", "Встроенный проигрыватель музыки.", &["Microsoft.ZuneMusic"], Caution),
        e(G_MS, "Кино и ТВ", "Видеоплеер Microsoft.", &["Microsoft.ZuneVideo"], Caution),
        e(G_MS, "Sticky Notes", "Заметки на рабочем столе.", &["Microsoft.MicrosoftStickyNotes"], Caution),
        e(G_MS, "Будильники и часы", "Таймеры, будильники.", &["Microsoft.WindowsAlarms"], Caution),
        e(G_MS, "Запись голоса", "Диктофон.", &["Microsoft.WindowsSoundRecorder"], Caution),
        // ------------------------------------------------ Xbox
        e(G_XBOX, "Приложение Xbox", "Xbox App / Gaming App.", &["Microsoft.GamingApp", "Microsoft.XboxApp"], Caution),
        e(G_XBOX, "Xbox Game Bar", "Оверлей Win+G и запись игр.", &["Microsoft.XboxGamingOverlay", "Microsoft.XboxSpeechToTextOverlay"], Caution),
        e(G_XBOX, "Xbox Identity / TCUI", "Вход в Xbox-аккаунт из игр. Без него часть игр не сможет авторизоваться.",
          &["Microsoft.XboxIdentityProvider", "Microsoft.Xbox.TCUI"], Caution),
        // ------------------------------------------------ caution
        AppEntry {
            group: G_CAUTION,
            title: "OneDrive",
            desc: "Удаляет клиент OneDrive. Файлы в облаке не затрагиваются, но папки «Документы/Изображения», \
                   если были синхронизированы, нужно проверить.",
            patterns: &[],
            risk: Caution,
            kind: Kind::OneDrive,
        },
        AppEntry {
            group: G_CAUTION,
            title: "Microsoft Store",
            desc: "Без него перестанут устанавливаться и обновляться приложения из магазина (в том числе Фотографии, \
                   Блокнот, Калькулятор). Вернуть: «Восстановить» (использует wsreset -i).",
            patterns: &["Microsoft.WindowsStore", "Microsoft.StorePurchaseApp"],
            risk: Danger,
            kind: Kind::Store,
        },
    ]
}

// ------------------------------------------------------------ detection

fn name_matches(pat: &str, name: &str) -> bool {
    let p = pat.to_ascii_lowercase();
    let n = name.to_ascii_lowercase();
    let core = p.trim_matches('*');
    match (p.starts_with('*'), p.ends_with('*') && p.len() > 1) {
        (true, true) => n.contains(core),
        (true, false) => n.ends_with(core),
        (false, true) => n.starts_with(core),
        _ => n == core,
    }
}

/// Names of all Appx packages installed for any user.
pub fn list_installed() -> Result<Vec<String>, String> {
    let out = sys::ps("Get-AppxPackage -AllUsers | Select-Object -ExpandProperty Name")?;
    Ok(out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

pub fn is_installed(entry: &AppEntry, installed_names: &[String]) -> bool {
    match entry.kind {
        Kind::OneDrive => onedrive_installed(),
        _ => entry
            .patterns
            .iter()
            .any(|p| installed_names.iter().any(|n| name_matches(p, n))),
    }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn onedrive_installed() -> bool {
    let mut candidates = Vec::new();
    if let Some(v) = env("LOCALAPPDATA") {
        candidates.push(format!(r"{v}\Microsoft\OneDrive\OneDrive.exe"));
    }
    if let Some(v) = env("ProgramFiles") {
        candidates.push(format!(r"{v}\Microsoft OneDrive\OneDrive.exe"));
    }
    if let Some(v) = env("ProgramFiles(x86)") {
        candidates.push(format!(r"{v}\Microsoft OneDrive\OneDrive.exe"));
    }
    candidates.iter().any(|p| Path::new(p).exists())
}

fn onedrive_setup() -> Option<String> {
    let win = env("SystemRoot")?;
    ["SysWOW64", "System32"]
        .iter()
        .map(|d| format!(r"{win}\{d}\OneDriveSetup.exe"))
        .find(|p| Path::new(p).exists())
}

// ------------------------------------------------------------ operations

const REMOVE_TPL: &str = r#"
$pats = @(@@PATS@@); $prov = @@PROV@@;
foreach ($p in $pats) {
  try {
    Get-AppxPackage -AllUsers -Name $p | Remove-AppxPackage -AllUsers -ErrorAction Stop
    if ($prov) {
      Get-AppxProvisionedPackage -Online | Where-Object { $_.DisplayName -like $p } |
        Remove-AppxProvisionedPackage -Online -ErrorAction Stop | Out-Null
    }
    'OK ' + $p
  } catch { 'ERR ' + $p + ': ' + $_.Exception.Message }
}
"#;

// Re-registers a package from the provisioned image (works only if it was NOT removed from the image).
const RESTORE_TPL: &str = r#"
$pats = @(@@PATS@@);
foreach ($p in $pats) {
  try {
    $prov = Get-AppxProvisionedPackage -Online | Where-Object { $_.DisplayName -like $p }
    if (-not $prov) { 'MISSING ' + $p; continue }
    foreach ($x in $prov) {
      $pfn = $x.DisplayName + '_' + ($x.PackageName.Split('_')[-1])
      Add-AppxPackage -RegisterByFamilyName -MainPackage $pfn -ErrorAction Stop
    }
    'OK ' + $p
  } catch { 'ERR ' + $p + ': ' + $_.Exception.Message }
}
"#;

fn run_template(tpl: &str, patterns: &[&str], from_image: bool) -> Vec<String> {
    let pats = patterns.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(",");
    let script = tpl
        .replace("@@PATS@@", &pats)
        .replace("@@PROV@@", if from_image { "$true" } else { "$false" });
    match sys::ps(&script) {
        Err(e) => vec![format!("  ошибка запуска PowerShell: {e}")],
        Ok(out) => out
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .map(|l| {
                if let Some(r) = l.strip_prefix("OK ") {
                    format!("  готово: {r}")
                } else if let Some(r) = l.strip_prefix("ERR ") {
                    format!("  ошибка: {r}")
                } else if let Some(r) = l.strip_prefix("MISSING ") {
                    format!("  нет в образе Windows: {r} (переустановите из Microsoft Store)")
                } else {
                    format!("  {l}")
                }
            })
            .collect(),
    }
}

pub fn remove_entry(kind: Kind, patterns: &[&str], from_image: bool) -> Vec<String> {
    match kind {
        Kind::OneDrive => {
            let _ = sys::run("taskkill.exe", &["/f", "/im", "OneDrive.exe"]); // may not be running
            match onedrive_setup() {
                Some(p) => match sys::run(&p, &["/uninstall"]) {
                    Ok(_) => vec!["  готово: OneDrive удалён".into()],
                    Err(e) => vec![format!("  ошибка: {e}")],
                },
                None => vec!["  не найден OneDriveSetup.exe".into()],
            }
        }
        _ => run_template(REMOVE_TPL, patterns, from_image),
    }
}

pub fn restore_entry(kind: Kind, patterns: &[&str]) -> Vec<String> {
    match kind {
        Kind::OneDrive => match onedrive_setup() {
            Some(p) => match sys::run(&p, &[]) {
                Ok(_) => vec!["  готово: установщик OneDrive запущен".into()],
                Err(e) => vec![format!("  ошибка: {e}")],
            },
            None => vec!["  не найден OneDriveSetup.exe - скачайте OneDrive с сайта Microsoft".into()],
        },
        Kind::Store => {
            let mut lines = run_template(RESTORE_TPL, patterns, false);
            if lines.iter().any(|l| l.contains("ошибка") || l.contains("нет в образе")) {
                lines.push("  пробую wsreset -i ...".into());
                match sys::run("wsreset.exe", &["-i"]) {
                    Ok(_) => lines.push("  wsreset запущен, Store установится в фоне (может занять минуту)".into()),
                    Err(e) => lines.push(format!("  ошибка: {e}")),
                }
            }
            lines
        }
        Kind::Appx => run_template(RESTORE_TPL, patterns, false),
    }
}
