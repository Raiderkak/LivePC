//! Declarative list of tweaks. Toggle ON = tweak applied (tracking/service disabled).
//! Toggle OFF = revert to the Windows default.

use crate::sys::{self, Hive};

pub const CAT_TELEMETRY: &str = "Слежка и телеметрия";
pub const CAT_AI: &str = "ИИ: Copilot, Recall";
pub const CAT_ADS: &str = "Реклама, виджеты и навязчивые функции";
pub const CAT_SERVICES: &str = "Ненужные службы и функции";
pub const CAT_RISKY: &str = "Осторожно (может что-то сломать)";
pub const CAT_COMPONENTS: &str = "Встроенные компоненты (вкладка «Приложения»)";

#[derive(Clone, Copy)]
pub enum Start {
    Auto,
    Delayed,
    Manual,
}

impl Start {
    fn sc(self) -> &'static str {
        match self {
            Start::Auto => "auto",
            Start::Delayed => "delayed-auto",
            Start::Manual => "demand",
        }
    }
}

pub enum Action {
    /// Apply: disable service. Revert: restore `default` start type.
    Service { name: &'static str, default: Start },
    /// Apply: set DWORD. Revert: set `default` if given, otherwise delete the value.
    Reg { hive: Hive, path: &'static str, name: &'static str, value: u32, default: Option<u32> },
    /// Apply: disable task. Revert: enable it.
    Task { path: &'static str },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Applied,
    NotApplied,
    Partial,
    Unavailable,
}

impl Action {
    /// `Some(true)` = applied, `Some(false)` = not applied, `None` = not present on this system.
    fn applied(&self) -> Option<bool> {
        match self {
            Action::Service { name, .. } => sys::svc_start(name).map(|s| s == 4),
            Action::Reg { hive, path, name, value, .. } => {
                Some(sys::reg_get(*hive, path, name) == Some(*value))
            }
            Action::Task { path } => sys::task_enabled(path).map(|en| !en),
        }
    }

    fn apply(&self) -> Result<(), String> {
        match self {
            Action::Service { name, .. } => sys::svc_config(name, "disabled"),
            Action::Reg { hive, path, name, value, .. } => sys::reg_set(*hive, path, name, *value),
            Action::Task { path } => sys::task_set(path, false),
        }
    }

    fn revert(&self) -> Result<(), String> {
        match self {
            Action::Service { name, default } => sys::svc_config(name, default.sc()),
            Action::Reg { hive, path, name, default, .. } => match default {
                Some(d) => sys::reg_set(*hive, path, name, *d),
                None => sys::reg_del(*hive, path, name),
            },
            Action::Task { path } => sys::task_set(path, true),
        }
    }
}

pub struct Tweak {
    pub name: &'static str,
    pub desc: &'static str,
    pub category: &'static str,
    pub risky: bool,
    pub actions: Vec<Action>,
    /// Checked before applying; an Err aborts the whole tweak with that message.
    pub guard: Option<fn() -> Result<(), String>>,
}

impl Tweak {
    pub fn state(&self) -> State {
        let states: Vec<bool> = self.actions.iter().filter_map(|a| a.applied()).collect();
        if states.is_empty() {
            State::Unavailable
        } else if states.iter().all(|s| *s) {
            State::Applied
        } else if states.iter().all(|s| !*s) {
            State::NotApplied
        } else {
            State::Partial
        }
    }

    /// Returns a list of error messages (empty = success).
    pub fn apply(&self) -> Vec<String> {
        if let Some(g) = self.guard {
            if let Err(e) = g() {
                return vec![e];
            }
        }
        let mut errs = Vec::new();
        for a in &self.actions {
            if a.applied().is_none() {
                continue; // service/task does not exist here
            }
            if let Err(e) = a.apply() {
                errs.push(e);
            }
        }
        errs
    }

    pub fn revert(&self) -> Vec<String> {
        let mut errs = Vec::new();
        for a in &self.actions {
            if a.applied().is_none() {
                continue;
            }
            if let Err(e) = a.revert() {
                errs.push(e);
            }
        }
        errs
    }
}

// ------------------------------------------------------------ builders

fn t(name: &'static str, desc: &'static str, category: &'static str, risky: bool, actions: Vec<Action>) -> Tweak {
    Tweak { name, desc, category, risky, actions, guard: None }
}
fn guarded(mut tw: Tweak) -> Tweak {
    tw.guard = Some(tamper_guard);
    tw
}
fn svc(name: &'static str, default: Start) -> Action {
    Action::Service { name, default }
}
fn hklm(path: &'static str, name: &'static str, value: u32) -> Action {
    Action::Reg { hive: Hive::Hklm, path, name, value, default: None }
}
fn hklm_d(path: &'static str, name: &'static str, value: u32, default: u32) -> Action {
    Action::Reg { hive: Hive::Hklm, path, name, value, default: Some(default) }
}
fn hkcu(path: &'static str, name: &'static str, value: u32) -> Action {
    Action::Reg { hive: Hive::Hkcu, path, name, value, default: None }
}
fn task(path: &'static str) -> Action {
    Action::Task { path }
}

/// Defender policies are silently ignored by Windows while Tamper Protection is on.
fn tamper_guard() -> Result<(), String> {
    if sys::tamper_protection_on() {
        Err("Защита от подделки (Tamper Protection) включена - Windows проигнорирует изменения. \
             Сначала выключите её вручную: Безопасность Windows → Защита от вирусов и угроз → \
             Параметры защиты от вирусов и угроз → Управление настройками → Защита от подделки."
            .into())
    } else {
        Ok(())
    }
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const WAI: &str = r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI";
const WD: &str = r"SOFTWARE\Policies\Microsoft\Windows Defender";
const WD_RT: &str = r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection";
const WD_SPY: &str = r"SOFTWARE\Policies\Microsoft\Windows Defender\Spynet";

pub fn all() -> Vec<Tweak> {
    vec![
        // ============================================ telemetry
        t(
            "Телеметрия Windows",
            "Службы DiagTrack и dmwappushservice + политика AllowTelemetry=0. \
             На Home/Pro Windows всё равно оставляет минимальный уровень.",
            CAT_TELEMETRY,
            false,
            vec![
                svc("DiagTrack", Start::Auto),
                svc("dmwappushservice", Start::Manual),
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", 0),
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "DoNotShowFeedbackNotifications", 1),
            ],
        ),
        t(
            "Задачи сбора данных (CEIP, Appraiser)",
            "Отключает задачи планировщика, которые собирают и отправляют диагностику.",
            CAT_TELEMETRY,
            false,
            vec![
                task(r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser"),
                task(r"\Microsoft\Windows\Application Experience\ProgramDataUpdater"),
                task(r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator"),
                task(r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip"),
                task(r"\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector"),
                task(r"\Microsoft\Windows\Autochk\Proxy"),
            ],
        ),
        t(
            "Задачи обратной связи (SIUF)",
            "Опросы «как вам Windows» и связанные фоновые задачи.",
            CAT_TELEMETRY,
            false,
            vec![
                task(r"\Microsoft\Windows\Feedback\Siuf\DmClient"),
                task(r"\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload"),
            ],
        ),
        t(
            "Отчёты об ошибках",
            "Не отправлять дампы сбоев в Microsoft (служба WerSvc).",
            CAT_TELEMETRY,
            false,
            vec![
                svc("WerSvc", Start::Manual),
                hklm(r"SOFTWARE\Microsoft\Windows\Windows Error Reporting", "Disabled", 1),
            ],
        ),
        t(
            "Рекламный идентификатор",
            "Приложения не смогут отслеживать вас по рекламному ID.",
            CAT_TELEMETRY,
            false,
            vec![
                hkcu(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0),
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo", "DisabledByGroupPolicy", 1),
            ],
        ),
        t(
            "История активности (Timeline)",
            "Не собирать и не синхронизировать журнал действий.",
            CAT_TELEMETRY,
            false,
            vec![
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableActivityFeed", 0),
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", 0),
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\System", "UploadUserActivities", 0),
            ],
        ),
        t(
            "Геолокация и карты",
            "Службы lfsvc (геолокация) и MapsBroker (загруженные карты).",
            CAT_TELEMETRY,
            false,
            vec![svc("lfsvc", Start::Manual), svc("MapsBroker", Start::Delayed)],
        ),
        t(
            "Персонализация ввода",
            "Не собирать данные набора текста и рукописного ввода.",
            CAT_TELEMETRY,
            false,
            vec![
                hkcu(r"Software\Microsoft\InputPersonalization", "RestrictImplicitTextCollection", 1),
                hkcu(r"Software\Microsoft\InputPersonalization", "RestrictImplicitInkCollection", 1),
            ],
        ),
        t(
            "Онлайн-распознавание речи",
            "Голосовые данные не отправляются в облако Microsoft.",
            CAT_TELEMETRY,
            false,
            vec![hkcu(r"Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy", "HasAccepted", 0)],
        ),
        t(
            "Оптимизация доставки (P2P-раздача обновлений)",
            "Обновления только с серверов Microsoft, без раздачи вашего трафика другим ПК.",
            CAT_TELEMETRY,
            false,
            vec![hklm(r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", 0)],
        ),
        guarded(t(
            "Отправка образцов Defender в Microsoft",
            "Отключает облачную защиту и автоматическую отправку файлов. Слегка снижает \
             качество обнаружения новых угроз. Требует выключенной Tamper Protection.",
            CAT_TELEMETRY,
            true,
            vec![hklm(WD_SPY, "SubmitSamplesConsent", 2), hklm(WD_SPY, "SpyNetReporting", 0)],
        )),
        // ============================================ AI
        t(
            "Recall (снимки экрана)",
            "Политика DisableAIDataAnalysis: Windows не сохраняет снимки экрана для Recall.",
            CAT_AI,
            false,
            vec![hklm(WAI, "DisableAIDataAnalysis", 1), hkcu(WAI, "DisableAIDataAnalysis", 1)],
        ),
        t(
            "Click to Do",
            "ИИ-действия поверх содержимого экрана (Copilot+ ПК).",
            CAT_AI,
            false,
            vec![hklm(WAI, "DisableClickToDo", 1), hkcu(WAI, "DisableClickToDo", 1)],
        ),
        t(
            "Copilot (значок и старый Copilot)",
            "Политика TurnOffWindowsCopilot. Microsoft считает её устаревшей и она не затрагивает \
             новое приложение Copilot - его удаляйте на вкладке «Приложения».",
            CAT_AI,
            false,
            vec![
                hklm(r"SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot", "TurnOffWindowsCopilot", 1),
                hkcu(r"Software\Policies\Microsoft\Windows\WindowsCopilot", "TurnOffWindowsCopilot", 1),
            ],
        ),
        // ============================================ ads / annoyances
        t(
            "Реклама и рекомендации в «Пуске» и на экране блокировки",
            "Отключает ContentDeliveryManager: «советы», предложенные приложения, спонсорский контент.",
            CAT_ADS,
            false,
            [
                "SilentInstalledAppsEnabled",
                "SystemPaneSuggestionsEnabled",
                "SoftLandingEnabled",
                "RotatingLockScreenOverlayEnabled",
                "SubscribedContent-338387Enabled",
                "SubscribedContent-338388Enabled",
                "SubscribedContent-338389Enabled",
                "SubscribedContent-353694Enabled",
                "SubscribedContent-353696Enabled",
            ]
            .into_iter()
            .map(|n| hkcu(CDM, n, 0))
            .collect(),
        ),
        t(
            "Windows Spotlight и сторонние предложения",
            "Убирает «интересные факты» и рекламные картинки с экрана блокировки.",
            CAT_ADS,
            false,
            vec![
                hkcu(r"Software\Policies\Microsoft\Windows\CloudContent", "DisableWindowsSpotlightFeatures", 1),
                hkcu(r"Software\Policies\Microsoft\Windows\CloudContent", "DisableThirdPartySuggestions", 1),
                hkcu(r"Software\Policies\Microsoft\Windows\CloudContent", "DisableTailoredExperiencesWithDiagnosticData", 1),
            ],
        ),
        t(
            "Автоустановка «рекомендованных» приложений",
            "Политика DisableWindowsConsumerFeatures (Candy Crush и т.п.).",
            CAT_ADS,
            false,
            vec![hklm(r"SOFTWARE\Policies\Microsoft\Windows\CloudContent", "DisableWindowsConsumerFeatures", 1)],
        ),
        t(
            "Рекомендации в меню «Пуск»",
            "Скрывает блок «Рекомендуем» с недавними файлами и уведомления об аккаунте.",
            CAT_ADS,
            false,
            vec![
                hkcu(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_IrisRecommendations", 0),
                hkcu(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Start_AccountNotifications", 0),
            ],
        ),
        t(
            "Bing в поиске Windows",
            "Поиск в «Пуске» только по компьютеру, без веб-результатов.",
            CAT_ADS,
            false,
            vec![
                hkcu(r"Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled", 0),
                hkcu(r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1),
            ],
        ),
        t(
            "Персонализированные предложения",
            "Не использовать диагностические данные для подбора рекламы и советов.",
            CAT_ADS,
            false,
            vec![hkcu(r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0)],
        ),
        t(
            "Виджеты (новости и погода на панели задач)",
            "Политика AllowNewsAndInterests=0. Процессы виджетов перестанут запускаться.",
            CAT_ADS,
            false,
            vec![hklm(r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", 0)],
        ),
        t(
            "Значок «Чат» (Teams) на панели задач",
            "Скрывает кнопку чата.",
            CAT_ADS,
            false,
            vec![hklm(r"SOFTWARE\Policies\Microsoft\Windows\Windows Chat", "ChatIcon", 3)],
        ),
        // ============================================ services / features
        t("Факс", "Служба Fax.", CAT_SERVICES, false, vec![svc("Fax", Start::Manual)]),
        t("Демо-режим для магазинов", "Служба RetailDemo.", CAT_SERVICES, false, vec![svc("RetailDemo", Start::Manual)]),
        t(
            "Общий доступ к медиа (WMP Network Sharing)",
            "Служба WMPNetworkSvc.",
            CAT_SERVICES,
            false,
            vec![svc("WMPNetworkSvc", Start::Manual)],
        ),
        t(
            "Служба Windows Insider",
            "Служба wisvc нужна только участникам программы предварительной оценки.",
            CAT_SERVICES,
            false,
            vec![svc("wisvc", Start::Manual)],
        ),
        t(
            "Смарт-карты",
            "Службы SCardSvr, ScDeviceEnum, SCPolicySvc. Нужны только если вы используете смарт-карты/токены.",
            CAT_SERVICES,
            false,
            vec![
                svc("SCardSvr", Start::Manual),
                svc("ScDeviceEnum", Start::Manual),
                svc("SCPolicySvc", Start::Manual),
            ],
        ),
        t(
            "Родительский контроль",
            "Служба WpcMonSvc (Семейная безопасность).",
            CAT_SERVICES,
            false,
            vec![svc("WpcMonSvc", Start::Manual)],
        ),
        t(
            "Удалённый помощник",
            "Запрещает приглашать кого-то подключиться к вашему ПК через Remote Assistance.",
            CAT_SERVICES,
            false,
            vec![hklm_d(r"SYSTEM\CurrentControlSet\Control\Remote Assistance", "fAllowToGetHelp", 0, 1)],
        ),
        // ============================================ risky
        t(
            "Службы Xbox",
            "Сломает приложение Xbox, Game Pass и облачные сохранения игр из Microsoft Store.",
            CAT_RISKY,
            true,
            vec![
                svc("XblAuthManager", Start::Manual),
                svc("XblGameSave", Start::Manual),
                svc("XboxGipSvc", Start::Manual),
                svc("XboxNetApiSvc", Start::Manual),
            ],
        ),
        t(
            "SysMain (Superfetch)",
            "Имеет смысл на SSD; на HDD запуск программ может замедлиться.",
            CAT_RISKY,
            true,
            vec![svc("SysMain", Start::Auto)],
        ),
        t(
            "Индексация поиска (WSearch)",
            "Поиск по файлам и в «Пуске» станет медленным, Outlook может терять поиск по почте.",
            CAT_RISKY,
            true,
            vec![svc("WSearch", Start::Delayed)],
        ),
        t(
            "Диспетчер печати",
            "Отключайте, только если вы вообще не печатаете (в том числе в PDF-принтер).",
            CAT_RISKY,
            true,
            vec![svc("Spooler", Start::Auto)],
        ),
        t(
            "Bluetooth",
            "Служба bthserv. Перестанут работать Bluetooth-мышь, наушники и клавиатура.",
            CAT_RISKY,
            true,
            vec![svc("bthserv", Start::Manual)],
        ),
        // ============================================ components (tab "Applications")
        guarded(t(
            "Microsoft Defender Antivirus",
            "Отключает защиту в реальном времени через политику. Работает только при выключенной \
             Tamper Protection (её отключают вручную), а Windows может включить защиту обратно после \
             обновлений. Без другого антивируса компьютер остаётся БЕЗ ЗАЩИТЫ.",
            CAT_COMPONENTS,
            true,
            vec![
                hklm(WD, "DisableAntiSpyware", 1),
                hklm(WD_RT, "DisableRealtimeMonitoring", 1),
                hklm(WD_RT, "DisableBehaviorMonitoring", 1),
                hklm(WD_RT, "DisableOnAccessProtection", 1),
                hklm(WD_RT, "DisableIOAVProtection", 1),
            ],
        )),
        t(
            "SmartScreen",
            "Перестанет проверять репутацию скачанных файлов и программ. Снижает защиту от фишинга и вредоносных загрузок.",
            CAT_COMPONENTS,
            true,
            vec![hklm(r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableSmartScreen", 0)],
        ),
        t(
            "OneDrive (запретить синхронизацию)",
            "Политика DisableFileSyncNGSC. Для полного удаления используйте список приложений ниже.",
            CAT_COMPONENTS,
            true,
            vec![hklm(r"SOFTWARE\Policies\Microsoft\Windows\OneDrive", "DisableFileSyncNGSC", 1)],
        ),
        t(
            "Edge: фоновая работа и ускоренный запуск",
            "Edge не висит в памяти после закрытия и не прогружается при старте Windows.",
            CAT_COMPONENTS,
            false,
            vec![
                hklm(r"SOFTWARE\Policies\Microsoft\Edge", "StartupBoostEnabled", 0),
                hklm(r"SOFTWARE\Policies\Microsoft\Edge", "BackgroundModeEnabled", 0),
            ],
        ),
    ]
}
