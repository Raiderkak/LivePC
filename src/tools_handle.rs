//! Command handlers of the extra tools (see tools.rs).

use eframe::egui;

use crate::app::{App, Cmd, Msg};
use crate::theme::fmt_bytes;
use crate::tools::{ToolCmd, ToolMsg};
use crate::{analyzer, gamemode, health, history, registry, schedule, security, startup, sys, winget};

/// Processes that must never be terminated from the process manager.
const PROTECTED: [&str; 18] = [
    "system", "registry", "smss", "csrss", "wininit", "winlogon", "services", "lsass", "svchost", "dwm",
    "explorer", "fontdrvhost", "livepc", "livepcsensors", "memory compression", "secure system", "sihost", "ctfmon",
];

fn os_info() -> String {
    use winreg::enums::KEY_READ;
    let key = sys::root(sys::Hive::Hklm)
        .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ)
        .ok();
    let get = |n: &str| key.as_ref().and_then(|k| k.get_value::<String, _>(n).ok()).unwrap_or_default();
    format!("{} {} (сборка {})", get("ProductName"), get("DisplayVersion"), get("CurrentBuild"))
}

impl App {
    pub fn handle_tool(&mut self, cmd: ToolCmd, ctx: &egui::Context, confirmed: bool) {
        use ToolCmd as T;
        match cmd {
            // ---------------------------------------------------- journal
            T::HistoryRefresh => {
                self.tools.history = history::load();
                self.tools.history_loaded = true;
            }
            T::HistoryClear => {
                history::clear();
                self.tools.history.clear();
                self.tools.history_loaded = true;
            }
            T::HistoryUndo(i) => self.undo_history(i, ctx, confirmed),

            // ---------------------------------------------------- disk analyzer
            T::AnScan => {
                let p = self.tools.an_path.clone();
                self.an_scan(ctx, p);
            }
            T::AnEnter(p) => self.an_scan(ctx, p),
            T::AnUp => {
                let cur = self.tools.an_path.clone();
                match std::path::Path::new(&cur).parent() {
                    Some(par) if !par.as_os_str().is_empty() => {
                        let p = par.display().to_string();
                        self.an_scan(ctx, p);
                    }
                    _ => {
                        self.tools.an_path.clear();
                        self.tools.an_entries.clear();
                        self.tools.an_scanned = false;
                    }
                }
            }
            T::BigScan => {
                let p = self.tools.an_path.clone();
                if p.trim().is_empty() {
                    self.log.push("Сначала выберите диск или папку.".into());
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status(format!("Ищу самые большие файлы в {p}...")));
                    let v = analyzer::big_files(&p, 60, &|n| {
                        let _ = tx.send(Msg::Status(format!("Ищу крупные файлы: {n}")));
                    });
                    let _ = tx.send(Msg::Tool(ToolMsg::BigFiles(v)));
                });
            }
            T::DupScan => {
                let p = self.tools.an_path.clone();
                if p.trim().is_empty() {
                    self.log.push("Сначала выберите диск или папку.".into());
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status(format!("Ищу дубликаты в {p} (может занять несколько минут)...")));
                    let v = analyzer::find_duplicates(&p, 1_048_576, &|n| {
                        let _ = tx.send(Msg::Status(format!("Ищу дубликаты: {n}")));
                    });
                    let _ = tx.send(Msg::Log(format!("Найдено групп одинаковых файлов: {}", v.len())));
                    let _ = tx.send(Msg::Tool(ToolMsg::Dups(v)));
                });
            }
            T::DupDelete => {
                // keep the first unmarked file of every group; never delete a group completely
                let mut pairs: Vec<(String, String)> = Vec::new();
                for (gi, g) in self.tools.dup_groups.iter().enumerate() {
                    let sel = &self.tools.dup_sel[gi];
                    let Some(keep) = g.files.iter().enumerate().find(|(i, _)| !sel[*i]).map(|(_, f)| f.clone()) else {
                        continue;
                    };
                    for (i, f) in g.files.iter().enumerate() {
                        if sel[i] {
                            pairs.push((keep.clone(), f.clone()));
                        }
                    }
                }
                if pairs.is_empty() {
                    self.log.push("Нет отмеченных копий (в каждой группе должен остаться хотя бы один файл).".into());
                    return;
                }
                if !confirmed {
                    self.ask(
                        format!(
                            "В корзину будет отправлено файлов: {}.\n\nПеред удалением каждая копия сверяется с оставляемым файлом \
                             байт в байт. Из корзины файлы можно вернуть. Продолжить?",
                            pairs.len()
                        ),
                        Cmd::Tool(T::DupDelete),
                    );
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Проверяю и удаляю дубликаты...".into()));
                    let mut ok_list: Vec<String> = Vec::new();
                    for (keep, f) in pairs {
                        if analyzer::files_equal(&keep, &f) {
                            ok_list.push(f);
                        } else {
                            let _ = tx.send(Msg::Log(format!("  пропущен (файлы не совпали): {f}")));
                        }
                    }
                    let (deleted, lines) = analyzer::delete_to_recycle(&ok_list);
                    for l in lines {
                        let _ = tx.send(Msg::Log(l));
                    }
                    let _ = tx.send(Msg::Log(format!("Дубликатов отправлено в корзину: {}", deleted.len())));
                    history::log("info", &format!("Удалены дубликаты файлов: {}", deleted.len()), "");
                    let _ = tx.send(Msg::Tool(ToolMsg::DupRemoved(deleted)));
                });
            }
            T::Reveal(path) => {
                let _ = sys::run("explorer.exe", &[&format!("/select,{path}")]);
            }

            // ---------------------------------------------------- program updates
            T::UpdScan => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Проверяю обновления программ через winget...".into()));
                    let _ = tx.send(Msg::Tool(ToolMsg::Upd(winget::list())));
                });
            }
            T::UpdSelect(v) => self.tools.upd_sel.iter_mut().for_each(|s| *s = v),
            T::UpdRun => {
                let list: Vec<(String, String)> = self
                    .tools
                    .upd
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.tools.upd_sel[*i])
                    .map(|(_, u)| (u.id.clone(), u.name.clone()))
                    .collect();
                if list.is_empty() {
                    self.log.push("Не выбрано ни одной программы.".into());
                    return;
                }
                if !confirmed {
                    self.ask(
                        format!("Будет обновлено программ: {}. Это может занять несколько минут, а часть программ перезапустится. Продолжить?", list.len()),
                        Cmd::Tool(T::UpdRun),
                    );
                    return;
                }
                self.spawn(ctx, move |tx| {
                    let mut done = 0;
                    for (id, name) in list {
                        let _ = tx.send(Msg::Status(format!("Обновляю: {name}")));
                        let _ = tx.send(Msg::Log(format!("Обновляю: {name}...")));
                        match winget::upgrade(&id) {
                            Ok(()) => {
                                done += 1;
                                let _ = tx.send(Msg::Log("  готово".into()));
                            }
                            Err(e) => {
                                let _ = tx.send(Msg::Log(format!("  не удалось: {e}")));
                            }
                        }
                    }
                    history::log("info", &format!("Обновлены программы: {done}"), "");
                    let _ = tx.send(Msg::Tool(ToolMsg::Upd(winget::list())));
                });
            }

            // ---------------------------------------------------- game mode
            T::GameOn => {
                let sel: Vec<String> = gamemode::SERVICES
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.tools.game_sel[*i])
                    .map(|(_, (n, _))| n.to_string())
                    .collect();
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Включаю игровой режим...".into()));
                    let (lines, st) = gamemode::enable(&sel);
                    let _ = tx.send(Msg::Log("Игровой режим включён:".into()));
                    for l in lines {
                        let _ = tx.send(Msg::Log(l));
                    }
                    history::log("info", "Игровой режим включён", "");
                    let _ = tx.send(Msg::Tool(ToolMsg::Game(st)));
                });
            }
            T::GameOff => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Возвращаю настройки после игры...".into()));
                    let (lines, st) = gamemode::disable();
                    let _ = tx.send(Msg::Log("Игровой режим выключен:".into()));
                    for l in lines {
                        let _ = tx.send(Msg::Log(l));
                    }
                    history::log("info", "Игровой режим выключен", "");
                    let _ = tx.send(Msg::Tool(ToolMsg::Game(st)));
                });
            }

            // ---------------------------------------------------- health / security
            T::HealthScan => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Читаю состояние дисков и батареи...".into()));
                    let (d, b) = health::scan();
                    let _ = tx.send(Msg::Tool(ToolMsg::Disks(d, b)));
                });
            }
            T::Sfc => {
                if !confirmed {
                    self.ask(
                        "Проверка системных файлов (sfc /scannow) может занять до 15 минут. Не закрывайте программу. Продолжить?".into(),
                        Cmd::Tool(T::Sfc),
                    );
                    return;
                }
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Проверяю системные файлы (sfc /scannow, до 15 минут)...".into()));
                    for l in health::run_sfc() {
                        let _ = tx.send(Msg::Log(l));
                    }
                });
            }
            T::Dism => {
                if !confirmed {
                    self.ask(
                        "Восстановление хранилища компонентов (DISM) может занять много времени и требует интернета. Продолжить?".into(),
                        Cmd::Tool(T::Dism),
                    );
                    return;
                }
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Восстанавливаю хранилище компонентов (DISM)...".into()));
                    for l in health::run_dism() {
                        let _ = tx.send(Msg::Log(l));
                    }
                });
            }
            T::SecScan => {
                self.spawn(ctx, |tx| {
                    let _ = tx.send(Msg::Status("Проверяю защиту компьютера...".into()));
                    let _ = tx.send(Msg::Tool(ToolMsg::Sec(security::scan())));
                });
            }

            // ---------------------------------------------------- processes
            T::KillProc(name) => {
                if PROTECTED.contains(&name.to_lowercase().as_str()) {
                    self.log.push(format!("«{name}» - защищённый системный процесс, завершать его нельзя."));
                    return;
                }
                if !confirmed {
                    self.ask(
                        format!("Завершить все процессы «{name}»? Несохранённые данные этой программы будут потеряны."),
                        Cmd::Tool(T::KillProc(name)),
                    );
                    return;
                }
                match sys::run("taskkill.exe", &["/F", "/IM", &format!("{name}.exe")]) {
                    Ok(_) => self.log.push(format!("Процесс «{name}» завершён.")),
                    Err(e) => self.log.push(format!("Не удалось завершить «{name}»: {e}")),
                }
            }
            T::LowerProc(name) => {
                let safe = name.replace('\'', "");
                let script = format!(
                    "Get-Process -Name '{safe}' -ErrorAction SilentlyContinue | ForEach-Object {{ $_.PriorityClass = 'BelowNormal' }}"
                );
                let _ = sys::ps(&script);
                self.log.push(format!("Приоритет «{name}» понижен: программа будет меньше мешать остальным."));
            }

            // ---------------------------------------------------- settings
            T::AutoCleanSet => {
                let day = schedule::DAYS[self.tools.ac_day.min(6)];
                match schedule::autoclean_set(day.0, self.tools.ac_hour) {
                    Ok(()) => self.log.push(format!("Автоочистка включена: каждую неделю ({}), {:02}:00.", day.1, self.tools.ac_hour)),
                    Err(e) => self.log.push(format!("Не удалось включить автоочистку: {e}")),
                }
                self.tools.autoclean_on = schedule::autoclean_enabled();
            }
            T::AutoCleanRemove => {
                match schedule::autoclean_remove() {
                    Ok(()) => self.log.push("Автоочистка выключена.".into()),
                    Err(e) => self.log.push(format!("Не удалось выключить автоочистку: {e}")),
                }
                self.tools.autoclean_on = schedule::autoclean_enabled();
            }
            T::AutostartSet(on) => {
                match schedule::autostart_set(on) {
                    Ok(()) => self.log.push(if on { "LIVEPC будет запускаться вместе с Windows." } else { "Автозапуск LIVEPC выключен." }.to_string()),
                    Err(e) => self.log.push(format!("Не удалось изменить автозапуск: {e}")),
                }
                self.tools.autostart_on = schedule::autostart_enabled();
            }
            T::ExportReport => {
                let text = self.build_report();
                let desktop = format!(r"{}\Desktop", std::env::var("USERPROFILE").unwrap_or_default());
                let file = format!(r"{desktop}\LIVEPC-report-{}.txt", sys::unix_secs());
                match std::fs::write(&file, text) {
                    Ok(()) => self.log.push(format!("Отчёт сохранён: {file}")),
                    Err(e) => self.log.push(format!("Не удалось сохранить отчёт: {e}")),
                }
            }
        }
    }

    fn an_scan(&mut self, ctx: &egui::Context, path: String) {
        if path.trim().is_empty() {
            return;
        }
        self.tools.an_path = path.clone();
        self.spawn(ctx, move |tx| {
            let _ = tx.send(Msg::Status(format!("Считаю размеры: {path}")));
            let list = analyzer::list_children(&path, &|n| {
                let _ = tx.send(Msg::Status(format!("Считаю: {n}")));
            });
            let _ = tx.send(Msg::Tool(ToolMsg::AnList(path, list)));
        });
    }

    fn undo_history(&mut self, i: usize, ctx: &egui::Context, confirmed: bool) {
        let Some(e) = self.tools.history.get(i).cloned() else { return };
        if !confirmed {
            self.ask(format!("Откатить действие?\n\n{}\n\n{}", e.local, e.title), Cmd::Tool(ToolCmd::HistoryUndo(i)));
            return;
        }
        let parts: Vec<&str> = e.payload.split(history::SEP).collect();
        match e.kind.as_str() {
            "tweak" if parts.len() >= 2 => {
                let was_on = parts[1] == "1";
                match self.tweaks.iter().position(|t| t.name == parts[0]) {
                    Some(idx) => self.set(idx, !was_on),
                    None => self.log.push("Настройка больше не найдена.".into()),
                }
            }
            "startup" if parts.len() >= 3 => {
                let was_on = parts[2] == "1";
                match startup::Source::from_id(parts[0]) {
                    Some(src) => {
                        let entry = startup::Entry {
                            source: src,
                            name: parts[1].to_string(),
                            command: String::new(),
                            enabled: was_on,
                            key: parts[1].to_string(),
                            missing: false,
                        };
                        match startup::set_enabled(&entry, !was_on) {
                            Ok(()) => {
                                for s in self.startup.iter_mut().filter(|s| s.source == src && s.key == parts[1]) {
                                    s.enabled = !was_on;
                                }
                                history::log(
                                    "startup",
                                    &format!("Откат автозагрузки: {}", parts[1]),
                                    &format!("{}{}{}{}{}", src.id(), history::SEP, parts[1], history::SEP, if was_on { 0 } else { 1 }),
                                );
                                self.log.push(format!("Откат выполнен: {}", parts[1]));
                            }
                            Err(err) => self.log.push(format!("Откат не удался: {err}")),
                        }
                    }
                    None => self.log.push("Неизвестный источник автозагрузки.".into()),
                }
            }
            "registry" => {
                let dir = e.payload.clone();
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Возвращаю записи реестра из бэкапа...".into()));
                    match registry::restore_dir(&dir) {
                        Ok(n) => {
                            let _ = tx.send(Msg::Log(format!("Реестр восстановлен из бэкапа (файлов: {n}).")));
                            history::log("info", "Откат чистки реестра", &dir);
                        }
                        Err(err) => {
                            let _ = tx.send(Msg::Log(format!("Не удалось восстановить реестр: {err}")));
                        }
                    }
                });
            }
            "drivers" => {
                let dir = e.payload.clone();
                self.spawn(ctx, move |tx| {
                    let _ = tx.send(Msg::Status("Возвращаю драйверы из бэкапа...".into()));
                    let pattern = format!(r"{dir}\*.inf");
                    match sys::run("pnputil.exe", &["/add-driver", &pattern, "/subdirs", "/install"]) {
                        Ok(_) => {
                            let _ = tx.send(Msg::Log("Драйверы возвращены из бэкапа.".into()));
                            history::log("info", "Откат удаления драйверов", &dir);
                        }
                        Err(err) => {
                            let _ = tx.send(Msg::Log(format!("Не удалось вернуть драйверы: {err}")));
                        }
                    }
                });
            }
            _ => self.log.push("Это действие нельзя откатить автоматически.".into()),
        }
        self.tools.history = history::load();
    }

    fn build_report(&self) -> String {
        let d = &self.dash;
        let gb = |b: u64| b as f64 / 1_073_741_824.0;
        let mut r = String::new();
        r.push_str("LIVEPC - отчёт о компьютере\n");
        r.push_str(&format!("Дата: {}\n\n", sys::local_time_string()));
        r.push_str(&format!("Система: {}\n", os_info()));
        r.push_str(&format!("Процессор: {}\n", d.cpu_name));
        r.push_str(&format!("Видеокарта: {}\n", d.gpu_display_name()));
        r.push_str(&format!("Оперативная память: {:.1} ГБ\n", gb(d.ram_total)));
        r.push_str(&format!("Без перезагрузки: {} ч\n", d.uptime / 3600));
        if let Some(b) = self.boots.first() {
            r.push_str(&format!("Последняя загрузка Windows: {:.0} сек ({})\n", b.boot_s, b.local));
        }
        if self.startup_scanned {
            let on = self.startup.iter().filter(|e| e.enabled).count();
            r.push_str(&format!("Автозагрузка: включено {on} из {}\n", self.startup.len()));
        }
        if self.prog_scanned {
            r.push_str(&format!("Установленных программ: {}\n", self.programs.len()));
        }
        if !self.drv_installed.is_empty() {
            r.push_str(&format!("Драйверов в списке: {}, устройств с ошибками: {}\n", self.drv_installed.len(), self.drv_problems.len()));
        }
        if self.tools.health_loaded {
            r.push_str("\nДиски:\n");
            for dk in &self.tools.disks {
                r.push_str(&format!(
                    "  {} ({}, {} ГБ): состояние {}{}{}\n",
                    dk.name,
                    dk.media,
                    dk.size_gb,
                    dk.health,
                    dk.wear.map(|w| format!(", износ {w:.0}%")).unwrap_or_default(),
                    dk.temp.map(|t| format!(", {t:.0} °C")).unwrap_or_default()
                ));
            }
            if let Some(b) = &self.tools.battery {
                r.push_str(&format!("Батарея: износ {:.0}%\n", b.wear_percent()));
            }
        }
        if self.tools.sec_loaded {
            if let Some(s) = security::score(&self.tools.sec) {
                r.push_str(&format!("\nЗащита компьютера: {s:.0}%\n"));
            }
            for c in &self.tools.sec {
                r.push_str(&format!("  {}: {} - {}\n", security::title(&c.id), c.state, c.detail));
            }
        }
        let _ = fmt_bytes(0);
        r
    }
}
