//! Dashboard and Startup pages.

use std::collections::VecDeque;

use eframe::egui::{self, Color32, RichText};

use crate::app::{App, Cmd, Tab};
use crate::monitor::{kind_label, Temp};
use crate::startup::{Source, ORDER};
use crate::theme::*;

type Out<'a> = &'a mut Option<Cmd>;

const PURPLE: Color32 = Color32::from_rgb(176, 124, 255);
const CYAN: Color32 = Color32::from_rgb(0, 200, 200);

fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1_073_741_824.0
}

fn fmt_uptime(s: u64) -> String {
    let d = s / 86_400;
    let h = (s % 86_400) / 3_600;
    let m = (s % 3_600) / 60;
    if d > 0 {
        format!("{d} д {h} ч {m} мин")
    } else if h > 0 {
        format!("{h} ч {m} мин")
    } else {
        format!("{m} мин")
    }
}

fn kind_color(kind: &str) -> Color32 {
    match kind {
        "CPU" => ACCENT,
        "GPU" => PURPLE,
        "RAM" => CYAN,
        "Disk" => Color32::from_rgb(255, 140, 90),
        "Board" => Color32::from_rgb(120, 200, 120),
        _ => WEAK,
    }
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}…")
    }
}

fn metric_card(
    ui: &mut egui::Ui,
    title: &str,
    value: Option<f32>,
    line1: &str,
    line2: &str,
    hist: &VecDeque<f32>,
    color: Color32,
) {
    card(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(title).size(12.5).strong().color(WEAK));
            gauge(ui, 150.0, value, color);
            ui.label(RichText::new(line1).strong());
            ui.label(RichText::new(if line2.is_empty() { " " } else { line2 }).size(12.5).color(WEAK));
        });
        ui.add_space(4.0);
        sparkline(ui, ui.available_width(), 46.0, hist, color);
    });
}

fn temp_tile(ui: &mut egui::Ui, t: &Temp) {
    egui::Frame::none()
        .fill(Color32::from_rgb(31, 36, 51))
        .rounding(10.0)
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(176.0);
            ui.horizontal(|ui| {
                chip(ui, kind_label(&t.kind), kind_color(&t.kind));
            });
            ui.label(
                RichText::new(format!("{:.0} °C", t.value))
                    .size(28.0)
                    .strong()
                    .color(temp_color(t.value)),
            );
            ui.label(RichText::new(shorten(&t.name, 46)).size(12.5));
            ui.label(RichText::new(&t.source).size(11.0).color(WEAK));
        });
}

impl App {
    // ================================================================ dashboard
    pub fn page_dashboard(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Обзор системы",
            &format!("Компьютер работает без перезагрузки: {}", fmt_uptime(self.dash.uptime)),
        );
        let d = &self.dash;

        let cpu_val = if d.fast_seen { Some(d.cpu) } else { None };
        let gpu_val = if d.fast_seen { d.gpu_load() } else { None };
        let ram_pct = if d.ram_total > 0 { d.ram_used as f32 / d.ram_total as f32 * 100.0 } else { 0.0 };
        let ram_val = if d.fast_seen { Some(ram_pct) } else { None };
        let ram_line1 = format!("{:.1} / {:.1} ГБ", gb(d.ram_used), gb(d.ram_total));
        let ram_line2 = format!("свободно {:.1} ГБ", gb(d.ram_total.saturating_sub(d.ram_used)));
        let gpu_name = d.gpu_display_name();
        let vram = d.vram_text();

        ui.columns(3, |cols| {
            metric_card(&mut cols[0], "ПРОЦЕССОР", cpu_val, &d.cpu_name, "", &d.cpu_hist, load_color(d.cpu));
            metric_card(
                &mut cols[1],
                "ВИДЕОКАРТА",
                gpu_val,
                &gpu_name,
                if gpu_val.is_none() && d.fast_seen { "нет данных о нагрузке" } else { &vram },
                &d.gpu_hist,
                load_color(gpu_val.unwrap_or(0.0)),
            );
            metric_card(&mut cols[2], "ОПЕРАТИВНАЯ ПАМЯТЬ", ram_val, &ram_line1, &ram_line2, &d.ram_hist, load_color(ram_pct));
        });

        // ---- temperatures
        section_title(ui, "Температуры комплектующих");
        let temps = d.temps();
        let sources = d.sources();
        let slow_seen = d.slow_seen;
        card(ui, |ui| {
            if temps.is_empty() {
                let text = if slow_seen { "Датчики температуры не найдены." } else { "Опрашиваю датчики..." };
                ui.label(RichText::new(text).color(WEAK));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                    for t in &temps {
                        temp_tile(ui, t);
                    }
                });
            }
            if slow_seen && !temps.iter().any(|t| t.kind == "CPU" && t.source != "ACPI") {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Windows сама не показывает температуру процессора, платы и памяти - для этого нужен драйвер \
                         датчиков. Запустите бесплатный LibreHardwareMonitor: LIVEPC автоматически подхватит все его \
                         датчики (ЦП, видеокарта, плата, ОЗУ, диски). Без него доступны температуры дисков, видеокарт \
                         NVIDIA и ACPI-зоны (их точность зависит от прошивки).",
                    )
                    .size(12.5)
                    .color(WEAK),
                );
                ui.hyperlink_to("Скачать LibreHardwareMonitor", "https://github.com/LibreHardwareMonitor/LibreHardwareMonitor");
            }
            if !sources.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Источники:").size(12.0).color(WEAK));
                    for s in &sources {
                        chip(ui, s, WEAK);
                    }
                });
            }
        });

        // ---- quick actions
        section_title(ui, "Быстрые действия");
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, "Применить рекомендуемое").clicked() {
                    *cmd = Some(Cmd::ApplyRecommended);
                }
                if ui.button("Очистка диска").clicked() {
                    *cmd = Some(Cmd::Goto(Tab::Disk));
                }
                if ui.button("Автозагрузка").clicked() {
                    *cmd = Some(Cmd::Goto(Tab::Startup));
                }
                if ui.button("Драйверы").clicked() {
                    *cmd = Some(Cmd::Goto(Tab::Drivers));
                }
                if ui.button("Точка восстановления").clicked() {
                    *cmd = Some(Cmd::RestorePoint);
                }
            });
        });
    }

    // ================================================================ startup
    pub fn page_startup(&mut self, ui: &mut egui::Ui, cmd: Out) {
        page_header(
            ui,
            "Автозагрузка",
            "Программы, задачи и службы, которые запускаются вместе с Windows. Переключатель включён = запускать при старте.",
        );

        let total = self.startup.len();
        let enabled = self.startup.iter().filter(|e| e.enabled).count();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Запускается при старте").color(WEAK));
                    let text = if self.startup_scanned { format!("{enabled} из {total}") } else { "—".to_string() };
                    ui.label(RichText::new(text).size(34.0).strong().color(ACCENT));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!self.busy, |ui| {
                        if primary_button(ui, "Сканировать заново").clicked() {
                            *cmd = Some(Cmd::StartupScan);
                        }
                    });
                });
            });
            ui.add(
                egui::TextEdit::singleline(&mut self.startup_filter)
                    .hint_text("Поиск по названию или пути...")
                    .desired_width(320.0),
            );
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            ui.label(
                RichText::new(
                    "Отключение ничего не удаляет: для реестра и папок Windows получает тот же флаг, что и в Диспетчере \
                     задач (Параметры → Приложения → Автозагрузка), задачи планировщика отключаются, а службы переводятся \
                     между «Автоматически» и «Вручную». Всё включается обратно этим же переключателем. \
                     Изменения вступают в силу при следующем входе в систему.",
                )
                .size(12.5)
                .color(WEAK),
            );
        });

        if !self.startup_scanned {
            return;
        }
        let filter = self.startup_filter.trim().to_lowercase();
        for src in ORDER {
            let idxs: Vec<usize> = (0..self.startup.len())
                .filter(|&i| {
                    let e = &self.startup[i];
                    e.source == src
                        && (filter.is_empty()
                            || e.name.to_lowercase().contains(&filter)
                            || e.command.to_lowercase().contains(&filter))
                })
                .collect();
            if idxs.is_empty() {
                continue;
            }
            section_title(ui, &format!("{}  ({})", src.title(), idxs.len()));
            card(ui, |ui| {
                for (n, &i) in idxs.iter().enumerate() {
                    let e = &self.startup[i];
                    ui.horizontal(|ui| {
                        let mut on = e.enabled;
                        if toggle_ui(ui, &mut on).changed() {
                            *cmd = Some(Cmd::StartupToggle(i, on));
                        }
                        ui.vertical(|ui| {
                            ui.set_max_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&e.name).strong());
                                if e.missing {
                                    chip(ui, "файл не найден", RED);
                                }
                                if e.source == Source::Service {
                                    chip(ui, "служба - осторожно", ORANGE);
                                }
                            });
                            ui.label(RichText::new(shorten(&e.command, 150)).size(12.0).color(WEAK));
                        });
                    });
                    if n + 1 < idxs.len() {
                        ui.separator();
                    }
                }
            });
        }
    }
}
