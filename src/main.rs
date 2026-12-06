#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod apps;
mod cleaner;
mod drivers;
mod monitor;
mod pages;
mod pages_extra;
mod registry;
mod startup;
mod sys;
mod theme;
mod tweaks;

use std::time::Duration;

use eframe::egui::{self, Margin, RichText};

use app::{request_apps_refresh, App, Cmd, Tab};
use theme::*;

const NAV: [(Tab, &str); 7] = [
    (Tab::Dashboard, "Обзор"),
    (Tab::Settings, "Настройки"),
    (Tab::Apps, "Приложения"),
    (Tab::Startup, "Автозагрузка"),
    (Tab::Disk, "Очистка диска"),
    (Tab::Registry, "Реестр"),
    (Tab::Drivers, "Драйверы"),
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
        self.monitor_active.store(self.tab == Tab::Dashboard, std::sync::atomic::Ordering::Relaxed);
        if self.tab == Tab::Startup && !self.startup_scanned && !self.busy {
            cmd = Some(Cmd::StartupScan);
        }

        // ------------------------------------------------ sidebar
        egui::SidePanel::left("nav")
            .exact_width(220.0)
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
                for (tab, label) in NAV {
                    if nav_item(ui, label, self.tab == tab).clicked() {
                        self.tab = tab;
                    }
                    ui.add_space(2.0);
                }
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
                        Tab::Settings => self.page_settings(ui, &mut cmd),
                        Tab::Apps => self.page_apps(ui, &mut cmd),
                        Tab::Disk => self.page_disk(ui, &mut cmd),
                        Tab::Registry => self.page_registry(ui, &mut cmd),
                        Tab::Drivers => self.page_drivers(ui, &mut cmd),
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

        if let Some(c) = cmd {
            self.handle(c, ctx, false);
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result<()> {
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
