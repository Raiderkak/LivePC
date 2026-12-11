//! Application state, commands and background jobs.

use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui;

use crate::apps::{self, AppEntry, Kind, Risk};
use crate::theme::fmt_bytes;
use crate::tweaks::{self, State, Tweak};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use crate::tools::{ToolCmd, ToolMsg, ToolsState};
use crate::{boot, cleaner, drivers, history, monitor, programs, registry, settings, startup, sys};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Settings,
    Apps,
    Programs,
    Startup,
    DriverList,
    Game,
    Processes,
    Analyzer,
    Updates,
    Health,
    Security,
    History,
    AppSettings,
    Disk,
    Registry,
    Drivers,
}

#[derive(Clone)]
pub enum Cmd {
    // settings / apps
    Toggle(usize, bool),
    ApplyRecommended,
    RevertAll,
    Refresh,
    RestorePoint,
    SelectSafe,
    ClearSel,
    RemoveSelected,
    RestoreSelected,
    // disk
    DiskScan,
    DiskClean,
    DiskSelectSafe,
    DiskSelect(bool),
    // registry
    RegScan,
    RegClean,
    RegRestore,
    RegSelect(bool),
    // drivers
    DrvScan,
    DrvInstall,
    DrvSelectUpdates(bool),
    DrvFindOld,
    DrvDeleteOld,
    DrvBackup,
    DrvList,
    // dashboard / startup
    Goto(Tab),
    StartupScan,
    StartupToggle(usize, bool),
    // programs / sensors / boot
    ProgScan,
    ProgUninstall(usize),
    ProgForce(usize),
    ProgForceFailed,
    DismissFailed,
    LeftDelete,
    LeftSelect(bool),
    StoreRemove(usize),
    InstallPawnio,
    BootEnableLog,
    BootReset,
    Tool(ToolCmd),
}

/// Messages from background threads to the UI.
pub enum Msg {
    Log(String),
    Status(String),
    Installed(Vec<String>),
    DiskStat(usize, Option<(u64, usize)>),
    RegIssues(Vec<registry::Issue>),
    DrvUpdates(Vec<drivers::Update>),
    DrvInstalled(Vec<drivers::DriverInfo>, Vec<String>),
    DrvOld(Vec<drivers::OldPkg>),
    Startup(Vec<startup::Entry>),
    Monitor(monitor::Update),
    Programs(Vec<programs::Program>),
    StoreApps(Vec<programs::StoreApp>),
    Leftovers(String, Vec<programs::Leftover>),
    Boot(Result<Vec<boot::Boot>, String>),
    PawnIo(bool),
    UninstallFailed(programs::Program),
    Tool(ToolMsg),
    Done,
}

#[derive(Clone, Copy)]
pub struct Job {
    pub title: &'static str,
    pub kind: Kind,
    pub patterns: &'static [&'static str],
}

pub struct App {
    pub tab: Tab,
    // settings
    pub tweaks: Vec<Tweak>,
    pub states: Vec<State>,
    // apps
    pub apps: Vec<AppEntry>,
    pub installed: Vec<bool>,
    pub selected: Vec<bool>,
    pub from_image: bool,
    // disk
    pub disk_items: Vec<cleaner::Item>,
    pub disk_stats: Vec<Option<(u64, usize)>>,
    pub disk_sel: Vec<bool>,
    pub disk_scanned: bool,
    // registry
    pub reg_issues: Vec<registry::Issue>,
    pub reg_sel: Vec<bool>,
    pub reg_scanned: bool,
    // drivers
    pub drv_updates: Vec<drivers::Update>,
    pub drv_upd_sel: Vec<bool>,
    pub drv_upd_scanned: bool,
    pub drv_installed: Vec<drivers::DriverInfo>,
    pub drv_problems: Vec<String>,
    pub drv_third_party_only: bool,
    pub drv_old: Vec<drivers::OldPkg>,
    pub drv_old_sel: Vec<bool>,
    pub drv_old_scanned: bool,
    // dashboard / startup
    pub dash: monitor::Dash,
    pub monitor_active: Arc<AtomicBool>,
    pub startup: Vec<startup::Entry>,
    pub startup_scanned: bool,
    pub startup_filter: String,
    pub help_open: HashSet<String>,
    pub open_cats: [bool; 6],
    pub programs: Vec<programs::Program>,
    pub prog_scanned: bool,
    pub prog_filter: String,
    pub prog_show_hidden: bool,
    pub prog_quiet: bool,
    pub prog_sort: u8,
    pub store_apps: Vec<programs::StoreApp>,
    pub leftovers: Vec<programs::Leftover>,
    pub left_sel: Vec<bool>,
    pub left_for: String,
    pub boots: Vec<boot::Boot>,
    pub boot_err: Option<String>,
    pub boot_loaded: bool,
    pub drv_list_requested: bool,
    /// program whose normal uninstall failed: offers "force remove"
    pub failed_prog: Option<programs::Program>,
    pub tools: ToolsState,
    /// one-time offer to install the CPU-temperature driver
    pub first_run_prompt: bool,
    // common
    pub log: Vec<String>,
    pub show_log: bool,
    pub busy: bool,
    pub status: String,
    pub need_apps_refresh: bool,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub confirm: Option<(String, Cmd)>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let monitor_active = Arc::new(AtomicBool::new(true));
        monitor::start(tx.clone(), ctx.clone(), monitor_active.clone());
        let apps = apps::all();
        let n = apps.len();
        let disk_items = cleaner::all();
        let dn = disk_items.len();
        let mut app = App {
            tab: Tab::Dashboard,
            tweaks: tweaks::all(),
            states: Vec::new(),
            apps,
            installed: vec![false; n],
            selected: vec![false; n],
            from_image: false,
            disk_items,
            disk_stats: vec![None; dn],
            disk_sel: vec![false; dn],
            disk_scanned: false,
            reg_issues: Vec::new(),
            reg_sel: Vec::new(),
            reg_scanned: false,
            drv_updates: Vec::new(),
            drv_upd_sel: Vec::new(),
            drv_upd_scanned: false,
            drv_installed: Vec::new(),
            drv_problems: Vec::new(),
            drv_third_party_only: true,
            drv_old: Vec::new(),
            drv_old_sel: Vec::new(),
            drv_old_scanned: false,
            dash: monitor::Dash::new(),
            monitor_active,
            startup: Vec::new(),
            startup_scanned: false,
            startup_filter: String::new(),
            help_open: HashSet::new(),
            open_cats: [false, true, false, false, false, false],
            programs: Vec::new(),
            prog_scanned: false,
            prog_filter: String::new(),
            prog_show_hidden: false,
            prog_quiet: false,
            prog_sort: 0,
            store_apps: Vec::new(),
            leftovers: Vec::new(),
            left_sel: Vec::new(),
            left_for: String::new(),
            boots: Vec::new(),
            boot_err: None,
            boot_loaded: false,
            drv_list_requested: false,
            failed_prog: None,
            tools: ToolsState::new(),
            first_run_prompt: crate::sensors::helper_path().is_some()
                && !sys::service_exists("PawnIO")
                && settings::get("pawnio_prompt").as_deref() != Some("never"),
            log: Vec::new(),
            show_log: false,
            busy: false,
            status: String::new(),
            need_apps_refresh: true,
            tx,
            rx,
            confirm: None,
        };
        app.refresh();
        app.log.push("Готово. Переключатель включён = защита применена.".into());
        app
    }

    pub fn refresh(&mut self) {
        self.states = self.tweaks.iter().map(|t| t.state()).collect();
        let forced = self
            .tweaks
            .iter()
            .zip(&self.states)
            .any(|(t, s)| t.guard.is_some() && *s == State::Applied);
        if forced && sys::tamper_protection_on() {
            self.log.push(
                "Внимание: политики Defender записаны, но Tamper Protection включена - \
                 Windows их игнорирует, защита, скорее всего, работает."
                    .into(),
            );
        }
    }

    /// Process messages sent by background threads.
    pub fn pump(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Log(s) => self.log.push(s),
                Msg::Status(s) => self.status = s,
                Msg::Installed(names) => {
                    self.installed = self.apps.iter().map(|a| apps::is_installed(a, &names)).collect();
                }
                Msg::DiskStat(i, st) => {
                    if i < self.disk_stats.len() {
                        self.disk_stats[i] = st;
                    }
                }
                Msg::RegIssues(v) => {
                    self.reg_sel = v.iter().map(|i| i.category != registry::CAT_HISTORY).collect();
                    self.reg_issues = v;
                    self.reg_scanned = true;
                }
                Msg::DrvUpdates(v) => {
                    self.drv_upd_sel = v.iter().map(|u| !u.firmware).collect();
                    self.drv_updates = v;
                    self.drv_upd_scanned = true;
                }
                Msg::DrvInstalled(d, p) => {
                    self.drv_installed = d;
                    self.drv_problems = p;
                }
                Msg::DrvOld(v) => {
                    self.drv_old_sel = vec![true; v.len()];
                    self.drv_old = v;
                    self.drv_old_scanned = true;
                }
                Msg::Startup(v) => self.startup = v,
                Msg::Monitor(u) => self.dash.apply(u),
                Msg::Programs(v) => {
                    if let Some(f) = &self.failed_prog {
                        if !v.iter().any(|x| x.key_path == f.key_path) {
                            self.failed_prog = None; // it is gone now
                        }
                    }
                    self.programs = v;
                    self.prog_scanned = true;
                }
                Msg::UninstallFailed(p) => self.failed_prog = Some(p),
                Msg::Tool(m) => self.tools.apply(m),
                Msg::StoreApps(v) => self.store_apps = v,
                Msg::Leftovers(name, v) => {
                    self.left_sel = vec![true; v.len()];
                    self.leftovers = v;
                    self.left_for = name;
                }
                Msg::Boot(r) => {
                    self.boot_loaded = true;
                    match r {
                        Ok(v) => {
                            self.boots = v;
                            self.boot_err = None;
                        }
                        Err(e) => self.boot_err = Some(e),
                    }
                }
                Msg::PawnIo(b) => self.dash.pawnio = b,
                Msg::Done => {
                    self.busy = false;
                    self.status.clear();
                }
            }
        }
    }

    pub fn set(&mut self, i: usize, on: bool) {
        let (name, errs) = {
            let t = &self.tweaks[i];
            (t.name, if on { t.apply() } else { t.revert() })
        };
        if errs.is_empty() {
            let verb = if on { "Включено" } else { "Возвращено по умолчанию" };
            self.log.push(format!("{verb}: {name}"));
            history::log("tweak", &format!("{verb}: {name}"), &format!("{name}{}{}", history::SEP, if on { 1 } else { 0 }));
        } else {
            self.log.push(format!("Ошибки при «{name}»:"));
            for e in errs {
                self.log.push(format!("   - {e}"));
            }
        }
        self.states[i] = self.tweaks[i].state();
    }

    pub fn spawn<F>(&mut self, ctx: &egui::Context, job: F)
    where
        F: FnOnce(&Sender<Msg>) + Send + 'static,
    {
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            job(&tx);
            let _ = tx.send(Msg::Done);
            ctx.request_repaint();
        });
    }

    fn selected_jobs(&self, want_installed: bool) -> Vec<Job> {
        self.apps
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected[*i] && self.installed[*i] == want_installed)
            .map(|(_, a)| Job { title: a.title, kind: a.kind, patterns: a.patterns })
            .collect()
    }

    pub fn ask(&mut self, text: String, cmd: Cmd) {
        self.confirm = Some((text, cmd));
    }

    /// Asks for confirmation, then destroys the program and everything connected to it.
    fn force_program(&mut self, p: programs::Program, ctx: &egui::Context, confirmed: bool, again: Cmd) {
        if let Err(e) = programs::can_force(&p) {
            self.log.push(format!("«{}»: {e}", p.name));
            return;
        }
        if !confirmed {
            let text = format!(
                "Принудительно удалить «{}»?\n\n\
                 LIVEPC завершит процессы программы, удалит её службы, задачи планировщика, папки (включая ваши данные и \
                 настройки в AppData), ярлыки и записи реестра. Записи реестра сохранятся в резервную копию, папки \
                 восстановить будет нельзя.\n\n\
                 Используйте это, только если обычное удаление не сработало. Продолжить?",
                p.name
            );
            self.ask(text, again);
            return;
        }
        self.failed_prog = None;
        self.spawn(ctx, move |tx| {
            let _ = tx.send(Msg::Status(format!("Принудительно удаляю: {}", p.name)));
            let _ = tx.send(Msg::Log(format!("Принудительное удаление: {}...", p.name)));
            for line in programs::force_remove(&p) {
                let _ = tx.send(Msg::Log(line));
            }
            let _ = tx.send(Msg::Log("Принудительное удаление завершено.".into()));
            history::log("info", &format!("Принудительно удалена программа: {}", p.name), "");
            let _ = tx.send(Msg::Programs(programs::scan()));
        });
    }

    pub fn handle(&mut self, cmd: Cmd, ctx: &egui::Context, confirmed: bool) {
        if self.busy && !matches!(&cmd, Cmd::Tool(t) if t.ui_only()) && !matches!(cmd, Cmd::Toggle(..) | Cmd::SelectSafe | Cmd::ClearSel | Cmd::DiskSelectSafe
            | Cmd::DiskSelect(_) | Cmd::RegSelect(_) | Cmd::DrvSelectUpdates(_)
            | Cmd::Goto(_) | Cmd::StartupToggle(..) | Cmd::LeftSelect(_) | Cmd::DismissFailed) {
            self.log.push("Подождите, предыдущая операция ещё выполняется.".into());
            return;
        }
        match cmd {
            // ---------------------------------------------------- extra tools
            Cmd::Tool(t) => self.handle_tool(t, ctx, confirmed),
            // ---------------------------------------------------- dashboard / startup
            Cmd::Goto(tab) => self.tab = tab,
            Cmd::StartupScan => {
                self.startup_scanned = true;
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Ищу программы автозагрузки...".into()));
                    let v = startup::scan();
                    let _ = tx.send(Msg::Log(format!("Автозагрузка: найдено записей - {}", v.len())));
                    let _ = tx.send(Msg::Startup(v));
                    let _ = tx.send(Msg::Status("Читаю время загрузки Windows из журнала...".into()));
                    let _ = tx.send(Msg::Boot(boot::read()));
                });
            }
            Cmd::StartupToggle(i, on) => {
                let e = self.startup[i].clone();
                if e.source == startup::Source::Service && !on && !confirmed {
                    let text = format!(
                        "Служба «{}» перестанет запускаться автоматически (будет запускаться вручную по требованию).\n\n\
                         Это может нарушить работу программы или драйвера, которому она принадлежит. Продолжить?",
                        e.name
                    );
                    self.ask(text, Cmd::StartupToggle(i, on));
                    return;
                }
                match startup::set_enabled(&e, on) {
                    Ok(()) => {
                        self.startup[i].enabled = on;
                        boot::log_change(on, &e.name);
                        let verb = if on { "Автозапуск включён" } else { "Автозапуск отключён" };
                        self.log.push(format!("{verb}: {}", e.name));
                        history::log(
                            "startup",
                            &format!("{verb}: {}", e.name),
                            &format!("{}{}{}{}{}", e.source.id(), history::SEP, e.key, history::SEP, if on { 1 } else { 0 }),
                        );
                    }
                    Err(err) => self.log.push(format!("Ошибка для «{}»: {err}", e.name)),
                }
            }
            Cmd::ProgScan => {
                self.prog_scanned = true;
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Читаю список установленных программ...".into()));
                    let v = programs::scan();
                    let _ = tx.send(Msg::Log(format!("Установленных программ найдено: {}", v.len())));
                    let _ = tx.send(Msg::Programs(v));
                    let _ = tx.send(Msg::Status("Ищу приложения из Microsoft Store...".into()));
                    let _ = tx.send(Msg::StoreApps(programs::scan_store()));
                });
            }
            Cmd::ProgUninstall(i) => {
                let p = self.programs[i].clone();
                if !confirmed {
                    let text = format!(
                        "Удалить «{}»?\n\nОткроется штатная программа удаления. Когда она закончит, LIVEPC найдёт оставшиеся \
                         папки и записи реестра и предложит стереть их полностью.",
                        p.name
                    );
                    self.ask(text, Cmd::ProgUninstall(i));
                    return;
                }
                let quiet = self.prog_quiet;
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status(format!("Удаляю: {} (завершите окно удаления, если оно появилось)", p.name)));
                    let _ = tx.send(Msg::Log(format!("Удаляю: {}...", p.name)));
                    history::log("info", &format!("Запущено удаление программы: {}", p.name), "");
                    match programs::uninstall(&p, quiet) {
                        Ok(code) => {
                            let _ = tx.send(Msg::Log(format!("  программа удаления завершилась (код {code})")));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("  ошибка запуска: {e}")));
                        }
                    }
                    // some uninstallers hand over to another process: wait until the entry disappears
                    for _ in 0..60 {
                        if !programs::still_installed(&p) {
                            break;
                        }
                        std::thread::sleep(Duration::from_secs(1));
                    }
                    if programs::still_installed(&p) {
                        let _ = tx.send(Msg::Log("  программа ещё в списке: удаление не завершено или отменено, остатки не ищем. Можно удалить принудительно.".into()));
                        let _ = tx.send(Msg::UninstallFailed(p.clone()));
                    } else {
                        let left = programs::scan_leftovers(&p);
                        let _ = tx.send(Msg::Log(format!("  найдено остатков: {}", left.len())));
                        let _ = tx.send(Msg::Leftovers(p.name.clone(), left));
                    }
                    let _ = tx.send(Msg::Programs(programs::scan()));
                });
            }
            Cmd::ProgForce(i) => {
                let p = self.programs[i].clone();
                self.force_program(p, ctx, confirmed, Cmd::ProgForce(i));
            }
            Cmd::DismissFailed => self.failed_prog = None,
            Cmd::ProgForceFailed => {
                if let Some(p) = self.failed_prog.clone() {
                    self.force_program(p, ctx, confirmed, Cmd::ProgForceFailed);
                }
            }
            Cmd::LeftSelect(v) => self.left_sel.iter_mut().for_each(|s| *s = v),
            Cmd::LeftDelete => {
                let list: Vec<programs::Leftover> = self
                    .leftovers
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.left_sel[*i])
                    .map(|(_, l)| l.clone())
                    .collect();
                if list.is_empty() {
                    self.log.push("Ничего не выбрано.".into());
                    return;
                }
                if !confirmed {
                    self.ask(
                        "Папки будут удалены навсегда (минуя корзину), записи реестра - с резервной копией. Продолжить?".into(),
                        Cmd::LeftDelete,
                    );
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Удаляю остатки программы...".into()));
                    for line in programs::delete_leftovers(&list) {
                        let _ = tx.send(Msg::Log(line));
                    }
                    let _ = tx.send(Msg::Leftovers(String::new(), Vec::new()));
                });
            }
            Cmd::StoreRemove(i) => {
                let a = self.store_apps[i].clone();
                if !confirmed {
                    self.ask(format!("Удалить приложение «{}» для всех пользователей?", a.name), Cmd::StoreRemove(i));
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status(format!("Удаляю: {}", a.name)));
                    let _ = tx.send(Msg::Log(programs::remove_store(&a)));
                    let _ = tx.send(Msg::StoreApps(programs::scan_store()));
                });
            }
            Cmd::InstallPawnio => {
                if !confirmed {
                    self.ask(
                        "PawnIO - подписанный open-source драйвер (pawnio.eu), через который утилиты вроде LibreHardwareMonitor \
                         читают температуру процессора и материнской платы. Без него Windows температуру процессора не отдаёт.\n\n\
                         Будет установлен драйвер уровня ядра: через winget или, если его нет, скачан официальный установщик автора с проверкой подписи. Ставьте, только если согласны с этим. После установки \
                         перезапустите LIVEPC. Продолжить?"
                            .into(),
                        Cmd::InstallPawnio,
                    );
                    return;
                }
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Устанавливаю драйвер PawnIO...".into()));
                    for line in install_pawnio() {
                        let _ = tx.send(Msg::Log(line));
                    }
                    let _ = tx.send(Msg::PawnIo(sys::service_exists("PawnIO")));
                });
            }
            Cmd::BootEnableLog => {
                self.spawn(ctx, |tx| {
                    match boot::enable_logging() {
                        Ok(()) => {
                            let _ = tx.send(Msg::Log("Журнал времени загрузки включён: данные появятся после следующей перезагрузки.".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("Не удалось включить журнал: {e}")));
                        }
                    }
                    let _ = tx.send(Msg::Boot(boot::read()));
                });
            }
            Cmd::BootReset => {
                boot::reset_baseline();
                self.log.push("Отсчёт для сравнения времени загрузки сброшен.".into());
            }
            // ---------------------------------------------------- settings
            Cmd::Toggle(i, on) => {
                if on && self.tweaks[i].risky && !confirmed {
                    let text = format!("«{}»\n\n{}\n\nПродолжить?", self.tweaks[i].name, self.tweaks[i].desc);
                    self.ask(text, Cmd::Toggle(i, on));
                    return;
                }
                self.set(i, on);
            }
            Cmd::ApplyRecommended => {
                for i in 0..self.tweaks.len() {
                    let st = self.states[i];
                    if !self.tweaks[i].risky && (st == State::NotApplied || st == State::Partial) {
                        self.set(i, true);
                    }
                }
            }
            Cmd::RevertAll => {
                for i in 0..self.tweaks.len() {
                    let st = self.states[i];
                    if st == State::Applied || st == State::Partial {
                        self.set(i, false);
                    }
                }
            }
            Cmd::Refresh => {
                self.refresh();
                self.need_apps_refresh = true;
                self.log.push("Состояние обновлено.".into());
            }
            Cmd::RestorePoint => {
                self.log.push("Создаю точку восстановления...".into());
                match sys::restore_point("LIVEPC") {
                    Ok(_) => self.log.push(
                        "Точка восстановления создана (Windows пропускает её, если уже была за последние 24 ч).".into(),
                    ),
                    Err(e) => self.log.push(format!("Не удалось создать точку: {e}")),
                }
            }
            // ---------------------------------------------------- apps
            Cmd::SelectSafe => {
                for i in 0..self.apps.len() {
                    self.selected[i] = self.apps[i].risk == Risk::Safe && self.installed[i];
                }
            }
            Cmd::ClearSel => self.selected.iter_mut().for_each(|s| *s = false),
            Cmd::RemoveSelected => {
                let jobs = self.selected_jobs(true);
                if jobs.is_empty() {
                    self.log.push("Нечего удалять: отметьте установленные приложения.".into());
                    return;
                }
                let dangerous: Vec<&str> = self
                    .apps
                    .iter()
                    .enumerate()
                    .filter(|(i, a)| self.selected[*i] && self.installed[*i] && a.risk == Risk::Danger)
                    .map(|(_, a)| a.title)
                    .collect();
                if !dangerous.is_empty() && !confirmed {
                    let text = format!(
                        "Вы выбрали компоненты, без которых Windows может работать неполноценно:\n\n{}\n\n\
                         Создайте точку восстановления перед удалением. Продолжить?",
                        dangerous.join(", ")
                    );
                    self.ask(text, Cmd::RemoveSelected);
                    return;
                }
                let from_image = self.from_image;
                self.spawn(ctx, move |tx| {
                    for j in jobs {
                        let _ = tx.send(Msg::Status(format!("Удаляю: {}", j.title)));
                        let _ = tx.send(Msg::Log(format!("Удаляю: {}...", j.title)));
                        history::log("info", &format!("Удалено приложение Windows: {}", j.title), "");
                        for line in apps::remove_entry(j.kind, j.patterns, from_image) {
                            let _ = tx.send(Msg::Log(line));
                        }
                    }
                    refresh_installed(tx);
                });
            }
            Cmd::RestoreSelected => {
                let jobs = self.selected_jobs(false);
                if jobs.is_empty() {
                    self.log.push("Нечего восстанавливать: отметьте приложения со статусом «нет в системе».".into());
                    return;
                }
                self.spawn(ctx, move |tx| {
                    for j in jobs {
                        let _ = tx.send(Msg::Status(format!("Восстанавливаю: {}", j.title)));
                        let _ = tx.send(Msg::Log(format!("Восстанавливаю: {}...", j.title)));
                        for line in apps::restore_entry(j.kind, j.patterns) {
                            let _ = tx.send(Msg::Log(line));
                        }
                    }
                    refresh_installed(tx);
                });
            }
            // ---------------------------------------------------- disk
            Cmd::DiskScan => {
                self.disk_scanned = true;
                let items = self.disk_items.clone();
                self.spawn(ctx, move |tx| {
                    for (i, it) in items.iter().enumerate() {
                        let _ = tx.send(Msg::Status(format!("Сканирую: {}", it.title)));
                        let _ = tx.send(Msg::DiskStat(i, cleaner::scan(it)));
                    }
                    let _ = tx.send(Msg::Log("Сканирование диска завершено.".into()));
                });
            }
            Cmd::DiskSelectSafe => {
                for i in 0..self.disk_items.len() {
                    // Safe = not "caution" and not the slow DISM step
                    self.disk_sel[i] = !self.disk_items[i].caution && self.disk_items[i].special != cleaner::Special::Dism;
                }
            }
            Cmd::DiskSelect(v) => self.disk_sel.iter_mut().for_each(|s| *s = v),
            Cmd::DiskClean => {
                let list: Vec<(usize, cleaner::Item)> = self
                    .disk_items
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.disk_sel[*i])
                    .map(|(i, it)| (i, it.clone()))
                    .collect();
                if list.is_empty() {
                    self.log.push("Ничего не выбрано.".into());
                    return;
                }
                let risky: Vec<&str> = list.iter().filter(|(_, it)| it.caution).map(|(_, it)| it.title).collect();
                if !risky.is_empty() && !confirmed {
                    let text = format!(
                        "Среди выбранного есть пункты, которые нельзя отменить:\n\n{}\n\nПродолжить очистку?",
                        risky.join("\n")
                    );
                    self.ask(text, Cmd::DiskClean);
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let mut total = 0u64;
                    for (i, it) in list {
                        let _ = tx.send(Msg::Status(format!("Очищаю: {}", it.title)));
                        let _ = tx.send(Msg::Log(format!("Очищаю: {}...", it.title)));
                        let st = cleaner::clean(&it);
                        total += st.bytes;
                        let extra = if st.failed > 0 {
                            format!(", пропущено занятых/недоступных: {}", st.failed)
                        } else {
                            String::new()
                        };
                        let _ = tx.send(Msg::Log(format!(
                            "  освобождено {} (файлов: {}{})",
                            fmt_bytes(st.bytes),
                            st.files,
                            extra
                        )));
                        let _ = tx.send(Msg::DiskStat(i, cleaner::scan(&it)));
                    }
                    let _ = tx.send(Msg::Log(format!("Итого освобождено: {}", fmt_bytes(total))));
                    history::log("info", &format!("Очистка диска: освобождено {}", fmt_bytes(total)), "");
                });
            }
            // ---------------------------------------------------- registry
            Cmd::RegScan => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Сканирую реестр...".into()));
                    let v = registry::scan();
                    let _ = tx.send(Msg::Log(format!("Сканирование реестра: найдено записей - {}", v.len())));
                    let _ = tx.send(Msg::RegIssues(v));
                });
            }
            Cmd::RegSelect(v) => self.reg_sel.iter_mut().for_each(|s| *s = v),
            Cmd::RegClean => {
                let list: Vec<registry::Issue> = self
                    .reg_issues
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.reg_sel[*i])
                    .map(|(_, x)| x.clone())
                    .collect();
                if list.is_empty() {
                    self.log.push("Ничего не выбрано.".into());
                    return;
                }
                if !confirmed {
                    let text = format!(
                        "Будет удалено записей реестра: {}.\n\nПеред удалением автоматически создаётся .reg-бэкап, \
                         его можно вернуть кнопкой «Восстановить из бэкапа». Рекомендуем также создать точку восстановления.\n\nПродолжить?",
                        list.len()
                    );
                    self.ask(text, Cmd::RegClean);
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Создаю бэкап и удаляю записи...".into()));
                    match registry::clean(&list) {
                        Ok(rep) => {
                            let _ = tx.send(Msg::Log(format!("Бэкап реестра: {}", rep.backup_dir)));
                            let _ = tx.send(Msg::Log(format!("Удалено записей: {}", rep.deleted)));
                            for f in rep.failed {
                                let _ = tx.send(Msg::Log(format!("  не удалось: {f}")));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("Ошибка: {e}")));
                        }
                    }
                    let _ = tx.send(Msg::RegIssues(registry::scan()));
                });
            }
            Cmd::RegRestore => {
                if !confirmed {
                    self.ask(
                        "Вернуть записи реестра из самого последнего бэкапа (.reg-файлы импортируются обратно)?".into(),
                        Cmd::RegRestore,
                    );
                    return;
                }
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Восстанавливаю реестр из бэкапа...".into()));
                    match registry::restore_latest() {
                        Ok((n, dir)) => {
                            let _ = tx.send(Msg::Log(format!("Восстановлено файлов бэкапа: {n} ({dir})")));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("Не удалось восстановить: {e}")));
                        }
                    }
                    let _ = tx.send(Msg::RegIssues(registry::scan()));
                });
            }
            // ---------------------------------------------------- drivers
            Cmd::DrvScan => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Читаю список установленных драйверов...".into()));
                    let (inst, probs) = drivers::installed();
                    let _ = tx.send(Msg::DrvInstalled(inst, probs));
                    scan_driver_updates(tx);
                });
            }
            Cmd::DrvSelectUpdates(v) => {
                for (i, u) in self.drv_updates.iter().enumerate() {
                    self.drv_upd_sel[i] = v && !u.firmware;
                }
            }
            Cmd::DrvInstall => {
                let ids: Vec<String> = self
                    .drv_updates
                    .iter()
                    .enumerate()
                    .filter(|(i, u)| self.drv_upd_sel[*i] && !u.firmware)
                    .map(|(_, u)| u.id.clone())
                    .collect();
                if ids.is_empty() {
                    self.log.push("Не выбрано ни одного обновления драйвера.".into());
                    return;
                }
                if !confirmed {
                    let text = format!(
                        "Будет скачано и установлено драйверов: {}.\n\nПеред установкой создаётся точка восстановления. \
                         Во время установки экран может мигнуть, а после - понадобиться перезагрузка.\n\nПродолжить?",
                        ids.len()
                    );
                    self.ask(text, Cmd::DrvInstall);
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Создаю точку восстановления...".into()));
                    match sys::restore_point("LIVEPC: перед обновлением драйверов") {
                        Ok(_) => {
                            let _ = tx.send(Msg::Log("Точка восстановления создана.".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("Точку восстановления создать не удалось: {e}")));
                        }
                    }
                    let _ = tx.send(Msg::Status("Скачиваю и устанавливаю драйверы (может занять несколько минут)...".into()));
                    history::log("info", "Установка обновлений драйверов", "");
                    for line in drivers::install(&ids) {
                        let _ = tx.send(Msg::Log(line));
                    }
                    scan_driver_updates(tx);
                });
            }
            Cmd::DrvList => {
                self.drv_list_requested = true;
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Читаю список установленных драйверов...".into()));
                    let (inst, probs) = drivers::installed();
                    let _ = tx.send(Msg::DrvInstalled(inst, probs));
                });
            }
            Cmd::DrvBackup => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Экспортирую драйверы (может занять несколько минут)...".into()));
                    match drivers::backup_all() {
                        Ok(dir) => {
                            let _ = tx.send(Msg::Log(format!("Резервная копия драйверов: {dir}")));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("Не удалось сделать копию драйверов: {e}")));
                        }
                    }
                });
            }
            Cmd::DrvFindOld => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Ищу старые версии драйверов в Driver Store...".into()));
                    match drivers::find_old() {
                        Ok(v) => {
                            let _ = tx.send(Msg::Log(format!("Найдено старых версий драйверов: {}", v.len())));
                            let _ = tx.send(Msg::DrvOld(v));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::Log(format!("Ошибка поиска: {e}")));
                        }
                    }
                });
            }
            Cmd::DrvDeleteOld => {
                let pkgs: Vec<drivers::OldPkg> = self
                    .drv_old
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.drv_old_sel[*i])
                    .map(|(_, p)| p.clone())
                    .collect();
                if pkgs.is_empty() {
                    self.log.push("Не выбрано ни одного пакета.".into());
                    return;
                }
                if !confirmed {
                    let text = format!(
                        "Будет удалено старых пакетов драйверов: {}.\n\nКаждый пакет сначала экспортируется в бэкап. \
                         Драйверы, которые сейчас используются устройствами, Windows удалить не даст.\n\nПродолжить?",
                        pkgs.len()
                    );
                    self.ask(text, Cmd::DrvDeleteOld);
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Удаляю старые версии драйверов...".into()));
                    for line in drivers::delete_old(&pkgs) {
                        let _ = tx.send(Msg::Log(line));
                    }
                    if let Ok(v) = drivers::find_old() {
                        let _ = tx.send(Msg::DrvOld(v));
                    }
                });
            }
        }
    }
}

fn refresh_installed(tx: &Sender<Msg>) {
    match apps::list_installed() {
        Ok(v) => {
            let _ = tx.send(Msg::Installed(v));
        }
        Err(e) => {
            let _ = tx.send(Msg::Log(format!("Не удалось получить список приложений: {e}")));
        }
    }
}

fn scan_driver_updates(tx: &Sender<Msg>) {
    let _ = tx.send(Msg::Status("Ищу обновления драйверов в Центре обновления Windows (до минуты)...".into()));
    match drivers::scan_updates() {
        Ok(v) => {
            let _ = tx.send(Msg::Log(format!("Найдено обновлений драйверов: {}", v.len())));
            let _ = tx.send(Msg::DrvUpdates(v));
        }
        Err(e) => {
            let _ = tx.send(Msg::Log(format!("Не удалось проверить обновления: {e}")));
        }
    }
}

pub fn request_apps_refresh(app: &mut App, ctx: &egui::Context) {
    app.need_apps_refresh = false;
    app.spawn(ctx, |tx| refresh_installed(tx));
}

/// Installs the signed PawnIO driver: winget first; if that fails, the official installer is downloaded
/// from the author's GitHub release, its Authenticode signature is verified, and it is run silently.
fn install_pawnio() -> Vec<String> {
    let mut lines = Vec::new();

    lines.push("  пробую winget: namazso.PawnIO".into());
    let ok = sys::run(
        "winget.exe",
        &["install", "--id", "namazso.PawnIO", "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements"],
    )
    .is_ok();
    if ok && sys::service_exists("PawnIO") {
        lines.push("  PawnIO установлен. Перезапустите LIVEPC, чтобы температуры появились.".into());
        return lines;
    }

    lines.push("  winget недоступен или не справился. Скачиваю официальный установщик и проверяю подпись...".into());
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
try {
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $f = Join-Path $env:TEMP 'PawnIO_setup.exe'
  Invoke-WebRequest -Uri 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe' -OutFile $f -UseBasicParsing
  $sig = Get-AuthenticodeSignature $f
  if ($sig.Status -ne 'Valid' -or ([string]$sig.SignerCertificate.Subject) -notmatch 'namazso') { throw 'подпись установщика не совпала, установка отменена' }
  'SIGNED ' + [string]$sig.SignerCertificate.Subject
  $p = Start-Process -FilePath $f -ArgumentList '-install', '-silent' -Wait -PassThru
  'EXIT ' + [string]$p.ExitCode
} catch { 'ERR ' + $_.Exception.Message }
"#;
    match sys::ps(SCRIPT) {
        Ok(out) => {
            let mut exit_ok = false;
            for l in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if let Some(r) = l.strip_prefix("ERR ") {
                    lines.push(format!("  ошибка: {r}"));
                } else if let Some(r) = l.strip_prefix("SIGNED ") {
                    lines.push(format!("  подпись проверена: {r}"));
                } else if let Some(r) = l.strip_prefix("EXIT ") {
                    exit_ok = r.trim() == "0";
                }
            }
            if exit_ok && sys::service_exists("PawnIO") {
                lines.push("  PawnIO установлен. Перезапустите LIVEPC, чтобы температуры появились.".into());
                return lines;
            }
        }
        Err(e) => lines.push(format!("  ошибка запуска PowerShell: {e}")),
    }

    lines.push("  Автоустановка не удалась. Открываю официальный сайт pawnio.eu, скачайте установщик оттуда.".into());
    let _ = sys::run("cmd.exe", &["/C", "start", "", "https://pawnio.eu"]);
    lines
}
