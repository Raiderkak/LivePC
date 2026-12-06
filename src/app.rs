//! Application state, commands and background jobs.

use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui;

use crate::apps::{self, AppEntry, Kind, Risk};
use crate::theme::fmt_bytes;
use crate::tweaks::{self, State, Tweak};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::{cleaner, drivers, monitor, registry, startup, sys};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Settings,
    Apps,
    Startup,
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
    // dashboard / startup
    Goto(Tab),
    StartupScan,
    StartupToggle(usize, bool),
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
                    self.drv_old_sel = vec![false; v.len()];
                    self.drv_old = v;
                    self.drv_old_scanned = true;
                }
                Msg::Startup(v) => self.startup = v,
                Msg::Monitor(u) => self.dash.apply(u),
                Msg::Done => {
                    self.busy = false;
                    self.status.clear();
                }
            }
        }
    }

    fn set(&mut self, i: usize, on: bool) {
        let (name, errs) = {
            let t = &self.tweaks[i];
            (t.name, if on { t.apply() } else { t.revert() })
        };
        if errs.is_empty() {
            let verb = if on { "Включено" } else { "Возвращено по умолчанию" };
            self.log.push(format!("{verb}: {name}"));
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

    fn ask(&mut self, text: String, cmd: Cmd) {
        self.confirm = Some((text, cmd));
    }

    pub fn handle(&mut self, cmd: Cmd, ctx: &egui::Context, confirmed: bool) {
        if self.busy && !matches!(cmd, Cmd::Toggle(..) | Cmd::SelectSafe | Cmd::ClearSel | Cmd::DiskSelectSafe
            | Cmd::DiskSelect(_) | Cmd::RegSelect(_) | Cmd::DrvSelectUpdates(_)
            | Cmd::Goto(_) | Cmd::StartupToggle(..)) {
            self.log.push("Подождите, предыдущая операция ещё выполняется.".into());
            return;
        }
        match cmd {
            // ---------------------------------------------------- dashboard / startup
            Cmd::Goto(tab) => self.tab = tab,
            Cmd::StartupScan => {
                self.startup_scanned = true;
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Ищу программы автозагрузки...".into()));
                    let v = startup::scan();
                    let _ = tx.send(Msg::Log(format!("Автозагрузка: найдено записей - {}", v.len())));
                    let _ = tx.send(Msg::Startup(v));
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
                        let verb = if on { "Автозапуск включён" } else { "Автозапуск отключён" };
                        self.log.push(format!("{verb}: {}", e.name));
                    }
                    Err(err) => self.log.push(format!("Ошибка для «{}»: {err}", e.name)),
                }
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
                    for line in drivers::install(&ids) {
                        let _ = tx.send(Msg::Log(line));
                    }
                    scan_driver_updates(tx);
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
