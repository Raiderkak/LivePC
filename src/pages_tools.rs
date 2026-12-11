//! Pages of the extra tools: journal, disk analyzer, program updates, game mode, health,
//! security, processes and application settings.

use eframe::egui::{self, Color32, RichText};

use crate::app::{App, Cmd};
use crate::health::DiskHealth;
use crate::sensors::Proc;
use crate::theme::*;
use crate::tools::ToolCmd;
use crate::{gamemode, history, schedule, security};

type Out<'a> = &'a mut Option<Cmd>;

fn t(c: ToolCmd) -> Option<Cmd> {
    Some(Cmd::Tool(c))
}

fn desc(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(WEAK));
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}…")
    }
}

fn kind_chip(ui: &mut egui::Ui, kind: &str) {
    let (text, col) = match kind {
        "tweak" => ("переключатель", ACCENT),
        "startup" => ("автозагрузка", GREEN),
        "registry" => ("реестр", ORANGE),
        "drivers" => ("драйверы", Color32::from_rgb(176, 124, 255)),
        _ => ("действие", WEAK),
    };
    chip(ui, text, col);
}

fn disk_card(ui: &mut egui::Ui, d: &DiskHealth) {
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&d.name).strong());
        });
        ui.horizontal_wrapped(|ui| {
            chip(ui, &format!("{} · {} ГБ", d.media, d.size_gb), ACCENT);
            match d.health.as_str() {
                "Healthy" => chip(ui, "исправен", GREEN),
                "Warning" => chip(ui, "предупреждение", ORANGE),
                "Unhealthy" => chip(ui, "неисправен", RED),
                other => chip(ui, other, WEAK),
            }
        });
        let mut row = |ui: &mut egui::Ui, k: &str, v: String, c: Color32| {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(k).size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(v).strong().color(c));
                });
            });
        };
        if let Some(w) = d.wear {
            let c = if w < 50.0 { GREEN } else if w < 80.0 { ORANGE } else { RED };
            row(ui, "Износ накопителя", format!("{w:.0}%"), c);
        }
        if let Some(tm) = d.temp {
            row(ui, "Температура", format!("{tm:.0} °C"), temp_color(tm));
        }
        if let Some(h) = d.hours {
            row(ui, "Наработка", format!("{:.0} ч (≈ {:.1} лет)", h, h / 8760.0), TEXT);
        }
        let errs = d.read_err.unwrap_or(0.0) + d.write_err.unwrap_or(0.0);
        if d.read_err.is_some() || d.write_err.is_some() {
            row(ui, "Ошибки чтения и записи", format!("{errs:.0}"), if errs > 0.0 { ORANGE } else { GREEN });
        }
        if d.status != "OK" && !d.status.is_empty() {
            row(ui, "Статус", d.status.clone(), ORANGE);
        }
    });
}

impl App {
    // ================================================================ journal
    pub fn page_history(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Журнал изменений",
            "Что LIVEPC менял на вашем компьютере. У обратимых действий есть кнопка «Откатить».",
        );
        intro_card(
            ui,
            "intro_history",
            "Здесь записывается каждое действие программы: переключатели, автозагрузка, чистка реестра, удаление драйверов, очистка \
             диска и другое. Нажмите «Откатить» рядом с записью, чтобы вернуть как было. Откатить можно переключатели, автозагрузку, \
             чистку реестра и удаление старых драйверов. Удалённые файлы, папки и программы вернуть нельзя.",
        );
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Обновить").clicked() {
                    *cmd = t(ToolCmd::HistoryRefresh);
                }
                if ui.button("Очистить журнал").clicked() {
                    *cmd = t(ToolCmd::HistoryClear);
                }
                ui.label(RichText::new(format!("записей: {}", self.tools.history.len())).color(WEAK));
            });
        });
        ui.add_space(6.0);
        if self.tools.history.is_empty() {
            card(ui, |ui| {
                ui.label(RichText::new("Записей пока нет.").color(WEAK));
            });
            return;
        }
        let busy = self.busy;
        card(ui, |ui| {
            let n = self.tools.history.len();
            for (i, e) in self.tools.history.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 120.0).max(160.0));
                        ui.label(RichText::new(&e.title).strong());
                        ui.horizontal_wrapped(|ui| {
                            kind_chip(ui, &e.kind);
                            desc(ui, &e.local);
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if history::undoable(&e.kind) {
                            ui.add_enabled_ui(!busy, |ui| {
                                if ui.button("Откатить").clicked() {
                                    *cmd = t(ToolCmd::HistoryUndo(i));
                                }
                            });
                        }
                    });
                });
                if i + 1 < n {
                    ui.separator();
                }
            }
        });
    }

    // ================================================================ disk analyzer
    pub fn page_analyzer(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Анализатор диска",
            "Что занимает место: размеры папок, самые большие файлы и одинаковые файлы-дубликаты.",
        );
        intro_card(
            ui,
            "intro_analyzer",
            "Выберите диск или папку и нажмите «Анализировать»: вы увидите, какие папки самые тяжёлые, и сможете заходить в них. \
             «Крупные файлы» покажет 60 самых больших файлов. «Дубликаты» ищет одинаковые файлы (от 1 МБ) в выбранной папке, \
             кроме системных; перед удалением каждая копия сверяется с оставляемым файлом, а удалённое уходит в корзину.",
        );
        let busy = self.busy;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.tools.an_path)
                        .hint_text("Диск или папка, например C:\\Users")
                        .desired_width(380.0),
                );
                ui.add_enabled_ui(!busy, |ui| {
                    if primary_button(ui, "Анализировать").clicked() {
                        *cmd = t(ToolCmd::AnScan);
                    }
                    if ui.button("Вверх").clicked() {
                        *cmd = t(ToolCmd::AnUp);
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Быстрый выбор:").size(12.5).color(WEAK));
                for d in &self.tools.drives {
                    if ui.button(d).clicked() {
                        *cmd = t(ToolCmd::AnEnter(d.clone()));
                    }
                }
                if ui.button("Моя папка").clicked() {
                    *cmd = t(ToolCmd::AnEnter(std::env::var("USERPROFILE").unwrap_or_default()));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.tools.an_mode, 0u8, "Размеры папок");
                ui.selectable_value(&mut self.tools.an_mode, 1u8, "Крупные файлы");
                ui.selectable_value(&mut self.tools.an_mode, 2u8, "Дубликаты");
            });
        });

        match self.tools.an_mode {
            0 => {
                section_title(ui, &format!("Содержимое: {}", self.tools.an_path));
                if !self.tools.an_scanned {
                    card(ui, |ui| {
                        ui.label(RichText::new("Нажмите «Анализировать».").color(WEAK));
                    });
                    return;
                }
                let total: u64 = self.tools.an_entries.iter().map(|n| n.size).sum();
                let max = self.tools.an_entries.first().map(|n| n.size).unwrap_or(1).max(1);
                card(ui, |ui| {
                    ui.label(RichText::new(format!("Всего в этой папке: {}", fmt_bytes(total))).strong());
                    ui.add_space(4.0);
                    for n in self.tools.an_entries.iter().take(80) {
                        ui.horizontal(|ui| {
                            if n.is_dir {
                                if ui.link(format!("› {}", shorten(&n.name, 60))).clicked() {
                                    *cmd = t(ToolCmd::AnEnter(n.path.clone()));
                                }
                            } else {
                                ui.label(shorten(&n.name, 60));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(fmt_bytes(n.size)).strong());
                            });
                        });
                        ui.add(
                            egui::ProgressBar::new(n.size as f32 / max as f32)
                                .desired_height(5.0)
                                .fill(if n.is_dir { ACCENT } else { WEAK }),
                        );
                        ui.add_space(2.0);
                    }
                });
            }
            1 => {
                ui.add_space(6.0);
                card(ui, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if primary_button(ui, "Найти самые большие файлы").clicked() {
                            *cmd = t(ToolCmd::BigScan);
                        }
                    });
                    if self.tools.big_scanned && self.tools.big_files.is_empty() {
                        desc(ui, "Файлов не найдено.");
                    }
                    for f in &self.tools.big_files {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width((ui.available_width() - 190.0).max(160.0));
                                ui.label(RichText::new(shorten(&f.path, 90)).size(13.0));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("Показать").clicked() {
                                    *cmd = t(ToolCmd::Reveal(f.path.clone()));
                                }
                                ui.label(RichText::new(fmt_bytes(f.size)).strong());
                            });
                        });
                    }
                });
            }
            _ => {
                ui.add_space(6.0);
                let mut free = 0u64;
                for (gi, g) in self.tools.dup_groups.iter().enumerate() {
                    for (fi, _) in g.files.iter().enumerate() {
                        if self.tools.dup_sel[gi][fi] {
                            free += g.size;
                        }
                    }
                }
                card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if primary_button(ui, "Найти дубликаты").clicked() {
                                *cmd = t(ToolCmd::DupScan);
                            }
                            if danger_button(ui, "Удалить отмеченные (в корзину)").clicked() {
                                *cmd = t(ToolCmd::DupDelete);
                            }
                        });
                        if self.tools.dup_scanned {
                            ui.label(RichText::new(format!("можно освободить: {}", fmt_bytes(free))).strong().color(ACCENT));
                        }
                    });
                    desc(ui, "В каждой группе по умолчанию остаётся первый файл, остальные копии отмечены. Измените галочки, если хотите оставить другой.");
                });
                if self.tools.dup_scanned && self.tools.dup_groups.is_empty() {
                    card(ui, |ui| {
                        ui.label(RichText::new("Одинаковых файлов не найдено.").color(GREEN));
                    });
                }
                for gi in 0..self.tools.dup_groups.len().min(40) {
                    let g = &self.tools.dup_groups[gi];
                    card(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{} копий по {}", g.files.len(), fmt_bytes(g.size))).strong(),
                        );
                        for (fi, f) in g.files.iter().enumerate() {
                            ui.checkbox(&mut self.tools.dup_sel[gi][fi], shorten(f, 90));
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        }
    }

    // ================================================================ program updates
    pub fn page_updates(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Обновление программ",
            "Устаревшие программы и их обновление через официальный менеджер пакетов Windows (winget).",
        );
        intro_card(
            ui,
            "intro_updates",
            "Нажмите «Проверить»: LIVEPC спросит у winget, какие из установленных программ можно обновить. Отметьте нужные и нажмите \
             «Обновить выбранные». Обновления берутся из официальных источников. Нужен winget (входит в «Установщик приложений» \
             Windows 10/11).",
        );
        let busy = self.busy;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if primary_button(ui, "Проверить").clicked() {
                        *cmd = t(ToolCmd::UpdScan);
                    }
                    if primary_button(ui, "Обновить выбранные").clicked() {
                        *cmd = t(ToolCmd::UpdRun);
                    }
                });
                if ui.button("Выбрать все").clicked() {
                    *cmd = t(ToolCmd::UpdSelect(true));
                }
                if ui.button("Снять выбор").clicked() {
                    *cmd = t(ToolCmd::UpdSelect(false));
                }
            });
            if let Some(e) = &self.tools.upd_err {
                ui.label(RichText::new(e).color(ORANGE));
            } else if self.tools.upd_scanned && self.tools.upd.is_empty() {
                ui.label(RichText::new("Все программы, которые знает winget, актуальны.").color(GREEN));
            }
            for (i, u) in self.tools.upd.iter().enumerate() {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.tools.upd_sel[i], "");
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 20.0).max(160.0));
                        ui.label(RichText::new(&u.name).strong());
                        desc(ui, &format!("{} · {} → {}", u.id, u.version, u.available));
                    });
                });
            }
        });
    }

    // ================================================================ game mode
    pub fn page_game(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Игровой режим",
            "Одна кнопка перед игрой и одна после: больше ресурсов игре, потом всё возвращается.",
        );
        intro_card(
            ui,
            "intro_game",
            "При включении LIVEPC переключает схему питания на «Высокую производительность», выключает фоновую запись игр (Game DVR), \
             включает встроенный игровой режим Windows и на время приостанавливает отмеченные ниже службы. Кнопка «Выключить» возвращает \
             схему питания, настройки и запускает остановленные службы. Всё запоминается, даже если вы перезапустите LIVEPC.",
        );
        let busy = self.busy;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.tools.game.on {
                    chip(ui, "игровой режим включён", GREEN);
                } else {
                    chip(ui, "игровой режим выключен", WEAK);
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Службы, которые приостановить на время игры:").size(13.0));
            for (i, (name, text)) in gamemode::SERVICES.iter().enumerate() {
                ui.checkbox(&mut self.tools.game_sel[i], format!("{text} ({name})"));
            }
            desc(ui, "Службы запустятся обратно после выключения режима. Центр обновления Windows во время игры не будет скачивать обновления.");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if primary_button(ui, "Включить игровой режим").clicked() {
                        *cmd = t(ToolCmd::GameOn);
                    }
                    if ui.button("Выключить и вернуть всё").clicked() {
                        *cmd = t(ToolCmd::GameOff);
                    }
                });
            });
        });
    }

    // ================================================================ health
    pub fn page_health(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Здоровье ПК",
            "Состояние накопителей и батареи, проверка и восстановление системных файлов.",
        );
        intro_card(
            ui,
            "intro_health",
            "Нажмите «Проверить диски и батарею»: LIVEPC покажет состояние каждого накопителя (износ SSD, температура, наработка, ошибки) \
             и износ аккумулятора ноутбука. Данные берутся из самой Windows и не у всех дисков доступны. Кнопки ниже запускают штатные \
             проверки системных файлов (sfc) и восстановление хранилища компонентов (DISM).",
        );
        let busy = self.busy;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if primary_button(ui, "Проверить диски и батарею").clicked() {
                        *cmd = t(ToolCmd::HealthScan);
                    }
                    if ui.button("Проверить системные файлы (sfc)").clicked() {
                        *cmd = t(ToolCmd::Sfc);
                    }
                    if ui.button("Восстановить компоненты (DISM)").clicked() {
                        *cmd = t(ToolCmd::Dism);
                    }
                });
            });
        });
        if !self.tools.health_loaded {
            return;
        }
        section_title(ui, "Накопители");
        if self.tools.disks.is_empty() {
            card(ui, |ui| {
                ui.label(RichText::new("Данные о накопителях получить не удалось.").color(WEAK));
            });
        }
        let per_row = if ui.available_width() < 760.0 { 1 } else { 2 };
        for chunk in self.tools.disks.chunks(per_row) {
            ui.columns(per_row, |cols| {
                for (i, d) in chunk.iter().enumerate() {
                    disk_card(&mut cols[i], d);
                }
            });
            ui.add_space(6.0);
        }
        if let Some(b) = &self.tools.battery {
            section_title(ui, "Батарея");
            let wear = b.wear_percent();
            let c = if wear < 20.0 { GREEN } else if wear < 40.0 { ORANGE } else { RED };
            card(ui, |ui| {
                ui.label(RichText::new(format!("Износ: {wear:.0}%")).size(26.0).strong().color(c));
                desc(
                    ui,
                    &format!(
                        "Паспортная ёмкость {:.0} мВт·ч, сейчас полный заряд даёт {:.0} мВт·ч.{}",
                        b.design_mwh,
                        b.full_mwh,
                        b.percent.map(|p| format!(" Заряд: {p:.0}%.")).unwrap_or_default()
                    ),
                );
            });
        }
    }

    // ================================================================ security
    pub fn page_security(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Защита ПК",
            "Проверка главных защит Windows с советами простыми словами. Ничего не меняет.",
        );
        intro_card(
            ui,
            "intro_security",
            "Нажмите «Проверить»: LIVEPC посмотрит, включены ли антивирус, брандмауэр, UAC, шифрование диска, Secure Boot и закрыты ли \
             опасные лазейки (RDP, SMBv1, гостевая запись). Зелёное - всё в порядке, жёлтое - стоит обратить внимание, красное - риск. \
             Программа только показывает состояние: исправлять нужно самому по совету.",
        );
        let busy = self.busy;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Оценка защиты").color(WEAK));
                    let (txt, col) = match security::score(&self.tools.sec) {
                        Some(s) => (format!("{s:.0}%"), if s >= 80.0 { GREEN } else if s >= 55.0 { ORANGE } else { RED }),
                        None => ("—".to_string(), WEAK),
                    };
                    ui.label(RichText::new(txt).size(34.0).strong().color(col));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if primary_button(ui, "Проверить").clicked() {
                            *cmd = t(ToolCmd::SecScan);
                        }
                    });
                });
            });
        });
        if !self.tools.sec_loaded {
            return;
        }
        ui.add_space(6.0);
        card(ui, |ui| {
            let n = self.tools.sec.len();
            for (i, c) in self.tools.sec.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 110.0).max(160.0));
                        ui.label(RichText::new(security::title(&c.id)).strong());
                        desc(ui, &c.detail);
                        if c.state == "warn" || c.state == "bad" {
                            ui.label(RichText::new(security::advice(&c.id)).size(12.5).color(ORANGE));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match c.state.as_str() {
                        "ok" => chip(ui, "в порядке", GREEN),
                        "warn" => chip(ui, "внимание", ORANGE),
                        "bad" => chip(ui, "риск", RED),
                        _ => chip(ui, "нет данных", WEAK),
                    });
                });
                if i + 1 < n {
                    ui.separator();
                }
            }
        });
    }

    // ================================================================ processes
    pub fn page_processes(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Процессы",
            "Что нагружает компьютер: процессор, память и видеокарта. Можно понизить приоритет или завершить программу.",
        );
        intro_card(
            ui,
            "intro_procs",
            "Список обновляется каждую секунду и сгруппирован по программам (все окна Chrome - одна строка). «Приоритет ниже» делает \
             программу менее важной для Windows, чтобы она меньше мешала остальным, и ничего не ломает. «Завершить» закрывает все \
             процессы программы без сохранения данных. Системные процессы Windows защищены от завершения.",
        );
        let Some(h) = &self.dash.helper else {
            card(ui, |ui| {
                ui.label(RichText::new("Список процессов пока недоступен").strong().color(ORANGE));
                desc(ui, "Он берётся из компонента датчиков (папка sensors рядом с livepc.exe). Подождите пару секунд или проверьте, что папка на месте.");
            });
            return;
        };
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.tools.proc_filter)
                        .hint_text("Поиск по названию...")
                        .desired_width(240.0),
                );
                ui.label(RichText::new("Сортировка:").color(WEAK));
                ui.selectable_value(&mut self.tools.proc_sort, 0u8, "по процессору");
                ui.selectable_value(&mut self.tools.proc_sort, 1u8, "по памяти");
                ui.selectable_value(&mut self.tools.proc_sort, 2u8, "по видеокарте");
            });
        });
        ui.add_space(6.0);

        let filter = self.tools.proc_filter.trim().to_lowercase();
        let mut rows: Vec<&Proc> = h
            .procs
            .iter()
            .filter(|p| filter.is_empty() || p.name.to_lowercase().contains(&filter))
            .collect();
        match self.tools.proc_sort {
            1 => rows.sort_by(|a, b| b.ram_mb.partial_cmp(&a.ram_mb).unwrap_or(std::cmp::Ordering::Equal)),
            2 => rows.sort_by(|a, b| b.gpu.partial_cmp(&a.gpu).unwrap_or(std::cmp::Ordering::Equal)),
            _ => rows.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
        }
        rows.truncate(60);

        card(ui, |ui| {
            egui::Grid::new("proc_grid").striped(true).num_columns(5).spacing([20.0, 8.0]).show(ui, |ui| {
                for head in ["Программа", "Процессор", "Память", "Видеокарта", ""] {
                    ui.label(RichText::new(head).size(12.0).color(WEAK));
                }
                ui.end_row();
                for p in rows {
                    ui.label(RichText::new(shorten(&p.name, 28)).strong());
                    ui.label(RichText::new(format!("{:.1}%", p.cpu)).color(load_color(p.cpu * 2.0)));
                    ui.label(if p.ram_mb >= 1024.0 {
                        format!("{:.1} ГБ", p.ram_mb / 1024.0)
                    } else {
                        format!("{:.0} МБ", p.ram_mb)
                    });
                    ui.label(format!("{:.1}%", p.gpu));
                    ui.horizontal(|ui| {
                        if ui.small_button("Приоритет ниже").clicked() {
                            *cmd = t(ToolCmd::LowerProc(p.name.clone()));
                        }
                        if ui.small_button("Завершить").clicked() {
                            *cmd = t(ToolCmd::KillProc(p.name.clone()));
                        }
                    });
                    ui.end_row();
                }
            });
        });
    }

    // ================================================================ application settings
    pub fn page_app_settings(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(ui, "Настройки LIVEPC", "Автоочистка по расписанию, запуск вместе с Windows и отчёт о компьютере.");

        section_title(ui, "Автоматическая очистка");
        card(ui, |ui| {
            if self.tools.autoclean_on {
                chip(ui, "включена", GREEN);
            } else {
                chip(ui, "выключена", WEAK);
            }
            desc(
                ui,
                "Раз в неделю LIVEPC сам очищает безопасные категории (временные файлы, кэши, отчёты об ошибках...). Корзина, журналы \
                 обновлений и пункты с пометкой «необратимо» автоматически не очищаются. Итог записывается в журнал изменений и в файл \
                 C:\\ProgramData\\LIVEPC\\autoclean.log.",
            );
            ui.horizontal_wrapped(|ui| {
                ui.label("Каждую неделю:");
                egui::ComboBox::from_id_source("ac_day")
                    .selected_text(schedule::DAYS[self.tools.ac_day.min(6)].1)
                    .show_ui(ui, |ui| {
                        for (i, (_, name)) in schedule::DAYS.iter().enumerate() {
                            ui.selectable_value(&mut self.tools.ac_day, i, *name);
                        }
                    });
                ui.label("в");
                ui.add(egui::DragValue::new(&mut self.tools.ac_hour).clamp_range(0..=23).suffix(":00"));
            });
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, "Включить / изменить").clicked() {
                    *cmd = t(ToolCmd::AutoCleanSet);
                }
                if ui.button("Выключить").clicked() {
                    *cmd = t(ToolCmd::AutoCleanRemove);
                }
            });
        });

        section_title(ui, "Запуск вместе с Windows");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let mut on = self.tools.autostart_on;
                if toggle_ui(ui, &mut on).changed() {
                    *cmd = t(ToolCmd::AutostartSet(on));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("Запускать LIVEPC при входе в систему").strong());
                    desc(ui, "Через планировщик заданий, поэтому окно запроса прав администратора не появляется каждый раз.");
                });
            });
        });

        section_title(ui, "Отчёт о компьютере");
        card(ui, |ui| {
            desc(
                ui,
                "Сохраняет на рабочий стол текстовый отчёт: система, процессор, видеокарта, память, время загрузки, диски, батарея, защита. \
                 В отчёт попадают данные тех вкладок, которые вы уже открывали и проверяли.",
            );
            if primary_button(ui, "Сохранить отчёт на рабочий стол").clicked() {
                *cmd = t(ToolCmd::ExportReport);
            }
        });

        section_title(ui, "О программе");
        card(ui, |ui| {
            ui.label(RichText::new(format!("LIVEPC {}", env!("CARGO_PKG_VERSION"))).strong());
            desc(ui, "Лицензия MIT. Язык интерфейса: русский (английский вариант интерфейса пока не сделан, README уже на двух языках).");
            ui.hyperlink_to("Страница проекта на GitHub", "https://github.com/Raiderkak/LivePC");
        });
    }
}
