#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analyzer;
mod app;
mod apps;
mod boot;
mod cleaner;
mod drivers;
mod gamemode;
mod health;
mod help;
mod history;
mod monitor;
mod pages;
mod pages_extra;
mod pages_programs;
mod pages_tools;
mod programs;
mod registry;
mod schedule;
mod security;
mod sensors;
mod settings;
mod startup;
mod sys;
mod theme;
mod tools;
mod tools_handle;
mod tweaks;
mod winget;

use std::time::Duration;

use eframe::egui::{self, Margin, RichText};

use app::{request_apps_refresh, App, Cmd, Tab};
use theme::*;
use tools::ToolCmd;

/// Sidebar categories. A category with several pages expands downwards when clicked.
const CATS: [(&str, &[(Tab, &str)]); 6] = [
    ("Обзор", &[(Tab::Dashboard, "Обзор")]),
    (
        "Оптимизация",
        &[
            (Tab::Settings, "Службы и приватность"),
            (Tab::Startup, "Автозагрузка"),
            (Tab::Game, "Игровой режим"),
            (Tab::Processes, "Процессы"),
        ],
    ),
    (
        "Очистка",
        &[(Tab::Disk, "Диск"), (Tab::Registry, "Реестр"), (Tab::Analyzer, "Анализатор диска")],
    ),
    (
        "Программы",
        &[
            (Tab::Apps, "Приложения Windows"),
            (Tab::Programs, "Установленные программы"),
            (Tab::Updates, "Обновление программ"),
        ],
    ),
    (
        "Система",
        &[
            (Tab::Drivers, "Драйверы"),
            (Tab::DriverList, "Список драйверов"),
            (Tab::Health, "Здоровье ПК"),
            (Tab::Security, "Защита ПК"),
        ],
    ),
    ("Сервис", &[(Tab::History, "Журнал изменений"), (Tab::AppSettings, "Настройки")]),
];

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pump();
        if self.need_apps_refresh && !self.busy {
            request_apps_refresh(self, ctx);
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(120));
        }

        let mut cmd: Option<Cmd> = None;

        // live sampling only while the dashboard is visible
        self.monitor_active.store(matches!(self.tab, Tab::Dashboard | Tab::Processes), std::sync::atomic::Ordering::Relaxed);
        if self.tab == Tab::Startup && !self.startup_scanned && !self.busy {
            cmd = Some(Cmd::StartupScan);
        }
        if self.tab == Tab::History && !self.tools.history_loaded {
            cmd = Some(Cmd::Tool(ToolCmd::HistoryRefresh));
        }
        if self.tab == Tab::DriverList && !self.drv_list_requested && !self.busy {
            cmd = Some(Cmd::DrvList);
        }
        if self.tab == Tab::Programs && !self.prog_scanned && !self.busy {
            cmd = Some(Cmd::ProgScan);
        }
        // open the category of the active page when the page was changed from elsewhere (e.g. quick actions)
        let last_tab: Tab = ctx.data_mut(|d| d.get_temp(egui::Id::new("last_tab"))).unwrap_or(self.tab);
        if last_tab != self.tab {
            for (ci, (_, items)) in CATS.iter().enumerate() {
                if items.len() > 1 && items.iter().any(|(t, _)| *t == self.tab) {
                    self.open_cats[ci] = true;
                }
            }
        }
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("last_tab"), self.tab));

        // ------------------------------------------------ sidebar
        egui::SidePanel::left("nav")
            .exact_width(236.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(SIDEBAR).inner_margin(Margin::symmetric(12.0, 18.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("LIVE").size(22.0).strong());
                    ui.label(RichText::new("PC").size(22.0).strong().color(ACCENT));
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("оптимизация и чистка Windows").size(11.5).color(WEAK));
                });
                ui.add_space(18.0);
                egui::ScrollArea::vertical().max_height((ui.available_height() - 70.0).max(120.0)).show(ui, |ui| {
                for (ci, (title, items)) in CATS.iter().enumerate() {
                    let active = items.iter().any(|(t, _)| *t == self.tab);
                    if items.len() == 1 {
                        if nav_header(ui, title, false, active, false).clicked() {
                            self.tab = items[0].0;
                        }
                    } else {
                        if nav_header(ui, title, self.open_cats[ci], active, true).clicked() {
                            self.open_cats[ci] = !self.open_cats[ci];
                        }
                        if self.open_cats[ci] {
                            for (t, label) in items.iter() {
                                if sub_item(ui, label, self.tab == *t).clicked() {
                                    self.tab = *t;
                                }
                            }
                        }
                    }
                    ui.add_space(2.0);
                }
                });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.show_log, "Показывать журнал");
                    ui.add_space(4.0);
                    if self.busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Выполняется...").color(WEAK));
                        });
                    }
                });
            });

        // ------------------------------------------------ log
        if self.show_log {
            egui::TopBottomPanel::bottom("log")
                .resizable(true)
                .min_height(80.0)
                .default_height(130.0)
                .frame(
                    egui::Frame::none()
                        .fill(SIDEBAR)
                        .inner_margin(Margin::symmetric(18.0, 10.0))
                        .stroke(egui::Stroke::new(1.0, BORDER)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Журнал").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Очистить").clicked() {
                                self.log.clear();
                            }
                        });
                    });
                    egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                        for line in &self.log {
                            ui.label(RichText::new(line).size(12.0).monospace().color(WEAK));
                        }
                    });
                });
        }

        // ------------------------------------------------ page
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(26.0, 22.0)))
            .show(ctx, |ui| {
                if self.busy && !self.status.is_empty() {
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(&self.status).color(ACCENT));
                        });
                    });
                    ui.add_space(8.0);
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    match self.tab {
                        Tab::Dashboard => self.page_dashboard(ui, &mut cmd),
                        Tab::Startup => self.page_startup(ui, &mut cmd),
                        Tab::Programs => self.page_programs(ui, &mut cmd),
                        Tab::Game => self.page_game(ui, &mut cmd),
                        Tab::Processes => self.page_processes(ui, &mut cmd),
                        Tab::Analyzer => self.page_analyzer(ui, &mut cmd),
                        Tab::Updates => self.page_updates(ui, &mut cmd),
                        Tab::Health => self.page_health(ui, &mut cmd),
                        Tab::Security => self.page_security(ui, &mut cmd),
                        Tab::History => self.page_history(ui, &mut cmd),
                        Tab::AppSettings => self.page_app_settings(ui, &mut cmd),
                        Tab::Settings => self.page_settings(ui, &mut cmd),
                        Tab::Apps => self.page_apps(ui, &mut cmd),
                        Tab::Disk => self.page_disk(ui, &mut cmd),
                        Tab::Registry => self.page_registry(ui, &mut cmd),
                        Tab::Drivers => self.page_drivers(ui, &mut cmd),
                        Tab::DriverList => self.page_driver_list(ui, &mut cmd),
                    }
                    ui.add_space(24.0);
                });
            });

        // ------------------------------------------------ confirmation dialog
        if let Some((text, pending)) = self.confirm.take() {
            let mut decision: Option<bool> = None;
            egui::Window::new("Подтверждение")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(&text);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, "Да, продолжить").clicked() {
                            decision = Some(true);
                        }
                        if ui.button("Отмена").clicked() {
                            decision = Some(false);
                        }
                    });
                });
            match decision {
                Some(true) => self.handle(pending, ctx, true),
                Some(false) => {}
                None => self.confirm = Some((text, pending)),
            }
        }

        // one-time offer to install the CPU-temperature driver
        if self.first_run_prompt && self.confirm.is_none() {
            let mut choice = 0u8; // 1 = install, 2 = later, 3 = never ask again
            let busy = self.busy;
            egui::Window::new("Температура процессора")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(
                        "Windows сама не отдаёт температуру процессора. Для неё нужен небольшой подписанный драйвер PawnIO \
                         (его используют популярные программы мониторинга).\n\n\
                         Он ставится одной кнопкой: сначала через winget, а если его нет, скачивается официальный установщик \
                         автора и проверяется его подпись. Без драйвера всё остальное работает: видеокарта, диски, \
                         вентиляторы, нагрузка и процессы.\n\n\
                         Драйвер можно удалить позже через «Приложения и возможности». После установки перезапустите LIVEPC.",
                    );
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if primary_button(ui, "Установить драйвер").clicked() {
                                choice = 1;
                            }
                        });
                        if ui.button("Позже").clicked() {
                            choice = 2;
                        }
                        if ui.button("Больше не спрашивать").clicked() {
                            choice = 3;
                        }
                    });
                });
            match choice {
                1 => {
                    self.first_run_prompt = false;
                    self.handle(Cmd::InstallPawnio, ctx, true);
                }
                2 => self.first_run_prompt = false,
                3 => {
                    settings::set("pawnio_prompt", "never");
                    self.first_run_prompt = false;
                }
                _ => {}
            }
        }

        if let Some(c) = cmd {
            self.handle(c, ctx, false);
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result<()> {
    // headless mode used by the weekly scheduled task: clean the safe categories and exit
    if std::env::args().any(|a| a == "--autoclean") {
        schedule::run_autoclean();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon64.rgba").to_vec(),
                width: 64,
                height: 64,
            })
            .with_inner_size([1080.0, 780.0])
            .with_min_inner_size([820.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "LIVEPC",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    )
}
