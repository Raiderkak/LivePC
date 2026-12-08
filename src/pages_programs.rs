//! "Установленные программы" page: full uninstall (program + leftovers), hidden components, Store apps.

use eframe::egui::{self, RichText};

use crate::app::{App, Cmd};
use crate::help;
use crate::theme::*;

type Out<'a> = &'a mut Option<Cmd>;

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

impl App {
    pub fn page_programs(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Установленные программы",
            "Полное удаление программ вместе с остатками. Здесь же скрытые компоненты и приложения из Microsoft Store.",
        );
        intro_card(ui, "intro_programs", help::INTRO_PROGRAMS);

        // ---------------------------------------------------- normal uninstall failed -> offer force removal
        if let Some(f) = &self.failed_prog {
            egui::Frame::none()
                .fill(RED.gamma_multiply(0.12))
                .rounding(12.0)
                .stroke(egui::Stroke::new(1.0, RED.gamma_multiply(0.5)))
                .inner_margin(egui::Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("Не удалось удалить «{}»", f.name)).strong().color(RED));
                    desc(
                        ui,
                        "Штатная программа удаления не справилась или была отменена. Можно удалить программу принудительно: \
                         LIVEPC завершит её процессы, удалит службы, задачи, папки (вместе с вашими данными в AppData), \
                         ярлыки и записи реестра.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(!self.busy, |ui| {
                            if danger_button(ui, "Удалить принудительно").clicked() {
                                *cmd = Some(Cmd::ProgForceFailed);
                            }
                        });
                        if ui.button("Закрыть").clicked() {
                            *cmd = Some(Cmd::DismissFailed);
                        }
                    });
                });
            ui.add_space(8.0);
        }

        // ---------------------------------------------------- controls
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    if primary_button(ui, "Обновить список").clicked() {
                        *cmd = Some(Cmd::ProgScan);
                    }
                });
                ui.add(
                    egui::TextEdit::singleline(&mut self.prog_filter)
                        .hint_text("Поиск по названию или издателю...")
                        .desired_width(300.0),
                );
            });
            ui.checkbox(&mut self.prog_show_hidden, "Показывать скрытые и системные компоненты");
            ui.checkbox(&mut self.prog_quiet, "Тихое удаление без окон, если программа это поддерживает");
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Сортировка:").color(WEAK));
                ui.selectable_value(&mut self.prog_sort, 0u8, "по названию");
                ui.selectable_value(&mut self.prog_sort, 1u8, "по размеру");
                ui.selectable_value(&mut self.prog_sort, 2u8, "по дате установки");
            });
        });

        // ---------------------------------------------------- leftovers of the last uninstall
        if !self.leftovers.is_empty() {
            section_title(ui, &format!("Остатки после удаления «{}»", self.left_for));
            card(ui, |ui| {
                desc(
                    ui,
                    "Это папки и записи реестра, которые остались от удалённой программы. Проверьте список и удалите: \
                     папки исчезнут навсегда, записи реестра сохранятся в резервную копию.",
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Выбрать все").clicked() {
                        *cmd = Some(Cmd::LeftSelect(true));
                    }
                    if ui.button("Снять выбор").clicked() {
                        *cmd = Some(Cmd::LeftSelect(false));
                    }
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if danger_button(ui, "Удалить выбранные остатки").clicked() {
                            *cmd = Some(Cmd::LeftDelete);
                        }
                    });
                });
                ui.separator();
                for i in 0..self.leftovers.len() {
                    let l = &self.leftovers[i];
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.left_sel[i], "");
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(shorten(&l.path, 90)).size(13.5));
                                if l.is_reg {
                                    chip(ui, "реестр", ACCENT);
                                } else {
                                    chip(ui, &format!("папка · {}", fmt_bytes(l.size)), ORANGE);
                                }
                            });
                        });
                    });
                }
            });
        }

        // ---------------------------------------------------- installed programs
        let filter = self.prog_filter.trim().to_lowercase();
        let mut idxs: Vec<usize> = (0..self.programs.len())
            .filter(|&i| {
                let p = &self.programs[i];
                (self.prog_show_hidden || !p.hidden)
                    && (filter.is_empty()
                        || p.name.to_lowercase().contains(&filter)
                        || p.publisher.to_lowercase().contains(&filter))
            })
            .collect();
        match self.prog_sort {
            1 => idxs.sort_by_key(|&i| std::cmp::Reverse(self.programs[i].size_kb)),
            2 => idxs.sort_by_key(|&i| std::cmp::Reverse(self.programs[i].date_key)),
            _ => {}
        }

        section_title(ui, &format!("Программы ({})", idxs.len()));
        if !self.prog_scanned {
            card(ui, |ui| {
                ui.label(RichText::new("Нажмите «Обновить список».").color(WEAK));
            });
        } else if idxs.is_empty() {
            card(ui, |ui| {
                ui.label(RichText::new("Ничего не найдено.").color(WEAK));
            });
        } else {
            card(ui, |ui| {
                let busy = self.busy;
                for (n, &i) in idxs.iter().enumerate() {
                    let p = &self.programs[i];
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 250.0).max(140.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&p.name).strong());
                                if p.hidden {
                                    chip(ui, "скрытая", ORANGE);
                                }
                            });
                            let mut meta: Vec<String> = Vec::new();
                            if !p.publisher.is_empty() {
                                meta.push(p.publisher.clone());
                            }
                            if !p.version.is_empty() {
                                meta.push(format!("версия {}", p.version));
                            }
                            if p.size_kb > 0 {
                                meta.push(fmt_bytes(p.size_kb * 1024));
                            }
                            if !p.date.is_empty() {
                                meta.push(p.date.clone());
                            }
                            desc(ui, &meta.join(" · "));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                if danger_button(ui, "Удалить").clicked() {
                                    *cmd = Some(Cmd::ProgUninstall(i));
                                }
                                if ui
                                    .add(egui::Button::new(RichText::new("Принудительно").size(12.5).color(ORANGE)))
                                    .on_hover_text("Если обычное удаление не работает: уничтожить программу и все её следы")
                                    .clicked()
                                {
                                    *cmd = Some(Cmd::ProgForce(i));
                                }
                            });
                        });
                    });
                    if n + 1 < idxs.len() {
                        ui.separator();
                    }
                }
            });
        }

        // ---------------------------------------------------- Microsoft Store apps by other publishers
        if !self.store_apps.is_empty() {
            section_title(ui, "Приложения из Microsoft Store (не от Microsoft)");
            desc(ui, "Установленные вами игры и программы из магазина. Удаляются для всех пользователей этого ПК.");
            card(ui, |ui| {
                let busy = self.busy;
                let n_total = self.store_apps.len();
                for i in 0..n_total {
                    let a = &self.store_apps[i];
                    if !filter.is_empty() && !a.name.to_lowercase().contains(&filter) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 110.0).max(140.0));
                            ui.label(RichText::new(&a.name).strong());
                            desc(ui, &shorten(&a.publisher, 80));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                if danger_button(ui, "Удалить").clicked() {
                                    *cmd = Some(Cmd::StoreRemove(i));
                                }
                            });
                        });
                    });
                    ui.separator();
                }
            });
        }
    }
}
