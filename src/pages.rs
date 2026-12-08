//! UI pages (one per tab).

use eframe::egui::{self, RichText};

use std::collections::HashSet;

use crate::app::{App, Cmd};
use crate::apps::Risk;
use crate::help;
use crate::registry;
use crate::theme::*;
use crate::tweaks::{Action, State, Tweak, CAT_COMPONENTS};

type Out<'a> = &'a mut Option<Cmd>;

fn desc_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.5).color(WEAK));
}

/// Width reserved on the right of a row for a size/status label.
fn row_text_width(ui: &egui::Ui, reserve: f32) -> f32 {
    (ui.available_width() - reserve).max(120.0)
}

fn count_chip(ui: &mut egui::Ui, n: usize, label: &str, color: egui::Color32) {
    chip(ui, &format!("{label}: {n}"), color);
}

impl App {
    // ================================================================ settings
    pub fn page_settings(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Службы и приватность",
            "Отключение телеметрии, рекламы, ИИ-функций и лишних служб. Каждое действие можно откатить.",
        );
        intro_card(ui, "intro_services", help::INTRO_SERVICES);
        ui.horizontal_wrapped(|ui| {
            if primary_button(ui, "Применить рекомендуемое").clicked() {
                *cmd = Some(Cmd::ApplyRecommended);
            }
            if ui.button("Откатить всё").clicked() {
                *cmd = Some(Cmd::RevertAll);
            }
            if ui.button("Точка восстановления").clicked() {
                *cmd = Some(Cmd::RestorePoint);
            }
            if ui.button("Обновить").clicked() {
                *cmd = Some(Cmd::Refresh);
            }
        });
        draw_tweaks(ui, &self.tweaks, &self.states, &mut self.help_open, |t| t.category != CAT_COMPONENTS, cmd);
    }

    // ================================================================ apps
    pub fn page_apps(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Приложения Windows",
            "Удаление предустановленных приложений Windows и отключение встроенных компонентов.",
        );
        intro_card(ui, "intro_winapps", help::INTRO_WINAPPS);
        draw_tweaks(ui, &self.tweaks, &self.states, &mut self.help_open, |t| t.category == CAT_COMPONENTS, cmd);

        section_title(ui, "Приложения Windows");
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    if ui.button("Выбрать безопасные").clicked() {
                        *cmd = Some(Cmd::SelectSafe);
                    }
                    if ui.button("Снять выбор").clicked() {
                        *cmd = Some(Cmd::ClearSel);
                    }
                    if danger_button(ui, "Удалить выбранные").clicked() {
                        *cmd = Some(Cmd::RemoveSelected);
                    }
                    if ui.button("Восстановить выбранные").clicked() {
                        *cmd = Some(Cmd::RestoreSelected);
                    }
                });
            });
            ui.checkbox(
                &mut self.from_image,
                "Также убрать из образа Windows (не вернётся у новых пользователей, но восстановить сложнее)",
            );
        });

        let mut last_group = "";
        for i in 0..self.apps.len() {
            let a = &self.apps[i];
            if a.group != last_group {
                section_title(ui, a.group);
                if let Some(t) = help::app_group(a.group) {
                    desc_label(ui, t);
                }
                last_group = a.group;
            }
            let installed = self.installed[i];
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.selected[i], "");
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(a.title).strong());
                            match a.risk {
                                Risk::Caution => chip(ui, "осторожно", ORANGE),
                                Risk::Danger => chip(ui, "опасно", RED),
                                Risk::Safe => {}
                            }
                            if installed {
                                chip(ui, "установлено", GREEN);
                            } else {
                                chip(ui, "нет в системе", WEAK);
                            }
                        });
                        desc_label(ui, a.desc);
                    });
                });
            });
        }
    }

    // ================================================================ disk
    pub fn page_disk(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Очистка диска",
            "Временные файлы, кэши и остатки обновлений. Документы, загрузки, пароли и закладки не затрагиваются.",
        );

        intro_card(ui, "intro_disk", help::INTRO_DISK);
        let total: u64 = self
            .disk_items
            .iter()
            .enumerate()
            .filter(|(i, _)| self.disk_sel[*i])
            .filter_map(|(i, _)| self.disk_stats[i].map(|s| s.0))
            .sum();

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Можно освободить (по выбранному)").color(WEAK));
                    let text = if self.disk_scanned { fmt_bytes(total) } else { "—".to_string() };
                    ui.label(RichText::new(text).size(34.0).strong().color(ACCENT));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if danger_button(ui, "Очистить выбранное").clicked() {
                            *cmd = Some(Cmd::DiskClean);
                        }
                        if primary_button(ui, "Сканировать").clicked() {
                            *cmd = Some(Cmd::DiskScan);
                        }
                    });
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Выбрать безопасные").clicked() {
                    *cmd = Some(Cmd::DiskSelectSafe);
                }
                if ui.button("Выбрать всё").clicked() {
                    *cmd = Some(Cmd::DiskSelect(true));
                }
                if ui.button("Снять выбор").clicked() {
                    *cmd = Some(Cmd::DiskSelect(false));
                }
            });
        });

        ui.add_space(6.0);
        card(ui, |ui| {
            let n = self.disk_items.len();
            for i in 0..n {
                let it = &self.disk_items[i];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.disk_sel[i], "");
                    ui.vertical(|ui| {
                        ui.set_max_width(row_text_width(ui, 110.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(it.title).strong());
                            if it.caution {
                                chip(ui, "необратимо", ORANGE);
                            }
                            if help::disk(it.title).is_some() {
                                help_button(ui, &mut self.help_open, it.title);
                            }
                        });
                        desc_label(ui, it.desc);
                        if self.help_open.contains(it.title) {
                            if let Some(h) = help::disk(it.title) {
                                help_box(ui, h);
                            }
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (text, color) = match (self.disk_scanned, self.disk_stats[i]) {
                            (false, _) => ("—".to_string(), WEAK),
                            (true, None) => ("—".to_string(), WEAK),
                            (true, Some((0, _))) => ("пусто".to_string(), WEAK),
                            (true, Some((b, _))) => (fmt_bytes(b), TEXT),
                        };
                        ui.label(RichText::new(text).size(15.0).strong().color(color));
                    });
                });
                if i + 1 < n {
                    ui.separator();
                }
            }
        });
        ui.add_space(4.0);
        desc_label(
            ui,
            "Не трогаем намеренно: Prefetch (ускоряет запуск программ), Package Cache и Windows\\Installer \
             (нужны для восстановления и удаления программ). Windows.old удаляйте через Параметры → Система → Память.",
        );
    }

    // ================================================================ registry
    pub fn page_registry(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Чистка реестра",
            "Консервативный поиск битых записей: показываем только то, что точно указывает на несуществующий файл.",
        );

        intro_card(ui, "intro_registry", help::INTRO_REGISTRY);
        card(ui, |ui| {
            ui.label(RichText::new("Честно о пользе").strong().color(ORANGE));
            desc_label(
                ui,
                "Чистка реестра почти не ускоряет Windows: лишние записи читаются как отсутствующие. Делайте её, \
                 если хотите убрать мусор после удалённых программ или битые пункты автозапуска. Перед удалением \
                 автоматически создаётся .reg-бэкап, вернуть его можно одной кнопкой.",
            );
        });
        ui.add_space(6.0);

        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Найдено записей").color(WEAK));
                    let text = if self.reg_scanned { self.reg_issues.len().to_string() } else { "—".to_string() };
                    ui.label(RichText::new(text).size(34.0).strong().color(ACCENT));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if danger_button(ui, "Удалить выбранное").clicked() {
                            *cmd = Some(Cmd::RegClean);
                        }
                        if primary_button(ui, "Сканировать").clicked() {
                            *cmd = Some(Cmd::RegScan);
                        }
                    });
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Выбрать всё").clicked() {
                    *cmd = Some(Cmd::RegSelect(true));
                }
                if ui.button("Снять выбор").clicked() {
                    *cmd = Some(Cmd::RegSelect(false));
                }
                if ui.add_enabled(!self.busy, egui::Button::new("Восстановить из бэкапа")).clicked() {
                    *cmd = Some(Cmd::RegRestore);
                }
            });
        });

        if self.reg_scanned && self.reg_issues.is_empty() {
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.label(RichText::new("Проблем не найдено - реестр в порядке.").color(GREEN).strong());
            });
        }

        let cats = [
            registry::CAT_STARTUP,
            registry::CAT_UNINSTALL,
            registry::CAT_APPPATH,
            registry::CAT_DLL,
            registry::CAT_MUI,
            registry::CAT_HISTORY,
        ];
        for cat in cats {
            let idxs: Vec<usize> = (0..self.reg_issues.len()).filter(|&i| self.reg_issues[i].category == cat).collect();
            if idxs.is_empty() {
                continue;
            }
            ui.add_space(8.0);
            card(ui, |ui| {
                egui::CollapsingHeader::new(RichText::new(format!("{cat}  ({})", idxs.len())).strong().size(15.0))
                    .id_source(cat)
                    .default_open(idxs.len() <= 30)
                    .show(ui, |ui| {
                        if let Some(t) = help::registry(cat) {
                            desc_label(ui, t);
                        }
                        for &i in &idxs {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut self.reg_sel[i], "");
                                ui.vertical(|ui| {
                                    ui.set_max_width(ui.available_width());
                                    ui.label(RichText::new(&self.reg_issues[i].title).size(13.5));
                                    desc_label(ui, &self.reg_issues[i].detail);
                                });
                            });
                        }
                    });
            });
        }
    }

    // ================================================================ drivers
    pub fn page_drivers(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Драйверы",
            "Обновления только из официального Центра обновления Windows. Старые версии удаляются с бэкапом.",
        );

        intro_card(ui, "intro_drivers", help::INTRO_DRIVERS);
        // ---- update card
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Доступно обновлений драйверов").color(WEAK));
                    let text = if self.drv_upd_scanned { self.drv_updates.len().to_string() } else { "—".to_string() };
                    ui.label(RichText::new(text).size(34.0).strong().color(ACCENT));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if primary_button(ui, "Установить выбранные").clicked() {
                            *cmd = Some(Cmd::DrvInstall);
                        }
                        if primary_button(ui, "Проверить обновления").clicked() {
                            *cmd = Some(Cmd::DrvScan);
                        }
                    });
                });
            });
            if self.drv_upd_scanned && self.drv_updates.is_empty() {
                ui.label(RichText::new("Все драйверы, которые знает Центр обновления, актуальны.").color(GREEN));
            }
            if !self.drv_updates.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Выбрать все").clicked() {
                        *cmd = Some(Cmd::DrvSelectUpdates(true));
                    }
                    if ui.button("Снять выбор").clicked() {
                        *cmd = Some(Cmd::DrvSelectUpdates(false));
                    }
                });
                ui.separator();
                for i in 0..self.drv_updates.len() {
                    let u = &self.drv_updates[i];
                    ui.horizontal(|ui| {
                        ui.add_enabled(!u.firmware, egui::Checkbox::new(&mut self.drv_upd_sel[i], ""));
                        ui.vertical(|ui| {
                            ui.set_max_width(row_text_width(ui, 100.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&u.title).strong());
                                if u.firmware {
                                    chip(ui, "прошивка - вручную", ORANGE);
                                }
                            });
                            desc_label(ui, &format!("{} · {} · {}", u.vendor, u.class, u.date));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{} МБ", u.size_mb)).color(WEAK));
                        });
                    });
                }
            }
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            desc_label(
                ui,
                "Центр обновления отдаёт только драйверы, которые производитель опубликовал в нём. Для игровых \
                 видеокарт и чипсетов свежие версии часто выходят раньше на сайтах производителей - ставьте их оттуда. \
                 Прошивки (BIOS/firmware) программа не ставит из соображений безопасности.",
            );
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("NVIDIA", "https://www.nvidia.com/Download/index.aspx");
                ui.hyperlink_to("AMD", "https://www.amd.com/en/support");
                ui.hyperlink_to("Intel Driver & Support Assistant", "https://www.intel.com/content/www/us/en/support/detect.html");
            });
        });

        // ---- old versions
        section_title(ui, "Старые версии драйверов (Driver Store)");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    desc_label(
                        ui,
                        "После обновлений Windows хранит прежние версии. Находим дубликаты, у которых есть более новая версия. \
                         Используемый драйвер Windows удалить не позволит.",
                    );
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    if primary_button(ui, "Найти старые версии").clicked() {
                        *cmd = Some(Cmd::DrvFindOld);
                    }
                    if danger_button(ui, "Удалить выбранные").clicked() {
                        *cmd = Some(Cmd::DrvDeleteOld);
                    }
                    if ui.button("Резервная копия всех драйверов").clicked() {
                        *cmd = Some(Cmd::DrvBackup);
                    }
                });
            });
            if self.drv_old_scanned && self.drv_old.is_empty() {
                ui.label(RichText::new("Старых дубликатов нет.").color(GREEN));
            }
            if !self.drv_old.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Выбрать все").clicked() {
                        self.drv_old_sel.iter_mut().for_each(|s| *s = true);
                    }
                    if ui.button("Снять выбор").clicked() {
                        self.drv_old_sel.iter_mut().for_each(|s| *s = false);
                    }
                });
                ui.separator();
                for i in 0..self.drv_old.len() {
                    let p = &self.drv_old[i];
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.drv_old_sel[i], "");
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width());
                            ui.label(RichText::new(format!("{} · {}", p.provider, p.original)).strong());
                            desc_label(
                                ui,
                                &format!("{} · версия {} от {} (новее есть: {}) · {}", p.class, p.version, p.date, p.newest, p.published),
                            );
                        });
                    });
                }
            }
        });

        // ---- problems
        if !self.drv_problems.is_empty() {
            section_title(ui, "Устройства с ошибками");
            card(ui, |ui| {
                for p in &self.drv_problems {
                    ui.label(RichText::new(p).color(RED));
                }
                desc_label(ui, "Код ошибки смотрите в диспетчере устройств; чаще всего помогает установка драйвера выше.");
            });
        }

        // ---- inventory
        section_title(ui, "Установленные драйверы");
        card(ui, |ui| {
            ui.checkbox(&mut self.drv_third_party_only, "Скрыть драйверы Microsoft");
            if self.drv_installed.is_empty() {
                desc_label(ui, "Нажмите «Проверить обновления», чтобы загрузить список.");
                return;
            }
            let year_now = 1970 + (crate::sys::unix_secs() / 31_556_952) as i32;
            egui::ScrollArea::vertical().max_height(320.0).id_source("drv_inventory").show(ui, |ui| {
                egui::Grid::new("drv_grid").striped(true).num_columns(4).spacing([18.0, 6.0]).show(ui, |ui| {
                    for h in ["Устройство", "Производитель", "Версия", "Дата"] {
                        ui.label(RichText::new(h).color(WEAK).size(12.0));
                    }
                    ui.end_row();
                    for d in self.drv_installed.iter().filter(|d| {
                        !self.drv_third_party_only || !d.vendor.to_lowercase().contains("microsoft")
                    }) {
                        let year = d.date.get(0..4).and_then(|y| y.parse::<i32>().ok()).unwrap_or(year_now);
                        let old = year_now - year >= 3;
                        ui.label(&d.name);
                        ui.label(RichText::new(&d.vendor).color(WEAK));
                        ui.label(RichText::new(&d.version).color(WEAK));
                        ui.label(RichText::new(&d.date).color(if old { ORANGE } else { WEAK }));
                        ui.end_row();
                    }
                });
            });
            desc_label(ui, "Оранжевая дата: драйверу больше 3 лет. Это не значит, что он плохой, если устройство работает.");
        });
        let _ = count_chip; // keep helper for future use
    }
}

// ==================================================================== tweak cards

/// Text next to the switch: tells whether the Windows feature / service itself is running.
fn state_label(t: &Tweak, st: State) -> (&'static str, egui::Color32) {
    let svc = t.actions.iter().any(|a| matches!(a, Action::Service { .. }));
    let task = t.actions.iter().any(|a| matches!(a, Action::Task { .. }));
    let reg = t.actions.iter().any(|a| matches!(a, Action::Reg { .. }));
    let (off, on) = if svc && !task && !reg {
        ("Служба отключена", "Служба работает")
    } else if task && !svc && !reg {
        ("Задачи отключены", "Задачи работают")
    } else if reg && !svc && !task {
        ("Функция отключена", "Функция работает")
    } else {
        ("Отключено", "Работает")
    };
    match st {
        State::Applied => (off, GREEN),
        State::NotApplied => (on, WEAK),
        State::Partial => ("Частично", ACCENT),
        State::Unavailable => ("Нет в системе", WEAK),
    }
}

pub fn draw_tweaks(
    ui: &mut egui::Ui,
    tweaks: &[Tweak],
    states: &[State],
    open: &mut HashSet<String>,
    filter: impl Fn(&Tweak) -> bool,
    cmd: Out,
) {
    let mut cats: Vec<&'static str> = Vec::new();
    for t in tweaks.iter().filter(|t| filter(t)) {
        if !cats.contains(&t.category) {
            cats.push(t.category);
        }
    }
    for cat in cats {
        section_title(ui, cat);
        card(ui, |ui| {
            let idxs: Vec<usize> = (0..tweaks.len()).filter(|&i| filter(&tweaks[i]) && tweaks[i].category == cat).collect();
            for (n, &i) in idxs.iter().enumerate() {
                let t = &tweaks[i];
                let st = states[i];
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(118.0);
                        let mut on = st == State::Applied;
                        let resp = ui
                            .add_enabled_ui(st != State::Unavailable, |ui| toggle_ui(ui, &mut on))
                            .inner;
                        if resp.changed() {
                            *cmd = Some(Cmd::Toggle(i, on));
                        }
                        let (txt, col) = state_label(t, st);
                        ui.label(RichText::new(txt).size(11.5).color(col));
                    });
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(t.name).strong());
                            if t.risky {
                                chip(ui, "осторожно", ORANGE);
                            }
                            if help::tweak(t.name).is_some() {
                                help_button(ui, open, t.name);
                            }
                        });
                        desc_label(ui, t.desc);
                        if open.contains(t.name) {
                            if let Some(h) = help::tweak(t.name) {
                                help_box(ui, h);
                            }
                        }
                    });
                });
                if n + 1 < idxs.len() {
                    ui.separator();
                }
            }
        });
    }
}
